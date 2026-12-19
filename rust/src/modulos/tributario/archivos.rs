use super::*;
use base64::{Engine, engine::general_purpose::STANDARD};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::Write,
    path::{Path as Directorio, PathBuf},
};

const MAX: usize = 10 * 1024 * 1024;

fn formato_valido(ext: &str, bytes: &[u8]) -> bool {
    match ext {
        "pdf" => bytes.starts_with(b"%PDF-"),
        "xlsx" => {
            bytes.starts_with(b"PK\x03\x04") && bytes.windows(15).any(|v| v == b"xl/workbook.xml")
        }
        "csv" | "xml" => std::str::from_utf8(bytes).is_ok_and(|s| {
            let s = s.trim_start_matches('\u{feff}').trim();
            !s.is_empty()
                && !s.contains('\0')
                && (ext != "xml" || (s.starts_with('<') && s.ends_with('>')))
        }),
        _ => false,
    }
}

pub(super) fn adjuntar(
    db: &mut Conexion,
    s: &ContextoTributario<'_>,
    anio: Option<u16>,
    v: &Value,
    raiz: &Directorio,
    pendiente: &mut Option<PathBuf>,
) -> Result<u64, Error> {
    let id = administracion::entero(&v["id_declaracion"]).ok_or(Error::Campo(
        "id_declaracion",
        "Selecciona un papel de trabajo.",
    ))?;
    let p = datos::obtener(db, s, anio, DOCUMENTOS, id)?;
    let tipo = texto(v, "tipo", 14)?;
    if !matches!(tipo, "acuse" | "xml" | "respaldo") {
        return Err(Error::Campo("tipo", "Tipo de respaldo no válido."));
    }
    if tipo == "acuse" && p.estado != "revisado" {
        return Err(Error::Conflicto(
            "Adjunta el acuse después de revisar el papel de trabajo.",
        ));
    }
    let nombre = texto(v, "nombre", 180)?;
    let archivo = &v["archivo"];
    let invalido = || {
        Error::Campo(
            "archivo",
            "Selecciona un PDF, XML, CSV o XLSX válido de hasta 10 MB.",
        )
    };
    let ext = archivo["nombre"]
        .as_str()
        .and_then(|x| x.rsplit_once('.'))
        .map(|(_, x)| x.to_ascii_lowercase())
        .ok_or_else(invalido)?;
    let bytes = STANDARD
        .decode(archivo["base64"].as_str().ok_or_else(invalido)?)
        .map_err(|_| invalido())?;
    if bytes.len() > MAX || !formato_valido(&ext, &bytes) || (tipo == "xml" && ext != "xml") {
        return Err(invalido());
    }
    let huella = format!("{:x}", Sha256::digest(&bytes));
    if db.exec_first::<u64,_>("SELECT id FROM tr_documentos WHERE id_empresa=? AND id_declaracion=? AND tipo=? AND sha256=? LIMIT 1",
        (s.empresa,id,tipo,&huella))?.is_some(){return Err(Error::Conflicto("El archivo ya está adjunto con ese tipo."));}
    let mut aleatorio = [0u8; 16];
    getrandom::fill(&mut aleatorio).map_err(|_| Error::Base)?;
    let nonce = u128::from_ne_bytes(aleatorio);
    let carpeta = format!("tributario/{}", s.empresa);
    fs::create_dir_all(raiz.join(&carpeta)).map_err(|_| Error::Base)?;
    let ruta = format!("{carpeta}/{nonce:032x}.{ext}");
    let path = raiz.join(&ruta);
    let mut f = fs::File::create_new(&path).map_err(|_| Error::Base)?;
    *pendiente = Some(path);
    f.write_all(&bytes)
        .and_then(|_| f.sync_all())
        .map_err(|_| Error::Base)?;
    let documento=crate::modulos::empresas::insertar_id(db,"INSERT INTO tr_documentos(id_empresa,id_declaracion,tipo,nombre,archivo,extension,sha256,bytes,id_usuario_creacion,created_at,updated_at)
        VALUES(?,?,?,?,?,?,?,?,?,CURRENT_TIMESTAMP,CURRENT_TIMESTAMP)",(s.empresa,id,tipo,nombre,&ruta,&ext,&huella,bytes.len() as u64,s.cuenta.usuario.id))?;
    datos::evento(db, s, id, "respaldo_adjunto", Some(nombre))?;
    Ok(documento)
}

type Referencia = (String, String, String, u64);
fn leer(
    raiz: &Directorio,
    empresa: u64,
    referencia: Referencia,
) -> Result<(String, Vec<u8>), Error> {
    let (ruta, ext, huella, tamano) = referencia;
    let prefijo = format!("tributario/{empresa}/");
    let valido = ruta
        .strip_prefix(&prefijo)
        .and_then(|x| x.strip_suffix(&format!(".{ext}")))
        .is_some_and(|x| !x.is_empty() && x.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-'));
    if !valido || !matches!(ext.as_str(), "pdf" | "xml" | "csv" | "xlsx") || tamano > MAX as u64 {
        return Err(Error::Base);
    }
    let path = raiz.join(ruta);
    let fallo = || Error::Conflicto("No se pudo verificar el archivo de respaldo.");
    let meta = path.symlink_metadata().map_err(|_| fallo())?;
    if !meta.is_file() || meta.len() != tamano {
        return Err(fallo());
    }
    let bytes = fs::read(path).map_err(|_| fallo())?;
    if format!("{:x}", Sha256::digest(&bytes)) != huella {
        return Err(fallo());
    }
    Ok((ext, bytes))
}

pub(super) fn constancia(
    db: &mut Conexion,
    empresa: u64,
    id: u64,
    raiz: &Directorio,
) -> Result<(), Error> {
    let archivo = db
        .exec_first(
            "SELECT archivo,extension,sha256,bytes FROM tr_documentos
        WHERE id_empresa=? AND id_declaracion=? AND tipo='acuse'
          AND created_at >= (SELECT MAX(ev.created_at) FROM tr_eventos ev
            WHERE ev.id_empresa=tr_documentos.id_empresa AND ev.id_declaracion=tr_documentos.id_declaracion
              AND ev.accion='revisado')
        ORDER BY id DESC LIMIT 1",
            (empresa, id),
        )?
        .ok_or(Error::Campo(
            "referencia_externa",
            "Adjunta una constancia en Gestión documental antes de registrar la entrega.",
        ))?;
    leer(raiz, empresa, archivo)?;
    Ok(())
}

pub(super) async fn descargar(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path(id): Path<u64>,
) -> Response {
    let raiz = estado.archivos_privados.clone();
    administracion::ejecutar(estado,headers,Acceso::Lectura(DOCUMENTOS.permiso),false,move |db,s|{
        let anio=s.periodo(db)?;
        descargar_privado(db,&ContextoTributario::from(&s),Some(anio),id,&raiz)
    }).await
}

pub(super) fn descargar_privado(db:&mut Conexion,s:&ContextoTributario<'_>,anio:Option<u16>,id:u64,raiz:&Directorio)->Result<Response,Error>{
        let (papel,ruta,ext,sha,bytes):(u64,String,String,String,u64)=db.exec_first("SELECT id_declaracion,archivo,extension,sha256,bytes FROM tr_documentos WHERE id_empresa=? AND id=?",(s.empresa,id))?
            .ok_or(Error::Estado(StatusCode::NOT_FOUND))?;
        datos::obtener(db,s,anio,DOCUMENTOS,papel)?;
        let (ext,datos)=leer(raiz,s.empresa,(ruta,ext,sha,bytes))?;
        Ok(([("content-type","application/octet-stream"),("cache-control","private, no-store"),
            ("x-content-type-options","nosniff"),("content-disposition",&format!("attachment; filename=\"respaldo-{id}.{ext}\""))],datos).into_response())
}
#[test]
fn valida_formato_antes_de_guardar() {
    assert!(formato_valido("pdf", b"%PDF-1.4"));
    assert!(!formato_valido("pdf", b"texto"));
    assert!(!formato_valido("exe", b"ejecutable"));
    assert!(!formato_valido("xlsx", b"PK\x03\x04"));
}
