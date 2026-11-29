<?php

namespace App\Services;

use Aitrol\Configuracion\Application\MenuService;
use Aitrol\Configuracion\Domain\OpcionMenu;
use App\Models\User;
use Illuminate\Database\Query\Builder;
use Illuminate\Support\Facades\DB;
use Illuminate\Support\Facades\Route;
use Illuminate\Support\Facades\Schema;

final readonly class MenuLateral
{
    public function __construct(private MenuService $menu, private Accesos $accesos) {}

    /** @return array<int, list<OpcionMenu>> */
    public function navegacion(User $usuario): array
    {
        $enConfiguracion = $usuario->empresa?->configuracion_inicial_pendiente ?? false;

        return $this->menu->navegacion(
            $usuario->can('administrar-configuracion'),
            fn (string $ruta): bool => ! in_array($ruta, ['ambulatorio.index', 'hospitalizacion.index'], true) && Route::has($ruta) && (! $enConfiguracion || EstadoConfiguracionInicial::permiteRuta($ruta))
                && $this->accesos->muestra($usuario, $ruta),
            ocultarGruposVacios: $enConfiguracion,
        );
    }

    public function personalizable(User $usuario): bool
    {
        return $usuario->id_empresa !== null && $usuario->empresa !== null && ! $usuario->empresa->configuracion_inicial_pendiente
            && Schema::hasTable('menu_preferencias');
    }

    /**
     * @param  list<OpcionMenu>  $opciones
     * @return list<OpcionMenu>
     */
    public function ordenar(User $usuario, array $opciones): array
    {
        $guardado = json_decode($this->preferencia($usuario)->value('orden') ?? '[]', true, flags: JSON_THROW_ON_ERROR);
        $porId = array_column($opciones, null, 'id');
        $orden = array_unique([...array_intersect($guardado, array_keys($porId)), ...array_keys($porId)]);

        return array_values(array_map(fn (int $id): OpcionMenu => $porId[$id], $orden));
    }

    /** @param list<int> $orden */
    public function guardar(User $usuario, array $orden): void
    {
        if ($orden === []) {
            $this->preferencia($usuario)->delete();

            return;
        }

        DB::table('menu_preferencias')->upsert([[
            'id_empresa' => $usuario->id_empresa,
            'id_usuario' => $usuario->id,
            'orden' => json_encode($orden, JSON_THROW_ON_ERROR),
        ]], ['id_empresa', 'id_usuario'], ['orden']);
    }

    private function preferencia(User $usuario): Builder
    {
        return DB::table('menu_preferencias')->where('id_empresa', $usuario->id_empresa)->where('id_usuario', $usuario->id);
    }
}
