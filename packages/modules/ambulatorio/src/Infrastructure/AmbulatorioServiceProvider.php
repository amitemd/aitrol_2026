<?php

namespace Aitrol\Ambulatorio\Infrastructure;

use Aitrol\Ambulatorio\Domain\RepositorioAmbulatorio;
use Aitrol\Ambulatorio\Infrastructure\Persistence\RepositorioAmbulatorioSql;
use Illuminate\Support\ServiceProvider;

final class AmbulatorioServiceProvider extends ServiceProvider
{
    public function register(): void
    {
        $this->app->bind(RepositorioAmbulatorio::class, RepositorioAmbulatorioSql::class);
    }

    public function boot(): void
    {
        $modulo = dirname(__DIR__, 2);
        $this->loadRoutesFrom($modulo.'/routes/ambulatorio.php');
        $this->loadViewsFrom($modulo.'/resources/views', 'ambulatorio');
        $this->loadMigrationsFrom($modulo.'/database/migrations');
    }
}
