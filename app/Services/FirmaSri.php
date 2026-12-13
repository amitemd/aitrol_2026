<?php

namespace App\Services;

use DOMDocument;
use DOMElement;
use Illuminate\Contracts\Encryption\DecryptException;
use Illuminate\Support\Facades\Crypt;
use Illuminate\Support\Facades\DB;
use Illuminate\Validation\ValidationException;
use InvalidArgumentException;

final readonly class FirmaSri
{
    public const SHA1_NO_DISPONIBLE = 1;

    private const DS = 'http://www.w3.org/2000/09/xmldsig#';

    private const XADES = 'http://uri.etsi.org/01903/v1.3.2#';

    public function __construct(private EmpresaActiva $empresa) {}

    public function firmar(string $xml, string $tipoComprobante = 'comprobanteRetencion'): string
    {
        $cifrado = DB::table('erp_identidad_empresas')->where('id_empresa', $this->empresa->id())->value('certificado_cifrado');
        if (! $cifrado) {
            $this->rechazar('Configura el certificado PKCS#12 vigente en la empresa antes de firmar.');
        }
        try {
            $credencial = json_decode(Crypt::decryptString($cifrado), true, flags: JSON_THROW_ON_ERROR);
        } catch (DecryptException|\JsonException) {
            $this->rechazar('Vuelve a configurar el certificado de la empresa. No se pudo abrir.');
        }
        try {
            return self::firmarConCredencial($xml, $tipoComprobante, $credencial);
        } catch (InvalidArgumentException $error) {
            $this->rechazar($error->getMessage());
        }
    }

    /** @return array{0: array, 1: array, 2: array} */
    public static function abrirCredencial(array $credencial): array
    {
        $archivo = base64_decode($credencial['pkcs12'] ?? '', true);
        if ($archivo === false || ! @openssl_pkcs12_read($archivo, $llaves, $credencial['clave'] ?? '')
            || empty($llaves['cert']) || empty($llaves['pkey']) || ! openssl_x509_check_private_key($llaves['cert'], $llaves['pkey'])) {
            throw new InvalidArgumentException('No se pudo abrir el certificado PKCS#12 o la clave no corresponde.');
        }
        $certificado = openssl_x509_parse($llaves['cert']);
        if ($certificado === false || $certificado['validFrom_time_t'] === -1 || $certificado['validTo_time_t'] === -1) {
            throw new InvalidArgumentException('No se pudo leer la vigencia del certificado.');
        }
        $ahora = time();
        if ($certificado['validFrom_time_t'] > $ahora) {
            throw new InvalidArgumentException('El certificado todavía no está vigente.');
        }
        if ($certificado['validTo_time_t'] <= $ahora) {
            throw new InvalidArgumentException('El certificado de firma está vencido.');
        }
        $llavePublica = openssl_pkey_get_public($llaves['cert']);
        $rsa = $llavePublica === false ? null : (openssl_pkey_get_details($llavePublica)['rsa'] ?? null);
        if (! $rsa) {
            throw new InvalidArgumentException('La firma electrónica requiere un certificado con clave RSA.');
        }
        $certificado['serialNumber'] = self::serieDecimal($certificado['serialNumber']);

        return [$llaves, $certificado, $rsa];
    }

    private static function serieDecimal(string $serie): string
    {
        if (ctype_digit($serie)) {
            return $serie;
        }
        if (! preg_match('/\A0x([0-9a-f]{1,40})\z/i', $serie, $partes)) {
            throw new InvalidArgumentException('No se pudo interpretar el número de serie del certificado.');
        }

        $digitosDecimales = [0];
        foreach (str_split($partes[1]) as $digitoHexadecimal) {
            $acarreo = hexdec($digitoHexadecimal);
            foreach ($digitosDecimales as $posicion => $digitoDecimal) {
                $valor = $digitoDecimal * 16 + $acarreo;
                $digitosDecimales[$posicion] = $valor % 10;
                $acarreo = intdiv($valor, 10);
            }
            while ($acarreo > 0) {
                $digitosDecimales[] = $acarreo % 10;
                $acarreo = intdiv($acarreo, 10);
            }
        }

        return implode('', array_reverse($digitosDecimales));
    }

    public static function firmarConCredencial(string $xml, string $tipoComprobante, array $credencial): string
    {
        [$llaves, $certificado, $rsa] = self::abrirCredencial($credencial);
        $der = preg_replace('/-----[^-]+-----|\s+/', '', $llaves['cert']);
        $doc = new DOMDocument('1.0', 'UTF-8');
        if (! in_array($tipoComprobante, ['comprobanteRetencion', 'factura', 'guiaRemision', 'notaCredito', 'notaDebito', 'liquidacionCompra'], true)
            || AutorizacionSri::leerXml($xml)?->getName() !== $tipoComprobante || ! $doc->loadXML($xml, LIBXML_NONET)) {
            throw new InvalidArgumentException('El XML del comprobante no es válido.');
        }
        $raiz = $doc->documentElement;
        if ($raiz->getAttribute('id') !== 'comprobante' || $raiz->getElementsByTagNameNS(self::DS, 'Signature')->length !== 0) {
            throw new InvalidArgumentException('El XML debe tener un identificador de comprobante y no estar firmado.');
        }
        $digestDocumento = self::digest($raiz->C14N());
        $sufijo = random_int(100000, 999999999);
        $idFirma = 'Signature'.$sufijo;
        $idPropiedades = $idFirma.'-SignedProperties'.$sufijo;
        $idCertificado = 'Certificate'.$sufijo;
        $idReferencia = 'Reference-ID-'.$sufijo;
        $firma = self::nodo($raiz, self::DS, 'ds:Signature');
        $firma->setAttributeNS('http://www.w3.org/2000/xmlns/', 'xmlns:etsi', self::XADES);
        $firma->setAttribute('Id', $idFirma);
        $info = self::nodo($firma, self::DS, 'ds:SignedInfo');
        $info->setAttribute('Id', 'Signature-SignedInfo'.$sufijo);
        self::nodo($info, self::DS, 'ds:CanonicalizationMethod')->setAttribute('Algorithm', 'http://www.w3.org/TR/2001/REC-xml-c14n-20010315');
        self::nodo($info, self::DS, 'ds:SignatureMethod')->setAttribute('Algorithm', self::DS.'rsa-sha1');
        $valorFirma = self::nodo($firma, self::DS, 'ds:SignatureValue');
        $valorFirma->setAttribute('Id', 'SignatureValue'.$sufijo);
        $infoClave = self::nodo($firma, self::DS, 'ds:KeyInfo');
        $infoClave->setAttribute('Id', $idCertificado);
        self::nodo(self::nodo($infoClave, self::DS, 'ds:X509Data'), self::DS, 'ds:X509Certificate', $der);
        $rsaNodo = self::nodo(self::nodo($infoClave, self::DS, 'ds:KeyValue'), self::DS, 'ds:RSAKeyValue');
        self::nodo($rsaNodo, self::DS, 'ds:Modulus', base64_encode($rsa['n']));
        self::nodo($rsaNodo, self::DS, 'ds:Exponent', base64_encode($rsa['e']));

        $objeto = self::nodo($firma, self::DS, 'ds:Object');
        $objeto->setAttribute('Id', $idFirma.'-Object'.$sufijo);
        $cualificadas = self::nodo($objeto, self::XADES, 'etsi:QualifyingProperties');
        $cualificadas->setAttribute('Target', '#'.$idFirma);
        $propiedades = self::nodo($cualificadas, self::XADES, 'etsi:SignedProperties');
        $propiedades->setAttribute('Id', $idPropiedades);
        $firmaProp = self::nodo($propiedades, self::XADES, 'etsi:SignedSignatureProperties');
        self::nodo($firmaProp, self::XADES, 'etsi:SigningTime', (new \DateTimeImmutable('now', new \DateTimeZone('America/Guayaquil')))->format(DATE_ATOM));
        $cert = self::nodo(self::nodo($firmaProp, self::XADES, 'etsi:SigningCertificate'), self::XADES, 'etsi:Cert');
        self::agregarDigest(self::nodo($cert, self::XADES, 'etsi:CertDigest'), self::digest((string) base64_decode($der, true)));
        $emisor = self::nodo($cert, self::XADES, 'etsi:IssuerSerial');
        $atributos = [];
        foreach (array_reverse($certificado['issuer'], preserve_keys: true) as $clave => $valores) {
            foreach ((array) $valores as $valor) {
                $atributos[] = $clave.'='.addcslashes($valor, ',+"\\<>;');
            }
        }
        self::nodo($emisor, self::DS, 'ds:X509IssuerName', implode(',', $atributos));
        self::nodo($emisor, self::DS, 'ds:X509SerialNumber', (string) $certificado['serialNumber']);
        $formato = self::nodo(self::nodo($propiedades, self::XADES, 'etsi:SignedDataObjectProperties'), self::XADES, 'etsi:DataObjectFormat');
        $formato->setAttribute('ObjectReference', '#'.$idReferencia);
        self::nodo($formato, self::XADES, 'etsi:Description', 'compel');
        self::nodo($formato, self::XADES, 'etsi:MimeType', 'text/xml');

        $refProp = self::nodo($info, self::DS, 'ds:Reference');
        $refProp->setAttribute('Id', 'SignedPropertiesID'.$sufijo);
        $refProp->setAttribute('Type', 'http://uri.etsi.org/01903#SignedProperties');
        $refProp->setAttribute('URI', '#'.$idPropiedades);
        self::agregarDigest($refProp, self::digest($propiedades->C14N()));
        $refCert = self::nodo($info, self::DS, 'ds:Reference');
        $refCert->setAttribute('URI', '#'.$idCertificado);
        self::agregarDigest($refCert, self::digest($infoClave->C14N()));
        $refDoc = self::nodo($info, self::DS, 'ds:Reference');
        $refDoc->setAttribute('Id', $idReferencia);
        $refDoc->setAttribute('URI', '#comprobante');
        $transformaciones = self::nodo($refDoc, self::DS, 'ds:Transforms');
        self::nodo($transformaciones, self::DS, 'ds:Transform')->setAttribute('Algorithm', self::DS.'enveloped-signature');
        self::agregarDigest($refDoc, $digestDocumento);

        $contenidoFirma = $info->C14N();
        if ($contenidoFirma === false || $contenidoFirma === '') {
            throw new InvalidArgumentException('No se pudo preparar el XML para la firma electrónica.');
        }
        while (openssl_error_string() !== false) {
            // La cola de OpenSSL puede contener errores de operaciones anteriores.
        }
        if (! @openssl_sign($contenidoFirma, $firmaBinaria, $llaves['pkey'], OPENSSL_ALGO_SHA1)) {
            $sha1Bloqueado = false;
            while (($error = openssl_error_string()) !== false) {
                $motivo = strtolower(substr($error, strrpos($error, ':') + 1));
                $sha1Bloqueado = $sha1Bloqueado || in_array($motivo, [
                    'invalid digest', 'digest not allowed', 'digest not supported', 'unsupported digest',
                ], true);
            }
            if ($sha1Bloqueado) {
                throw new InvalidArgumentException(
                    'La configuración criptográfica del servidor no permite la firma RSA-SHA1 que exige el SRI.',
                    self::SHA1_NO_DISPONIBLE,
                );
            }
            throw new InvalidArgumentException('OpenSSL abrió el certificado, pero no pudo usar su clave RSA para firmar el comprobante.');
        }
        $valorFirma->textContent = base64_encode($firmaBinaria);

        return $doc->saveXML();
    }

    private static function nodo(DOMElement $padre, string $ns, string $nombre, ?string $valor = null): DOMElement
    {
        $doc = $padre->ownerDocument;
        $nodo = $doc->createElementNS($ns, $nombre);
        if ($valor !== null) {
            $nodo->appendChild($doc->createTextNode($valor));
        }
        $padre->appendChild($nodo);

        return $nodo;
    }

    private static function digest(string $contenido): string
    {
        return base64_encode(sha1($contenido, true));
    }

    private static function agregarDigest(DOMElement $nodo, string $digest): void
    {
        self::nodo($nodo, self::DS, 'ds:DigestMethod')->setAttribute('Algorithm', self::DS.'sha1');
        self::nodo($nodo, self::DS, 'ds:DigestValue', $digest);
    }

    private function rechazar(string $mensaje): never
    {
        throw ValidationException::withMessages(['firma' => $mensaje]);
    }
}
