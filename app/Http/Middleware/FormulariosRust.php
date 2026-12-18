<?php

namespace App\Http\Middleware;

use App\Services\EmpresaActiva;
use Closure;
use Illuminate\Http\Request;
use Illuminate\Support\Facades\DB;
use Illuminate\Support\Facades\Process;
use RuntimeException;
use Symfony\Component\HttpFoundation\Response;

final class FormulariosRust
{
    public function __construct(private readonly EmpresaActiva $empresa) {}

    /** @param Closure(Request): Response $next */
    public function handle(Request $request, Closure $next): Response
    {
        $binario = $this->binario();
        $conexion = DB::connection();
        $config = $conexion->getConfig();
        if (! $binario || ! in_array($conexion->getDriverName(), ['mysql', 'mariadb', 'pgsql'], true)
            || ! in_array($config['host'] ?? '', ['127.0.0.1', '::1', 'localhost'], true)
            || ! empty($config['unix_socket']) || ! empty($config['prefix']) || ! empty($config['options'])
            || isset($config['read']) || isset($config['write']) || ($config['search_path'] ?? 'public') !== 'public'
            || $conexion->transactionLevel() !== 0 || $request->isMethod('PUT')) {
            return $next($request);
        }

        // Conservar los formularios clásicos para operadores con permisos delegados.
        $usuario = $request->user();
        $empresa = $this->empresa->id();
        if (! ($usuario->is_admin && $usuario->is_admin_global)
            && ! $conexion->table('rol_usuario as ru')->join('roles as r', 'r.id', '=', 'ru.id_rol')
                ->where('ru.id_empresa', $empresa)->where('r.id_empresa', $empresa)
                ->where('ru.id_usuario', $usuario->getAuthIdentifier())->whereRaw("LOWER(TRIM(r.nombre)) = 'sistemas'")->exists()) {
            return $next($request);
        }

        // No se reenvían cookies, cabeceras de identidad ni parámetros de conexión del navegador.
        $cuerpo = $request->getContent();
        if (strlen($cuerpo) > 524288) {
            return response('El formulario supera el tamaño admitido.', 413);
        }
        $entrada = [
            'conexion' => [
                'DB_CONNECTION' => $conexion->getDriverName(),
                'DB_HOST' => $config['host'] === 'localhost' ? '127.0.0.1' : $config['host'],
                'DB_PORT' => (string) $config['port'],
                'DB_DATABASE' => $config['database'],
                'DB_USERNAME' => $config['username'],
                'DB_PASSWORD' => $config['password'] ?? '',
                'DB_SSLMODE' => $config['sslmode'] ?? 'prefer',
            ],
            'usuario' => (int) $usuario->getAuthIdentifier(),
            'empresa' => $empresa,
            'clave' => config('app.key'),
            'anteriores' => implode(',', config('app.previous_keys', [])),
            'ruta' => $request->getRequestUri(),
            'metodo' => $request->isMethod('HEAD') ? 'GET' : $request->method(),
            'json' => $request->wantsJson(),
            'entrada_json' => $request->isJson(),
            'cuerpo' => $cuerpo,
        ];
        try {
            $proceso = Process::path(base_path())->timeout(30)
                ->input(json_encode($entrada, JSON_THROW_ON_ERROR))
                ->run([$binario, 'formularios-web']);
        } catch (RuntimeException|\JsonException) {
            return $this->noDisponible();
        }

        // Una versión previa del binario aún no despacha este comando.
        if (! $proceso->successful() && str_contains($proceso->errorOutput(), 'Comando desconocido')) {
            return $next($request);
        }
        $resultado = json_decode($proceso->output(), true);
        if (! $proceso->successful() || ! is_int($resultado['estado'] ?? null) || ! is_string($resultado['contenido'] ?? null)) {
            return $this->noDisponible();
        }
        $estado = $resultado['estado'];
        $destino = $resultado['destino'] ?? null;
        if ($destino !== null) {
            if (! preg_match('~^/(?!/)[^\\\\\r\n]*$~D', $destino)) {
                return $this->noDisponible();
            }

            return redirect()->to($destino, $estado);
        }
        $html = $resultado['contenido'];
        if (str_starts_with($resultado['tipo'] ?? '', 'application/json')) {
            return response($html, $estado, ['Content-Type' => 'application/json', 'Cache-Control' => 'private, no-store']);
        }
        if ($html === '') {
            return response($estado === 403 ? 'No tienes permiso para este formulario.' : 'Formulario no disponible.', $estado);
        }
        if (! str_starts_with($resultado['tipo'] ?? '', 'text/html')) {
            return response($html, $estado, ['Content-Type' => 'text/plain; charset=UTF-8']);
        }
        $contenido = preg_replace_callback(
            '~<form\b[^>]*\bmethod="post" action="/(?:configuraciones/)?formularios-dinamicos[^"]*">~i',
            static fn (array $form): string => $form[0].csrf_field(), $html,
        );
        // El panel usa strict-dynamic. Autorizar exclusivamente los dos recursos del editor.
        $contenido = preg_replace_callback(
            '~<script src="/formularios-(?:dinamicos|lienzo)\.js\?v=\d+" defer>~',
            static fn (array $script): string => str_replace('<script ', '<script nonce="'.e($request->attributes->get('csp_nonce')).'" ', $script[0]),
            $contenido,
        );

        return response()->view('configuracion.formularios-rust', [
            'contenido' => $contenido,
            'titulo' => $request->routeIs('disenador-formularios.*') ? 'Diseñador de formularios' : 'Formularios publicados',
        ], $estado, ['Cache-Control' => 'private, no-store']);
    }

    private function binario(): ?string
    {
        if (! function_exists('proc_open')) {
            return null;
        }
        $configurado = config('app.rust_binario');
        if (is_string($configurado) && $configurado !== '') {
            return is_file($configurado) && is_executable($configurado) ? $configurado : null;
        }
        foreach (['/usr/local/bin/aitrol', '/usr/local/bin/aitrol-rust'] as $archivo) {
            if (is_file($archivo) && is_executable($archivo)) {
                return $archivo;
            }
        }

        return null;
    }

    private function noDisponible(): Response
    {
        return response('No se pudo ejecutar el diseñador. Verifica la versión del binario Aitrol Rust y su conexión local.', 503);
    }
}
