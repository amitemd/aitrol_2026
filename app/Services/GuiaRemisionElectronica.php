<?php

namespace App\Services;

use DOMDocument;
use Illuminate\Database\Query\Builder;
use Illuminate\Support\Facades\Cache;
use Illuminate\Support\Facades\DB;
use Illuminate\Validation\ValidationException;
use SimpleXMLElement;

final readonly class GuiaRemisionElectronica
{
    public const ESTADOS = [
        'PENDIENTE_FIRMA' => 'Pendiente de firma',
        'FIRMADA' => 'XML firmado · pendiente de envío',
        'RECIBIDA' => 'Recibida · pendiente de autorización',
        ...AutorizacionSri::ESTADOS,
    ];

    public function __construct(private EmpresaActiva $empresa, private AutorizacionSri $sri) {}

    public function guias(): Builder
    {
        return DB::table('inv_guias_remision')->where('id_empresa', $this->empresa->id());
    }

    public function generar(array $traslado, array $fiscales): void
    {
        $this->empresa->transaccion(function () use ($traslado, $fiscales): void {
            $consulta = $this->guias()->where('id_operacion', $traslado['id']);
            $guia = (clone $consulta)->firstOrFail();
            if ($guia->numero_sri !== null) {
                return;
            }

            $empresa = DB::table('erp_empresas')->find($this->empresa->id());
            $sucursales = DB::table('erp_sucursales')->where('id_empresa', $this->empresa->id())
                ->whereIn('id', [$traslado['sucursal_origen'], $traslado['sucursal_destino']])->get()->keyBy('id');
            $origen = $sucursales->get($traslado['sucursal_origen']);
            $destino = $sucursales->get($traslado['sucursal_destino']);
            $establecimiento = (string) $origen?->establecimiento_sri;
            $punto = (string) $origen?->punto_emision_sri;
            $codigoDestino = (string) $destino?->establecimiento_sri;
            $this->verificar(preg_match('/\A\d{13}\z/', $empresa->ruc) && filled($empresa->razon_social) && filled($empresa->direccion),
                'Completa el RUC, la razón social y la dirección matriz en la ficha de la empresa.');
            $this->verificar(preg_match('/\A(?!000)\d{3}\z/', $establecimiento) && preg_match('/\A(?!000)\d{3}\z/', $punto),
                'Completa el establecimiento y punto de emisión SRI de la sucursal de origen.');
            $this->verificar(preg_match('/\A(?!000)\d{3}\z/', $codigoDestino),
                'Completa el establecimiento SRI de la sucursal de destino.');

            $tipo = $fiscales['tipo_transportista'];
            $formato = match ($tipo) {
                '04' => '/\A\d{13}\z/',
                '05' => '/\A\d{10}\z/',
                '06' => '/\A[A-Za-z0-9]{1,13}\z/',
            };
            $this->verificar(preg_match($formato, $guia->identificacion_transportista),
                'Revisa la identificación del transportista y el tipo seleccionado.');
            $fecha = now('America/Guayaquil');
            $this->verificar($guia->fecha_inicio >= $fecha->toDateString(),
                'La fecha de inicio del transporte debe ser igual o posterior a la fecha de emisión de la guía.');

            $ambiente = (string) config('comercial.ventas.facturacion_electronica.ambiente');
            $inicio = filter_var(config('inventarios.secuencial_guia_remision', 1), FILTER_VALIDATE_INT, [
                'options' => ['min_range' => 1, 'max_range' => 999999999],
            ]);
            $this->verificar(in_array($ambiente, ['1', '2'], true) && $inicio !== false,
                'Revisa el ambiente SRI y el secuencial inicial de guías en la configuración del servidor.');
            $serie = "$establecimiento-$punto-";
            $ultimo = $this->guias()->whereBetween('numero_sri', [$serie.'000000001', $serie.'999999999'])->max('numero_sri');
            $siguiente = max($inicio, 1 + (int) substr($ultimo ?? '', -9));
            $this->verificar($siguiente <= 999999999, 'Se agotó el secuencial de guías de este punto de emisión.');
            $secuencial = sprintf('%09d', $siguiente);
            $base = $fecha->format('dmY').'06'.$empresa->ruc.$ambiente.$establecimiento.$punto.$secuencial.sprintf('%08d', random_int(0, 99999999)).'1';
            $clave = $base.AutorizacionSri::digitoVerificador($base);

            $xml = new SimpleXMLElement('<?xml version="1.0" encoding="UTF-8"?><guiaRemision id="comprobante" version="1.1.0"/>');
            $this->campos($xml->addChild('infoTributaria'), [
                'ambiente' => $ambiente, 'tipoEmision' => '1', 'razonSocial' => $empresa->razon_social,
                'nombreComercial' => $empresa->nombre_comercial ?? null, 'ruc' => $empresa->ruc, 'claveAcceso' => $clave,
                'codDoc' => '06', 'estab' => $establecimiento, 'ptoEmi' => $punto, 'secuencial' => $secuencial,
                'dirMatriz' => $empresa->direccion,
            ]);
            $this->campos($xml->addChild('infoGuiaRemision'), [
                'dirEstablecimiento' => $origen->direccion ?: $guia->direccion_origen,
                'dirPartida' => $guia->direccion_origen, 'razonSocialTransportista' => $guia->transportista,
                'tipoIdentificacionTransportista' => $tipo, 'rucTransportista' => $guia->identificacion_transportista,
                'obligadoContabilidad' => $fiscales['obligado_contabilidad'] ?? null,
                'contribuyenteEspecial' => $fiscales['contribuyente_especial'] ?? null,
                'fechaIniTransporte' => date('d/m/Y', strtotime($guia->fecha_inicio)),
                'fechaFinTransporte' => date('d/m/Y', strtotime($guia->fecha_fin)), 'placa' => $guia->placa,
            ]);
            $destinatario = $xml->addChild('destinatarios')->addChild('destinatario');
            $this->campos($destinatario, [
                'identificacionDestinatario' => $empresa->ruc, 'razonSocialDestinatario' => $empresa->razon_social,
                'dirDestinatario' => $guia->direccion_destino, 'motivoTraslado' => $traslado['motivo'],
                'codEstabDestino' => $codigoDestino, 'ruta' => $guia->ruta,
            ]);
            $this->campos($destinatario->addChild('detalles')->addChild('detalle'), [
                'codigoInterno' => mb_strlen($traslado['codigo_producto']) <= 25 ? $traslado['codigo_producto'] : null,
                'descripcion' => $traslado['producto'], 'cantidad' => $traslado['cantidad'],
            ]);
            $contenido = $xml->asXML();
            $this->verificar(is_string($contenido) && AutorizacionSri::leerXml($contenido) !== null,
                'Revisa los caracteres de las direcciones, el transportista y los datos del traslado.');
            $consulta->update([
                'numero_sri' => $serie.$secuencial, 'clave_acceso' => $clave, 'estado_sri' => 'PENDIENTE_FIRMA',
                'xml_generado' => $contenido, 'updated_at' => now(),
            ]);
        });
    }

    public function cargarFirma(int $operacion, string $contenido): void
    {
        $this->empresa->transaccion(function () use ($operacion, $contenido): void {
            $consulta = $this->guias()->where('id_operacion', $operacion);
            $guia = (clone $consulta)->firstOrFail();
            $this->verificar(in_array($guia->estado_sri, ['PENDIENTE_FIRMA', 'FIRMADA', 'RECEPCION_RECHAZADA'], true),
                'La guía debe tener XML generado y estar pendiente de envío o devuelta en recepción.');

            $firmado = AutorizacionSri::leerXml($contenido);
            $original = AutorizacionSri::leerXml($guia->xml_generado);
            $firmas = $firmado?->xpath('/*/*[local-name()="Signature" and namespace-uri()="http://www.w3.org/2000/09/xmldsig#"]') ?? [];
            $this->verificar(count($firmas) === 1
                && count($firmas[0]->xpath('./*[local-name()="SignatureValue" and normalize-space()]')) === 1
                && count($firmas[0]->xpath('.//*[local-name()="SignedProperties" and starts-with(namespace-uri(), "http://uri.etsi.org/01903/")]')) === 1,
                'Carga el XML de esta guía con una firma electrónica XAdES.');
            $nodo = dom_import_simplexml($firmas[0]);
            $nodo->parentNode->removeChild($nodo);
            $canonico = static function (SimpleXMLElement $xml): string|false {
                $dom = new DOMDocument;
                $dom->preserveWhiteSpace = false;
                $dom->loadXML($xml->asXML(), LIBXML_NONET | LIBXML_NOBLANKS);

                return $dom->documentElement->C14N(true);
            };
            $contenidoOriginal = $canonico($original);
            $this->verificar(is_string($contenidoOriginal) && $contenidoOriginal === $canonico($firmado),
                'El contenido del XML firmado debe coincidir con la guía generada en Aitrol.');
            $consulta->update(['xml_firmado' => $contenido, 'estado_sri' => 'FIRMADA', 'mensajes_sri' => null, 'updated_at' => now()]);
        });
    }

    public function procesar(int $operacion, bool $enviar): string
    {
        $estado = Cache::lock('guia-sri-'.$this->empresa->id().'-'.$operacion, 75)->get(function () use ($operacion, $enviar): string {
            $consulta = $this->guias()->where('id_operacion', $operacion);
            $guia = $this->empresa->transaccion(function () use ($consulta, $enviar): \stdClass {
                $actual = (clone $consulta)->firstOrFail(['estado_sri', 'xml_firmado', 'clave_acceso']);
                $this->verificar(filled($actual->xml_firmado), 'Carga el XML firmado para continuar con el SRI.');
                if ($enviar && $actual->estado_sri === 'FIRMADA') {
                    (clone $consulta)->update(['estado_sri' => 'RECEPCION_INCIERTA', 'updated_at' => now()]);
                }

                return $actual;
            });
            if ($guia->estado_sri === 'AUTORIZADO') {
                return $guia->estado_sri;
            }
            if ($enviar && $guia->estado_sri === 'FIRMADA') {
                $recepcion = $this->sri->transmitir($guia->xml_firmado, $guia->clave_acceso[23]);
                if (array_intersect(['43', '70'], $recepcion['codigos'] ?? []) !== []) {
                    $recepcion['estado'] = 'RECEPCION_INCIERTA';
                }
                $consulta->update([
                    'estado_sri' => $recepcion['estado'],
                    'mensajes_sri' => json_encode($recepcion['mensajes'], JSON_THROW_ON_ERROR),
                    'updated_at' => now(),
                ]);
                if ($recepcion['estado'] !== 'RECEPCION_CONFIRMADA') {
                    return $recepcion['estado'];
                }
            }

            $resultado = $this->sri->buscar($guia->clave_acceso);
            $datos = ['mensajes_sri' => json_encode($resultado['mensajes'], JSON_THROW_ON_ERROR), 'updated_at' => now()];
            if (in_array($resultado['estado'], ['AUTORIZADO', 'NO_AUTORIZADO', 'EN_PROCESO'], true)) {
                $datos['estado_sri'] = $resultado['estado'];
                $datos['xml_autorizado'] = $resultado['xml'] ?? null;
            } elseif ($enviar && $guia->estado_sri === 'FIRMADA') {
                $datos['estado_sri'] = 'RECIBIDA';
            } elseif ($guia->estado_sri === 'RECEPCION_INCIERTA' && $resultado['estado'] === 'SIN_RESPUESTA') {
                $datos['estado_sri'] = 'FIRMADA';
                $resultado['mensajes'][] = 'Puedes reintentar el envío con la misma clave de acceso.';
                $datos['mensajes_sri'] = json_encode($resultado['mensajes'], JSON_THROW_ON_ERROR);
            }
            $consulta->update($datos);

            return $datos['estado_sri'] ?? $resultado['estado'];
        });
        $this->verificar(is_string($estado), 'La guía se está procesando. Intenta nuevamente en unos segundos.');

        return self::ESTADOS[$estado];
    }

    private function campos(SimpleXMLElement $xml, array $campos): void
    {
        foreach ($campos as $nombre => $valor) {
            if (filled($valor)) {
                $xml->addChild($nombre, htmlspecialchars((string) $valor, ENT_XML1 | ENT_QUOTES, 'UTF-8'));
            }
        }
    }

    private function verificar(mixed $condicion, string $mensaje): void
    {
        if (! $condicion) {
            throw ValidationException::withMessages(['sri' => $mensaje]);
        }
    }
}
