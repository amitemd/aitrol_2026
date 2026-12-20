use mysql::{Params, Value};
use sha2::{Digest, Sha256};

use crate::{
    modulos::empresas::insertar_id,
    persistencia::{Conexion, Consulta},
};

use super::{listado, dominio::{
    Agenda, ContenidoFicha, ControlTurno, Estancia, FiltrosAgenda, Horario, IdentidadClinica, PanelClinico,
    PanelFicha, RechazoTurno, RecursoClinico, RegistroClinico, Repositorio, Reserva, Turno, Unidad, VistaAgenda,
    pasos_recepcion,
}};

pub struct DatosClinicos<'a>(pub &'a mut Conexion);

impl DatosClinicos<'_> {
    pub(super) fn datos_control(&mut self, empresa: u64, turno: u64) -> mysql::Result<Option<ControlTurno>> {
        let fila: Option<(u8, String, String, String, u64)> = self.0.exec_first(
            "SELECT p.id_tipo_identificacion,p.identificacion,p.nombre,COALESCE(p.apellido,''),t.id_profesional
             FROM amb_turnos t JOIN amb_pacientes a ON a.id=t.id_paciente AND a.id_empresa=t.id_empresa
             JOIN personas p ON p.id=a.id_persona WHERE t.id_empresa=? AND t.id=?
               AND p.id_tipo_identificacion IN (1,3) AND p.identificacion IS NOT NULL",
            (empresa, turno),
        )?;
        Ok(fila.map(|(tipo_documento, documento, nombres, apellidos, profesional)| ControlTurno {
            tipo_documento, documento, nombres, apellidos, profesional,
        }))
    }
}

fn columnas_turno(db: &Conexion) -> String {
    let fechas = db.sql(
        "DATE_FORMAT(t.inicio, '%Y-%m-%dT%H:%i'), DATE_FORMAT(t.fin, '%H:%i')",
        "TO_CHAR(t.inicio, 'YYYY-MM-DD\"T\"HH24:MI'), TO_CHAR(t.fin, 'HH24:MI')",
    );
    format!(
        "
    SELECT t.id, {fechas},
           TRIM(CONCAT_WS(' ', p.nombre, p.apellido)), u.name, t.tipo, t.estado,
           COALESCE(NULLIF(t.especialidad, ''), t.consultorio, ''), COALESCE(t.seguro, ''),
           t.revision, t.id_profesional, t.consultorio
    FROM amb_turnos t
    JOIN amb_pacientes a ON a.id = t.id_paciente AND a.id_empresa = t.id_empresa
    JOIN personas p ON p.id = a.id_persona
    JOIN users u ON u.id = t.id_profesional
    WHERE t.id_empresa = ?"
    )
}
const LABORATORIO_PENDIENTE: &str = "
    FROM amb_registros orden
    LEFT JOIN amb_registros resultado ON resultado.id_orden = orden.id
    WHERE orden.tipo = 'orden_lab' AND resultado.id IS NULL";

type FilaTurno = (
    u64,
    String,
    String,
    String,
    String,
    String,
    String,
    String,
    String,
    u64,
    u64,
    Option<String>,
);

fn turno(
    (
        id,
        inicio,
        fin,
        paciente,
        profesional,
        tipo,
        estado,
        especialidad,
        seguro,
        revision,
        id_profesional,
        consultorio,
    ): FilaTurno,
) -> Turno {
    Turno {
        id,
        inicio,
        fin,
        paciente,
        profesional,
        tipo,
        estado,
        especialidad,
        seguro,
        revision,
        id_profesional,
        consultorio,
    }
}

fn bloquear_agenda(
    tx: &mut Conexion,
    empresa: u64,
    documento: &str,
    horarios: &[(u64, Option<&str>)],
    reserva: Option<(u64, &str)>,
) -> mysql::Result<()> {
    let mut recursos = Vec::with_capacity(horarios.len() * 2 + 1);
    recursos.push(format!(
        "paciente:{:x}",
        Sha256::digest(documento.as_bytes())
    ));
    if let Some((actor, clave)) = reserva {
        recursos.push(format!("reserva:{:x}", Sha256::digest(format!("{actor}:{clave}").as_bytes())));
    }
    for &(profesional, consultorio) in horarios {
        recursos.push(format!("medico:{profesional}"));
        if let Some(sala) = consultorio {
            recursos.push(format!(
                "sala:{:x}",
                Sha256::digest(sala.trim().to_lowercase().as_bytes())
            ));
        }
    }
    recursos.sort_unstable();
    recursos.dedup();
    for recurso in recursos {
        tx.exec_drop(
            tx.sql(
                "INSERT INTO amb_recursos_agenda (id_empresa, recurso) VALUES (?, ?)
                ON DUPLICATE KEY UPDATE recurso = VALUES(recurso)",
                "INSERT INTO amb_recursos_agenda (id_empresa, recurso) VALUES (?, ?)
                ON CONFLICT (id_empresa, recurso) DO UPDATE SET recurso = EXCLUDED.recurso",
            ),
            (empresa, recurso),
        )?;
    }
    Ok(())
}

fn existe_cruce(
    tx: &mut Conexion,
    empresa: u64,
    paciente: u64,
    horario: &Horario,
    excluir: u64,
) -> mysql::Result<bool> {
    let fin = fin_turno(tx);
    let cruce: Option<u64> = tx.exec_first(
        format!(
            "SELECT id FROM amb_turnos
         WHERE id_empresa = ? AND id <> ? AND estado NOT IN ('cancelado', 'ausente')
         AND inicio < {fin} AND fin > ?
         AND (id_profesional = ? OR id_paciente = ? OR LOWER(TRIM(consultorio)) = ?)
         LIMIT 1 FOR UPDATE"
        ),
        (
            empresa,
            excluir,
            &horario.inicio,
            horario.minutos,
            &horario.inicio,
            horario.profesional,
            paciente,
            horario
                .consultorio
                .as_ref()
                .map(|sala| sala.trim().to_lowercase()),
        ),
    )?;
    Ok(cruce.is_some())
}

fn fin_turno(db: &Conexion) -> &'static str {
    db.sql(
        "DATE_ADD(?, INTERVAL ? MINUTE)",
        "CAST(? AS TIMESTAMP) + CAST(? AS INTEGER) * INTERVAL '1 minute'",
    )
}

enum ErrorTransaccion {
    Base(mysql::Error),
    Rechazo(RechazoTurno),
}

impl From<mysql::Error> for ErrorTransaccion {
    fn from(error: mysql::Error) -> Self {
        Self::Base(error)
    }
}

impl DatosClinicos<'_> {
    pub fn persona_documento(&mut self, empresa: u64, tipo: u8, documento: &str) -> mysql::Result<Option<serde_json::Value>> {
        let objeto = self.0.sql("JSON_OBJECT", "JSON_BUILD_OBJECT");
        let campos = "'nombre', p.nombre, 'apellido', p.apellido,
              'fecha_nacimiento', p.fecha_nacimiento, 'email', p.email, 'telefono', p.telefono,
              'celular', p.celular, 'direccion', p.direccion, 'ciudad', c.nombre,
              'urbanizacion', p.urbanizacion, 'etapa', p.etapa, 'manzana', p.manzana, 'villa', p.villa,
              'referencia', p.referencia";
        let fila: Option<String> = self.0.exec_first(format!("SELECT {objeto}({campos},'origen','pacientes')
             FROM amb_pacientes a JOIN personas p ON p.id=a.id_persona LEFT JOIN ciudades c ON c.id=p.id_ciudad
             WHERE a.id_empresa=? AND p.id_tipo_identificacion=? AND p.identificacion=?"),(empresa,tipo,documento))?;
        let fila = match fila {
            Some(fila) => Some(fila),
            None => self.0.exec_first(format!("SELECT {objeto}({campos},'origen','personas') FROM personas p LEFT JOIN ciudades c ON c.id=p.id_ciudad
             WHERE p.id_tipo_identificacion=? AND p.identificacion=?"),(tipo,documento))?,
        };
        fila.map(|valor| serde_json::from_str(&valor).map_err(|error| mysql::Error::IoError(std::io::Error::other(error))))
            .transpose()
    }
    fn transaccion<T>(
        &mut self,
        ejecutar: impl FnOnce(&mut Conexion) -> mysql::Result<Result<T, RechazoTurno>>,
    ) -> mysql::Result<Result<T, RechazoTurno>> {
        match self
            .0
            .escritura(|db| ejecutar(db)?.map_err(ErrorTransaccion::Rechazo))
        {
            Ok(valor) => Ok(Ok(valor)),
            Err(ErrorTransaccion::Rechazo(error)) => Ok(Err(error)),
            Err(ErrorTransaccion::Base(error)) => Err(error),
        }
    }
    pub fn reprogramar(
        &mut self,
        empresa: u64,
        actor: u64,
        id: u64,
        revision: u64,
        mut horario: Horario,
    ) -> mysql::Result<Result<(), RechazoTurno>> {
        type Anterior = (u64, u64, Option<String>, Option<u8>, Option<String>, u64);
        self.transaccion(|tx| {
        let anterior: Option<Anterior> = tx.exec_first(
            "SELECT t.id_paciente, t.id_profesional, t.consultorio, p.id_tipo_identificacion, p.identificacion, t.revision
             FROM amb_turnos t JOIN amb_pacientes a ON a.id = t.id_paciente AND a.id_empresa = t.id_empresa
             JOIN personas p ON p.id = a.id_persona WHERE t.id_empresa = ? AND t.id = ?", (empresa, id))?;
        let Some((paciente, profesional, consultorio, tipo_doc, documento, registrada)) = anterior
        else {
            return Ok(Err(RechazoTurno::NoEncontrado));
        };
        if let Some(nombre) = &horario.consultorio {
            let canonico = super::catalogos::canonico(tx, empresa, "consultorio", nombre)?;
            let Some(canonico) = canonico else {
                return Ok(Err(RechazoTurno::CatalogoInvalido));
            };
            horario.consultorio = Some(canonico);
        }
        let documento = format!(
            "{}:{}",
            tipo_doc.unwrap_or(0),
            documento.unwrap_or_default().to_uppercase()
        );
        bloquear_agenda(
            tx,
            empresa,
            &documento,
            &[
                (profesional, consultorio.as_deref()),
                (horario.profesional, horario.consultorio.as_deref()),
            ],
            None,
        )?;
        let actual: Option<(u64, String)> = tx.exec_first(
            "SELECT revision, estado FROM amb_turnos WHERE id_empresa = ? AND id = ? FOR UPDATE",
            (empresa, id),
        )?;
        let Some((actual, estado)) = actual else {
            return Ok(Err(RechazoTurno::NoEncontrado));
        };
        if revision != actual
            || registrada != actual
            || !matches!(estado.as_str(), "agendado" | "confirmado")
        {
            return Ok(Err(RechazoTurno::RevisionObsoleta));
        }
        if existe_cruce(tx, empresa, paciente, &horario, id)? {
            return Ok(Err(RechazoTurno::Cruce));
        }
        let fin = fin_turno(tx);
        tx.exec_drop(&format!("UPDATE amb_turnos SET id_profesional = ?, inicio = ?, fin = {fin},
            consultorio = ?, estado = 'agendado', revision = revision + 1, updated_at = NOW()
            WHERE id_empresa = ? AND id = ?"),
            (horario.profesional, &horario.inicio, &horario.inicio, horario.minutos, horario.consultorio, empresa, id))?;
        tx.exec_drop(
            "INSERT INTO amb_transiciones (id_turno, id_usuario, estado, created_at)
            VALUES (?, ?, 'reprogramado', NOW())",
            (id, actor),
        )?;
        Ok(Ok(()))
        })
    }

    pub fn agendar(
        &mut self,
        empresa: u64,
        actor: u64,
        mut datos: Reserva,
    ) -> mysql::Result<Result<u64, RechazoTurno>> {
        self.transaccion(|tx| {
        if let Some(especialidad) = super::catalogos::especialidad_profesional(tx, empresa, datos.profesional)? {
            datos.especialidad = Some(especialidad);
        }
        let mut opciones = Vec::with_capacity(3);
        for (campo, nombre) in [
            ("consultorio", datos.consultorio.as_deref()),
            ("especialidad", datos.especialidad.as_deref()),
            ("seguro", datos.seguro.as_deref()),
        ] {
            let canonico: Option<String> = match nombre {
                Some(nombre) => {
                    let valor = super::catalogos::canonico(tx, empresa, campo, nombre)?;
                    if valor.is_none() {
                        return Ok(Err(RechazoTurno::CatalogoInvalido));
                    }
                    valor
                }
                None => None,
            };
            opciones.push(canonico);
        }
        let [consultorio, especialidad, seguro]: [Option<String>; 3] =
            opciones.try_into().expect("hay tres campos de catálogo");
        if let Some((_, Some(nacimiento))) = datos.filiacion.iter().find(|(campo, _)| *campo == "fecha_nacimiento") {
            let (hoy, _) = crate::modulos::panel::infraestructura::fecha(tx)?;
            if nacimiento > &hoy { return Ok(Err(RechazoTurno::NacimientoFuturo)); }
        }
        let huella = datos.clave_reserva.as_ref().map(|_| {
            let normalizada = serde_json::json!({
                "documento": datos.documento, "tipo_documento": datos.tipo_documento,
                "nombres": datos.nombres, "apellidos": datos.apellidos, "filiacion": datos.filiacion,
                "editar_persona": datos.editar_persona, "cortesia": datos.cortesia,
                "profesional": datos.profesional, "inicio": datos.inicio, "duracion": datos.minutos,
                "tipo": datos.tipo, "consultorio": consultorio, "especialidad": especialidad, "seguro": seguro,
            });
            format!("{:x}", Sha256::digest(normalizada.to_string().as_bytes()))
        });
        let documento = format!("{}:{}", datos.tipo_documento, datos.documento);
        let horario = Horario {
            profesional: datos.profesional,
            inicio: datos.inicio,
            minutos: datos.minutos,
            consultorio,
        };
        bloquear_agenda(
            tx,
            empresa,
            &documento,
            &[(horario.profesional, horario.consultorio.as_deref())],
            datos.clave_reserva.as_deref().map(|clave| (actor, clave)),
        )?;
        let uuid = tx.sql("?", "CAST(? AS UUID)");
        if let Some(clave) = &datos.clave_reserva
            && let Some((id, anterior)) = tx.exec_first::<(u64, Option<String>), _>(
                format!("SELECT id, huella_reserva FROM amb_turnos WHERE id_empresa = ? AND id_creador = ? AND clave_reserva = {uuid}"),
                (empresa, actor, clave),
            )?
        {
            return Ok(if anterior == huella { Ok(id) } else { Err(RechazoTurno::ReservaReutilizada) });
        }
        let persona: Option<u64> = tx.exec_first(
            "SELECT id FROM personas WHERE id_tipo_identificacion = ? AND identificacion = ? FOR UPDATE",
            (datos.tipo_documento, &datos.documento),
        )?;
        let (persona, creada) = match persona {
            Some(id) => (id, false),
            None => {
                let Some(nombres) = datos.nombres.as_deref() else {
                    return Ok(Err(RechazoTurno::PersonaSinNombre));
                };
                let id = super::catalogos::insertar_nuevo(tx,
                    "INSERT INTO personas (id_tipo_identificacion, identificacion, nombre, apellido, id_usuario_creacion, created_at, updated_at)
                     VALUES (?, ?, ?, ?, ?, NOW(), NOW())",
                    "(id_tipo_identificacion, identificacion)",
                    (datos.tipo_documento, &datos.documento, nombres, &datos.apellidos, actor),
                )?;
                match id {
                    Some(id) => (id, true),
                    None => (tx.exec_first::<u64, _>(
                        "SELECT id FROM personas WHERE id_tipo_identificacion = ? AND identificacion = ? FOR UPDATE",
                        (datos.tipo_documento, &datos.documento),
                    )?.ok_or_else(|| mysql::Error::IoError(std::io::Error::other("No se encontró la persona vinculada")))?, false)
                }
            }
        };
        if creada || datos.editar_persona {
            if !creada && let Some(nombre) = datos.nombres.take() { datos.filiacion.push(("nombre", Some(nombre))); }
            if !datos.filiacion.is_empty() {
                let campos = datos.filiacion.iter().map(|(campo, _)| format!("{campo} = ?")).collect::<Vec<_>>().join(", ");
                let mut valores: Vec<_> = datos.filiacion.into_iter().map(|(_, valor)| Value::from(valor)).collect();
                valores.extend([Value::from(actor), Value::from(persona)]);
                tx.exec_drop(&format!("UPDATE personas SET {campos}, id_usuario_modificacion = ?, updated_at = NOW() WHERE id = ?"), Params::Positional(valores))?;
            }
        }
        let conflicto = tx.sql("ON DUPLICATE KEY UPDATE id = LAST_INSERT_ID(id)",
            "ON CONFLICT (id_empresa, id_persona) DO UPDATE SET id = amb_pacientes.id");
        let paciente = insertar_id(tx,
            &format!("INSERT INTO amb_pacientes (id_empresa, id_persona, created_at, updated_at)
             VALUES (?, ?, NOW(), NOW()) {conflicto}"),
            (empresa, persona),
        )?;
        if existe_cruce(tx, empresa, paciente, &horario, 0)? {
            return Ok(Err(RechazoTurno::Cruce));
        }
        let fin = fin_turno(tx);
        let id = insertar_id(tx,
            &format!("INSERT INTO amb_turnos (id_empresa, id_creador, id_paciente, id_profesional, inicio, fin,
             tipo, estado, consultorio, especialidad, seguro, cortesia, clave_reserva, huella_reserva, created_at, updated_at)
             VALUES (?, ?, ?, ?, ?, {fin}, ?, 'agendado', ?, ?, ?, ?, {uuid}, ?, NOW(), NOW())"),
            Params::Positional(vec![empresa.into(), actor.into(), paciente.into(), horario.profesional.into(),
                (&horario.inicio).into(), horario.inicio.into(), horario.minutos.into(), datos.tipo.into(),
                horario.consultorio.into(), especialidad.into(), seguro.into(), datos.cortesia.into(),
                datos.clave_reserva.into(), huella.into()]),
        )?;
        tx.exec_drop(
            "INSERT INTO amb_transiciones (id_turno, id_usuario, estado, created_at)
            VALUES (?, ?, 'agendado', NOW())",
            (id, actor),
        )?;
        Ok(Ok(id))
        })
    }

    pub fn recepcion(
        &mut self,
        empresa: u64,
        actor: u64,
        id: u64,
        destino: &str,
    ) -> mysql::Result<Result<(), RechazoTurno>> {
        self.transicion(empresa, actor, id, destino, None)
    }

    pub fn atencion(
        &mut self,
        empresa: u64,
        actor: u64,
        id: u64,
        destino: &str,
        administrador: bool,
    ) -> mysql::Result<Result<(), RechazoTurno>> {
        self.transicion(empresa, actor, id, destino, Some(administrador))
    }

    fn transicion(
        &mut self,
        empresa: u64,
        actor: u64,
        id: u64,
        destino: &str,
        clinica: Option<bool>,
    ) -> mysql::Result<Result<(), RechazoTurno>> {
        self.transaccion(|tx| {
        let turno: Option<(String, u64, String)> = tx.exec_first(
            "SELECT estado, id_profesional, tipo FROM amb_turnos WHERE id_empresa = ? AND id = ? FOR UPDATE",
            (empresa, id),
        )?;
        let Some((estado, profesional, tipo)) = turno else {
            return Ok(Err(RechazoTurno::NoEncontrado));
        };
        if clinica == Some(false) && actor != profesional {
            return Ok(Err(RechazoTurno::ProfesionalNoAutorizado));
        }
        if estado != destino {
            let permitido = if clinica.is_some() {
                matches!(
                    (estado.as_str(), destino),
                    ("espera", "atencion") | ("atencion", "atendido")
                )
            } else {
                pasos_recepcion(&estado)
                    .iter()
                    .any(|(clave, _)| *clave == destino)
            };
            if !permitido {
                return Ok(Err(RechazoTurno::TransicionInvalida));
            }
            if destino == "atendido" {
                let registro: Option<u64> = tx.exec_first(
                    "SELECT id FROM amb_registros WHERE id_turno = ? AND tipo = ? AND NOT incompleto LIMIT 1",
                    (id, tipo),
                )?;
                if registro.is_none() {
                    return Ok(Err(RechazoTurno::RegistroClinicoIncompleto));
                }
            }
            tx.exec_drop(
                "UPDATE amb_turnos SET estado = ?, revision = revision + 1, updated_at = NOW()
                WHERE id_empresa = ? AND id = ?",
                (destino, empresa, id),
            )?;
            tx.exec_drop(
                "INSERT INTO amb_transiciones (id_turno, id_usuario, estado, created_at)
                VALUES (?, ?, ?, NOW())",
                (id, actor, destino),
            )?;
        }
        Ok(Ok(()))
        })
    }

    pub fn ficha(&mut self, empresa: u64, id: u64) -> mysql::Result<Option<Turno>> {
        let columnas = columnas_turno(self.0);
        let fila = self
            .0
            .exec_first(format!("{columnas} AND t.id = ?"), (empresa, id))?;
        Ok(fila.map(turno))
    }

    pub fn identidad_clinica(
        &mut self,
        empresa: u64,
        turno: u64,
    ) -> mysql::Result<Option<IdentidadClinica>> {
        type Identidad = (
            Option<String>,
            Option<String>,
            Option<u32>,
            Option<u32>,
            Option<String>,
            Option<String>,
            Option<String>,
            Option<String>,
            Option<String>,
            Option<String>,
            Option<String>,
            bool,
        );
        let edad = self.0.sql("DATE_FORMAT(p.fecha_nacimiento, '%Y-%m-%d'),
                    CASE WHEN p.fecha_nacimiento <= DATE(t.inicio) THEN TIMESTAMPDIFF(MONTH, p.fecha_nacimiento, DATE(t.inicio)) END,
                    CASE WHEN p.fecha_nacimiento <= DATE(t.inicio) THEN DATEDIFF(t.inicio, p.fecha_nacimiento) END",
                    "TO_CHAR(p.fecha_nacimiento, 'YYYY-MM-DD'),
                    CASE WHEN p.fecha_nacimiento <= CAST(t.inicio AS DATE) THEN
                        CAST(EXTRACT(YEAR FROM AGE(CAST(t.inicio AS DATE), p.fecha_nacimiento)) * 12
                            + EXTRACT(MONTH FROM AGE(CAST(t.inicio AS DATE), p.fecha_nacimiento)) AS INTEGER) END,
                    CASE WHEN p.fecha_nacimiento <= CAST(t.inicio AS DATE) THEN CAST(t.inicio AS DATE) - p.fecha_nacimiento END");
        let fila: Option<Identidad> = self.0.exec_first(
            format!("SELECT p.identificacion, {edad},
                    p.telefono, p.celular, p.email, p.direccion, c.nombre, p.urbanizacion, p.etapa, t.cortesia
             FROM amb_turnos t JOIN amb_pacientes a ON a.id = t.id_paciente AND a.id_empresa = t.id_empresa
             JOIN personas p ON p.id = a.id_persona LEFT JOIN ciudades c ON c.id = p.id_ciudad
             WHERE t.id_empresa = ? AND t.id = ?"), (empresa, turno))?;
        let Some((
            identificacion,
            nacimiento,
            meses_edad,
            dias_edad,
            telefono,
            celular,
            correo,
            direccion,
            ciudad,
            urbanizacion,
            etapa,
            cortesia,
        )) = fila
        else {
            return Ok(None);
        };
        let (manzana, villa, referencia) = self
            .0
            .exec_first(
                "SELECT p.manzana, p.villa, p.referencia FROM amb_turnos t
             JOIN amb_pacientes a ON a.id = t.id_paciente AND a.id_empresa = t.id_empresa
             JOIN personas p ON p.id = a.id_persona WHERE t.id_empresa = ? AND t.id = ?",
                (empresa, turno),
            )?
            .unwrap_or_default();
        Ok(Some(IdentidadClinica {
            identificacion,
            nacimiento,
            meses_edad,
            dias_edad,
            telefono,
            celular,
            correo,
            direccion,
            ciudad,
            urbanizacion,
            etapa,
            manzana,
            villa,
            referencia,
            cortesia,
        }))
    }

    pub fn conteos_historia(
        &mut self,
        empresa: u64,
        turno: u64,
    ) -> mysql::Result<Vec<(RegistroClinico, u64, u64)>> {
        let fecha = self.0.sql(
            "DATE_FORMAT(DATE_SUB(r.created_at, INTERVAL 5 HOUR), '%d/%m/%Y %H:%i')",
            "TO_CHAR(r.created_at - INTERVAL '5 hours', 'DD/MM/YYYY HH24:MI')",
        );
        Ok(self.0.exec::<(u64, String, String, String, u64, u64, String, u64), _>(
            format!("SELECT r.id_turno, r.tipo, {fecha}, u.name, resumen.total, r.id, r.contenido, r.id_usuario
             FROM (SELECT MAX(r.id) AS ultimo, COUNT(*) AS total FROM amb_turnos actual
             JOIN amb_turnos t ON t.id_empresa = actual.id_empresa AND t.id_paciente = actual.id_paciente
             JOIN amb_registros r ON r.id_turno = t.id
             WHERE actual.id_empresa = ? AND actual.id = ? AND NOT r.incompleto AND r.tipo <> 'receta_eliminada'
               AND (r.tipo NOT IN ('cobertura', 'respaldo_cobertura') OR t.id = actual.id)
             GROUP BY r.tipo) resumen
             JOIN amb_registros r ON r.id = resumen.ultimo JOIN users u ON u.id = r.id_usuario"),
            (empresa, turno),
        )?.into_iter().map(|(turno, tipo, fecha, autor, total, id, contenido, autor_id)| (
            RegistroClinico { id, turno, tipo, fecha, autor, autor_id, contenido: Some(contenido), adjunto: false,
                resultado: None, contenido_resultado: None, adjunto_resultado: false, procedimiento: None }, total, id,
        )).collect())
    }

    pub fn panel_ficha(&mut self, empresa: u64, turno: u64, panel: PanelFicha, pagina: u32) -> mysql::Result<PanelClinico> {
        let contenido = match panel {
            PanelFicha::Bitacora => ContenidoFicha::Bitacora(self.bitacora(empresa, turno)?),
            PanelFicha::Proximos => ContenidoFicha::Proximos(self.proximos(empresa, turno, pagina)?),
            _ => ContenidoFicha::Registros(self.indice_historia(empresa, turno, &panel, pagina)?),
        };
        Ok(PanelClinico { panel, contenido, pagina })
    }

    pub fn antecedentes(&mut self, empresa: u64, turno: u64) -> mysql::Result<Vec<(u64, String, String)>> {
        self.0.exec(
            "SELECT r.id, r.categoria_antecedente, r.contenido FROM amb_registros r WHERE r.id IN (
                SELECT MAX(historia.id) FROM amb_turnos actual
                JOIN amb_turnos t ON t.id_empresa = actual.id_empresa AND t.id_paciente = actual.id_paciente
                JOIN amb_registros historia ON historia.id_turno = t.id
                WHERE actual.id_empresa = ? AND actual.id = ? AND NOT historia.incompleto
                  AND historia.categoria_antecedente IS NOT NULL GROUP BY historia.categoria_antecedente
             )",
            (empresa, turno),
        )
    }

    pub fn alergias(&mut self, empresa: u64, turno: u64) -> mysql::Result<Vec<(String, String)>> {
        self.0.exec(
            "SELECT r.tipo,r.contenido FROM amb_turnos actual
            JOIN amb_turnos t ON t.id_empresa=actual.id_empresa AND t.id_paciente=actual.id_paciente
            JOIN amb_registros r ON r.id_turno=t.id
            WHERE actual.id_empresa=? AND actual.id=? AND NOT r.incompleto
              AND (r.tipo='alergias' OR r.categoria_antecedente='alergicos')
            ORDER BY r.id DESC",
            (empresa, turno),
        )
    }

    pub fn proximos(&mut self, empresa: u64, turno_id: u64, pagina: u32) -> mysql::Result<Vec<Turno>> {
        let columnas = columnas_turno(self.0);
        let ahora = self.0.sql("UTC_TIMESTAMP() - INTERVAL 5 HOUR", "CURRENT_TIMESTAMP AT TIME ZONE 'America/Guayaquil'");
        Ok(self.0.exec::<FilaTurno, _>(format!("{columnas}
            AND t.id_paciente = (SELECT id_paciente FROM amb_turnos WHERE id_empresa = ? AND id = ?)
            AND t.id <> ? AND t.inicio >= {ahora} AND t.estado IN ('agendado', 'confirmado', 'espera')
            ORDER BY t.inicio, t.id LIMIT 16 OFFSET ?"),
            (empresa, empresa, turno_id, turno_id, u64::from(pagina - 1) * 15),
        )?.into_iter().map(turno).collect())
    }

    pub fn indice_historia(
        &mut self,
        empresa: u64,
        turno: u64,
        panel: &PanelFicha,
        pagina: u32,
    ) -> mysql::Result<Vec<RegistroClinico>> {
        let fecha = self.0.sql(
            "DATE_FORMAT(DATE_SUB(r.created_at, INTERVAL 5 HOUR), '%d/%m/%Y %H:%i')",
            "TO_CHAR(r.created_at - INTERVAL '5 hours', 'DD/MM/YYYY HH24:MI')",
        );
        let mut sql = format!("SELECT r.id, t.id, r.tipo, {fecha}, u.name, r.contenido,
             EXISTS (SELECT 1 FROM amb_adjuntos a WHERE a.id_registro = r.id),
             resultado.id, r.id_usuario, resultado.contenido,
             EXISTS (SELECT 1 FROM amb_adjuntos a WHERE a.id_registro = resultado.id), procedimiento.contenido
             FROM amb_turnos actual
             JOIN amb_turnos t ON t.id_empresa = actual.id_empresa AND t.id_paciente = actual.id_paciente
             JOIN amb_registros r ON r.id_turno = t.id
             JOIN users u ON u.id = r.id_usuario
             LEFT JOIN amb_registros resultado ON resultado.id_orden = r.id AND resultado.id_turno = t.id
                AND NOT resultado.incompleto AND (r.tipo <> 'orden_lab' OR resultado.tipo = 'resultado_lab')
             LEFT JOIN amb_registros procedimiento ON procedimiento.id = r.id_procedimiento AND procedimiento.id_turno = t.id
             WHERE actual.id_empresa = ? AND actual.id = ? AND NOT r.incompleto AND r.tipo <> 'receta_eliminada'");
        let mut valores = vec![Value::from(empresa), Value::from(turno)];
        match panel {
            PanelFicha::Resumen => sql.push_str(" AND t.id = actual.id"),
            PanelFicha::Seccion(seccion) => {
                if seccion.clave == "cobertura" {
                    sql.push_str(" AND t.id = actual.id");
                }
                sql.push_str(" AND r.tipo IN (");
                sql.push_str(&vec!["?"; seccion.tipos.len()].join(","));
                sql.push(')');
                valores.extend(seccion.tipos.iter().map(|&tipo| Value::from(tipo)));
            }
            PanelFicha::Historia => {}
            PanelFicha::Bitacora | PanelFicha::Proximos => return Ok(Vec::new()),
        }
        if panel.clave() == "recetas" {
            sql.push_str(" ORDER BY CASE WHEN t.id = actual.id THEN 0 ELSE 1 END, r.id DESC LIMIT 16 OFFSET ?");
        } else {
            sql.push_str(" ORDER BY r.id DESC LIMIT 16 OFFSET ?");
        }
        valores.push(Value::from(u64::from(pagina - 1) * 15));
        Ok(self
            .0
            .exec::<(u64, u64, String, String, String, String, bool, Option<u64>, u64, Option<String>, bool, Option<String>), _>(sql, Params::Positional(valores))?
            .into_iter()
            .map(|(id, turno, tipo, fecha, autor, contenido, adjunto, resultado, autor_id, contenido_resultado, adjunto_resultado, procedimiento)| RegistroClinico {
                id,
                turno,
                tipo,
                fecha,
                autor,
                autor_id,
                contenido: Some(contenido),
                adjunto,
                resultado,
                contenido_resultado,
                adjunto_resultado,
                procedimiento,
            })
            .collect())
    }

    pub fn bitacora(
        &mut self,
        empresa: u64,
        id: u64,
    ) -> mysql::Result<Vec<(String, String, String)>> {
        let fecha = self.0.sql(
            "DATE_FORMAT(b.created_at, '%d/%m/%Y %H:%i')",
            "TO_CHAR(b.created_at, 'DD/MM/YYYY HH24:MI')",
        );
        self.0.exec(
            format!(
                "SELECT {fecha}, u.name, b.estado
             FROM amb_transiciones b JOIN amb_turnos t ON t.id = b.id_turno
             JOIN users u ON u.id = b.id_usuario
             WHERE t.id_empresa = ? AND t.id = ? ORDER BY b.id DESC LIMIT 100"
            ),
            (empresa, id),
        )
    }

    pub fn recursos(
        &mut self,
        empresa: u64,
        usuario: u64,
        tipo: &str,
        personal: bool,
        pagina: u32,
    ) -> mysql::Result<Vec<RecursoClinico>> {
        let filas: Vec<(u64, String, String, u64)> = self.0.exec(
            "SELECT id, nombre, detalle, revision FROM amb_recursos_clinicos
             WHERE id_empresa = ? AND tipo = ? AND (NOT ? OR id_usuario = ?)
             ORDER BY nombre, id LIMIT 21 OFFSET ?",
            (empresa, tipo, personal, usuario, u64::from(pagina - 1) * 20),
        )?;
        Ok(filas
            .into_iter()
            .map(|(id, nombre, detalle, revision)| RecursoClinico {
                id,
                nombre,
                detalle,
                revision,
            })
            .collect())
    }

    pub fn guardar_recurso(
        &mut self,
        empresa: u64,
        usuario: u64,
        tipo: &str,
        personal: bool,
        edicion: Option<(u64, u64)>,
        nombre: &str,
        detalle: &str,
    ) -> mysql::Result<Result<(), RechazoTurno>> {
        let Some((id, revision)) = edicion else {
            self.0.exec_drop("INSERT INTO amb_recursos_clinicos (id_empresa, id_usuario, tipo, nombre, detalle, created_at, updated_at)
                VALUES (?, ?, ?, ?, ?, NOW(), NOW())", (empresa, usuario, tipo, nombre, detalle))?;
            return Ok(Ok(()));
        };
        self.transaccion(|tx| {
            let actual: Option<u64> = tx.exec_first(
                "SELECT revision FROM amb_recursos_clinicos WHERE id_empresa = ? AND tipo = ? AND id = ? AND (NOT ? OR id_usuario = ?) FOR UPDATE",
                (empresa, tipo, id, personal, usuario),
            )?;
            let Some(actual) = actual else {
                return Ok(Err(RechazoTurno::NoEncontrado));
            };
            if actual != revision {
                return Ok(Err(RechazoTurno::RevisionObsoleta));
            }
            tx.exec_drop(
                "UPDATE amb_recursos_clinicos SET nombre = ?, detalle = ?, revision = revision + 1, updated_at = NOW()
                 WHERE id_empresa = ? AND id = ?",
                (nombre, detalle, empresa, id),
            )?;
            Ok(Ok(()))
        })
    }
}

impl Repositorio for DatosClinicos<'_> {
    type Error = mysql::Error;

    fn agenda(
        &mut self,
        empresa: u64,
        hoy: &str,
        vista: VistaAgenda,
        ficha: bool,
        pagina: u32,
    ) -> mysql::Result<Agenda> {
        let laboratorio = matches!(vista, VistaAgenda::Laboratorio);
        let semana = matches!(vista, VistaAgenda::Semana);
        let filtros = match vista {
            VistaAgenda::Busqueda(filtros) => filtros,
            _ => {
                let hasta = if semana {
                    self.0.exec_first(
                        self.0.sql(
                            "SELECT DATE_FORMAT(DATE_ADD(?, INTERVAL 6 DAY), '%Y-%m-%d')",
                            "SELECT TO_CHAR(CAST(? AS DATE) + 6, 'YYYY-MM-DD')",
                        ),
                        (hoy,),
                    )?
                } else {
                    None
                }
                .unwrap_or_else(|| hoy.to_owned());
                FiltrosAgenda {
                    desde: hoy.to_owned(),
                    hasta,
                    ..Default::default()
                }
            }
        };
        let mut sql = columnas_turno(self.0);
        let mut valores = vec![Value::from(empresa)];
        if laboratorio {
            sql.push_str(&format!(
                " AND EXISTS (SELECT 1 {LABORATORIO_PENDIENTE} AND orden.id_turno = t.id)"
            ));
        } else {
            sql.push_str(self.0.sql(
                " AND t.inicio >= ? AND t.inicio < DATE_ADD(?, INTERVAL 1 DAY)",
                " AND t.inicio >= CAST(? AS DATE) AND t.inicio < CAST(? AS DATE) + 1",
            ));
            valores.extend([Value::from(&filtros.desde), Value::from(&filtros.hasta)]);
        }
        for (condicion, valor) in [
            (" AND t.tipo = ?", filtros.tipo.as_ref().map(Value::from)),
            (
                " AND t.estado = ?",
                filtros.estado.as_ref().map(Value::from),
            ),
            (
                " AND t.id_profesional = ?",
                filtros.profesional.map(Value::from),
            ),
            (
                " AND t.especialidad = ?",
                filtros.especialidad.as_ref().map(Value::from),
            ),
            (
                " AND t.seguro = ?",
                filtros.seguro.as_ref().map(Value::from),
            ),
            (
                " AND p.identificacion = ?",
                filtros.identificacion.as_ref().map(Value::from),
            ),
            (
                self.0.sql(" AND p.nombre LIKE ?", " AND p.nombre ILIKE ?"),
                filtros
                    .nombres
                    .as_ref()
                    .map(|valor| Value::from(format!("%{valor}%"))),
            ),
            (
                self.0
                    .sql(" AND p.apellido LIKE ?", " AND p.apellido ILIKE ?"),
                filtros
                    .apellidos
                    .as_ref()
                    .map(|valor| Value::from(format!("%{valor}%"))),
            ),
        ] {
            if let Some(valor) = valor {
                sql.push_str(condicion);
                valores.push(valor);
            }
        }
        for termino in filtros.paciente.as_deref().unwrap_or("").split_whitespace() {
            let patron = termino
                .replace('!', "!!")
                .replace('%', "!%")
                .replace('_', "!_");
            let patron = Value::from(format!("%{patron}%"));
            sql.push_str(
                " AND (LOWER(p.nombre) LIKE LOWER(?) ESCAPE '!'
                    OR LOWER(p.apellido) LIKE LOWER(?) ESCAPE '!')",
            );
            valores.extend([patron.clone(), patron]);
        }
        sql.push_str(" ORDER BY t.inicio, t.id LIMIT 21 OFFSET ?");
        valores.push(Value::from(u64::from(pagina - 1) * 20));
        let turnos = self
            .0
            .exec::<FilaTurno, _>(sql, Params::Positional(valores))?
            .into_iter()
            .map(turno)
            .collect();
        let conteos = self.0.exec(
            self.0.sql(
                "SELECT estado, COUNT(*) FROM amb_turnos
             WHERE id_empresa = ? AND inicio >= ? AND inicio < DATE_ADD(?, INTERVAL 1 DAY)
             GROUP BY estado",
                "SELECT estado, COUNT(*) FROM amb_turnos
             WHERE id_empresa = ? AND inicio >= CAST(? AS DATE) AND inicio < CAST(? AS DATE) + 1
             GROUP BY estado",
            ),
            (empresa, hoy, hoy),
        )?;
        let pendientes = if ficha {
            self.0.exec_first(
                "SELECT COUNT(*) FROM amb_turnos t JOIN amb_registros r ON r.id_turno = t.id
                 LEFT JOIN amb_registros resultado ON resultado.id_orden = r.id
                 WHERE t.id_empresa = ? AND r.tipo = 'orden_lab' AND resultado.id IS NULL",
                (empresa,),
            )?
        } else {
            None
        };
        let profesional_elegido = if let Some(id) = filtros.profesional {
            self.0.exec_first(
                "SELECT name FROM users WHERE id_empresa = ? AND id = ?",
                (empresa, id),
            )?
        } else {
            None
        };
        Ok(Agenda {
            filtros,
            turnos,
            conteos,
            pendientes,
            profesional_elegido,
            dia_semana: self
                .0
                .exec_first::<u64, _>(
                    self.0.sql(
                        "SELECT WEEKDAY(?)",
                        "SELECT CAST(EXTRACT(ISODOW FROM CAST(? AS DATE)) AS INTEGER) - 1",
                    ),
                    (hoy,),
                )?
                .and_then(|dia| usize::try_from(dia).ok())
                .unwrap_or(0),
        })
    }

    fn indicadores(&mut self, empresa: u64) -> mysql::Result<Vec<(String, u64)>> {
        self.0.exec(
            "SELECT CASE WHEN e.id IS NOT NULL THEN 'ocupada' ELSE c.estado END AS situacion, COUNT(*)
             FROM hosp_camas c
             LEFT JOIN hosp_estancias e ON e.id_cama = c.id AND e.id_empresa = c.id_empresa AND e.egreso_at IS NULL
             WHERE c.id_empresa = ? GROUP BY situacion",
            (empresa,),
        )
    }

    fn censo(&mut self, empresa: u64, unidad: Unidad, filtro: &listado::Filtros<'_>, egresadas: bool, pagina: u32) -> mysql::Result<Vec<Estancia>> {
        let fecha = self.0.sql(
            "DATE_FORMAT(e.ingreso_at, '%d/%m/%Y %H:%i')",
            "TO_CHAR(e.ingreso_at, 'DD/MM/YYYY HH24:MI')",
        );
        let filiacion = super::filiacion::faltantes_sql();
        let mut sql = format!("SELECT e.id, TRIM(CONCAT_WS(' ', p.nombre, p.apellido)), {fecha}, c.codigo, {filiacion}
             FROM hosp_estancias e
             JOIN personas p ON p.id = e.id_persona
             LEFT JOIN hosp_camas c ON c.id = e.id_cama AND c.id_empresa = e.id_empresa
             WHERE e.id_empresa = ? AND e.unidad = ? AND (e.egreso_at IS NOT NULL)=?");
        let mut params = vec![empresa.into(), unidad.clave().into(), egresadas.into()];
        filtro.aplicar(&mut sql, &mut params, listado::PACIENTE, Some("e.ingreso_at"));
        sql.push_str(" ORDER BY e.ingreso_at DESC,e.id DESC LIMIT 21 OFFSET ?");
        params.push((u64::from(pagina - 1) * 20).into());
        let filas: Vec<(u64, String, String, Option<String>, u8)> = self.0.exec(sql, Params::Positional(params))?;
        Ok(filas
            .into_iter()
            .map(|(id, paciente, ingreso, cama, filiacion)| Estancia {
                id,
                paciente,
                ingreso,
                cama,
                filiacion,
            })
            .collect())
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use mysql::{Conn, prelude::Queryable};

    #[test]
    #[ignore = "requiere una instancia MariaDB aislada y AITROL_PRUEBA_MYSQL"]
    fn registra_turno_busca_sin_cruzar_empresas_y_conserva_bitacora() {
        let configuracion =
            serde_json::from_str(&std::env::var("AITROL_PRUEBA_MYSQL").unwrap()).unwrap();
        let mut db =
            Conn::new(crate::preferencias_mysql::opciones(&configuracion).unwrap()).unwrap();
        for sql in [
            "CREATE TEMPORARY TABLE users (id BIGINT UNSIGNED, name VARCHAR(100), id_empresa BIGINT UNSIGNED, id_especialidad_ambulatoria BIGINT UNSIGNED)",
            "CREATE TEMPORARY TABLE personas (id BIGINT UNSIGNED NOT NULL AUTO_INCREMENT PRIMARY KEY,
                id_tipo_identificacion INT, identificacion VARCHAR(30), nombre VARCHAR(255), apellido VARCHAR(100),
                id_usuario_creacion BIGINT, created_at DATETIME, updated_at DATETIME,
                UNIQUE (id_tipo_identificacion, identificacion)) ENGINE=InnoDB",
            "CREATE TEMPORARY TABLE amb_pacientes (id BIGINT UNSIGNED NOT NULL AUTO_INCREMENT PRIMARY KEY,
                id_empresa BIGINT UNSIGNED, id_persona BIGINT UNSIGNED, created_at DATETIME, updated_at DATETIME,
                UNIQUE (id_empresa, id_persona)) ENGINE=InnoDB",
            "CREATE TEMPORARY TABLE amb_turnos (id BIGINT UNSIGNED NOT NULL AUTO_INCREMENT PRIMARY KEY,
                id_empresa BIGINT UNSIGNED, id_creador BIGINT UNSIGNED, id_paciente BIGINT UNSIGNED,
                id_profesional BIGINT UNSIGNED, inicio DATETIME, fin DATETIME,
                tipo VARCHAR(20), estado VARCHAR(20), consultorio VARCHAR(80), especialidad VARCHAR(100),
                seguro VARCHAR(100), revision INT DEFAULT 1, cortesia BOOL DEFAULT 0, clave_reserva CHAR(36), huella_reserva CHAR(64),
                created_at DATETIME, updated_at DATETIME) ENGINE=InnoDB",
            "CREATE TEMPORARY TABLE amb_transiciones (id BIGINT UNSIGNED NOT NULL AUTO_INCREMENT PRIMARY KEY,
                id_turno BIGINT UNSIGNED, id_usuario BIGINT UNSIGNED, estado VARCHAR(20), created_at DATETIME) ENGINE=InnoDB",
            "CREATE TEMPORARY TABLE amb_recursos_agenda (id_empresa BIGINT UNSIGNED, recurso VARCHAR(74),
                PRIMARY KEY(id_empresa, recurso)) ENGINE=InnoDB",
            "CREATE TEMPORARY TABLE amb_catalogos_agenda (id BIGINT UNSIGNED, id_empresa BIGINT UNSIGNED, campo VARCHAR(30), nombre VARCHAR(100), clave_nombre CHAR(64))",
            "CREATE TEMPORARY TABLE amb_registros (id BIGINT UNSIGNED AUTO_INCREMENT PRIMARY KEY,
                id_turno BIGINT UNSIGNED, id_usuario BIGINT UNSIGNED, id_orden BIGINT UNSIGNED,
                tipo VARCHAR(30), clave CHAR(36), contenido TEXT, revision_nota INT, incompleto BOOL DEFAULT 0,
                id_procedimiento BIGINT UNSIGNED, categoria_antecedente VARCHAR(36), created_at DATETIME,
                UNIQUE(id_turno, id_usuario, clave))",
            "CREATE TEMPORARY TABLE amb_adjuntos (id_registro BIGINT UNSIGNED PRIMARY KEY, huella CHAR(64))",
            "CREATE TEMPORARY TABLE amb_recursos_clinicos (id BIGINT UNSIGNED AUTO_INCREMENT PRIMARY KEY,
             id_empresa BIGINT UNSIGNED, id_usuario BIGINT UNSIGNED, tipo VARCHAR(24), nombre VARCHAR(160),
             detalle TEXT, revision INT DEFAULT 1, created_at DATETIME, updated_at DATETIME) ENGINE=InnoDB",
            "INSERT INTO users VALUES (7, 'Profesional de prueba', 11, 2)",
            "INSERT INTO amb_catalogos_agenda VALUES (1, 11, 'consultorio', 'Sala A', SHA2('sala a', 256))",
            "INSERT INTO amb_catalogos_agenda VALUES (2, 11, 'especialidad', 'Cardiología', SHA2('cardiología', 256))",
        ] {
            db.query_drop(sql).unwrap();
        }
        let reserva = || Reserva {
            tipo_documento: 1,
            documento: "0123456789".into(),
            nombres: Some("Paciente de prueba".into()),
            apellidos: Some("Vera".into()),
            profesional: 7,
            inicio: "2026-12-03 09:00:00".into(),
            minutos: 30,
            tipo: "consulta".into(),
            consultorio: Some("Sala A".into()),
            especialidad: None,
            seguro: None,
            filiacion: Vec::new(),
            editar_persona: false,
            cortesia: false,
            clave_reserva: None,
        };
        let mut conexion = Conexion::Maria(db);
        let mut repo = DatosClinicos(&mut conexion);
        let Ok(id) = repo.agendar(11, 7, reserva()).unwrap() else {
            panic!("no registró el turno");
        };
        assert_eq!(repo.ficha(11, id).unwrap().unwrap().especialidad, "Cardiología");
        assert!(matches!(
            repo.agendar(11, 7, reserva()).unwrap(),
            Err(RechazoTurno::Cruce)
        ));
        assert!(repo.ficha(12, id).unwrap().is_none());
        let nuevo_horario = || Horario {
            profesional: 7,
            inicio: "2026-12-03 11:00:00".into(),
            minutos: 45,
            consultorio: Some("Sala A".into()),
        };
        let mut otro_turno = reserva();
        otro_turno.inicio = "2026-12-03 10:00:00".into();
        let ocupa = repo.agendar(11, 7, otro_turno).unwrap().ok().unwrap();
        let cruce = Horario {
            inicio: "2026-12-03 10:15:00".into(),
            ..nuevo_horario()
        };
        assert!(matches!(
            repo.reprogramar(11, 7, id, 1, cruce).unwrap(),
            Err(RechazoTurno::Cruce)
        ));
        assert!(matches!(
            repo.reprogramar(12, 7, id, 1, nuevo_horario()).unwrap(),
            Err(RechazoTurno::NoEncontrado)
        ));
        assert!(
            repo.reprogramar(11, 7, id, 1, nuevo_horario())
                .unwrap()
                .is_ok()
        );
        let reprogramado = repo.ficha(11, id).unwrap().unwrap();
        assert_eq!(reprogramado.inicio, "2026-12-03T11:00");
        assert_eq!(reprogramado.fin, "11:45");
        assert_eq!(reprogramado.revision, 2);
        assert_eq!(
            repo.ficha(11, ocupa).unwrap().unwrap().inicio,
            "2026-12-03T10:00"
        );
        assert!(matches!(
            repo.reprogramar(11, 7, id, 1, nuevo_horario()).unwrap(),
            Err(RechazoTurno::RevisionObsoleta)
        ));
        assert!(matches!(
            repo.recepcion(12, 7, id, "espera").unwrap(),
            Err(RechazoTurno::NoEncontrado)
        ));
        assert!(repo.recepcion(11, 7, id, "espera").unwrap().is_ok());
        assert!(repo.recepcion(11, 7, id, "espera").unwrap().is_ok());
        use crate::modulos::clinica::{cifrado::CifradoClinico, consulta, registro};
        use serde_json::json;
        let cifrado = CifradoClinico::nuevo("0123456789abcdef0123456789abcdef", "").unwrap();
        let triaje = || registro::Solicitud::leer(json!({
            "tipo_registro": "triaje", "clave": "fb418ac8-73a5-43c7-81ce-5d5ce47a65d3",
            "amb_temperatura": "36.5"
        })).unwrap();
        assert!(matches!(
            registro::guardar(repo.0, &cifrado, 11, id, 8, false, false, triaje()),
            Err(consulta::Error::Responsable)
        ));
        assert!(matches!(
            registro::guardar(repo.0, &cifrado, 12, id, 8, false, true, triaje()),
            Err(consulta::Error::NoEncontrado)
        ));
        assert!(registro::guardar(repo.0, &cifrado, 11, id, 8, false, true, triaje()).is_ok());
        assert!(registro::guardar(repo.0, &cifrado, 11, id, 8, false, true, triaje()).is_ok());
        assert_eq!(repo.bitacora(11, id).unwrap().len(), 3);
        let filtros = FiltrosAgenda {
            desde: "2026-12-03".into(),
            hasta: "2026-12-03".into(),
            identificacion: Some("0123456789".into()),
            paciente: Some("VERA   paciente".into()),
            estado: Some("espera".into()),
            ..Default::default()
        };
        assert_eq!(
            repo.agenda(
                11,
                "2026-12-03",
                VistaAgenda::Busqueda(filtros.clone()),
                false,
                1
            )
            .unwrap()
            .turnos
            .len(),
            1
        );
        let literal = FiltrosAgenda {
            paciente: Some("paciente %".into()),
            ..filtros.clone()
        };
        assert!(
            repo.agenda(11, "2026-12-03", VistaAgenda::Busqueda(literal), false, 1)
                .unwrap()
                .turnos
                .is_empty()
        );
        assert!(
            repo.agenda(12, "2026-12-03", VistaAgenda::Busqueda(filtros), false, 1)
                .unwrap()
                .turnos
                .is_empty()
        );
        assert!(matches!(
            repo.atencion(11, 8, id, "atencion", false).unwrap(),
            Err(RechazoTurno::ProfesionalNoAutorizado)
        ));
        assert!(repo.atencion(11, 7, id, "atencion", false).unwrap().is_ok());
        assert!(matches!(
            repo.atencion(11, 7, id, "atendido", false).unwrap(),
            Err(RechazoTurno::RegistroClinicoIncompleto)
        ));
        let evolucion = |clave, revision, detalle| consulta::Solicitud::leer(json!({
            "tipo_registro": "evolucion", "clave": clave, "revision": revision,
            "amb_titulo": "Seguimiento", "amb_detalle": detalle
        })).unwrap();
        let anterior = "b33765b4-3245-44a4-bc9c-78fe671570e4";
        let posterior = "65a3143b-55a7-46a4-8654-4312112a9c1d";
        assert!(matches!(consulta::guardar(repo.0, &cifrado, 11, id, 7, false, evolucion(anterior, 0, "ORIGINAL")), Ok((1, false))));
        repo.0.exec_drop("INSERT INTO amb_registros (id_turno, tipo, incompleto) VALUES (?, 'consulta', 0)", (id,)).unwrap();
        assert!(repo.atencion(11, 7, id, "atendido", false).unwrap().is_ok());
        assert!(matches!(consulta::guardar(repo.0, &cifrado, 11, id, 7, false, evolucion(anterior, 1, "CAMBIO")),
            Err(consulta::Error::Campo("revision_nota", _))));
        assert!(matches!(consulta::guardar(repo.0, &cifrado, 11, id, 7, false, evolucion(posterior, 0, "SEGUIMIENTO")), Ok((1, false))));
        assert!(matches!(consulta::guardar(repo.0, &cifrado, 11, id, 7, false, evolucion(posterior, 0, "SEGUIMIENTO")), Ok((1, false))));
        let contenidos = repo.0.exec::<String, _>(
            "SELECT contenido FROM amb_registros WHERE id_turno = ? AND tipo = 'evolucion' ORDER BY id", (id,),
        ).unwrap();
        assert_eq!(contenidos.len(), 2);
        assert_eq!(cifrado.abrir(&contenidos[0]).unwrap()["amb_detalle"], "ORIGINAL");
        assert_eq!(cifrado.abrir(&contenidos[1]).unwrap()["amb_detalle"], "SEGUIMIENTO");
        assert_eq!(repo.bitacora(11, id).unwrap().len(), 5);
        let contenido_lab = cifrado.sellar([("amb_titulo", &json!("Examen sintético"))].into_iter()).unwrap();
        let insertar = "INSERT INTO amb_registros (id_turno, id_usuario, tipo, contenido, created_at) VALUES (?, 7, ?, ?, UTC_TIMESTAMP())";
        repo.0.exec_drop(insertar, (id, "orden_lab", &contenido_lab)).unwrap();
        let orden: u64 = repo.0.exec_first("SELECT id FROM amb_registros WHERE id_turno = ? AND tipo = 'orden_lab'", (id,)).unwrap().unwrap();
        repo.0.exec_drop("INSERT INTO amb_registros (id_turno, id_usuario, tipo, contenido, id_orden, created_at)
            VALUES (?, 7, 'resultado_lab', ?, ?, UTC_TIMESTAMP())", (id, &contenido_lab, orden)).unwrap();
        repo.0.exec_drop(insertar, (id, "receta", &contenido_lab)).unwrap();
        repo.0.exec_drop(insertar, (ocupa, "receta", &contenido_lab)).unwrap();
        let lab = PanelFicha::desde("laboratorio").unwrap();
        let registros = repo.indice_historia(11, id, &lab, 1).unwrap();
        let solicitud = registros.iter().find(|registro| registro.id == orden).unwrap();
        assert!(solicitud.resultado.is_some() && solicitud.contenido_resultado.is_some());
        assert!(repo.indice_historia(12, id, &lab, 1).unwrap().is_empty());
        let recetas = PanelFicha::desde("recetas").unwrap();
        let registros = repo.indice_historia(11, id, &recetas, 1).unwrap();
        assert_eq!(registros.iter().map(|registro| registro.turno).collect::<Vec<_>>(), vec![id, ocupa]);
        assert!(
            repo.guardar_recurso(11, 7, "horarios", true, None, "Lunes", "09:00-17:00")
                .unwrap()
                .is_ok()
        );
        let propios = repo.recursos(11, 7, "horarios", true, 1).unwrap();
        assert_eq!(propios.len(), 1);
        assert!(
            repo.recursos(11, 8, "horarios", true, 1)
                .unwrap()
                .is_empty()
        );
        let edicion = Some((propios[0].id, propios[0].revision));
        assert!(matches!(
            repo.guardar_recurso(12, 7, "horarios", true, edicion, "Lunes", "10:00-17:00")
                .unwrap(),
            Err(RechazoTurno::NoEncontrado)
        ));
        assert!(
            repo.guardar_recurso(11, 7, "horarios", true, edicion, "Lunes", "10:00-17:00")
                .unwrap()
                .is_ok()
        );
        assert!(matches!(
            repo.guardar_recurso(11, 7, "horarios", true, edicion, "Lunes", "11:00-17:00")
                .unwrap(),
            Err(RechazoTurno::RevisionObsoleta)
        ));
    }
}
