use super::*;

const TABLA: &str = "hosp_despacho_devoluciones";

pub(super) fn rutas() -> Router<Estado> {
    Router::new()
        .route(
            "/hospital/estancias/{estancia}/despachos/{id}/devolucion",
            post(registrar),
        )
        .route(
            "/hospital/farmacia/devoluciones/{id}/recepcion",
            post(confirmar),
        )
}

pub(super) fn formulario(
    html: &mut String,
    db: &mut Conexion,
    estancia: u64,
    despacho: u64,
    unidad: &str,
) -> Result<(), Error> {
    if !existe(db, TABLA, None)? {
        return Ok(());
    }
    let clave = identificador().ok_or(Error::Base)?;
    write!(html,r#"<details><summary>Registrar devolución a Farmacia</summary>
        <form class="amb-form" method="post" action="/hospital/estancias/{estancia}/despachos/{despacho}/devolucion">
        <input type="hidden" name="clave" value="{clave}">
        <label>Cantidad a devolver ({})<input name="cantidad" type="number" min="0.001" step="0.001" required></label>
        <label>Motivo y estado del medicamento<textarea name="motivo" maxlength="1000" required></textarea></label>
        <button class="amb-btn hosp-btn-action" type="submit">Registrar devolución</button></form></details>"#,e(unidad)).unwrap();
    Ok(())
}

pub(super) fn historial(
    html: &mut String,
    db: &mut Conexion,
    sesion: &Sesion,
    cifra: &CifradoClinico,
    id: u64,
    unidad: &str,
) -> Result<(), Error> {
    if !existe(db, TABLA, None)? {
        return Ok(());
    }
    let filas: Vec<(u64, u64, String, String, bool)> = db.exec(
        "SELECT r.id,r.cantidad_milesimas,d.lote,r.motivo,r.recibido_at IS NOT NULL
         FROM hosp_despacho_devoluciones r JOIN hosp_dispensacion_despachos d ON d.id=r.id_despacho
         WHERE d.id_dispensacion=? ORDER BY r.id DESC",
        (id,),
    )?;
    if filas.is_empty() {
        return Ok(());
    }
    html.push_str("<h3>Devoluciones</h3>");
    for (id, total, lote, motivo, recibido) in filas {
        let motivo = cifra.abrir(&motivo).map_err(|_| Error::Base)?;
        write!(
            html,
            r#"<article class="amb-record"><strong>{}</strong><p>Lote {} · {}</p><p>{}</p>"#,
            e(&cantidad_visible(total, unidad)),
            e(&lote),
            if recibido {
                "Recibida por Farmacia · pendiente de evaluación"
            } else {
                "Pendiente de recepción en Farmacia"
            },
            e(motivo.as_str().unwrap_or_default())
        )
        .unwrap();
        if !recibido
            && sesion
                .cuenta
                .permiso(&servicios::permiso("farmacia"), "actualizar")
        {
            write!(html,r#"<form method="post" action="/hospital/farmacia/devoluciones/{id}/recepcion"><button class="amb-btn" type="submit">Confirmar recepción de la devolución</button></form>"#).unwrap();
        }
        html.push_str("</article>");
    }
    Ok(())
}

pub(super) fn total(
    db: &mut Conexion,
    dispensacion: u64,
    despacho: Option<u64>,
) -> Result<u64, Error> {
    if !existe(db, TABLA, None)? {
        return Ok(0);
    }
    let suma = db.sql(
        "CAST(COALESCE(SUM(r.cantidad_milesimas),0) AS UNSIGNED)",
        "CAST(COALESCE(SUM(r.cantidad_milesimas),0) AS BIGINT)",
    );
    Ok(db
        .exec_first(
            format!(
                "SELECT {suma} FROM {TABLA} r JOIN {DESPACHOS} d ON d.id=r.id_despacho
        WHERE d.id_dispensacion=? AND d.id=COALESCE(?,d.id)"
            ),
            (dispensacion, despacho),
        )?
        .unwrap_or_default())
}

async fn registrar(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path((estancia, despacho)): Path<(u64, u64)>,
    request: Request,
) -> Response {
    let cifrado = estado.cifrado_clinico.clone();
    let datos = match administracion::datos(request).await {
        Ok(datos) => datos,
        Err(respuesta) => return respuesta,
    };
    administracion::ejecutar(estado,headers,HOSPITAL,true,move |db,sesion| {
        exigir(&sesion,"hospitalizacion.ficha","leer")?;
        exigir(&sesion,&servicios::permiso("enfermeria"),"leer")?;
        exigir(&sesion,&servicios::permiso("enfermeria"),"actualizar")?;
        if !existe(db,TABLA,None)? { return Err(Error::Estado(StatusCode::NOT_FOUND)); }
        let clave = requerido(&datos,"clave",36)?;
        if !uuid_valido(clave) { return Err(Error::Campo("clave","Vuelve a abrir la estancia.")); }
        let cifra = cifrado.as_deref().ok_or(Error::Conflicto("Configura el cifrado clínico."))?;
        let motivo = requerido(&datos,"motivo",1000)?;
        let nota = cifra.sellar_valor(&json!(motivo)).map_err(|_| Error::Base)?;
        transaccion_empresa(db,sesion.empresa,|db| {
            let (orden,dispensacion,cantidad): (u64,u64,u64) = db.exec_first(
                "SELECT s.id,d.id,f.cantidad_milesimas FROM hosp_dispensacion_despachos f JOIN hosp_dispensaciones d ON d.id=f.id_dispensacion
                 JOIN hosp_solicitudes s ON s.id=d.id_solicitud JOIN hosp_estancias e ON e.id=s.id_estancia
                 WHERE e.id_empresa=? AND e.id=? AND f.id=? AND f.recibido_at IS NOT NULL AND d.destino='enfermeria' FOR UPDATE",
                (sesion.empresa,estancia,despacho),
            )?.ok_or(Error::Estado(StatusCode::NOT_FOUND))?;
            if db.exec_first::<u64,_>("SELECT id FROM hosp_despacho_devoluciones WHERE id_despacho=? AND clave=?",(despacho,clave))?.is_some() {
                return Err(Error::Conflicto("La devolución ya está registrada."));
            }
            let saldo = saldo_recibido(db,orden)?.unwrap_or_default();
            let saldo_lote = cantidad.saturating_sub(total(db,dispensacion,Some(despacho))?);
            let devuelto = importe(datos.as_object().ok_or(Error::Base)?,"cantidad",3,1,saldo.min(saldo_lote),false)
                .ok().flatten().ok_or(Error::Campo("cantidad","La devolución supera el saldo de la receta o del despacho."))?;
            let ahora = marca(db);
            db.exec_drop(&format!("INSERT INTO {TABLA} (id_despacho,id_usuario,clave,cantidad_milesimas,motivo,created_at)
                VALUES (?,?,?,?,?,{ahora})"),(despacho,sesion.cuenta.usuario.id,clave,devuelto,&nota))?;
            Ok(())
        })?;
        Ok(Redirect::to(&format!("/hospital/servicios/enfermeria?estancia={estancia}&panel=medicacion#recepcion-medicamentos")).into_response())
    }).await
}

async fn confirmar(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path(id): Path<u64>,
) -> Response {
    administracion::ejecutar(estado,headers,HOSPITAL,true,move |db,sesion| {
        permisos(&sesion,true)?;
        if !existe(db,TABLA,None)? { return Err(Error::Estado(StatusCode::NOT_FOUND)); }
        let orden = transaccion_empresa(db,sesion.empresa,|db| {
            let (orden,sucursal,recibido): (u64,Option<u64>,bool) = db.exec_first(
                "SELECT s.id,b.id_sucursal,r.recibido_at IS NOT NULL
                 FROM hosp_despacho_devoluciones r JOIN hosp_dispensacion_despachos f ON f.id=r.id_despacho
                 JOIN inv_bodegas b ON b.id=f.id_bodega JOIN hosp_dispensaciones d ON d.id=f.id_dispensacion
                 JOIN hosp_solicitudes s ON s.id=d.id_solicitud JOIN hosp_estancias e ON e.id=s.id_estancia
                 WHERE e.id_empresa=? AND r.id=? FOR UPDATE",(sesion.empresa,id),
            )?.ok_or(Error::Estado(StatusCode::NOT_FOUND))?;
            if sucursal.is_none() || sucursal != sesion.sucursal_disponible(db)? {
                return Err(Error::Conflicto("Selecciona la sucursal que despachó el medicamento."));
            }
            if !recibido {
                let ahora = marca(db);
                db.exec_drop(&format!("UPDATE {TABLA} SET id_receptor=?,recibido_at={ahora} WHERE id=?"),(sesion.cuenta.usuario.id,id))?;
            }
            Ok(orden)
        })?;
        Ok(Redirect::to(&Origen::Hospital.ruta(orden)).into_response())
    }).await
}
