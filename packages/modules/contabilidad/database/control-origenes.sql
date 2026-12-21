WITH contexto AS (
    SELECT CAST(? AS DECIMAL(30,0)) AS empresa, DATE(?) AS hasta
), operaciones AS (
    SELECT d.id_empresa, d.id, 'comercial.documento' AS origen,
           CASE WHEN d.modulo = 'ventas' THEN 'Ventas' ELSE 'Compras' END AS grupo
    FROM com_documentos d JOIN contexto t ON d.id_empresa = t.empresa
    WHERE d.fecha <= t.hasta AND (d.total > 0 OR (d.modulo = 'ventas' AND d.tipo = 'documentos' AND EXISTS (
        SELECT 1 FROM com_lineas l JOIN inv_operaciones i ON i.id_empresa=l.id_empresa AND i.id=l.id_operacion
        WHERE l.id_empresa=d.id_empresa AND l.id_documento=d.id
          AND CAST(i.cantidad AS DECIMAL(30,0))*CAST(i.costo_unitario AS DECIMAL(30,0)) >= 50000)))
      AND (d.anulado_at IS NULL OR {{anulacion_local}}>t.hasta OR EXISTS (
        SELECT 1 FROM co_asientos a WHERE a.id_empresa=d.id_empresa AND a.origen='comercial.documento' AND a.id_origen=d.id))
      AND d.tipo IN ('documentos', 'notas-credito', 'notas-debito', 'retenciones', 'liquidaciones', 'saldos-iniciales', 'facturas-importacion')
      AND ((d.tipo <> 'notas-credito' OR {{credito_aplicado}})
           AND (d.tipo <> 'notas-debito' OR {{debito_aplicado}})
           OR EXISTS (SELECT 1 FROM com_sri_consultas s WHERE s.id_empresa = d.id_empresa
                      AND s.id_documento = d.id AND s.estado = 'AUTORIZADO'
                      AND {{autorizacion_local}} <= t.hasta))
    UNION ALL
    SELECT d.id_empresa, d.id, 'comercial.recepcion', 'Recepciones de compra'
    FROM com_documentos d JOIN contexto t ON d.id_empresa = t.empresa
    WHERE d.fecha <= t.hasta AND d.subtotal > 0 AND d.tipo = 'recepciones'
      AND (d.anulado_at IS NULL OR {{anulacion_local}}>t.hasta OR EXISTS (
        SELECT 1 FROM co_asientos a WHERE a.id_empresa=d.id_empresa AND a.origen='comercial.recepcion' AND a.id_origen=d.id))
    UNION ALL
    SELECT d.id_empresa, d.id, 'comercial.anulacion', 'Anulaciones comerciales'
    FROM com_documentos d JOIN contexto t ON d.id_empresa = t.empresa
    WHERE {{anulacion_local}} <= t.hasta AND EXISTS (
        SELECT 1 FROM co_asientos a WHERE a.id_empresa = d.id_empresa AND a.origen = 'comercial.documento' AND a.id_origen = d.id)
    UNION ALL
    SELECT d.id_empresa, d.id, 'comercial.anulacion-recepcion', 'Anulaciones de recepción'
    FROM com_documentos d JOIN contexto t ON d.id_empresa = t.empresa
    WHERE {{anulacion_local}} <= t.hasta AND EXISTS (
        SELECT 1 FROM co_asientos a WHERE a.id_empresa = d.id_empresa AND a.origen = 'comercial.recepcion' AND a.id_origen = d.id)
    UNION ALL
    SELECT o.id_empresa, o.id, 'tesoreria.operacion', 'Caja y bancos'
    FROM cb_operaciones o JOIN contexto t ON o.id_empresa = t.empresa
    WHERE o.fecha <= t.hasta AND o.importe > 0
    UNION ALL
    SELECT o.id_empresa, o.id, 'inventario.movimiento', 'Movimientos valorados de inventario'
    FROM inv_operaciones o JOIN contexto t ON o.id_empresa = t.empresa
    WHERE {{inventario_local}} <= t.hasta AND o.tipo IN ('entrada', 'salida', 'ajuste_entrada', 'ajuste_salida')
      AND CAST(o.cantidad AS DECIMAL(30,0)) * CAST(o.costo_unitario AS DECIMAL(30,0)) >= 50000
      AND NOT EXISTS (SELECT 1 FROM com_lineas l WHERE l.id_empresa = o.id_empresa
                      AND (l.id_operacion = o.id OR l.id_operacion_reversa = o.id))
      AND NOT EXISTS (SELECT 1 FROM com_partidas_importacion l WHERE l.id_empresa=o.id_empresa AND l.id_operacion=o.id)
      AND NOT EXISTS (SELECT 1 FROM inv_fabricacion_consumos l WHERE l.id_empresa=o.id_empresa AND (l.id_operacion=o.id OR l.id_operacion_reversa=o.id))
      AND NOT EXISTS (SELECT 1 FROM inv_fabricacion_ordenes l WHERE l.id_empresa=o.id_empresa AND (l.id_operacion_entrada=o.id OR l.id_operacion_reversa=o.id))
      AND NOT EXISTS (SELECT 1 FROM inv_fabricacion_lotes l WHERE l.id_empresa=o.id_empresa AND (l.id_operacion=o.id OR l.id_operacion_reversa=o.id))
      AND NOT EXISTS (SELECT 1 FROM inv_fabricacion_lote_materiales l WHERE l.id_empresa=o.id_empresa AND (l.id_operacion=o.id OR l.id_operacion_reversa=o.id))
      AND NOT EXISTS (SELECT 1 FROM pr_materiales l WHERE l.id_empresa=o.id_empresa AND (l.id_operacion=o.id OR l.id_operacion_reversa=o.id))
    UNION ALL
    SELECT o.id_empresa, o.id, 'fabricacion.produccion', 'Órdenes de fabricación contabilizadas'
    FROM inv_fabricacion_ordenes o JOIN contexto t ON o.id_empresa=t.empresa
    WHERE o.fecha_cierre<=t.hasta AND o.estado IN ('completada','revertida')
      AND NOT EXISTS (SELECT 1 FROM inv_fabricacion_lotes l WHERE l.id_empresa=o.id_empresa AND l.id_orden=o.id)
    UNION ALL
    SELECT o.id_empresa, o.id, 'fabricacion.reversion', 'Reversiones de órdenes de fabricación'
    FROM inv_fabricacion_ordenes o JOIN contexto t ON o.id_empresa=t.empresa
    WHERE o.fecha_reversion<=t.hasta AND o.estado='revertida'
      AND NOT EXISTS (SELECT 1 FROM inv_fabricacion_lotes l WHERE l.id_empresa=o.id_empresa AND l.id_orden=o.id)
    UNION ALL
    SELECT l.id_empresa, l.id, 'fabricacion.parcial', 'Movimientos parciales de fabricación'
    FROM inv_fabricacion_lotes l JOIN contexto t ON l.id_empresa=t.empresa
    WHERE l.fecha<=t.hasta AND (l.importe>0 OR l.costo_merma>0)
    UNION ALL
    SELECT l.id_empresa, l.id, 'fabricacion.parcial.reversion', 'Reversiones parciales de fabricación'
    FROM inv_fabricacion_lotes l JOIN contexto t ON l.id_empresa=t.empresa
    WHERE {{fabricacion_reversion_local}}<=t.hasta AND (l.importe>0 OR l.costo_merma>0)
    UNION ALL
    SELECT p.id_empresa, p.id, 'proyectos.costo', 'Costos asignados a proyectos'
    FROM pr_costos p JOIN contexto t ON p.id_empresa=t.empresa
    WHERE p.fecha<=t.hasta AND p.importe>0
    UNION ALL
    SELECT p.id_empresa, p.id, 'proyectos.costo.reversion', 'Reversiones de costos de proyectos'
    FROM pr_costos p JOIN contexto t ON p.id_empresa=t.empresa
    WHERE {{proyecto_costo_reversion_local}}<=t.hasta AND p.importe>0
    UNION ALL
    SELECT p.id_empresa, p.id, 'proyectos.material', 'Materiales consumidos por proyectos'
    FROM pr_materiales p JOIN contexto t ON p.id_empresa=t.empresa
    WHERE p.fecha<=t.hasta AND p.importe>0
    UNION ALL
    SELECT p.id_empresa, p.id, 'proyectos.material.reversion', 'Devoluciones de materiales de proyectos'
    FROM pr_materiales p JOIN contexto t ON p.id_empresa=t.empresa
    WHERE {{proyecto_material_reversion_local}}<=t.hasta AND p.importe>0
    UNION ALL
    SELECT i.id_empresa, i.id, 'comercial.importacion-liquidacion', 'Liquidaciones de importaciones'
    FROM com_importaciones_compra i JOIN contexto t ON i.id_empresa=t.empresa
    WHERE i.estado='liquidada' AND i.fecha_liquidacion<=t.hasta
    UNION ALL
    SELECT a.id_empresa, a.id, 'activos.alta', 'Altas de activos fijos'
    FROM af_activos a JOIN contexto t ON a.id_empresa = t.empresa
    WHERE a.fecha_adquisicion <= t.hasta AND a.costo > 0
    UNION ALL
    SELECT a.id_empresa, a.id, 'activos.depreciacion', 'Depreciaciones'
    FROM af_depreciaciones a JOIN contexto t ON a.id_empresa = t.empresa
    WHERE a.importe > 0 AND a.periodo <= t.hasta
      AND ({{depreciacion_local}} <= t.hasta OR {{fin_mes_depreciacion}} <= t.hasta)
    UNION ALL
    SELECT m.id_empresa, m.id, 'activos.baja', 'Bajas de activos fijos'
    FROM af_movimientos m JOIN contexto t ON m.id_empresa = t.empresa
    JOIN af_activos a ON a.id_empresa = m.id_empresa AND a.id = m.id_activo
    WHERE m.fecha <= t.hasta AND m.tipo = 'baja' AND a.costo > 0
    UNION ALL
    SELECT p.id_empresa, p.id, 'rrhh.prestamo', 'Préstamos y anticipos aprobados'
    FROM rh_procesos p JOIN contexto t ON p.id_empresa = t.empresa
    WHERE p.seccion = 'prestamos' AND p.estado = 'aprobado' AND p.importe > 0 AND (p.inicio <= t.hasta OR EXISTS (
        SELECT 1 FROM co_asientos a WHERE a.id_empresa = p.id_empresa AND a.origen = 'rrhh.prestamo' AND a.id_origen = p.id AND a.fecha <= t.hasta))
    UNION ALL
    SELECT p.id_empresa, p.id, 'rrhh.cobro', 'Cobros de préstamos'
    FROM rh_procesos p JOIN contexto t ON p.id_empresa = t.empresa
    WHERE p.seccion = 'cobros' AND p.estado = 'aprobado' AND p.importe > 0 AND p.inicio <= t.hasta
    UNION ALL
    SELECT n.id_empresa, n.id, 'rrhh.pago', 'Nóminas pagadas'
    FROM rh_nominas n JOIN contexto t ON n.id_empresa = t.empresa
    WHERE n.estado = 'pagada' AND ({{pago_local}} <= t.hasta OR EXISTS (
        SELECT 1 FROM co_asientos a WHERE a.id_empresa = n.id_empresa AND a.origen = 'rrhh.pago' AND a.id_origen = n.id AND a.fecha <= t.hasta))
      AND EXISTS (SELECT 1 FROM rh_roles r WHERE r.id_empresa = n.id_empresa AND r.id_nomina = n.id AND r.neto > 0)
    UNION ALL
    SELECT n.id_empresa, COALESCE(r.id, n.id),
           CASE WHEN r.id IS NULL THEN 'rrhh.nomina' ELSE 'rrhh.recierre' END, 'Nóminas cerradas o pagadas'
    FROM rh_nominas n JOIN contexto t ON n.id_empresa = t.empresa
    LEFT JOIN (SELECT id_empresa, id_nomina, MAX(id) AS id FROM rh_reaperturas GROUP BY id_empresa, id_nomina) r
      ON r.id_empresa = n.id_empresa AND r.id_nomina = n.id
    WHERE n.estado IN ('cerrada', 'pagada') AND {{fin_mes_nomina}} <= t.hasta
      AND EXISTS (SELECT 1 FROM rh_roles r WHERE r.id_empresa = n.id_empresa AND r.id_nomina = n.id AND r.ingresos > 0)
    UNION ALL
    SELECT p.id_empresa, p.id, 'rrhh.liquidacion', 'Liquidaciones laborales aprobadas'
    FROM rh_procesos p JOIN contexto t ON p.id_empresa = t.empresa
    WHERE p.seccion = 'liquidaciones' AND p.estado = 'aprobado' AND p.inicio <= t.hasta
      AND COALESCE(CAST({{liquidacion_bruto}} AS DECIMAL(30,0)), p.importe) > 0
    UNION ALL
    SELECT p.id_empresa, p.id, 'rrhh.liquidacion.pago', 'Pagos de liquidaciones laborales'
    FROM rh_procesos p JOIN contexto t ON p.id_empresa=t.empresa
    WHERE p.seccion='liquidaciones' AND p.estado='aprobado' AND p.importe>0
      AND DATE({{liquidacion_pago}}) <= t.hasta
), cobertura AS (
    SELECT o.*, CASE WHEN EXISTS (
        SELECT 1 FROM co_asientos a JOIN contexto t ON a.id_empresa = t.empresa
        WHERE a.id_empresa = o.id_empresa AND a.origen = o.origen AND a.id_origen = o.id
          AND a.fecha <= t.hasta
    ) THEN 0 ELSE 1 END AS pendiente
    FROM operaciones o
)
SELECT grupo, COUNT(*) AS operaciones,
       COUNT(CASE WHEN pendiente = 1 THEN 1 END) AS sin_asiento,
       MIN(CASE WHEN pendiente = 1 THEN id END) AS primer_pendiente
FROM cobertura GROUP BY grupo ORDER BY grupo
