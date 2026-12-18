<?php

use Aitrol\Clientes\Infrastructure\Http\ClienteWebController;
use Aitrol\Clientes\Infrastructure\Http\CrmController;
use Aitrol\Comercial\Infrastructure\Http\ComercialController;
use Illuminate\Support\Facades\Route;

Route::middleware(['web', 'auth', 'auth.session', 'empresa'])->group(function (): void {
    Route::prefix('clientes/crm')->group(function (): void {
        Route::get('/', [CrmController::class, 'index'])->middleware('permiso:clientes.crm,leer')->name('clientes.crm');
        Route::get('/crear', [CrmController::class, 'create'])->middleware('permiso:clientes.crm,escribir')->name('clientes.crm.crear');
        Route::get('/agenda', [CrmController::class, 'agenda'])->middleware('permiso:clientes.crm,leer')->name('clientes.crm.agenda');
        Route::get('/clientes', [CrmController::class, 'clientes'])->middleware('permiso:clientes.crm,leer')->name('clientes.crm.clientes');
        Route::post('/', [CrmController::class, 'store'])->middleware('permiso:clientes.crm,escribir')->name('clientes.crm.store');
        Route::get('/{oportunidad}', [CrmController::class, 'show'])->whereNumber('oportunidad')->middleware('permiso:clientes.crm,leer')->name('clientes.crm.show');
        Route::post('/{oportunidad}', [CrmController::class, 'update'])->whereNumber('oportunidad')->middleware('permiso:clientes.crm,actualizar')->name('clientes.crm.update');
        Route::post('/{oportunidad}/etapa', [CrmController::class, 'etapa'])->whereNumber('oportunidad')->middleware('permiso:clientes.crm,actualizar')->name('clientes.crm.etapa');
        Route::get('/{oportunidad}/cotizaciones/crear', [CrmController::class, 'nuevaCotizacion'])->whereNumber('oportunidad')->middleware(['permiso:clientes.crm,actualizar', 'permiso:ventas.cotizaciones.index,leer', 'permiso:ventas.cotizaciones.index,escribir'])->name('clientes.crm.cotizaciones.crear');
        Route::post('/{oportunidad}/cotizaciones', [CrmController::class, 'guardarCotizacion'])->whereNumber('oportunidad')->middleware(['permiso:clientes.crm,actualizar', 'permiso:ventas.cotizaciones.index,leer', 'permiso:ventas.cotizaciones.index,escribir'])->name('clientes.crm.cotizaciones.store');
        Route::post('/{oportunidad}/actividades', [CrmController::class, 'agendar'])->whereNumber('oportunidad')->middleware('permiso:clientes.crm,actualizar')->name('clientes.crm.agendar');
        Route::post('/{oportunidad}/actividades/{actividad}/completar', [CrmController::class, 'completar'])->whereNumber('oportunidad')->whereNumber('actividad')->middleware('permiso:clientes.crm,actualizar')->name('clientes.crm.completar');
    });
    Route::get('/clientes', [ClienteWebController::class, 'index'])->middleware('permiso:clientes.lista,leer')->name('clientes.index');
    Route::get('/clientes/create', [ClienteWebController::class, 'create'])->middleware('permiso:clientes.lista,escribir')->name('clientes.create');
    Route::get('/clientes/{cliente}', [ClienteWebController::class, 'show'])
        ->where('cliente', '[1-9][0-9]{0,17}')->middleware('permiso:clientes.lista,leer')->name('clientes.show');
    Route::post('/clientes', [ClienteWebController::class, 'store'])->middleware('permiso:clientes.lista,escribir')->name('clientes.store');
    Route::get('/clientes/{cliente}/edit', [ClienteWebController::class, 'edit'])
        ->where('cliente', '[1-9][0-9]{0,17}')->middleware('permiso:clientes.lista,actualizar')->name('clientes.edit');
    Route::put('/clientes/{cliente}', [ClienteWebController::class, 'update'])
        ->where('cliente', '[1-9][0-9]{0,17}')->middleware('permiso:clientes.lista,actualizar')->name('clientes.update');
    Route::delete('/clientes/{cliente}', [ClienteWebController::class, 'destroy'])
        ->where('cliente', '[1-9][0-9]{0,17}')->middleware('permiso:clientes.lista,eliminar')->name('clientes.destroy');
    Route::get('/clientes/{cliente}/foto', [ClienteWebController::class, 'foto'])
        ->where('cliente', '[1-9][0-9]{0,17}')->middleware('permiso:clientes.lista,leer')->name('clientes.foto');
    Route::get('/clientes/{cliente}/documentos/{archivo}', [ClienteWebController::class, 'documento'])
        ->where('cliente', '[1-9][0-9]{0,17}')->whereUuid('archivo')->middleware('permiso:clientes.lista,leer')->name('clientes.documento');
    Route::get('/clientes/{cliente}/estado-de-cuenta', [ClienteWebController::class, 'estadoCuenta'])
        ->where('cliente', '[1-9][0-9]{0,17}')->middleware('permiso:clientes.reportes.cuentas-por-cobrar,leer')->name('clientes.estado-cuenta');

    foreach (config('clientes.secciones') as $ruta => $titulo) {
        [, $grupo, $seccion] = explode('.', $ruta);
        $url = '/'.str_replace('.', '/', $ruta);
        if ($seccion === 'comprobantes-de-pago') {
            Route::get($url, [ClienteWebController::class, 'comprobantesPago'])->middleware('permiso:'.$ruta.',leer')->name($ruta);

            continue;
        }
        if ($grupo === 'reportes') {
            Route::get($url, [ClienteWebController::class, 'cartera'])->defaults('reporte', $seccion)
                ->middleware('permiso:'.$ruta.',leer')->name($ruta);

            continue;
        }
        if ($grupo === 'documentos' && isset(ComercialController::SECCIONES_ARCHIVO[$seccion])) {
            Route::get($url, [ComercialController::class, 'archivo'])
                ->defaults('modulo', 'ventas')->defaults('seccion', ComercialController::SECCIONES_ARCHIVO[$seccion])
                ->middleware('permiso:'.$ruta.',leer')->name($ruta);

            continue;
        }
        Route::view($url, 'clientes::seccion', [
            'titulo' => $titulo,
            'grupo' => config('clientes.grupos.'.$grupo),
        ])->middleware('permiso:'.$ruta.',leer')->name($ruta);
    }
});
