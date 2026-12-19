WITH stock AS (
    SELECT x.id_producto, SUM(x.cantidad) AS cantidad
    FROM inv_existencias x JOIN inv_bodegas b ON b.id_empresa=x.id_empresa AND b.id=x.id_bodega
    WHERE x.id_empresa=? AND b.id_sucursal=? AND b.activo
    GROUP BY x.id_producto
), consumo AS (
    SELECT o.id_producto, SUM(o.cantidad) AS cantidad
    FROM inv_operaciones o JOIN inv_bodegas b ON b.id_empresa=o.id_empresa AND b.id=o.id_bodega
    WHERE o.id_empresa=? AND b.id_sucursal=? AND o.tipo='salida'
        AND o.created_at>=? AND o.created_at<?
        AND NOT EXISTS (SELECT 1 FROM com_lineas l JOIN com_documentos d ON d.id_empresa=l.id_empresa AND d.id=l.id_documento
            WHERE l.id_empresa=o.id_empresa AND l.id_operacion=o.id AND d.modulo='ventas' AND d.anulado_at IS NOT NULL)
    GROUP BY o.id_producto
), recibidas AS (
    SELECT l.id_linea_orden, SUM(l.cantidad) AS cantidad
    FROM com_documentos d JOIN com_lineas l ON l.id_empresa=d.id_empresa AND l.id_documento=d.id
    WHERE d.id_empresa=? AND d.id_sucursal=? AND d.modulo='compras' AND d.tipo='recepciones'
        AND d.anulado_at IS NULL AND l.id_linea_orden IS NOT NULL
    GROUP BY l.id_linea_orden
), compras AS (
    SELECT l.id_producto,
        SUM(CASE WHEN d.estado_aprobacion IS NULL OR d.estado_aprobacion='aprobada' THEN
            CASE WHEN l.cantidad>COALESCE(r.cantidad,0) THEN l.cantidad-COALESCE(r.cantidad,0) ELSE 0 END ELSE 0 END) AS confirmadas,
        SUM(CASE WHEN d.estado_aprobacion='pendiente' THEN l.cantidad ELSE 0 END) AS por_aprobar
    FROM com_documentos d JOIN com_lineas l ON l.id_empresa=d.id_empresa AND l.id_documento=d.id
    LEFT JOIN recibidas r ON r.id_linea_orden=l.id
    WHERE d.id_empresa=? AND d.id_sucursal=? AND d.modulo='compras' AND d.tipo='ordenes-compra'
        AND d.anulado_at IS NULL AND l.id_producto IS NOT NULL
        AND NOT EXISTS (SELECT 1 FROM com_importaciones_compra i WHERE i.id_empresa=d.id_empresa AND i.id_orden=d.id AND i.estado='liquidada')
        AND (d.estado_aprobacion IS NULL OR d.estado_aprobacion IN ('aprobada','pendiente'))
    GROUP BY l.id_producto
), plan AS (
    SELECT p.id AS id_producto,p.codigo,p.nombre,p.unidad,r.id AS id_regla,r.id_proveedor,
        COALESCE(r.minimo,p.stock_minimo) AS minimo, COALESCE(r.maximo,p.stock_minimo) AS maximo,
        COALESCE(r.seguridad,0) AS seguridad, COALESCE(r.plazo_dias,0) AS plazo_dias, COALESCE(r.multiplo,1) AS multiplo,
        COALESCE(s.cantidad,0) AS existencia, COALESCE(c.cantidad,0) AS consumo,
        COALESCE(o.confirmadas,0) AS confirmadas, COALESCE(o.por_aprobar,0) AS por_aprobar
    FROM inv_productos p
    LEFT JOIN inv_reglas_reposicion r ON r.id_empresa=p.id_empresa AND r.id_producto=p.id AND r.id_sucursal=?
    LEFT JOIN stock s ON s.id_producto=p.id LEFT JOIN consumo c ON c.id_producto=p.id LEFT JOIN compras o ON o.id_producto=p.id
    WHERE p.id_empresa=? AND p.activo AND p.tipo_producto='producto'
        AND ((?='activas' AND ((r.id IS NOT NULL AND r.activa) OR (r.id IS NULL AND p.stock_minimo>0)))
            OR (?='inactivas' AND r.id IS NOT NULL AND NOT r.activa))
        AND (LOWER(p.codigo) LIKE ? ESCAPE '!' OR LOWER(p.nombre) LIKE ? ESCAPE '!')
)
