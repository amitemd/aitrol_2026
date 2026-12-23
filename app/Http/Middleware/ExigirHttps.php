<?php

namespace App\Http\Middleware;

use Closure;
use Illuminate\Http\Request;
use Illuminate\Support\Facades\URL;
use Symfony\Component\HttpFoundation\Response;

final class ExigirHttps
{
    public function handle(Request $request, Closure $next): Response
    {
        $url = (string) config('app.url');
        $host = parse_url($url, PHP_URL_HOST);
        $esDominioSeguro = parse_url($url, PHP_URL_SCHEME) === 'https'
            && is_string($host) && strcasecmp($request->getHost(), $host) === 0;
        URL::forceScheme($esDominioSeguro ? 'https' : null);
        URL::useOrigin($esDominioSeguro ? rtrim($url, '/') : null);

        if (! config('seguridad.exigir_https') || $request->isSecure()) {
            return $next($request);
        }

        if ($request->is('api/*') || ! in_array($request->method(), ['GET', 'HEAD'], true)) {
            return response('Usa HTTPS para acceder a Aitrol.', 403);
        }

        if (parse_url($url, PHP_URL_SCHEME) !== 'https' || ! parse_url($url, PHP_URL_HOST)) {
            return response('Configura la URL HTTPS de Aitrol.', 503);
        }

        $destino = rtrim($url, '/').'/'.ltrim($request->getPathInfo(), '/');
        if ($request->getQueryString() !== null) {
            $destino .= '?'.$request->getQueryString();
        }

        return redirect()->away($destino, 308);
    }
}
