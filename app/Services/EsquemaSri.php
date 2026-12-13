<?php

namespace App\Services;

use DOMDocument;
use InvalidArgumentException;
use LibXMLError;

final class EsquemaSri
{
    private const VERSIONES = [
        'factura' => '2.1.0',
        'notaCredito' => '1.1.0',
        'notaDebito' => '1.0.0',
        'liquidacionCompra' => '1.1.0',
        'guiaRemision' => '1.1.0',
        'comprobanteRetencion' => '2.0.0',
    ];

    public static function validar(string $xml, string $tipo, bool $firmado = false): void
    {
        $version = self::VERSIONES[$tipo] ?? throw new InvalidArgumentException('El tipo de comprobante no tiene un XSD configurado.');
        $nombre = "{$tipo}_V{$version}.xsd";
        $ruta = __DIR__.'/../../resources/sri/schemas/'.$nombre;
        if (! is_file($ruta) || ! is_file(dirname($ruta).'/xmldsig-core-schema.xsd')) {
            throw new InvalidArgumentException("Falta el esquema {$nombre} o su dependencia de firma en el servidor.");
        }

        $estadoAnterior = libxml_use_internal_errors(true);
        libxml_clear_errors();
        try {
            $documento = new DOMDocument;
            if ($xml === '' || ! $documento->loadXML($xml, LIBXML_NONET) || $documento->doctype !== null) {
                throw new InvalidArgumentException('El XML del comprobante no se pudo leer.');
            }
            $raiz = $documento->documentElement;
            if ($raiz->tagName !== $tipo || $raiz->getAttribute('id') !== 'comprobante') {
                throw new InvalidArgumentException('El XML no coincide con el tipo o identificador del comprobante.');
            }
            if ($raiz->getAttribute('version') !== $version) {
                throw new InvalidArgumentException("El comprobante debe emitirse en la versión {$version} para validarlo con {$nombre}.");
            }
            $firmas = $raiz->getElementsByTagNameNS('http://www.w3.org/2000/09/xmldsig#', 'Signature');
            if ($firmas->length !== (int) $firmado) {
                throw new InvalidArgumentException($firmado
                    ? 'El comprobante debe contener una sola firma XML.'
                    : 'El XML de origen ya contiene una firma.');
            }
            libxml_clear_errors();
            if (! @$documento->schemaValidate($ruta)) {
                $fallos = array_filter(libxml_get_errors(), static fn (LibXMLError $error): bool => $error->level >= LIBXML_ERR_ERROR);
                $errores = array_unique(array_map(self::diagnostico(...), $fallos));
                $detalle = implode(' ', array_slice($errores, 0, 3));
                throw new InvalidArgumentException("El XML no cumple {$nombre}. {$detalle}");
            }
        } finally {
            libxml_clear_errors();
            libxml_use_internal_errors($estadoAnterior);
        }
    }

    private static function diagnostico(LibXMLError $error): string
    {
        if (! preg_match("/^(Element|Attribute) '(?:\{[^}]+\})?([A-Za-z][A-Za-z0-9_.-]*)'/", $error->message, $campo)) {
            return 'Revisa la instalación del esquema XSD y sus dependencias.';
        }

        if (preg_match("/Expected is (?:one of )?(?:\(\s*)?'?(?:\{[^}]+\})?([A-Za-z][A-Za-z0-9_.-]*)/", $error->message, $esperado)) {
            return "Revisa el orden o la presencia de {$campo[2]} y {$esperado[1]}.";
        }

        return "Revisa el formato de {$campo[2]} (regla XSD {$error->code}).";
    }
}
