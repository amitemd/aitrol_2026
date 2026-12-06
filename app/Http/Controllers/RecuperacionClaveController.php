<?php

namespace App\Http\Controllers;

use App\Models\User;
use App\Services\CorreoDeAcceso;
use Closure;
use Illuminate\Auth\Events\PasswordReset;
use Illuminate\Contracts\View\View;
use Illuminate\Http\RedirectResponse;
use Illuminate\Http\Request;
use Illuminate\Http\Response;
use Illuminate\Support\Facades\Auth;
use Illuminate\Support\Facades\Hash;
use Illuminate\Support\Facades\Password;
use Illuminate\Support\Str;
use Illuminate\Validation\Rules\Password as ReglaClave;
use Illuminate\Validation\ValidationException;
use Symfony\Component\Mailer\Exception\TransportExceptionInterface;

final class RecuperacionClaveController extends Controller
{
    public function __construct(private readonly CorreoDeAcceso $correo) {}

    public function create(Request $request): View|Response
    {
        if ($request->query('modo') === 'codigo') {
            return response()->view('auth.reset-password', [
                'token' => '',
                'email' => '',
                'usaCodigo' => true,
            ])->header('Cache-Control', 'no-store');
        }

        return view('auth.forgot-password', ['correoDisponible' => $this->correo->disponible()]);
    }

    public function store(Request $request): RedirectResponse
    {
        $datos = $request->validate([
            'email' => ['required', 'string', 'email:filter', 'max:255'],
        ]);

        if (! $this->correo->disponible()) {
            return back()->withInput()->withErrors([
                'email' => 'El servicio de recuperación por correo aún no está disponible.',
            ]);
        }

        try {
            Password::sendResetLink($datos);
        } catch (TransportExceptionInterface $exception) {
            report($exception);
        }

        return back()->with('status', 'Si existe una cuenta con ese correo, recibirás un enlace para cambiar la contraseña.');
    }

    public function edit(Request $request, string $token): Response
    {
        $email = $request->query('email');

        return response()->view('auth.reset-password', [
            'token' => $token,
            'email' => is_string($email) ? $email : '',
        ])->header('Cache-Control', 'no-store');
    }

    public function update(Request $request): RedirectResponse
    {
        $datos = $request->validate([
            'token' => ['required', 'string', 'max:255'],
            'email' => ['required', 'string', 'email:filter', 'max:255'],
            'password' => $this->reglasClave(),
        ], $this->mensajesClave());

        $usuarioActualizado = null;
        $resultado = (new User)->getConnection()->transaction(function () use ($datos, &$usuarioActualizado): string {
            User::query()->where('email', $datos['email'])->where('activo', true)->lockForUpdate()->first(['id']);

            return Password::reset($datos, function (User $usuario, string $clave) use (&$usuarioActualizado): void {
                $this->guardarClave($usuario, $clave);
                $usuarioActualizado = $usuario;
            });
        });

        if ($resultado !== Password::PasswordReset) {
            $usaCodigo = $request->query('modo') === 'codigo';

            return to_route('password.request', $usaCodigo ? ['modo' => 'codigo'] : [])->withErrors([
                'email' => $usaCodigo
                    ? 'El código es inválido o ha vencido. Solicita uno nuevo.'
                    : 'El enlace es inválido o ha vencido. Solicita uno nuevo.',
            ]);
        }

        event(new PasswordReset($usuarioActualizado));

        return to_route('dashboard')->with('status', 'Contraseña actualizada. Ya puedes iniciar sesión.');
    }

    public function mostrarCambioInicial(Request $request): View|RedirectResponse
    {
        return $request->user()->debe_cambiar_clave
            ? view('auth.cambio-inicial-clave')
            : to_route('dashboard');
    }

    public function cambiarInicial(Request $request): RedirectResponse
    {
        $usuario = $request->user();
        if (! $usuario->debe_cambiar_clave) {
            return to_route('dashboard');
        }

        $datos = $request->validate([
            'current_password' => ['bail', 'required', 'string', 'max:72', $this->validarBytes(), 'current_password:web'],
            'password' => $this->reglasClave(),
        ], $this->mensajesClave() + ['current_password.current_password' => 'La contraseña inicial es incorrecta.']);

        $cambiado = $usuario->getConnection()->transaction(function () use ($usuario, $datos): User {
            $cuenta = User::query()->where('activo', true)->lockForUpdate()->findOrFail($usuario->id);
            if (! $cuenta->debe_cambiar_clave || ! Hash::check($datos['current_password'], $cuenta->password)) {
                throw ValidationException::withMessages(['current_password' => 'La contraseña inicial ya cambió. Inicia sesión de nuevo.']);
            }
            $this->guardarClave($cuenta, $datos['password']);
            Password::deleteToken($cuenta);

            return $cuenta;
        });

        Auth::setUser($cambiado);
        $request->session()->regenerate(true);
        event(new PasswordReset($cambiado));

        return to_route('dashboard')->with('status', 'Contraseña actualizada.');
    }

    private function guardarClave(User $usuario, #[\SensitiveParameter] string $clave): void
    {
        if ($usuario->debe_cambiar_clave && Hash::check($clave, $usuario->password)) {
            throw ValidationException::withMessages(['password' => 'Elige una contraseña distinta de la inicial.']);
        }

        $usuario->password = $clave;
        $usuario->debe_cambiar_clave = false;
        $usuario->setRememberToken(Str::random(60));
        $usuario->save();
        $usuario->tokens()->delete();
    }

    private function reglasClave(): array
    {
        return ['bail', 'required', 'string', 'confirmed', ReglaClave::min(12)->max(72), $this->validarBytes()];
    }

    private function validarBytes(): Closure
    {
        return function (string $attribute, mixed $value, Closure $fail): void {
            if (is_string($value) && (strlen($value) > 72 || str_contains($value, "\0"))) {
                $fail('Utiliza una contraseña de hasta 72 bytes y sin caracteres nulos.');
            }
        };
    }

    private function mensajesClave(): array
    {
        return [
            'password.min' => 'La nueva contraseña debe tener al menos 12 caracteres.',
            'password.confirmed' => 'Las contraseñas no coinciden.',
        ];
    }
}
