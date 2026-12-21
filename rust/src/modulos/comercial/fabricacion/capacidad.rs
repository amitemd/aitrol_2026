pub(super) mod ejecucion;
pub(super) mod reprogramacion;
mod vista;

use std::collections::{BTreeMap, HashMap};

use axum::{
    Json, Router,
    extract::{Path, Query, Request, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Redirect, Response},
    routing::{get, post},
};
use serde_json::{Value, json};

use super::{MENU, RUTA, ambito, datos::NO_ENCONTRADO};
use crate::{
    modulos::{
        comercial::dominio::Ambito,
        configuracion::{
            administracion::{self, Acceso, Error, entero, opcional},
            persistencia::marca,
        },
        contabilidad::transaccion_empresa,
        empresas::insertar_id,
        panel::infraestructura::fecha,
    },
    nativo::Estado,
    persistencia::{Conexion, Consulta},
};

const CENTROS: &str = "/inventarios/fabricacion/centros";
const CAPACIDAD: &str = "/inventarios/fabricacion/capacidad";
pub(super) fn hora(minutos: u64) -> String {
    format!("{:02}:{:02}", (minutos / 60) % 24, minutos % 60)
}
type Centro = (u64, String, String, bool);
type Jornada = (u64, u64);
type Semana = BTreeMap<(u64, u64), Jornada>;
type Excepciones = BTreeMap<(u64, String), Jornada>;
type Reserva = (u64, String, u64, u64);
type Reservas = BTreeMap<(u64, String), Vec<Jornada>>;
pub(super) type PasoDatos = (u64, String, u64, u64);
pub(super) type Paso = (u64, String, String, u64, u64);
pub(super) type PasoOrden = (u64, u64, String, String, u64);
pub(super) type TramoOrden = (u64, String, u64, u64);
type PasoReservado = (u64, u64, String, String, u64);
type Excepcion = (String, u64, u64, String);

pub(super) struct ProgramaOrden {
    pub operaciones: Vec<PasoOrden>,
    pub reservas: Vec<TramoOrden>,
    pub ejecucion: Vec<ejecucion::Ejecucion>,
    pub eventos: Vec<ejecucion::Evento>,
    pub cambios: Vec<reprogramacion::Cambio>,
    pub tramos_historicos: Vec<reprogramacion::TramoHistorico>,
}

pub(super) fn rutas() -> Router<Estado> {
    Router::new()
        .merge(ejecucion::rutas())
        .route(CENTROS, get(centros).post(crear_centro))
        .route(
            "/inventarios/fabricacion/centros/crear",
            get(formulario_centro),
        )
        .route(
            "/inventarios/fabricacion/centros/{id}",
            get(ver_centro).post(editar_centro),
        )
        .route(
            "/inventarios/fabricacion/centros/{id}/calendario",
            post(calendario),
        )
        .route(
            "/inventarios/fabricacion/centros/{id}/excepciones",
            post(excepcion),
        )
        .route(CAPACIDAD, get(agenda))
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct Dia {
    anio: u32,
    mes: u32,
    dia: u32,
}

impl Dia {
    fn leer(fecha: &str) -> Result<Self, Error> {
        if !aitrol::fiscal::fecha_iso_valida(fecha) {
            return Err(Error::Campo("fecha", "Indica una fecha válida."));
        }
        Ok(Self {
            anio: fecha[..4].parse().map_err(|_| Error::Base)?,
            mes: fecha[5..7].parse().map_err(|_| Error::Base)?,
            dia: fecha[8..].parse().map_err(|_| Error::Base)?,
        })
    }

    fn iso(self) -> String {
        format!("{:04}-{:02}-{:02}", self.anio, self.mes, self.dia)
    }

    fn dias_mes(self) -> u32 {
        match self.mes {
            4 | 6 | 9 | 11 => 30,
            2 if self.anio % 400 == 0 || self.anio % 4 == 0 && self.anio % 100 != 0 => 29,
            2 => 28,
            _ => 31,
        }
    }

    fn anterior(mut self) -> Self {
        if self.dia > 1 {
            self.dia -= 1;
        } else {
            if self.mes == 1 {
                self.anio -= 1;
                self.mes = 12;
            } else {
                self.mes -= 1;
            }
            self.dia = self.dias_mes();
        }
        self
    }

    fn siguiente(mut self) -> Self {
        if self.dia < self.dias_mes() {
            self.dia += 1;
        } else {
            self.dia = 1;
            if self.mes == 12 {
                self.mes = 1;
                self.anio += 1;
            } else {
                self.mes += 1;
            }
        }
        self
    }

    // Lunes = 1, domingo = 7.
    fn semana(self) -> u64 {
        let ajuste = [0, 3, 2, 5, 0, 3, 5, 1, 4, 6, 2, 4];
        let anio = self.anio - u32::from(self.mes < 3);
        let domingo = (anio + anio / 4 - anio / 100
            + anio / 400
            + ajuste[(self.mes - 1) as usize]
            + self.dia)
            % 7;
        u64::from(if domingo == 0 { 7 } else { domingo })
    }
}

fn jornada(semana: &Semana, excepciones: &Excepciones, centro: u64, dia: Dia) -> Jornada {
    excepciones
        .get(&(centro, dia.iso()))
        .or_else(|| semana.get(&(centro, dia.semana())))
        .copied()
        .unwrap_or_default()
}

fn minuto(texto: &str) -> Option<u64> {
    let (hora, minuto) = texto.split_once(':')?;
    if hora.len() != 2
        || minuto.len() != 2
        || !hora
            .bytes()
            .chain(minuto.bytes())
            .all(|b| b.is_ascii_digit())
    {
        return None;
    }
    let hora = hora.parse::<u64>().ok()?;
    let minuto = minuto.parse::<u64>().ok()?;
    (hora < 24 && minuto < 60).then_some(hora * 60 + minuto)
}

fn leer_jornada(inicio: &Value, fin: &Value) -> Result<Jornada, Error> {
    let inicio = opcional(inicio, "inicio", 5)?;
    let fin = opcional(fin, "fin", 5)?;
    if inicio.is_none() && fin.is_none() {
        return Ok((0, 0));
    }
    let inicio = inicio.and_then(minuto).ok_or(Error::Campo(
        "inicio",
        "Indica la hora de inicio del turno.",
    ))?;
    let fin = fin
        .and_then(minuto)
        .map(|m| if m == 0 { 1440 } else { m })
        .filter(|f| *f > inicio)
        .ok_or(Error::Campo(
            "fin",
            "El turno debe terminar después de su inicio.",
        ))?;
    Ok((inicio, fin))
}

pub(super) fn pasos_datos(d: &Value) -> Result<Vec<PasoDatos>, Error> {
    let filas = if let Some(pasos) = d["operaciones"].as_array() {
        pasos.clone()
    } else if d["operaciones_centros"].is_null() {
        return Ok(Vec::new());
    } else {
        let columnas = [
            "operaciones_centros",
            "operaciones_nombres",
            "operaciones_preparacion",
            "operaciones_duracion",
        ]
        .map(|campo| {
            d[campo].as_array().ok_or(Error::Campo(
                "operaciones",
                "Revisa las columnas de las operaciones.",
            ))
        });
        let [centros, nombres, preliminares, duraciones] = columnas;
        let (centros, nombres, preliminares, duraciones) =
            (centros?, nombres?, preliminares?, duraciones?);
        if centros.len() != nombres.len()
            || centros.len() != preliminares.len()
            || centros.len() != duraciones.len()
        {
            return Err(Error::Campo(
                "operaciones",
                "Revisa las columnas de las operaciones.",
            ));
        }
        centros.iter().zip(nombres).zip(preliminares).zip(duraciones)
            .map(|(((centro, nombre), preparacion), duracion)| json!({"id_centro":centro,"nombre":nombre,"minutos_preparacion":preparacion,"minutos_produccion":duracion})).collect()
    };
    if filas.len() > 50 {
        return Err(Error::Campo(
            "operaciones",
            "Agrega hasta cincuenta operaciones por receta.",
        ));
    }
    filas
        .iter()
        .map(|f| {
            let centro = entero(&f["id_centro"])
                .filter(|n| *n > 0 && *n <= i64::MAX as u64)
                .ok_or(Error::Campo(
                    "operaciones",
                    "Selecciona el centro de cada operación.",
                ))?;
            let nombre = opcional(&f["nombre"], "operaciones", 120)?.ok_or(Error::Campo(
                "operaciones",
                "Indica el nombre de cada operación.",
            ))?;
            let preparacion = if f["minutos_preparacion"].is_null() {
                0
            } else {
                entero(&f["minutos_preparacion"])
                    .filter(|n| *n <= i32::MAX as u64)
                    .ok_or(Error::Campo(
                        "operaciones",
                        "Indica minutos válidos de preparación.",
                    ))?
            };
            let produccion = entero(&f["minutos_produccion"])
                .filter(|n| *n > 0 && *n <= i32::MAX as u64)
                .ok_or(Error::Campo(
                    "operaciones",
                    "Indica minutos de producción por rendimiento mayores que cero.",
                ))?;
            Ok((centro, nombre.to_owned(), preparacion, produccion))
        })
        .collect()
}

pub(super) fn guardar_pasos(
    db: &mut Conexion,
    empresa: u64,
    receta: u64,
    pasos: &[PasoDatos],
) -> Result<(), Error> {
    for (i, (centro, nombre, preparacion, produccion)) in pasos.iter().enumerate() {
        if db.exec_first::<u64,_>("SELECT id FROM inv_fabricacion_centros WHERE id_empresa=? AND id=? AND activo FOR UPDATE",(empresa,centro))?.is_none() {
            return Err(Error::Campo("operaciones", "Selecciona centros de trabajo activos de tu empresa."));
        }
        db.exec_drop("INSERT INTO inv_fabricacion_ruta_receta(id_empresa,id_receta,id_centro,secuencia,nombre,minutos_preparacion,minutos_produccion) VALUES (?,?,?,?,?,?,?)",
            (empresa,receta,centro,i+1,nombre,preparacion,produccion))?;
    }
    Ok(())
}

pub(super) fn pasos(db: &mut Conexion, empresa: u64, receta: u64) -> Result<Vec<Paso>, Error> {
    Ok(db.exec("SELECT p.id_centro,CONCAT(c.codigo,' · ',c.nombre),p.nombre,p.minutos_preparacion,p.minutos_produccion
        FROM inv_fabricacion_ruta_receta p JOIN inv_fabricacion_centros c ON c.id_empresa=p.id_empresa AND c.id=p.id_centro
        WHERE p.id_empresa=? AND p.id_receta=? ORDER BY p.secuencia",(empresa,receta))?)
}

pub(super) fn detalle_orden(
    db: &mut Conexion,
    a: &Ambito,
    orden: u64,
) -> Result<ProgramaOrden, Error> {
    let operaciones = db.exec("SELECT p.id,p.secuencia,CONCAT(c.codigo,' · ',c.nombre),p.nombre,p.minutos
        FROM inv_fabricacion_ruta_orden p JOIN inv_fabricacion_centros c ON c.id_empresa=p.id_empresa AND c.id=p.id_centro
        WHERE p.id_empresa=? AND p.id_orden=? ORDER BY p.secuencia",(a.empresa,orden))?;
    let texto = db.sql("CHAR", "TEXT");
    let reservas = db.exec(
        format!(
            "SELECT id_operacion,CAST(fecha AS {texto}),inicio,fin FROM inv_fabricacion_reservas
        WHERE id_empresa=? AND id_sucursal=? AND id_orden=? AND vigente ORDER BY fecha,inicio,id"
        ),
        (a.empresa, a.sucursal, orden),
    )?;
    let (ejecucion, eventos) = ejecucion::detalle(db, a, orden)?;
    let (cambios, tramos_historicos) = reprogramacion::historial(db, a, orden)?;
    Ok(ProgramaOrden {
        operaciones,
        reservas,
        ejecucion,
        eventos,
        cambios,
        tramos_historicos,
    })
}

fn cargas(db: &mut Conexion, a: &Ambito, desde: &str, hasta: &str) -> Result<Vec<Reserva>, Error> {
    let texto = db.sql("CHAR", "TEXT");
    Ok(db.exec(format!("SELECT r.id_centro,CAST(r.fecha AS {texto}),r.inicio,r.fin
        FROM inv_fabricacion_reservas r JOIN inv_fabricacion_ordenes o ON o.id_empresa=r.id_empresa AND o.id=r.id_orden
        JOIN inv_fabricacion_ruta_orden p ON p.id_empresa=r.id_empresa AND p.id=r.id_operacion
        WHERE r.id_empresa=? AND r.id_sucursal=? AND o.estado='planificada' AND r.vigente AND p.estado<>'completada' AND r.fecha>=? AND r.fecha<=?
        ORDER BY r.id_centro,r.fecha,r.inicio"),(a.empresa,a.sucursal,desde,hasta))?)
}

fn turnos(
    db: &mut Conexion,
    a: &Ambito,
    desde: &str,
    hasta: &str,
) -> Result<(Semana, Excepciones), Error> {
    let dias: Vec<(u64, u64, u64, u64)> = db.exec(
        "SELECT id_centro,dia,inicio,fin FROM inv_fabricacion_calendarios
        WHERE id_empresa=? AND id_sucursal=?",
        (a.empresa, a.sucursal),
    )?;
    let texto = db.sql("CHAR", "TEXT");
    let excepciones: Vec<(u64, String, u64, u64)> = db.exec(
        format!(
            "SELECT id_centro,CAST(fecha AS {texto}),inicio,fin FROM inv_fabricacion_excepciones
        WHERE id_empresa=? AND id_sucursal=? AND fecha>=? AND fecha<=?"
        ),
        (a.empresa, a.sucursal, desde, hasta),
    )?;
    Ok((
        dias.into_iter()
            .map(|(c, d, i, f)| ((c, d), (i, f)))
            .collect(),
        excepciones
            .into_iter()
            .map(|(c, d, i, f)| ((c, d), (i, f)))
            .collect(),
    ))
}

fn ventanas_libres(inicio: u64, fin: u64, reservadas: &[Jornada]) -> Vec<Jornada> {
    let mut libres = Vec::new();
    let mut tope = fin;
    for &(a, b) in reservadas.iter().rev() {
        if a >= tope || b <= inicio {
            continue;
        }
        if b < tope {
            libres.push((b.max(inicio), tope));
        }
        tope = tope.min(a);
        if tope <= inicio {
            break;
        }
    }
    if tope > inicio {
        libres.push((inicio, tope));
    }
    libres
}

pub(super) fn reservar(
    db: &mut Conexion,
    a: &Ambito,
    orden: u64,
    receta: u64,
    rendimiento: u64,
    cantidad: u64,
    hoy: &str,
    prevista: &str,
) -> Result<(), Error> {
    let pasos = pasos(db, a.empresa, receta)?;
    if pasos.is_empty() {
        return Ok(());
    }
    if rendimiento == 0 {
        return Err(Error::Base);
    }
    let mut plan = Vec::with_capacity(pasos.len());
    for (i, (centro, nombre_centro, nombre, preparacion, produccion)) in
        pasos.into_iter().enumerate()
    {
        let minutos = u128::from(preparacion)
            + (u128::from(produccion) * u128::from(cantidad)).div_ceil(u128::from(rendimiento));
        let minutos = u64::try_from(minutos)
            .ok()
            .filter(|n| *n <= i64::MAX as u64)
            .ok_or(Error::Campo(
                "cantidad",
                "La duración de producción excede el límite admitido.",
            ))?;
        let operacion = insertar_id(
            db,
            "INSERT INTO inv_fabricacion_ruta_orden(id_empresa,id_orden,id_centro,secuencia,nombre,minutos) VALUES (?,?,?,?,?,?)",
            (a.empresa, orden, centro, i + 1, &nombre, minutos),
        )?;
        plan.push((operacion, centro, nombre_centro, nombre, minutos));
    }
    reservar_tramos(db, a, orden, &plan, hoy, prevista)
}

fn reservar_tramos(
    db: &mut Conexion,
    a: &Ambito,
    orden: u64,
    pasos: &[PasoReservado],
    hoy: &str,
    prevista: &str,
) -> Result<(), Error> {
    if pasos.is_empty() {
        return Ok(());
    }
    let (semana, excepciones) = turnos(db, a, hoy, prevista)?;
    let mut reservas = Reservas::new();
    for (centro, fecha, inicio, fin) in cargas(db, a, hoy, prevista)? {
        reservas
            .entry((centro, fecha))
            .or_default()
            .push((inicio, fin));
    }
    let hora = db.sql(
        "SELECT DATE_FORMAT(UTC_TIMESTAMP() - INTERVAL 5 HOUR, '%H:%i')",
        "SELECT to_char(CURRENT_TIMESTAMP AT TIME ZONE 'America/Guayaquil','HH24:MI')",
    );
    let actual: String = db.exec_first(hora, ())?.ok_or(Error::Base)?;
    let minimo_hoy = minuto(&actual).ok_or(Error::Base)? + 1;
    let hoy = Dia::leer(hoy)?;
    let mut dia = Dia::leer(prevista)?;
    let mut limite = 1440;
    for (operacion, centro, nombre_centro, nombre, minutos) in pasos.iter().rev() {
        if db.exec_first::<u64,_>("SELECT id FROM inv_fabricacion_centros WHERE id_empresa=? AND id=? AND activo FOR UPDATE",(a.empresa,centro))?.is_none(){
            return Err(Error::Conflicto("La receta contiene un centro de trabajo inactivo."));
        }
        let mut restante = *minutos;
        while restante > 0 {
            let (inicio, fin) = jornada(&semana, &excepciones, *centro, dia);
            let inicio = if dia == hoy {
                inicio.max(minimo_hoy)
            } else {
                inicio
            };
            let fin = fin.min(limite);
            if fin > inicio {
                let fecha = dia.iso();
                let reservadas = reservas.entry((*centro, fecha.clone())).or_default();
                for (desde, hasta) in ventanas_libres(inicio, fin, reservadas) {
                    let usados = restante.min(hasta - desde);
                    let desde = hasta - usados;
                    db.exec_drop("INSERT INTO inv_fabricacion_reservas(id_empresa,id_sucursal,id_orden,id_centro,id_operacion,fecha,inicio,fin) VALUES (?,?,?,?,?,?,?,?)",
                        (a.empresa,a.sucursal,orden,centro,operacion,&fecha,desde,hasta))?;
                    reservadas.push((desde, hasta));
                    restante -= usados;
                    limite = desde;
                    if restante == 0 {
                        break;
                    }
                }
                reservadas.sort_unstable();
            }
            if restante > 0 {
                if dia <= hoy {
                    return Err(Error::CampoDetallado(
                        "fecha_prevista".into(),
                        format!(
                            "Capacidad insuficiente en {nombre_centro} para completar {nombre} antes de la fecha prevista. Ajusta el calendario o la fecha."
                        ),
                    ));
                }
                dia = dia.anterior();
                limite = 1440;
            }
        }
    }
    Ok(())
}

fn centro(db: &mut Conexion, empresa: u64, id: u64) -> Result<Centro, Error> {
    db.exec_first(
        "SELECT id,codigo,nombre,activo FROM inv_fabricacion_centros WHERE id_empresa=? AND id=?",
        (empresa, id),
    )?
    .ok_or(NO_ENCONTRADO)
}

fn lista_centros(db: &mut Conexion, empresa: u64, q: &str) -> Result<Vec<Centro>, Error> {
    let patron = crate::modulos::selectores::patron(q);
    Ok(db.exec("SELECT id,codigo,nombre,activo FROM inv_fabricacion_centros WHERE id_empresa=? AND
        (LOWER(codigo) LIKE ? ESCAPE '!' OR LOWER(nombre) LIKE ? ESCAPE '!') ORDER BY activo DESC,nombre,id",
        (empresa,&patron,&patron))?)
}

async fn centros(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Query(q): Query<HashMap<String, String>>,
) -> Response {
    administracion::ejecutar(
        estado,
        headers,
        Acceso::Operativo(MENU, "leer"),
        false,
        move |db, s| {
            let q = q.get("q").map_or("", String::as_str).trim();
            if q.chars().count() > 120 {
                return Err(Error::Campo("q", "Usa hasta 120 caracteres."));
            }
            let filas = lista_centros(db, s.empresa, q)?;
            if s.json {
                return Ok(Json(json!({"data":filas})).into_response());
            }
            s.pagina(
                db,
                "Centros de trabajo",
                MENU,
                &vista::centros(&filas, q, s.cuenta.permiso(MENU, "escribir")),
            )
        },
    )
    .await
}

async fn formulario_centro(State(estado): State<Estado>, headers: HeaderMap) -> Response {
    administracion::ejecutar(
        estado,
        headers,
        Acceso::Operativo(MENU, "escribir"),
        false,
        |db, s| {
            s.pagina(
                db,
                "Nuevo centro de trabajo",
                MENU,
                &vista::formulario(None, &[], &[], &[], true),
            )
        },
    )
    .await
}

async fn ver_centro(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path(id): Path<u64>,
) -> Response {
    administracion::ejecutar(estado,headers,Acceso::Operativo(MENU,"leer"),false,move|db,s|{
        let a=ambito(db,&s)?;
        let centro=centro(db,a.empresa,id)?;
        let dias:Vec<(u64,u64,u64)>=db.exec("SELECT dia,inicio,fin FROM inv_fabricacion_calendarios WHERE id_empresa=? AND id_sucursal=? AND id_centro=? ORDER BY dia",(a.empresa,a.sucursal,id))?;
        let texto=db.sql("CHAR","TEXT");
        let excepciones:Vec<Excepcion>=db.exec(format!("SELECT CAST(fecha AS {texto}),inicio,fin,motivo FROM inv_fabricacion_excepciones WHERE id_empresa=? AND id_sucursal=? AND id_centro=? ORDER BY fecha DESC LIMIT 100"),(a.empresa,a.sucursal,id))?;
        let (hoy,_)=fecha(db)?;
        let futuras=db.exec::<(String,u64,u64,u64),_>(format!("SELECT CAST(r.fecha AS {texto}),r.inicio,r.fin,r.id_orden FROM inv_fabricacion_reservas r JOIN inv_fabricacion_ordenes o ON o.id_empresa=r.id_empresa AND o.id=r.id_orden JOIN inv_fabricacion_ruta_orden p ON p.id_empresa=r.id_empresa AND p.id=r.id_operacion WHERE r.id_empresa=? AND r.id_sucursal=? AND r.id_centro=? AND o.estado='planificada' AND r.vigente AND p.estado<>'completada' AND r.fecha>=? ORDER BY r.fecha,r.inicio LIMIT 100"),(a.empresa,a.sucursal,id,&hoy))?;
        if s.json {return Ok(Json(json!({"data":centro,"calendario":dias,"excepciones":excepciones,"reservas":futuras})).into_response());}
        s.pagina(db,"Centro de trabajo",MENU,&vista::formulario(Some(&centro),&dias,&excepciones,&futuras,s.cuenta.permiso(MENU,"actualizar")))
    }).await
}

fn respuesta(s: &administracion::Sesion, id: u64, nuevo: bool, mensaje: &str) -> Response {
    let url = format!("{CENTROS}/{id}");
    if s.json {
        (
            if nuevo {
                StatusCode::CREATED
            } else {
                StatusCode::OK
            },
            Json(json!({"data":{"id":id,"url":url},"message":mensaje})),
        )
            .into_response()
    } else {
        Redirect::to(&url).into_response()
    }
}

fn guardar_centro(
    db: &mut Conexion,
    empresa: u64,
    usuario: u64,
    id: Option<u64>,
    d: &Value,
) -> Result<u64, Error> {
    let codigo = opcional(&d["codigo"], "codigo", 40)?
        .ok_or(Error::Campo("codigo", "Indica el código del centro."))?
        .to_uppercase();
    let nombre = opcional(&d["nombre"], "nombre", 120)?
        .ok_or(Error::Campo("nombre", "Indica el nombre del centro."))?;
    if codigo.chars().count() > 40 {
        return Err(Error::Campo(
            "codigo",
            "El código admite hasta 40 caracteres.",
        ));
    }
    let activo = if d["activo"].is_null() {
        false
    } else {
        administracion::bandera(&d["activo"])
            .ok_or(Error::Campo("activo", "Selecciona el estado del centro."))?
    };
    transaccion_empresa(db, empresa, |db| {
        if let Some(existente) = db.exec_first::<u64, _>(
            "SELECT id FROM inv_fabricacion_centros WHERE id_empresa=? AND codigo=? FOR UPDATE",
            (empresa, &codigo),
        )? {
            if Some(existente) != id {
                return Err(Error::Campo(
                    "codigo",
                    "Ya existe un centro con este código.",
                ));
            }
        }
        let marca = marca(db);
        if let Some(id) = id {
            centro(db, empresa, id)?;
            if !activo&&db.exec_first::<u64,_>("SELECT r.id FROM inv_fabricacion_ruta_orden r JOIN inv_fabricacion_ordenes o ON o.id_empresa=r.id_empresa AND o.id=r.id_orden WHERE r.id_empresa=? AND r.id_centro=? AND o.estado='planificada' LIMIT 1",(empresa,id))?.is_some(){
                return Err(Error::Conflicto("El centro tiene órdenes planificadas. Reprograma o cierra las órdenes antes de desactivarlo."));
            }
            db.exec_drop(&format!("UPDATE inv_fabricacion_centros SET codigo=?,nombre=?,activo=?,modificado_por=?,updated_at={marca} WHERE id_empresa=? AND id=?"),(&codigo,nombre,activo,usuario,empresa,id))?;
            Ok(id)
        } else {
            Ok(insertar_id(
                db,
                &format!(
                    "INSERT INTO inv_fabricacion_centros(id_empresa,codigo,nombre,activo,creado_por,created_at,updated_at) VALUES (?,?,?,?,?,{marca},{marca})"
                ),
                (empresa, &codigo, nombre, activo, usuario),
            )?)
        }
    })
}

async fn crear_centro(State(estado): State<Estado>, headers: HeaderMap, req: Request) -> Response {
    let d = match administracion::datos(req).await {
        Ok(d) => d,
        Err(r) => return r,
    };
    administracion::ejecutar(
        estado,
        headers,
        Acceso::Operativo(MENU, "escribir"),
        true,
        move |db, s| {
            let id = guardar_centro(db, s.empresa, s.cuenta.usuario.id, None, &d)?;
            Ok(respuesta(&s, id, true, "Centro de trabajo registrado."))
        },
    )
    .await
}

async fn editar_centro(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path(id): Path<u64>,
    req: Request,
) -> Response {
    let d = match administracion::datos(req).await {
        Ok(d) => d,
        Err(r) => return r,
    };
    administracion::ejecutar(
        estado,
        headers,
        Acceso::Operativo(MENU, "actualizar"),
        true,
        move |db, s| {
            guardar_centro(db, s.empresa, s.cuenta.usuario.id, Some(id), &d)?;
            Ok(respuesta(&s, id, false, "Centro de trabajo actualizado."))
        },
    )
    .await
}

async fn calendario(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path(id): Path<u64>,
    req: Request,
) -> Response {
    let d = match administracion::datos(req).await {
        Ok(d) => d,
        Err(r) => return r,
    };
    administracion::ejecutar(estado,headers,Acceso::Operativo(MENU,"actualizar"),true,move|db,s|{
        let a=ambito(db,&s)?;
        let mut semana=Semana::new();
        if !d.as_object().is_some_and(|campos|campos.contains_key("inicio_1")&&campos.contains_key("fin_1")){
            return Err(Error::Campo("calendario","Completa el formulario del calendario semanal."));
        }
        for dia in 1..=7 {
            let jornada=leer_jornada(&d[format!("inicio_{dia}")],&d[format!("fin_{dia}")])?;
            semana.insert((id,dia),jornada);
        }
        transaccion_empresa(db,a.empresa,|db|{
            centro(db,a.empresa,id)?;
            let (hoy,_)=fecha(db)?;
            let (_,excepciones)=turnos(db,&a,&hoy,"9999-12-31")?;
            for (centro,fecha,inicio,fin) in cargas(db,&a,&hoy,"9999-12-31")? {
                if centro!=id {continue;}
                let disponible=jornada(&semana,&excepciones,id,Dia::leer(&fecha)?);
                if inicio<disponible.0||fin>disponible.1 {
                    return Err(Error::Conflicto("Hay órdenes reservadas fuera del nuevo horario. Reprograma las órdenes antes de cambiar la jornada."));
                }
            }
            db.exec_drop("DELETE FROM inv_fabricacion_calendarios WHERE id_empresa=? AND id_sucursal=? AND id_centro=?",(a.empresa,a.sucursal,id))?;
            for ((_,dia),(inicio,fin)) in semana {
                if fin>inicio {
                    db.exec_drop("INSERT INTO inv_fabricacion_calendarios(id_empresa,id_sucursal,id_centro,dia,inicio,fin) VALUES (?,?,?,?,?,?)",(a.empresa,a.sucursal,id,dia,inicio,fin))?;
                }
            }
            Ok(())
        })?;
        Ok(respuesta(&s,id,false,"Calendario guardado para la sucursal."))
    }).await
}

async fn excepcion(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path(id): Path<u64>,
    req: Request,
) -> Response {
    let d = match administracion::datos(req).await {
        Ok(d) => d,
        Err(r) => return r,
    };
    administracion::ejecutar(estado,headers,Acceso::Operativo(MENU,"actualizar"),true,move|db,s|{
        let a=ambito(db,&s)?;
        let fecha_excepcion=opcional(&d["fecha"],"fecha",10)?.filter(|f|aitrol::fiscal::fecha_iso_valida(f)).ok_or(Error::Campo("fecha","Indica una fecha válida."))?;
        let motivo=opcional(&d["motivo"],"motivo",250)?.ok_or(Error::Campo("motivo","Indica el motivo de la excepción."))?;
        let (inicio,fin)=leer_jornada(&d["inicio"],&d["fin"])?;
        transaccion_empresa(db,a.empresa,|db|{
            centro(db,a.empresa,id)?;
            let (hoy,_)=fecha(db)?;
            if fecha_excepcion<hoy.as_str(){return Err(Error::Campo("fecha","Registra excepciones de hoy o una fecha posterior."));}
            for (centro,_,a,b) in cargas(db,&a,fecha_excepcion,fecha_excepcion)?{
                if centro==id&&(a<inicio||b>fin){return Err(Error::Conflicto("Hay órdenes reservadas fuera del horario propuesto."));}
            }
            let marca=marca(db);
            if let Some(anterior)=db.exec_first::<u64,_>("SELECT id FROM inv_fabricacion_excepciones WHERE id_empresa=? AND id_sucursal=? AND id_centro=? AND fecha=? FOR UPDATE",(a.empresa,a.sucursal,id,fecha_excepcion))?{
                db.exec_drop(&format!("UPDATE inv_fabricacion_excepciones SET inicio=?,fin=?,motivo=?,id_usuario=?,updated_at={marca} WHERE id_empresa=? AND id=?"),(inicio,fin,motivo,s.cuenta.usuario.id,a.empresa,anterior))?;
            }else{
                db.exec_drop(&format!("INSERT INTO inv_fabricacion_excepciones(id_empresa,id_sucursal,id_centro,fecha,inicio,fin,motivo,id_usuario,created_at,updated_at) VALUES (?,?,?,?,?,?,?,?,{marca},{marca})"),(a.empresa,a.sucursal,id,fecha_excepcion,inicio,fin,motivo,s.cuenta.usuario.id))?;
            }
            Ok(())
        })?;
        Ok(respuesta(&s,id,false,"Excepción del calendario guardada."))
    }).await
}

type FilaAgenda = (u64, String, String, u64, u64);

async fn agenda(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Query(q): Query<HashMap<String, String>>,
) -> Response {
    administracion::ejecutar(
        estado,
        headers,
        Acceso::Operativo(MENU, "leer"),
        false,
        move |db, s| {
            let a = ambito(db, &s)?;
            let (hoy, _) = fecha(db)?;
            let desde = q.get("desde").map_or(hoy.as_str(), String::as_str);
            let inicio = Dia::leer(desde)?;
            let mut fin = inicio;
            for _ in 0..6 {
                fin = fin.siguiente();
            }
            let hasta = q.get("hasta").cloned().unwrap_or_else(|| fin.iso());
            let fin = Dia::leer(&hasta)?;
            if fin < inicio {
                return Err(Error::Campo(
                    "hasta",
                    "La fecha final debe ser igual o posterior a la inicial.",
                ));
            }
            let mut dias = Vec::new();
            let mut dia = inicio;
            loop {
                dias.push(dia);
                if dia == fin {
                    break;
                }
                if dias.len() >= 366 {
                    return Err(Error::Campo(
                        "hasta",
                        "Consulta la capacidad por intervalos de hasta un año.",
                    ));
                }
                dia = dia.siguiente();
            }
            let filas = db.lectura(|db| {
                let centros = lista_centros(db, a.empresa, "")?;
                let (semana, excepciones) = turnos(db, &a, desde, &hasta)?;
                let mut cargas_totales = BTreeMap::<(u64, String), u64>::new();
                for (c, fecha, i, f) in cargas(db, &a, desde, &hasta)? {
                    *cargas_totales.entry((c, fecha)).or_default() += f - i;
                }
                let mut filas = Vec::new();
                for dia in &dias {
                    let fecha = dia.iso();
                    for (id, codigo, nombre, activo) in &centros {
                        let (i, f) = jornada(&semana, &excepciones, *id, *dia);
                        let reservado = cargas_totales
                            .get(&(*id, fecha.clone()))
                            .copied()
                            .unwrap_or_default();
                        if *activo || reservado > 0 {
                            filas.push((
                                *id,
                                format!("{codigo} · {nombre}"),
                                fecha.clone(),
                                f.saturating_sub(i),
                                reservado,
                            ));
                        }
                    }
                }
                Ok::<_, Error>(filas)
            })?;
            if s.json {
                return Ok(Json(json!({"data":filas,"desde":desde,"hasta":hasta})).into_response());
            }
            s.pagina(
                db,
                "Capacidad de fabricación",
                MENU,
                &vista::agenda(&filas, desde, &hasta),
            )
        },
    )
    .await
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn calendario_considera_cambio_de_anio_y_bisiesto() {
        assert_eq!(
            Dia::leer("2024-03-01").unwrap().anterior().iso(),
            "2024-02-29"
        );
        assert_eq!(
            Dia::leer("2026-01-01").unwrap().anterior().iso(),
            "2025-12-31"
        );
        assert_eq!(Dia::leer("2026-12-21").unwrap().semana(), 1);
        assert_eq!(Dia::leer("2026-12-27").unwrap().semana(), 7);
        assert_eq!(minuto("08:30"), Some(510));
        assert_eq!(minuto("24:00"), None);
        assert_eq!(minuto("+1:00"), None);
    }

    #[test]
    fn ventanas_respetan_reservas_y_limite_de_precedencia() {
        assert_eq!(
            ventanas_libres(480, 600, &[(500, 530), (560, 580)]),
            vec![(580, 600), (530, 560), (480, 500)]
        );
        assert_eq!(
            ventanas_libres(480, 520, &[(500, 530), (560, 580)]),
            vec![(480, 500)]
        );
        assert!(ventanas_libres(480, 500, &[(450, 510)]).is_empty());
    }
}
