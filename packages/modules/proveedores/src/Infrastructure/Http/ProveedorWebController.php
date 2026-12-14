<?php

namespace Aitrol\Proveedores\Infrastructure\Http;

use Aitrol\Clientes\Domain\ValueObjects\TipoIdentificacion;
use Aitrol\Proveedores\Application\UseCases\ProveedoresService;
use Aitrol\Proveedores\Infrastructure\Persistence\ArchivosProveedor;
use App\Models\Persona;
use Illuminate\Contracts\View\View;
use Illuminate\Http\JsonResponse;
use Illuminate\Http\RedirectResponse;
use Illuminate\Http\Request;
use Illuminate\Support\Facades\Gate;
use Illuminate\Validation\Rule;
use Symfony\Component\HttpFoundation\StreamedResponse;

final readonly class ProveedorWebController
{
    public function __construct(private ProveedoresService $proveedores, private ArchivosProveedor $archivos) {}

    public function index(ListarProveedoresRequest $request): View
    {
        return view('proveedores::index', [
            'proveedores' => $request->paginar($this->proveedores),
        ]);
    }

    public function create(Request $request): View
    {
        $precarga = $request->validate([
            'tipo_identificacion' => ['nullable', Rule::enum(TipoIdentificacion::class)],
            'identificacion' => ['nullable', 'string', 'max:30', 'regex:/\A[A-Za-z0-9-]+\z/'],
            'nombres' => ['nullable', 'string', 'max:160'],
        ]);
        if (isset($precarga['tipo_identificacion'], $precarga['identificacion'])) {
            $persona = Persona::query()
                ->where('id_tipo_identificacion', TipoIdentificacion::from($precarga['tipo_identificacion'])->idCatalogo())
                ->where('identificacion', strtoupper($precarga['identificacion']))->first();
            if ($persona !== null) {
                $precarga = array_replace($precarga, $persona->perfil(), $persona->only('email', 'telefono', 'direccion'), [
                    'nombres' => $persona->nombre, 'apellidos' => $persona->apellido,
                ]);
            }
        }

        return view('proveedores::form', ['proveedor' => null, 'tipos' => TipoIdentificacion::cases(), 'precarga' => $precarga]);
    }

    public function edit(int $proveedor): View
    {
        return view('proveedores::form', [
            'proveedor' => $this->proveedores->consultar($proveedor),
            'tipos' => TipoIdentificacion::cases(),
        ] + $this->archivos->ficha($proveedor));
    }

    public function show(int $proveedor): View
    {
        $ficha = $this->proveedores->consultar($proveedor);

        return view('partials.detalle-ficha-simple', [
            'titulo' => 'Detalle de proveedor',
            'accionUrl' => Gate::allows('permiso', ['proveedores.reportes.cuentas-por-pagar', 'leer'])
                ? route('proveedores.estado-cuenta', $proveedor) : null,
            'accionTexto' => 'Estado de cuenta',
            'accionWorkspace' => 'proveedores.estado-cuenta.'.$proveedor,
            'volver' => route('proveedores.index'),
            'fotoUrl' => $this->archivos->ficha($proveedor)['tieneFoto'] ? route('proveedores.foto', $proveedor) : null,
            'campos' => [
                'Nombre' => $ficha->nombre, $ficha->identificacion->tipo->etiqueta() => $ficha->identificacion->numero,
                'Correo electrónico' => $ficha->email, 'Teléfono' => $ficha->telefono, 'Dirección' => $ficha->direccion,
                'Estado' => $ficha->activo ? 'Activo' : 'Inactivo',
            ],
        ]);
    }

    public function store(GuardarProveedorRequest $request): JsonResponse|RedirectResponse
    {
        $datos = $request->datos();
        $proveedor = $this->archivos->guardar(fn () => $this->proveedores->registrar($datos), $request->file('foto'), $request->file('adjuntos', []));

        if ($request->expectsJson()) {
            return (new ProveedorResource($proveedor))->additional(['message' => 'Proveedor registrado.'])->response()->setStatusCode(201);
        }

        return to_route('proveedores.index')->with('status', 'Proveedor registrado.');
    }

    public function update(GuardarProveedorRequest $request, int $proveedor): RedirectResponse|JsonResponse
    {
        $datos = $request->datos();
        $guardado = $this->archivos->guardar(fn () => $this->proveedores->actualizar($proveedor, $datos), $request->file('foto'), $request->file('adjuntos', []));

        if ($request->expectsJson()) {
            return (new ProveedorResource($guardado))->additional(['message' => 'Proveedor actualizado.'])->response();
        }

        return to_route('proveedores.index')->with('status', 'Proveedor actualizado.');
    }

    public function foto(int $proveedor): StreamedResponse
    {
        return $this->archivos->foto($proveedor);
    }

    public function destroy(Request $request, int $proveedor): JsonResponse|RedirectResponse
    {
        $this->proveedores->eliminar($proveedor);

        return $request->expectsJson()
            ? response()->json(['message' => 'Proveedor eliminado del listado.'])
            : to_route('proveedores.index')->with('status', 'Proveedor eliminado del listado.');
    }

    public function documento(int $proveedor, string $archivo): StreamedResponse
    {
        return $this->archivos->documento($proveedor, $archivo);
    }
}
