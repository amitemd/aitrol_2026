<?php

namespace Aitrol\Configuracion\Infrastructure\Http;

use Aitrol\Ambulatorio\Infrastructure\Persistence\CatalogosAgendaSql;
use Aitrol\Clientes\Domain\ValueObjects\IdentificacionFiscal;
use Aitrol\Clientes\Domain\ValueObjects\TipoIdentificacion;
use App\Models\Persona;
use App\Models\User;
use App\Services\CorreoDeAcceso;
use App\Services\EmpresaActiva;
use Illuminate\Contracts\View\View;
use Illuminate\Database\UniqueConstraintViolationException;
use Illuminate\Http\JsonResponse;
use Illuminate\Http\RedirectResponse;
use Illuminate\Http\Request;
use Illuminate\Support\Facades\Password;
use Illuminate\Support\Facades\Storage;
use Illuminate\Support\Str;
use Illuminate\Validation\Rule;
use Illuminate\Validation\ValidationException;
use InvalidArgumentException;
use RuntimeException;
use Symfony\Component\HttpFoundation\StreamedResponse;

final class UsuarioController
{
    private const FOTO_MAX_MB = 10;

    public function __construct(
        private readonly EmpresaActiva $empresaActiva,
        private readonly CorreoDeAcceso $correo,
        private readonly CatalogosAgendaSql $catalogos,
    ) {}

    public function index(Request $request): View|JsonResponse
    {
        $datos = $request->validate(['q' => ['nullable', 'string', 'max:160'], 'page' => ['sometimes', 'integer', 'min:1', 'max:1000000']]);
        $consulta = User::query()->where('id_empresa', $this->empresaActiva->id())
            ->select(['id', 'id_persona', 'name', 'email', 'is_admin', 'activo', 'debe_cambiar_clave'])->with('persona');
        $busqueda = $datos['q'] ?? '';
        if ($busqueda !== '') {
            $consulta->where(fn ($query) => $query->whereLike('name', '%'.$busqueda.'%')->orWhereLike('email', '%'.$busqueda.'%'));
        }
        $usuarios = $consulta->orderBy('name')->orderBy('id')->paginate(20)->appends(['q' => $busqueda]);

        if ($request->routeIs('api.*')) {
            return UsuarioResource::collection($usuarios)->response()->header('Cache-Control', 'no-store');
        }

        return view('configuracion::usuarios', ['usuarios' => $usuarios]);
    }

    public function edit(User $usuario): View
    {
        $this->empresaActiva->verificar($usuario);

        return $this->formulario($usuario->load('persona'));
    }

    public function detalle(User $usuario): View
    {
        $this->empresaActiva->verificar($usuario);

        return view('partials.detalle-ficha-simple', [
            'titulo' => 'Detalle de usuario',
            'volver' => route('configuracion.usuarios.index'),
            'fotoUrl' => $usuario->foto && Storage::disk('local')->exists($usuario->foto)
                ? route('configuracion.usuarios.foto', $usuario)
                : null,
            'campos' => [
                'Nombre' => $usuario->name, 'Correo electrónico' => $usuario->email,
                'Tipo de cuenta' => $usuario->is_admin ? 'Administrador' : 'Usuario',
                'Estado' => $usuario->activo ? 'Activo' : 'Inactivo',
                'Identificación' => $usuario->persona?->identificacion, 'Teléfono' => $usuario->persona?->telefono,
            ],
        ]);
    }

    public function create(): View
    {
        return $this->formulario(new User);
    }

    private function formulario(User $usuario): View
    {
        $limiteFoto = self::FOTO_MAX_MB * 1024 * 1024;
        $limiteSubida = ini_parse_quantity((string) ini_get('upload_max_filesize'));
        $limitePeticion = ini_parse_quantity((string) ini_get('post_max_size'));

        if ($limiteSubida > 0) {
            $limiteFoto = min($limiteFoto, $limiteSubida);
        }
        if ($limitePeticion > 0) {
            $limiteFoto = min($limiteFoto, max(1, $limitePeticion - 64 * 1024));
        }

        return view('configuracion::usuario', [
            'usuario' => $usuario, 'tipos' => TipoIdentificacion::cases(),
            'limiteFotoMb' => $limiteFoto / (1024 * 1024),
            'especialidadesAmbulatorias' => $this->catalogos->consulta($this->empresaActiva->id())
                ->where('campo', 'especialidad')->orderBy('nombre')->pluck('nombre', 'id'),
        ]);
    }

    public function store(Request $request): RedirectResponse|JsonResponse
    {
        return $this->guardar($request, new User);
    }

    public function reenviarInvitacion(Request $request, User $usuario): RedirectResponse|JsonResponse
    {
        $this->empresaActiva->verificar($usuario);
        abort_if($usuario->is_admin || ! $usuario->debe_cambiar_clave, 409, 'La cuenta no tiene una invitación pendiente.');

        $mensaje = $this->correo->invitar($usuario);

        return $request->expectsJson() || $request->routeIs('api.*')
            ? response()->json(['message' => $mensaje])->header('Cache-Control', 'no-store')
            : to_route('configuracion.usuarios.index')->with('estado', $mensaje);
    }

    public function show(User $usuario): JsonResponse
    {
        $this->empresaActiva->verificar($usuario);

        return (new UsuarioResource($usuario))->response()->header('Cache-Control', 'no-store');
    }

    public function foto(Request $request, User $usuario): StreamedResponse
    {
        $this->empresaActiva->verificar($usuario);
        abort_unless($request->user()->is_admin || $request->user()->is($usuario), 403);
        $disco = Storage::disk('local');
        abort_unless($usuario->foto && $disco->exists($usuario->foto), 404);

        return $disco->response($usuario->foto, headers: ['Cache-Control' => 'private, no-store', 'X-Content-Type-Options' => 'nosniff']);
    }

    public function update(Request $request, User $usuario): RedirectResponse|JsonResponse
    {
        $this->empresaActiva->verificar($usuario);
        abort_if($request->routeIs('api.*') && $usuario->is_admin, 403, 'Edita las cuentas administradoras desde Configuración.');

        return $this->guardar($request, $usuario);
    }

    private function guardar(Request $request, User $usuario): RedirectResponse|JsonResponse
    {
        $esNuevo = ! $usuario->exists;
        if (is_string($request->input('email'))) {
            $request->merge(['email' => Str::lower($request->input('email'))]);
        }

        $datos = $request->validate([
            'name' => ['required_without_all:nombres,primer_nombre', 'nullable', 'string', 'max:255'],
            'nombres' => ['nullable', 'string', 'max:255'],
            'apellidos' => ['nullable', 'string', 'max:100'],
            'email' => ['required', 'string', 'email:filter', 'max:255', Rule::unique(User::class)->ignore($usuario)],
            'email_contacto' => ['nullable', 'email:filter', 'max:255'],
            'telefono' => ['nullable', 'string', 'max:100'],
            'direccion' => ['nullable', 'string', 'max:255'],
            'foto' => [Rule::excludeIf($request->routeIs('api.*')), 'nullable', 'image', 'mimes:jpg,jpeg,png,webp', 'max:'.(self::FOTO_MAX_MB * 1024)],
            'activo' => [Rule::excludeIf($request->routeIs('api.*')), 'sometimes', 'required', 'boolean'],
            'id_especialidad_ambulatoria' => [Rule::excludeIf($request->routeIs('api.*')), 'nullable', 'integer',
                Rule::exists('amb_catalogos_agenda', 'id')->where('id_empresa', $this->empresaActiva->id())->where('campo', 'especialidad')],
            ...Persona::reglasPerfil(),
            'tipo_identificacion' => ['exclude_if:identificacion,null', 'required_with:identificacion', 'nullable', Rule::enum(TipoIdentificacion::class)],
            'identificacion' => ['nullable', 'string', 'max:30'],
        ], [
            'foto.uploaded' => 'No se pudo recibir la foto. Verifica el límite de carga del servidor o selecciona una imagen más ligera.',
            'foto.image' => 'Selecciona una imagen válida.',
            'foto.mimes' => 'La foto debe tener formato JPG, PNG o WebP.',
            'foto.max' => 'La foto debe pesar como máximo '.self::FOTO_MAX_MB.' MB.',
        ]);

        $datos = Persona::normalizarNombre($datos);
        $identificacion = null;
        if (! $request->routeIs('api.*') && isset($datos['identificacion'])) {
            try {
                $identificacion = new IdentificacionFiscal(TipoIdentificacion::from($datos['tipo_identificacion']), $datos['identificacion']);
            } catch (InvalidArgumentException $exception) {
                throw ValidationException::withMessages(['identificacion' => $exception->getMessage()]);
            }
        }

        $nombre = isset($datos['nombres']) ? trim($datos['nombres'].' '.($datos['apellidos'] ?? '')) : $datos['name'];
        if (mb_strlen($nombre) > 255) {
            throw ValidationException::withMessages(['nombres' => 'El nombre completo debe tener hasta 255 caracteres.']);
        }

        $fotoNueva = null;
        $fotoAnterior = null;
        $enviarInvitacion = false;
        $guardado = false;
        $disco = Storage::disk('local');
        try {
            $actor = $request->user();
            $usuario = $this->empresaActiva->transaccion(function () use ($usuario, $datos, $identificacion, $nombre, $esNuevo, $actor, &$fotoNueva, &$fotoAnterior, &$enviarInvitacion): User {
                $cuenta = $esNuevo ? $usuario : User::query()->lockForUpdate()->findOrFail($usuario->id);
                if ($cuenta->exists && $cuenta->email !== $datos['email']) {
                    abort_if($cuenta->is_admin_global && ! $actor->is_admin_global, 403);
                    Password::deleteToken($cuenta);
                    $enviarInvitacion = $cuenta->debe_cambiar_clave && ! $cuenta->is_admin;
                }
                if (array_key_exists('activo', $datos) && $cuenta->activo !== (bool) $datos['activo']) {
                    if ($actor->is($cuenta) || ($cuenta->is_admin_global && ! $actor->is_admin_global)) {
                        throw ValidationException::withMessages(['activo' => 'No puedes cambiar el estado de esta cuenta.']);
                    }
                    $cuenta->activo = (bool) $datos['activo'];
                    if ($cuenta->activo && $cuenta->debe_cambiar_clave && ! $cuenta->is_admin) {
                        $enviarInvitacion = true;
                    }
                    if (! $cuenta->activo && $cuenta->exists) {
                        $cuenta->tokens()->delete();
                        $cuenta->setRememberToken(Str::random(60));
                    }
                }
                $persona = $cuenta->persona()->lockForUpdate()->first();
                $perfilAnterior = $persona;

                if ($identificacion !== null) {
                    $documento = ['id_tipo_identificacion' => $identificacion->tipo->idCatalogo(), 'identificacion' => $identificacion->numero];
                    if ($persona?->identificacion !== null && ($persona->identificacion !== $documento['identificacion'] || (int) $persona->id_tipo_identificacion !== $documento['id_tipo_identificacion'])) {
                        throw ValidationException::withMessages(['identificacion' => 'La cuenta ya está vinculada a una identificación.']);
                    }
                    $personaEncontrada = match (true) {
                        $persona === null => Persona::buscarOCrearConBloqueo($documento, ['nombre' => $nombre]),
                        $persona->identificacion !== null => $persona,
                        default => Persona::query()->where($documento)->lockForUpdate()->first(),
                    };
                    if ($personaEncontrada !== null && User::query()->where('id_empresa', $this->empresaActiva->id())->where('id_persona', $personaEncontrada->id)
                        ->when(! $esNuevo, fn ($consulta) => $consulta->whereKeyNot($cuenta->id))->exists()) {
                        throw ValidationException::withMessages(['identificacion' => 'Esta persona ya tiene una cuenta de usuario.']);
                    }
                    $persona = $personaEncontrada ?? ($persona ?? new Persona(['nombre' => $nombre]))->fill($documento);
                }

                $persona ??= new Persona(['nombre' => $nombre, 'email' => $datos['email']]);
                $vinculaPersonaExistente = $persona->exists && $persona->id !== $perfilAnterior?->id;
                if (isset($datos['nombres']) && (! $vinculaPersonaExistente
                    || $datos['nombres'] !== $perfilAnterior?->nombre || ($datos['apellidos'] ?? null) !== $perfilAnterior?->apellido)) {
                    $persona->nombre = $datos['nombres'];
                    $persona->apellido = $datos['apellidos'] ?? null;
                } elseif (! $vinculaPersonaExistente && $cuenta->name !== $nombre) {
                    $persona->nombre = $nombre;
                    $persona->apellido = null;
                }
                $extras = array_keys(Persona::reglasPerfil());
                $camposPerfil = ['email_contacto' => 'email', 'telefono' => 'telefono', 'direccion' => 'direccion'] + array_combine($extras, $extras);
                $perfilAnteriorDatos = $perfilAnterior?->perfil() ?? [];
                foreach ($camposPerfil as $campo => $columna) {
                    $anterior = $perfilAnteriorDatos[$columna] ?? $perfilAnterior?->{$columna};
                    if (array_key_exists($campo, $datos) && (! $vinculaPersonaExistente || $datos[$campo] !== $anterior)) {
                        $persona->{$columna} = $datos[$campo];
                    }
                }
                $persona->save();

                $cuenta->persona()->associate($persona);
                $cuenta->fill(['name' => $nombre, 'email' => $datos['email']]);
                if ($esNuevo) {
                    $cuenta->id_empresa = $this->empresaActiva->id();
                    $cuenta->password = Str::random(64);
                    $cuenta->debe_cambiar_clave = true;
                }
                if ($cuenta->isDirty('email')) {
                    $cuenta->email_verified_at = null;
                    $cuenta->setRememberToken(Str::random(60));
                }
                if (isset($datos['foto'])) {
                    $fotoAnterior = $cuenta->foto;
                    $fotoNueva = $datos['foto']->store('usuarios/fotos', 'local') ?: throw new RuntimeException('No se pudo guardar la foto.');
                    $cuenta->foto = $fotoNueva;
                }
                if (array_key_exists('id_especialidad_ambulatoria', $datos)) {
                    $cuenta->id_especialidad_ambulatoria = $datos['id_especialidad_ambulatoria'];
                }
                $cuenta->save();

                return $cuenta;
            }, intentos: 1);
            $guardado = true;
        } catch (UniqueConstraintViolationException $exception) {
            $restriccion = (string) ($exception->errorInfo[2] ?? '');
            if ($identificacion !== null && str_contains($restriccion, 'id_persona')) {
                throw ValidationException::withMessages(['identificacion' => 'Esta persona ya tiene una cuenta de usuario.']);
            }
            if ($identificacion !== null && str_contains($restriccion, 'personas')) {
                throw ValidationException::withMessages(['identificacion' => 'Ya existe una persona con esa identificación. Vuelve a guardar para vincularla.']);
            }

            throw ValidationException::withMessages(['email' => 'Ya existe una cuenta con ese correo.']);
        } finally {
            if (! $guardado && $fotoNueva !== null) {
                $disco->delete($fotoNueva);
            }
        }
        if ($fotoAnterior !== null) {
            $disco->delete($fotoAnterior);
        }

        $mensaje = $esNuevo ? 'Usuario creado.' : 'Usuario actualizado.';
        if ($esNuevo || $enviarInvitacion) {
            $mensaje .= ' '.$this->correo->invitar($usuario);
        }
        $avatar = $fotoNueva !== null && $actor->is($usuario)
            ? route('configuracion.usuarios.foto', ['usuario' => $usuario, 'v' => hash('sha256', $fotoNueva)], absolute: false)
            : null;
        if ($request->expectsJson() || $request->routeIs('api.*')) {
            return (new UsuarioResource($usuario))->additional([
                'message' => $mensaje,
                ...($avatar ? ['avatarActualizado' => $avatar] : []),
            ])
                ->response()->setStatusCode($esNuevo ? 201 : 200)->header('Cache-Control', 'no-store');
        }

        return to_route('configuracion.usuarios.index')->with(['estado' => $mensaje, 'avatarActualizado' => $avatar]);
    }
}
