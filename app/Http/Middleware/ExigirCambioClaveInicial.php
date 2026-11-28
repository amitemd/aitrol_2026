<?php

namespace App\Http\Middleware;

use Closure;
use Illuminate\Http\Request;
use Symfony\Component\HttpFoundation\Response;

class ExigirCambioClaveInicial
{
    /**
     * Handle an incoming request.
     *
     * @param  Closure(Request): (Response)  $next
     */
    public function handle(Request $request, Closure $next): Response
    {
        if ($request->user()?->debe_cambiar_clave
            && ! $request->routeIs('password.initial', 'password.initial.update', 'idioma.actualizar', 'logout')) {
            if ($request->expectsJson()) {
                abort(403, 'Debes establecer una nueva contraseña para continuar.');
            }

            return to_route('password.initial');
        }

        return $next($request);
    }
}
