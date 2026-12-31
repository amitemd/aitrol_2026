<?php

namespace App\Http\Controllers;

use Aitrol\Clientes\Domain\ValueObjects\TipoIdentificacion;
use App\Http\Resources\PersonaResource;
use App\Models\Persona;
use App\Services\MotorRust;
use Illuminate\Http\Request;
use Symfony\Component\HttpFoundation\Response;

final class PersonaApiController extends Controller
{
    public function __invoke(Request $request, MotorRust $rust): Response
    {
        $datos = $request->validate([
            'identificacion' => ['bail', 'required', 'string', 'regex:/\A[0-9]{10}\z/'],
        ], [
            'identificacion.required' => 'Ingrese la cédula que desea consultar.',
            'identificacion.string' => 'Envíe la cédula como texto para conservar los ceros iniciales.',
            'identificacion.regex' => 'La cédula debe tener exactamente 10 dígitos.',
        ]);

        $base = $rust->disponible() ? $rust->configuracionMysqlLocal() : null;
        if ($base !== null) {
            $resultado = $rust->ejecutar('consultar-persona', [
                'base' => $base,
                'identificacion' => $datos['identificacion'],
            ]);
            abort_unless($resultado->successful(), 503, 'El catálogo de personas no está disponible.');

            $respuesta = json_decode($resultado->output(), true);
            abort_unless(is_array($respuesta) && array_key_exists('data', $respuesta), 503, 'El catálogo de personas no está disponible.');
            if ($respuesta['data'] === null) {
                return $this->noEncontrada();
            }

            return response()->json($respuesta)->header('Cache-Control', 'private, no-store');
        }

        $persona = Persona::query()
            ->leftJoin('ciudades', 'ciudades.id', '=', 'personas.id_ciudad')
            ->select('personas.*', 'ciudades.nombre as ciudad')
            ->where('personas.identificacion', $datos['identificacion'])
            ->where('personas.id_tipo_identificacion', TipoIdentificacion::Cedula->idCatalogo())
            ->first();

        if ($persona === null) {
            return $this->noEncontrada();
        }

        return (new PersonaResource($persona))->response()->header('Cache-Control', 'private, no-store');
    }

    private function noEncontrada(): Response
    {
        return response()->json(['message' => 'No se encontró una persona con esa cédula.'], 404);
    }
}
