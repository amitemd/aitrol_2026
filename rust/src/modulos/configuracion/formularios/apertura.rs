use super::*;
use crate::modulos::panel::ruta_nativa;

pub(super) fn presentacion(db: &impl Consulta) -> &'static str {
    db.sql(
        "JSON_UNQUOTE(JSON_EXTRACT(v.campos, '$[0].presentacion'))",
        "(v.campos::json->0->>'presentacion')",
    )
}

fn ventanas(db: &mut Conexion, sesion: &Sesion, id: u64) -> Result<Vec<(String, String)>, Error> {
    let menu = sesion.cuenta.menu(db)?;
    let mut opciones = vec![("dashboard".to_owned(), "Panel general".to_owned())];
    for item in &menu {
        let Some(ruta) = item.ruta.as_deref() else {
            continue;
        };
        if ruta.ends_with(".create") {
            continue;
        }
        if matches!(ruta, "dashboard" | "swagger.index") || ruta_nativa(ruta).is_none() {
            continue;
        }
        let nombre = menu.iter().find(|p| Some(p.id) == item.padre).map_or_else(
            || item.nombre.clone(),
            |p| format!("{} · {}", p.nombre, item.nombre),
        );
        opciones.push((ruta.to_owned(), nombre));
    }
    opciones[1..].sort_by(|a, b| a.1.cmp(&b.1));
    for (ruta, permiso, nombre) in [
        (
            "clientes.create",
            "clientes.lista",
            "Clientes · Nuevo cliente",
        ),
        (
            "proveedores.create",
            "proveedores.lista",
            "Proveedores · Nuevo proveedor",
        ),
    ] {
        if sesion.cuenta.permiso(permiso, "escribir") {
            opciones.push((ruta.to_owned(), nombre.to_owned()));
        }
    }
    for &base in predeterminados::Base::ACTIVAS {
        if sesion.cuenta.permiso(base.permiso(), "escribir") {
            opciones.push((origen_base(base), base.titulo().to_owned()));
        }
    }
    if sesion.cuenta.permiso(CATALOGO, "leer") {
        let exclusion = predeterminados::exclusion(db, "v");
        let formularios: Vec<(u64, String, String)> = db.exec(
            format!("SELECT f.id, v.titulo, v.campos FROM formularios_dinamicos f
                JOIN formularios_versiones v ON v.id_formulario=f.id
                WHERE f.id_empresa=? AND f.id<>?{exclusion}
                AND v.revision=(SELECT MAX(p.revision) FROM formularios_versiones p WHERE p.id_formulario=f.id)
                ORDER BY v.titulo, f.id"), (sesion.empresa, id))?;
        for (origen, titulo, contenido) in formularios {
            let esquema: Vec<Value> = serde_json::from_str(&contenido).map_err(|_| Error::Base)?;
            if datos::autorizar(&esquema, sesion).is_ok() {
                opciones.push((clave_publicada(origen), format!("{titulo} · #{origen}")));
            }
        }
    }
    Ok(opciones)
}

fn origen_base(base: predeterminados::Base) -> String {
    format!("{}.create", base.permiso().trim_end_matches(".index"))
}

pub(crate) fn origen_activo(activa: &str, contenido: &str) -> String {
    for directorio in ["clientes", "proveedores"] {
        if activa == format!("{directorio}.index")
            && contenido.contains(&format!(
                r#"action="/{directorio}" class="card ficha-cliente""#
            ))
        {
            return format!("{directorio}.create");
        }
    }
    if contenido.contains("data-formulario-extension")
        && let Some(base) = predeterminados::Base::ACTIVAS
            .iter()
            .find(|base| base.permiso() == activa)
    {
        return origen_base(*base);
    }
    activa.to_owned()
}

fn publicado(db: &mut Conexion, sesion: &Sesion, id: u64) -> Result<(u64, String, String), Error> {
    if !sesion.cuenta.permiso(EDITOR, "leer") {
        return Err(Error::Estado(StatusCode::FORBIDDEN));
    }
    let documento = version(db, sesion.empresa, id)?;
    let esquema = campos(&documento)?;
    if !es_modal(&esquema) || predeterminados::base_de(&esquema).is_some() {
        return Err(Error::Estado(StatusCode::NOT_FOUND));
    }
    datos::autorizar(&esquema, sesion)?;
    Ok((
        documento.1,
        documento.2,
        esquema[0]["lienzo"]["pagina"]
            .as_str()
            .unwrap_or_default()
            .to_owned(),
    ))
}

pub(super) async fn ver(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path(id): Path<u64>,
    Query(q): Query<HashMap<String, String>>,
) -> Response {
    administracion::ejecutar(estado, headers, Acceso::Permiso(EDITOR, "actualizar"), false, move |db, sesion| {
        let (rev, titulo, original) = publicado(db, &sesion, id)?;
        let esquema = campos(&borrador(db, sesion.empresa, id, false)?)?;
        let ajuste = &esquema[0]["apertura_modal"];
        let pagina = ajuste["pagina"].as_str().unwrap_or(&original);
        let etiqueta = ajuste["boton"].as_str().unwrap_or(&titulo);
        let flotante = ajuste["posicion"] == "flotante";
        let filtros = listado::Filtros::leer(&q);
        let mut html = encabezado("Configurar apertura", "bi-window", "Volver al diseñador", &filtros.url(DISENO, None), "");
        write!(html, r#"<form class="card mx-auto mt-3" style="max-width:48rem" method="post" action="{}">
            <div class="card-header"><strong>{}</strong> · Revisión publicada {rev}</div>
            <input type="hidden" name="revision" value="{rev}">
            <input type="hidden" name="cambio" value="{}">
            <div class="card-body"><p>El botón abrirá el formulario sobre la ventana elegida. Al cerrar volverás al mismo lugar.</p>
            <label class="form-label" for="fd-ventana">Página o formulario de origen</label>
            <select class="form-select" id="fd-ventana" name="ventana">
            <option value="">Sin botón de acceso</option>"#,
            e(&filtros.url(&format!("{DISENO}/{id}/apertura"), None)), e(&titulo), ajuste["cambio"].as_u64().unwrap_or(0)).unwrap();
        let opciones = ventanas(db, &sesion, id)?;
        if !pagina.is_empty() && !opciones.iter().any(|(ruta, _)| ruta == pagina) {
            html.push_str(r#"<option selected disabled>Origen anterior no disponible. Elige otro.</option>"#);
        }
        for (grupo, etiqueta) in ["Páginas", "Formularios predeterminados", "Formularios publicados"].iter().enumerate() {
            let mut abierto = false;
            for (ruta, nombre) in &opciones {
                let tipo = if ruta.starts_with(CATALOGO) && ruta.contains(':') { 2 }
                    else if ruta.ends_with(".create") { 1 } else { 0 };
                if tipo != grupo { continue; }
                if !abierto {
                    write!(html, r#"<optgroup label="{etiqueta}">"#).unwrap();
                    abierto = true;
                }
                let marca = if ruta == pagina { " selected" } else { "" };
                write!(html, r#"<option value="{}"{marca}>{}</option>"#, e(ruta), e(nombre)).unwrap();
            }
            if abierto { html.push_str("</optgroup>"); }
        }
        write!(html, r#"</select><div class="row g-3 mt-1">
            <div class="col-md-7"><label class="form-label" for="fd-boton">Texto del botón</label>
            <input class="form-control" id="fd-boton" name="boton" maxlength="120" value="{}" placeholder="{}"></div>
            <div class="col-md-5"><label class="form-label" for="fd-posicion">Ubicación del botón</label>
            <select class="form-select" id="fd-posicion" name="posicion">
            <option value="superior">Barra superior</option><option value="flotante"{}>Flotante inferior</option></select></div></div>
            <p class="small text-body-secondary mt-3 mb-0">Esta configuración reemplaza el acceso directo del diseño para este modal. Se aplica a la empresa activa sin cambiar los campos ni las respuestas.</p></div>
            <div class="card-footer text-end"><button type="submit" class="btn btn-primary">Guardar apertura</button></div></form>{CIERRE_CONTENIDO}"#,
            e(etiqueta), e(&titulo), if flotante {" selected"} else {""}).unwrap();
        sesion.pagina(db, "Configurar apertura", EDITOR, &html)
    }).await
}

fn configurar(datos: &Value, opciones: &[(String, String)], anterior: u64) -> Result<Value, Error> {
    let pagina = datos["ventana"]
        .as_str()
        .filter(|ruta| ruta.is_empty() || opciones.iter().any(|(r, _)| r == ruta))
        .ok_or(Error::Campo(
            "ventana",
            "Selecciona una página o un formulario disponible.",
        ))?;
    let posicion = datos["posicion"]
        .as_str()
        .filter(|p| matches!(*p, "superior" | "flotante"))
        .ok_or(Error::Campo("posicion", "Selecciona una ubicación válida."))?;
    let boton = datos["boton"].as_str().unwrap_or_default().trim();
    if boton.chars().count() > 120 || boton.chars().any(char::is_control) {
        return Err(Error::Campo(
            "boton",
            "Usa hasta 120 caracteres en una sola línea.",
        ));
    }
    if entero(&datos["cambio"]) != Some(anterior) {
        return Err(Error::Conflicto(
            "La apertura cambió. Vuelve a abrir la configuración.",
        ));
    }
    Ok(json!({"pagina":pagina,"boton":boton,"posicion":posicion,"cambio":anterior+1}))
}

pub(super) async fn guardar(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path(id): Path<u64>,
    Query(q): Query<HashMap<String, String>>,
    request: Request,
) -> Response {
    let datos = match administracion::datos(request).await {
        Ok(d) => d,
        Err(r) => return r,
    };
    administracion::ejecutar(estado, headers, Acceso::Permiso(EDITOR, "actualizar"), true, move |db, sesion| {
        db.escritura(|db| -> Result<(), Error> {
            let mut esquema = campos(&borrador(db, sesion.empresa, id, true)?)?;
            let (rev, _, _) = publicado(db, &sesion, id)?;
            revision(&datos["revision"], rev)?;
            let cambio = esquema[0]["apertura_modal"]["cambio"].as_u64().unwrap_or(0);
            esquema[0]["apertura_modal"] = configurar(&datos, &ventanas(db, &sesion, id)?, cambio)?;
            db.exec_drop("UPDATE formularios_dinamicos SET campos=?, updated_at=CURRENT_TIMESTAMP WHERE id_empresa=? AND id=?",
                (serde_json::to_string(&esquema).map_err(|_| Error::Base)?, sesion.empresa, id))?;
            Ok(())
        })?;
        Ok(sesion.resultado(&listado::Filtros::leer(&q).url(DISENO, Some("apertura=1")), "Apertura guardada.", false))
    }).await
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn distingue_el_formulario_de_compra_del_listado() {
        assert_eq!(
            origen_activo(
                "clientes.index",
                r#"<form action="/clientes" class="card ficha-cliente">"#
            ),
            "clientes.create"
        );
        assert_eq!(
            origen_activo(
                "clientes.index",
                r#"<form action="/clientes/5" class="card ficha-cliente">"#
            ),
            "clientes.index"
        );
        assert_eq!(
            origen_activo(
                "compras.documentos.index",
                "<form data-formulario-extension>"
            ),
            "compras.documentos.create"
        );
        assert_eq!(
            origen_activo("compras.documentos.index", "<table>"),
            "compras.documentos.index"
        );
        assert_eq!(
            origen_activo(&clave_publicada(72), "<form>"),
            clave_publicada(72)
        );
    }

    #[test]
    fn apertura_admite_solo_ventanas_disponibles_y_evita_sobrescribir_cambios() {
        let opciones = [("clientes.index".to_owned(), "Clientes".to_owned())];
        let mut datos = json!({"ventana":"clientes.index","posicion":"flotante","boton":" Registrar visita ","cambio":"0"});
        let ajuste = configurar(&datos, &opciones, 0).unwrap();
        assert_eq!(ajuste["boton"], "Registrar visita");
        assert_eq!(ajuste["cambio"], 1);
        assert!(configurar(&datos, &opciones, 1).is_err());
        datos["ventana"] = json!("otra.index");
        assert!(configurar(&datos, &opciones, 0).is_err());
        datos["ventana"] = json!("");
        assert_eq!(configurar(&datos, &opciones, 0).unwrap()["pagina"], "");
        datos["posicion"] = json!("otra");
        assert!(configurar(&datos, &opciones, 0).is_err());
    }
}
