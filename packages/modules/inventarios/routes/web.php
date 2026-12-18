<?php

use Aitrol\Inventarios\Infrastructure\Http\InventarioController;
use Aitrol\Inventarios\Infrastructure\Http\ReposicionController;
use Illuminate\Support\Facades\Route;

Route::prefix('inventarios')->name('inventarios.')
    ->middleware(['web', 'auth', 'auth.session', 'empresa'])
    ->group(function (): void {
        Route::prefix('reposicion')->name('reposicion.')->middleware(['permiso:inventarios.reportes.index,leer', 'permiso:compras.reportes.index,leer'])->group(function (): void {
            Route::get('/', [ReposicionController::class, 'index'])->name('index');
            Route::get('reglas/crear', [ReposicionController::class, 'configurar'])->middleware('permiso:inventarios.productos.index,actualizar')->name('create');
            Route::get('reglas/{producto}', [ReposicionController::class, 'configurar'])->whereNumber('producto')->middleware('permiso:inventarios.productos.index,actualizar')->name('edit');
            Route::post('reglas', [ReposicionController::class, 'guardarRegla'])->middleware('permiso:inventarios.productos.index,actualizar')->name('store');
            Route::get('opciones/{catalogo}', [ReposicionController::class, 'opciones'])->whereIn('catalogo', ['productos', 'proveedores'])->middleware('permiso:inventarios.productos.index,actualizar')->name('opciones');
            Route::get('{producto}/orden', [ReposicionController::class, 'orden'])->whereNumber('producto')->middleware(['permiso:compras.ordenes-compra.index,leer', 'permiso:compras.ordenes-compra.index,escribir'])->name('orden');
            Route::post('{producto}/orden', [ReposicionController::class, 'generarOrden'])->whereNumber('producto')->middleware(['permiso:compras.ordenes-compra.index,leer', 'permiso:compras.ordenes-compra.index,escribir'])->name('generar');
        });
        Route::get('movimientos/{registro}/guia-remision', [InventarioController::class, 'guiaRemision'])
            ->whereNumber('registro')->middleware('permiso:inventarios.movimientos.index,leer')->name('movimientos.guia');
        Route::post('movimientos/{registro}/guia-remision', [InventarioController::class, 'guardarGuiaRemision'])
            ->whereNumber('registro')->middleware(['permiso:inventarios.movimientos.index,leer', 'permiso:inventarios.movimientos.index,escribir'])
            ->name('movimientos.guia.guardar');
        Route::get('movimientos/{registro}/guia-remision/archivo/{archivo}', [InventarioController::class, 'archivoGuiaRemision'])
            ->whereNumber('registro')->whereIn('archivo', ['pdf', 'xml', 'firmado', 'autorizado'])
            ->middleware('permiso:inventarios.movimientos.index,leer')->name('movimientos.guia.archivo');
        Route::post('movimientos/{registro}/guia-remision/sri/{accion}', [InventarioController::class, 'procesarGuiaRemision'])
            ->whereNumber('registro')->whereIn('accion', ['enviar', 'consultar'])
            ->middleware(['permiso:inventarios.movimientos.index,leer', 'permiso:inventarios.movimientos.index,escribir'])
            ->name('movimientos.guia.sri');
        Route::post('movimientos/{registro}/recepcion', [InventarioController::class, 'recibirTraslado'])
            ->whereNumber('registro')->middleware(['permiso:inventarios.movimientos.index,leer', 'permiso:inventarios.movimientos.index,actualizar'])
            ->name('movimientos.recepcion');
        Route::post('movimientos/{registro}/reversion', [InventarioController::class, 'revertirTraslado'])
            ->whereNumber('registro')->middleware(['permiso:inventarios.movimientos.index,leer', 'permiso:inventarios.movimientos.index,eliminar'])
            ->name('movimientos.reversion');
        Route::get('productos/verificar', [InventarioController::class, 'verificarProducto'])
            ->middleware('permiso:inventarios.productos.index,leer')->name('productos.verificar');
        Route::get('productos/{producto}/historial', [InventarioController::class, 'historialProducto'])
            ->whereNumber('producto')->middleware('permiso:inventarios.productos.index,leer')->name('productos.historial');
        Route::get('productos/{producto}/imagenes/{imagen}', [InventarioController::class, 'imagen'])
            ->whereNumber(['producto', 'imagen'])->middleware('permiso:inventarios.productos.index,leer')->name('productos.imagen');

        foreach (array_keys(config('inventarios.secciones')) as $seccion) {
            if ($seccion === 'transferencias') {
                Route::get($seccion, [InventarioController::class, 'index'])->defaults('seccion', $seccion)
                    ->middleware('permiso:inventarios.movimientos.index,leer')->name('transferencias.index');

                continue;
            }
            $permiso = 'permiso:inventarios.'.$seccion.'.index,';
            Route::get($seccion, [InventarioController::class, 'index'])->defaults('seccion', $seccion)
                ->middleware($permiso.'leer')->name($seccion.'.index');

            if (in_array($seccion, [...config('inventarios.catalogos', ['productos', 'bodegas']), 'movimientos', 'ajustes'], true)) {
                Route::get($seccion.'/crear', [InventarioController::class, 'formulario'])->defaults('seccion', $seccion)
                    ->middleware($permiso.'escribir')->name($seccion.'.create');
                Route::post($seccion, [InventarioController::class, 'store'])->defaults('seccion', $seccion)
                    ->middleware($permiso.'escribir')->name($seccion.'.store');
            }

            if (in_array($seccion, config('inventarios.catalogos', ['productos', 'bodegas']), true)) {
                Route::get($seccion.'/{registro}/editar', [InventarioController::class, 'formulario'])->defaults('seccion', $seccion)
                    ->where('registro', '[1-9][0-9]{0,17}')->middleware($permiso.'actualizar')->name($seccion.'.edit');
                Route::put($seccion.'/{registro}', [InventarioController::class, 'update'])->defaults('seccion', $seccion)
                    ->where('registro', '[1-9][0-9]{0,17}')->middleware($permiso.'actualizar')->name($seccion.'.update');
                Route::patch($seccion.'/{registro}/estado', [InventarioController::class, 'estado'])->defaults('seccion', $seccion)
                    ->where('registro', '[1-9][0-9]{0,17}')->middleware($permiso.'actualizar')->name($seccion.'.estado');
            }
            if (in_array($seccion, [...config('inventarios.catalogos', ['productos', 'bodegas']), 'movimientos', 'ajustes'], true)) {
                Route::get($seccion.'/{registro}', [InventarioController::class, 'show'])->defaults('seccion', $seccion)
                    ->where('registro', '[1-9][0-9]{0,17}')->middleware($permiso.'leer')->name($seccion.'.show');
            }

            Route::get($seccion.'/opciones/{catalogo}', [InventarioController::class, 'opciones'])->defaults('seccion', $seccion)
                ->whereIn('catalogo', ['productos', 'bodegas'])->name($seccion.'.opciones');
        }
        Route::get('reportes/exportar', [InventarioController::class, 'exportar'])
            ->middleware('permiso:inventarios.reportes.index,leer')->name('reportes.exportar');
    });
