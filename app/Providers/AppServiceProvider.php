<?php

namespace App\Providers;

use App\Aitrol\ConexionPostgresql;
use App\Http\Middleware\RegistrarAuditoria;
use App\Models\TokenAcceso;
use App\Models\User;
use App\Services\AuditoriaListado;
use App\Services\MotorRust;
use App\Services\ProveedorUsuariosRust;
use App\Services\TrazaAuditoria;
use Illuminate\Auth\Events\Logout;
use Illuminate\Auth\Notifications\ResetPassword;
use Illuminate\Cache\RateLimiting\Limit;
use Illuminate\Contracts\Auth\CanResetPassword;
use Illuminate\Database\Connection;
use Illuminate\Database\Events\QueryExecuted;
use Illuminate\Http\Middleware\TrustProxies;
use Illuminate\Http\Request;
use Illuminate\Log\Events\MessageLogged;
use Illuminate\Notifications\Messages\MailMessage;
use Illuminate\Pagination\Paginator;
use Illuminate\Support\Facades\Auth;
use Illuminate\Support\Facades\Event;
use Illuminate\Support\Facades\RateLimiter;
use Illuminate\Support\Facades\View;
use Illuminate\Support\ServiceProvider;
use Illuminate\Support\Str;
use Laravel\Sanctum\Sanctum;

class AppServiceProvider extends ServiceProvider
{
    /**
     * Register any application services.
     */
    public function register(): void
    {
        Connection::resolverFor('pgsql', static fn (mixed $pdo, string $base, string $prefijo, array $opciones): ConexionPostgresql => new ConexionPostgresql(
            $pdo, $base, $prefijo, $opciones,
        ));
    }

    /**
     * Bootstrap any application services.
     */
    public function boot(): void
    {
        Paginator::useBootstrapFive();
        View::composer([
            'inventarios::listado-registros', 'contabilidad::index', 'activos-fijos::index', 'caja-bancos::index',
            'comercial::index', 'tributario::index', 'clientes::index', 'proveedores::index',
            'configuracion::roles', 'contabilidad::detalle', 'configuracion.sucursales',
        ], AuditoriaListado::class);
        TrustProxies::at(config('seguridad.proxies', []));
        $this->limitesDeAcceso();
        Auth::provider('usuarios-activos', fn ($app, $config) => (new ProveedorUsuariosRust($app['hash'], $config['model'], $app->make(MotorRust::class)))
            ->withQuery(fn ($consulta) => $consulta->where('activo', true)));
        Event::listen(MessageLogged::class, RegistrarAuditoria::registrarMensaje(...));
        Event::listen(Logout::class, RegistrarAuditoria::registrarSalida(...));
        Event::listen(QueryExecuted::class, TrazaAuditoria::registrarConsulta(...));
        Sanctum::usePersonalAccessTokenModel(TokenAcceso::class);
        Sanctum::authenticateAccessTokensUsing(fn ($token, bool $valido): bool => $valido && $token->tokenable instanceof User && $token->tokenable->activo && ! $token->tokenable->debe_cambiar_clave);
        ResetPassword::toMailUsing(function (CanResetPassword $usuario, string $token): MailMessage {
            $ruta = route('password.reset', [
                'token' => $token,
                'email' => $usuario->getEmailForPasswordReset(),
            ], absolute: false);

            $enlace = rtrim((string) config('app.url'), '/').$ruta;
            if ($usuario instanceof User && $usuario->debe_cambiar_clave) {
                return (new MailMessage)
                    ->subject('Configura tu acceso a Aitrol')
                    ->greeting('Bienvenido a Aitrol')
                    ->line('Usuario de acceso: '.$usuario->email)
                    ->action('Crear contraseña', $enlace)
                    ->line('El enlace es de un solo uso y vence en '.config('auth.passwords.users.expire').' minutos.');
            }

            return (new MailMessage)
                ->subject('Recupera tu acceso a Aitrol')
                ->greeting('Recuperación de contraseña')
                ->line('Recibimos una solicitud para cambiar la contraseña de tu cuenta.')
                ->action('Cambiar contraseña', $enlace)
                ->line('Si no solicitaste el cambio, puedes ignorar este mensaje.');
        });
    }

    private function limitesDeAcceso(): void
    {
        foreach ([
            'inicio-sesion' => [6, 6],
            'solicitar-clave' => [5, 4],
            'restablecer-clave' => [6, 6],
        ] as $nombre => [$porIp, $porCuenta]) {
            RateLimiter::for($nombre, function (Request $request) use ($porIp, $porCuenta): array {
                $limites = [Limit::perMinute($porIp)->by('ip:'.$request->ip())];
                $email = $request->input('email');
                if (is_string($email) && strlen($email) <= 255 && filter_var($email, FILTER_VALIDATE_EMAIL)) {
                    $limites[] = Limit::perMinute($porCuenta)->by('cuenta:'.hash('sha256', Str::lower($email)));
                }

                return $limites;
            });
        }
    }
}
