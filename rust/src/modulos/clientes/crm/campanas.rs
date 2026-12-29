//! Campañas de seguimiento interno. La agenda es la única fuente del estado de cada tarea.
use super::*;
use sha2::{Digest, Sha256};
mod vista;

const URL: &str = "/clientes/crm/campanas";
const MAXIMO: usize = 100;
type Destino = (u64, String, String, String, u64, u64);
type ResumenCampana = (String, String, String, String, u64, u64, u64, u64);
type Miembro = (
    u64,
    String,
    String,
    String,
    String,
    String,
    Option<String>,
    bool,
    String,
);

pub(super) fn disponible(db: &mut Conexion) -> Result<bool, Error> {
    Ok(infraestructura::existe(
        db,
        "crm_actividades",
        Some("clave_campana"),
    )?)
}

fn acceso(db: &mut Conexion, s: &Sesion) -> Result<(u64, u64), Error> {
    if !s.cuenta.permiso(PERMISO, "leer") {
        return Err(Error::Estado(StatusCode::FORBIDDEN));
    }
    if !disponible(db)? {
        return Err(Error::Conflicto(
            "Actualiza el esquema de campañas comerciales antes de continuar.",
        ));
    }
    ambito(s)
}

struct Segmento<'a> {
    etapa: &'a str,
    origen: &'a str,
    responsable: u64,
    hasta: Option<&'a str>,
}
impl<'a> Segmento<'a> {
    fn leer(v: &'a Value) -> Result<Self, Error> {
        let fase = administracion::opcional(&v["etapa"], "etapa", 20)?.unwrap_or("");
        if !fase.is_empty() && (etapa(fase).is_none() || cerrada(fase)) {
            return Err(Error::Campo("etapa", "Selecciona una etapa abierta."));
        }
        let origen = administracion::opcional(&v["origen"], "origen", 20)?.unwrap_or("");
        if !origen.is_empty() && !ORIGENES.iter().any(|o| o.0 == origen) {
            return Err(Error::Campo("origen", "Selecciona un origen válido."));
        }
        Ok(Self {
            etapa: fase,
            origen,
            responsable: id_opcional(&v["id_responsable"], "id_responsable")?.unwrap_or(0),
            hasta: fecha_opcional(v, "hasta")?,
        })
    }
    fn json(&self) -> Value {
        json!({"etapa":self.etapa,"origen":self.origen,"id_responsable":(self.responsable!=0).then_some(self.responsable),"hasta":self.hasta})
    }
    fn destinos(
        &self,
        db: &mut Conexion,
        empresa: u64,
        sucursal: u64,
    ) -> Result<Vec<Destino>, Error> {
        let mut parametros = vec![empresa.into(), sucursal.into()];
        let mut filtros = String::new();
        if !self.etapa.is_empty() {
            filtros.push_str(" AND o.etapa=?");
            parametros.push(self.etapa.into())
        }
        if !self.origen.is_empty() {
            filtros.push_str(" AND o.origen=?");
            parametros.push(self.origen.into())
        }
        if self.responsable > 0 {
            filtros.push_str(" AND o.id_responsable=?");
            parametros.push(self.responsable.into())
        }
        if let Some(hasta) = self.hasta {
            filtros.push_str(" AND o.fecha_prevista<=CAST(? AS DATE)");
            parametros.push(hasta.into())
        }
        Ok(db.exec(format!("SELECT o.id,o.titulo,u.name,o.etapa,o.importe,o.id_responsable {UNION}
            WHERE o.id_empresa=? AND o.id_sucursal=? AND u.activo AND o.etapa NOT IN ('ganada','perdida')
            AND (o.id_cliente IS NULL OR (c.activo AND c.deleted_at IS NULL)) {filtros}
            AND NOT EXISTS (SELECT 1 FROM crm_actividades a WHERE a.id_empresa=o.id_empresa AND a.id_sucursal=o.id_sucursal
                AND a.id_oportunidad=o.id AND a.completada_at IS NULL)
            ORDER BY o.id LIMIT {}",MAXIMO+1),mysql::Params::Positional(parametros))?)
    }
}
fn firma(valor: Value) -> String {
    format!("{:x}", Sha256::digest(valor.to_string().as_bytes()))
}
fn muestra(segmento: &Segmento, filas: &[Destino]) -> String {
    firma(json!([segmento.json(), filas]))
}

pub(super) async fn panel(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Query(f): Query<HashMap<String, String>>,
) -> Response {
    administracion::ejecutar(estado,headers,Acceso::Operativo(PERMISO,"leer"),false,move|db,s|{
        let (empresa,sucursal)=acceso(db,&s)?;
        let pagina=f.get("page").map_or(Some(1),|p|p.parse::<u64>().ok()).filter(|p|(1..=100_000).contains(p)).ok_or(Error::Campo("page","Página inválida."))?;
        let v=json!(f);
        let segmento=Segmento::leer(&v)?;
        let editar=s.cuenta.permiso(PERMISO,"actualizar");
        let destinos=if editar {segmento.destinos(db,empresa,sucursal)?}else{vec![]};
        let mut bytes=[0u8;16];
        getrandom::fill(&mut bytes).map_err(|_|Error::Base)?;
        let clave=bytes.iter().map(|b|format!("{b:02x}")).collect::<String>();
        let previa=muestra(&segmento,&destinos);
        let texto=db.sql("CHAR","TEXT");
        let mut historial:Vec<ResumenCampana>=db.exec(format!("SELECT k.clave,k.nombre,CAST(a.fecha AS {texto}),a.tipo,COUNT(*),
            SUM(CASE WHEN a.completada_at IS NOT NULL THEN 1 ELSE 0 END),
            SUM(CASE WHEN o.etapa='ganada' THEN 1 ELSE 0 END),
            SUM(CASE WHEN o.etapa='perdida' THEN 1 ELSE 0 END)
            FROM (SELECT * FROM crm_campanas WHERE id_empresa=? AND id_sucursal=? ORDER BY created_at DESC,clave LIMIT 26 OFFSET ?) k
            JOIN crm_actividades a ON a.id_empresa=k.id_empresa AND a.id_sucursal=k.id_sucursal AND a.clave_campana=k.clave
            JOIN crm_oportunidades o ON o.id_empresa=a.id_empresa AND o.id_sucursal=a.id_sucursal AND o.id=a.id_oportunidad
            GROUP BY k.clave,k.nombre,k.created_at,a.fecha,a.tipo ORDER BY k.created_at DESC,k.clave"),
            (empresa,sucursal,(pagina-1)*25))?;
        let siguiente=historial.len()>25;
        historial.truncate(25);
        if s.json{
            let resultados:Vec<_>=historial.iter().map(|(id,n,fecha,t,total,hechas,ganadas,perdidas)|json!({"clave":id,"nombre":n,"fecha":fecha,"tipo":t,"total":total,"completadas":hechas,"ganadas":ganadas,"perdidas":perdidas})).collect();
            let filas:Vec<_>=destinos.iter().take(MAXIMO).map(|(id,t,r,f,i,_)|json!({"id":id,"titulo":t,"responsable":r,"etapa":f,"importe":i})).collect();
            return Ok(Json(json!({"data":resultados,"page":pagina,"more":siguiente,"destinos":filas,"excede_limite":destinos.len()>MAXIMO,"clave_operacion":clave,"vista_previa":previa})).into_response())
        }
        let mut html=vista::cabecera("Campañas de seguimiento");
        if editar{
            let hoy=infraestructura::fecha(db)?.0;
            vista::programacion(&mut html,&segmento,&responsables(db,empresa)?,&destinos,&hoy,&clave,&previa);
        }
        vista::historial(&mut html,&historial,pagina,siguiente);
        s.pagina(db,"Campañas de seguimiento",PERMISO,&html)
    }).await
}

pub(super) async fn programar(
    State(estado): State<Estado>,
    headers: HeaderMap,
    req: Request,
) -> Response {
    let v = match administracion::datos(req).await {
        Ok(v) => v,
        Err(r) => return r,
    };
    administracion::ejecutar(estado,headers,Acceso::Operativo(PERMISO,"actualizar"),true,move|db,s|{
        let (empresa,sucursal)=acceso(db,&s)?;
        let actor=s.cuenta.usuario.id;
        let segmento=Segmento::leer(&v)?;
        let clave=requerido(&v,"clave_operacion",32)?;
        if clave.len()!=32 || !clave.bytes().all(|b|b.is_ascii_hexdigit()){return Err(Error::Campo("clave_operacion","Referencia de campaña inválida."))}
        let previa=requerido(&v,"vista_previa",64)?;
        let nombre=requerido(&v,"nombre",100)?;
        let tipo=requerido(&v,"tipo",20)?;
        if !TIPOS.iter().any(|t|t.0==tipo){return Err(Error::Campo("tipo","Selecciona el tipo de seguimiento."))}
        let fecha=fecha_opcional(&v,"fecha")?.ok_or(Error::Campo("fecha","Selecciona una fecha."))?;
        let descripcion=requerido(&v,"descripcion",250)?;
        let huella=firma(json!([actor,segmento.json(),previa,nombre,tipo,fecha,descripcion]));
        let creada=transaccion_empresa(db,empresa,|db|{
            if let Some(existente)=db.exec_first::<String,_>("SELECT huella FROM crm_campanas WHERE id_empresa=? AND id_sucursal=? AND clave=?",(empresa,sucursal,clave))?{
                return if existente==huella{Ok(false)}else{Err(Error::Conflicto("La referencia ya pertenece a otra campaña."))}
            }
            if fecha<infraestructura::fecha(db)?.0.as_str(){return Err(Error::Campo("fecha","Elige hoy o una fecha posterior."))}
            let filas=segmento.destinos(db,empresa,sucursal)?;
            if filas.is_empty()||filas.len()>MAXIMO||previa!=muestra(&segmento,&filas){
                return Err(Error::Conflicto("La selección cambió o supera 100 oportunidades. Revisa la vista previa antes de programar."))
            }
            db.exec_drop("INSERT INTO crm_campanas (id_empresa,id_sucursal,clave,nombre,filtros,huella,creado_por,created_at) VALUES(?,?,?,?,?,?,?,CURRENT_TIMESTAMP)",(empresa,sucursal,clave,nombre,segmento.json().to_string(),&huella,actor))?;
            for (id,..) in filas{
                db.exec_drop("INSERT INTO crm_actividades (id_empresa,id_sucursal,id_oportunidad,tipo,fecha,descripcion,creado_por,clave_campana,created_at,updated_at)
                    VALUES(?,?,?,?,?,?,?,?,CURRENT_TIMESTAMP,CURRENT_TIMESTAMP)",(empresa,sucursal,id,tipo,fecha,descripcion,actor,clave))?;
            }
            Ok(true)
        })?;
        if s.json{return Ok((if creada{StatusCode::CREATED}else{StatusCode::OK},Json(json!({"data":{"clave":clave,"creada":creada}}))).into_response())}
        Ok(Redirect::to(&format!("{URL}/{clave}")).into_response())
    }).await
}

pub(super) async fn detalle(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path(clave): Path<String>,
) -> Response {
    administracion::ejecutar(estado,headers,Acceso::Operativo(PERMISO,"leer"),false,move|db,s|{
        let (empresa,sucursal)=acceso(db,&s)?;
        let (nombre,autor,filtros)=db.exec_first::<(String,String,String),_>("SELECT k.nombre,u.name,k.filtros FROM crm_campanas k JOIN users u ON u.id=k.creado_por
            WHERE k.id_empresa=? AND k.id_sucursal=? AND k.clave=?",(empresa,sucursal,&clave))?.ok_or(Error::Estado(StatusCode::NOT_FOUND))?;
        let texto=db.sql("CHAR","TEXT");
        let filas:Vec<Miembro>=db.exec(format!("SELECT o.id,o.titulo,u.name,o.etapa,a.descripcion,CAST(a.fecha AS {texto}),a.resultado,a.completada_at IS NOT NULL,a.tipo
            FROM crm_actividades a JOIN crm_oportunidades o ON o.id_empresa=a.id_empresa AND o.id_sucursal=a.id_sucursal AND o.id=a.id_oportunidad
            JOIN users u ON u.id=o.id_responsable AND u.id_empresa=o.id_empresa
            WHERE a.id_empresa=? AND a.id_sucursal=? AND a.clave_campana=? ORDER BY a.completada_at IS NOT NULL,o.id"),(empresa,sucursal,&clave))?;
        if s.json{
            let datos:Vec<_>=filas.iter().map(|(id,t,r,f,d,fecha,res,ok,tipo)|json!({"id":id,"titulo":t,"responsable":r,"etapa":f,"descripcion":d,"fecha":fecha,"resultado":res,"completada":ok,"tipo":tipo})).collect();
            return Ok(Json(json!({"nombre":nombre,"autor":autor,"filtros":serde_json::from_str::<Value>(&filtros).ok(),"data":datos})).into_response());
        }
        s.pagina(db,"Detalle de campaña",PERMISO,&vista::detalle(&nombre,&autor,&filas))
    }).await
}
