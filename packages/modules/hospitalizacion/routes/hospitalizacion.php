<?php

use Aitrol\Hospitalizacion\Infrastructure\Http\CirugiaController;
use Aitrol\Hospitalizacion\Infrastructure\Http\EmergenciaController;
use Aitrol\Hospitalizacion\Infrastructure\Http\HospitalizacionController;
use Illuminate\Support\Facades\Route;

Route::prefix('hospital')->name('hospitalizacion.')
    ->middleware(['web', 'auth', 'auth.session', 'empresa', 'permiso:hospitalizacion.index,leer'])
    ->controller(HospitalizacionController::class)->group(function (): void {
        Route::get('/', 'index')->name('index');
        Route::put('/servicios/orden-personal', 'guardarOrdenServicios')->middleware('throttle:60,1')->name('servicios.orden');
        Route::get('/inicio', 'inicioAnterior')->name('inicio-anterior');
        Route::get('/recepcion', 'recepcion')->middleware('permiso:hospitalizacion.recepcion,leer')->name('recepcion');
        Route::post('/recepcion/buscar', 'buscarPaciente')->middleware(['permiso:hospitalizacion.recepcion,leer', 'throttle:30,1'])->name('buscar');
        Route::post('/recepcion/identificar', 'identificar')->middleware(['permiso:hospitalizacion.recepcion,leer', 'permiso:hospitalizacion.recepcion,escribir', 'throttle:30,1'])->name('identificar');
        Route::post('/recepcion/camas', 'crearCama')->middleware(['permiso:hospitalizacion.recepcion,leer', 'permiso:hospitalizacion.camas,escribir'])->name('camas.store');
        Route::get('/configuracion/camas', 'configurarCamas')->middleware(['permiso:hospitalizacion.recepcion,leer', 'permiso:hospitalizacion.camas,escribir'])->name('camas.configurar');
        Route::post('/configuracion/habitaciones', 'crearHabitacion')->middleware(['permiso:hospitalizacion.recepcion,leer', 'permiso:hospitalizacion.camas,escribir'])->name('habitaciones.store');
        Route::post('/recepcion/camas/{cama}', 'estadoCama')->whereNumber('cama')->middleware(['permiso:hospitalizacion.recepcion,leer', 'permiso:hospitalizacion.camas,actualizar'])->name('camas.update');
        Route::post('/estancias', 'admitir')->middleware(['permiso:hospitalizacion.recepcion,leer', 'permiso:hospitalizacion.recepcion,escribir'])->name('estancias.store');
        Route::get('/estancias/{estancia}', 'ficha')->whereNumber('estancia')->middleware('permiso:hospitalizacion.ficha,leer')->name('ficha');
        Route::post('/estancias/{estancia}/traslado', 'trasladar')->whereNumber('estancia')->middleware(['permiso:hospitalizacion.ficha,leer', 'permiso:hospitalizacion.recepcion,actualizar'])->name('estancias.traslado');
        Route::post('/estancias/{estancia}/egreso', 'egresar')->whereNumber('estancia')->middleware(['permiso:hospitalizacion.ficha,leer', 'permiso:hospitalizacion.servicios.alta,leer', 'permiso:hospitalizacion.servicios.alta,actualizar'])->name('estancias.egreso');
        Route::get('/servicios/emergencia', [EmergenciaController::class, 'index'])
            ->middleware('permiso:hospitalizacion.servicios.emergencia,leer')->name('emergencia.index');
        Route::post('/servicios/emergencia/{estancia}/eventos', [EmergenciaController::class, 'registrar'])->whereNumber('estancia')
            ->middleware(['permiso:hospitalizacion.servicios.emergencia,leer', 'permiso:hospitalizacion.servicios.emergencia,escribir'])->name('emergencia.eventos.store');
        Route::get('/servicios/emergencia/registros', 'servicio')->defaults('area', 'emergencia')->name('emergencia.registros');
        Route::prefix('/servicios/cirugia')->name('cirugia.')->middleware('permiso:hospitalizacion.servicios.cirugia,leer')
            ->group(function (): void {
                Route::get('/', [CirugiaController::class, 'index'])->name('index');
                Route::get('/registros', [HospitalizacionController::class, 'servicio'])->defaults('area', 'cirugia')->name('registros');
                Route::get('/casos/{cirugia}', [CirugiaController::class, 'ficha'])->whereNumber('cirugia')->name('ficha');
                Route::post('/estancias/buscar', [CirugiaController::class, 'buscar'])
                    ->middleware(['permiso:hospitalizacion.servicios.cirugia,escribir', 'throttle:60,1'])->name('buscar');
                Route::post('/disponibilidad', [CirugiaController::class, 'disponibilidad'])
                    ->middleware(['permiso:hospitalizacion.servicios.cirugia,escribir', 'throttle:30,1'])->name('disponibilidad');
                Route::post('/casos', [CirugiaController::class, 'programar'])->middleware('permiso:hospitalizacion.servicios.cirugia,escribir')->name('programar');
                Route::post('/quirofanos', [CirugiaController::class, 'quirofano'])->middleware('permiso:hospitalizacion.servicios.cirugia,actualizar')->name('quirofano');
                Route::post('/casos/{cirugia}/reprogramar', [CirugiaController::class, 'reprogramar'])->whereNumber('cirugia')
                    ->middleware('permiso:hospitalizacion.servicios.cirugia,actualizar')->name('reprogramar');
                Route::post('/casos/{cirugia}/avanzar', [CirugiaController::class, 'avanzar'])->whereNumber('cirugia')
                    ->middleware('permiso:hospitalizacion.servicios.cirugia,actualizar')->name('avanzar');
            });
        Route::get('/servicios/{area}', 'servicio')->name('servicio');
        Route::post('/servicios/{area}/solicitudes', 'solicitar')->name('solicitudes.store');
        Route::get('/servicios/{area}/solicitudes/{solicitud}', 'solicitud')->whereNumber('solicitud')->name('solicitudes.show');
        Route::post('/servicios/{area}/solicitudes/{solicitud}', 'avanzar')->whereNumber('solicitud')->name('solicitudes.update');
    });
