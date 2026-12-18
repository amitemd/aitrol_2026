<?php

use Aitrol\Configuracion\Infrastructure\Http\AccesoController;
use Aitrol\Configuracion\Infrastructure\Http\EmpresaController;
use Aitrol\Configuracion\Infrastructure\Http\MantenimientoServidorController;
use Aitrol\Configuracion\Infrastructure\Http\MenuController;
use Aitrol\Configuracion\Infrastructure\Http\ParametrosEmpresaController;
use Aitrol\Configuracion\Infrastructure\Http\UbicacionController;
use Aitrol\Configuracion\Infrastructure\Http\UsuarioController;
use App\Http\Controllers\ContextoOperativoController;
use App\Http\Controllers\FormulariosDinamicosController;
use App\Http\Controllers\ImportacionesController;
use App\Http\Controllers\PersonaImportacionController;
use App\Http\Controllers\ProductoImportacionController;
use App\Http\Middleware\FormulariosRust;
use Illuminate\Support\Facades\Route;

Route::middleware(['web', 'auth', 'auth.session', 'empresa', 'permiso:disenador-formularios.index,leer', 'permiso:hospitalizacion.ficha,leer'])
    ->get('/hospital/servicios/formularios/msp/modelos/{codigo}', [FormulariosDinamicosController::class, 'modeloClinico'])
    ->where('codigo', '[A-Z0-9-]+')->name('disenador-formularios.modelo-clinico');

Route::middleware(['web', 'auth', 'auth.session', 'empresa', 'permiso:disenador-formularios.index,leer'])
    ->prefix('configuraciones/formularios-dinamicos')->name('disenador-formularios.')
    ->controller(FormulariosDinamicosController::class)->group(function (): void {
        Route::get('/', 'index')->middleware(FormulariosRust::class)->name('index');
        Route::middleware(['permiso:disenador-formularios.index,escribir', FormulariosRust::class])->group(function (): void {
            Route::get('/objetos', 'requiereRust')->name('objetos');
            Route::match(['get', 'post'], '/consulta', 'requiereRust')->name('consulta');
            Route::get('/predeterminados/{base}', 'requiereRust')->name('base');
            Route::get('/predeterminados/{base}/opciones/{campo}', 'requiereRust')->whereNumber('campo')->name('opciones-base');
            Route::get('/{id}/opciones/{campo}', 'requiereRust')->whereNumber(['id', 'campo'])->name('opciones');
            Route::post('/{id}', 'requiereRust')->whereNumber('id')->name('guardar-lienzo');
            Route::get('/crear', 'editar')->name('crear');
            Route::post('/', 'guardar')->name('guardar');
            Route::get('/{id}/editar', 'editar')->whereNumber('id')->name('editar');
            Route::put('/{id}', 'guardar')->whereNumber('id')->name('actualizar');
            Route::get('/{id}/sandbox', 'sandbox')->whereNumber('id')->name('sandbox');
            Route::post('/{id}/sandbox', 'probar')->whereNumber('id')->name('probar');
        });
        Route::middleware(['permiso:disenador-formularios.index,actualizar', FormulariosRust::class])->group(function (): void {
            Route::match(['get', 'post'], '/{id}/apertura', 'requiereRust')->whereNumber('id')->name('apertura');
            Route::post('/{id}/publicar', 'publicar')->whereNumber('id')->name('publicar');
        });
    });

Route::middleware(['web', 'auth', 'auth.session', 'empresa', 'permiso:formularios-dinamicos.index,leer'])
    ->prefix('formularios-dinamicos')->name('formularios-dinamicos.')
    ->controller(FormulariosDinamicosController::class)->group(function (): void {
        Route::middleware(FormulariosRust::class)->group(function (): void {
            Route::get('/', 'publicados')->name('index');
            Route::get('/{id}/opciones/{campo}', 'requiereRust')->whereNumber(['id', 'campo'])->name('opciones');
            Route::get('/{id}', 'abrir')->whereNumber('id')->name('abrir');
        });
        Route::post('/{id}', 'enviar')->whereNumber('id')
            ->middleware(['permiso:formularios-dinamicos.index,escribir', FormulariosRust::class])->name('enviar');
        Route::get('/{id}/respuestas', 'respuestas')->whereNumber('id')
            ->middleware(['permiso:formularios-dinamicos.index,actualizar', FormulariosRust::class])->name('respuestas');
    });

Route::middleware(['web', 'auth', 'auth.session', 'empresa', 'can:administrar-personas'])
    ->prefix('configuraciones/personas/importaciones')->name('configuracion.personas.importaciones.')
    ->group(function (): void {
        Route::get('/', [PersonaImportacionController::class, 'index'])->name('index');
        Route::get('/estado', [PersonaImportacionController::class, 'estado'])
            ->middleware('throttle:60,1,personas-importaciones-estado')->name('estado');
        Route::post('/', [PersonaImportacionController::class, 'store'])->middleware('throttle:6,1')->name('store');
        Route::post('/token', [PersonaImportacionController::class, 'emitirToken'])->middleware('throttle:6,1')->name('token');
    });

Route::middleware(['web', 'auth', 'auth.session', 'empresa', 'can:administrar-servidor'])
    ->prefix('configuraciones/mantenimiento')->name('configuracion.mantenimiento.')
    ->group(function (): void {
        Route::get('/', [MantenimientoServidorController::class, 'index'])->name('index');
        Route::get('/estado', [MantenimientoServidorController::class, 'estado'])->name('estado');
        Route::get('/logs', [MantenimientoServidorController::class, 'logs'])
            ->middleware('throttle:60,1,historial-logs')->name('logs');
        Route::post('/reiniciar', [MantenimientoServidorController::class, 'reiniciar'])
            ->middleware('throttle:3,1,reiniciar-rust')->name('reiniciar');
        Route::post('/{accion}', [MantenimientoServidorController::class, 'ejecutar'])
            ->where('accion', '[a-z]+')->middleware('throttle:12,1')->name('ejecutar');
    });

Route::middleware(['web', 'auth', 'auth.session', 'empresa', 'can:administrar-menu'])
    ->prefix('configuraciones/menu')->name('configuracion.menu.')
    ->group(function (): void {
        Route::get('/', [MenuController::class, 'index'])->name('index');
        Route::post('/', [MenuController::class, 'store'])->name('store');
        Route::put('/{menu}', [MenuController::class, 'update'])->whereNumber('menu')->name('update');
        Route::delete('/{menu}', [MenuController::class, 'destroy'])->whereNumber('menu')->name('destroy');
    });

Route::middleware(['web', 'auth', 'auth.session', 'empresa', 'can:administrar-configuracion'])
    ->prefix('configuraciones')->name('configuracion.')
    ->group(function (): void {
        Route::get('/importaciones', ImportacionesController::class)->name('importaciones.index');
        Route::post('/importaciones/finalizar', [ImportacionesController::class, 'finalizar'])->name('importaciones.finalizar');
        Route::prefix('/importaciones/productos')->name('importaciones.productos.')->group(function (): void {
            Route::get('/', [ProductoImportacionController::class, 'index'])->name('index');
            Route::get('/estado', [ProductoImportacionController::class, 'estado'])
                ->middleware('throttle:60,1,productos-importaciones-estado')->name('estado');
            Route::get('/plantilla', [ProductoImportacionController::class, 'plantilla'])->name('plantilla');
            Route::post('/', [ProductoImportacionController::class, 'store'])->middleware('throttle:6,1')->name('store');
            Route::get('/{importacion}/revisar', [ProductoImportacionController::class, 'revisar'])->whereUuid('importacion')->name('revisar');
            Route::post('/{importacion}/confirmar', [ProductoImportacionController::class, 'confirmar'])
                ->whereUuid('importacion')->middleware('throttle:6,1')->name('confirmar');
        });
        Route::get('/usuarios', [UsuarioController::class, 'index'])->name('usuarios.index');
        Route::get('/sucursales', [ContextoOperativoController::class, 'index'])->name('sucursales.index');
        Route::get('/sucursales/crear', [ContextoOperativoController::class, 'formulario'])->name('sucursales.create');
        Route::get('/sucursales/{sucursal}', [ContextoOperativoController::class, 'detalle'])->whereNumber('sucursal')->name('sucursales.show');
        Route::get('/sucursales/{sucursal}/editar', [ContextoOperativoController::class, 'formulario'])->whereNumber('sucursal')->name('sucursales.edit');
        Route::post('/sucursales', [ContextoOperativoController::class, 'guardar'])->name('sucursales.store');
        Route::put('/sucursales/{sucursal}', [ContextoOperativoController::class, 'guardar'])->whereNumber('sucursal')->name('sucursales.update');
        Route::get('/usuarios/crear', [UsuarioController::class, 'create'])->name('usuarios.create');
        Route::post('/usuarios', [UsuarioController::class, 'store'])->name('usuarios.store');
        Route::post('/usuarios/{usuario}/invitacion', [UsuarioController::class, 'reenviarInvitacion'])
            ->whereNumber('usuario')->middleware('throttle:6,1')->name('usuarios.invitacion');
        Route::get('/usuarios/{usuario}', [UsuarioController::class, 'detalle'])->whereNumber('usuario')->name('usuarios.show');
        Route::get('/usuarios/{usuario}/editar', [UsuarioController::class, 'edit'])->whereNumber('usuario')->name('usuarios.edit');
        Route::put('/usuarios/{usuario}', [UsuarioController::class, 'update'])->whereNumber('usuario')->name('usuarios.update');
        Route::get('/roles', [AccesoController::class, 'index'])->name('roles.index');
        Route::post('/roles', [AccesoController::class, 'guardarRol'])->name('roles.store');
        Route::put('/roles/{rol}', [AccesoController::class, 'guardarRol'])->whereNumber('rol')->name('roles.update');
        Route::delete('/roles/{rol}', [AccesoController::class, 'eliminarRol'])->whereNumber('rol')->name('roles.destroy');
        Route::get('/usuarios/{usuario}/permisos', [AccesoController::class, 'permisosUsuario'])->whereNumber('usuario')->name('usuarios.permisos');
        Route::put('/usuarios/{usuario}/permisos', [AccesoController::class, 'guardarUsuario'])->whereNumber('usuario')->name('usuarios.permisos.update');
        Route::get('/ubicaciones', [UbicacionController::class, 'index'])->middleware('can:administrar-menu')->name('ubicaciones.index');
        Route::post('/ubicaciones', [UbicacionController::class, 'store'])->middleware('can:administrar-menu')->name('ubicaciones.store');
    });

Route::middleware(['web', 'auth', 'auth.session', 'empresa'])->prefix('configuraciones')->name('configuracion.')->group(function (): void {
    Route::get('/contexto-operativo', [ContextoOperativoController::class, 'inicio'])->name('contexto.index');
    Route::post('/contexto-operativo', [ContextoOperativoController::class, 'seleccionar'])->name('contexto.update');
    Route::get('/usuarios/{usuario}/foto', [UsuarioController::class, 'foto'])->whereNumber('usuario')->name('usuarios.foto');
    Route::get('/ubicaciones/opciones', [UbicacionController::class, 'opciones'])->name('ubicaciones.opciones');
    Route::get('/empresas', [EmpresaController::class, 'index'])->middleware('permiso:empresas,leer')->name('empresas.index');
    Route::get('/empresas/parametros', [ParametrosEmpresaController::class, 'index'])->middleware('permiso:empresas,leer')->name('empresas.parametros');
    Route::get('/empresas/parametros/crear', [ParametrosEmpresaController::class, 'create'])->middleware('permiso:empresas,actualizar')->name('empresas.parametros.create');
    Route::post('/empresas/parametros', [ParametrosEmpresaController::class, 'guardar'])->middleware('permiso:empresas,actualizar')->name('empresas.parametros.store');
    Route::get('/empresas/parametros/{parametro}/editar', [ParametrosEmpresaController::class, 'editar'])->whereNumber('parametro')
        ->middleware('permiso:empresas,actualizar')->name('empresas.parametros.edit');
    Route::put('/empresas/parametros/{parametro}', [ParametrosEmpresaController::class, 'guardar'])->whereNumber('parametro')
        ->middleware('permiso:empresas,actualizar')->name('empresas.parametros.update');
    Route::get('/empresas/{empresa}/logo', [EmpresaController::class, 'logo'])->whereNumber('empresa')->middleware('permiso:empresas,leer')->name('empresas.logo');
    Route::get('/empresas/{empresa}', [EmpresaController::class, 'detalle'])->whereNumber('empresa')->middleware('permiso:empresas,leer')->name('empresas.show');
    Route::get('/empresas/{empresa}/editar', [EmpresaController::class, 'edit'])->whereNumber('empresa')->middleware('permiso:empresas,actualizar')->name('empresas.edit');
    Route::put('/empresas/{empresa}', [EmpresaController::class, 'update'])->whereNumber('empresa')->middleware('permiso:empresas,actualizar')->name('empresas.update');
});
