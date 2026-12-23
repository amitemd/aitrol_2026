<?php

namespace App\Http\Middleware;

use App\Services\ContextoOperativo;
use App\Services\EstadoConfiguracionInicial;
use Closure;
use Illuminate\Http\Request;
use Illuminate\Support\Facades\DB;
use Illuminate\Support\Facades\Schema;
use Laravel\Sanctum\PersonalAccessToken;
use Symfony\Component\HttpFoundation\Response;

final class VerificarEmpresa
{
    public function __construct(private readonly ContextoOperativo $contexto) {}

    public function handle(Request $request, Closure $next): Response
    {
        $usuario = $request->user();
        abort_if($usuario?->debe_cambiar_clave, 403, 'Debes establecer una nueva contraseña para continuar.');
        $empresa = $usuario?->empresa()->first();
        if ($empresa === null) {
            if ($request->is('api/*') || $request->expectsJson()) {
                abort(403, 'La cuenta debe tener una empresa activa.');
            }

            return to_route('dashboard');
        }
        $usuario->setRelation('empresa', $empresa);
        if (Schema::hasTable('saas_empresas') || Schema::hasView('saas_empresas')) {
            $vencida = DB::table('saas_empresas')->where('id_empresa', $empresa->id)
                ->where(fn ($consulta) => $consulta->whereNull('vence_el')->orWhere('vence_el', '<=', now('America/Guayaquil')->toDateString()))
                ->exists();
            abort_if($vencida, 403, 'Renueva el plan de esta empresa para continuar.');
        }

        $token = $usuario->currentAccessToken();
        if ($token instanceof PersonalAccessToken) {
            abort_unless((int) $token->id_empresa === (int) $usuario->id_empresa, 403, 'El token no corresponde a la empresa activa.');
        }

        if ($empresa->configuracion_inicial_pendiente && ! EstadoConfiguracionInicial::permiteRuta((string) $request->route()?->getName())) {
            if ($request->is('api/*') || $request->expectsJson()) {
                abort(409, 'Completa la configuración inicial de la empresa antes de operar.');
            }

            return to_route('dashboard');
        }

        if ($request->routeIs('ventas.*', 'compras.*', 'inventarios.*', 'activos-fijos.*', 'caja-bancos.*', 'contabilidad.*', 'tributario.*', 'rrhh.*',
            'proveedores.reportes.*', 'proveedores.pagos.*', 'proveedores.estado-cuenta', 'proveedores.documentos.comprobantes-de-pago')
            && $this->contexto->resolverSucursalWeb() === null) {
            if ($request->expectsJson()) {
                abort(409, 'Selecciona una sucursal para continuar.');
            }

            return to_route('configuracion.contexto.index');
        }

        return $next($request);
    }
}
