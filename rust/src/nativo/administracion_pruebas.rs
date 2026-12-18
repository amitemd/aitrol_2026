use super::*;
use crate::modulos::empresas::insertar_id;
use std::io::{Read, Write};

#[tokio::test]
#[ignore = "requiere el perfil local PostgreSQL descartable aitrol_pruebas ya migrado"]
async fn panel_y_tributario_en_postgresql() {
    let perfil = std::env::var_os("AITROL_PRUEBA_PERFIL_POSTGRES").unwrap();
    let valores: HashMap<_, _> = dotenvy::from_path_iter(&perfil)
        .unwrap()
        .map(Result::unwrap)
        .collect();
    assert_eq!(valores["DB_HOST"], "127.0.0.1");
    assert_eq!(valores["DB_DATABASE"], "aitrol_pruebas");
    let base = configurar_base(&valores).unwrap();
    let mut estado = pruebas::estado_prueba();
    estado.base = base.clone();
    estado.archivos_privados = Path::new(&perfil)
        .parent()
        .unwrap()
        .join("adjuntos-admin-pruebas");
    let mut db = Conexion::abrir(base.clone()).unwrap();
    let (usuario, otro, lector, segunda) = crate::modulos::rrhh::pruebas::datos(&mut db);
    let empresa: u64 = db
        .exec_first("SELECT id_empresa FROM users WHERE id=?", (usuario,))
        .unwrap()
        .unwrap();
    let sucursal: u64 = db
        .exec_first(
            "SELECT id FROM erp_sucursales WHERE id_empresa=? AND codigo='PRINCIPAL'",
            (empresa,),
        )
        .unwrap()
        .unwrap();
    let (_, anio) = infraestructura::fecha(&mut db).unwrap();
    let fecha = format!("{anio}-01-01");
    let producto=insertar_id(&mut db,"INSERT INTO inv_productos(id_empresa,codigo,nombre,unidad,tipo_producto,activo) VALUES(?,'P','Producto panel','unidad','producto',TRUE)",(empresa,)).unwrap();
    for (n, local, tipo, estado, base, iva) in [
        ("VENTA", sucursal, "documentos", None, 10000, 1500),
        ("OTRA", segunda, "documentos", None, 20000, 3000),
        (
            "OC",
            sucursal,
            "ordenes-compra",
            Some("aprobada"),
            10000,
            1500,
        ),
        (
            "PEND",
            sucursal,
            "ordenes-compra",
            Some("pendiente"),
            20000,
            3000,
        ),
    ] {
        let modulo = if tipo == "documentos" {
            "ventas"
        } else {
            "compras"
        };
        let id=insertar_id(&mut db,"INSERT INTO com_documentos(id_empresa,id_sucursal,modulo,tipo,numero,tercero,fecha,subtotal,impuesto,total,estado_aprobacion)
            VALUES (?,?,?,?,?,'Empresa sintética',?,?,?,?,?)",(empresa,local,modulo,tipo,n,&fecha,base,iva,base+iva,estado)).unwrap();
        db.exec_drop("INSERT INTO com_lineas(id_empresa,id_documento,id_producto,descripcion,cantidad,precio,tasa,subtotal,impuesto,total)
            VALUES(?,?,?,'Producto panel',1000,1000000,1500,?,?,?)",(empresa,id,producto,base,iva,base+iva)).unwrap();
    }
    let caja=insertar_id(&mut db,"INSERT INTO cb_cuentas(id_empresa,id_sucursal,codigo,nombre,moneda,tipo) VALUES(?,?,'C','Caja prueba','USD','caja')",(empresa,sucursal)).unwrap();
    db.exec_drop("INSERT INTO cb_cierres(id_empresa,id_cuenta,saldo_apertura,created_at) VALUES(?,?,0,CURRENT_TIMESTAMP)",(empresa,caja)).unwrap();
    let cookie = |id| {
        emitir_sesion(&estado, &HeaderMap::new(), id, false).headers()[header::SET_COOKIE]
            .to_str()
            .unwrap()
            .split(';')
            .next()
            .unwrap()
            .to_string()
    };
    let (propia, ajena, limitada) = (cookie(usuario), cookie(otro), cookie(lector));
    let servidor = Router::new()
        .route("/", get(pagina))
        .route(
            "/configuraciones/contexto-operativo",
            post(panel::http::contexto),
        )
        .merge(crate::modulos::tributario::rutas())
        .merge(crate::modulos::clientes::http::rutas())
        .merge(crate::modulos::proveedores::rutas())
        .merge(crate::modulos::comercial::http::rutas())
        .merge(crate::modulos::activos_fijos::rutas())
        .merge(crate::modulos::rrhh::rutas())
        .merge(crate::modulos::contabilidad::rutas())
        .merge(crate::modulos::inventarios::rutas())
        .merge(crate::modulos::clinica::http::rutas(None))
        .merge(configuracion::http::rutas())
        .merge(configuracion::importaciones::rutas())
        .layer(DefaultBodyLimit::max(4096))
        .with_state(estado);
    let socket = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let direccion = socket.local_addr().unwrap();
    let servidor = tokio::spawn(async move { axum::serve(socket, servidor).await.unwrap() });
    tokio::task::spawn_blocking(move || {
        let mut db=Conexion::abrir(base).unwrap();
        let pedir=|metodo:&str,ruta:&str,cookie:&str,cuerpo:&str,codigo:u16|{
            let mut tcp=std::net::TcpStream::connect(direccion).unwrap();
            tcp.set_read_timeout(Some(Duration::from_secs(20))).unwrap();
            let (tipo,acepta)=if cuerpo.starts_with('{'){("application/json","application/json")}else{("application/x-www-form-urlencoded","text/html")};
            write!(tcp,"{metodo} {ruta} HTTP/1.1\r\nHost: 127.0.0.1:8083\r\nOrigin: http://127.0.0.1:8083\r\nCookie: {cookie}\r\nAccept: {acepta}\r\nContent-Type: {tipo}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{cuerpo}",cuerpo.len()).unwrap();
            let mut respuesta=Vec::new();tcp.read_to_end(&mut respuesta).unwrap();
            let respuesta=String::from_utf8_lossy(&respuesta).into_owned();
            if codigo!=0 {assert!(respuesta.starts_with(&format!("HTTP/1.1 {codigo} ")),"{metodo} {ruta}, esperado {codigo}: {respuesta:.500}");}
            respuesta
        };
        pedir("POST","/configuraciones/contexto-operativo",&propia,&format!("id_sucursal={sucursal}"),302);
        let catalogo:serde_json::Value=serde_json::from_str(include_str!("../modulos/configuracion/catalogos-acceso.json")).unwrap();
        let mut fallos=Vec::new();
        let mut restringidas=Vec::new();
        let mut exitos=0;
        for clave in catalogo["destinos"].as_object().unwrap().keys() {
            // Documentación se monta en main.rs, fuera del router administrativo.
            if clave=="swagger.index"{continue;}
            let url=panel::ruta_nativa(clave).unwrap();
            let pagina=pedir("GET",url,&propia,"",0);
            match pagina.split_whitespace().nth(1).unwrap(){
                "200"=>exitos+=1,
                "302"|"303"|"403" if matches!(clave.as_str(),"configuracion.mantenimiento.index"|"configuracion.ubicaciones.index"|"disenador-formularios.index"|"formularios-dinamicos.index") => restringidas.push(clave),
                codigo=>fallos.push(format!("{url} ({codigo})"))
            }
        }
        eprintln!("Menú: {exitos} respuestas 200, accesos restringidos o redirigidos {restringidas:?}, fallos {fallos:?}");
        // El segundo administrador pertenece exclusivamente a la otra empresa de la prueba.
        db.exec_drop("UPDATE users SET is_admin_global=TRUE WHERE id=? AND id_empresa<>?",(otro,empresa)).unwrap();
        for clave in &restringidas {
            pedir("GET",panel::ruta_nativa(clave).unwrap(),&ajena,"",200);
        }
        db.exec_drop("UPDATE users SET is_admin_global=FALSE WHERE id=? AND id_empresa<>?",(otro,empresa)).unwrap();
        let panel=pedir("GET","/",&propia,"",200);
        for url in ["/caja-bancos/cierres?abierta=1","/caja-bancos/conciliacion?conciliado=0","/inventarios/existencias?bajo_minimo=1",
            "/compras/reportes/pendientes?estado=por-recibir","/compras/reportes/pendientes?estado=por-facturar",
            "/compras/ordenes-compra/aprobaciones?estado=pendiente","/proveedores/reportes/cuentas-por-pagar",
            "/clientes/reportes/cartera-vencida","/compras/documentos/crear","/compras/ordenes-compra/crear","/caja-bancos/movimientos/crear"]{
            assert!(panel.contains(url),"Falta {url}");
            let html=pedir("GET",url,&propia,"",200);
            if url.contains("abierta=1"){assert!(html.contains("Caja prueba"));}
            if url.ends_with("por-recibir"){assert!(html.contains("Producto panel"));}
        }
        pedir("GET",&format!("/inventarios/productos/{producto}"),&propia,"",200);
        let cuenta=Cuenta::cargar(&mut db,usuario).unwrap().unwrap();
        let cab=cuenta.cabecera(&mut db,Some((sucursal,anio)),anio).unwrap();
        let datos=cuenta.datos(&mut db,&cab,&format!("{anio}-12-31"),[false;2]).unwrap();
        for (alerta,total) in [("Órdenes por recibir",1),("Órdenes por aprobar",1),("Órdenes recibidas por facturar",0),("Cajas con cierre pendiente",1),("Facturas de clientes vencidas",1)]{
            assert_eq!(datos.alertas.iter().find(|a|a.0==alerta).map(|a|a.1),Some(total),"{alerta}");
        }
        assert_eq!(datos.indicadores.iter().find(|i|i.id=="cobrar").unwrap().valores[0].1,11500);
        let enviar=|url:&str,mut v:serde_json::Value,codigo|{
            v["empresa"]=json!(empresa);v["ejercicio"]=json!(anio);
            pedir("POST",url,&propia,&v.to_string(),codigo)
        };
        let nomina="/tributario/formulario-107/nomina";
        let trabajador=json!({"identificacion":"1234567890","nombre":"=Prueba","ingresos_gravados":"3000.00","ingresos_exentos":"1","aporte_personal":"12.50","retencion":"10"});
        enviar(nomina,trabajador.clone(),200);
        for clave in ["formulario-103","formulario-104","formulario-107","ats"]{
            let url=format!("/tributario/{clave}");
            pedir("GET",&url,&propia,"",200);
            pedir("GET",&format!("{url}/crear"),&propia,"",200);
            enviar(&url,json!({"mes":1,"base_nomina":"600","retencion_nomina":"10"}),200);
            let (id,resumen):(u64,String)=db.exec_first("SELECT id,resumen::text FROM tr_declaraciones WHERE id_empresa=? AND formato=?",(empresa,clave)).unwrap().unwrap();
            let resumen:serde_json::Value=serde_json::from_str(&resumen).unwrap();
            match clave{
                "formulario-104"=>assert_eq!(resumen["iva_ventas"],4500),
                "ats"=>assert_eq!(resumen["comprobantes"],2),
                _=>assert_eq!(resumen["renta_retenida"],1000),
            }
            let url=format!("{url}/{id}");
            pedir("GET",&url,&propia,"",200);
            pedir("GET",&url,&ajena,"",404);
            let csv=pedir("GET",&format!("{url}/exportar"),&propia,"",200);
            if clave=="formulario-107"{assert!(csv.contains("'=Prueba"));}
        }

        let id:u64=db.exec_first("SELECT id FROM tr_declaraciones WHERE id_empresa=? AND formato='formulario-107'",(empresa,)).unwrap().unwrap();
        let url=format!("/tributario/declaraciones/{id}");
        pedir("GET",&url,&limitada,"",403);
        let revision=format!("{url}/revisar");
        pedir("POST",&revision,&limitada,"{}",403);
        pedir("GET",&revision,&propia,"",200);
        enviar(&revision,json!({"motivo":"Verificado"}),200);
        enviar(nomina,trabajador.clone(),409);
        enviar("/tributario/formulario-107",json!({}),409);
        enviar(&format!("{url}/reabrir"),json!({"motivo":"Nuevo control"}),200);
        enviar(&revision,json!({"motivo":"Verificado"}),200);
        let entrega=format!("{url}/registrar-entrega");
        let datos=json!({"referencia_externa":"ENTREGA-TEST","fecha_externa":fecha});
        enviar(&entrega,datos.clone(),422);
        let adjunto=json!({"tipo":"acuse","nombre":"Respaldo","id_declaracion":id,"archivo":{"nombre":"prueba.csv","base64":"cHJ1ZWJh"}});
        enviar("/tributario/documentos",adjunto.clone(),200);
        enviar("/tributario/documentos",adjunto,409);
        pedir("POST","/tributario/documentos",&ajena,&json!({"ejercicio":anio,"empresa":empresa,"id_declaracion":id}).to_string(),409);
        let archivo:u64=db.exec_first("SELECT id FROM tr_documentos WHERE id_empresa=? AND id_declaracion=?",(empresa,id)).unwrap().unwrap();
        let descarga=format!("/tributario/documentos/{archivo}/descargar");
        assert!(pedir("GET",&descarga,&propia,"",200).ends_with("prueba"));
        pedir("GET",&descarga,&ajena,"",404);
        enviar(&entrega,datos,200);
        enviar(&revision,json!({"motivo":"Error"}),409);
        for ruta in ["declaraciones","procesos","documentos","documentos/crear","formulario-107/nomina","formulario-107/nomina/crear"]{
            pedir("GET",&format!("/tributario/{ruta}"),&propia,"",200);
        }
        assert_eq!(db.exec_first::<u64,_>("SELECT COUNT(*) FROM tr_eventos WHERE id_empresa=? AND id_declaracion=? AND id_usuario_creacion=?",(empresa,id,usuario)).unwrap(),Some(6));
        assert_eq!(db.exec_first::<String,_>("SELECT estado FROM tr_declaraciones WHERE id_empresa=? AND id=?",(empresa,id)).unwrap().unwrap(),"entregado");
        assert!(fallos.is_empty(),"{fallos:?}");
    }).await.unwrap();
    servidor.abort();
}
