use super::*;
use crate::modulos::clinica::cifrado::CifradoClinico;

const RESULTADOS: &[(&str,&str)] = &[("omitida","Omitida"),("rechazada","Rechazada")];

fn permiso() -> String {
    crate::modulos::clinica::servicios::permiso("enfermeria")
}

fn ruta(estancia:u64) -> String {
    format!("/hospital/estancias/{estancia}/consumos")
}

pub(super) fn regreso_enfermeria(estancia:u64) -> String {
    format!("/hospital/servicios/enfermeria?estancia={estancia}&consulta=enfermeria#dosis-programadas")
}

pub(super) async fn programar(State(estado):State<Estado>,headers:HeaderMap,Path(id):Path<u64>,request:Request) -> Response {
    let cifrado=estado.cifrado_clinico.clone();
    let datos=match administracion::datos(request).await { Ok(datos)=>datos,Err(respuesta)=>return respuesta };
    administracion::ejecutar(estado,headers,Acceso::Lectura(FICHA),true,move |db,s| {
        exigir(&s,&permiso(),"actualizar")?;
        let orden=id_valido(&datos["id_solicitud"],"id_solicitud")?.ok_or(Error::Campo("id_solicitud","Selecciona una prescripción."))?;
        let programada=requerido(&datos,"programada_para",16)?;
        if !crate::modulos::clinica::servicios::fecha_hora_valida(programada) {
            return Err(Error::Campo("programada_para","Selecciona la fecha y hora programadas."));
        }
        let programada=programada.replace('T'," ");
        let cifrado=cifrado.as_deref().ok_or(Error::Conflicto("Configura el cifrado clínico."))?;
        let nueva=transaccion_empresa(db,s.empresa,|db| {
            abierta(db,s.empresa,id)?;
            let prescripcion:String=db.exec_first("SELECT contenido FROM hosp_solicitudes WHERE id=? AND id_estancia=?
                AND area='farmacia' AND estado IN ('pendiente','en_atencion','completada')",(orden,id))?
                .ok_or(Error::Estado(StatusCode::NOT_FOUND))?;
            let prescripcion = cifrado.abrir(&prescripcion).map_err(|_|Error::Base)?;
            if prescripcion["destino_medicamento"] == "paciente" {
                return Err(Error::Conflicto("Esta prescripción está indicada para entrega al alta."));
            }
            if prescripcion["id_producto"].as_u64().is_none() {
                return Err(Error::Campo("id_solicitud","Registra una prescripción vinculada a un medicamento del catálogo."));
            }
            let fecha=db.sql("CAST(? AS DATETIME)","CAST(? AS TIMESTAMP)");
            if let Some(dosis)=db.exec_first(format!("SELECT id FROM hosp_dosis_programadas WHERE id_solicitud=? AND programada_para={fecha}"),(orden,&programada))? {
                return Ok(dosis);
            }
            let marca=marca(db);
            Ok(crate::modulos::empresas::insertar_id(db,&format!(
                "INSERT INTO hosp_dosis_programadas (id_solicitud,id_programador,programada_para,created_at)
                 VALUES (?,?,{fecha},{marca})"),(orden,s.cuenta.usuario.id,&programada))?)
        })?;
        let destino = if datos["regreso"] == "enfermeria" { regreso_enfermeria(id) } else { format!("{}?dosis={nueva}#dosis-programadas",ruta(id)) };
        Ok(Redirect::to(&destino).into_response())
    }).await
}

pub(super) async fn no_administrar(
    State(estado):State<Estado>,headers:HeaderMap,Path((id,dosis)):Path<(u64,u64)>,request:Request,
) -> Response {
    let cifrado=estado.cifrado_clinico.clone();
    let datos=match administracion::datos(request).await { Ok(datos)=>datos,Err(respuesta)=>return respuesta };
    administracion::ejecutar(estado,headers,Acceso::Lectura(FICHA),true,move |db,s| {
        exigir(&s,&permiso(),"actualizar")?;
        let resultado=crate::modulos::clinica::hospital::opcion(&datos,"resultado",RESULTADOS)?;
        let motivo=requerido_mayusculo(&datos,"motivo",2000)?;
        let cifrado=cifrado.as_deref().ok_or(Error::Conflicto("Configura el cifrado clínico."))?;
        let motivo=cifrado.sellar_valor(&json!(motivo)).map_err(|_|Error::Base)?;
        transaccion_empresa(db,s.empresa,|db| {
            abierta(db,s.empresa,id)?;
            let estado:String=db.exec_first("SELECT d.estado FROM hosp_dosis_programadas d JOIN hosp_solicitudes s ON s.id=d.id_solicitud
                WHERE d.id=? AND s.id_estancia=?",(dosis,id))?.ok_or(Error::Estado(StatusCode::NOT_FOUND))?;
            if estado!="programada" { return Err(Error::Conflicto("La dosis ya tiene un resultado registrado.")); }
            let marca=marca(db);
            db.exec_drop(&format!("UPDATE hosp_dosis_programadas SET estado=?,motivo=?,id_responsable=?,resuelta_at={marca} WHERE id=?"),
                (resultado,motivo,s.cuenta.usuario.id,dosis))?;
            Ok(())
        })?;
        let destino = if datos["regreso"] == "enfermeria" { regreso_enfermeria(id) } else { format!("{}#dosis-programadas",ruta(id)) };
        Ok(Redirect::to(&destino).into_response())
    }).await
}

pub(super) fn validar_para_administracion(db:&mut Conexion,dosis:Option<u64>,orden:Option<u64>) -> Result<(),Error> {
    let dosis=dosis.ok_or(Error::Campo("id_dosis","Abre una dosis programada para registrar la administración."))?;
    let estado:String=db.exec_first("SELECT estado FROM hosp_dosis_programadas WHERE id=? AND id_solicitud=?",(dosis,orden))?
        .ok_or(Error::Campo("id_dosis","La dosis no pertenece a esta prescripción."))?;
    if estado!="programada" { return Err(Error::Conflicto("La dosis ya tiene un resultado registrado.")); }
    Ok(())
}

pub(in crate::modulos::clinica) fn conciliar_al_egreso(
    db:&mut Conexion,id:u64,actor:u64,conciliacion:Option<&str>,cifrado:&CifradoClinico,
) -> Result<(),Error> {
    if !tiene_prescripcion_vigente(db,id)? { return Ok(()); }
    let conciliacion=conciliacion.ok_or(Error::Campo("hosp_epicrisis","Documenta la conciliación de medicamentos antes del egreso."))?;
    let motivo=cifrado.sellar_valor(&json!(conciliacion)).map_err(|_|Error::Base)?;
    let marca=marca(db);
    db.exec_drop(&format!("UPDATE hosp_dosis_programadas SET estado='cancelada',motivo=?,id_responsable=?,resuelta_at={marca}
        WHERE estado='programada' AND id_solicitud IN (SELECT id FROM hosp_solicitudes WHERE id_estancia=? AND area='farmacia')"),
        (motivo,actor,id))?;
    Ok(())
}

pub(in crate::modulos::clinica) fn tiene_prescripcion_vigente(db:&mut Conexion,id:u64) -> Result<bool,Error> {
    Ok(db.exec_first::<u64,_>("SELECT id FROM hosp_solicitudes WHERE id_estancia=? AND area='farmacia'
        AND estado<>'cancelada' LIMIT 1",(id,))?.is_some())
}

pub(super) fn panel(
    html:&mut String,db:&mut Conexion,s:&Sesion,id:u64,activa:bool,cifrado:Option<&CifradoClinico>,
    seleccion:Option<u64>,elegida:Option<u64>,enfermeria:bool,
) -> Result<Option<(u64,u64)>,Error> {
    let edita=activa && cifrado.is_some() && s.cuenta.permiso(&permiso(),"actualizar");
    if !edita && !s.cuenta.permiso(&permiso(),"leer") { return Ok(None); }
    let ruta=ruta(id);
    let regreso = if enfermeria { r#"<input type="hidden" name="regreso" value="enfermeria">"# } else { "" };
    if enfermeria {
        super::super::dispensacion::recepciones(html,db,s,id,edita,cifrado)?;
        html.push_str(r#"<section class="amb-panel" id="indicaciones-medicamentos"><div class="amb-panel-head"><h2>Indicaciones médicas de medicación</h2></div><div class="hosp-panel-contenido">"#);
        let ordenes:Vec<(u64,String,String,String)>=db.exec("SELECT s.id,s.contenido,s.estado,u.name FROM hosp_solicitudes s
            JOIN users u ON u.id=s.id_usuario WHERE s.id_estancia=? AND s.area='farmacia' AND s.estado<>'cancelada'
            ORDER BY s.id DESC LIMIT 200",(id,))?;
        if ordenes.is_empty() { html.push_str("<p>Esta estancia no tiene prescripciones activas.</p>"); }
        for (orden, contenido, estado, autor) in ordenes {
            let datos=cifrado.and_then(|c|c.abrir(&contenido).ok()).unwrap_or_default();
            let estado=match estado.as_str() { "completada"=>"Dispensada", "en_atencion"=>"En atención por Farmacia", _=>"Pendiente en Farmacia" };
            write!(html,r#"<article class="amb-record"><strong>{}</strong><p>Orden #{orden} · {} · {estado}</p>"#,
                e(datos["titulo"].as_str().unwrap_or("Prescripción")),e(&autor)).unwrap();
            for (valor, etiqueta) in [(&datos["campos"]["pauta"],"Pauta"),(&datos["detalle"],"Indicaciones")] {
                if let Some(texto)=valor.as_str().filter(|v| !v.trim().is_empty()) {
                    write!(html,r#"<p class="hosp-registro-nota"><strong>{etiqueta}</strong> {}</p>"#,e(texto)).unwrap();
                }
            }
            html.push_str("</article>");
        }
        html.push_str("</div></section>");
    }
    html.push_str(r#"<section class="amb-panel" id="dosis-programadas"><div class="amb-panel-head">
        <h2>Dosis programadas</h2></div><div class="hosp-panel-contenido">"#);
    if edita {
        let ordenes:Vec<(u64,String)>=db.exec("SELECT id,contenido FROM hosp_solicitudes WHERE id_estancia=? AND area='farmacia'
            AND estado IN ('pendiente','en_atencion','completada') ORDER BY CASE WHEN id=COALESCE(?,id) THEN 0 ELSE 1 END,id DESC LIMIT 200",
            (id,seleccion))?;
        let mut opciones=String::new();
        for (orden,contenido) in ordenes {
            let datos=cifrado.and_then(|c|c.abrir(&contenido).ok()).unwrap_or_default();
            if datos["id_producto"].as_u64().is_some() && datos["destino_medicamento"] != "paciente" {
                let marca=if seleccion==Some(orden) {" selected"} else {""};
                write!(opciones,r#"<option value="{orden}"{marca}>#{orden} · {}</option>"#,
                    e(datos["titulo"].as_str().unwrap_or("Prescripción"))).unwrap();
            }
        }
        if !opciones.is_empty() {
            write!(html,r#"<form class="amb-form" method="post" action="{ruta}/dosis">{regreso}
                <label>Prescripción<select name="id_solicitud" required><option value="">Selecciona una prescripción</option>{opciones}</select></label>
                <label>Fecha y hora programadas<input type="datetime-local" name="programada_para" required></label>
                <button class="amb-btn hosp-btn-action" type="submit">Programar dosis</button></form>"#).unwrap();
        }
    }
    type Fila=(u64,u64,String,String,String,String,Option<String>,Option<String>,Option<String>);
    let filas:Vec<Fila>=db.exec("SELECT d.id,s.id,s.contenido,s.estado,d.estado,CONCAT_WS('',d.programada_para),d.motivo,u.name,c.detalle
        FROM hosp_dosis_programadas d JOIN hosp_solicitudes s ON s.id=d.id_solicitud LEFT JOIN users u ON u.id=d.id_responsable
        LEFT JOIN hosp_consumos c ON c.id=d.id_consumo AND c.id_estancia=s.id_estancia
        WHERE s.id_estancia=? ORDER BY CASE WHEN d.id=COALESCE(?,d.id) THEN 0 ELSE 1 END,
        CASE WHEN d.estado='programada' THEN 0 ELSE 1 END,d.programada_para DESC,d.id DESC LIMIT 100",(id,elegida))?;
    if filas.is_empty() { html.push_str("<p>Sin dosis programadas para esta estancia.</p>"); }
    let mut activa_elegida=None;
    for (dosis,orden,contenido,orden_estado,estado,fecha,motivo,autor,aplicacion) in filas {
        let datos=cifrado.and_then(|c|c.abrir(&contenido).ok()).unwrap_or_default();
        let titulo=datos["titulo"].as_str().unwrap_or("Prescripción");
        let estado_visible=match estado.as_str() {
            "programada" if orden_estado=="cancelada"=>"Prescripción cancelada",
            "programada"=>"Programada",
            "administrada"=>"Administrada",
            "cancelada"=>"Cancelada al egreso",
            otro=>crate::modulos::clinica::hospital::etiqueta(RESULTADOS,otro),
        };
        write!(html,r#"<article class="amb-record" id="dosis-{dosis}"><strong>{}</strong><p>{} · {} · Orden #{orden}</p>"#,
            e(titulo),crate::modulos::clinica::listado::fecha_visible(&fecha),e(estado_visible)).unwrap();
        if let Some(pauta)=datos["campos"]["pauta"].as_str() { write!(html,"<p>{}</p>",e(pauta)).unwrap(); }
        if let Some(motivo)=motivo.and_then(|m|cifrado?.abrir(&m).ok()) {
            write!(html,"<p>{}</p>",e(motivo.as_str().unwrap_or_default())).unwrap();
        }
        if let Some(autor)=autor { write!(html,"<p>Registrado por {}</p>",e(&autor)).unwrap(); }
        if enfermeria && let Some(aplicacion)=aplicacion.and_then(|a|cifrado?.abrir(&a).ok()) {
            for (campo,etiqueta) in [("dosis","Dosis aplicada"),("via","Vía"),("administrado_en","Hora real"),("nota","Observaciones")] {
                if let Some(valor)=aplicacion[campo].as_str() {
                    let valor = if campo=="administrado_en" { super::super::listado::fecha_visible(valor) } else { e(valor) };
                    write!(html,r#"<p class="hosp-registro-nota"><strong>{etiqueta}</strong> {valor}</p>"#).unwrap();
                }
            }
        }
        if edita && estado=="programada" {
            let saldo = if matches!(orden_estado.as_str(),"completada"|"en_atencion") && datos["destino_medicamento"] != "paciente" {
                super::super::dispensacion::saldo_recibido(db,orden)?
            } else { None };
            let disponible = match saldo {
                Some(saldo) => enfermeria && saldo > 0,
                None => orden_estado=="completada" && datos["destino_medicamento"] != "paciente",
            };
            if disponible {
                if enfermeria {
                    if let Some(producto)=datos["id_producto"].as_u64() {
                        let unidad = saldo.map(|_| datos["posologia"]["amb_unidad_cantidad"].as_str().unwrap_or("unidad de la pauta"));
                        formulario_administracion(html,db,s.empresa,&ruta,dosis,orden,producto,titulo,unidad)?;
                    }
                } else {
                    write!(html,r##"<a class="amb-btn" href="{ruta}?dosis={dosis}#registrar-consumo">Registrar administración</a>"##).unwrap();
                }
                if elegida==Some(dosis) { activa_elegida=Some((dosis,orden)); }
            } else if saldo == Some(0) {
                html.push_str("<p>Sin cantidad recibida disponible. Revisa los despachos de Farmacia.</p>");
            }
            write!(html,r#"<details><summary>Registrar dosis no administrada</summary>
                <form class="amb-form" method="post" action="{ruta}/dosis/{dosis}/resultado">{regreso}
                <label>Resultado<select name="resultado" required>"#).unwrap();
            opciones(html,RESULTADOS);
            html.push_str(r#"</select></label><label>Motivo<textarea name="motivo" maxlength="2000" required></textarea></label>
                <button class="amb-btn" type="submit">Guardar resultado</button></form></details>"#);
        }
        html.push_str("</article>");
    }
    html.push_str("</div></section>");
    Ok(activa_elegida)
}

fn formulario_administracion(html:&mut String,db:&mut Conexion,empresa:u64,ruta:&str,dosis:u64,orden:u64,producto:u64,titulo:&str,unidad_pauta:Option<&str>) -> Result<(),Error> {
    let unidad:Option<String>=db.exec_first("SELECT unidad FROM inv_productos WHERE id_empresa=? AND id=? AND activo AND tipo_producto='producto'",(empresa,producto))?;
    let Some(unidad)=unidad else { return Ok(()); };
    let clave=identificador().ok_or(Error::Base)?;
    let pauta = unidad_pauta.map_or_else(String::new, |unidad| format!(
        r#"<label>Cantidad aplicada ({})<input name="cantidad_pauta" type="number" min="0.001" step="0.001" required></label>"#,e(unidad)
    ));
    write!(html,r#"<details><summary>Registrar administración</summary><form class="amb-form" method="post" action="{ruta}">
        <input type="hidden" name="regreso" value="enfermeria"><input type="hidden" name="tipo" value="medicamento">
        <input type="hidden" name="clave" value="{clave}"><input type="hidden" name="id_dosis" value="{dosis}">
        <input type="hidden" name="id_solicitud" value="{orden}"><input type="hidden" name="id_producto" value="{producto}">
        <p><strong>{}</strong></p><div class="hosp-form-grid">
        <label>Dosis aplicada y unidad<input name="dosis" maxlength="100" required></label>
        <label>Vía de administración<input name="via" maxlength="80" required></label>
        <label>Fecha y hora de aplicación<input name="administrado_en" type="datetime-local" required></label>
        {pauta}<label>Cantidad consumida ({})<input name="cantidad" type="number" min="0.001" max="1000000" step="0.001" required></label></div>
        <label>Observaciones<textarea name="detalle" maxlength="2000"></textarea></label>
        <button class="amb-btn hosp-btn-action" type="submit">Guardar administración</button></form></details>"#,e(titulo),e(&unidad)).unwrap();
    Ok(())
}
