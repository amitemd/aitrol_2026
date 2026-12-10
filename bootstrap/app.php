<?php

use Aitrol\Ambulatorio\Domain\FlujoAmbulatorio;
use Aitrol\Ambulatorio\Domain\ReglaAmbulatoria;
use Aitrol\Clientes\Domain\ClienteNoEncontrado;
use Aitrol\Clientes\Domain\IdentificacionDuplicada;
use Aitrol\Proveedores\Domain\IdentificacionDuplicada as IdentificacionProveedorDuplicada;
use Aitrol\Proveedores\Domain\ProveedorNoEncontrado;
use App\Http\Middleware\AplicarIdioma;
use App\Http\Middleware\ExigirCambioClaveInicial;
use App\Http\Middleware\ExigirHttps;
use App\Http\Middleware\ProtegerRespuesta;
use App\Http\Middleware\RegistrarAuditoria;
use App\Http\Middleware\VerificarEmpresa;
use App\Http\Middleware\VerificarPermiso;
use Illuminate\Foundation\Application;
use Illuminate\Foundation\Configuration\Exceptions;
use Illuminate\Foundation\Configuration\Middleware;
use Illuminate\Http\JsonResponse;
use Illuminate\Http\RedirectResponse;
use Illuminate\Http\Request;
use Illuminate\Validation\ValidationException;
use Symfony\Component\HttpKernel\Exception\AccessDeniedHttpException;
use Symfony\Component\HttpKernel\Exception\NotFoundHttpException;

return Application::configure(basePath: dirname(__DIR__))
    ->withRouting(
        web: __DIR__.'/../routes/web.php',
        commands: __DIR__.'/../routes/console.php',
        health: '/up',
    )
    ->withMiddleware(function (Middleware $middleware): void {
        $middleware->prepend([RegistrarAuditoria::class, ProtegerRespuesta::class]);
        $middleware->append(ExigirHttps::class);
        $middleware->web(append: [AplicarIdioma::class, ExigirCambioClaveInicial::class]);
        $middleware->trimStrings(except: ['clave_firma']);
        $middleware->trustHosts(fn (): array => array_map(
            fn (string $host): string => '^'.preg_quote($host, '/').'$',
            config('seguridad.hosts') ?: array_filter([parse_url(config('app.url'), PHP_URL_HOST)]),
        ), subdomains: false);
        $middleware->trustProxies(headers: Request::HEADER_X_FORWARDED_FOR | Request::HEADER_X_FORWARDED_PROTO | Request::HEADER_X_FORWARDED_PORT);
        $middleware->alias(['permiso' => VerificarPermiso::class, 'empresa' => VerificarEmpresa::class]);
        $middleware->redirectGuestsTo(fn (): string => route('dashboard'));
        $middleware->redirectUsersTo(fn (): string => route('dashboard'));
    })
    ->withExceptions(function (Exceptions $exceptions): void {
        $exceptions->map(ReglaAmbulatoria::class, fn (ReglaAmbulatoria $error): Throwable => match ($error->campo) {
            ReglaAmbulatoria::NO_ENCONTRADO => new NotFoundHttpException($error->getMessage(), $error),
            ReglaAmbulatoria::ESCRITURA_DENEGADA => new AccessDeniedHttpException($error->getMessage(), $error),
            default => ValidationException::withMessages([$error->campo => $error->getMessage()]),
        });
        $exceptions->dontFlash([
            'hosp_documento', 'hosp_nombre', 'hosp_apellido', 'hosp_nacimiento', 'hosp_sexo', 'hosp_sangre', 'hosp_buscar',
            'hosp_sangre_fuente', 'hosp_motivo', 'hosp_resumen', 'hosp_titulo', 'hosp_detalle', 'hosp_resultado', 'hosp_campos', 'hosp_glasgow',
            'amb_documento', 'amb_nombre', 'amb_apellido', 'amb_nacimiento', 'amb_motivo', 'amb_examen',
            'amb_telefono', 'amb_celular', 'amb_email', 'amb_direccion', 'amb_urbanizacion', 'amb_etapa',
            'amb_manzana', 'amb_villa', 'amb_referencia',
            'amb_diagnostico', 'amb_plan', 'amb_titulo', 'amb_detalle', 'amb_cie10', 'amb_signos',
            'amb_enfermedad_actual', 'amb_revision_sistemas', 'amb_control', 'amb_signos_alarma',
            ...array_keys(FlujoAmbulatorio::CAMPOS_COBERTURA),
            'amb_sexo_registrado', 'amb_grupo_sanguineo', 'amb_fuente_sangre',
            'amb_seleccion', 'amb_observacion', 'amb_medicamento',
            'amb_dosis', 'amb_unidad_dosis', 'amb_via', 'amb_frecuencia_tipo', 'amb_intervalo_horas',
            'amb_frecuencia', 'amb_total_tomas', 'amb_duracion_dias', 'amb_cantidad', 'amb_unidad_cantidad', 'amb_cantidad_letras',
            ...array_keys(FlujoAmbulatorio::MEDICIONES_TRIAJE),
            'respuestas',
        ]);
        $exceptions->dontFlash(['clave_firma', 'token']);
        $exceptions->map(ClienteNoEncontrado::class, fn (ClienteNoEncontrado $error): NotFoundHttpException => new NotFoundHttpException($error->getMessage(), $error));
        $exceptions->map(ProveedorNoEncontrado::class, fn (ProveedorNoEncontrado $error): NotFoundHttpException => new NotFoundHttpException($error->getMessage(), $error));
        $exceptions->dontReport([IdentificacionDuplicada::class, IdentificacionProveedorDuplicada::class]);
        $exceptions->render(function (IdentificacionDuplicada|IdentificacionProveedorDuplicada $error, Request $request): JsonResponse|RedirectResponse {
            if ($request->is('api/*') || $request->expectsJson()) {
                return response()->json(['message' => $error->getMessage()], 409);
            }

            return back()->withInput()->withErrors(['identificacion' => $error->getMessage()]);
        });
        $exceptions->shouldRenderJsonWhen(
            fn (Request $request) => $request->is('api/*') || $request->expectsJson(),
        );
    })->create();
