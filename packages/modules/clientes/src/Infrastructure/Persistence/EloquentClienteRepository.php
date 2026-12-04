<?php

namespace Aitrol\Clientes\Infrastructure\Persistence;

use Aitrol\Clientes\Domain\ClienteNoEncontrado;
use Aitrol\Clientes\Domain\Entities\Cliente;
use Aitrol\Clientes\Domain\IdentificacionDuplicada;
use Aitrol\Clientes\Domain\Repositories\ClienteRepository;
use Aitrol\Clientes\Domain\ValueObjects\IdentificacionFiscal;
use Aitrol\Clientes\Domain\ValueObjects\TipoIdentificacion;
use App\Models\Persona;
use App\Services\EmpresaActiva;
use App\Services\PaginacionDirectoriosRust;
use Illuminate\Database\Eloquent\Builder;
use Illuminate\Database\UniqueConstraintViolationException;

final class EloquentClienteRepository implements ClienteRepository
{
    public function eliminar(int $id): void
    {
        app(EmpresaActiva::class)->transaccion(function () use ($id): void {
            $cliente = ClienteModel::query()->find($id) ?? throw new ClienteNoEncontrado('Cliente no encontrado.');
            $cliente->delete();
        });
    }

    public function buscar(int $id): ?Cliente
    {
        $model = ClienteModel::query()->with('persona')->find($id);

        return $model === null ? null : $this->entidad($model);
    }

    public function listar(?string $busqueda, int $pagina, int $porPagina): array
    {
        $paginaRust = app(PaginacionDirectoriosRust::class)->paginar(
            ClienteModel::query()->with('persona'), 'clientes', $busqueda, $pagina, $porPagina,
        );
        if ($paginaRust !== null) {
            return ['items' => array_map($this->entidad(...), $paginaRust['items']), 'total' => $paginaRust['total']];
        }

        $query = ClienteModel::query()->with('persona')
            ->join('personas', 'personas.id', '=', 'erp_clientes.id_persona');
        if ($busqueda !== null && $busqueda !== '') {
            $patron = '%'.$busqueda.'%';
            $query->where(fn (Builder $query): Builder => $query
                ->whereLike('personas.nombre', $patron)
                ->orWhereLike('personas.apellido', $patron)
                ->orWhereLike('personas.identificacion', $patron)
                ->orWhereLike('personas.email', $patron)
                ->orWhereRaw("LOWER(CONCAT(personas.nombre, ' ', COALESCE(personas.apellido, ''))) LIKE LOWER(?)", [$patron]));
        }

        $resultados = $query->orderBy('personas.nombre')
            ->orderBy('personas.apellido')->orderBy('erp_clientes.id')
            ->paginate($porPagina, ['erp_clientes.*'], 'page', $pagina);

        return [
            'items' => array_map($this->entidad(...), $resultados->items()),
            'total' => $resultados->total(),
        ];
    }

    public function guardar(Cliente $cliente): Cliente
    {
        try {
            return app(EmpresaActiva::class)->transaccion(function () use ($cliente): Cliente {
                $model = $cliente->id === null
                    ? new ClienteModel
                    : (ClienteModel::query()->lockForUpdate()->find($cliente->id) ?? throw new ClienteNoEncontrado('Cliente no encontrado.'));
                $documento = ['id_tipo_identificacion' => $cliente->identificacion->tipo->idCatalogo(), 'identificacion' => $cliente->identificacion->numero];
                $persona = Persona::buscarOCrearConBloqueo($documento, ['nombre' => $cliente->nombre]);

                $perfil = $cliente->perfil;
                if (isset($perfil['nombres'])) {
                    $persona->nombre = $perfil['nombres'];
                    if (array_key_exists('apellidos', $perfil)) {
                        $persona->apellido = $perfil['apellidos'];
                    }
                } elseif ($cliente->nombre !== $persona->nombreCompleto()) {
                    $persona->nombre = $cliente->nombre;
                    $persona->apellido = null;
                }

                $contacto = ['email' => $cliente->email, 'telefono' => $cliente->telefono, 'direccion' => $cliente->direccion];
                $contacto = array_intersect_key($perfil, $contacto) + array_filter($contacto, fn ($valor): bool => $valor !== null);
                $camposPersona = array_flip(array_keys(Persona::reglasPerfil()));
                $persona->fill($documento + $contacto + array_intersect_key($perfil, $camposPersona))->save();
                $model->persona()->associate($persona);
                $model->fill([
                    'activo' => $cliente->activo,
                    'perfil' => array_diff_key(array_replace($model->perfil ?? [], $perfil),
                        $camposPersona + array_flip(['nombres', 'apellidos', 'email', 'telefono', 'direccion'])),
                ])->save();

                return $this->entidad($model);
            });
        } catch (UniqueConstraintViolationException $exception) {
            throw new IdentificacionDuplicada('Ya existe un cliente o una persona con esta identificación.', previous: $exception);
        }
    }

    public function vincular(Cliente $cliente): Cliente
    {
        return app(EmpresaActiva::class)->transaccion(function () use ($cliente): Cliente {
            $documento = ['id_tipo_identificacion' => $cliente->identificacion->tipo->idCatalogo(), 'identificacion' => $cliente->identificacion->numero];
            $existente = ClienteModel::withTrashed()->with('persona')
                ->whereHas('persona', fn (Builder $consulta): Builder => $consulta->where($documento))
                ->lockForUpdate()->first();
            if ($existente !== null) {
                if (! $existente->activo || $existente->trashed()) {
                    throw new IdentificacionDuplicada('Esta persona ya tiene una ficha de cliente inactiva o eliminada. Revisa la ficha antes de facturar.');
                }

                return $this->entidad($existente);
            }

            $persona = Persona::buscarOCrearConBloqueo($documento, [
                'nombre' => $cliente->perfil['nombres'] ?? $cliente->nombre,
                'apellido' => $cliente->perfil['apellidos'] ?? null,
                'email' => $cliente->email, 'telefono' => $cliente->telefono, 'direccion' => $cliente->direccion,
            ] + array_intersect_key($cliente->perfil, Persona::reglasPerfil()));
            $modelo = new ClienteModel(['activo' => true]);
            $modelo->persona()->associate($persona);
            $modelo->save();

            return $this->entidad($modelo);
        });
    }

    private function entidad(ClienteModel $model): Cliente
    {
        $persona = $model->persona;

        return new Cliente(
            (int) $model->getKey(),
            new IdentificacionFiscal(
                TipoIdentificacion::desdeCatalogo((int) $persona->id_tipo_identificacion),
                $persona->identificacion,
            ),
            $persona->nombreCompleto(),
            $persona->email,
            $persona->telefono,
            $persona->direccion,
            $model->activo,
            $model->id_persona,
            ['nombres' => $persona->nombre, 'apellidos' => $persona->apellido] + $persona->perfil() + ($model->perfil ?? []),
            $model->only(['id_usuario_creacion', 'id_usuario_modificacion', 'created_at', 'updated_at']),
        );
    }
}
