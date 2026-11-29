<?php

use Aitrol\Ambulatorio\Infrastructure\Http\AmbulatorioController;
use Illuminate\Support\Facades\Route;

Route::prefix('ambulatorio')->name('ambulatorio.')
    ->middleware(['web', 'auth', 'auth.session', 'empresa', 'permiso:ambulatorio.index,leer'])
    ->controller(AmbulatorioController::class)->group(function (): void {
        Route::get('/', 'index')->name('index');
        Route::post('/buscar', 'buscar')->name('buscar');
        Route::post('/pacientes/identificar', 'identificar')->middleware(['permiso:ambulatorio.index,escribir', 'throttle:30,1'])->name('identificar');
        Route::post('/turnos', 'agendar')->middleware('permiso:ambulatorio.index,escribir')->name('turnos.store');
        Route::post('/turnos/{turno}/recepcion', 'recepcion')->whereNumber('turno')->middleware('permiso:ambulatorio.index,actualizar')->name('recepcion.update');
        Route::get('/turnos/{turno}', 'ficha')->whereNumber('turno')->middleware('permiso:ambulatorio.ficha,leer')->name('ficha');
        Route::post('/turnos/{turno}/atencion', 'atencion')->whereNumber('turno')->middleware(['permiso:ambulatorio.ficha,leer', 'permiso:ambulatorio.ficha,actualizar'])->name('atencion.update');
        Route::post('/turnos/{turno}/registros', 'registrar')->whereNumber('turno')->middleware(['permiso:ambulatorio.ficha,leer', 'permiso:ambulatorio.ficha,escribir'])->name('registros.store');
    });
