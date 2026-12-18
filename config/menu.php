<?php

$destinosComerciales = [];
foreach (require __DIR__.'/comercial.php' as $modulo => $datos) {
    foreach ($datos['secciones'] as $seccion => [$titulo]) {
        $destinosComerciales[$modulo.'.'.$seccion.'.index'] = $datos['titulo'].' · '.$titulo;
    }
}
$destinosActivos = [];
foreach ((require __DIR__.'/activos-fijos.php')['secciones'] as $seccion => [$titulo]) {
    $destinosActivos['activos-fijos.'.$seccion.'.index'] = 'Activos fijos · '.$titulo;
}

return [
    'destinos' => [
        'configuracion.catalogos-ambulatorio.index' => 'Catálogos de Ambulatorio',
        'auditoria.logs.index' => 'Bitácora',
        ...array_combine(
            array_map(fn ($s) => 'tributario.'.$s.'.index', array_keys((require __DIR__.'/tributario.php')['secciones'])),
            array_map(fn ($d) => 'Tributario · '.$d[0], (require __DIR__.'/tributario.php')['secciones']),
        ),
        ...array_combine(
            array_map(fn ($s) => 'contabilidad.'.$s.'.index', array_keys((require __DIR__.'/contabilidad.php')['secciones'])),
            array_map(fn ($d) => $d[0], (require __DIR__.'/contabilidad.php')['secciones']),
        ),
        ...array_combine(
            array_map(fn ($s) => 'contabilidad.reportes.'.$s, array_keys((require __DIR__.'/contabilidad.php')['reportes'])),
            array_map(fn ($d) => $d[0], (require __DIR__.'/contabilidad.php')['reportes']),
        ),
        ...array_combine(
            array_map(fn ($seccion) => 'caja-bancos.'.$seccion.'.index', array_keys((require __DIR__.'/caja-bancos.php')['secciones'])),
            array_map(fn ($datos) => 'Caja y bancos · '.$datos[0], (require __DIR__.'/caja-bancos.php')['secciones']),
        ),
        ...$destinosComerciales,
        ...$destinosActivos,
        'dashboard' => 'Panel general',
        'clientes.index' => 'Lista de clientes',
        'clientes.crm' => 'CRM y oportunidades',
        'clientes.crm.agenda' => 'Agenda comercial',
        'clientes.crm.crear' => 'Nueva oportunidad CRM',
        'compras.acuerdos.index' => 'Compras · Acuerdos marco',
        'compras.acuerdos.create' => 'Nuevo acuerdo marco',
        'inventarios.reposicion.index' => 'Inventarios · Reposición planificada',
        'clientes.create' => 'Nuevo cliente',
        'proveedores.index' => 'Lista de proveedores',
        'proveedores.create' => 'Nuevo proveedor',
        ...array_combine(
            array_map(fn (string $seccion): string => 'inventarios.'.$seccion.'.index', array_keys((require __DIR__.'/inventarios.php')['secciones'])),
            array_column((require __DIR__.'/inventarios.php')['secciones'], 0),
        ),
        'swagger.index' => 'Documentación API',
        'configuracion.usuarios.index' => 'Usuarios',
        'configuracion.empresas.index' => 'Empresas',
        'configuracion.roles.index' => 'Roles y permisos',
        'configuracion.ubicaciones.index' => 'Ubicaciones',
    ],
];
