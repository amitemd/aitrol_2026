use std::{collections::HashMap, fmt::Write};

use axum::{
    Json, Router,
    extract::{Path, Query, Request, State},
    http::{HeaderMap, Method, StatusCode, header},
    response::{IntoResponse, Redirect, Response},
    routing::get,
};
use mysql::{Params, Value as Sql};
use serde_json::{Value, json};

use super::{
    clientes::presentacion::menu_contextual,
    configuracion::{
        administracion::{self, Acceso, Error, Sesion, bandera, entero, opcional},
        persistencia::marca,
    },
    empresas::insertar_id,
    selectores,
};
use crate::{
    nativo::Estado,
    persistencia::{Conexion, Consulta},
    vista_acceso::escapar as e,
};

#[path = "activos_fijos_escrituras.rs"]
mod escrituras;
#[path = "activos_fijos_api.rs"]
mod api;

const BASE: &str = "/activos-fijos";
const NO_ENCONTRADO: Error = Error::Estado(StatusCode::NOT_FOUND);
type Campo = (&'static str, &'static str, &'static str);

struct ContextoActivo {
    empresa: u64,
    usuario: u64,
    sucursal: Option<u64>,
    periodo: Option<u16>,
}

impl ContextoActivo {
    fn web(db: &mut Conexion, sesion: &Sesion) -> Result<Self, Error> {
        Ok(Self {
            empresa: sesion.empresa,
            usuario: sesion.cuenta.usuario.id,
            sucursal: sesion.sucursal().ok(),
            periodo: Some(sesion.periodo(db)?),
        })
    }

    fn sucursal(&self) -> Result<u64, Error> {
        self.sucursal.ok_or(Error::Conflicto("Selecciona una sucursal para continuar."))
    }
}

const SECCIONES: &[(&str, &str, &str, &str)] = &[
    (
        "activos",
        "Registro de activos",
        "bi-building-check",
        "Nuevo activo",
    ),
    ("grupos", "Grupos", "bi-grid", "Nuevo grupo"),
    ("tipos", "Tipos", "bi-folder", "Nuevo tipo"),
    ("subtipos", "Subtipos", "bi-folder2-open", "Nuevo subtipo"),
    (
        "ubicaciones",
        "Ubicaciones",
        "bi-geo-alt",
        "Nueva ubicación",
    ),
    ("adquisiciones", "Adquisiciones", "bi-receipt", ""),
    (
        "movimientos",
        "Movimientos y bajas",
        "bi-arrow-left-right",
        "Nuevo movimiento",
    ),
    (
        "depreciaciones",
        "Depreciaciones",
        "bi-graph-down",
        "Registrar depreciación",
    ),
    (
        "ordenes",
        "Órdenes de mantenimiento",
        "bi-tools",
        "Nueva orden",
    ),
    ("reportes", "Reportes", "bi-bar-chart-line", ""),
];

#[derive(Clone, Copy)]
struct Seccion(
    &'static str,
    &'static str,
    &'static str,
    &'static str,
    &'static str,
);

const PERMISOS: &[&str] = &[
    "activos-fijos.activos.index",
    "activos-fijos.grupos.index",
    "activos-fijos.tipos.index",
    "activos-fijos.subtipos.index",
    "activos-fijos.ubicaciones.index",
    "activos-fijos.adquisiciones.index",
    "activos-fijos.movimientos.index",
    "activos-fijos.depreciaciones.index",
    "activos-fijos.ordenes.index",
    "activos-fijos.reportes.index",
];
const RUTAS: &[&str] = &[
    "/activos-fijos/activos",
    "/activos-fijos/grupos",
    "/activos-fijos/tipos",
    "/activos-fijos/subtipos",
    "/activos-fijos/ubicaciones",
    "/activos-fijos/adquisiciones",
    "/activos-fijos/movimientos",
    "/activos-fijos/depreciaciones",
    "/activos-fijos/ordenes",
    "/activos-fijos/reportes",
];

pub(crate) fn ruta_menu(permiso: &str) -> Option<&'static str> {
    PERMISOS
        .iter()
        .position(|p| *p == permiso)
        .map(|i| RUTAS[i])
}

pub(crate) fn icono_menu(permiso: &str) -> Option<&'static str> {
    PERMISOS
        .iter()
        .position(|p| *p == permiso)
        .map(|i| SECCIONES[i].2)
}

fn seccion(clave: &str) -> Option<Seccion> {
    SECCIONES
        .iter()
        .zip(PERMISOS)
        .find(|(s, _)| s.0 == clave)
        .map(|(&(clave, titulo, icono, alta), permiso)| {
            Seccion(clave, titulo, icono, alta, permiso)
        })
}

impl Seccion {
    fn catalogo(self) -> bool {
        matches!(self.0, "grupos" | "tipos" | "subtipos" | "ubicaciones")
    }
    fn padre(self) -> Option<&'static str> {
        match self.0 {
            "tipos" => Some("grupos"),
            "subtipos" => Some("tipos"),
            _ => None,
        }
    }
    fn historial(self) -> bool {
        matches!(self.0, "movimientos" | "depreciaciones" | "ordenes")
    }
    fn editable(self) -> bool {
        self.catalogo() || matches!(self.0, "activos" | "ordenes")
    }
    fn acceso(self, accion: &'static str) -> Acceso {
        if self.catalogo() {
            Acceso::Permiso(self.4, accion)
        } else {
            Acceso::Operativo(self.4, accion)
        }
    }
    fn columnas(self) -> &'static [Campo] {
        match self.0 {
            "activos" => &[
                ("codigo", "Código", "r.codigo"),
                ("nombre", "Activo", "r.nombre"),
                ("subtipo", "Subtipo", "sub.nombre"),
                ("ubicacion", "Ubicación", "ubi.nombre"),
                ("responsable", "Responsable", "u.name"),
                ESTADO_BIEN,
            ],
            "adquisiciones" => &[
                ("codigo", "Código", "r.codigo"),
                ("nombre", "Activo", "r.nombre"),
                (
                    "fecha_adquisicion",
                    "Fecha de adquisición",
                    "r.fecha_adquisicion",
                ),
                ("factura", "Documento de compra", "doc.numero"),
                ("proveedor", "Proveedor", "doc.tercero"),
                ("compra_anulada_at", "Compra anulada el", "doc.anulado_at"),
                COSTO,
            ],
            "reportes" => &[
                ("codigo", "Código", "r.codigo"),
                ("nombre", "Activo", "r.nombre"),
                ("grupo", "Grupo", "grupo.nombre"),
                ESTADO_BIEN,
                COSTO,
                DEPRECIADO,
                LIBROS,
            ],
            "movimientos" => &[
                ("codigo_activo", "Código", "b.codigo"),
                ("nombre", "Activo", "b.nombre"),
                ("tipo", "Movimiento", "r.tipo"),
                ("fecha", "Fecha", "r.fecha"),
                ("motivo", "Motivo", "r.motivo"),
            ],
            "depreciaciones" => &[
                ("codigo_activo", "Código", "b.codigo"),
                ("nombre", "Activo", "b.nombre"),
                ("periodo", "Período", "r.periodo"),
                ("importe", "Cuota", "r.importe"),
                ("acumulado", "Acumulado", "r.acumulado"),
                ("valor_libros", "Valor en libros", "r.valor_libros"),
            ],
            "ordenes" => &[
                ("codigo_activo", "Código", "b.codigo"),
                ("nombre", "Activo", "b.nombre"),
                ("tipo", "Mantenimiento", "r.tipo"),
                ("fecha_programada", "Fecha programada", "r.fecha_programada"),
                ("estado", "Estado", "r.estado"),
            ],
            "tipos" => &[
                ("codigo", "Código", "r.codigo"),
                ("nombre", "Tipo", "r.nombre"),
                ("padre", "Grupo", "p.nombre"),
                ESTADO_CATALOGO,
            ],
            "subtipos" => &[
                ("codigo", "Código", "r.codigo"),
                ("nombre", "Subtipo", "r.nombre"),
                ("padre", "Tipo", "p.nombre"),
                ("vida_util_meses", "Vida útil sugerida", "r.vida_util_meses"),
                ESTADO_CATALOGO,
            ],
            _ => &[
                ("codigo", "Código", "r.codigo"),
                ("nombre", "Nombre", "r.nombre"),
                ("descripcion", "Descripción", "r.descripcion"),
                ESTADO_CATALOGO,
            ],
        }
    }

    fn adicionales(self) -> &'static [Campo] {
        match self.0 {
            "activos" | "adquisiciones" => &[
                ("descripcion", "Descripción", "r.descripcion"),
                ("marca", "Marca", "r.marca"),
                ("modelo", "Modelo", "r.modelo"),
                ("serie", "Serie", "r.serie"),
                ("grupo", "Grupo", "grupo.nombre"),
                ("tipo", "Tipo", "tipo.nombre"),
                ("subtipo", "Subtipo", "sub.nombre"),
                ("ubicacion", "Ubicación", "ubi.nombre"),
                ("responsable", "Responsable", "u.name"),
                (
                    "fecha_adquisicion",
                    "Fecha de adquisición",
                    "r.fecha_adquisicion",
                ),
                (
                    "inicio_depreciacion",
                    "Inicio de depreciación",
                    "r.inicio_depreciacion",
                ),
                ("vida_util_meses", "Vida útil en meses", "r.vida_util_meses"),
                ("fecha_baja", "Fecha de baja", "r.fecha_baja"),
                ("factura", "Documento de compra", "doc.numero"),
                ("proveedor", "Proveedor", "doc.tercero"),
                COSTO,
                ("valor_residual", "Valor residual", "r.valor_residual"),
                DEPRECIADO,
                LIBROS,
                ESTADO_BIEN,
            ],
            "movimientos" => &[
                ("ubicacion_anterior", "Ubicación anterior", "previo.nombre"),
                (
                    "ubicacion_destino",
                    "Ubicación de destino",
                    "destino.nombre",
                ),
                ("responsable_anterior", "Responsable anterior", "ua.name"),
                ("responsable_destino", "Responsable de destino", "ud.name"),
            ],
            "ordenes" => &[
                ("detalle", "Detalle", "r.detalle"),
                ("resultado", "Resultado", "r.resultado"),
                ("finalizada_at", "Finalizada el", "r.finalizada_at"),
                (
                    "costo_mantenimiento",
                    "Costo de mantenimiento",
                    "r.costo_mantenimiento",
                ),
            ],
            s if matches!(s, "grupos" | "tipos" | "subtipos" | "ubicaciones") => &[
                ("descripcion", "Descripción", "r.descripcion"),
                ("id_padre", "Clasificación superior", "r.id_padre"),
            ],
            _ => &[],
        }
    }

    fn asiento(self) -> Option<&'static str> {
        match self.0 {
            "activos" | "adquisiciones" => Some("activos.alta"),
            "movimientos" => Some("activos.baja"),
            "depreciaciones" => Some("activos.depreciacion"),
            _ => None,
        }
    }
}

const ESTADO_CATALOGO: Campo = (
    "estado",
    "Estado",
    "CASE WHEN r.activo THEN 'activo' ELSE 'inactivo' END",
);
const ESTADO_BIEN: Campo = (
    "estado",
    "Estado",
    "CASE WHEN r.fecha_baja IS NOT NULL THEN 'baja' WHEN r.activo THEN 'activo' ELSE 'inactivo' END",
);
const COSTO: Campo = ("costo", "Costo", "r.costo");
const DEPRECIADO: Campo = ("depreciado", "Depreciación acumulada", "r.depreciado");
const LIBROS: Campo = ("valor_libros", "Valor en libros", "(r.costo-r.depreciado)");

pub(crate) fn rutas() -> Router<Estado> {
    Router::new()
        .route("/activos-fijos/{seccion}", get(indice).post(crear))
        .route(
            "/activos-fijos/{seccion}/{registro}",
            get(detalle).put(editar).post(editar),
        )
        .route("/activos-fijos/{seccion}/crear", get(formulario_nuevo))
        .route(
            "/activos-fijos/{seccion}/{registro}/editar",
            get(formulario_editar),
        )
        .route("/activos-fijos/{seccion}/opciones/{origen}", get(opciones))
        .route("/activos-fijos/reportes/exportar", get(exportar))
        .merge(api::rutas())
}

struct Filtros<'a> {
    q: &'a str,
    activo: &'a str,
    estado: &'a str,
    desde: &'a str,
    hasta: &'a str,
    activo_id: Option<u64>,
    pagina: u64,
    limite: u64,
}

const ESTADOS_ORDEN: &[(&str, &str)] = &[
    ("pendiente", "Pendiente"),
    ("en_proceso", "En proceso"),
    ("completada", "Completada"),
    ("cancelada", "Cancelada"),
];

impl<'a> Filtros<'a> {
    fn leer(datos: &'a HashMap<String, String>, s: Seccion) -> Result<Self, Error> {
        let v = |campo| datos.get(campo).map_or("", |v| v.trim());
        let num = |campo, max| -> Result<Option<u64>, Error> {
            let valor = v(campo);
            if valor.is_empty() {
                return Ok(None);
            }
            valor
                .parse::<u64>()
                .ok()
                .filter(|n| (1..=max).contains(n))
                .map(Some)
                .ok_or(Error::Campo(campo, "Ingresa un número válido."))
        };
        let q = v("q");
        if q.chars().count() > 120 {
            return Err(Error::Campo("q", "Ingresa hasta 120 caracteres."));
        }
        let activo = if s.historial() { "" } else { v("activo") };
        if !matches!(activo, "" | "0" | "1") && !(activo == "2" && !s.catalogo()) {
            return Err(Error::Campo("activo", "Selecciona un estado válido."));
        }
        let estado = if s.0 == "ordenes" { v("estado") } else { "" };
        if !estado.is_empty() && !ESTADOS_ORDEN.iter().any(|(valor, _)| *valor == estado) {
            return Err(Error::Campo("estado", "Selecciona un estado válido."));
        }
        let (desde, hasta) = if s.catalogo() || s.historial() {
            ("", "")
        } else {
            (v("desde"), v("hasta"))
        };
        for (campo, valor) in [("desde", desde), ("hasta", hasta)] {
            if !valor.is_empty() && !aitrol::fiscal::fecha_iso_valida(valor) {
                return Err(Error::Campo(campo, "Ingresa una fecha válida."));
            }
        }
        if !hasta.is_empty() && desde > hasta {
            return Err(Error::Campo(
                "hasta",
                "La fecha debe ser igual o posterior a la inicial.",
            ));
        }
        let activo_id = if s.historial() {
            num("id_activo", i64::MAX as u64)?
        } else {
            None
        };
        Ok(Self {
            q,
            activo,
            estado,
            desde,
            hasta,
            activo_id,
            pagina: num("page", 100_000)?.unwrap_or(1),
            limite: num("per_page", 100)?.unwrap_or(20),
        })
    }

    fn consulta(&self) -> String {
        let mut salida = Vec::new();
        for (clave, valor) in [
            ("q", self.q),
            ("activo", self.activo),
            ("estado", self.estado),
            ("desde", self.desde),
            ("hasta", self.hasta),
        ] {
            if !valor.is_empty() {
                salida.push(format!(
                    "{clave}={}",
                    super::comercial::codificar_consulta(valor)
                ));
            }
        }
        if let Some(id) = self.activo_id {
            salida.push(format!("id_activo={id}"));
        }
        if self.limite != 20 {
            salida.push(format!("per_page={}", self.limite));
        }
        salida.join("&")
    }
}

struct ConsultaActivos {
    sql: String,
    argumentos: Vec<Sql>,
    orden: &'static str,
}

fn consulta(
    _db: &mut Conexion,
    sesion: &ContextoActivo,
    s: Seccion,
    filtros: &Filtros<'_>,
    id: Option<u64>,
) -> Result<ConsultaActivos, Error> {
    let mut args = vec![sesion.empresa.into()];
    let mut sql = if s.catalogo() {
        args.push(s.0.into());
        String::from(
            "FROM af_catalogos r LEFT JOIN af_catalogos p ON p.id_empresa=r.id_empresa AND p.id=r.id_padre WHERE r.id_empresa=? AND r.clase=?",
        )
    } else if s.historial() {
        let tabla = match s.0 {
            "movimientos" => "af_movimientos",
            "depreciaciones" => "af_depreciaciones",
            _ => "af_ordenes",
        };
        args.push(sesion.sucursal()?.into());
        let joins = if s.0 == "movimientos" {
            " LEFT JOIN af_catalogos previo ON previo.id_empresa=r.id_empresa AND previo.id=r.id_ubicacion_anterior
              LEFT JOIN af_catalogos destino ON destino.id_empresa=r.id_empresa AND destino.id=r.id_ubicacion_destino
              LEFT JOIN users ua ON ua.id_empresa=r.id_empresa AND ua.id=r.id_responsable_anterior
              LEFT JOIN users ud ON ud.id_empresa=r.id_empresa AND ud.id=r.id_responsable_destino"
        } else {
            ""
        };
        format!(
            "FROM {tabla} r JOIN af_activos b ON b.id_empresa=r.id_empresa AND b.id=r.id_activo{joins} WHERE r.id_empresa=? AND b.id_sucursal=?"
        )
    } else {
        args.push(sesion.sucursal()?.into());
        String::from("FROM af_activos r
            JOIN af_catalogos sub ON sub.id_empresa=r.id_empresa AND sub.id=r.id_subtipo
            JOIN af_catalogos tipo ON tipo.id_empresa=r.id_empresa AND tipo.id=sub.id_padre
            JOIN af_catalogos grupo ON grupo.id_empresa=r.id_empresa AND grupo.id=tipo.id_padre
            JOIN af_catalogos ubi ON ubi.id_empresa=r.id_empresa AND ubi.id=r.id_ubicacion
            LEFT JOIN users u ON u.id_empresa=r.id_empresa AND u.id=r.id_responsable
            LEFT JOIN com_documentos doc ON doc.id_empresa=r.id_empresa AND doc.id_sucursal=r.id_sucursal AND doc.id=r.id_compra
            WHERE r.id_empresa=? AND r.id_sucursal=?")
    };
    let orden = if s.catalogo() {
        "r.nombre,r.id"
    } else {
        "r.id DESC"
    };
    if let Some(id) = id {
        sql.push_str(" AND r.id=?");
        args.push(id.into());
        return Ok(ConsultaActivos {
            sql,
            argumentos: args,
            orden,
        });
    }
    if !filtros.q.is_empty() {
        let campos = if s.catalogo() {
            &["r.codigo", "r.nombre"][..]
        } else if s.historial() {
            &["b.codigo", "b.nombre"][..]
        } else {
            &[
                "r.codigo",
                "r.nombre",
                "r.serie",
                "doc.numero",
                "doc.tercero",
            ][..]
        };
        agregar_busqueda(&mut sql, &mut args, campos, filtros.q);
    }
    sql.push_str(match (s.catalogo(), filtros.activo) {
        (true, "1") => " AND r.activo",
        (true, "0") => " AND NOT r.activo",
        (_, "1") => " AND r.fecha_baja IS NULL AND r.activo",
        (_, "0") => " AND r.fecha_baja IS NOT NULL",
        (_, "2") => " AND r.fecha_baja IS NULL AND NOT r.activo",
        _ => "",
    });
    if let Some(id) = filtros.activo_id {
        sql.push_str(" AND r.id_activo=?");
        args.push(id.into());
    }
    if !filtros.estado.is_empty() {
        sql.push_str(" AND r.estado=?");
        args.push(filtros.estado.into());
    }
    let fecha = match s.0 {
        "movimientos" => Some("r.fecha"),
        "depreciaciones" => Some("r.periodo"),
        "ordenes" => Some("r.fecha_programada"),
        _ if !s.catalogo() => Some("r.fecha_adquisicion"),
        _ => None,
    };
    if let Some(fecha) = fecha {
        for (op, valor) in [(">=", filtros.desde), ("<=", filtros.hasta)] {
            if !valor.is_empty() {
                write!(sql, " AND {fecha}{op}?").unwrap();
                args.push(valor.into());
            }
        }
        if (s.historial() || s.0 == "adquisiciones") && let Some(periodo) = sesion.periodo {
            write!(sql, " AND {fecha}>=? AND {fecha}<?").unwrap();
            args.extend([
                format!("{periodo}-01-01").into(),
                format!("{}-01-01", periodo + 1).into(),
            ]);
        }
    }
    Ok(ConsultaActivos {
        sql,
        argumentos: args,
        orden,
    })
}

fn agregar_busqueda(sql: &mut String, args: &mut Vec<Sql>, campos: &[&str], q: &str) {
    let patron = format!(
        "%{}%",
        q.to_lowercase()
            .replace('!', "!!")
            .replace('%', "!%")
            .replace('_', "!_")
    );
    let filtros = campos
        .iter()
        .map(|campo| {
            args.push((&patron).into());
            format!("LOWER({campo}) LIKE ? ESCAPE '!'")
        })
        .collect::<Vec<_>>()
        .join(" OR ");
    write!(sql, " AND ({filtros})").unwrap();
}

fn filas(
    db: &mut Conexion,
    c: &ConsultaActivos,
    campos: &[Campo],
    s: Seccion,
    limite: u64,
    offset: u64,
) -> Result<Vec<Value>, Error> {
    let mut proyeccion = String::from("'id',r.id");
    for (clave, _, sql) in campos {
        write!(proyeccion, ",'{clave}',{sql}").unwrap();
    }
    if s.0 != "reportes" {
        let fecha = db.sql("DATE_FORMAT", "to_char");
        let inter = db.sql("INTERVAL 5 HOUR", "INTERVAL '5 hours'");
        let formato = db.sql("%d/%m/%Y", "DD/MM/YYYY");
        write!(proyeccion,", 'creador',(SELECT u.name FROM users u WHERE u.id=r.id_usuario_creacion),
            'creado',{fecha}(r.created_at-{inter},'{formato}'),
            'editor',(SELECT u.name FROM users u WHERE u.id=r.id_usuario_modificacion),
            'editado',CASE WHEN r.id_usuario_modificacion IS NULL AND r.updated_at=r.created_at THEN NULL
            ELSE {fecha}(r.updated_at-{inter},'{formato}') END").unwrap();
    }
    if let Some(origen) = s.asiento() {
        write!(
            proyeccion,
            ", 'asiento',(SELECT a.numero FROM co_asientos a WHERE a.id_empresa=r.id_empresa
            AND a.origen='{origen}' AND a.id_origen=r.id LIMIT 1)"
        )
        .unwrap();
    }
    let inicio = db.sql("JSON_OBJECT(", "CAST(json_build_object(");
    let fin = db.sql(")", ") AS TEXT)");
    let mut args = c.argumentos.clone();
    args.extend([limite.into(), offset.into()]);
    let registros: Vec<String> = db.exec(
        format!(
            "SELECT {inicio}{proyeccion}{fin} {} ORDER BY {} LIMIT ? OFFSET ?",
            c.sql, c.orden
        ),
        Params::Positional(args),
    )?;
    registros
        .into_iter()
        .map(|r| serde_json::from_str(&r).map_err(|_| Error::Base))
        .collect()
}

fn valor(clave: &str, valor: &Value) -> String {
    if valor.is_null() {
        return "-".into();
    }
    if matches!(
        clave,
        "costo"
            | "depreciado"
            | "valor_libros"
            | "valor_residual"
            | "importe"
            | "acumulado"
            | "costo_mantenimiento"
    ) {
        return valor.as_u64().map_or("-".into(), importe);
    }
    let s = valor
        .as_str()
        .map_or_else(|| valor.to_string(), str::to_owned);
    if clave == "estado" {
        let (clase, etiqueta) = match s.as_str() {
            "activo" => ("success", "Activo"),
            "inactivo" => ("secondary", "Inactivo"),
            "baja" => ("secondary", "Dado de baja"),
            "pendiente" => ("warning", "Pendiente"),
            "en_proceso" => ("primary", "En proceso"),
            "completada" => ("success", "Completada"),
            "cancelada" => ("secondary", "Cancelada"),
            _ => return e(&s),
        };
        return format!(r#"<span class="badge rounded-pill text-bg-{clase}">{etiqueta}</span>"#);
    }
    let etiqueta = if clave == "tipo" {
        match s.as_str() {
            "traslado" => "Traslado",
            "asignacion" => "Asignación de responsable",
            "baja" => "Baja",
            "preventivo" => "Preventivo",
            "correctivo" => "Correctivo",
            _ => &s,
        }
    } else {
        &s
    };
    e(etiqueta)
}

fn importe(centavos: u64) -> String {
    format!("{}.{:02}", centavos / 100, centavos % 100)
}

async fn indice(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path(clave): Path<String>,
    Query(parametros): Query<HashMap<String, String>>,
) -> Response {
    let Some(s) = seccion(&clave) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    administracion::ejecutar(
        estado,
        headers,
        s.acceso("leer"),
        false,
        move |db, sesion| {
            let filtros = Filtros::leer(&parametros, s)?;
            let contexto = ContextoActivo::web(db, &sesion)?;
            let c = consulta(db, &contexto, s, &filtros, None)?;
            let (total, registros, resumen) = db.lectura::<_, Error>(|db| {
                let total = db
                    .exec_first::<u64, _>(
                        format!("SELECT COUNT(*) {}", c.sql),
                        Params::Positional(c.argumentos.clone()),
                    )?
                    .unwrap_or(0);
                let registros = filas(
                    db,
                    &c,
                    s.columnas(),
                    s,
                    filtros.limite,
                    (filtros.pagina - 1) * filtros.limite,
                )?;
                let resumen = if s.0 == "reportes" {
                    let tipo = db.sql("CHAR", "TEXT");
                    db.exec_first::<(String, String), _>(
                        format!(
                            "SELECT CAST(COALESCE(SUM(r.costo),0) AS {tipo}),
                    CAST(COALESCE(SUM(r.depreciado),0) AS {tipo}) {}",
                            c.sql
                        ),
                        Params::Positional(c.argumentos.clone()),
                    )?
                } else {
                    None
                };
                Ok((total, registros, resumen))
            })?;
            let html = listado(s, &filtros, total, &registros, resumen, &sesion);
            sesion.pagina(db, &format!("{} | Activos fijos", s.1), s.4, &html)
        },
    )
    .await
}

fn resumen_importe(valor: &str) -> String {
    valor
        .parse::<u128>()
        .map_or("-".into(), |n| format!("{}.{:02}", n / 100, n % 100))
}

fn listado(
    s: Seccion,
    f: &Filtros<'_>,
    total: u64,
    registros: &[Value],
    resumen: Option<(String, String)>,
    sesion: &Sesion,
) -> String {
    let ruta = format!("{BASE}/{}", s.0);
    let params = f.consulta();
    let alta = if !s.3.is_empty() && sesion.cuenta.permiso(s.4, "escribir") {
        format!(
            r#"<a class="btn btn-primary listado-cabecera-alta" href="{ruta}/crear" data-ajax-open="{}" aria-label="{}"><i class="bi bi-plus-lg me-md-1" aria-hidden="true"></i><span class="d-none d-md-inline">{}</span></a>"#,
            s.3, s.3, s.3
        )
    } else {
        String::new()
    };
    let mut html = format!(
        r#"<div class="app-content-header clientes-cabecera"><div class="container-fluid d-flex flex-nowrap flex-md-wrap align-items-center justify-content-between gap-2 gap-md-3">
        <div class="d-flex align-items-center gap-2 gap-md-3 listado-cabecera-titulo"><span class="clientes-icono" aria-hidden="true"><i class="bi {}"></i></span>
        <div><h1 class="mb-0 fs-3 fw-semibold">{}</h1><p class="mb-0 text-body-secondary">Activos fijos</p></div></div>{alta}</div></div>
        <div class="app-content"><div class="container-fluid"><div class="card clientes-directorio" data-ajax-list>
        <form action="{ruta}" method="get" data-ajax-search class="row g-2 align-items-end m-0 p-3 border-bottom">
        <div class="col-12 col-sm-5 col-lg-4"><label for="af-buscar" class="form-label">Buscar</label>
        <input class="form-control" id="af-buscar" name="q" maxlength="120" value="{}" placeholder="{}"></div>"#,
        s.2,
        s.1,
        e(f.q),
        if s.catalogo() || s.historial() {
            "Código o nombre"
        } else {
            "Código, nombre, serie o compra"
        }
    );
    if !s.historial() {
        let mut opciones = vec![
            ("", "Todos"),
            ("1", "Activos"),
            (
                "0",
                if s.catalogo() {
                    "Inactivos"
                } else {
                    "Dados de baja"
                },
            ),
        ];
        if !s.catalogo() { opciones.push(("2", "Inactivos")); }
        write!(
            html,
            r#"<div class="col-6 col-sm-3 col-lg-2">{}</div>"#,
            selector_estatico("activo", "Estado", &opciones, f.activo, false)
        )
        .unwrap();
    } else if s.0 == "ordenes" {
        let opciones: Vec<_> = std::iter::once(("", "Todos"))
            .chain(ESTADOS_ORDEN.iter().copied())
            .collect();
        write!(
            html,
            r#"<div class="col-6 col-sm-3 col-lg-2">{}</div>"#,
            selector_estatico("estado", "Estado", &opciones, f.estado, false)
        )
        .unwrap();
    }
    if !s.catalogo() && !s.historial() {
        for (clave, titulo, valor) in [
            ("desde", "Adquirido desde", f.desde),
            ("hasta", "Adquirido hasta", f.hasta),
        ] {
            write!(html,r#"<div class="col-6 col-sm-auto"><label class="form-label" for="af-{clave}">{titulo}</label>
                <input class="form-control" id="af-{clave}" name="{clave}" type="date" value="{}"></div>"#,e(valor)).unwrap();
        }
    }
    if f.limite != 20 {
        write!(
            html,
            r#"<input type="hidden" name="per_page" value="{}">"#,
            f.limite
        )
        .unwrap();
    }
    if let Some(id) = f.activo_id {
        write!(
            html,
            r#"<input type="hidden" name="id_activo" value="{id}">"#
        )
        .unwrap();
    }
    html.push_str(r#"<div class="col-auto d-flex flex-wrap gap-2"><button class="btn btn-outline-primary">Filtrar</button>"#);
    if !params.is_empty() {
        write!(
            html,
            r#"<a class="btn btn-outline-secondary" href="{ruta}" data-ajax-list-link>Limpiar</a>"#
        )
        .unwrap();
    }
    if s.0 == "reportes" {
        write!(html,r#"<a class="btn btn-outline-primary" href="{ruta}/exportar?{}"><i class="bi bi-download me-1" aria-hidden="true"></i>Exportar CSV</a>"#,e(&params)).unwrap();
    }
    html.push_str("</div></form>");
    if let Some((costo, depreciado)) = resumen {
        let libros = costo
            .parse::<u128>()
            .ok()
            .zip(depreciado.parse::<u128>().ok())
            .and_then(|(c, d)| c.checked_sub(d))
            .map(|n| n.to_string())
            .unwrap_or_default();
        html.push_str(r#"<div class="row g-2 m-0 p-3 border-bottom">"#);
        for (texto, dato) in [
            ("Bienes", total.to_string()),
            ("Costo de adquisición", resumen_importe(&costo)),
            ("Depreciación acumulada", resumen_importe(&depreciado)),
            ("Valor en libros", resumen_importe(&libros)),
        ] {
            write!(html,r#"<div class="col-6 col-lg-3"><div class="rounded border bg-body-tertiary p-3 h-100"><span class="d-block small text-body-secondary">{texto}</span><strong class="fs-5">{dato}</strong></div></div>"#).unwrap();
        }
        html.push_str("</div>");
    }
    write!(html,r#"<div class="px-3 py-2 small text-body-secondary border-bottom">{total} {}</div><div class="table-responsive">
        <table class="table table-hover align-middle mb-0"><caption class="visually-hidden">{}</caption><thead class="clientes-tabla-cabecera"><tr>"#,
        if total==1{"registro"}else{"registros"},s.1).unwrap();
    let cols = s.columnas();
    for (_, titulo, _) in cols {
        write!(html, r#"<th scope="col">{titulo}</th>"#).unwrap();
    }
    if s.0 != "reportes" {
        html.push_str(r#"<th scope="col">Creado por</th><th scope="col">Creado el</th><th scope="col">Modificado por</th><th scope="col">Modificado el</th><th scope="col" class="text-end">Acciones</th>"#);
    }
    html.push_str("</tr></thead><tbody>");
    if registros.is_empty() {
        write!(html,r#"<tr><td colspan="{}" class="text-center clientes-vacio"><span class="clientes-icono mx-auto mb-3" aria-hidden="true"><i class="bi {}"></i></span>
        <p class="fw-semibold mb-0">{}</p></td></tr>"#,cols.len()+if s.0=="reportes"{0}else{5},s.2,
        if params.is_empty(){"Todavía no hay registros"}else{"No hay resultados con estos filtros"}).unwrap();
    }
    for fila in registros {
        html.push_str("<tr>");
        for (clave, _, _) in cols {
            write!(html, "<td>{}", valor(clave, &fila[*clave])).unwrap();
            if matches!(*clave, "codigo" | "codigo_activo") {
                if let Some(numero) = fila["asiento"].as_u64() {
                    write!(html,r#"<small class="d-block fw-normal text-body-secondary">Asiento N.º {numero}</small>"#).unwrap();
                }
            }
            html.push_str("</td>");
        }
        if s.0 != "reportes" {
            for clave in ["creador", "creado", "editor", "editado"] {
                write!(
                    html,
                    r#"<td class="text-nowrap">{}</td>"#,
                    valor(clave, &fila[clave])
                )
                .unwrap();
            }
            if let Some(id) = fila["id"].as_u64() {
                let puede_editar = s.editable()
                    && sesion.cuenta.permiso(s.4, "actualizar")
                    && (s.0 != "activos" || fila["estado"] != "baja")
                    && (s.0 != "ordenes"
                        || matches!(fila["estado"].as_str(), Some("pendiente" | "en_proceso")));
                let menu = if puede_editar {
                    let etiqueta = if s.0 == "ordenes" {
                        "Actualizar"
                    } else {
                        "Editar"
                    };
                    menu_contextual(
                        &format!("acciones-activos-{}-{id}", s.0),
                        &format!(
                            r#"<a href="{ruta}/{id}/editar" class="dropdown-item d-flex gap-2 align-items-center" data-ajax-open="{etiqueta}"><i class="bi bi-pencil" aria-hidden="true"></i>{etiqueta}</a>"#
                        ),
                    )
                } else {
                    String::new()
                };
                write!(html,r#"<td class="text-end text-nowrap"><div class="d-inline-flex gap-1 align-items-center">
                    <a href="{ruta}/{id}" class="btn btn-sm btn-outline-secondary accion-fila-icono" data-ajax-open="Ver detalle" aria-label="Ver detalle"><i class="bi bi-eye" aria-hidden="true"></i></a>{menu}</div></td>"#).unwrap();
            }
        }
        html.push_str("</tr>");
    }
    let query = if params.is_empty() {
        String::new()
    } else {
        format!("{}&amp;", e(&params))
    };
    let paginas =
        super::comercial::paginacion_tabla(f.pagina, total, f.limite, registros.len(), |pagina| {
            format!("{ruta}?{query}page={pagina}")
        });
    write!(
        html,
        r#"</tbody></table></div><div class="card-footer">{paginas}</div></div></div></div>"#
    )
    .unwrap();
    html
}

fn campos_detalle(s: Seccion) -> Vec<Campo> {
    let mut campos = s.columnas().to_vec();
    for campo in s.adicionales() {
        if !campos.iter().any(|c| c.0 == campo.0) {
            campos.push(*campo);
        }
    }
    if matches!(s.0, "activos" | "adquisiciones") {
        let orden = ["codigo", "nombre", "descripcion", "marca", "modelo", "serie", "grupo", "tipo", "subtipo", "ubicacion", "responsable", "fecha_adquisicion", "factura", "proveedor", "compra_anulada_at", "vida_util_meses", "inicio_depreciacion", "costo", "valor_residual", "depreciado", "valor_libros", "estado", "fecha_baja"];
        campos.sort_by_key(|campo| orden.iter().position(|clave| *clave == campo.0).unwrap_or(orden.len()));
    }
    campos
}

fn registro(db: &mut Conexion, sesion: &ContextoActivo, s: Seccion, id: u64) -> Result<Value, Error> {
    let parametros = HashMap::new();
    let filtros = Filtros::leer(&parametros, s)?;
    let c = consulta(db, sesion, s, &filtros, Some(id))?;
    filas(db, &c, &campos_detalle(s), s, 1, 0)?
        .pop()
        .ok_or(NO_ENCONTRADO)
}

async fn detalle(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path((clave, id)): Path<(String, String)>,
) -> Response {
    let (Some(s), Some(id)) = (seccion(&clave), buscar_id(&id)) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    if s.0 == "reportes" {
        return StatusCode::NOT_FOUND.into_response();
    }
    administracion::ejecutar(estado,headers,s.acceso("leer"),false,move |db,sesion|{
        let contexto=ContextoActivo::web(db,&sesion)?;
        let fila=registro(db,&contexto,s,id)?;
        let mut html=String::from(r#"<div class="app-content py-3"><div class="container-fluid"><section class="card" data-ajax-form>
            <h1 class="card-header fs-5">Detalle del registro</h1><div class="card-body"><dl class="row mb-0">"#);
        if let Some(n)=fila["asiento"].as_u64(){write!(html,r#"<dt class="col-sm-5">Contabilidad</dt><dd class="col-sm-7">Asiento N.º {n}</dd>"#).unwrap();}
        for (clave,titulo,_) in campos_detalle(s){
            if clave!="id_padre" && !fila[clave].is_null(){write!(html,r#"<dt class="col-sm-5">{titulo}</dt><dd class="col-sm-7">{}</dd>"#,valor(clave,&fila[clave])).unwrap();}
        }
        if !fila["creado"].is_null() {write!(html,r#"<dt class="col-sm-5">Creado el</dt><dd class="col-sm-7">{}</dd>"#,valor("creado",&fila["creado"])).unwrap();}
        write!(html,r#"</dl></div><div class="card-footer text-end"><a class="btn btn-outline-secondary" href="{BASE}/{}" data-ajax-close>Cerrar</a></div></section></div></div>"#,s.0).unwrap();
        sesion.pagina(db,"Detalle de Activos fijos",s.4,&html)
    }).await
}

async fn exportar(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Query(parametros): Query<HashMap<String, String>>,
) -> Response {
    let s = seccion("reportes").unwrap();
    administracion::ejecutar(estado,headers,s.acceso("leer"),false,move |db,sesion|{
        let f=Filtros::leer(&parametros,s)?;
        let contexto=ContextoActivo::web(db,&sesion)?;
        exportar_csv(db,&contexto,&f)
    }).await
}

fn exportar_csv(db: &mut Conexion, contexto: &ContextoActivo, f: &Filtros<'_>) -> Result<Response, Error> {
        let s=seccion("reportes").unwrap();
        let c=consulta(db,contexto,s,f,None)?;
        let columnas=[("codigo","","r.codigo"),("nombre","","r.nombre"),("grupo","","grupo.nombre"),("tipo","","tipo.nombre"),
            ("subtipo","","sub.nombre"),("ubicacion","","ubi.nombre"),ESTADO_BIEN,COSTO,DEPRECIADO,LIBROS];
        let mut csv=String::from("﻿Código;Activo;Grupo;Tipo;Subtipo;Ubicación;Estado;Costo;Depreciación acumulada;Valor en libros\r\n");
        db.lectura::<_,Error>(|db|{
            let mut offset=0;
            loop{
                let registros=filas(db,&c,&columnas,s,500,offset)?;
                for r in &registros{
                    let mut celdas=Vec::with_capacity(columnas.len());
                    for (i,(clave,_,_)) in columnas.iter().enumerate(){
                        let celda=if i>=7{valor(clave,&r[*clave])}else{r[*clave].as_str().unwrap_or("").into()};
                        let prefijo=if celda.trim_start_matches(|c:char|c<=' ').starts_with(['=','+','-','@'])||celda.starts_with(['\t','\r','\n']){"'"}else{""};
                        celdas.push(format!("\"{prefijo}{}\"",celda.replace('"',"\"\"")));
                    }
                    writeln!(csv,"{}\r",celdas.join(";")).unwrap();
                }
                if registros.len()<500{break;}
                offset+=500;
            }
            Ok(())
        })?;
        Ok(([(header::CONTENT_TYPE,"text/csv; charset=UTF-8"),(header::CONTENT_DISPOSITION,"attachment; filename=activos-fijos.csv"),(header::CACHE_CONTROL,"private, no-store")],csv).into_response())
}

fn selector_estatico(
    campo: &str,
    titulo: &str,
    opciones: &[(&str, &str)],
    actual: &str,
    requerido: bool,
) -> String {
    let mut html = format!(
        r#"<label for="af-{campo}" class="form-label">{titulo}</label><select id="af-{campo}" name="{campo}" class="form-select" {}>"#,
        if requerido { "required" } else { "" }
    );
    for (id, etiqueta) in opciones {
        write!(
            html,
            r#"<option value="{id}"{}>{etiqueta}</option>"#,
            if *id == actual { " selected" } else { "" }
        )
        .unwrap();
    }
    html.push_str("</select>");
    html
}

fn selector_remoto(
    s: Seccion,
    origen: &str,
    campo: &str,
    titulo: &str,
    seleccion: Option<(u64, String)>,
) -> String {
    let seleccionado = seleccion.map_or_else(String::new, |(id, texto)| {
        format!(r#"<option value="{id}" selected>{}</option>"#, e(&texto))
    });
    let atributos = if matches!(
        campo,
        "id_padre" | "id_activo" | "id_subtipo" | "id_ubicacion"
    ) {
        "required"
    } else {
        r#"data-select2-placeholder="Seleccionar""#
    };
    format!(
        r#"<label for="af-{campo}" class="form-label">{titulo}</label>
        <select id="af-{campo}" name="{campo}" class="form-select" {atributos} data-select2-url="{BASE}/{}/opciones/{origen}"
        data-select2-min="0" {}><option value="">Seleccionar</option>{seleccionado}</select>"#,
        s.0, if matches!(campo,"id_subtipo"|"id_compra") { "data-select2-notificar" } else { "" }
    )
}

fn transiciones(estado: &str) -> &'static [&'static str] {
    match estado {
        "pendiente" => &["en_proceso", "completada", "cancelada"],
        "en_proceso" => &["completada", "cancelada"],
        _ => &[],
    }
}

fn campo_consulta(id: &str, etiqueta: &str, valor: &str) -> String {
    format!(
        r#"<label class="form-label" for="af-{id}">{etiqueta}</label><input id="af-{id}" class="form-control" value="{}" readonly>"#,
        e(valor)
    )
}

fn contabilidad_ficha(
    db: &mut Conexion,
    empresa: u64,
    activo: Option<u64>,
) -> Result<Value, Error> {
    let fecha = db.sql("CAST(fecha_inicio AS CHAR)", "CAST(fecha_inicio AS TEXT)");
    let configuracion: Option<(bool, Option<String>, String)> = db.exec_first(
        format!("SELECT activa,{fecha},reglas FROM co_integraciones WHERE id_empresa=?"),
        (empresa,),
    )?;
    let mut cuentas = json!({});
    let (activa, desde) = if let Some((activa, desde, reglas)) = configuracion {
        let reglas: Value = serde_json::from_str(&reglas).map_err(|_| Error::Base)?;
        for clave in [
            "activo_fijo",
            "pasivo_activo",
            "compras",
            "depreciacion",
            "depreciacion_acumulada",
        ] {
            if let Some(id) = super::comercial::compra::id_regla(&reglas[clave]) {
                let cuenta: Option<String> = db.exec_first("SELECT CONCAT(codigo,' · ',nombre) FROM co_cuentas WHERE id_empresa=? AND id=? AND activo AND auxiliar", (empresa,id))?;
                cuentas[clave] = json!(cuenta);
            }
        }
        (activa, desde)
    } else {
        (false, None)
    };
    let mut partidas = Vec::new();
    if let Some(activo) = activo {
        let filas: Vec<(String,u64,u64)> = db.exec("SELECT CONCAT(c.codigo,' · ',c.nombre),l.debe,l.haber FROM co_asientos a
            JOIN co_lineas l ON l.id_asiento=a.id AND l.id_empresa=a.id_empresa JOIN co_cuentas c ON c.id=l.id_cuenta AND c.id_empresa=l.id_empresa
            WHERE a.id_empresa=? AND a.origen='activos.alta' AND a.id_origen=? ORDER BY l.id", (empresa,activo))?;
        partidas = filas
            .into_iter()
            .map(|(cuenta, debe, haber)| json!({"cuenta":cuenta,"debe":debe,"haber":haber}))
            .collect();
    }
    Ok(json!({"activa":activa,"desde":desde,"cuentas":cuentas,"partidas":partidas}))
}

fn ficha_bien(
    s: Seccion,
    valores: &Value,
    editar: bool,
    hoy: &str,
    contabilidad: &Value,
) -> String {
    let mut general = String::new();
    let mut adquisicion = String::new();
    let mut contable = String::new();
    for (clave, titulo, max, ancho) in [
        ("codigo", "Código", 40, 4),
        ("nombre", "Nombre", 160, 8),
        ("marca", "Marca", 80, 4),
        ("modelo", "Modelo", 80, 4),
        ("serie", "Número de serie", 100, 4),
    ] {
        write!(general,r#"<div class="col-sm-{ancho}"><label for="af-{clave}" class="form-label">{titulo}</label><input class="form-control" id="af-{clave}" name="{clave}" maxlength="{max}" value="{}" {}></div>"#,
            e(valores[clave].as_str().unwrap_or("")),match clave{"codigo"=>"required autofocus","nombre"=>"required",_=>""}).unwrap();
    }
    if editar {
        for (clave, titulo) in [
            ("grupo", "Grupo"),
            ("tipo", "Tipo"),
            ("subtipo", "Subtipo"),
            ("ubicacion", "Ubicación"),
            ("responsable", "Responsable"),
        ] {
            let columnas = if matches!(clave, "grupo" | "tipo" | "subtipo") {
                4
            } else {
                6
            };
            write!(
                general,
                r#"<div class="col-sm-{columnas}">{}</div>"#,
                campo_consulta(
                    clave,
                    titulo,
                    valores[clave].as_str().unwrap_or("Sin asignar")
                )
            )
            .unwrap();
        }
        write!(general,r#"<div class="col-12 form-text">Para cambiar ubicación o responsable, utiliza <a href="{BASE}/movimientos">Movimientos y bajas</a>. El traslado conserva el historial.</div>"#).unwrap();
        for (clave, titulo) in [
            ("factura", "Documento de compra"),
            ("proveedor", "Proveedor / acreedor"),
            ("fecha_adquisicion", "Fecha de adquisición"),
        ] {
            write!(
                adquisicion,
                r#"<div class="col-sm-6">{}</div>"#,
                campo_consulta(
                    clave,
                    titulo,
                    valores[clave].as_str().unwrap_or("Sin vincular")
                )
            )
            .unwrap();
        }
    } else {
        write!(
            general,
            r#"<div class="col-sm-4">{}</div>"#,
            selector_remoto(s, "subtipos", "id_subtipo", "Subtipo", None)
        )
        .unwrap();
        for (clave, titulo) in [("grupo", "Grupo"), ("tipo", "Tipo")] {
            write!(
                general,
                r#"<div class="col-sm-4">{}</div>"#,
                campo_consulta(clave, titulo, "Según el subtipo")
            )
            .unwrap();
        }
        for (clave, origen, titulo) in [
            ("id_ubicacion", "ubicaciones", "Ubicación"),
            ("id_responsable", "responsables", "Responsable"),
        ] {
            write!(
                general,
                r#"<div class="col-sm-6">{}</div>"#,
                selector_remoto(s, origen, clave, titulo, None)
            )
            .unwrap();
        }
        write!(adquisicion,r#"<div class="col-sm-6">{}<div class="form-text">Selecciona una factura de compra de esta sucursal si corresponde.</div></div><div class="col-sm-6">{}</div>
            <div class="col-sm-6"><label for="af-adquisicion" class="form-label">Fecha de adquisición</label><input type="date" class="form-control" id="af-adquisicion" name="fecha_adquisicion" value="{}" required></div>
            <div class="col-sm-6">{}</div><div class="col-sm-6">{}</div>"#,
            selector_remoto(s,"compras","id_compra","Documento de compra",None),campo_consulta("proveedor","Proveedor / acreedor","Sin vincular"),e(hoy),
            campo_consulta("fecha-factura","Fecha de factura","—"),campo_consulta("saldo-compra","Subtotal disponible para capitalizar (USD)","—")).unwrap();
    }
    let procedencia = if valores["factura"].is_string() {
        "Compra vinculada"
    } else {
        "Alta directa"
    };
    write!(
        adquisicion,
        r#"<div class="col-sm-6">{}</div>"#,
        campo_consulta("procedencia", "Procedencia", procedencia)
    )
    .unwrap();
    let costo = valores["costo"].as_u64().map(importe).unwrap_or_default();
    let costo_bloqueado = if valores["asiento"].is_null() {
        ""
    } else {
        "readonly"
    };
    write!(adquisicion,r#"<div class="col-sm-6"><label for="af-costo" class="form-label">Costo de adquisición (USD)</label><input id="af-costo" name="costo" type="number" min="0" max="1000000000" step="0.01" class="form-control" value="{costo}" required {costo_bloqueado}></div>"#).unwrap();
    write!(general,r#"<div class="col-12"><label for="af-descripcion" class="form-label">Descripción</label><textarea class="form-control" id="af-descripcion" name="descripcion" maxlength="500" rows="2">{}</textarea></div>"#,e(valores["descripcion"].as_str().unwrap_or(""))).unwrap();

    let ayuda = if editar {
        ""
    } else {
        "<div class=\"form-text\">Si lo dejas vacío, se usa la vida útil del subtipo. Usa 0 para un bien no depreciable.</div>"
    };
    write!(contable,r#"<div class="col-sm-6"><label for="af-inicio" class="form-label">Inicio de depreciación</label><input type="date" class="form-control" id="af-inicio" name="inicio_depreciacion" value="{}"><div class="form-text">Si lo dejas vacío, se usa la fecha de adquisición.</div></div>
        <div class="col-sm-6"><label for="af-vida_util_meses" class="form-label">Vida útil (meses)</label><input id="af-vida_util_meses" name="vida_util_meses" type="number" class="form-control" min="0" max="600" value="{}">{ayuda}</div>
        <div class="col-sm-6">{}</div><div class="col-sm-6">{}</div><div class="col-sm-6"><label for="af-valor_residual" class="form-label">Valor residual (USD)</label><input id="af-valor_residual" name="valor_residual" type="number" min="0" max="1000000000" step="0.01" class="form-control" value="{}"></div>
        <div class="col-sm-6">{}</div><div class="col-sm-6">{}</div><div class="col-sm-6">{}</div>"#,
        e(valores["inicio_depreciacion"].as_str().unwrap_or("")),valores["vida_util_meses"].as_u64().map(|v|v.to_string()).unwrap_or_default(),
        campo_consulta("metodo","Método de depreciación","Línea recta mensual"),campo_consulta("tasa","Tasa anual (referencial)","—"),valores["valor_residual"].as_u64().map(importe).unwrap_or_else(||"0.00".into()),
        campo_consulta("depreciado","Depreciación acumulada (USD)",&importe(valores["depreciado"].as_u64().unwrap_or(0))),
        campo_consulta("cuota","Cuota mensual de referencia (USD)","—"),campo_consulta("libros","Valor en libros (USD)",&importe(valores["valor_libros"].as_u64().unwrap_or(0)))).unwrap();
    write!(contable,r#"<div class="col-12"><section class="ficha-bloque" data-af-contabilidad="{}"><h3 class="fs-6 mb-2"><i class="bi bi-journal-check me-1" aria-hidden="true"></i>Contabilización</h3>"#,e(&contabilidad.to_string())).unwrap();
    if let Some(partidas) = contabilidad["partidas"]
        .as_array()
        .filter(|p| !p.is_empty())
    {
        write!(contable,r#"<p class="small text-body-secondary">Asiento de alta N.º {} registrado.</p><div class="table-responsive"><table class="table table-sm mb-0"><thead><tr><th>Cuenta contable</th><th class="text-end">Debe</th><th class="text-end">Haber</th></tr></thead><tbody>"#,valores["asiento"].as_u64().unwrap_or(0)).unwrap();
        for partida in partidas {
            write!(
                contable,
                r#"<tr><td>{}</td><td class="text-end">{}</td><td class="text-end">{}</td></tr>"#,
                e(partida["cuenta"].as_str().unwrap_or("")),
                importe(partida["debe"].as_u64().unwrap_or(0)),
                importe(partida["haber"].as_u64().unwrap_or(0))
            )
            .unwrap();
        }
        contable.push_str("</tbody></table></div>");
    } else {
        write!(contable,r#"<p class="small mb-2" data-af-aviso role="status"></p><div class="row g-3"><div class="col-sm-6">{}</div><div class="col-sm-6">{}</div></div>"#,
            campo_consulta("cuenta-activo","Debe · activo fijo",contabilidad["cuentas"]["activo_fijo"].as_str().unwrap_or("Sin configurar")),campo_consulta("cuenta-contra","Haber · contrapartida","Según la procedencia")).unwrap();
    }
    write!(contable,r#"<div class="row g-3 mt-1"><div class="col-sm-6">{}</div><div class="col-sm-6">{}</div></div><p class="form-text mb-0 mt-2">Las depreciaciones se registran mes a mes desde <a href="{BASE}/depreciaciones">Depreciaciones</a> con su asiento contable.</p></section></div>"#,
        campo_consulta("cuenta-gasto","Gasto por depreciación",contabilidad["cuentas"]["depreciacion"].as_str().unwrap_or("Sin configurar")),campo_consulta("cuenta-acumulada","Depreciación acumulada",contabilidad["cuentas"]["depreciacion_acumulada"].as_str().unwrap_or("Sin configurar"))).unwrap();
    let pestanas = [
        ("general", "General", "bi-card-list", general),
        ("adquisicion", "Adquisición", "bi-receipt", adquisicion),
        ("contabilidad", "Contabilidad", "bi-calculator", contable),
    ];
    let mut html = String::from(
        r#"<div class="nav nav-pills ficha-tabs usuario-tabs" role="tablist" aria-label="Ficha de activo fijo" hidden>"#,
    );
    for (i, (clave, titulo, icono, _)) in pestanas.iter().enumerate() {
        write!(html,r#"<button type="button" class="nav-link{}" id="af-tab-{clave}" role="tab" data-usuario-tab="{clave}" aria-controls="af-panel-{clave}" aria-selected="{}" tabindex="{}" aria-label="{titulo}" title="{titulo}"><i class="bi {icono}" aria-hidden="true"></i><span class="ficha-tab-etiqueta">{titulo}</span></button>"#,if i==0{" active"}else{""},i==0,if i==0{0}else{-1}).unwrap();
    }
    html.push_str("</div>");
    for (clave, titulo, icono, contenido) in pestanas {
        write!(html,r#"<section class="ficha-bloque" id="af-panel-{clave}" role="tabpanel" aria-labelledby="af-tab-{clave}" data-usuario-panel="{clave}"><h2 class="h6"><i class="bi {icono} me-1" aria-hidden="true"></i>{titulo}</h2><div class="row g-3 align-items-start">{contenido}</div></section>"#).unwrap();
    }
    html
}

fn formulario(s: Seccion, registro: Option<(u64, &Value)>, hoy: &str, contabilidad: &Value) -> Result<String, Error> {
    let ruta = format!("{BASE}/{}", s.0);
    let editar = registro.is_some();
    let vacio = Value::Null;
    let valores = registro.map_or(&vacio, |(_, r)| r);
    let titulo = if editar {
        if s.0 == "ordenes" {
            "Actualizar orden"
        } else {
            "Editar registro"
        }
    } else {
        s.3
    };
    let accion = registro.map_or_else(|| ruta.clone(), |(id, _)| format!("{ruta}/{id}"));
    let mut campos = String::new();
    if editar {
        campos.push_str(r#"<input type="hidden" name="_method" value="PUT">"#);
    }
    let estado = if s.catalogo() {
        for (clave, titulo, longitud, clase) in [
            ("codigo", "Código", 40, "col-sm-4"),
            ("nombre", "Nombre", 160, "col-sm-8"),
        ] {
            write!(campos,r#"<div class="{clase}"><label for="af-{clave}" class="form-label">{titulo}</label>
                <input class="form-control" name="{clave}" id="af-{clave}" maxlength="{longitud}" value="{}" required{}></div>"#,
                e(valores[clave].as_str().unwrap_or("")),if clave=="codigo"{" autofocus"}else{""}).unwrap();
        }
        if let Some(padre) = s.padre() {
            let etiqueta = if padre == "grupos" { "Grupo" } else { "Tipo" };
            if let Some(id) = valores["id_padre"].as_u64() {
                write!(campos,r#"<div class="col-sm-6"><label class="form-label" for="af-padre-fijo">{etiqueta}</label>
                    <input id="af-padre-fijo" class="form-control" value="{}" readonly><input type="hidden" name="id_padre" value="{id}"></div>"#,
                    e(valores["padre"].as_str().unwrap_or(""))).unwrap();
            } else {
                write!(
                    campos,
                    r#"<div class="col-sm-6">{}</div>"#,
                    selector_remoto(s, padre, "id_padre", etiqueta, None)
                )
                .unwrap();
            }
        }
        if s.0 == "subtipos" {
            write!(campos,r#"<div class="col-sm-6"><label for="af-vida_util_meses" class="form-label">Vida útil sugerida (meses)</label>
                <input id="af-vida_util_meses" name="vida_util_meses" type="number" class="form-control" min="0" max="600" value="{}">
                <div class="form-text">Usa 0 para un bien no depreciable. Puedes dejarla sin definir.</div></div>"#,
                valores["vida_util_meses"].as_u64().map_or_else(String::new,|v|v.to_string())).unwrap();
        }
        write!(campos,r#"<div class="col-12"><label for="af-descripcion" class="form-label">Descripción</label>
            <textarea name="descripcion" id="af-descripcion" class="form-control" maxlength="500" rows="2">{}</textarea></div>"#,
            e(valores["descripcion"].as_str().unwrap_or(""))).unwrap();
        let checked = if !editar || valores["estado"] == "activo" {
            " checked"
        } else {
            ""
        };
        format!(
            r#"<label class="form-check form-switch ficha-estado"><input type="hidden" name="activo" value="0">
            <input type="checkbox" name="activo" value="1" role="switch" aria-label="Activo" class="form-check-input"{checked}>
            <span class="ficha-estado-activo" aria-hidden="true">Activo</span><span class="ficha-estado-inactivo" aria-hidden="true">Inactivo</span></label>"#
        )
    } else if s.0 == "activos" {
        if editar && valores["estado"] == "baja" {
            return Err(Error::Conflicto("El activo está dado de baja."));
        }
        campos.push_str(&ficha_bien(s, valores, editar, hoy, contabilidad));
        let checked = if !editar || valores["estado"] == "activo" { " checked" } else { "" };
        format!(r#"<label class="form-check form-switch ficha-estado"><input type="hidden" name="activo" value="0"><input type="checkbox" name="activo" value="1" role="switch" aria-label="Activo" class="form-check-input"{checked}><span class="ficha-estado-activo" aria-hidden="true">Activo</span><span class="ficha-estado-inactivo" aria-hidden="true">Inactivo</span></label>"#)
    } else if s.0 == "movimientos" {
        write!(campos,r#"<div class="col-sm-6">{}</div><div class="col-sm-6">{}</div>
            <div class="col-sm-6 af-destino-traslado">{}</div><div class="col-sm-6 af-destino-asignacion">{}
            <div class="form-text">Déjalo vacío para retirar la asignación actual.</div></div>
            <div class="col-sm-6"><label for="af-fecha" class="form-label">Fecha</label><input type="date" class="form-control"
            id="af-fecha" name="fecha" value="{}" required></div><div class="col-12"><label for="af-motivo" class="form-label">Motivo</label>
            <textarea id="af-motivo" name="motivo" class="form-control" rows="3" maxlength="250" required></textarea></div>"#,
            selector_remoto(s,"activos","id_activo","Activo",None),
            selector_estatico("tipo","Tipo de movimiento",&[("traslado","Traslado"),("asignacion","Asignación de responsable"),("baja","Baja")],"traslado",true),
            selector_remoto(s,"ubicaciones","id_ubicacion_destino","Ubicación de destino",None),
            selector_remoto(s,"responsables","id_responsable_destino","Nuevo responsable",None),e(hoy)).unwrap();
        String::new()
    } else if s.0 == "depreciaciones" {
        write!(campos,r#"<div class="col-sm-6">{}</div><div class="col-sm-6"><label for="af-periodo" class="form-label">Período de depreciación</label>
            <input name="periodo" id="af-periodo" type="month" class="form-control" value="{}" required></div>
            <p class="form-text mb-0">Registra los meses consecutivamente desde el inicio de depreciación del activo. La cuota se calcula por línea recta hasta el valor residual.</p>"#,
            selector_remoto(s,"depreciables","id_activo","Activo",None),e(hoy.get(..7).unwrap_or(""))).unwrap();
        String::new()
    } else if editar {
        let estados = transiciones(valores["estado"].as_str().unwrap_or(""));
        if estados.is_empty() {
            return Err(Error::Conflicto(
                "El cambio de estado no está disponible para esta orden.",
            ));
        }
        let opciones: Vec<_> = std::iter::once(("", "Seleccionar"))
            .chain(
                ESTADOS_ORDEN
                    .iter()
                    .copied()
                    .filter(|(estado, _)| estados.contains(estado)),
            )
            .collect();
        write!(campos,r#"<div class="col-12"><p class="mb-0"><strong>{} · {}</strong></p></div>
            <div class="col-sm-6">{}</div><div class="col-sm-6 af-costo-orden">
            <label class="form-label" for="af-costo">Costo de mantenimiento</label><input class="form-control" id="af-costo"
                name="costo_mantenimiento" type="number" min="0" max="1000000000" step="0.01"></div>
            <div class="col-12"><label class="form-label" for="af-resultado">Resultado o motivo de cancelación</label>
            <textarea id="af-resultado" name="resultado" class="form-control" maxlength="500" rows="3">{}</textarea></div>"#,
            e(valores["codigo_activo"].as_str().unwrap_or("")),e(valores["activo"].as_str().unwrap_or("")),selector_estatico("estado","Estado",&opciones,"",true),e(valores["resultado"].as_str().unwrap_or(""))).unwrap();
        String::new()
    } else {
        write!(campos,r#"<div class="col-sm-6">{}</div><div class="col-sm-6">{}</div>
            <div class="col-sm-6"><label for="af-fecha" class="form-label">Fecha programada</label>
            <input name="fecha_programada" id="af-fecha" type="date" class="form-control" value="{}" required></div>
            <div class="col-12"><label class="form-label" for="af-detalle">Trabajo solicitado</label>
            <textarea name="detalle" id="af-detalle" class="form-control" maxlength="500" rows="3" required></textarea></div>"#,
            selector_remoto(s,"activos","id_activo","Activo",None),
            selector_estatico("tipo","Tipo de mantenimiento",&[("preventivo","Preventivo"),("correctivo","Correctivo")],"preventivo",true),e(hoy)).unwrap();
        String::new()
    };
    let guardar = if editar { "Guardar cambios" } else { "Registrar" };
    let (atributos, cuerpo) = if s.0 == "activos" { ("data-usuario-form data-ficha-activo", "card-body") } else { ("", "card-body row g-3") };
    Ok(format!(
        r#"<div class="app-content py-3"><div class="container-fluid"><form method="post" action="{accion}"
        class="card ficha-activo-fijo" {atributos} data-ajax-form data-ajax-action data-ajax-urlencoded data-ajax-destino="{ruta}">
        <h1 class="card-header fs-5">{titulo}</h1><div class="{cuerpo}">{campos}</div>
        <div class="card-footer ficha-acciones d-flex flex-wrap gap-2 align-items-center">{estado}<div class="ms-auto d-flex gap-2">
        <a class="btn btn-outline-secondary" href="{ruta}" data-ajax-close>Cancelar</a><button class="btn btn-primary"><i class="bi bi-check2 me-1" aria-hidden="true"></i>{guardar}</button></div>
        </div></form></div></div>"#
    ))
}

fn buscar_id(id: &str) -> Option<u64> {
    (!id.starts_with('0'))
        .then(|| id.parse::<u64>().ok())
        .flatten()
        .filter(|id| (1..10u64.pow(18)).contains(id))
}

async fn formulario_nuevo(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path(clave): Path<String>,
) -> Response {
    let Some(s) = seccion(&clave).filter(|s| !s.3.is_empty()) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    administracion::ejecutar(
        estado,
        headers,
        s.acceso("escribir"),
        false,
        move |db, sesion| {
            let (hoy, _) = super::panel::infraestructura::fecha(db)?;
            let contabilidad = if s.0 == "activos" { contabilidad_ficha(db,sesion.empresa,None)? } else { Value::Null };
            sesion.pagina(db, s.3, s.4, &formulario(s, None, &hoy, &contabilidad)?)
        },
    )
    .await
}

async fn formulario_editar(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path((clave, id)): Path<(String, String)>,
) -> Response {
    let (Some(s), Some(id)) = (seccion(&clave).filter(|s| s.editable()), buscar_id(&id)) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    administracion::ejecutar(
        estado,
        headers,
        s.acceso("actualizar"),
        false,
        move |db, sesion| {
            let contexto = ContextoActivo::web(db, &sesion)?;
            let fila = registro(db, &contexto, s, id)?;
            let contabilidad = if s.0 == "activos" { contabilidad_ficha(db,sesion.empresa,Some(id))? } else { Value::Null };
            sesion.pagina(
                db,
                "Actualizar registro",
                s.4,
                &formulario(s, Some((id, &fila)), "", &contabilidad)?,
            )
        },
    )
    .await
}

async fn opciones(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path((clave, origen)): Path<(String, String)>,
    Query(parametros): Query<HashMap<String, String>>,
) -> Response {
    let Some(s) = seccion(&clave).filter(|s| !s.3.is_empty()) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let permitido = match s.0 {
        "activos" => matches!(
            origen.as_str(),
            "subtipos" | "ubicaciones" | "responsables" | "compras"
        ),
        "movimientos" => matches!(origen.as_str(), "activos" | "ubicaciones" | "responsables"),
        "depreciaciones" => origen == "depreciables",
        "ordenes" => origen == "activos",
        _ => s.padre() == Some(origen.as_str()),
    };
    if !permitido {
        return StatusCode::NOT_FOUND.into_response();
    }
    administracion::ejecutar(estado,headers,s.acceso("escribir"),false,move |db,sesion|{
        let Some((patron,inicio,inicial))=selectores::consulta(&parametros)else{return Ok(selectores::respuesta(Vec::<(u64,String)>::new()));};
        let mut argumentos=vec![Sql::from(sesion.empresa)];
        if origen=="depreciables"{
            argumentos.push(sesion.sucursal()?.into());
            argumentos.extend([(&patron).into(),patron.into(),inicio.into()]);
            let fecha=db.sql("CHAR","TEXT");
            let filas:Vec<(u64,String,String,Option<String>)>=db.exec(format!("SELECT a.id,CONCAT(a.codigo,' · ',a.nombre),
                CAST(a.inicio_depreciacion AS {fecha}),CAST((SELECT MAX(d.periodo) FROM af_depreciaciones d
                    WHERE d.id_empresa=a.id_empresa AND d.id_activo=a.id) AS {fecha})
                FROM af_activos a WHERE a.id_empresa=? AND a.id_sucursal=? AND a.vida_util_meses>0
                AND a.inicio_depreciacion IS NOT NULL AND a.costo-a.valor_residual>a.depreciado
                AND (LOWER(a.codigo) LIKE ? ESCAPE '!' OR LOWER(a.nombre) LIKE ? ESCAPE '!') ORDER BY a.nombre,a.id LIMIT 21 OFFSET ?"),
                Params::Positional(argumentos))?;
            let filas=filas.into_iter().map(|(id,mut texto,inicio,ultimo)|{
                if let Some(periodo)=escrituras::proximo_periodo(&inicio,ultimo.as_deref()){write!(texto," · Próximo período {periodo}").unwrap();}
                (id,texto)
            }).collect::<Vec<_>>();
            return Ok(selectores::respuesta_catalogo(filas,inicial));
        }
        if s.0=="activos" && origen=="subtipos" {
            argumentos.extend([(&patron).into(),patron.into(),inicio.into()]);
            let filas:Vec<(u64,String,String,String,Option<u64>)>=db.exec("SELECT sub.id,CONCAT(sub.codigo,' · ',sub.nombre),tipo.nombre,grupo.nombre,sub.vida_util_meses
                FROM af_catalogos sub JOIN af_catalogos tipo ON tipo.id_empresa=sub.id_empresa AND tipo.id=sub.id_padre
                JOIN af_catalogos grupo ON grupo.id_empresa=tipo.id_empresa AND grupo.id=tipo.id_padre
                WHERE sub.id_empresa=? AND sub.clase='subtipos' AND sub.activo AND (LOWER(sub.codigo) LIKE ? ESCAPE '!' OR LOWER(sub.nombre) LIKE ? ESCAPE '!')
                ORDER BY sub.nombre,sub.id LIMIT 21 OFFSET ?",Params::Positional(argumentos))?;
            return Ok(selectores::respuesta_opciones(filas.into_iter().map(|(id,text,tipo,grupo,vida)|json!({"id":id.to_string(),"text":text,"tipo":tipo,"grupo":grupo,"vida_util_meses":vida})).collect(),inicial));
        }
        if s.0=="activos" && origen=="compras" {
            argumentos.push(sesion.sucursal()?.into());
            argumentos.extend([(&patron).into(),patron.into(),inicio.into()]);
            let fecha=db.sql("CAST(fecha AS CHAR)","CAST(fecha AS TEXT)");
            let filas:Vec<(u64,String,String,String,u64)>=db.exec(format!("SELECT com_documentos.id,CONCAT(numero,' · ',tercero),tercero,{fecha},
                GREATEST(0,COALESCE((SELECT SUM(l.subtotal) FROM com_lineas l WHERE l.id_empresa=com_documentos.id_empresa AND l.id_documento=com_documentos.id AND l.id_operacion IS NULL),0)
                -COALESCE((SELECT SUM(a.costo) FROM af_activos a WHERE a.id_empresa=com_documentos.id_empresa AND a.id_sucursal=com_documentos.id_sucursal AND a.id_compra=com_documentos.id),0))
                FROM com_documentos WHERE id_empresa=? AND id_sucursal=? AND {} AND (LOWER(numero) LIKE ? ESCAPE '!' OR LOWER(tercero) LIKE ? ESCAPE '!')
                ORDER BY tercero,id LIMIT 21 OFFSET ?",escrituras::origen_compra()),Params::Positional(argumentos))?;
            return Ok(selectores::respuesta_opciones(filas.into_iter().map(|(id,text,proveedor,fecha,disponible)|json!({"id":id.to_string(),"text":text,"proveedor":proveedor,"fecha":fecha,"disponible":disponible})).collect(),inicial));
        }
        let (sql,codigo,nombre)=match origen.as_str(){
            "activos"=>{
                argumentos.push(sesion.sucursal()?.into());
                (String::from("FROM af_activos WHERE id_empresa=? AND id_sucursal=? AND fecha_baja IS NULL"),"codigo","nombre")
            }
            "compras"=>{
                argumentos.push(sesion.sucursal()?.into());
                (format!("FROM com_documentos WHERE id_empresa=? AND id_sucursal=? AND {}",escrituras::origen_compra()),"numero","tercero")
            }
            "responsables"=>(String::from("FROM users WHERE id_empresa=?"),"email","name"),
            _=>{
                argumentos.push(origen.into());
                (String::from("FROM af_catalogos WHERE id_empresa=? AND clase=? AND activo"),"codigo","nombre")
            }
        };
        argumentos.extend([(&patron).into(),patron.into(),inicio.into()]);
        let filas:Vec<(u64,String)>=db.exec(format!("SELECT id,CONCAT({codigo},' · ',{nombre}) {sql}
            AND (LOWER({codigo}) LIKE ? ESCAPE '!' OR LOWER({nombre}) LIKE ? ESCAPE '!') ORDER BY {nombre},id LIMIT 21 OFFSET ?"),
            Params::Positional(argumentos))?;
        Ok(selectores::respuesta_catalogo(filas,inicial))
    }).await
}

fn texto<'a>(datos: &'a Value, campo: &'static str, maximo: usize) -> Result<&'a str, Error> {
    opcional(&datos[campo], campo, maximo)?.ok_or(Error::Campo(campo, "Completa este campo."))
}

fn identificador(datos: &Value, campo: &'static str) -> Result<u64, Error> {
    entero(&datos[campo])
        .filter(|id| (1..10u64.pow(18)).contains(id))
        .ok_or(Error::Campo(campo, "Selecciona un registro de tu empresa."))
}

fn guardar_catalogo(
    db: &mut Conexion,
    sesion: &ContextoActivo,
    s: Seccion,
    id: Option<u64>,
    datos: &Value,
) -> Result<u64, Error> {
    let codigo = texto(datos, "codigo", 40)?.to_uppercase();
    if codigo.chars().count() > 40 {
        return Err(Error::Campo(
            "codigo",
            "El código debe tener hasta 40 caracteres en mayúsculas.",
        ));
    }
    let nombre = texto(datos, "nombre", 160)?;
    let descripcion = opcional(&datos["descripcion"], "descripcion", 500)?;
    let activo = if id.is_none() && datos.get("activo").is_none() {
        true
    } else {
        bandera(&datos["activo"])
            .ok_or(Error::Campo("activo", "Indica si el registro está activo."))?
    };
    let vida = if s.0 == "subtipos"
        && !datos["vida_util_meses"].is_null()
        && datos["vida_util_meses"].as_str() != Some("")
    {
        Some(
            entero(&datos["vida_util_meses"])
                .filter(|v| *v <= 600)
                .ok_or(Error::Campo(
                    "vida_util_meses",
                    "Indica entre 0 y 600 meses.",
                ))?,
        )
    } else {
        None
    };
    let padre = if let Some(clase) = s.padre() {
        let padre = identificador(datos, "id_padre")?;
        db.exec_first::<u64,_>("SELECT id FROM af_catalogos WHERE id_empresa=? AND id=? AND clase=? AND activo FOR UPDATE",
            (sesion.empresa,padre,clase))?.ok_or(Error::Campo("id_padre","Selecciona una clasificación superior activa de tu empresa."))?;
        Some(padre)
    } else {
        None
    };
    let duplicado: Option<u64> = db.exec_first(
        "SELECT id FROM af_catalogos WHERE id_empresa=? AND clase=? AND codigo=?",
        (sesion.empresa, s.0, &codigo),
    )?;
    if duplicado.is_some() && duplicado != id {
        return Err(Error::Conflicto("El código ya existe en este catálogo."));
    }
    let marca = marca(db);
    if let Some(id) = id {
        let (padre_anterior,activo_anterior):(Option<u64>,bool)=db.exec_first(
            "SELECT id_padre,activo FROM af_catalogos WHERE id_empresa=? AND clase=? AND id=? FOR UPDATE",
            (sesion.empresa,s.0,id))?.ok_or(NO_ENCONTRADO)?;
        if padre != padre_anterior {
            return Err(Error::Campo(
                "id_padre",
                "La clasificación superior se fija al crear el registro.",
            ));
        }
        if activo_anterior && !activo {
            let hijos = db.exec_first::<u64, _>(
                "SELECT id FROM af_catalogos WHERE id_empresa=? AND id_padre=? AND activo LIMIT 1",
                (sesion.empresa, id),
            )?;
            let bienes = if matches!(s.0, "subtipos" | "ubicaciones") {
                let campo = if s.0 == "subtipos" {
                    "id_subtipo"
                } else {
                    "id_ubicacion"
                };
                db.exec_first::<u64,_>(format!("SELECT id FROM af_activos WHERE id_empresa=? AND {campo}=? AND fecha_baja IS NULL LIMIT 1"),(sesion.empresa,id))?
            } else {
                None
            };
            if hijos.is_some() || bienes.is_some() {
                return Err(Error::Conflicto(
                    "Hay clasificaciones o activos en uso vinculados a este registro.",
                ));
            }
        }
        db.exec_drop(&format!("UPDATE af_catalogos SET codigo=?,nombre=?,descripcion=?,vida_util_meses=?,activo=?,
            id_usuario_modificacion=?,updated_at={marca} WHERE id_empresa=? AND clase=? AND id=?"),
            (&codigo,nombre,descripcion,vida,activo,sesion.usuario,sesion.empresa,s.0,id))?;
        Ok(id)
    } else {
        Ok(insertar_id(db,&format!("INSERT INTO af_catalogos
            (id_empresa,clase,codigo,nombre,descripcion,id_padre,vida_util_meses,activo,id_usuario_creacion,created_at,updated_at)
            VALUES (?,?,?,?,?,?,?,?,?,{marca},{marca})"),(sesion.empresa,s.0,&codigo,nombre,descripcion,padre,vida,activo,sesion.usuario))?)
    }
}

fn guardar_orden(
    db: &mut Conexion,
    sesion: &ContextoActivo,
    id: Option<u64>,
    datos: &Value,
) -> Result<u64, Error> {
    let sucursal = sesion.sucursal()?;
    let empresa = sesion.empresa;
    let usuario = sesion.usuario;
    let marca = marca(db);
    if let Some(id) = id {
        let estado = texto(datos, "estado", 20)?;
        let previo:String=db.exec_first("SELECT r.estado FROM af_ordenes r JOIN af_activos b ON b.id_empresa=r.id_empresa AND b.id=r.id_activo
            WHERE r.id_empresa=? AND b.id_sucursal=? AND r.id=? FOR UPDATE",(empresa,sucursal,id))?.ok_or(NO_ENCONTRADO)?;
        if !transiciones(&previo).contains(&estado) {
            return Err(Error::Conflicto(
                "El cambio de estado no está disponible para esta orden.",
            ));
        }
        let resultado = opcional(&datos["resultado"], "resultado", 500)?;
        let finalizada = matches!(estado, "completada" | "cancelada");
        if finalizada && resultado.is_none() {
            return Err(Error::Campo(
                "resultado",
                "Completa el resultado de la orden.",
            ));
        }
        let costo = if estado == "completada" {
            super::comercial::compra::importe(
                datos.as_object().ok_or(Error::Base)?,
                "costo_mantenimiento",
                2,
                0,
                100_000_000_000,
                true,
            )
            .map_err(|_| {
                Error::Campo(
                    "costo_mantenimiento",
                    "Indica un importe válido de hasta dos decimales.",
                )
            })?
        } else {
            None
        };
        db.exec_drop(&format!("UPDATE af_ordenes SET estado=?,resultado=?,costo_mantenimiento=?,
            finalizada_at=CASE WHEN ? THEN {marca} ELSE NULL END,id_usuario_modificacion=?,updated_at={marca}
            WHERE id_empresa=? AND id=?"),(estado,resultado,costo,finalizada,usuario,empresa,id))?;
        Ok(id)
    } else {
        let activo = identificador(datos, "id_activo")?;
        let tipo = texto(datos, "tipo", 20)?;
        if !matches!(tipo, "preventivo" | "correctivo") {
            return Err(Error::Campo("tipo", "Selecciona un tipo de mantenimiento."));
        }
        let detalle = texto(datos, "detalle", 500)?;
        let programada = texto(datos, "fecha_programada", 10)?;
        let sql_fecha = db.sql(
            "CAST(fecha_adquisicion AS CHAR)",
            "CAST(fecha_adquisicion AS TEXT)",
        );
        let (adquisicion, baja): (String, bool) = db
            .exec_first(
                format!(
                    "SELECT {sql_fecha},fecha_baja IS NOT NULL
            FROM af_activos WHERE id_empresa=? AND id_sucursal=? AND id=? FOR UPDATE"
                ),
                (empresa, sucursal, activo),
            )?
            .ok_or(NO_ENCONTRADO)?;
        if baja {
            return Err(Error::Conflicto("El activo está dado de baja."));
        }
        if !aitrol::fiscal::fecha_iso_valida(programada) || programada < adquisicion.as_str() {
            return Err(Error::Campo(
                "fecha_programada",
                "La fecha debe ser válida e igual o posterior a la adquisición del activo.",
            ));
        }
        Ok(insertar_id(db,&format!("INSERT INTO af_ordenes (id_empresa,id_activo,tipo,estado,detalle,fecha_programada,id_usuario_creacion,created_at,updated_at)
             VALUES (?,?,?,'pendiente',?,?,?,{marca},{marca})"),(empresa,activo,tipo,detalle,programada,usuario))?)
    }
}

async fn guardar(estado: Estado, s: Seccion, id: Option<u64>, request: Request) -> Response {
    let headers = request.headers().clone();
    let metodo = request.method().clone();
    let datos = match administracion::datos(request).await {
        Ok(datos) => datos,
        Err(error) => return error,
    };
    if id.is_some() && metodo != Method::PUT && datos["_method"] != "PUT" {
        return StatusCode::METHOD_NOT_ALLOWED.into_response();
    }
    let permiso = if id.is_some() {
        "actualizar"
    } else {
        "escribir"
    };
    administracion::ejecutar(
        estado,
        headers,
        s.acceso(permiso),
        true,
        move |db, sesion| {
            let contexto=ContextoActivo::web(db,&sesion)?;
            let registro = persistir(db, &contexto, s, id, &datos)?;
            if sesion.json {
                let status = if id.is_some() {
                    StatusCode::OK
                } else {
                    StatusCode::CREATED
                };
                Ok((
                    status,
                    Json(json!({"message":"Registro guardado.","data":{"id":registro}})),
                )
                    .into_response())
            } else {
                Ok(Redirect::to(&format!("{BASE}/{}", s.0)).into_response())
            }
        },
    )
    .await
}

fn persistir(db: &mut Conexion, contexto: &ContextoActivo, s: Seccion, id: Option<u64>, datos: &Value) -> Result<u64, Error> {
    db.escritura::<_, Error>(|db| {
        db.exec_first::<u64, _>(
            "SELECT id FROM erp_empresas WHERE id=? AND deleted_at IS NULL FOR UPDATE",
            (contexto.empresa,),
        )?.ok_or(NO_ENCONTRADO)?;
        match s.0 {
            "activos" => escrituras::guardar_bien(db, contexto, id, datos),
            "movimientos" => escrituras::mover(db, contexto, datos),
            "depreciaciones" => escrituras::depreciar(db, contexto, datos),
            "ordenes" => guardar_orden(db, contexto, id, datos),
            _ => guardar_catalogo(db, contexto, s, id, datos),
        }
    })
}

/// Alta masiva dentro de la transacción de importación de la empresa.
pub(in crate::modulos) fn importar_bien(db: &mut Conexion, empresa: u64, sucursal: u64, usuario: u64, datos: &Value, patrimonio: u64) -> Result<u64, Error> {
    escrituras::guardar_bien_apertura(db, &ContextoActivo { empresa, usuario, sucursal: Some(sucursal), periodo: None }, datos, patrimonio)
}

async fn crear(
    State(estado): State<Estado>,
    Path(clave): Path<String>,
    request: Request,
) -> Response {
    let Some(s) = seccion(&clave).filter(|s| !s.3.is_empty()) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    guardar(estado, s, None, request).await
}

async fn editar(
    State(estado): State<Estado>,
    Path((clave, id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let (Some(s), Some(id)) = (seccion(&clave).filter(|s| s.editable()), buscar_id(&id)) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    guardar(estado, s, Some(id), request).await
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn los_destinos_y_formularios_siguen_las_secciones_del_menu() {
        let _router = rutas();
        for ((clave, _, _, _), permiso) in SECCIONES.iter().zip(PERMISOS) {
            assert_eq!(ruta_menu(permiso), Some(format!("{BASE}/{clave}").as_str()));
        }
        let nuevo = formulario(seccion("activos").unwrap(), None, "2026-12-06", &Value::Null).unwrap();
        assert!(nuevo.contains("/activos-fijos/activos/opciones/subtipos"));
        assert!(nuevo.contains(r#"name="fecha_adquisicion" value="2026-12-06""#));
        assert!(nuevo.contains("Si lo dejas vacío, se usa la vida útil del subtipo."));
        assert!(nuevo.contains("bi-check2 me-1"));
        assert!(nuevo.contains(">Registrar</button>"));
        assert!(nuevo.contains(r#"required autofocus"#));
        for tab in ["general", "adquisicion", "contabilidad"] {
            assert!(nuevo.contains(&format!(r#"data-usuario-tab="{tab}""#)));
            assert!(nuevo.contains(&format!(r#"data-usuario-panel="{tab}""#)));
        }
        assert!(nuevo.contains("Depreciación acumulada (USD)"));
        assert!(nuevo.contains("Subtotal disponible para capitalizar"));
        assert!(nuevo.contains("data-af-contabilidad"));
        assert!(nuevo.contains(r#"data-select2-placeholder="Seleccionar" data-select2-url="/activos-fijos/activos/opciones/compras""#));
        let activo = json!({"id":1,"estado":"activo","codigo":"AF001","nombre":"Equipo","costo":125000,"valor_residual":10000});
        let ficha = formulario(seccion("activos").unwrap(), Some((1, &activo)), "", &Value::Null).unwrap();
        assert!(ficha.contains(">Guardar cambios</button>"));
        assert!(ficha.contains(r#"value="1250.00""#));
        assert!(!ficha.contains(r#"name="id_compra""#));
        assert!(!ficha.contains(r#"name="fecha_adquisicion""#));
        let baja = json!({"id":1,"estado":"baja"});
        assert!(formulario(seccion("activos").unwrap(), Some((1, &baja)), "", &Value::Null).is_err());
        let orden = json!({"id":2,"estado":"en_proceso"});
        let editar = formulario(seccion("ordenes").unwrap(), Some((2, &orden)), "", &Value::Null).unwrap();
        assert!(editar.contains(r#"value="completada""#));
        assert!(!editar.contains(r#"value="en_proceso""#));
        assert!(editar.contains("Resultado o motivo de cancelación"));
        let mantenimiento = formulario(seccion("ordenes").unwrap(), None, "2026-12-06", &Value::Null).unwrap();
        assert!(mantenimiento.contains(r#"value="2026-12-06" required"#));
        assert!(transiciones("cancelada").is_empty());
    }
}
