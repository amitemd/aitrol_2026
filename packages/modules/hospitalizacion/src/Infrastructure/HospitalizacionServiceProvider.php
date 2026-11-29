<?php

namespace Aitrol\Hospitalizacion\Infrastructure;

use Aitrol\Hospitalizacion\Domain\RepositorioEmergencia;
use Aitrol\Hospitalizacion\Domain\RepositorioHospitalario;
use Aitrol\Hospitalizacion\Infrastructure\Persistence\EmergenciaSql;
use Aitrol\Hospitalizacion\Infrastructure\Persistence\RepositorioHospitalarioSql;
use Illuminate\Support\ServiceProvider;

final class HospitalizacionServiceProvider extends ServiceProvider
{
    public function register(): void
    {
        $this->app->bind(RepositorioHospitalario::class, RepositorioHospitalarioSql::class);
        $this->app->bind(RepositorioEmergencia::class, EmergenciaSql::class);
    }

    public function boot(): void
    {
        $modulo = dirname(__DIR__, 2);
        $this->loadRoutesFrom($modulo.'/routes/hospitalizacion.php');
        $this->loadViewsFrom($modulo.'/resources/views', 'hospitalizacion');
        $this->loadMigrationsFrom($modulo.'/database/migrations');
    }
}
