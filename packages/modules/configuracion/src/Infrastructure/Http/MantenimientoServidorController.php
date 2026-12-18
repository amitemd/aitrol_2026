<?php

namespace Aitrol\Configuracion\Infrastructure\Http;

use App\Services\HistorialLogs;
use App\Services\MantenimientoServidor;
use Illuminate\Contracts\View\View;
use Illuminate\Http\JsonResponse;
use Illuminate\Http\RedirectResponse;
use Illuminate\Http\Request;
use Illuminate\Http\Response;
use Symfony\Component\HttpKernel\Exception\HttpException;

final readonly class MantenimientoServidorController
{
    public function __construct(private MantenimientoServidor $mantenimiento) {}

    public function index(): View
    {
        return view('configuracion::mantenimiento', [
            'habilitado' => (bool) config('mantenimiento.habilitado'),
            'disponibles' => array_filter(array_keys(MantenimientoServidor::ACCIONES), $this->mantenimiento->disponible(...)),
            'acciones' => MantenimientoServidor::ACCIONES,
            'postgresql' => $this->mantenimiento->usaPostgresql(),
            'servicioRust' => $this->mantenimiento->servicioRust(),
            ...$this->mantenimiento->estado(),
        ]);
    }

    public function estado(): JsonResponse
    {
        return response()->json([
            ...$this->mantenimiento->estado(),
            'servicioRust' => $this->mantenimiento->servicioRust(),
        ])->header('Cache-Control', 'private, no-store');
    }

    public function logs(Request $request, HistorialLogs $historial): Response
    {
        $filtros = $request->validate([
            'desde' => ['nullable', 'date_format:Y-m-d'],
            'hasta' => ['nullable', 'date_format:Y-m-d', ...($request->filled('desde') ? ['after_or_equal:desde'] : [])],
            'descripcion' => ['nullable', 'string', 'max:150'],
            'cursor' => ['nullable', 'string', 'regex:/\Alaravel(?:-\d{4}-\d{2}(?:-\d{2})?)?\.log:\d{1,18}\z/'],
        ], attributes: ['desde' => 'fecha inicial', 'hasta' => 'fecha final', 'descripcion' => 'descripción']);

        $cursor = $filtros['cursor'] ?? null;
        unset($filtros['cursor']);
        $resultado = $historial->consultar($filtros['desde'] ?? null, $filtros['hasta'] ?? null, $filtros['descripcion'] ?? null, $cursor);

        return response()->view('configuracion::mantenimiento-logs', $resultado + compact('filtros', 'cursor'))
            ->header('Cache-Control', 'no-store, private')
            ->header('Referrer-Policy', 'no-referrer');
    }

    public function ejecutar(Request $request, string $accion): JsonResponse|RedirectResponse
    {
        $id = $this->mantenimiento->registrar($accion, $request->user());

        return $request->expectsJson()
            ? response()->json(['id' => $id, ...$this->mantenimiento->estado()], 202)
            : to_route('configuracion.mantenimiento.index');
    }

    public function reiniciar(Request $request): JsonResponse|RedirectResponse
    {
        try {
            $enCola = $this->mantenimiento->solicitarReinicio($request->user());
        } catch (HttpException $error) {
            if ($request->expectsJson()) {
                return response()->json(['message' => $error->getMessage()], $error->getStatusCode());
            }

            return to_route('configuracion.mantenimiento.index')->with('error_reinicio_rust', $error->getMessage());
        }

        $mensaje = $enCola
            ? 'Reinicio en cola. El panel mostrará el resultado.'
            : 'Solicitud de reinicio enviada. Usa «Actualizar estado» para verificar que el servicio volvió a estar activo.';

        return $request->expectsJson()
            ? response()->json(['message' => $mensaje], 202)
            : to_route('configuracion.mantenimiento.index')->with('reinicio_rust', $enCola ? null : $mensaje);
    }
}
