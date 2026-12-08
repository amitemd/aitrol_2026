<?php

use Aitrol\Ambulatorio\Infrastructure\Http\AmbulatorioController;
use Aitrol\Ambulatorio\Infrastructure\Http\CatalogosAgendaController;
use Aitrol\Ambulatorio\Infrastructure\Http\RecursosAmbulatoriosController;
use Illuminate\Support\Facades\Route;

Route::prefix('ambulatorio')->name('ambulatorio.')
    ->middleware(['web', 'auth', 'auth.session', 'empresa', 'permiso:ambulatorio.index,leer'])
    ->controller(AmbulatorioController::class)->group(function (): void {
        Route::get('/', 'index')->name('index');
        Route::get('/catalogos/opciones', 'opcionesCatalogos')->name('catalogos.opciones');
        Route::get('/catalogos/cie10', 'buscarCie10')->middleware(['permiso:ambulatorio.ficha,leer', 'permiso:ambulatorio.ficha,escribir', 'throttle:120,1'])->name('catalogos.cie10');
        Route::get('/catalogos/medicamentos', 'buscarMedicamentos')->middleware(['permiso:ambulatorio.ficha,leer', 'permiso:ambulatorio.ficha,escribir', 'throttle:120,1'])->name('catalogos.medicamentos');
        Route::get('/sugerencias/{tipo}', 'sugerencias')->middleware(['permiso:ambulatorio.ficha,leer', 'permiso:ambulatorio.ficha,escribir', 'throttle:60,1'])->name('sugerencias');
        Route::post('/buscar', 'buscar')->name('buscar');
        Route::post('/pacientes/identificar', 'identificar')->middleware(['permiso:ambulatorio.index,escribir', 'throttle:30,1'])->name('identificar');
        Route::post('/turnos', 'agendar')->middleware('permiso:ambulatorio.index,escribir')->name('turnos.store');
        Route::post('/turnos/{turno}/reprogramar', 'reprogramar')->whereNumber('turno')->middleware('permiso:ambulatorio.index,actualizar')->name('turnos.reprogramar');
        Route::post('/turnos/{turno}/recepcion', 'recepcion')->whereNumber('turno')->middleware('permiso:ambulatorio.index,actualizar')->name('recepcion.update');
        Route::get('/turnos/{turno}', 'ficha')->whereNumber('turno')->middleware('permiso:ambulatorio.ficha,leer')->name('ficha');
        Route::put('/turnos/{turno}/contacto', 'actualizarContacto')->whereNumber('turno')
            ->middleware(['permiso:ambulatorio.ficha,leer', 'permiso:ambulatorio.ficha,escribir'])->name('contacto.update');
        Route::post('/turnos/{turno}/atencion', 'atencion')->whereNumber('turno')->middleware(['permiso:ambulatorio.ficha,leer', 'permiso:ambulatorio.ficha,actualizar'])->name('atencion.update');
        Route::post('/turnos/{turno}/registros', 'registrar')->whereNumber('turno')->middleware(['permiso:ambulatorio.ficha,leer', 'permiso:ambulatorio.ficha,escribir'])->name('registros.store');
        Route::post('/turnos/{turno}/notas', 'autoguardarNota')->whereNumber('turno')->middleware(['permiso:ambulatorio.ficha,leer', 'permiso:ambulatorio.ficha,escribir'])->name('notas.autoguardar');
        Route::delete('/turnos/{turno}/recetas/{registro}', 'retirarReceta')->whereNumber(['turno', 'registro'])->middleware(['permiso:ambulatorio.ficha,leer', 'permiso:ambulatorio.ficha,escribir'])->name('recetas.destroy');
        Route::get('/turnos/{turno}/receta/imprimir', 'imprimirReceta')->whereNumber('turno')->middleware('permiso:ambulatorio.ficha,leer')->name('recetas.imprimir');
        Route::get('/turnos/{turno}/antecedentes/{categoria}', 'editarAntecedente')->whereNumber('turno')->middleware(['permiso:ambulatorio.ficha,leer', 'permiso:ambulatorio.ficha,escribir'])->name('antecedentes.editar');
        Route::post('/turnos/{turno}/antecedentes/{categoria}', 'guardarAntecedente')->whereNumber('turno')->middleware(['permiso:ambulatorio.ficha,leer', 'permiso:ambulatorio.ficha,escribir'])->name('antecedentes.guardar');
        Route::get('/turnos/{turno}/adjuntos/{registro}', 'adjunto')->whereNumber(['turno', 'registro'])->middleware('permiso:ambulatorio.ficha,leer')->name('adjunto');
    });

Route::prefix('configuraciones/catalogos-ambulatorio')->name('configuracion.catalogos-ambulatorio.')
    ->middleware(['web', 'auth', 'auth.session', 'empresa', 'permiso:configuracion.catalogos-ambulatorio.index,leer'])
    ->controller(CatalogosAgendaController::class)->group(function (): void {
        Route::get('/', 'index')->name('index');
        Route::post('/', 'store')->middleware('permiso:configuracion.catalogos-ambulatorio.index,escribir')->name('store');
    });

Route::prefix('ambulatorio/recursos')->name('ambulatorio.recursos.')
    ->middleware(['web', 'auth', 'auth.session', 'empresa', 'permiso:ambulatorio.index,leer'])
    ->controller(RecursosAmbulatoriosController::class)->group(function (): void {
        Route::get('/{tipo}', 'index')->name('index');
        Route::post('/{tipo}', 'guardar')->name('guardar');
        Route::put('/{tipo}/{recurso}', 'guardar')->whereNumber('recurso')->name('actualizar');
    });
