use super::*;
use crate::modulos::empresas::insertar_id;
use std::io::{Read, Write};

#[tokio::test]
#[ignore = "requiere PostgreSQL local descartable aitrol_pruebas"]
async fn planificacion_financiera_versiones_y_desviaciones_en_postgresql() {
    use serde_json::{Value, json};
    let perfil=std::env::var_os("AITROL_PRUEBA_PERFIL_POSTGRES").unwrap();
    let valores:HashMap<_,_>=dotenvy::from_path_iter(perfil).unwrap().map(Result::unwrap).collect();
    assert_eq!(valores["DB_HOST"],"127.0.0.1");assert_eq!(valores["DB_DATABASE"],"aitrol_pruebas");
    let base=configurar_base(&valores).unwrap();let mut db=Conexion::abrir(base.clone()).unwrap();
    assert_eq!(db.exec_first::<String,_>("SELECT current_database()",()).unwrap().as_deref(),Some("aitrol_pruebas"));
    let pid=u64::from(std::process::id());
    let empresa=|db:&mut Conexion,n|insertar_id(db,"INSERT INTO erp_empresas(ruc,razon_social,configuracion_inicial_pendiente) VALUES (?,'Planificación descartable',FALSE)",(format!("3{:09}001",pid*10+n),)).unwrap();
    let propia=empresa(&mut db,1);let ajena=empresa(&mut db,2);
    let usuario=|db:&mut Conexion,e,n,admin|insertar_id(db,"INSERT INTO users(id_empresa,name,email,password,is_admin,activo,debe_cambiar_clave) VALUES (?,'Planificador',?,'prueba',?,TRUE,FALSE)",(e,format!("planificacion-{pid}-{n}@example.invalid"),admin)).unwrap();
    let admin=usuario(&mut db,propia,1,true);let lector=usuario(&mut db,propia,2,false);let externo=usuario(&mut db,ajena,3,true);let sin_permiso=usuario(&mut db,propia,4,false);
    for e in [propia,ajena] {db.exec_drop("INSERT INTO erp_sucursales(id_empresa,codigo,nombre) VALUES (?,'M','Matriz')",(e,)).unwrap();}
    for accion in ["leer","actualizar"] {let permiso=insertar_id(&mut db,"INSERT INTO permisos(id_empresa,opcion,accion) VALUES (?,'contabilidad.reportes.planificacion-financiera',?)",(propia,accion)).unwrap();db.exec_drop("INSERT INTO permiso_usuario(id_empresa,id_usuario,id_permiso,permitido) VALUES (?,?,?,TRUE)",(propia,lector,permiso)).unwrap();}
    let centro=|db:&mut Conexion,e,codigo:&str|insertar_id(db,"INSERT INTO co_centros_costos(id_empresa,codigo,nombre) VALUES (?,?,?)",(e,codigo,codigo)).unwrap();
    let ventas=centro(&mut db,propia,"VENTAS");let otro=centro(&mut db,propia,"OTRO");let centro_ajeno=centro(&mut db,ajena,"AJENO");
    let cuenta=|db:&mut Conexion,e,codigo:&str,clase:&str|insertar_id(db,"INSERT INTO co_cuentas(id_empresa,codigo,nombre,clase,auxiliar,activo) VALUES (?,?,?,?,TRUE,TRUE)",(e,codigo,codigo,clase)).unwrap();
    let ingreso=cuenta(&mut db,propia,"4.01","ingreso");let gasto=cuenta(&mut db,propia,"5.01","gasto");let caja=cuenta(&mut db,propia,"1.01","activo");
    let ajeno_ingreso=cuenta(&mut db,ajena,"4.01","ingreso");let ajeno_caja=cuenta(&mut db,ajena,"1.01","activo");
    let periodo=|db:&mut Conexion,e,anio:u16|insertar_id(db,"INSERT INTO co_periodos(id_empresa,nombre,desde,hasta) VALUES (?,?,?,?)",(e,format!("{anio}"),format!("{anio}-01-01"),format!("{anio}-12-31"))).unwrap();
    let p25=periodo(&mut db,propia,2025);let p26=periodo(&mut db,propia,2026);let pa=periodo(&mut db,ajena,2026);
    let asiento=|db:&mut Conexion,e,p,n,fecha:&str,debe,haber,monto,c:Option<u64>,reversa:Option<u64>| {
        let id=insertar_id(db,"INSERT INTO co_asientos(id_empresa,id_periodo,numero,fecha,concepto,total,id_reversa_de) VALUES (?,?,?,?,'Asiento descartable',?,?)",(e,p,n,fecha,monto,reversa)).unwrap();
        for (cuenta,d,h) in [(debe,monto,0_u64),(haber,0,monto)] {db.exec_drop("INSERT INTO co_lineas(id_empresa,id_asiento,id_cuenta,debe,haber,id_centro_costo) VALUES (?,?,?,?,?,?)",(e,id,cuenta,d,h,c)).unwrap();}
        id
    };
    asiento(&mut db,propia,p25,1,"2025-01-10",caja,ingreso,80_000,Some(ventas),None);
    asiento(&mut db,propia,p25,2,"2025-01-11",gasto,caja,20_000,Some(ventas),None);
    asiento(&mut db,propia,p26,3,"2026-01-10",caja,ingreso,100_000,Some(ventas),None);
    asiento(&mut db,propia,p26,4,"2026-01-11",gasto,caja,30_000,Some(ventas),None);
    let anulado=asiento(&mut db,propia,p26,5,"2026-01-12",caja,ingreso,20_000,Some(ventas),None);
    asiento(&mut db,propia,p26,6,"2026-01-13",ingreso,caja,20_000,Some(ventas),Some(anulado));
    asiento(&mut db,propia,p26,7,"2026-01-15",caja,ingreso,50_000,Some(otro),None);
    asiento(&mut db,propia,p26,8,"2026-02-01",caja,ingreso,90_000,Some(ventas),None);
    asiento(&mut db,ajena,pa,1,"2026-01-15",ajeno_caja,ajeno_ingreso,500_000,Some(centro_ajeno),None);
    let cuenta_admin=crate::modulos::panel::infraestructura::Cuenta::cargar(&mut db,admin).unwrap().unwrap();
    assert!(cuenta_admin.menu(&mut db).unwrap().iter().any(|o|o.ruta.as_deref()==Some("contabilidad.reportes.planificacion-financiera")));
    drop(db);
    let mut estado=pruebas::estado_prueba();estado.base=base.clone();
    let cookie=|id|emitir_sesion(&estado,&HeaderMap::new(),id,false).headers()[header::SET_COOKIE].to_str().unwrap().split(';').next().unwrap().to_owned();
    let sa=cookie(admin);let sl=cookie(lector);let se=cookie(externo);let ss=cookie(sin_permiso);
    let app=crate::modulos::contabilidad::rutas().with_state(estado);
    let socket=tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();let direccion=socket.local_addr().unwrap();
    let servidor=tokio::spawn(async move{axum::serve(socket,app).await.unwrap()});
    tokio::task::spawn_blocking(move||{
        let pedir=|metodo:&str,ruta:&str,token:&str,cuerpo:&str,acepta:&str,status:u16|{
            let mut tcp=std::net::TcpStream::connect(direccion).unwrap();tcp.set_read_timeout(Some(Duration::from_secs(60))).unwrap();
            write!(tcp,"{metodo} {ruta} HTTP/1.1\r\nHost: 127.0.0.1:8083\r\nOrigin: http://127.0.0.1:8083\r\nCookie: {token}\r\nAccept: {acepta}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{cuerpo}",cuerpo.len()).unwrap();
            let mut r=String::new();tcp.read_to_string(&mut r).unwrap();assert!(r.starts_with(&format!("HTTP/1.1 {status} ")) ,"{metodo} {ruta}: {r:.1200}");r.split_once("\r\n\r\n").unwrap().1.to_owned()
        };
        let post=|ruta:&str,token:&str,d:Value,status|serde_json::from_str::<Value>(&pedir("POST",ruta,token,&d.to_string(),"application/json",status)).unwrap_or_default();
        let get=|ruta:&str,token:&str|serde_json::from_str::<Value>(&pedir("GET",ruta,token,"","application/json",200)).unwrap();
        let r="/contabilidad/reportes/planificacion-financiera";let creacion=format!("{r}/presupuestos");
        pedir("GET",r,&ss,"","application/json",403);
        let datos=json!({"anio":2026,"nombre":"Presupuesto anual","id_centro_costo":ventas,"clave_operacion":"548fcf94-290a-4d83-9fd5-b45a22830001"});
        post(&creacion,&sl,datos.clone(),403);
        let id=post(&creacion,&sa,datos.clone(),200)["id"].as_u64().unwrap();
        assert_eq!(post(&creacion,&sa,datos,200)["id"],id);
        let detalle=format!("{creacion}/{id}");let linea=format!("{detalle}/cuentas");let aprobacion=format!("{detalle}/aprobar");
        pedir("GET",&detalle,&se,"","application/json",404);
        post(&aprobacion,&sa,json!({"revision":0}),422);
        let valores=|cuenta,rev,monto:&str|{let mut d=json!({"id_cuenta":cuenta,"revision":rev});for mes in 1..=12 {d[format!("mes_{mes}")]=json!(if mes==1 {monto}else{"10.00"});}d};
        post(&linea,&sa,valores(ajeno_ingreso,0,"1000"),422);
        post(&linea,&sa,valores(caja,0,"1000"),422);
        post(&linea,&sl,valores(ingreso,0,"1500.00"),200);
        post(&linea,&sl,valores(ingreso,0,"1500.00"),200);
        post(&linea,&sa,valores(gasto,0,"500.00"),409);
        post(&linea,&sa,valores(gasto,1,"500.00"),200);
        post(&aprobacion,&sl,json!({"revision":2}),403);
        let ruta=format!("{r}?anio=2026&mes_hasta=1&id_presupuesto={id}");
        let informe=get(&ruta,&sa);
        assert_eq!(informe["totales"]["real"],json!({"ingresos":"1000.00","gastos":"300.00","resultado":"700.00"}));
        assert_eq!(informe["totales"]["anterior"]["resultado"],"600.00");
        assert_eq!(informe["totales"]["presupuesto"]["resultado"],"1000.00");
        assert_eq!(informe["totales"]["presupuesto_anual"]["ingresos"],"1610.00");
        let gasto_fila=informe["cuentas"].as_array().unwrap().iter().find(|c|c["id_cuenta"]==gasto).unwrap();assert_eq!(gasto_fila["desviacion_favorable"],"200.00");
        let general=get(&format!("{r}?anio=2026&mes_hasta=1"),&sa);assert_eq!(general["totales"]["real"]["resultado"],"1200.00");
        pedir("GET",&format!("{r}?anio=2026&mes_hasta=1&id_centro_costo={centro_ajeno}"),&sa,"","application/json",422);
        pedir("GET",&format!("{ruta}&id_centro_costo={otro}"),&sa,"","application/json",422);
        post(&aprobacion,&sa,json!({"revision":2}),200);post(&aprobacion,&sa,json!({"revision":2}),200);
        post(&linea,&sa,valores(ingreso,3,"1600.00"),409);
        let copia=post(&creacion,&sa,json!({"anio":2026,"nombre":"Pronóstico revisado","id_centro_costo":ventas,"id_revision_de":id,"clave_operacion":"548fcf94-290a-4d83-9fd5-b45a22830002"}),200)["id"].as_u64().unwrap();
        let clonado=get(&format!("{creacion}/{copia}"),&sa);assert_eq!(clonado["presupuesto"]["estado"],"borrador");assert_eq!(clonado["cuentas"].as_array().unwrap().len(),2);
        let quitar=format!("{creacion}/{copia}/cuentas/{gasto}/quitar");post(&quitar,&sa,json!({"revision":0}),200);post(&quitar,&sa,json!({"revision":0}),200);
        assert_eq!(get(&format!("{creacion}/{copia}"),&sa)["cuentas"].as_array().unwrap().len(),1);
        post(&format!("{detalle}/cuentas/{gasto}/quitar"),&sa,json!({"revision":3}),409);
        let html=pedir("GET",&ruta,&sa,"","text/html",200);assert!(html.contains("Evolución mensual del resultado")&&html.contains("Desviaciones por cuenta contable"));
        let csv=pedir("GET",&format!("{r}/exportar?anio=2026&mes_hasta=1&id_presupuesto={id}"),&sa,"","text/csv",200);assert!(csv.contains("1000.00;800.00;1500.00")&&csv.contains("Mensual;2026;1"));
        let mut db=Conexion::abrir(base).unwrap();assert_eq!(db.exec_first::<u64,_>("SELECT COUNT(*) FROM co_asientos WHERE id_empresa=?",(propia,)).unwrap(),Some(8));
    }).await.unwrap();
    servidor.abort();
}

#[tokio::test]
#[ignore = "requiere PostgreSQL local descartable aitrol_pruebas"]
async fn compras_liquidaciones_y_destinos_en_postgresql() {
    use serde_json::json;
    let perfil=std::env::var_os("AITROL_PRUEBA_PERFIL_POSTGRES").unwrap();
    let valores:HashMap<_,_>=dotenvy::from_path_iter(perfil).unwrap().map(Result::unwrap).collect();
    assert_eq!(valores["DB_HOST"],"127.0.0.1");assert_eq!(valores["DB_DATABASE"],"aitrol_pruebas");
    let base=configurar_base(&valores).unwrap();let mut db=Conexion::abrir(base.clone()).unwrap();
    assert_eq!(db.exec_first::<String,_>("SELECT current_database()",()).unwrap().as_deref(),Some("aitrol_pruebas"));
    let pid=u64::from(std::process::id());
    let empresa=|db:&mut Conexion,n|insertar_id(db,"INSERT INTO erp_empresas(ruc,razon_social,configuracion_inicial_pendiente) VALUES (?,'Compras descartables',FALSE)",(format!("8{:09}001",pid*10+n),)).unwrap();
    let propia=empresa(&mut db,1);let ajena=empresa(&mut db,2);
    let usuario=|db:&mut Conexion,e,n,admin|insertar_id(db,"INSERT INTO users(id_empresa,name,email,password,is_admin,activo,debe_cambiar_clave) VALUES (?,'Compras descartables',?,'prueba',?,TRUE,FALSE)",(e,format!("clasificacion-{pid}-{n}@example.invalid"),admin)).unwrap();
    let admin=usuario(&mut db,propia,1,true);let compras=usuario(&mut db,propia,2,false);let liquidaciones=usuario(&mut db,propia,3,false);
    let suc=|db:&mut Conexion,e,codigo:&str|insertar_id(db,"INSERT INTO erp_sucursales(id_empresa,codigo,nombre) VALUES (?,?,?)",(e,codigo,codigo)).unwrap();
    let matriz=suc(&mut db,propia,"M");let secundaria=suc(&mut db,propia,"S");let suc_ajena=suc(&mut db,ajena,"M");
    for (usuario,opcion) in [(compras,"compras.documentos.index"),(liquidaciones,"proveedores.documentos.liquidaciones-de-compra")] {
        let permiso=insertar_id(&mut db,"INSERT INTO permisos(id_empresa,opcion,accion) VALUES (?,?,'leer')",(propia,opcion)).unwrap();
        db.exec_drop("INSERT INTO permiso_usuario(id_empresa,id_usuario,id_permiso,permitido) VALUES (?,?,?,TRUE)",(propia,usuario,permiso)).unwrap();
    }
    let (hoy,anio)=crate::modulos::panel::infraestructura::fecha(&mut db).unwrap();
    let producto=|db:&mut Conexion,codigo:&str|insertar_id(db,"INSERT INTO inv_productos(id_empresa,codigo,nombre,unidad,tipo_producto,activo) VALUES (?,?,?,'UN','producto',TRUE)",(propia,codigo,codigo)).unwrap();
    let inventario=producto(&mut db,"MERCADERIA");let materia=producto(&mut db,"MATERIA");let terminado=producto(&mut db,"TERMINADO");
    let receta=insertar_id(&mut db,"INSERT INTO inv_fabricacion_recetas(id_empresa,id_producto,nombre,version,rendimiento,clave_operacion,huella,creado_por,created_at,updated_at) VALUES (?,?,'Receta de prueba',1,1000,'525b15d8-2154-48aa-90bd-c45a22830001','prueba',?,CURRENT_TIMESTAMP,CURRENT_TIMESTAMP)",(propia,terminado,admin)).unwrap();
    db.exec_drop("INSERT INTO inv_fabricacion_componentes(id_empresa,id_receta,id_producto,cantidad,merma) VALUES (?,?,?,1000,0)",(propia,receta,materia)).unwrap();
    let documento=|db:&mut Conexion,e,s,tipo:&str,numero:&str,total:u64,fiscal:Option<String>|insertar_id(db,"INSERT INTO com_documentos(id_empresa,id_sucursal,modulo,tipo,numero,tercero,fecha,subtotal,impuesto,total,datos_factura) VALUES (?,?,'compras',?,?,'Proveedor de prueba',?,?,0,?,?)",(e,s,tipo,numero,&hoy,total,total,fiscal)).unwrap();
    let linea=|db:&mut Conexion,e,d,p:Option<u64>,subtotal:u64|db.exec_drop("INSERT INTO com_lineas(id_empresa,id_documento,id_producto,descripcion,cantidad,precio,tasa,subtotal,impuesto,total) VALUES (?,?,?,'Concepto de prueba',1000,100000,0,?,0,?)",(e,d,p,subtotal,subtotal)).unwrap();
    let inv=documento(&mut db,propia,matriz,"documentos","CLAS-INV",1000,None);linea(&mut db,propia,inv,Some(inventario),1000);
    let mp=documento(&mut db,propia,matriz,"documentos","CLAS-MAT",2000,None);linea(&mut db,propia,mp,Some(materia),2000);
    let gasto=documento(&mut db,propia,matriz,"documentos","CLAS-GAS",3000,None);linea(&mut db,propia,gasto,None,3000);
    let activo=documento(&mut db,propia,matriz,"documentos","CLAS-ACT",4000,None);linea(&mut db,propia,activo,None,4000);
    let mixto=documento(&mut db,propia,matriz,"documentos","CLAS-MIX",5000,None);linea(&mut db,propia,mixto,Some(inventario),3000);linea(&mut db,propia,mixto,None,2000);
    let liq=documento(&mut db,propia,matriz,"liquidaciones","CLAS-LIQ",6000,None);linea(&mut db,propia,liq,Some(materia),6000);
    let reembolso=documento(&mut db,propia,matriz,"liquidaciones","CLAS-REE",7000,Some(json!({"reembolso":{"comprobantes":[]}}).to_string()));linea(&mut db,propia,reembolso,None,7000);
    let fuera=documento(&mut db,propia,secundaria,"documentos","CLAS-SUCURSAL",8000,None);linea(&mut db,propia,fuera,None,8000);
    let fuera=documento(&mut db,ajena,suc_ajena,"documentos","CLAS-AJENA",9000,None);linea(&mut db,ajena,fuera,None,9000);
    let grupo=insertar_id(&mut db,"INSERT INTO af_catalogos(id_empresa,clase,codigo,nombre,activo) VALUES (?,'grupos','G','Equipos',TRUE)",(propia,)).unwrap();
    let tipo=insertar_id(&mut db,"INSERT INTO af_catalogos(id_empresa,clase,codigo,nombre,id_padre,activo) VALUES (?,'tipos','T','Equipos',?,TRUE)",(propia,grupo)).unwrap();
    let subtipo=insertar_id(&mut db,"INSERT INTO af_catalogos(id_empresa,clase,codigo,nombre,id_padre,activo) VALUES (?,'subtipos','S','Computadores',?,TRUE)",(propia,tipo)).unwrap();
    let ubicacion=insertar_id(&mut db,"INSERT INTO af_catalogos(id_empresa,clase,codigo,nombre,activo) VALUES (?,'ubicaciones','U','Oficina',TRUE)",(propia,)).unwrap();
    db.exec_drop("INSERT INTO af_activos(id_empresa,id_sucursal,codigo,nombre,id_subtipo,id_ubicacion,id_compra,fecha_adquisicion,vida_util_meses,costo,valor_residual,activo) VALUES (?,?,'ACT','Activo registrado',?,?,?, ?,36,4000,0,TRUE)",(propia,matriz,subtipo,ubicacion,activo,&hoy)).unwrap();
    let cuenta=crate::modulos::panel::infraestructura::Cuenta::cargar(&mut db,admin).unwrap().unwrap();
    let menu=cuenta.menu(&mut db).unwrap();
    let p=menu.iter().find(|o|o.ruta.as_deref()==Some("compras.documentos.index")).unwrap().padre;
    assert!(p.is_some());
    assert_eq!(menu.iter().find(|o|o.ruta.as_deref()==Some("proveedores.documentos.liquidaciones-de-compra")).unwrap().padre,p);
    drop(db);
    let mut estado=pruebas::estado_prueba();estado.base=base.clone();
    let cookie=|usuario|emitir_sesion(&estado,&HeaderMap::new(),usuario,false).headers()[header::SET_COOKIE].to_str().unwrap().split(';').next().unwrap().to_owned();
    let admin=cookie(admin);let solo_compras=cookie(compras);let solo_liquidaciones=cookie(liquidaciones);
    for cookie in [&admin,&solo_compras,&solo_liquidaciones] {
        let mut headers=HeaderMap::new();
        headers.insert(header::HOST,"127.0.0.1:8083".parse().unwrap());
        headers.insert(header::COOKIE,cookie.parse().unwrap());
        estado.seleccionar_contexto(&headers,propia,matriz,anio);
    }
    let app=crate::modulos::comercial::http::rutas().merge(crate::modulos::proveedores::rutas()).with_state(estado);
    let socket=tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();let direccion=socket.local_addr().unwrap();
    let servidor=tokio::spawn(async move{axum::serve(socket,app).await.unwrap()});
    tokio::task::spawn_blocking(move||{
        let pedir=|ruta:&str,cookie:&str,estado:u16|{
            let mut tcp=std::net::TcpStream::connect(direccion).unwrap();tcp.set_read_timeout(Some(Duration::from_secs(40))).unwrap();
            write!(tcp,"GET {ruta} HTTP/1.1\r\nHost: 127.0.0.1:8083\r\nCookie: {cookie}\r\nAccept: text/html\r\nConnection: close\r\n\r\n").unwrap();
            let mut r=String::new();tcp.read_to_string(&mut r).unwrap();assert!(r.starts_with(&format!("HTTP/1.1 {estado} ")),"{ruta}: {r:.700}");r
        };
        let r="/compras/documentos";
        let html=pedir(r,&admin,200);
        for numero in ["CLAS-INV","CLAS-MAT","CLAS-GAS","CLAS-ACT","CLAS-MIX","CLAS-LIQ","CLAS-REE"]{assert!(html.contains(numero),"{numero}");}
        assert!(!html.contains("CLAS-SUCURSAL")&&!html.contains("CLAS-AJENA"));
        assert!(html.contains(&format!("/proveedores/documentos/liquidaciones-de-compra/{liq}")));
        assert!(!html.contains(&format!("/compras/documentos/{liq}/contabilizar")));
        for (destino,tienen,no_tienen) in [
            ("inventario",vec!["CLAS-INV","CLAS-MAT","CLAS-MIX","CLAS-LIQ"],vec!["CLAS-ACT","CLAS-GAS","CLAS-REE"]),
            ("materia_prima",vec!["CLAS-MAT","CLAS-LIQ"],vec!["CLAS-INV","CLAS-MIX","CLAS-GAS"]),
            ("activo",vec!["CLAS-ACT"],vec!["CLAS-GAS","CLAS-MIX"]),
            ("gasto",vec!["CLAS-GAS","CLAS-MIX","CLAS-REE"],vec!["CLAS-ACT","CLAS-MAT"]),
            ("mixta",vec!["CLAS-MIX"],vec!["CLAS-INV","CLAS-GAS","CLAS-LIQ"]),
        ]{
            let html=pedir(&format!("{r}?destino={destino}"),&admin,200);
            for esperado in tienen{assert!(html.contains(esperado),"{destino} {esperado}");}
            for excluido in no_tienen{assert!(!html.contains(excluido),"{destino} {excluido}");}
        }
        let html=pedir(&format!("{r}?comprobante=liquidacion&destino=materia_prima"),&admin,200);assert!(html.contains("CLAS-LIQ")&&!html.contains("CLAS-MAT")&&!html.contains("CLAS-REE"));
        let html=pedir(&format!("{r}?comprobante=reembolso"),&admin,200);assert!(html.contains("CLAS-REE")&&!html.contains("CLAS-LIQ"));
        let html=pedir(&format!("{r}?comprobante=liquidacion&per_page=1"),&admin,200);
        assert!(html.contains("1-1 de 2 registros"));
        let enlace=html.split_once(" rel=\"next\"").unwrap().0.rsplit_once("href=\"").unwrap().1.strip_suffix('"').unwrap().replace("&amp;","&");
        assert!(enlace.contains("comprobante="));
        let segunda=pedir(&enlace,&admin,200);
        assert!(segunda.contains("2-2 de 2 registros")&&segunda.contains("CLAS-LIQ")&&!segunda.contains("CLAS-REE"));
        let html=pedir(r,&solo_compras,200);assert!(html.contains("CLAS-INV")&&!html.contains("CLAS-LIQ")&&!html.contains("Nueva liquidación de compra"));
        pedir(&format!("{r}?comprobante=liquidacion"),&solo_compras,403);
        pedir(r,&solo_liquidaciones,403);
        let html=pedir("/proveedores/documentos/liquidaciones-de-compra",&solo_liquidaciones,200);assert!(html.contains("CLAS-LIQ")&&html.contains("CLAS-REE")&&!html.contains("CLAS-INV"));
        pedir(&format!("{r}?destino=invalido"),&admin,422);
        let mut db=Conexion::abrir(base).unwrap();
        assert_eq!(db.exec_first::<u64,_>("SELECT COUNT(*) FROM co_asientos WHERE id_empresa=?",(propia,)).unwrap(),Some(0));
    }).await.unwrap();
    servidor.abort();
}

#[tokio::test]
#[ignore = "requiere PostgreSQL local descartable aitrol_pruebas"]
async fn consolidacion_financiera_intercompania_en_postgresql() {
    use serde_json::{Value,json};
    let perfil=std::env::var_os("AITROL_PRUEBA_PERFIL_POSTGRES").unwrap();
    let valores:HashMap<_,_>=dotenvy::from_path_iter(perfil).unwrap().map(Result::unwrap).collect();
    assert_eq!(valores["DB_HOST"],"127.0.0.1");assert_eq!(valores["DB_DATABASE"],"aitrol_pruebas");
    let base=configurar_base(&valores).unwrap();
    let mut db=Conexion::abrir(base.clone()).unwrap();
    assert_eq!(db.exec_first::<String,_>("SELECT current_database()",()).unwrap().as_deref(),Some("aitrol_pruebas"));
    let pid=u64::from(std::process::id());
    let empresa=|db:&mut Conexion,n,nombre|insertar_id(db,"INSERT INTO erp_empresas(ruc,razon_social,direccion,configuracion_inicial_pendiente) VALUES (?,?,'Matriz',FALSE)",(format!("6{:09}001",pid*10+n),nombre)).unwrap();
    let matriz=empresa(&mut db,1,"Controladora descartable");
    let filial=empresa(&mut db,2,"Filial descartable");
    let ajena=empresa(&mut db,3,"Empresa fuera del grupo");
    let usuario=|db:&mut Conexion,e,global|insertar_id(db,"INSERT INTO users(id_empresa,name,email,password,is_admin,is_admin_global,activo,debe_cambiar_clave) VALUES (?,'Prueba de consolidación',?,'prueba',TRUE,?,TRUE,FALSE)",(e,format!("consolidacion-{pid}-{e}-{global}@example.invalid"),global)).unwrap();
    let admin=usuario(&mut db,matriz,true);
    let local=usuario(&mut db,filial,false);
    let sucursal=|db:&mut Conexion,e|insertar_id(db,"INSERT INTO erp_sucursales(id_empresa,codigo,nombre,establecimiento_sri,punto_emision_sri) VALUES (?,'M','Matriz','001','001')",(e,)).unwrap();
    sucursal(&mut db,matriz);sucursal(&mut db,filial);sucursal(&mut db,ajena);
    let periodo=|db:&mut Conexion,e|insertar_id(db,"INSERT INTO co_periodos(id_empresa,nombre,desde,hasta) VALUES (?,'2026','2026-01-01','2026-12-31')",(e,)).unwrap();
    let periodo_matriz=periodo(&mut db,matriz);let periodo_filial=periodo(&mut db,filial);let periodo_ajeno=periodo(&mut db,ajena);
    let cuenta=|db:&mut Conexion,empresa,codigo:&str,clase:&str,efectivo|insertar_id(db,"INSERT INTO co_cuentas(id_empresa,codigo,nombre,clase,auxiliar,activo,efectivo) VALUES (?,?,?,?,TRUE,TRUE,?)",(empresa,codigo,codigo,clase,efectivo)).unwrap();
    let plan=|db:&mut Conexion,e,fi:bool|[
        cuenta(db,e,"110","activo",true),cuenta(db,e,"120","activo",false),cuenta(db,e,"210","pasivo",false),cuenta(db,e,"310","patrimonio",false),cuenta(db,e,"410","ingreso",false),cuenta(db,e,if fi{"520X"}else{"510"},"gasto",false),
    ];
    let m=plan(&mut db,matriz,false);let f=plan(&mut db,filial,true);let a=plan(&mut db,ajena,false);
    let asiento=|db:&mut Conexion,e,p,n,fecha:&str,flujo:&str,debe,haber,total| {
        let id=insertar_id(db,"INSERT INTO co_asientos(id_empresa,id_periodo,numero,fecha,concepto,flujo,total,id_usuario_creacion) VALUES (?,?,?,?,'Asiento de prueba',?,?,?)",(e,p,n,fecha,flujo,total,admin)).unwrap();
        let l=|db:&mut Conexion,c,debe,haber|insertar_id(db,"INSERT INTO co_lineas(id_empresa,id_asiento,id_cuenta,debe,haber) VALUES (?,?,?,?,?)",(e,id,c,debe,haber)).unwrap();
        (id,l(db,debe,total,0u64),l(db,haber,0u64,total))
    };
    asiento(&mut db,matriz,periodo_matriz,1,"2026-01-01","apertura",m[0],m[3],100_000u64);
    asiento(&mut db,filial,periodo_filial,1,"2026-01-01","apertura",f[0],f[3],50_000u64);
    let venta=asiento(&mut db,matriz,periodo_matriz,2,"2026-02-05","operacion",m[1],m[4],10_000u64);
    let compra=asiento(&mut db,filial,periodo_filial,2,"2026-02-05","operacion",f[5],f[2],10_000u64);
    asiento(&mut db,matriz,periodo_matriz,3,"2026-02-08","operacion",m[0],m[4],20_000u64);
    asiento(&mut db,filial,periodo_filial,3,"2026-02-09","operacion",f[5],f[0],5_000u64);
    let fuera=asiento(&mut db,ajena,periodo_ajeno,1,"2026-02-05","operacion",a[1],a[4],100_000u64);
    drop(db);
    let mut estado=pruebas::estado_prueba();estado.base=base.clone();
    let cookie=|usuario|emitir_sesion(&estado,&HeaderMap::new(),usuario,false).headers()[header::SET_COOKIE].to_str().unwrap().split(';').next().unwrap().to_owned();
    let sesion=cookie(admin);let no_global=cookie(local);
    let app=crate::modulos::contabilidad::rutas().with_state(estado);
    let socket=tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let direccion=socket.local_addr().unwrap();let servidor=tokio::spawn(async move{axum::serve(socket,app).await.unwrap()});
    tokio::task::spawn_blocking(move||{
        let mut db=Conexion::abrir(base).unwrap();
        let pedir=|metodo:&str,ruta:&str,sesion:&str,cuerpo:&str,acepta:&str,status:u16|{
            let mut tcp=std::net::TcpStream::connect(direccion).unwrap();tcp.set_read_timeout(Some(Duration::from_secs(60))).unwrap();
            write!(tcp,"{metodo} {ruta} HTTP/1.1\r\nHost: 127.0.0.1:8083\r\nOrigin: http://127.0.0.1:8083\r\nCookie: {sesion}\r\nAccept: {acepta}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{cuerpo}",cuerpo.len()).unwrap();
            let mut r=String::new();tcp.read_to_string(&mut r).unwrap();assert!(r.starts_with(&format!("HTTP/1.1 {status} ")),"{metodo} {ruta}: {r:.2500}");r.split_once("\r\n\r\n").unwrap().1.to_owned()
        };
        let post=|ruta:&str,d:Value,status|serde_json::from_str::<Value>(&pedir("POST",ruta,&sesion,&d.to_string(),"application/json",status)).unwrap_or_default();
        let get=|ruta:&str|serde_json::from_str::<Value>(&pedir("GET",ruta,&sesion,"","application/json",200)).unwrap();
        let clave=|n:u16|format!("3192aa16-2154-48aa-90bd-c45a2283{n:04}");
        let id=|r:Value|r["id"].as_u64().unwrap();
        let r="/contabilidad/consolidaciones";
        pedir("GET",r,&no_global,"","application/json",403);
        let grupo=|moneda:&str|id(post(r,json!({"codigo":format!("GRP-{pid}-{moneda}"),"nombre":"Grupo consolidado","id_matriz":matriz,"moneda":moneda,"desde":"2026-01-01"}),200));
        let crear_cierre=|g:u64,n,status|post(&format!("{r}/{g}/acciones/cierre"),json!({"desde":"2026-02-01","hasta":"2026-02-28","clave_operacion":clave(n)}),status);
        let mut vincular=|g:u64|{
            let ruta=format!("{r}/{g}/acciones");
            post(&format!("{ruta}/entidad"),json!({"id_empresa":filial,"participacion":"80","desde":"2026-01-01"}),200);
            let gasto=db.exec_first::<u64,_>("SELECT id FROM co_consolidacion_cuentas WHERE id_grupo=? AND codigo='510'",(g,)).unwrap().unwrap();
            (ruta,gasto)
        };
        let usd=grupo("USD");
        let (act,gasto)=vincular(usd);
        crear_cierre(usd,1,422);
        post(&format!("{act}/mapear"),json!({"id_empresa":ajena,"id_cuenta":a[5],"id_consolidada":gasto}),422);
        post(&format!("{act}/mapear"),json!({"id_empresa":filial,"id_cuenta":f[5],"id_consolidada":gasto}),200);
        let conciliar=|act:&str,linea_debe,linea_haber,monto:&str,n,status|{
            post(&format!("{act}/conciliar"),json!({"id_linea_debe":linea_debe,"id_linea_haber":linea_haber,"importe_usd":monto,"fecha":"2026-02-05","concepto":"Conciliación de prueba","clave_operacion":clave(n)}),status)
        };
        conciliar(&act,fuera.1,compra.2,"10",2,422);
        let eliminacion=id(conciliar(&act,venta.1,compra.2,"60",3,200));
        assert_eq!(id(conciliar(&act,venta.1,compra.2,"60",3,200)),eliminacion);
        conciliar(&act,venta.1,compra.2,"41",4,422);
        conciliar(&act,venta.1,compra.2,"40",4,200);
        conciliar(&act,compra.1,venta.2,"100",5,200);
        let rev=json!({"id_ajuste":eliminacion,"fecha":"2026-02-06","concepto":"Reversión de prueba","clave_operacion":clave(6)});
        let id_reversa=id(post(&format!("{act}/revertir"),rev.clone(),200));
        assert_eq!(id(post(&format!("{act}/revertir"),rev,200)),id_reversa);
        post(&format!("{act}/conciliar"),json!({"id_linea_debe":venta.1,"id_linea_haber":compra.2,"importe_usd":"60","fecha":"2026-02-06","concepto":"Conciliación de prueba","clave_operacion":clave(7)}),200);
        let cierre=id(crear_cierre(usd,8,200));assert_eq!(id(crear_cierre(usd,8,200)),cierre);
        let ruta_cierre=format!("{r}/{usd}/cierres/{cierre}");
        let reporte=get(&ruta_cierre);
        assert_eq!(reporte["situacion"]["activos"],165_000);
        assert_eq!(reporte["situacion"]["pasivos"],0);
        assert_eq!(reporte["situacion"]["diferencia"],0);
        assert_eq!(reporte["situacion"]["patrimonio"],165_000);
        assert_eq!(reporte["situacion"]["participacion_no_controladora"],9000);
        assert_eq!(reporte["resultados"]["ingresos"],20_000);
        assert_eq!(reporte["resultados"]["gastos"],5000);
        assert_eq!(reporte["resultados"]["resultado"],15_000);
        assert_eq!(reporte["resultados"]["participacion_no_controladora"],-1000);
        assert_eq!(reporte["flujo"]["apertura"],150_000);
        assert_eq!(reporte["flujo"]["cierre"],165_000);
        assert_eq!(reporte["flujo"]["conversion"],0);
        assert_eq!(reporte["comprobacion"]["diferencia"],0);
        let pagina=pedir("GET",&format!("{r}/{usd}"),&sesion,"","text/html",200);assert!(pagina.contains("Conciliación y eliminaciones intercompañía"));
        assert!(pedir("GET",&ruta_cierre,&sesion,"","text/html",200).contains("Estado de cambios en el patrimonio"));
        pedir("GET",&ruta_cierre,&no_global,"","application/json",403);
        let exportado=pedir("GET",&format!("{ruta_cierre}/exportar"),&sesion,"","text/csv",200);
        assert!(exportado.contains("Tasa apertura/movimiento/cierre"));assert!(exportado.contains(&format!("{}/{}",venta.0,venta.1)));
        post(&format!("{ruta_cierre}/publicar"),json!({}),200);
        assert_eq!(get(&ruta_cierre)["estado"],"publicado");
        let eur=grupo("EUR");let (ac_eur,gasto_eur)=vincular(eur);
        post(&format!("{ac_eur}/mapear"),json!({"id_empresa":filial,"id_cuenta":f[5],"id_consolidada":gasto_eur}),200);
        crear_cierre(eur,10,422);
        for (fecha,tasa) in [("2026-01-01","0.8"),("2026-01-31","0.9"),("2026-02-05","0.85"),("2026-02-08","0.9"),("2026-02-09","0.9"),("2026-02-28","0.95")]{
            post(&format!("{ac_eur}/tasa"),json!({"fecha":fecha,"tasa":tasa,"fuente":"Cotización descartable"}),200);
        }
        conciliar(&ac_eur,venta.1,compra.2,"100",11,200);
        conciliar(&ac_eur,compra.1,venta.2,"100",12,200);
        let cierre=id(crear_cierre(eur,13,200));let ruta_eur=format!("{r}/{eur}/cierres/{cierre}");
        let convertido=get(&ruta_eur);
        assert_eq!(convertido["situacion"]["activos"],156_750);
        assert_eq!(convertido["situacion"]["pasivos"],0);
        assert_eq!(convertido["situacion"]["diferencia"],0);
        assert_eq!(convertido["situacion"]["patrimonio"],156_750);
        assert_eq!(convertido["resultados"]["resultado"],13_500);
        assert_eq!(convertido["flujo"]["apertura"],135_000);
        assert_eq!(convertido["flujo"]["cierre"],156_750);
        assert_eq!(convertido["flujo"]["conversion"],8250);
        assert_eq!(convertido["patrimonio"]["conversion_acumulada"],23_250);
        post(&format!("{ruta_eur}/publicar"),json!({}),200);
        let borrador=id(crear_cierre(usd,14,200));let borrador=format!("{r}/{usd}/cierres/{borrador}");
        let ajustes:Vec<(u64,String)>=db.exec("SELECT id,codigo FROM co_consolidacion_cuentas WHERE id_grupo=? AND codigo IN ('410','510') ORDER BY codigo",(usd,)).unwrap();
        let partida=|debe:&str,haber:&str,c|json!({"id_cuenta":c,"debe":debe,"haber":haber});
        post(&format!("{act}/ajuste"),json!({"tipo":"reclasificacion","fecha":"2026-02-09","concepto":"Prueba manual","clave_operacion":clave(15),"partidas":[partida("1","0",ajustes[0].0),partida("0","2",ajustes[1].0)]}),422);
        post(&format!("{act}/ajuste"),json!({"tipo":"reclasificacion","fecha":"2026-02-09","concepto":"Prueba manual","clave_operacion":clave(15),"partidas":[partida("1","0",ajustes[0].0),partida("0","1",ajustes[1].0)]}),200);
        post(&format!("{borrador}/publicar"),json!({}),409);
        assert_eq!(get(&ruta_cierre)["resultados"]["ingresos"],20_000);
        let nuevo=id(crear_cierre(usd,16,200));
        assert_eq!(get(&format!("{r}/{usd}/cierres/{nuevo}"))["resultados"]["ingresos"],19_900);
        let (n,debe,haber):(u64,u64,u64)=db.exec_first("SELECT COUNT(DISTINCT a.id),SUM(l.debe),SUM(l.haber) FROM co_asientos a JOIN co_lineas l ON l.id_empresa=a.id_empresa AND l.id_asiento=a.id WHERE a.id_empresa IN (?,?)",(matriz,filial)).unwrap().unwrap();
        assert_eq!(n,6);assert_eq!(debe,haber);assert_eq!(debe,195_000);
    }).await.unwrap();
    servidor.abort();
}

#[tokio::test]
#[ignore = "requiere PostgreSQL local descartable aitrol_pruebas"]
async fn almacenes_lotes_series_y_kardex_en_postgresql() {
    use serde_json::{Value,json};
    let perfil=std::env::var_os("AITROL_PRUEBA_PERFIL_POSTGRES").unwrap();
    let valores:HashMap<_,_>=dotenvy::from_path_iter(perfil).unwrap().map(Result::unwrap).collect();
    assert_eq!(valores["DB_HOST"],"127.0.0.1");assert_eq!(valores["DB_DATABASE"],"aitrol_pruebas");
    let base=configurar_base(&valores).unwrap();let mut db=Conexion::abrir(base.clone()).unwrap();
    assert_eq!(db.exec_first::<String,_>("SELECT current_database()",()).unwrap().as_deref(),Some("aitrol_pruebas"));
    let pid=u64::from(std::process::id());
    let empresa=|db:&mut Conexion,n|insertar_id(db,"INSERT INTO erp_empresas(ruc,razon_social,direccion,configuracion_inicial_pendiente) VALUES (?,'Almacenes descartables','Matriz',FALSE)",(format!("5{:09}001",pid*10+n),)).unwrap();
    let e=empresa(&mut db,1);let externa=empresa(&mut db,2);
    let usuario=|db:&mut Conexion,e,id,admin|insertar_id(db,"INSERT INTO users(id_empresa,name,email,password,is_admin,activo) VALUES (?,'Usuario almacén',?,'prueba',?,TRUE)",(e,format!("wms-{e}-{id}@example.invalid"),admin)).unwrap();
    let admin=usuario(&mut db,e,1,true);let ajeno=usuario(&mut db,externa,2,true);let lector=usuario(&mut db,e,3,false);
    let sucursal=|db:&mut Conexion,e|insertar_id(db,"INSERT INTO erp_sucursales(id_empresa,codigo,nombre,establecimiento_sri,punto_emision_sri) VALUES (?,'M','Matriz','001','001')",(e,)).unwrap();
    let matriz=sucursal(&mut db,e);sucursal(&mut db,externa);
    let (hoy,anio)=crate::modulos::panel::infraestructura::fecha(&mut db).unwrap();
    let inicio=format!("{anio}-01-01");let fin=format!("{anio}-12-31");
    insertar_id(&mut db,"INSERT INTO co_periodos(id_empresa,nombre,desde,hasta) VALUES (?,'Actual',?,?)",(e,&inicio,&fin)).unwrap();
    let cuenta=|db:&mut Conexion,codigo:&str,clase:&str|insertar_id(db,"INSERT INTO co_cuentas(id_empresa,codigo,nombre,clase,auxiliar,activo,efectivo) VALUES (?,?,?,?,TRUE,TRUE,FALSE)",(e,codigo,codigo,clase)).unwrap();
    let inventario=cuenta(&mut db,"131","activo");let gasto=cuenta(&mut db,"510","gasto");let cxc=cuenta(&mut db,"120","activo");let cxp=cuenta(&mut db,"210","pasivo");let ingreso=cuenta(&mut db,"410","ingreso");
    db.exec_drop("INSERT INTO co_integraciones(id_empresa,activa,fecha_inicio,reglas,tesoreria) VALUES (?,TRUE,?,?,?)",(e,&inicio,json!({"inventario":inventario,"ajustes_inventario":gasto,"compras":gasto,"ventas":ingreso,"clientes":cxc,"proveedores":cxp,"costo_ventas":gasto}).to_string(),"{}")).unwrap();
    let bodega=|db:&mut Conexion,codigo|insertar_id(db,"INSERT INTO inv_bodegas(id_empresa,id_sucursal,codigo,nombre,activo) VALUES (?,?,?,?,TRUE)",(e,matriz,codigo,codigo)).unwrap();
    let b=bodega(&mut db,"B-1");let destino=bodega(&mut db,"B-2");
    db.exec_drop("UPDATE inv_bodegas SET es_principal=TRUE WHERE id_empresa=? AND id=?",(e,b)).unwrap();
    let producto=|db:&mut Conexion,codigo|insertar_id(db,"INSERT INTO inv_productos(id_empresa,codigo,nombre,unidad,tipo_producto,iva_codigo,cuentas,activo) VALUES (?,?,?,'UN','producto',0,?,TRUE)",(e,codigo,codigo,json!({"inventario":inventario,"costo_ventas":gasto}).to_string())).unwrap();
    let lote=producto(&mut db,"LOTE-WMS");let serie=producto(&mut db,"SERIE-WMS");
    db.exec_drop("UPDATE inv_productos SET stock_minimo=2000 WHERE id_empresa=? AND id=?",(e,lote)).unwrap();
    let persona=insertar_id(&mut db,"INSERT INTO personas(id_tipo_identificacion,identificacion,nombre) VALUES (2,?,'Contraparte WMS')",(format!("5{:09}001",pid*10+3),)).unwrap();
    let cliente=insertar_id(&mut db,"INSERT INTO erp_clientes(id_empresa,id_persona,activo) VALUES (?,?,TRUE)",(e,persona)).unwrap();
    let proveedor=insertar_id(&mut db,"INSERT INTO erp_proveedores(id_empresa,id_persona,tipo_identificacion,identificacion,nombre,activo) VALUES (?,?,'ruc',?,'Proveedor WMS',TRUE)",(e,persona,format!("5{:09}001",pid*10+3))).unwrap();
    drop(db);
    let mut estado=pruebas::estado_prueba();estado.base=base.clone();
    let cookie=|usuario|emitir_sesion(&estado,&HeaderMap::new(),usuario,false).headers()[header::SET_COOKIE].to_str().unwrap().split(';').next().unwrap().to_owned();
    let sesion=cookie(admin);let sesion_ajena=cookie(ajeno);let sesion_lector=cookie(lector);
    let app=crate::modulos::inventarios::rutas().merge(crate::modulos::comercial::http::rutas()).merge(crate::modulos::contabilidad::rutas()).merge(crate::modulos::clientes::http::rutas()).with_state(estado);
    let socket=tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();let direccion=socket.local_addr().unwrap();
    let servidor=tokio::spawn(async move{axum::serve(socket,app).await.unwrap()});
    tokio::task::spawn_blocking(move||{
        let mut db=Conexion::abrir(base).unwrap();
        let pedir=|metodo:&str,ruta:&str,sesion:&str,cuerpo:&str,acepta:&str,status:u16|{
            let mut tcp=std::net::TcpStream::connect(direccion).unwrap();tcp.set_read_timeout(Some(Duration::from_secs(40))).unwrap();
            write!(tcp,"{metodo} {ruta} HTTP/1.1\r\nHost: 127.0.0.1:8083\r\nOrigin: http://127.0.0.1:8083\r\nCookie: {sesion}\r\nAccept: {acepta}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{cuerpo}",cuerpo.len()).unwrap();
            let mut r=String::new();tcp.read_to_string(&mut r).unwrap();assert!(r.starts_with(&format!("HTTP/1.1 {status} ")),"{metodo} {ruta}: {r:.2500}");r.split_once("\r\n\r\n").unwrap().1.to_owned()
        };
        let post=|ruta:&str,d:Value,status|{let cuerpo=pedir("POST",ruta,&sesion,&d.to_string(),"application/json",status);serde_json::from_str::<Value>(&cuerpo).unwrap_or_default()};
        let get=|ruta:&str|serde_json::from_str::<Value>(&pedir("GET",ruta,&sesion,"","application/json",200)).unwrap();
        let clave=|n:u16|format!("3d595c91-2154-48aa-90bd-c45a2283{n:04}");
        let w="/inventarios/wms";
        let inv="/inventarios/movimientos";
        let id=|r:Value|r["data"]["id"].as_u64().unwrap();
        let mover=|tipo:&str,producto,cantidad:&str,n,status|post(inv,json!({"tipo":tipo,"id_producto":producto,"id_bodega":b,"cantidad":cantidad,"costo_unitario":if tipo=="entrada"{"2.50"}else{""},"motivo":"Movimiento descartable","clave_operacion":clave(n)}),status);
        mover("entrada",lote,"5",1,201);
        let activar=json!({"id_producto":lote,"modo":"lote"});
        post(&format!("{w}/productos"),activar.clone(),201);
        post(&format!("{w}/productos"),activar,200);
        post(&format!("{w}/productos"),json!({"id_producto":lote,"modo":"serie"}),409);
        let recibos=get(&format!("{w}?vista=pendientes"));
        let apertura=recibos["data"][0]["id"].as_u64().unwrap();
        assert_eq!(recibos["data"][0]["saldo"],5000);
        pedir("GET",&format!("{w}/pendientes/{apertura}"),&sesion_ajena,"","application/json",404);
        pedir("GET",w,&sesion_lector,"","application/json",403);
        mover("salida",lote,"1",2,409);
        let ubicar=|bodega,codigo:&str,tipo:&str|id(post(&format!("{w}/ubicaciones"),json!({"id_bodega":bodega,"codigo":codigo,"nombre":codigo,"tipo":tipo}),201));
        let a=ubicar(b,"A-01","almacen");let q=ubicar(b,"Q-01","cuarentena");let d=ubicar(destino,"D-01","almacen");
        let asignar=|pendiente,ubicacion,codigo:&str,caducidad:&str,cantidad:&str,n,status|post(&format!("{w}/pendientes/{pendiente}"),json!({"id_ubicacion":ubicacion,"codigo":codigo,"caducidad":caducidad,"cantidad":cantidad,"clave_operacion":clave(n)}),status);
        let temprano=format!("{}-12-31",anio+1);let tardio=format!("{}-12-31",anio+2);
        asignar(apertura,d,"L-A",&temprano,"2",3,422);
        let l_tardio=id(asignar(apertura,a,"L-B",&tardio,"2",4,201));
        assert_eq!(id(asignar(apertura,a,"L-B",&tardio,"2",4,200)),l_tardio);
        asignar(apertura,a,"L-A",&temprano,"2",5,201);asignar(apertura,a,"L-C","2000-01-01","1",6,201);
        let conciliar=||get(&format!("{w}?q=LOTE-WMS"))["data"].as_array().unwrap().clone();
        let saldo=conciliar();assert_eq!(saldo[0]["kardex"],5000);assert_eq!(saldo[0]["disponible"],4000);assert_eq!(saldo[0]["diferencia"],0);
        let fisico=get(&format!("{w}?vista=existencias&q=LOTE-WMS"))["data"].as_array().unwrap().clone();
        let primero=fisico.iter().find(|f|f["codigo"]=="L-A").unwrap();
        let traza=primero["id_traza"].as_u64().unwrap();let local=primero["id"].as_u64().unwrap();
        let trasladar=json!({"id_ubicacion":q,"cantidad":"2","motivo":"Control de calidad","clave_operacion":clave(7)});
        post(&format!("{w}/existencias/{local}"),trasladar.clone(),201);
        post(&format!("{w}/existencias/{local}"),trasladar,200);
        assert_eq!(conciliar()[0]["disponible"],2000);
        let aislado=get(&format!("{w}?vista=existencias&q=Q-01"))["data"][0]["id"].as_u64().unwrap();
        post(&format!("{w}/existencias/{aislado}"),json!({"id_ubicacion":a,"cantidad":"2","motivo":"Calidad conforme","clave_operacion":clave(8)}),201);
        post(&format!("{w}/trazas/{traza}"),json!({"estado":"bloqueada","motivo":"Inspección"}),200);
        mover("salida",lote,"3",9,409);
        assert_eq!(conciliar()[0]["kardex"],5000);
        post(&format!("{w}/trazas/{traza}"),json!({"estado":"disponible","motivo":"Liberación"}),200);
        let venta=id(post("/ventas/documentos",json!({"id_tercero":cliente,"fecha":hoy,"forma_pago":"20","lineas":[{"id_producto":lote,"id_bodega":b,"cantidad":"2.5","precio":"5","iva_codigo":0,"descuento":"0"}]}),201));
        let operacion_venta:u64=db.exec_first("SELECT id_operacion FROM com_lineas WHERE id_empresa=? AND id_documento=?",(e,venta)).unwrap().unwrap();
        let lotes:Vec<(String,i64)>=db.exec("SELECT t.codigo,m.variacion FROM inv_wms_movimientos m JOIN inv_wms_existencias x ON x.id_empresa=m.id_empresa AND x.id=m.id_existencia JOIN inv_wms_trazas t ON t.id_empresa=x.id_empresa AND t.id=x.id_traza WHERE m.id_empresa=? AND m.id_operacion=? ORDER BY m.id",(e,operacion_venta)).unwrap();
        assert_eq!(lotes,[("L-A".into(),-2000),("L-B".into(),-500)]);
        post(&format!("/ventas/documentos/{venta}/anular"),json!({"motivo":"Devolución de prueba"}),200);
        let devueltos=get(&format!("{w}?vista=pendientes&q=LOTE-WMS"))["data"].as_array().unwrap().clone();
        assert_eq!(devueltos.len(),2);assert_eq!(conciliar()[0]["pendiente"],2500);
        for (f,n) in devueltos.iter().zip(10..){asignar(f["id"].as_u64().unwrap(),a,f["codigo"].as_str().unwrap(),f["caducidad"].as_str().unwrap(),if f["saldo"]==2000{"2"}else{"0.5"},n,201);}
        assert_eq!(conciliar()[0]["disponible"],4000);
        let compra=id(post("/compras/documentos",json!({"id_tercero":proveedor,"numero":"WMS-COMPRA-1","id_bodega":b,"fecha":hoy,"forma_pago":"20","lineas":[{"id_producto":lote,"cantidad":"1","precio":"2.50","tasa":"0"}]}),201));
        assert_eq!(conciliar()[0]["pendiente"],1000);assert_eq!(conciliar()[0]["kardex"],6000);
        post(&format!("/compras/documentos/{compra}/anular"),json!({"motivo":"Reversa de compra pendiente"}),200);
        assert_eq!(conciliar()[0]["kardex"],5000);assert_eq!(conciliar()[0]["pendiente"],0);
        let transferencia=id(post(inv,json!({"tipo":"transferencia","id_producto":lote,"id_bodega":b,"id_bodega_destino":destino,"cantidad":"1","motivo":"Traslado exacto","clave_operacion":clave(12)}),201));
        let p=get(&format!("{w}?vista=pendientes&q=LOTE-WMS"))["data"][0].clone();
        assert_eq!(p["codigo"],"L-A");assert_eq!(p["en_transito"],true);
        asignar(p["id"].as_u64().unwrap(),d,"L-A",&temprano,"1",13,409);
        post(&format!("{inv}/{transferencia}/recepcion"),json!({"estado_recepcion":"conforme"}),200);
        asignar(p["id"].as_u64().unwrap(),d,"L-A",&temprano,"1",13,201);
        post(&format!("{inv}/{transferencia}/reversion"),json!({"alcance":"total","motivo":"Devolver original","clave_operacion":clave(14)}),200);
        let p=get(&format!("{w}?vista=pendientes&q=LOTE-WMS"))["data"][0].clone();assert_eq!(p["codigo"],"L-A");assert_eq!(p["id_bodega"],b);
        asignar(p["id"].as_u64().unwrap(),a,"L-A",&temprano,"1",15,201);
        let saldos=conciliar();assert!(saldos.iter().all(|r|r["diferencia"]==0));assert_eq!(saldos.iter().map(|r|r["kardex"].as_u64().unwrap()).sum::<u64>(),5000);
        post(&format!("{w}/productos"),json!({"id_producto":serie,"modo":"serie"}),201);
        mover("entrada",serie,"0.5",16,409);
        mover("entrada",serie,"2",17,201);
        let p=get(&format!("{w}?vista=pendientes&q=SERIE-WMS"))["data"][0]["id"].as_u64().unwrap();
        asignar(p,a,"SER-001","","1",18,201);
        asignar(p,a,"SER-001","","1",19,422);
        asignar(p,a,"SER-002","","1",19,201);
        mover("salida",serie,"0.5",20,409);
        mover("salida",serie,"1",21,201);
        assert_eq!(get(&format!("{w}?q=SERIE-WMS"))["data"][0]["disponible"],1000);
        assert!(pedir("GET",&format!("{w}?vista=existencias"),&sesion,"","text/html",200).contains("Lotes y series"));
        let historial=get(&format!("{w}/trazas/{traza}"));
        assert!(historial["movimientos"].as_array().unwrap().len()>=8);
        let pedidos=format!("{w}/pedidos");
        let pedido_datos=json!({"id_cliente":cliente,"id_bodega":b,"fecha":hoy,"clave_operacion":clave(30)});
        let pedido=id(post(&pedidos,pedido_datos.clone(),201));
        assert_eq!(id(post(&pedidos,pedido_datos,200)),pedido);
        let ruta=format!("{pedidos}/{pedido}");
        pedir("GET",&ruta,&sesion_ajena,"","application/json",404);
        let partida=json!({"id_producto":lote,"cantidad":"3.5","precio":"4","clave_operacion":clave(31)});
        let partida_lote=id(post(&format!("{ruta}/partidas"),partida.clone(),201));
        assert_eq!(id(post(&format!("{ruta}/partidas"),partida,200)),partida_lote);
        post(&format!("{ruta}/partidas"),json!({"id_producto":serie,"cantidad":"1","precio":"10","clave_operacion":clave(32)}),201);
        post(&format!("{ruta}/confirmar"),json!({"motivo":"Pedido aprobado"}),200);
        let reserva_datos=json!({"clave_operacion":clave(33)});
        let evento_reserva=id(post(&format!("{ruta}/reservar"),reserva_datos.clone(),201));
        assert_eq!(id(post(&format!("{ruta}/reservar"),reserva_datos,200)),evento_reserva);
        assert_eq!(conciliar().iter().find(|f|f["id_bodega"]==b).unwrap()["reservada"],3500);
        assert_eq!(conciliar().iter().find(|f|f["id_bodega"]==b).unwrap()["disponible"],500);
        assert_eq!(get("/inventarios/reposicion?q=LOTE-WMS")["data"][0]["existencia"],500);
        mover("salida",lote,"1",34,409);
        mover("salida",serie,"1",35,409);
        let lista=get(&ruta)["reservas"].as_array().unwrap().clone();
        let r=lista.first().unwrap();let reserva=r["id"].as_u64().unwrap();
        let recoger=format!("{ruta}/reservas/{reserva}/recoger");
        let n=r["cantidad"].as_u64().unwrap();
        let unidad=|n:u64|format!("{}.{:03}",n/1000,n%1000);
        post(&recoger,json!({"escaneo":"EQUIVOCADO","ubicacion":r["ubicacion"],"cantidad":unidad(n),"clave_operacion":clave(36)}),422);
        let recogida=json!({"escaneo":r["traza"],"ubicacion":r["ubicacion"],"cantidad":unidad(n),"clave_operacion":clave(36)});
        let registro=id(post(&recoger,recogida.clone(),201));assert_eq!(id(post(&recoger,recogida,200)),registro);
        let paquete_datos=json!({"codigo":"PK-001","lineas":[{"id_reserva":reserva,"cantidad":unidad(n)}],"clave_operacion":clave(37)});
        let paquete=id(post(&format!("{ruta}/paquetes"),paquete_datos.clone(),201));
        assert_eq!(id(post(&format!("{ruta}/paquetes"),paquete_datos,200)),paquete);
        let despacho_datos=json!({"forma_pago":"20","plazo_dias":0,"clave_operacion":clave(38)});
        let despacho=format!("{ruta}/paquetes/{paquete}/despachar");
        let factura=id(post(&despacho,despacho_datos.clone(),201));assert_eq!(id(post(&despacho,despacho_datos,200)),factura);
        assert_eq!(get(&ruta)["partidas"][0]["entregada"],n);
        let cantidad_despachada:u64=db.exec_first("SELECT despachada FROM inv_wms_reservas WHERE id_empresa=? AND id=?",(e,reserva)).unwrap().unwrap();assert_eq!(cantidad_despachada,n);
        assert_eq!(db.exec_first::<u64,_>("SELECT COUNT(*) FROM inv_wms_movimientos WHERE id_empresa=? AND id_reserva=? AND tipo='despacho'",(e,reserva)).unwrap(),Some(1));
        assert_eq!(db.exec_first::<u64,_>("SELECT COUNT(*) FROM co_asientos WHERE id_empresa=? AND origen='comercial.documento' AND id_origen=?",(e,factura)).unwrap(),Some(1));
        post(&format!("/ventas/documentos/{factura}/anular"),json!({"motivo":"Despacho devuelto"}),200);
        assert_eq!(get(&ruta)["partidas"][0]["entregada"],0);
        let retorno=get(&format!("{w}?vista=pendientes&q=LOTE-WMS"))["data"][0].clone();
        asignar(retorno["id"].as_u64().unwrap(),a,retorno["codigo"].as_str().unwrap(),retorno["caducidad"].as_str().unwrap(),&unidad(retorno["saldo"].as_u64().unwrap()),39,201);
        post(&format!("{ruta}/reservar"),json!({"clave_operacion":clave(40)}),201);
        let activas=get(&ruta)["reservas"].as_array().unwrap().clone();
        let mut lineas=Vec::new();
        for (r,i) in activas.iter().zip(41..){
            let pendiente=r["cantidad"].as_u64().unwrap()-r["recogida"].as_u64().unwrap()-r["liberada"].as_u64().unwrap();
            if pendiente==0{continue;}
            let reserva=r["id"].as_u64().unwrap();
            post(&format!("{ruta}/reservas/{reserva}/recoger"),json!({"escaneo":r["traza"],"ubicacion":r["ubicacion"],"cantidad":unidad(pendiente),"clave_operacion":clave(i)}),201);
            lineas.push(json!({"id_reserva":reserva,"cantidad":unidad(pendiente)}));
        }
        let paquete=id(post(&format!("{ruta}/paquetes"),json!({"codigo":"PK-002","lineas":lineas,"clave_operacion":clave(60)}),201));
        post(&format!("{ruta}/paquetes/{paquete}/anular"),json!({"motivo":"Volver a empacar"}),200);
        let paquete=id(post(&format!("{ruta}/paquetes"),json!({"codigo":"PK-003","lineas":lineas,"clave_operacion":clave(61)}),201));
        let factura_final=id(post(&format!("{ruta}/paquetes/{paquete}/despachar"),json!({"forma_pago":"20","plazo_dias":0,"clave_operacion":clave(62)}),201));
        assert_ne!(factura_final,factura);
        let resultado=get(&ruta);assert_eq!(resultado["partidas"][0]["entregada"],3500);assert_eq!(resultado["partidas"][1]["entregada"],1000);
        assert_eq!(resultado["partidas"][0]["reservada"],0);
        post(&format!("{ruta}/cancelar"),json!({"motivo":"Pedido completado"}),409);
        let quote=id(post("/ventas/cotizaciones",json!({"numero":"COT-WMS-1","id_tercero":cliente,"fecha":hoy,"lineas":[{"id_producto":lote,"cantidad":"0.5","precio":"4","tasa":"0"}]}),201));
        let segundo=id(post(&pedidos,json!({"id_cotizacion":quote,"id_bodega":b,"fecha":hoy,"clave_operacion":clave(63)}),201));
        let segunda_ruta=format!("{pedidos}/{segundo}");
        assert_eq!(get(&segunda_ruta)["partidas"][0]["cantidad"],500);
        post(&format!("/ventas/cotizaciones/{quote}/anular"),json!({"motivo":"Existe pedido"}),409);
        post(&format!("{segunda_ruta}/confirmar"),json!({"motivo":"Confirmar"}),200);
        post(&format!("{segunda_ruta}/reservar"),json!({"clave_operacion":clave(64)}),201);
        post(&format!("{segunda_ruta}/cancelar"),json!({"motivo":"Cliente canceló"}),200);
        post(&format!("/ventas/cotizaciones/{quote}/anular"),json!({"motivo":"Pedido cancelado"}),200);
        assert_eq!(conciliar().iter().find(|f|f["id_bodega"]==b).unwrap()["disponible"],500);
        assert!(pedir("GET",&ruta,&sesion,"","text/html",200).contains("Empaque y despacho"));
        let conteos=format!("{w}/conteos");
        let alta_conteo=json!({"id_bodega":b,"id_ubicacion":a,"motivo":"Conteo físico semanal","clave_operacion":clave(70)});
        let conteo=id(post(&conteos,alta_conteo.clone(),201));assert_eq!(id(post(&conteos,alta_conteo,200)),conteo);
        let ruta_conteo=format!("{conteos}/{conteo}");
        pedir("GET",&ruta_conteo,&sesion_ajena,"","application/json",404);
        let lineas=get(&ruta_conteo)["lineas"].as_array().unwrap().clone();assert_eq!(lineas.len(),2);
        let mut linea_b=0;
        for linea in &lineas{
            let cantidad=if linea["traza"]=="L-C"{"0"}else{assert_eq!(linea["traza"],"L-B");linea_b=linea["id"].as_u64().unwrap();"1.5"};
            post(&format!("{ruta_conteo}/lineas/{}",linea["id"]),json!({"cantidad":cantidad}),200);
        }
        let posicion=get(&format!("{w}?vista=existencias&q=L-B"))["data"].as_array().unwrap().iter().find(|r|r["id_bodega"]==b&&r["cantidad"]==500).unwrap()["id"].as_u64().unwrap();
        post(&format!("{w}/existencias/{posicion}"),json!({"id_ubicacion":q,"cantidad":"0.5","motivo":"Movimiento durante el conteo","clave_operacion":clave(71)}),201);
        let en_cuarentena=get(&format!("{w}?vista=existencias&q=Q-01"))["data"][0]["id"].as_u64().unwrap();
        post(&format!("{w}/existencias/{en_cuarentena}"),json!({"id_ubicacion":a,"cantidad":"0.5","motivo":"Retorno de posición","clave_operacion":clave(72)}),201);
        post(&format!("{ruta_conteo}/aprobar"),json!({"motivo":"Referencia desactualizada"}),409);
        post(&format!("{ruta_conteo}/lineas/{linea_b}/refrescar"),json!({"motivo":"Recontar por movimiento"}),200);
        post(&format!("{ruta_conteo}/lineas/{linea_b}"),json!({"cantidad":"1.5"}),200);
        for _ in 0..2{post(&format!("{ruta_conteo}/aprobar"),json!({"motivo":"Conteo conciliado"}),200);}
        let contadas=get(&ruta_conteo)["lineas"].as_array().unwrap().clone();
        assert!(contadas.iter().all(|l|l["id_operacion"].is_u64()&&l["id_asiento"].is_u64()));
        assert_eq!(conciliar().iter().find(|r|r["id_bodega"]==b).unwrap()["disponible"],1500);
        for _ in 0..2{post(&format!("{ruta_conteo}/revertir"),json!({"motivo":"Revertir diferencias del conteo"}),200);}
        assert_eq!(conciliar().iter().find(|r|r["id_bodega"]==b).unwrap()["disponible"],500);
        let revertidas=get(&ruta_conteo)["lineas"].as_array().unwrap().clone();
        for l in &revertidas{
            let asiento=l["id_asiento"].as_u64().unwrap();let reversa=l["id_asiento_reversa"].as_u64().unwrap();
            assert_eq!(db.exec_first::<u64,_>("SELECT id_reversa_de FROM co_asientos WHERE id_empresa=? AND id=?",(e,reversa)).unwrap(),Some(asiento));
        }
        let encontrado=id(post(&conteos,json!({"id_bodega":b,"id_ubicacion":q,"motivo":"Inspección de cuarentena","clave_operacion":clave(73)}),201));
        let ruta_encontrado=format!("{conteos}/{encontrado}");
        let nueva_linea=id(post(&format!("{ruta_encontrado}/encontrado"),json!({"id_producto":serie,"id_ubicacion":q,"codigo":"SER-ENCONTRADA"}),201));
        post(&format!("{ruta_encontrado}/lineas/{nueva_linea}"),json!({"cantidad":"1","costo_unitario":"2.50"}),200);
        post(&format!("{ruta_encontrado}/aprobar"),json!({"motivo":"Unidad localizada"}),200);
        let seriales=get(&format!("{w}?q=SERIE-WMS"));assert_eq!(seriales["data"][0]["kardex"],1000);assert_eq!(seriales["data"][0]["disponible"],0);
        post(&format!("{ruta_encontrado}/revertir"),json!({"motivo":"Corrección conteo de prueba"}),200);
        assert_eq!(get(&format!("{w}?q=SERIE-WMS"))["data"][0]["kardex"],0);
        assert!(pedir("GET",&ruta_conteo,&sesion,"","text/html",200).contains("Conteo físico"));
        // La última revisión pasa a almacén una sola vez y conserva la trazabilidad hasta cartera.
        let op=id(post("/clientes/crm",json!({"titulo":"Pedido CRM","id_cliente":cliente,"importe":"2.00"}),201));
        let crm=format!("/clientes/crm/{op}");
        let cotizar=format!("{crm}/cotizaciones");
        let propuesta=|n:u64|json!({"clave_operacion":format!("{n:032x}"),"fecha":hoy,"valida_hasta":hoy,"lineas":[{"id_producto":lote,"cantidad":"0.5","precio":"4","tasa":"0"}]});
        let anterior=id(post(&cotizar,propuesta(100),201));
        let doc=id(post(&cotizar,propuesta(101),201));
        let crear=|cot:u64,n:u16|json!({"id_cotizacion":cot,"id_bodega":b,"fecha":hoy,"clave_operacion":clave(n)});
        post(&pedidos,crear(anterior,100),422);
        let previa=format!("{pedidos}/crear?id_cotizacion={doc}");
        assert!(pedir("GET",&previa,&sesion,"","text/html",200).contains("Productos de la cotización"));
        pedir("GET",&previa,&sesion_ajena,"","application/json",422);
        assert_eq!(get(&crm)["cotizaciones"][0]["puede_crear_pedido"],true);
        let pedido_crm=id(post(&pedidos,crear(doc,101),201));
        assert_eq!(id(post(&pedidos,crear(doc,101),200)),pedido_crm);
        post(&pedidos,crear(doc,102),422);
        post(&cotizar,propuesta(102),409);
        let ruta_crm=format!("{pedidos}/{pedido_crm}");
        assert!(!pedir("GET",&crm,&sesion,"","text/html",200).contains("Nueva cotización"));
        pedir("GET",&format!("{cotizar}/crear"),&sesion,"","application/json",409);
        db.exec_drop("UPDATE crm_cotizaciones SET valida_hasta=CAST(? AS DATE)-1 WHERE id_empresa=? AND id_documento=?",(&hoy,e,doc)).unwrap();
        post(&format!("{ruta_crm}/confirmar"),json!({"motivo":"Revisión caducada"}),422);
        db.exec_drop("UPDATE crm_cotizaciones SET valida_hasta=CAST(? AS DATE) WHERE id_empresa=? AND id_documento=?",(&hoy,e,doc)).unwrap();
        post(&format!("{ruta_crm}/confirmar"),json!({"motivo":"Aceptación del cliente"}),200);
        post(&format!("{ruta_crm}/reservar"),json!({"clave_operacion":clave(103)}),201);
        let reserva_crm=get(&ruta_crm)["reservas"][0].clone();
        let reserva_id=reserva_crm["id"].as_u64().unwrap();
        post(&format!("{ruta_crm}/reservas/{reserva_id}/recoger"),json!({"escaneo":reserva_crm["traza"],"ubicacion":reserva_crm["ubicacion"],"cantidad":"0.5","clave_operacion":clave(104)}),201);
        let paquete_crm=id(post(&format!("{ruta_crm}/paquetes"),json!({"codigo":"PK-CRM","lineas":[{"id_reserva":reserva_id,"cantidad":"0.5"}],"clave_operacion":clave(105)}),201));
        let factura_crm=id(post(&format!("{ruta_crm}/paquetes/{paquete_crm}/despachar"),json!({"forma_pago":"20","plazo_dias":0,"clave_operacion":clave(106)}),201));
        let traza=get(&crm)["cotizaciones"][0]["pedido"].clone();
        assert_eq!(traza["id"],pedido_crm);
        assert_eq!(traza["facturas"][0]["id"],factura_crm);
        assert_eq!(traza["facturas"][0]["saldo"],200);
        assert_eq!(traza["facturas"][0]["cobrado"],0);
        assert!(pedir("GET",&crm,&sesion,"","text/html",200).contains("Saldo USD 2.00"));
        assert_eq!(db.exec_first::<u64,_>("SELECT COUNT(*) FROM co_asientos WHERE id_empresa=? AND origen='comercial.documento' AND id_origen=?",(e,factura_crm)).unwrap(),Some(1));
        let banco=insertar_id(&mut db,"INSERT INTO cb_cuentas(id_empresa,id_sucursal,codigo,nombre,tipo,moneda,saldo) VALUES (?,?,'B','Banco CRM','banco','USD',0)",(e,matriz)).unwrap();
        let efectivo=insertar_id(&mut db,"INSERT INTO co_cuentas(id_empresa,codigo,nombre,clase,auxiliar,activo,efectivo) VALUES (?,'110','Banco CRM','activo',TRUE,TRUE,TRUE)",(e,)).unwrap();
        db.exec_drop("UPDATE co_integraciones SET tesoreria=? WHERE id_empresa=?",(json!({(banco.to_string()):efectivo}).to_string(),e)).unwrap();
        let cobro=format!("/ventas/documentos/{factura_crm}/cobro");
        for (n,importe,pendiente) in [(107,"0.75",125),(108,"1.25",0)] {
            assert!(pedir("GET",&crm,&sesion,"","text/html",200).contains(&cobro));
            post(&cobro,json!({"id_cuenta":banco,"importe":importe,"fecha":hoy,"referencia":format!("Cobro CRM {n}"),"clave_operacion":clave(n)}),200);
            let estado=get(&crm)["cotizaciones"][0]["pedido"]["facturas"][0].clone();
            assert_eq!(estado["saldo"],pendiente);
            assert_eq!(estado["cobrado"],200-pendiente);
        }
        let saldada=pedir("GET",&crm,&sesion,"","text/html",200);
        assert!(saldada.contains("Saldada") && !saldada.contains(&cobro));
        let balance=pedir("GET",&format!("/contabilidad/reportes/balance-financiero?hasta={hoy}"),&sesion,"","text/html",200);
        assert!(balance.contains("Movimientos valorados de inventario"));
        assert!(!balance.contains("operación(es) por revisar sin asiento vinculado"));
        let (debe,haber):(u64,u64)=db.exec_first("SELECT COALESCE(SUM(debe),0),COALESCE(SUM(haber),0) FROM co_lineas WHERE id_empresa=?",(e,)).unwrap().unwrap();
        assert_eq!(debe,haber);assert!(debe>0);
        assert!(db.exec_first::<u64,_>("SELECT COUNT(*) FROM inv_wms_existencias WHERE id_empresa=? AND cantidad<0",(e,)).unwrap()==Some(0));
    }).await.unwrap();
    servidor.abort();
}

#[tokio::test]
#[ignore = "requiere PostgreSQL local descartable aitrol_pruebas"]
async fn proyectos_tareas_presupuestos_y_rentabilidad_en_postgresql() {
    use serde_json::{Value,json};
    let perfil=std::env::var_os("AITROL_PRUEBA_PERFIL_POSTGRES").unwrap();
    let valores:HashMap<_,_>=dotenvy::from_path_iter(perfil).unwrap().map(Result::unwrap).collect();
    assert_eq!(valores["DB_HOST"],"127.0.0.1");assert_eq!(valores["DB_DATABASE"],"aitrol_pruebas");
    let base=configurar_base(&valores).unwrap();let mut db=Conexion::abrir(base.clone()).unwrap();
    assert_eq!(db.exec_first::<String,_>("SELECT current_database()",()).unwrap().as_deref(),Some("aitrol_pruebas"));
    let pid=u64::from(std::process::id());
    let crear_empresa=|db:&mut Conexion,n|insertar_id(db,"INSERT INTO erp_empresas(ruc,razon_social,direccion,configuracion_inicial_pendiente) VALUES (?,'Proyecto descartable','Matriz',FALSE)",(format!("4{:09}001",pid*10+n),)).unwrap();
    let empresa=crear_empresa(&mut db,1);let externa=crear_empresa(&mut db,2);
    let crear_usuario=|db:&mut Conexion,e,id,admin|insertar_id(db,"INSERT INTO users(id_empresa,name,email,password,is_admin,activo) VALUES (?,'Usuario proyecto',?,'prueba',?,TRUE)",(e,format!("proyecto-{e}-{id}@example.invalid"),admin)).unwrap();
    let admin=crear_usuario(&mut db,empresa,1,true);let ajeno=crear_usuario(&mut db,externa,2,true);let lector=crear_usuario(&mut db,empresa,3,false);
    let sucursal=|db:&mut Conexion,e|insertar_id(db,"INSERT INTO erp_sucursales(id_empresa,codigo,nombre,establecimiento_sri,punto_emision_sri) VALUES (?,'M','Matriz','001','001')",(e,)).unwrap();
    let matriz=sucursal(&mut db,empresa);sucursal(&mut db,externa);
    let (hoy,anio)=crate::modulos::panel::infraestructura::fecha(&mut db).unwrap();
    let inicio=format!("{anio}-01-01");let fin=format!("{anio}-12-31");
    insertar_id(&mut db,"INSERT INTO co_periodos(id_empresa,nombre,desde,hasta) VALUES (?,'Actual',?,?)",(empresa,&inicio,&fin)).unwrap();
    let empleado=insertar_id(&mut db,"INSERT INTO rh_empleados(id_empresa,id_sucursal,codigo,nombre,ingreso) VALUES (?,?,'R-01','Colaborador proyecto',?)",(empresa,matriz,&inicio)).unwrap();
    let persona=insertar_id(&mut db,"INSERT INTO personas(id_tipo_identificacion,identificacion,nombre) VALUES (2,?,'Contraparte proyecto')",(format!("4{:09}001",pid*10+3),)).unwrap();
    let cliente=insertar_id(&mut db,"INSERT INTO erp_clientes(id_empresa,id_persona,activo) VALUES (?,?,TRUE)",(empresa,persona)).unwrap();
    let proveedor=insertar_id(&mut db,"INSERT INTO erp_proveedores(id_empresa,id_persona,tipo_identificacion,identificacion,nombre,activo) VALUES (?,?,'ruc',?,'Proveedor proyecto',TRUE)",(empresa,persona,format!("4{:09}001",pid*10+3))).unwrap();
    let cuenta=|db:&mut Conexion,codigo:&str,clase:&str,efectivo|insertar_id(db,"INSERT INTO co_cuentas(id_empresa,codigo,nombre,clase,auxiliar,activo,efectivo) VALUES (?,?,?,?,TRUE,TRUE,?)",(empresa,codigo,codigo,clase,efectivo)).unwrap();
    let gasto=cuenta(&mut db,"510","gasto",false);let gasto_proyecto=cuenta(&mut db,"511","gasto",false);let ingreso=cuenta(&mut db,"410","ingreso",false);let cxc=cuenta(&mut db,"120","activo",false);let cxp=cuenta(&mut db,"210","pasivo",false);let efectivo=cuenta(&mut db,"110","activo",true);let inventario=cuenta(&mut db,"131","activo",false);
    let bodega=insertar_id(&mut db,"INSERT INTO inv_bodegas(id_empresa,id_sucursal,codigo,nombre,activo) VALUES (?,?,'B','Bodega proyecto',TRUE)",(empresa,matriz)).unwrap();
    let producto=insertar_id(&mut db,"INSERT INTO inv_productos(id_empresa,codigo,nombre,unidad,tipo_producto,iva_codigo,cuentas,activo) VALUES (?,'MAT-PR','Material de proyecto','UN','producto',0,?,TRUE)",(empresa,json!({"inventario":inventario}).to_string())).unwrap();
    db.exec_drop("INSERT INTO inv_existencias(id_empresa,id_producto,id_bodega,cantidad,costo_promedio) VALUES (?,?,?,5000,25000)",(empresa,producto,bodega)).unwrap();
    let banco=insertar_id(&mut db,"INSERT INTO cb_cuentas(id_empresa,id_sucursal,codigo,nombre,tipo,moneda,saldo) VALUES (?,?,'B','Banco proyectos','banco','USD',0)",(empresa,matriz)).unwrap();
    db.exec_drop("INSERT INTO co_integraciones(id_empresa,activa,fecha_inicio,reglas,tesoreria) VALUES (?,TRUE,?,?,?)",(empresa,&inicio,json!({"compras":gasto,"ventas":ingreso,"clientes":cxc,"proveedores":cxp,"inventario":inventario}).to_string(),json!({(banco.to_string()):efectivo}).to_string())).unwrap();
    drop(db);
    let mut estado=pruebas::estado_prueba();estado.base=base.clone();
    let cookie=|usuario|emitir_sesion(&estado,&HeaderMap::new(),usuario,false).headers()[header::SET_COOKIE].to_str().unwrap().split(';').next().unwrap().to_owned();
    let sesion=cookie(admin);let sesion_ajena=cookie(ajeno);let sesion_lector=cookie(lector);
    let app=crate::modulos::proyectos::rutas().merge(crate::modulos::comercial::http::rutas()).merge(crate::modulos::contabilidad::rutas()).with_state(estado);
    let socket=tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();let direccion=socket.local_addr().unwrap();
    let servidor=tokio::spawn(async move{axum::serve(socket,app).await.unwrap()});
    tokio::task::spawn_blocking(move||{
        let mut db=Conexion::abrir(base).unwrap();
        let pedir=|metodo:&str,ruta:&str,sesion:&str,cuerpo:&str,acepta:&str,status:u16|{
            let mut tcp=std::net::TcpStream::connect(direccion).unwrap();tcp.set_read_timeout(Some(Duration::from_secs(40))).unwrap();
            write!(tcp,"{metodo} {ruta} HTTP/1.1\r\nHost: 127.0.0.1:8083\r\nOrigin: http://127.0.0.1:8083\r\nCookie: {sesion}\r\nAccept: {acepta}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{cuerpo}",cuerpo.len()).unwrap();
            let mut r=String::new();tcp.read_to_string(&mut r).unwrap();assert!(r.starts_with(&format!("HTTP/1.1 {status} ")),"{metodo} {ruta}: {r:.2500}");r.split_once("\r\n\r\n").unwrap().1.to_owned()
        };
        let post=|ruta:&str,d:Value,status|serde_json::from_str::<Value>(&pedir("POST",ruta,&sesion,&d.to_string(),"application/json",status)).unwrap();
        let get=|ruta:&str|serde_json::from_str::<Value>(&pedir("GET",ruta,&sesion,"","application/json",200)).unwrap();
        let clave=|n:u16|format!("1b3445c6-e873-4a44-82ee-b4a3ff32{n:04}");
        let datos=json!({"nombre":"Implementación ERP","id_cliente":cliente,"id_responsable":admin,"inicio":hoy,"fin":fin,"clave_operacion":clave(1)});
        let proyecto=post("/proyectos",datos.clone(),201)["data"]["id"].as_u64().unwrap();
        assert_eq!(post("/proyectos",datos,200)["data"]["id"],proyecto);
        let ruta=format!("/proyectos/{proyecto}");
        assert_eq!(get(&ruta)["data"]["estado"],"borrador");
        pedir("GET",&ruta,&sesion_ajena,"","application/json",404);
        pedir("GET",&ruta,&sesion_lector,"","application/json",403);
        let centro=get(&ruta)["data"]["centro"].as_u64().unwrap();
        assert_eq!(db.exec_first::<u64,_>("SELECT COUNT(*) FROM co_centros_costos WHERE id_empresa=? AND id=?",(empresa,centro)).unwrap(),Some(1));
        let recurso=post(&format!("{ruta}/recursos"),json!({"id_empleado":empleado,"costo_hora":"12.00","tarifa_hora":"25.00","minutos_dia":480}),201)["data"]["registro"].as_u64().unwrap();
        let tarea1=post(&format!("{ruta}/tareas"),json!({"nombre":"Preparación","inicio":hoy,"fin":hoy,"id_recurso":recurso,"minutos_previstos":120,"clave_operacion":clave(2)}),201)["data"]["registro"].as_u64().unwrap();
        let tarea2=post(&format!("{ruta}/tareas"),json!({"nombre":"Implementación","inicio":hoy,"fin":fin,"id_predecesora":tarea1,"minutos_previstos":240,"clave_operacion":clave(3)}),201)["data"]["registro"].as_u64().unwrap();
        let presupuesto=post(&format!("{ruta}/presupuestos"),json!({"ingresos":"1000","materiales":"100","mano_obra":"200","servicios":"50","otros":"50","clave_operacion":clave(4)}),201)["data"]["registro"].as_u64().unwrap();
        post(&format!("{ruta}/presupuestos/{presupuesto}"),json!({"accion":"aprobar","motivo":"Presupuesto base"}),200);
        assert_eq!(get(&ruta)["resumen"]["presupuesto_costos"],40000);
        let estado=|t,s,avance|post(&format!("{ruta}/tareas/{t}/estado"),json!({"estado":s,"avance":avance,"motivo":"Seguimiento"}),if t==tarea2&&s=="en_curso"{409}else{200});
        post(&format!("{ruta}/estado"),json!({"estado":"activo","motivo":"Inicio aprobado"}),200);
        estado(tarea2,"en_curso",10);
        estado(tarea1,"en_curso",10);
        let datos_horas=json!({"id_tarea":tarea1,"id_recurso":recurso,"fecha":hoy,"minutos":90,"descripcion":"Preparar ambiente","facturable":true,"clave_operacion":clave(5)});
        let tiempo=post(&format!("{ruta}/tiempos"),datos_horas.clone(),201)["data"]["registro"].as_u64().unwrap();
        assert_eq!(post(&format!("{ruta}/tiempos"),datos_horas.clone(),200)["data"]["registro"],tiempo);
        let mut invalido=datos_horas;invalido["minutos"]=json!(400);invalido["clave_operacion"]=json!(clave(6));post(&format!("{ruta}/tiempos"),invalido,422);
        post(&format!("{ruta}/tiempos/{tiempo}"),json!({"accion":"aprobar","motivo":"Horas verificadas"}),200);
        let resumen=get(&ruta)["resumen"].clone();assert_eq!(resumen["minutos_aprobados"],90);assert_eq!(resumen["costo_estimado"],1800);assert_eq!(resumen["facturable"],3750);assert_eq!(resumen["costos"],0);
        estado(tarea1,"completada",100);
        post(&format!("{ruta}/tareas/{tarea2}/estado"),json!({"estado":"en_curso","avance":30,"motivo":"Dependencia completada"}),200);
        post(&format!("{ruta}/estado"),json!({"estado":"cerrado","motivo":"Cierre prematuro"}),409);
        assert!(pedir("GET","/compras/documentos/crear",&sesion,"","text/html",200).contains("/proyectos/opciones/asignables"));
        assert!(pedir("GET","/ventas/documentos/crear",&sesion,"","text/html",200).contains("/proyectos/opciones/asignables"));
        let compra=json!({"id_tercero":proveedor,"numero":"PR-COMPRA-1","id_proyecto":proyecto,"fecha":hoy,"forma_pago":"20","lineas":[{"descripcion":"Servicio del proyecto","cantidad":"1","precio":"50","tasa":"0"}]});
        let c=post("/compras/documentos",compra,201)["data"]["id"].as_u64().unwrap();
        let venta=json!({"id_tercero":cliente,"id_proyecto":proyecto,"fecha":hoy,"forma_pago":"20","lineas":[{"descripcion":"Implementación","cantidad":"1","precio":"250","iva_codigo":0,"descuento":"0"}]});
        let v=post("/ventas/documentos",venta,201)["data"]["id"].as_u64().unwrap();
        let resumen=get(&ruta)["resumen"].clone();assert_eq!(resumen["ingresos"],25000);assert_eq!(resumen["costos"],5000);assert_eq!(resumen["utilidad"],20000);
        for doc in [c,v] {assert_eq!(db.exec_first::<u64,_>("SELECT id_proyecto FROM com_documentos WHERE id_empresa=? AND id=?",(empresa,doc)).unwrap(),Some(proyecto));assert_eq!(db.exec_first::<u64,_>("SELECT COUNT(*) FROM co_lineas l JOIN co_asientos a ON a.id_empresa=l.id_empresa AND a.id=l.id_asiento WHERE a.id_empresa=? AND a.origen='comercial.documento' AND a.id_origen=? AND (l.id_centro_costo IS NULL OR l.id_centro_costo<>?)",(empresa,doc,centro)).unwrap(),Some(0));}
        let pago=post(&format!("/ventas/documentos/{v}/cobro"),json!({"id_cuenta":banco,"importe":"10.00","fecha":hoy,"referencia":"Cobro proyecto","clave_operacion":clave(7)}),200);
        assert!(pago.is_object());assert_eq!(get(&ruta)["resumen"]["utilidad"],20000);
        assert_eq!(db.exec_first::<u64,_>("SELECT COUNT(*) FROM co_lineas l JOIN co_asientos a ON a.id_empresa=l.id_empresa AND a.id=l.id_asiento JOIN cb_operaciones o ON o.id_empresa=a.id_empresa AND o.id=a.id_origen WHERE a.id_empresa=? AND a.origen='tesoreria.operacion' AND o.id_factura_venta=? AND l.id_centro_costo=?",(empresa,v,centro)).unwrap(),Some(2));
        let gasto_general=post("/compras/documentos",json!({"id_tercero":proveedor,"numero":"PR-GASTO-2","fecha":hoy,"forma_pago":"20","lineas":[{"descripcion":"Costo general de personal","cantidad":"1","precio":"100","tasa":"0"}]}),201)["data"]["id"].as_u64().unwrap();
        let fuente:u64=db.exec_first("SELECT l.id FROM co_lineas l JOIN co_asientos a ON a.id_empresa=l.id_empresa AND a.id=l.id_asiento WHERE a.id_empresa=? AND a.origen='comercial.documento' AND a.id_origen=? AND l.debe>0",(empresa,gasto_general)).unwrap().unwrap();
        assert!(get(&format!("{ruta}/opciones-costos/fuentes?q=PR-GASTO")).to_string().contains("PR-GASTO-2"));
        let datos_costo=json!({"id_fuente_linea":fuente,"id_cuenta_proyecto":gasto_proyecto,"id_tiempo":tiempo,"tipo":"mano_obra","importe":"18.00","motivo":"Asignación de trabajo verificado","clave_operacion":clave(8)});
        let costo=post(&format!("{ruta}/costos"),datos_costo.clone(),201)["data"]["registro"].as_u64().unwrap();
        assert_eq!(post(&format!("{ruta}/costos"),datos_costo.clone(),200)["data"]["registro"],costo);
        assert_eq!(get(&ruta)["resumen"]["costos"],6800);
        let mut exceso=datos_costo;exceso["importe"]=json!("82.01");exceso["clave_operacion"]=json!(clave(9));post(&format!("{ruta}/costos"),exceso,422);
        post(&format!("/compras/documentos/{gasto_general}/anular"),json!({"motivo":"Origen aún asignado"}),409);
        let factura_horas=json!({"tiempos":[tiempo],"fecha":hoy,"forma_pago":"20","plazo_dias":0,"iva_codigo":0,"clave_operacion":clave(10)});
        let facturacion=post(&format!("{ruta}/facturar"),factura_horas.clone(),201);
        let factura=facturacion["data"]["factura"].as_u64().unwrap();let lote_factura=facturacion["data"]["registro"].as_u64().unwrap();
        assert_eq!(post(&format!("{ruta}/facturar"),factura_horas.clone(),200)["data"]["factura"],factura);
        let mut repetir=factura_horas.clone();repetir["clave_operacion"]=json!(clave(11));post(&format!("{ruta}/facturar"),repetir.clone(),409);
        let resumen=get(&ruta)["resumen"].clone();assert_eq!(resumen["ingresos"],28750);assert_eq!(resumen["costos"],6800);assert_eq!(resumen["utilidad"],21950);
        assert!(get(&ruta)["horas_por_facturar"].as_array().unwrap().is_empty());
        post(&format!("{ruta}/tiempos/{tiempo}"),json!({"accion":"anular","motivo":"Tiempo con asignaciones"}),409);
        post(&format!("{ruta}/facturacion/{lote_factura}/liberar"),json!({"motivo":"Factura vigente"}),409);
        post(&format!("{ruta}/costos/{costo}/revertir"),json!({"motivo":"Reasignación administrativa"}),200);
        post(&format!("/compras/documentos/{gasto_general}/anular"),json!({"motivo":"Gasto liberado"}),200);
        assert_eq!(get(&ruta)["resumen"]["costos"],5000);
        post(&format!("/ventas/documentos/{factura}/anular"),json!({"motivo":"Corregir factura de horas"}),200);
        post(&format!("{ruta}/facturacion/{lote_factura}/liberar"),json!({"motivo":"Factura anulada"}),200);
        assert_eq!(get(&ruta)["horas_por_facturar"].as_array().unwrap().len(),1);
        let refactura=post(&format!("{ruta}/facturar"),repetir,201)["data"]["factura"].as_u64().unwrap();assert_ne!(refactura,factura);
        let resumen=get(&ruta)["resumen"].clone();assert_eq!(resumen["ingresos"],28750);assert_eq!(resumen["utilidad"],23750);
        let datos_material=json!({"id_producto":producto,"id_bodega":bodega,"id_tarea":tarea2,"id_cuenta_gasto":gasto_proyecto,"cantidad":"2","motivo":"Entrega para implementación","clave_operacion":clave(12)});
        let material=post(&format!("{ruta}/materiales"),datos_material.clone(),201)["data"]["registro"].as_u64().unwrap();
        assert_eq!(post(&format!("{ruta}/materiales"),datos_material.clone(),200)["data"]["registro"],material);
        assert_eq!(db.exec_first::<u64,_>("SELECT cantidad FROM inv_existencias WHERE id_empresa=? AND id_producto=? AND id_bodega=?",(empresa,producto,bodega)).unwrap(),Some(3000));
        assert_eq!(get(&ruta)["resumen"]["costos"],5500);
        let asiento_material:u64=db.exec_first("SELECT id_asiento FROM pr_materiales WHERE id_empresa=? AND id=?",(empresa,material)).unwrap().unwrap();
        let partidas:Vec<(u64,u64,u64,u64)>=db.exec("SELECT id_cuenta,debe,haber,id_centro_costo FROM co_lineas WHERE id_empresa=? AND id_asiento=? ORDER BY debe DESC",(empresa,asiento_material)).unwrap();
        assert_eq!(partidas,[(gasto_proyecto,500,0,centro),(inventario,0,500,centro)]);
        let mut faltante=datos_material;faltante["cantidad"]=json!("4");faltante["clave_operacion"]=json!(clave(13));post(&format!("{ruta}/materiales"),faltante,409);
        for _ in 0..2{post(&format!("{ruta}/materiales/{material}/revertir"),json!({"motivo":"Devolución de sobrantes"}),200);}
        assert_eq!(db.exec_first::<(u64,u64),_>("SELECT cantidad,costo_promedio FROM inv_existencias WHERE id_empresa=? AND id_producto=? AND id_bodega=?",(empresa,producto,bodega)).unwrap(),Some((5000,25000)));
        assert_eq!(get(&ruta)["resumen"]["costos"],5000);
        let balance=pedir("GET",&format!("/contabilidad/reportes/balance-financiero?hasta={hoy}"),&sesion,"","text/html",200);
        assert!(balance.contains(r#"<td>Costos asignados a proyectos</td><td class="text-end">1</td><td class="text-end">0</td>"#));
        assert!(balance.contains(r#"<td>Reversiones de costos de proyectos</td><td class="text-end">1</td><td class="text-end">0</td>"#));
        assert!(balance.contains(r#"<td>Materiales consumidos por proyectos</td><td class="text-end">1</td><td class="text-end">0</td>"#));
        assert!(balance.contains(r#"<td>Devoluciones de materiales de proyectos</td><td class="text-end">1</td><td class="text-end">0</td>"#));
        assert!(!balance.contains("Movimientos valorados de inventario"));
        let orden=post("/compras/ordenes-compra",json!({"id_tercero":proveedor,"numero":"PR-ORDEN-1","id_proyecto":proyecto,"fecha":hoy,"lineas":[{"descripcion":"Material de trabajo","cantidad":"1","precio":"100","tasa":"0"}]}),201)["data"]["id"].as_u64().unwrap();
        assert_eq!(get(&ruta)["resumen"]["compromiso"],10000);
        post(&format!("{ruta}/tareas/{tarea2}/estado"),json!({"estado":"completada","avance":100,"motivo":"Trabajo terminado"}),200);
        post(&format!("{ruta}/estado"),json!({"estado":"cerrado","motivo":"Orden abierta"}),409);
        post(&format!("/compras/ordenes-compra/{orden}/anular"),json!({"motivo":"Cancelar compromiso de prueba"}),200);
        assert_eq!(get(&ruta)["resumen"]["compromiso"],0);
        post(&format!("{ruta}/estado"),json!({"estado":"cerrado","motivo":"Cierre de proyecto"}),200);
        assert_eq!(get(&ruta)["data"]["estado"],"cerrado");
        let html=pedir("GET",&ruta,&sesion,"","text/html",200);assert!(html.contains("Rentabilidad realizada")&&html.contains("USD 237.50")&&html.contains("Documentos comerciales"));
    }).await.unwrap();
    servidor.abort();
}

#[tokio::test]
#[ignore = "requiere PostgreSQL local descartable aitrol_pruebas"]
async fn mantenimiento_nativo_respeta_permisos_y_cola_http_en_postgresql() {
    use serde_json::Value;
    let perfil=std::env::var_os("AITROL_PRUEBA_PERFIL_POSTGRES").unwrap();
    let valores:HashMap<_,_>=dotenvy::from_path_iter(perfil).unwrap().map(Result::unwrap).collect();
    assert_eq!(valores["DB_HOST"],"127.0.0.1"); assert_eq!(valores["DB_DATABASE"],"aitrol_pruebas");
    let base=configurar_base(&valores).unwrap(); let mut db=Conexion::abrir(base.clone()).unwrap();
    assert_eq!(db.exec_first::<String,_>("SELECT current_database()",()).unwrap().as_deref(),Some("aitrol_pruebas"));
    assert_eq!(db.exec_first::<u64,_>("SELECT count(*) FROM ejecuciones_mantenimiento WHERE bloqueo=1",()).unwrap(),Some(0));
    let pid=std::process::id();
    let empresa=insertar_id(&mut db,"INSERT INTO erp_empresas(ruc,razon_social,configuracion_inicial_pendiente) VALUES (?,'Mantenimiento descartable',FALSE)",(format!("6{:012}",u64::from(pid)),)).unwrap();
    insertar_id(&mut db,"INSERT INTO erp_sucursales(id_empresa,codigo,nombre) VALUES (?,'M','Matriz')",(empresa,)).unwrap();
    let usuario=|db:&mut Conexion,global|insertar_id(db,"INSERT INTO users(id_empresa,name,email,password,is_admin,is_admin_global,activo,debe_cambiar_clave) VALUES (?,'Prueba de acceso',?,'prueba',TRUE,?,TRUE,FALSE)",(empresa,format!("mantenimiento-{pid}-{global}@example.invalid"),global)).unwrap();
    let admin=usuario(&mut db,true); let normal=usuario(&mut db,false); drop(db);
    let mut estado=pruebas::estado_prueba(); estado.base=base.clone();
    estado.mantenimiento=crate::modulos::configuracion::mantenimiento::Configuracion::desde(|clave|(clave=="AITROL_MANTENIMIENTO_WEB").then(||"true".into()));
    let cookie=|usuario|emitir_sesion(&estado,&HeaderMap::new(),usuario,false).headers()[header::SET_COOKIE].to_str().unwrap().split(';').next().unwrap().to_owned();
    let sesion=cookie(admin); let restringida=cookie(normal);
    let app=crate::modulos::configuracion::http::rutas().with_state(estado);
    let socket=tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap(); let direccion=socket.local_addr().unwrap();
    let servidor=tokio::spawn(async move{axum::serve(socket,app).await.unwrap()});
    tokio::task::spawn_blocking(move||{
        let mut db=Conexion::abrir(base).unwrap();
        let pedir=|metodo:&str,ruta:&str,sesion:&str,acepta:&str,origen:&str,status:u16|{
            let mut tcp=std::net::TcpStream::connect(direccion).unwrap(); tcp.set_read_timeout(Some(Duration::from_secs(30))).unwrap();
            write!(tcp,"{metodo} {ruta} HTTP/1.1\r\nHost: 127.0.0.1:8083\r\nOrigin: {origen}\r\nCookie: {sesion}\r\nAccept: {acepta}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").unwrap();
            let mut respuesta=String::new(); tcp.read_to_string(&mut respuesta).unwrap();
            assert!(respuesta.starts_with(&format!("HTTP/1.1 {status} ")),"{metodo} {ruta}: {respuesta:.1500}");
            respuesta.split_once("\r\n\r\n").unwrap().1.to_owned()
        };
        let ruta="/configuraciones/mantenimiento"; let origen="http://127.0.0.1:8083";
        let panel=pedir("GET",ruta,&sesion,"text/html",origen,200);
        assert!(panel.contains("Actualizar estadísticas de PostgreSQL") && panel.contains("Aplicar migraciones"));
        assert!(!panel.contains("Optimizar Laravel"));
        pedir("GET",&format!("{ruta}/estado?cola=1"),&restringida,"application/json",origen,403);
        pedir("POST",&format!("{ruta}/migrar"),&restringida,"application/json",origen,403);
        pedir("POST",&format!("{ruta}/migrar"),&sesion,"application/json","https://externo.invalid",403);
        pedir("POST",&format!("{ruta}/git"),&sesion,"application/json",origen,403);
        pedir("POST",&format!("{ruta}/vistas"),&sesion,"application/json",origen,404);
        let respuesta:Value=serde_json::from_str(&pedir("POST",&format!("{ruta}/migrar"),&sesion,"application/json",origen,202)).unwrap();
        let id=respuesta["id"].as_u64().unwrap();
        assert!(respuesta["ocupado"].as_bool().unwrap());
        pedir("POST",&format!("{ruta}/estadisticas"),&sesion,"application/json",origen,409);
        assert_eq!(db.exec_first::<(String,u64,String),_>("SELECT accion,id_usuario,estado FROM ejecuciones_mantenimiento WHERE id=?",(id,)).unwrap(),Some(("migrar".into(),admin,"pendiente".into())));
        db.exec_drop("UPDATE ejecuciones_mantenimiento SET estado='correcto',bloqueo=NULL,detalle='Prueba HTTP finalizada' WHERE id=? AND estado='pendiente'",(id,)).unwrap();
        let finalizado:Value=serde_json::from_str(&pedir("GET",&format!("{ruta}/estado?cola=1"),&sesion,"application/json",origen,200)).unwrap();
        assert_eq!(finalizado["estados"]["migrar"]["estado"],"correcto");
        assert_eq!(finalizado["ocupado"],false);
    }).await.unwrap();
    servidor.abort();
}

#[tokio::test]
#[ignore = "requiere PostgreSQL local descartable aitrol_pruebas"]
async fn tarjetas_de_tesoreria_y_contabilidad_en_postgresql() {
    use crate::modulos::panel::infraestructura;
    use serde_json::{Value,json};
    let perfil=std::env::var_os("AITROL_PRUEBA_PERFIL_POSTGRES").unwrap();
    let valores:HashMap<_,_>=dotenvy::from_path_iter(perfil).unwrap().map(Result::unwrap).collect();
    assert_eq!(valores["DB_HOST"],"127.0.0.1");
    assert_eq!(valores["DB_DATABASE"],"aitrol_pruebas");
    let base=configurar_base(&valores).unwrap();
    let mut db=Conexion::abrir(base.clone()).unwrap();
    assert_eq!(db.exec_first::<String,_>("SELECT current_database()",()).unwrap().as_deref(),Some("aitrol_pruebas"));
    let pid=u64::from(std::process::id());
    let empresa=|db:&mut Conexion,n:u64|insertar_id(db,"INSERT INTO erp_empresas(ruc,razon_social,direccion,configuracion_inicial_pendiente) VALUES (?,'Tarjetas descartable','Matriz',FALSE)",(format!("8{:09}001",pid*10+n),)).unwrap();
    let propia=empresa(&mut db,1);
    let ajena=empresa(&mut db,2);
    let usuario=|db:&mut Conexion,empresa|insertar_id(db,"INSERT INTO users(id_empresa,name,email,password,is_admin,activo) VALUES (?,'Prueba tarjetas',?,'prueba',TRUE,TRUE)",(empresa,format!("tarjetas-{empresa}@example.invalid"))).unwrap();
    let admin=usuario(&mut db,propia);let externo=usuario(&mut db,ajena);
    let sucursal=|db:&mut Conexion,empresa|insertar_id(db,"INSERT INTO erp_sucursales(id_empresa,codigo,nombre) VALUES (?,'M','Matriz')",(empresa,)).unwrap();
    let matriz=sucursal(&mut db,propia);
    let extranjera=sucursal(&mut db,ajena);
    let (hoy,anio)=infraestructura::fecha(&mut db).unwrap();
    let inicio=format!("{anio}-01-01");
    let periodo=insertar_id(&mut db,"INSERT INTO co_periodos(id_empresa,nombre,desde,hasta) VALUES (?,'Pruebas',?,?)",(propia,&inicio,format!("{anio}-12-31"))).unwrap();
    let cuenta=|db:&mut Conexion,codigo:&str,clase:&str,efectivo|insertar_id(db,"INSERT INTO co_cuentas(id_empresa,codigo,nombre,clase,auxiliar,activo,efectivo) VALUES (?,?,?,?,TRUE,TRUE,?)",(propia,codigo,codigo,clase,efectivo)).unwrap();
    let efectivo=cuenta(&mut db,"110","activo",true);
    let proveedores=cuenta(&mut db,"210","pasivo",false);
    let pasivo=cuenta(&mut db,"211","pasivo",false);
    let patrimonio=cuenta(&mut db,"310","patrimonio",false);
    let gasto=cuenta(&mut db,"510","gasto",false);
    let banco=insertar_id(&mut db,"INSERT INTO cb_cuentas(id_empresa,id_sucursal,codigo,nombre,tipo,moneda,banco,saldo) VALUES (?,?,'BANCO','Banco prueba','banco','USD','Banco prueba',10000)",(propia,matriz)).unwrap();
    let banco_ajeno=insertar_id(&mut db,"INSERT INTO cb_cuentas(id_empresa,id_sucursal,codigo,nombre,tipo,moneda,banco,saldo) VALUES (?,?,'BANCO','Banco externo','banco','USD','Banco externo',10000)",(ajena,extranjera)).unwrap();
    db.exec_drop("INSERT INTO co_integraciones(id_empresa,activa,fecha_inicio,reglas,tesoreria) VALUES (?,TRUE,?,?,?)",(propia,&inicio,json!({"proveedores":proveedores,"puente_tesoreria":gasto}).to_string(),json!({(banco.to_string()):efectivo}).to_string())).unwrap();
    let apertura=insertar_id(&mut db,"INSERT INTO co_asientos(id_empresa,id_periodo,numero,fecha,concepto,total) VALUES (?,?,1,?,'Apertura',10000)",(propia,periodo,&hoy)).unwrap();
    db.exec_drop("INSERT INTO co_lineas(id_empresa,id_asiento,id_cuenta,debe,haber) VALUES (?,?,?,10000,0),(?,?,?,0,10000)",(propia,apertura,efectivo,propia,apertura,patrimonio)).unwrap();
    let id_persona=format!("8{:09}001",pid*10+3);
    let persona=insertar_id(&mut db,"INSERT INTO personas(id_tipo_identificacion,identificacion,nombre) VALUES (2,?,'Proveedor tarjeta')",(&id_persona,)).unwrap();
    let proveedor=insertar_id(&mut db,"INSERT INTO erp_proveedores(id_empresa,id_persona,tipo_identificacion,identificacion,nombre,activo) VALUES (?,?,'ruc',?,'Proveedor tarjeta',TRUE)",(propia,persona,&id_persona)).unwrap();
    let factura=insertar_id(&mut db,"INSERT INTO com_documentos(id_empresa,id_sucursal,modulo,tipo,numero,id_proveedor,tercero,fecha,subtotal,impuesto,total) VALUES (?,?,'compras','documentos','TARJ-001',?,'Proveedor tarjeta',?,4000,0,4000)",(propia,matriz,proveedor,&hoy)).unwrap();
    let asiento=insertar_id(&mut db,"INSERT INTO co_asientos(id_empresa,id_periodo,numero,fecha,concepto,total,origen,id_origen) VALUES (?,?,2,?,'Compra',4000,'comercial.documento',?)",(propia,periodo,&hoy,factura)).unwrap();
    db.exec_drop("INSERT INTO co_lineas(id_empresa,id_asiento,id_cuenta,debe,haber) VALUES (?,?,?,4000,0),(?,?,?,0,4000)",(propia,asiento,gasto,propia,asiento,proveedores)).unwrap();
    drop(db);
    let mut estado=pruebas::estado_prueba();estado.base=base.clone();
    let cookie=|usuario|emitir_sesion(&estado,&HeaderMap::new(),usuario,false).headers()[header::SET_COOKIE].to_str().unwrap().split(';').next().unwrap().to_owned();
    let sesion=cookie(admin);let otra=cookie(externo);
    let app=crate::modulos::comercial::http::rutas().with_state(estado);
    let socket=tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();let direccion=socket.local_addr().unwrap();
    let servidor=tokio::spawn(async move{axum::serve(socket,app).await.unwrap()});
    tokio::task::spawn_blocking(move||{
        let mut db=Conexion::abrir(base).unwrap();
        let pedir=|metodo:&str,ruta:&str,sesion:&str,datos:Value,acepta:&str,status:u16|{
            let cuerpo=if datos.is_null(){String::new()}else{datos.to_string()};
            let mut tcp=std::net::TcpStream::connect(direccion).unwrap();
            tcp.set_read_timeout(Some(Duration::from_secs(30))).unwrap();
            write!(tcp,"{metodo} {ruta} HTTP/1.1\r\nHost: 127.0.0.1:8083\r\nOrigin: http://127.0.0.1:8083\r\nCookie: {sesion}\r\nAccept: {acepta}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{cuerpo}",cuerpo.len()).unwrap();
            let mut respuesta=String::new();tcp.read_to_string(&mut respuesta).unwrap();
            assert!(respuesta.starts_with(&format!("HTTP/1.1 {status} ")),"{metodo} {ruta}: {respuesta:.2500}");
            respuesta.split_once("\r\n\r\n").unwrap().1.to_owned()
        };
        let post=|ruta:&str,datos:Value,status|serde_json::from_str::<Value>(&pedir("POST",ruta,&sesion,datos,"application/json",status)).unwrap_or_default();
        let cuentas="/caja-bancos/cuentas";
        let formulario=pedir("GET",&format!("{cuentas}/crear"),&sesion,Value::Null,"text/html",200);
        assert!(formulario.contains("Tarjeta de crédito") && formulario.contains("Tarjeta de débito") && formulario.contains("data-cb-tipo"));
        let mut credito=json!({"codigo":"TC","nombre":"Tarjeta crédito prueba","tipo":"tarjeta_credito","moneda":"USD","banco":"Emisor","ultimos_digitos":"1234","limite_credito":"30.00"});
        post(cuentas,credito.clone(),422);
        credito["id_cuenta_pasivo"]=json!(pasivo);
        let tc=post(cuentas,credito.clone(),201)["data"]["id"].as_u64().unwrap();
        credito["codigo"]=json!("TC2");post(cuentas,credito,422);
        let mut debito=json!({"codigo":"TD","nombre":"Tarjeta débito prueba","tipo":"tarjeta_debito","moneda":"USD","ultimos_digitos":"4321","id_cuenta_bancaria":banco_ajeno});
        post(cuentas,debito.clone(),422);
        debito["id_cuenta_bancaria"]=json!(banco);
        let td=post(cuentas,debito,201)["data"]["id"].as_u64().unwrap();
        pedir("GET",&format!("{cuentas}/{tc}"),&otra,Value::Null,"text/html",404);
        let listado=pedir("GET",cuentas,&sesion,Value::Null,"text/html",200);
        assert!(listado.contains("Tarjeta crédito prueba") && listado.contains("Tarjeta débito prueba"));
        let opciones=pedir("GET","/caja-bancos/movimientos/opciones/pagos?q=Tarjeta",&sesion,Value::Null,"application/json",200);
        assert!(opciones.contains("Tarjeta crédito prueba") && opciones.contains("Tarjeta débito prueba"));
        let opciones=pedir("GET","/caja-bancos/movimientos/opciones/todas?q=Tarjeta",&sesion,Value::Null,"application/json",200);
        assert!(!opciones.contains("Tarjeta crédito prueba"));
        let pago=format!("/proveedores/pagos/{factura}");
        let datos=|id,importe:&str,clave:&str|json!({"id_cuenta":id,"fecha":hoy,"importe":importe,"referencia":"Pago prueba","clave_operacion":clave});
        post(&pago,datos(tc,"31.00","51b344c6-e873-4a44-82ee-b4a3ff32c151"),422);
        let pago_credito=datos(tc,"30.00","51b344c6-e873-4a44-82ee-b4a3ff32c152");
        let operacion=post(&pago,pago_credito.clone(),201)["data"]["id"].as_u64().unwrap();
        assert_eq!(post(&pago,pago_credito,200)["data"]["id"],operacion);
        let saldo=|db:&mut Conexion,id|db.exec_first::<u64,_>("SELECT saldo FROM cb_cuentas WHERE id_empresa=? AND id=?",(propia,id)).unwrap().unwrap();
        let partidas=|db:&mut Conexion,id|db.exec::<(u64,u64,u64),_>("SELECT l.id_cuenta,l.debe,l.haber FROM co_lineas l JOIN co_asientos a ON a.id_empresa=l.id_empresa AND a.id=l.id_asiento WHERE a.id_empresa=? AND a.origen='tesoreria.operacion' AND a.id_origen=? ORDER BY l.debe DESC",(propia,id)).unwrap();
        assert_eq!(saldo(&mut db,tc),3000);
        assert_eq!(saldo(&mut db,banco),10000);
        assert_eq!(partidas(&mut db,operacion),[(proveedores,3000,0),(pasivo,0,3000)]);
        let abono=json!({"id_cuenta":banco,"id_destino":tc,"importe":"10.00","fecha":hoy,"concepto":"Pago tarjeta","flujo_contable":"operacion","clave_operacion":"51b344c6-e873-4a44-82ee-b4a3ff32c153"});
        let pago_tarjeta=post("/caja-bancos/transferencias",abono.clone(),201)["data"]["id"].as_u64().unwrap();
        assert_eq!(post("/caja-bancos/transferencias",abono,200)["data"]["id"],pago_tarjeta);
        assert_eq!(saldo(&mut db,tc),2000);
        assert_eq!(saldo(&mut db,banco),9000);
        assert_eq!(partidas(&mut db,pago_tarjeta),[(pasivo,1000,0),(efectivo,0,1000)]);
        let pago_debito=post(&pago,datos(td,"10.00","51b344c6-e873-4a44-82ee-b4a3ff32c154"),201)["data"]["id"].as_u64().unwrap();
        assert_eq!(saldo(&mut db,td),0);
        assert_eq!(saldo(&mut db,banco),8000);
        assert_eq!(partidas(&mut db,pago_debito),[(proveedores,1000,0),(efectivo,0,1000)]);
        assert_eq!(db.exec_first::<u64,_>("SELECT id_tarjeta_debito FROM cb_operaciones WHERE id_empresa=? AND id=?",(propia,pago_debito)).unwrap(),Some(td));
        let detalle=pedir("GET",&format!("/caja-bancos/movimientos/{pago_debito}"),&sesion,Value::Null,"text/html",200);
        assert!(detalle.contains("Tarjeta de débito utilizada") && detalle.contains("4321"));
        let libro=pedir("GET",&format!("/caja-bancos/reportes?id_cuenta={tc}"),&sesion,Value::Null,"text/html",200);
        assert!(libro.contains("Tarjeta crédito prueba") && libro.contains("Deuda"));
        post("/caja-bancos/transferencias",json!({"id_cuenta":banco,"id_destino":tc,"importe":"21.00","fecha":hoy,"concepto":"Exceso","clave_operacion":"51b344c6-e873-4a44-82ee-b4a3ff32c155"}),422);
        for ruta in [format!("/caja-bancos/transferencias/{pago_tarjeta}/revertir"),format!("/caja-bancos/movimientos/{operacion}/revertir"),format!("/caja-bancos/movimientos/{pago_debito}/revertir")] {
            post(&ruta,json!({"motivo":"Reversión de prueba"}),200);
        }
        assert_eq!(saldo(&mut db,tc),0);
        assert_eq!(saldo(&mut db,banco),10000);
        assert_eq!(saldo(&mut db,td),0);
        let saldos:Vec<(u64,i64)>=db.exec("SELECT id_cuenta,CAST(SUM(debe-haber) AS BIGINT) FROM co_lineas WHERE id_empresa=? GROUP BY id_cuenta ORDER BY id_cuenta",(propia,)).unwrap();
        assert!(saldos.contains(&(pasivo,0)) && saldos.contains(&(efectivo,10000)) && saldos.contains(&(proveedores,-4000)));
    }).await.unwrap();
    servidor.abort();
}

#[tokio::test]
#[ignore = "requiere PostgreSQL local descartable aitrol_pruebas"]
async fn fabricacion_y_cobro_de_cartera_en_postgresql() {
    use crate::modulos::panel::infraestructura;
    use serde_json::{Value, json};
    let perfil = std::env::var_os("AITROL_PRUEBA_PERFIL_POSTGRES").unwrap();
    let valores: HashMap<_, _> = dotenvy::from_path_iter(perfil).unwrap().map(Result::unwrap).collect();
    assert_eq!(valores["DB_HOST"], "127.0.0.1");
    assert_eq!(valores["DB_DATABASE"], "aitrol_pruebas");
    let base = configurar_base(&valores).unwrap();
    let mut db = Conexion::abrir(base.clone()).unwrap();
    assert_eq!(db.exec_first::<String,_>("SELECT current_database()",()).unwrap().as_deref(),Some("aitrol_pruebas"));
    let pid = u64::from(std::process::id());
    let crear_empresa = |db: &mut Conexion, numero| {
        insertar_id(db,"INSERT INTO erp_empresas(ruc,razon_social,direccion,configuracion_inicial_pendiente) VALUES (?,'Prueba fabricación','Matriz',FALSE)",(format!("7{:09}001",pid*10+numero),)).unwrap()
    };
    let empresa = crear_empresa(&mut db, 1);
    let otra = crear_empresa(&mut db, 2);
    let usuario = |db: &mut Conexion, empresa| {
        insertar_id(db,"INSERT INTO users(id_empresa,name,email,password,is_admin,activo) VALUES (?,'Prueba fabricación',?,'prueba',TRUE,TRUE)",(empresa,format!("fab-{empresa}@example.invalid"))).unwrap()
    };
    let admin = usuario(&mut db,empresa);
    let externo = usuario(&mut db,otra);
    let aprobador=insertar_id(&mut db,"INSERT INTO users(id_empresa,name,email,password,is_admin,activo) VALUES (?,'Aprobador MRP',?,'prueba',TRUE,TRUE)",(empresa,format!("fab-aprobador-{empresa}@example.invalid"))).unwrap();
    let sucursal = |db: &mut Conexion, empresa| insertar_id(db,"INSERT INTO erp_sucursales(id_empresa,codigo,nombre,establecimiento_sri,punto_emision_sri) VALUES (?,'M','Matriz','001','001')",(empresa,)).unwrap();
    let matriz = sucursal(&mut db,empresa);
    sucursal(&mut db,otra);
    let (hoy,anio) = infraestructura::fecha(&mut db).unwrap();
    let inicio = format!("{anio}-01-01");
    let fin = format!("{anio}-12-31");
    insertar_id(&mut db,"INSERT INTO co_periodos(id_empresa,nombre,desde,hasta) VALUES (?,'Actual',?,?)",(empresa,&inicio,&fin)).unwrap();
    let anterior = format!("{}-12-31",anio-1);
    let periodo_anterior = insertar_id(&mut db,"INSERT INTO co_periodos(id_empresa,nombre,desde,hasta) VALUES (?,'Anterior',?,?)",(empresa,format!("{}-01-01",anio-1),&anterior)).unwrap();
    let cuenta = |db: &mut Conexion,codigo:&str,clase:&str,efectivo| insertar_id(db,"INSERT INTO co_cuentas(id_empresa,codigo,nombre,clase,auxiliar,activo,efectivo) VALUES (?,?,?,?,TRUE,TRUE,?)",(empresa,codigo,codigo,clase,efectivo)).unwrap();
    let materias = cuenta(&mut db,"131","activo",false);
    let terminados = cuenta(&mut db,"132","activo",false);
    let proceso = cuenta(&mut db,"133","activo",false);
    let merma = cuenta(&mut db,"510","gasto",false);
    let clientes = cuenta(&mut db,"120","activo",false);
    let ventas = cuenta(&mut db,"410","ingreso",false);
    let efectivo = cuenta(&mut db,"110","activo",true);
    let recepciones_por_facturar = cuenta(&mut db,"211","pasivo",false);
    let banco = insertar_id(&mut db,"INSERT INTO cb_cuentas(id_empresa,id_sucursal,codigo,nombre,tipo,moneda,saldo) VALUES (?,?,'B','Banco prueba','banco','USD',0)",(empresa,matriz)).unwrap();
    db.exec_drop("INSERT INTO co_integraciones(id_empresa,activa,fecha_inicio,reglas,tesoreria) VALUES (?,TRUE,?,?,?)",(empresa,&inicio,json!({"inventario":materias,"clientes":clientes,"ventas":ventas,"recepciones_por_facturar":recepciones_por_facturar}).to_string(),json!({(banco.to_string()):efectivo}).to_string())).unwrap();
    let bodega = insertar_id(&mut db,"INSERT INTO inv_bodegas(id_empresa,id_sucursal,codigo,nombre,activo) VALUES (?,?,'B','Bodega',TRUE)",(empresa,matriz)).unwrap();
    let producto=move |db:&mut Conexion,codigo:&str,cuenta| insertar_id(db,"INSERT INTO inv_productos(id_empresa,codigo,nombre,unidad,tipo_producto,iva_codigo,cuentas,activo) VALUES (?,?,?,'UN','producto',0,?,TRUE)",(empresa,codigo,codigo,json!({"inventario":cuenta}).to_string())).unwrap();
    let materia = producto(&mut db,"MAT-FAB",materias);
    let terminado = producto(&mut db,"FIN-FAB",terminados);
    db.exec_drop("INSERT INTO inv_existencias(id_empresa,id_producto,id_bodega,cantidad,costo_promedio) VALUES (?,?,?,11000,20000)",(empresa,materia,bodega)).unwrap();
    let persona=insertar_id(&mut db,"INSERT INTO personas(id_tipo_identificacion,identificacion,nombre) VALUES (2,?,'Cliente histórico')",(format!("7{:09}001",pid*10+3),)).unwrap();
    let cliente=insertar_id(&mut db,"INSERT INTO erp_clientes(id_empresa,id_persona,activo) VALUES (?,?,TRUE)",(empresa,persona)).unwrap();
    let proveedor=insertar_id(&mut db,"INSERT INTO erp_proveedores(id_empresa,id_persona,tipo_identificacion,identificacion,nombre,activo) VALUES (?,?,'ruc',?,'Proveedor MRP',TRUE)",(empresa,persona,format!("7{:09}001",pid*10+3))).unwrap();
    let factura=insertar_id(&mut db,"INSERT INTO com_documentos(id_empresa,id_sucursal,modulo,tipo,numero,id_cliente,tercero,fecha,subtotal,impuesto,total) VALUES (?,?,'ventas','documentos','HIST-FAB',?,'Cliente histórico',?,900,0,900)",(empresa,matriz,cliente,&anterior)).unwrap();
    let asiento=insertar_id(&mut db,"INSERT INTO co_asientos(id_empresa,id_periodo,numero,fecha,concepto,total,origen,id_origen) VALUES (?,?,1,?,'Venta histórica',900,'comercial.documento',?)",(empresa,periodo_anterior,&anterior,factura)).unwrap();
    db.exec_drop("INSERT INTO co_lineas(id_empresa,id_asiento,id_cuenta,debe,haber) VALUES (?,?,?,900,0),(?,?,?,0,900)",(empresa,asiento,clientes,empresa,asiento,ventas)).unwrap();
    drop(db);
    let mut estado=pruebas::estado_prueba();
    estado.base=base.clone();
    let cookie=|usuario|emitir_sesion(&estado,&HeaderMap::new(),usuario,false).headers()[header::SET_COOKIE].to_str().unwrap().split(';').next().unwrap().to_owned();
    let sesion=cookie(admin);
    let sesion_ajena=cookie(externo);
    let sesion_aprobador=cookie(aprobador);
    let app=crate::modulos::inventarios::rutas().merge(crate::modulos::comercial::http::rutas()).merge(crate::modulos::clientes::http::rutas()).merge(crate::modulos::contabilidad::rutas()).merge(crate::modulos::proyectos::rutas()).with_state(estado);
    let socket=tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let direccion=socket.local_addr().unwrap();
    let servidor=tokio::spawn(async move{axum::serve(socket,app).await.unwrap()});
    tokio::task::spawn_blocking(move||{
        let mut db=Conexion::abrir(base).unwrap();
        let pedir=|metodo:&str,ruta:&str,sesion:&str,cuerpo:&str,tipo:&str,acepta:&str,status:u16|{
            let mut tcp=std::net::TcpStream::connect(direccion).unwrap();
            tcp.set_read_timeout(Some(Duration::from_secs(30))).unwrap();
            write!(tcp,"{metodo} {ruta} HTTP/1.1\r\nHost: 127.0.0.1:8083\r\nOrigin: http://127.0.0.1:8083\r\nCookie: {sesion}\r\nAccept: {acepta}\r\nContent-Type: {tipo}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{cuerpo}",cuerpo.len()).unwrap();
            let mut respuesta=String::new();
            tcp.read_to_string(&mut respuesta).unwrap();
            assert!(respuesta.starts_with(&format!("HTTP/1.1 {status} ")),"{metodo} {ruta}: {respuesta:.2500}");
            respuesta.split_once("\r\n\r\n").unwrap().1.to_owned()
        };
        let cobro=format!("/ventas/documentos/{factura}/cobro");
        let cartera="/clientes/reportes/cuentas-por-cobrar?q=HIST-FAB";
        assert!(pedir("GET",cartera,&sesion,"","text/plain","text/html",200).contains(&cobro));
        let modal=pedir("GET",&cobro,&sesion,"","text/plain","text/html",200);
        assert!(modal.contains("HIST-FAB") && modal.contains("data-ajax-form data-ajax-urlencoded") && modal.contains("Banco prueba"));
        pedir("GET",&cobro,&sesion_ajena,"","text/plain","text/html",404);
        let pago=format!("id_cuenta={banco}&importe=4.00&fecha={hoy}&referencia=Prueba+modal&clave_operacion=1b3445c6-e873-4a44-82ee-b4a3ff32c151");
        for _ in 0..2 { pedir("POST",&cobro,&sesion,&pago,"application/x-www-form-urlencoded","application/json",200); }
        assert!(pedir("GET",cartera,&sesion,"","text/plain","text/html",200).contains("USD 5.00"));
        let partidas:Vec<(u64,u64,u64)>=db.exec("SELECT l.id_cuenta,l.debe,l.haber FROM co_lineas l JOIN co_asientos a ON a.id=l.id_asiento JOIN cb_operaciones o ON o.id=a.id_origen AND o.id_empresa=a.id_empresa WHERE a.id_empresa=? AND o.id_factura_venta=? AND a.origen='tesoreria.operacion' ORDER BY l.debe DESC",(empresa,factura)).unwrap();
        assert_eq!(partidas,[(efectivo,400,0),(clientes,0,400)]);
        let ruta="/inventarios/fabricacion";
        let post=|ruta:&str,d:Value,status|serde_json::from_str::<Value>(&pedir("POST",ruta,&sesion,&d.to_string(),"application/json","application/json",status)).unwrap();
        let get=|ruta:&str|serde_json::from_str::<Value>(&pedir("GET",ruta,&sesion,"","text/plain","application/json",200)).unwrap();
        let receta_ruta=format!("{ruta}/recetas");
        let receta_datos=json!({"id_producto":terminado,"nombre":"Receta final","rendimiento":"1","componentes":[{"id_producto":materia,"cantidad":"2","merma":"10"}],"clave_operacion":"1b3445c6-e873-4a44-82ee-b4a3ff32c152"});
        let receta=post(&receta_ruta,receta_datos.clone(),201)["data"]["id"].as_u64().unwrap();
        assert_eq!(post(&receta_ruta,receta_datos,201)["data"]["id"],receta);
        let ciclo=json!({"id_producto":materia,"nombre":"Receta circular","rendimiento":"1","componentes":[{"id_producto":terminado,"cantidad":"1"}],"clave_operacion":"1b3445c6-e873-4a44-82ee-b4a3ff32c153"});
        post(&receta_ruta,ciclo,422);
        let ordenes=format!("{ruta}/ordenes");
        let mut datos=json!({"id_receta":receta,"id_bodega":bodega,"id_destino":bodega,"id_cuenta_proceso":proceso,"cantidad":"3","fecha_prevista":hoy,"clave_operacion":"1b3445c6-e873-4a44-82ee-b4a3ff32c154"});
        let orden=post(&ordenes,datos.clone(),201)["data"]["id"].as_u64().unwrap();
        assert_eq!(post(&ordenes,datos.clone(),201)["data"]["id"],orden);
        datos["cantidad"]=json!("4"); datos["clave_operacion"]=json!("1b3445c6-e873-4a44-82ee-b4a3ff32c155");
        let segunda=post(&ordenes,datos,201)["data"]["id"].as_u64().unwrap();
        let mrp=get(&format!("{ruta}/mrp?hasta={hoy}"));
        assert_eq!(mrp["data"][0][5],15400);
        assert_eq!(mrp["data"][0][6],11000);
        post(&format!("{ordenes}/{segunda}/cancelar"),json!({"motivo":"Ajuste del plan"}),200);
        let detalle=format!("{ordenes}/{orden}");
        pedir("GET",&detalle,&sesion_ajena,"","text/plain","application/json",404);
        assert!(pedir("GET",&detalle,&sesion,"","text/plain","text/html",200).contains("MAT-FAB"));
        let linea=db.exec_first::<u64,_>("SELECT id FROM inv_fabricacion_consumos WHERE id_empresa=? AND id_orden=?",(empresa,orden)).unwrap().unwrap();
        let mut produccion=json!({"cantidad_real":{(linea.to_string()):"6"},"merma_real":{(linea.to_string()):"1"}});
        let completar=format!("{detalle}/completar");
        post(&completar,produccion.clone(),409);
        post(&format!("{detalle}/calidad"),json!({"resultado":"rechazada","cantidad_aceptada":0,"observacion":"Revisión requerida","clave_operacion":"1b3445c6-e873-4a44-82ee-b4a3ff32c156"}),200);
        post(&completar,produccion.clone(),409);
        post(&format!("{detalle}/calidad"),json!({"resultado":"aprobada","cantidad_aceptada":"3","observacion":"Conforme","clave_operacion":"1b3445c6-e873-4a44-82ee-b4a3ff32c157"}),200);
        post(&completar,produccion.clone(),422);
        let existencia=|db:&mut Conexion,producto|db.exec_first::<(u64,u64),_>("SELECT cantidad,costo_promedio FROM inv_existencias WHERE id_empresa=? AND id_producto=? AND id_bodega=?",(empresa,producto,bodega)).unwrap();
        assert_eq!(existencia(&mut db,materia),Some((11000,20000)));
        assert_eq!(existencia(&mut db,terminado),None);
        produccion["id_cuenta_merma"]=json!(merma);
        post(&completar,produccion.clone(),200);
        post(&completar,produccion,200);
        assert_eq!(existencia(&mut db,materia),Some((4000,20000)));
        assert_eq!(existencia(&mut db,terminado),Some((3000,44000)));
        let asiento:u64=db.exec_first("SELECT id_asiento FROM inv_fabricacion_ordenes WHERE id_empresa=? AND id=? AND estado='completada' AND costo_total=1320 AND costo_merma=80",(empresa,orden)).unwrap().unwrap();
        let mut partidas:Vec<(u64,u64,u64)>=db.exec("SELECT id_cuenta,debe,haber FROM co_lineas WHERE id_empresa=? AND id_asiento=?",(empresa,asiento)).unwrap();
        partidas.sort();
        let mut esperadas=vec![(proceso,1320,0),(merma,80,0),(materias,0,1400),(terminados,1320,0),(proceso,0,1320)];
        esperadas.sort();
        assert_eq!(partidas,esperadas);
        for _ in 0..2 {post(&format!("{detalle}/revertir"),json!({"motivo":"Prueba de reversión"}),200);}
        assert_eq!(existencia(&mut db,materia),Some((11000,20000)));
        assert_eq!(existencia(&mut db,terminado).unwrap().0,0);
        assert_eq!(db.exec_first::<u64,_>("SELECT COUNT(*) FROM co_asientos WHERE id_empresa=? AND id_origen=? AND origen IN ('fabricacion.produccion','fabricacion.reversion')",(empresa,orden)).unwrap(),Some(2));
        // Dos niveles, recepciones posteriores, disponibilidad compartida por
        // fecha y separación de bodegas en la planificación nativa.
        let sub=producto(&mut db,"SUB-MRP",terminados);
        let final_mrp=producto(&mut db,"FIN-MRP",terminados);
        let bodega2=insertar_id(&mut db,"INSERT INTO inv_bodegas(id_empresa,id_sucursal,codigo,nombre,activo) VALUES (?,?,'B2','Bodega 2',TRUE)",(empresa,matriz)).unwrap();
        db.exec_drop("INSERT INTO inv_existencias(id_empresa,id_producto,id_bodega,cantidad,costo_promedio) VALUES (?,?,?,1000,20000)",(empresa,sub,bodega)).unwrap();
        let r_sub=post(&receta_ruta,json!({"id_producto":sub,"nombre":"Subensamble MRP","rendimiento":"1","componentes":[{"id_producto":materia,"cantidad":"3","merma":"10"}],"clave_operacion":"1b3445c6-e873-4a44-82ee-b4a3ff32c158"}),201)["data"]["id"].as_u64().unwrap();
        let r_final=post(&receta_ruta,json!({"id_producto":final_mrp,"nombre":"Producto MRP","rendimiento":"1","componentes":[{"id_producto":sub,"cantidad":"2","merma":"0"}],"clave_operacion":"1b3445c6-e873-4a44-82ee-b4a3ff32c159"}),201)["data"]["id"].as_u64().unwrap();
        let futura=format!("{}-01-01",anio+1);
        let orden_mrp=|receta,bod,cant:&str,fecha:&str,clave:&str|json!({"id_receta":receta,"id_bodega":bod,"id_destino":bod,"id_cuenta_proceso":proceso,"cantidad":cant,"fecha_prevista":fecha,"clave_operacion":clave});
        post(&ordenes,orden_mrp(r_final,bodega,"3",&hoy,"1b3445c6-e873-4a44-82ee-b4a3ff32c160"),201);
        post(&ordenes,orden_mrp(r_final,bodega,"2",&futura,"1b3445c6-e873-4a44-82ee-b4a3ff32c161"),201);
        post(&ordenes,orden_mrp(r_sub,bodega,"4",&futura,"1b3445c6-e873-4a44-82ee-b4a3ff32c162"),201);
        post(&ordenes,orden_mrp(r_final,bodega2,"1",&hoy,"1b3445c6-e873-4a44-82ee-b4a3ff32c163"),201);
        let contar=|db:&mut Conexion,tabla:&str|db.exec_first::<u64,_>(format!("SELECT COUNT(*) FROM {tabla} WHERE id_empresa=?"),(empresa,)).unwrap().unwrap();
        let antes=(contar(&mut db,"inv_fabricacion_ordenes"),contar(&mut db,"inv_operaciones"),contar(&mut db,"co_asientos"));
        let mrp_ruta=format!("{ruta}/mrp?hasta={futura}");
        let plan=get(&mrp_ruta);
        let filas=plan["plan_multinivel"].as_array().unwrap();
        let fila=|prod,bod,fecha:&str|filas.iter().find(|f|f["id_producto"]==prod && f["id_bodega"]==bod && f["fecha"]==fecha).unwrap();
        let sub_hoy=fila(sub,bodega,&hoy);
        assert_eq!(sub_hoy["demanda_directa"],6000);
        assert_eq!(sub_hoy["cantidad_propuesta"],5000);
        assert_eq!(sub_hoy["produccion_prevista"],0);
        assert_eq!(sub_hoy["id_receta"],r_sub);
        assert_eq!(fila(sub,bodega,&futura)["produccion_prevista"],4000);
        assert_eq!(fila(sub,bodega,&futura)["cantidad_propuesta"],0);
        assert_eq!(fila(materia,bodega,&hoy)["demanda_dependiente"],16500);
        assert_eq!(fila(materia,bodega,&hoy)["cantidad_propuesta"],5500);
        assert_eq!(fila(materia,bodega,&futura)["demanda_directa"],13200);
        assert_eq!(fila(materia,bodega,&futura)["demanda_dependiente"],0);
        assert_eq!(fila(materia,bodega,&futura)["cantidad_propuesta"],13200);
        assert_eq!(fila(sub,bodega2,&hoy)["cantidad_propuesta"],2000);
        assert_eq!(fila(materia,bodega2,&hoy)["cantidad_propuesta"],6600);
        let limitada=get(&format!("{ruta}/mrp?hasta={hoy}"));
        assert_eq!(limitada["plan_multinivel"].as_array().unwrap().iter().find(|f|f["id_producto"]==sub && f["id_bodega"]==bodega).unwrap()["cantidad_propuesta"],5000);
        let externa:Value=serde_json::from_str(&pedir("GET",&mrp_ruta,&sesion_ajena,"","text/plain","application/json",200)).unwrap();
        assert!(externa["plan_multinivel"].as_array().unwrap().is_empty());
        let html=pedir("GET",&mrp_ruta,&sesion,"","text/plain","text/html",200);
        assert!(html.contains("Plan multinivel") && html.contains("Subensambles") && html.contains("cantidad=5.000") && html.contains("cantidad=5.500"));
        let formulario=pedir("GET",&format!("{ruta}/ordenes/crear?receta={r_sub}&cantidad=5&destino={bodega}&fecha={futura}"),&sesion,"","text/plain","text/html",200);
        assert!(formulario.contains(&format!("name=\"fecha_prevista\" value=\"{futura}\"")) && formulario.contains("value=\"5.000\""));
        let compra=format!("/compras/ordenes-compra/crear?producto={materia}&cantidad=5.5&bodega={bodega}&necesaria={hoy}");
        let captura=pedir("GET",&compra,&sesion,"","text/plain","text/html",200);
        assert!(captura.contains("MAT-FAB") && captura.contains("value=\"5.500\"") && captura.contains("Necesidad MRP"));
        pedir("GET",&compra,&sesion_ajena,"","text/plain","text/html",404);
        assert_eq!((contar(&mut db,"inv_fabricacion_ordenes"),contar(&mut db,"inv_operaciones"),contar(&mut db,"co_asientos")),antes);
        let orden_compra="/compras/ordenes-compra";
        let mut datos_compra=json!({"id_tercero":proveedor,"numero":"MRP-COMPRA-001","fecha":hoy,"fecha_entrega":futura,"id_bodega_entrega":bodega,"lineas":[{"id_producto":materia,"cantidad":"8","precio":"2","tasa":"0"}]});
        datos_compra["id_bodega_entrega"]=Value::Null;
        post(orden_compra,datos_compra.clone(),422);
        datos_compra["id_bodega_entrega"]=json!(bodega);
        datos_compra["fecha_entrega"]=json!(anterior);
        post(orden_compra,datos_compra.clone(),422);
        datos_compra["fecha_entrega"]=json!(futura);
        let oc=post(orden_compra,datos_compra,201)["data"]["id"].as_u64().unwrap();
        let detalle_compra=format!("{orden_compra}/{oc}");
        let html=pedir("GET",&detalle_compra,&sesion,"","text/plain","text/html",200);
        assert!(html.contains("Entrega prevista")&&html.contains(&futura));
        let entrega=format!("{detalle_compra}/entrega");
        let plan=get(&mrp_ruta);
        let fila_materia=|plan:&Value,bod,fecha:&str|plan["plan_multinivel"].as_array().unwrap().iter().find(|f|f["id_producto"]==materia&&f["id_bodega"]==bod&&f["fecha"]==fecha).unwrap().clone();
        assert_eq!(fila_materia(&plan,bodega,&hoy)["cantidad_propuesta"],5500);
        assert_eq!(fila_materia(&plan,bodega,&futura)["compras_previstas"],8000);
        assert_eq!(fila_materia(&plan,bodega,&futura)["cantidad_propuesta"],5200);
        let gestionar=pedir("GET",&format!("{detalle_compra}/recepciones/gestionar"),&sesion,"","text/plain","text/html",200);
        assert!(gestionar.contains("Programar entrega pendiente")&&gestionar.contains(&futura)&&gestionar.contains(&format!("value=\"{bodega}\" selected")));
        let linea=db.exec_first::<u64,_>("SELECT id FROM com_lineas WHERE id_empresa=? AND id_documento=?",(empresa,oc)).unwrap().unwrap();
        let recepcion=post(&format!("{detalle_compra}/recepciones"),json!({"id_bodega":bodega,"clave_operacion":"1b3445c6-e873-4a44-82ee-b4a3ff32c164","lineas":[{"id_linea_orden":linea,"cantidad":"3"}]}),201)["id"].as_u64().unwrap();
        let plan=get(&mrp_ruta);
        assert_eq!(fila_materia(&plan,bodega,&hoy)["cantidad_propuesta"],2500);
        assert_eq!(fila_materia(&plan,bodega,&futura)["compras_previstas"],5000);
        assert_eq!(fila_materia(&plan,bodega,&futura)["cantidad_propuesta"],8200);
        let programa=json!({"fecha_entrega":hoy,"id_bodega_entrega":bodega2,"motivo":"Proveedor confirma fecha y destino"});
        pedir("POST",&entrega,&sesion_ajena,&programa.to_string(),"application/json","application/json",404);
        let asientos=contar(&mut db,"co_asientos");
        post(&entrega,programa.clone(),200);
        post(&entrega,programa,200);
        let meta: String=db.exec_first("SELECT datos_factura FROM com_documentos WHERE id_empresa=? AND id=?",(empresa,oc)).unwrap().unwrap();
        let meta:Value=serde_json::from_str(&meta).unwrap();
        assert_eq!(meta["historial_entrega"].as_array().unwrap().len(),1);
        assert_eq!(meta["historial_entrega"][0]["bodega_anterior"],bodega);
        assert_eq!(contar(&mut db,"co_asientos"),asientos);
        let plan=get(&mrp_ruta);
        assert_eq!(fila_materia(&plan,bodega,&futura)["compras_previstas"],0);
        assert_eq!(fila_materia(&plan,bodega,&futura)["cantidad_propuesta"],13200);
        assert_eq!(fila_materia(&plan,bodega2,&hoy)["compras_previstas"],5000);
        assert_eq!(fila_materia(&plan,bodega2,&hoy)["cantidad_propuesta"],1600);
        post(&format!("{detalle_compra}/recepciones/{recepcion}/anular"),json!({"motivo":"Anular recepción de prueba"}),200);
        let plan=get(&mrp_ruta);
        assert_eq!(fila_materia(&plan,bodega,&hoy)["cantidad_propuesta"],5500);
        assert_eq!(fila_materia(&plan,bodega2,&hoy)["compras_previstas"],8000);
        assert_eq!(fila_materia(&plan,bodega2,&hoy)["cantidad_propuesta"],0);
        let partidas:Vec<(u64,u64,u64)>=db.exec("SELECT l.id_cuenta,l.debe,l.haber FROM co_lineas l JOIN co_asientos a ON a.id_empresa=l.id_empresa AND a.id=l.id_asiento WHERE a.id_empresa=? AND a.origen='comercial.recepcion' AND a.id_origen=? ORDER BY l.debe DESC",(empresa,recepcion)).unwrap();
        assert_eq!(partidas,[(materias,600,0),(recepciones_por_facturar,0,600)]);
        db.exec_drop("INSERT INTO com_politicas_aprobacion_compra(id_empresa,activa,monto_minimo,id_usuario) VALUES (?,TRUE,1,?)",(empresa,admin)).unwrap();
        let pendiente=post(orden_compra,json!({"id_tercero":proveedor,"numero":"MRP-COMPRA-002","fecha":hoy,"fecha_entrega":futura,"id_bodega_entrega":bodega,"lineas":[{"id_producto":materia,"cantidad":"2","precio":"2","tasa":"0"}]}),201);
        assert_eq!(pendiente["data"]["pendiente"],true);
        let oc2=pendiente["data"]["id"].as_u64().unwrap();
        assert_eq!(fila_materia(&get(&mrp_ruta),bodega,&futura)["compras_previstas"],0);
        pedir("POST",&format!("{orden_compra}/{oc2}/aprobacion"),&sesion_aprobador,&json!({"decision":"aprobada"}).to_string(),"application/json","application/json",200);
        assert_eq!(fila_materia(&get(&mrp_ruta),bodega,&futura)["compras_previstas"],2000);
        let centros=format!("{ruta}/centros");
        let centro_corte=post(&centros,json!({"codigo":"CORTE","nombre":"Corte","activo":true}),201)["data"]["id"].as_u64().unwrap();
        let centro_ensamble=post(&centros,json!({"codigo":"ENSAMBLE","nombre":"Ensamble","activo":true}),201)["data"]["id"].as_u64().unwrap();
        post(&centros,json!({"codigo":"corte","nombre":"Duplicado","activo":true}),422);
        pedir("GET",&format!("{centros}/{centro_corte}"),&sesion_ajena,"","text/plain","application/json",404);
        let mut semana=json!({});
        for dia in 1..=7{semana[format!("inicio_{dia}")]=json!("08:00");semana[format!("fin_{dia}")]=json!("10:00");}
        post(&format!("{centros}/{centro_corte}/calendario"),semana.clone(),200);
        post(&format!("{centros}/{centro_ensamble}/calendario"),semana.clone(),200);
        let futura_cap=format!("{}-01-15",anio+1);
        let anterior_cap=format!("{}-01-14",anio+1);
        let anterior_dos=format!("{}-01-13",anio+1);
        post(&format!("{centros}/{centro_corte}/excepciones"),json!({"fecha":futura_cap,"motivo":"Mantenimiento programado","inicio":"","fin":""}),200);
        let final_cap=producto(&mut db,"FIN-CAP",terminados);
        let receta_cap_datos=json!({"id_producto":final_cap,"nombre":"Ruta de producción","rendimiento":"1","componentes":[{"id_producto":materia,"cantidad":"1"}],"operaciones":[{"id_centro":centro_corte,"nombre":"Cortar","minutos_preparacion":10,"minutos_produccion":30},{"id_centro":centro_ensamble,"nombre":"Ensamblar","minutos_preparacion":0,"minutos_produccion":40}],"clave_operacion":"1b3445c6-e873-4a44-82ee-b4a3ff32c165"});
        let receta_cap=post(&receta_ruta,receta_cap_datos.clone(),201)["data"]["id"].as_u64().unwrap();
        assert_eq!(post(&receta_ruta,receta_cap_datos.clone(),201)["data"]["id"],receta_cap);
        assert_eq!(get(&format!("{receta_ruta}/{receta_cap}"))["operaciones"].as_array().unwrap().len(),2);
        let formulario=pedir("GET",&format!("{receta_ruta}/crear?origen={receta_cap}"),&sesion,"","text/plain","text/html",200);
        assert!(formulario.contains("Cortar")&&formulario.contains("Ensamblar")&&formulario.contains("operaciones_centros[]"));
        let cuentas_antes=(contar(&mut db,"co_asientos"),contar(&mut db,"inv_operaciones"));
        let capacidad1=orden_mrp(receta_cap,bodega,"2",&futura_cap,"1b3445c6-e873-4a44-82ee-b4a3ff32c166");
        let orden_cap1=post(&ordenes,capacidad1.clone(),201)["data"]["id"].as_u64().unwrap();
        assert_eq!(post(&ordenes,capacidad1,201)["data"]["id"],orden_cap1);
        let detalle=get(&format!("{ordenes}/{orden_cap1}"));
        assert_eq!(detalle["operaciones"][0][4],70);
        assert_eq!(detalle["operaciones"][1][4],80);
        assert_eq!(detalle["reservas"][0][1],anterior_cap);
        assert_eq!(detalle["reservas"][0][2],530);
        assert_eq!(detalle["reservas"][0][3],600);
        assert_eq!(detalle["reservas"][1][1],futura_cap);
        assert_eq!(detalle["reservas"][1][2],520);
        assert_eq!(fila_materia(&get(&format!("{ruta}/mrp?hasta={anterior_cap}")),bodega,&anterior_cap)["demanda_directa"],2000);
        let orden_cap2=post(&ordenes,orden_mrp(receta_cap,bodega,"2",&futura_cap,"1b3445c6-e873-4a44-82ee-b4a3ff32c167"),201)["data"]["id"].as_u64().unwrap();
        let detalle=get(&format!("{ordenes}/{orden_cap2}"));
        assert_eq!(detalle["reservas"].as_array().unwrap().len(),4);
        assert_eq!(detalle["reservas"][0][1],anterior_dos);
        assert_eq!(fila_materia(&get(&format!("{ruta}/mrp?hasta={anterior_dos}")),bodega,&anterior_dos)["demanda_directa"],2000);
        let overlaps:u64=db.exec_first("SELECT COUNT(*) FROM inv_fabricacion_reservas a JOIN inv_fabricacion_reservas b ON a.id_empresa=b.id_empresa AND a.id_sucursal=b.id_sucursal AND a.id_centro=b.id_centro AND a.fecha=b.fecha AND a.id<b.id AND a.inicio<b.fin AND b.inicio<a.fin WHERE a.id_empresa=?",(empresa,)).unwrap().unwrap();
        assert_eq!(overlaps,0);
        post(&format!("{centros}/{centro_ensamble}/excepciones"),json!({"fecha":futura_cap,"motivo":"Cerrar jornada reservada","inicio":"","fin":""}),409);
        let carga_ruta=format!("{ruta}/capacidad?desde={anterior_dos}&hasta={futura_cap}");
        let carga=get(&carga_ruta);
        let fila_carga=|carga:&Value,centro,fecha:&str|carga["data"].as_array().unwrap().iter().find(|f|f[0]==centro&&f[2]==fecha).unwrap().clone();
        assert_eq!(fila_carga(&carga,centro_corte,&futura_cap)[3],0);
        assert_eq!(fila_carga(&carga,centro_ensamble,&futura_cap)[4],120);
        post(&format!("{ordenes}/{orden_cap2}/cancelar"),json!({"motivo":"Liberar carga de prueba"}),200);
        let carga=get(&carga_ruta);
        assert_eq!(fila_carga(&carga,centro_ensamble,&futura_cap)[4],80);
        assert_eq!(fila_carga(&carga,centro_corte,&anterior_dos)[4],0);
        let demasiado=orden_mrp(receta_cap,bodega,"1000000",&futura_cap,"1b3445c6-e873-4a44-82ee-b4a3ff32c168");
        let ordenes_antes=contar(&mut db,"inv_fabricacion_ordenes");
        post(&ordenes,demasiado,422);
        assert_eq!(contar(&mut db,"inv_fabricacion_ordenes"),ordenes_antes);
        assert_eq!((contar(&mut db,"co_asientos"),contar(&mut db,"inv_operaciones")),cuentas_antes);
        let html=pedir("GET",&format!("{ordenes}/{orden_cap1}"),&sesion,"","text/plain","text/html",200);
        assert!(html.contains("Operaciones y capacidad")&&html.contains("Cortar")&&html.contains("08:50"));
        let html=pedir("GET",&carga_ruta,&sesion,"","text/plain","text/html",200);
        assert!(html.contains("Capacidad de fabricación")&&html.contains("Utilización"));
        let reprogramar=format!("{ordenes}/{orden_cap1}/reprogramar");
        let cambio=json!({"fecha_prevista":anterior_cap,"motivo":"Adelantar orden","clave_operacion":"1b3445c6-e873-4a44-82ee-b4a3ff32c169"});
        pedir("POST",&reprogramar,&sesion_ajena,&cambio.to_string(),"application/json","application/json",404);
        post(&reprogramar,cambio.clone(),200);
        post(&reprogramar,cambio,200);
        let detalle=get(&format!("{ordenes}/{orden_cap1}"));
        assert_eq!(detalle["reprogramaciones"].as_array().unwrap().len(),1);
        assert_eq!(detalle["reprogramaciones"][0][1],futura_cap);
        assert_eq!(detalle["reprogramaciones"][0][2],anterior_cap);
        assert_eq!(detalle["reservas_historicas"].as_array().unwrap().len(),2);
        let reservas=detalle["reservas"].clone();
        assert_eq!(reservas[0][1],anterior_dos);
        post(&reprogramar,json!({"fecha_prevista":hoy,"motivo":"Sin capacidad","clave_operacion":"1b3445c6-e873-4a44-82ee-b4a3ff32c170"}),422);
        let detalle=get(&format!("{ordenes}/{orden_cap1}"));
        assert_eq!(detalle["reservas"],reservas);
        assert_eq!(detalle["reprogramaciones"].as_array().unwrap().len(),1);
        let orden_cap3=post(&ordenes,orden_mrp(receta_cap,bodega,"1",&futura_cap,"1b3445c6-e873-4a44-82ee-b4a3ff32c171"),201)["data"]["id"].as_u64().unwrap();
        let otra_op=get(&format!("{ordenes}/{orden_cap3}"))["operaciones"][0][0].as_u64().unwrap();
        let op1=detalle["operaciones"][0][0].as_u64().unwrap();
        let op2=detalle["operaciones"][1][0].as_u64().unwrap();
        let actuacion=|orden,op,accion:&str|format!("{ordenes}/{orden}/operaciones/{op}/{accion}");
        let accion_datos=|clave:&str|json!({"clave_operacion":clave});
        post(&actuacion(orden_cap1,op2,"iniciar"),accion_datos("1b3445c6-e873-4a44-82ee-b4a3ff32c172"),409);
        let iniciar=accion_datos("1b3445c6-e873-4a44-82ee-b4a3ff32c173");
        pedir("POST",&actuacion(orden_cap1,op1,"iniciar"),&sesion_ajena,&iniciar.to_string(),"application/json","application/json",404);
        let evento=post(&actuacion(orden_cap1,op1,"iniciar"),iniciar.clone(),200)["data"]["evento"].clone();
        assert_eq!(post(&actuacion(orden_cap1,op1,"iniciar"),iniciar,200)["data"]["evento"],evento);
        assert_eq!(fila_materia(&get(&format!("{ruta}/mrp?hasta={hoy}")),bodega,&hoy)["demanda_directa"],2000);
        post(&reprogramar,json!({"fecha_prevista":futura_cap,"motivo":"Operación activa","clave_operacion":"1b3445c6-e873-4a44-82ee-b4a3ff32c174"}),409);
        post(&actuacion(orden_cap3,otra_op,"iniciar"),accion_datos("1b3445c6-e873-4a44-82ee-b4a3ff32c175"),409);
        db.exec_drop("UPDATE inv_fabricacion_ruta_orden SET ultimo_inicio=(CURRENT_TIMESTAMP AT TIME ZONE 'UTC')-INTERVAL '2 minutes',inicio_real=(CURRENT_TIMESTAMP AT TIME ZONE 'UTC')-INTERVAL '2 minutes' WHERE id_empresa=? AND id=?",(empresa,op1)).unwrap();
        post(&actuacion(orden_cap1,op1,"pausar"),json!({"clave_operacion":"1b3445c6-e873-4a44-82ee-b4a3ff32c176","motivo":"Pausa de prueba"}),200);
        let detalle=get(&format!("{ordenes}/{orden_cap1}"));
        assert_eq!(detalle["ejecucion"][0][1],"pausada");
        assert!(detalle["ejecucion"][0][2].as_u64().unwrap()>=120);
        post(&actuacion(orden_cap3,otra_op,"iniciar"),accion_datos("1b3445c6-e873-4a44-82ee-b4a3ff32c175"),200);
        post(&actuacion(orden_cap1,op1,"reanudar"),accion_datos("1b3445c6-e873-4a44-82ee-b4a3ff32c177"),409);
        post(&format!("{ordenes}/{orden_cap3}/cancelar"),json!({"motivo":"Tiene operación ejecutándose"}),409);
        post(&actuacion(orden_cap3,otra_op,"completar"),accion_datos("1b3445c6-e873-4a44-82ee-b4a3ff32c178"),200);
        post(&actuacion(orden_cap1,op1,"reanudar"),accion_datos("1b3445c6-e873-4a44-82ee-b4a3ff32c177"),200);
        post(&actuacion(orden_cap1,op1,"completar"),accion_datos("1b3445c6-e873-4a44-82ee-b4a3ff32c179"),200);
        post(&format!("{ordenes}/{orden_cap3}/cancelar"),json!({"motivo":"Liberar orden secundaria"}),200);
        let carga=get(&carga_ruta);
        assert_eq!(fila_carga(&carga,centro_corte,&anterior_dos)[4],0);
        let linea_cap=db.exec_first::<u64,_>("SELECT id FROM inv_fabricacion_consumos WHERE id_empresa=? AND id_orden=?",(empresa,orden_cap1)).unwrap().unwrap();
        let produccion_cap=json!({"cantidad_real":{(linea_cap.to_string()):"2"},"merma_real":{(linea_cap.to_string()):"0"}});
        post(&format!("{ordenes}/{orden_cap1}/calidad"),json!({"resultado":"aprobada","cantidad_aceptada":"2","observacion":"Conforme","clave_operacion":"1b3445c6-e873-4a44-82ee-b4a3ff32c180"}),200);
        post(&format!("{ordenes}/{orden_cap1}/completar"),produccion_cap.clone(),409);
        post(&actuacion(orden_cap1,op2,"iniciar"),accion_datos("1b3445c6-e873-4a44-82ee-b4a3ff32c172"),200);
        post(&actuacion(orden_cap1,op2,"completar"),accion_datos("1b3445c6-e873-4a44-82ee-b4a3ff32c181"),200);
        let detalle=get(&format!("{ordenes}/{orden_cap1}"));
        assert!(detalle["ejecucion"].as_array().unwrap().iter().all(|e|e[1]=="completada"));
        assert_eq!(detalle["eventos_operacion"].as_array().unwrap().len(),6);
        assert_eq!((contar(&mut db,"co_asientos"),contar(&mut db,"inv_operaciones")),cuentas_antes);
        post(&format!("{ordenes}/{orden_cap1}/completar"),produccion_cap,200);
        assert_eq!(existencia(&mut db,final_cap).unwrap().0,2000);
        let asiento_cap:u64=db.exec_first("SELECT id_asiento FROM inv_fabricacion_ordenes WHERE id_empresa=? AND id=?",(empresa,orden_cap1)).unwrap().unwrap();
        let (debe,haber):(u64,u64)=db.exec_first("SELECT SUM(debe),SUM(haber) FROM co_lineas WHERE id_empresa=? AND id_asiento=?",(empresa,asiento_cap)).unwrap().unwrap();
        assert_eq!(debe,haber);
        post(&format!("{ordenes}/{orden_cap1}/revertir"),json!({"motivo":"Revertir producción de prueba"}),200);
        assert_eq!(existencia(&mut db,final_cap).unwrap().0,0);
        assert_eq!(get(&format!("{ordenes}/{orden_cap1}"))["eventos_operacion"].as_array().unwrap().len(),6);
        // Producción fraccionada, asignación de costos reales y reversión contable.
        let orden_parcial=post(&ordenes,orden_mrp(receta,bodega,"4",&hoy,"1b3445c6-e873-4a44-82ee-b4a3ff32c182"),201)["data"]["id"].as_u64().unwrap();
        let parcial=format!("{ordenes}/{orden_parcial}");
        let movimientos=format!("{parcial}/parciales");
        let estado_parcial=||get(&parcial)["parciales"].clone();
        let linea_parcial=db.exec_first::<u64,_>("SELECT id FROM inv_fabricacion_consumos WHERE id_empresa=? AND id_orden=?",(empresa,orden_parcial)).unwrap().unwrap();
        assert!(pedir("GET",&parcial,&sesion,"","text/plain","text/html",200).contains("Producción parcial y costos"));
        assert_eq!(fila_materia(&get(&format!("{ruta}/mrp?hasta={hoy}")),bodega,&hoy)["demanda_directa"],8800);
        let consumo=json!({"cantidad_real":{(linea_parcial.to_string()):"4"},"merma_real":{(linea_parcial.to_string()):"0.5"},"id_cuenta_merma":merma,"clave_operacion":"1b3445c6-e873-4a44-82ee-b4a3ff32c183"});
        let lote_consumo=post(&format!("{movimientos}/consumir"),consumo.clone(),201)["data"]["lote"].as_u64().unwrap();
        assert_eq!(post(&format!("{movimientos}/consumir"),consumo,200)["data"]["lote"],lote_consumo);
        assert_eq!(estado_parcial()["saldo_proceso"],880);
        assert_eq!(estado_parcial()["merma_extraordinaria"],20);
        assert_eq!(existencia(&mut db,materia),Some((6500,20000)));
        assert_eq!(fila_materia(&get(&format!("{ruta}/mrp?hasta={hoy}")),bodega,&hoy)["demanda_directa"],4300);
        post(&format!("{movimientos}/cerrar"),json!({"motivo":"Cierre prematuro"}),409);
        let periodo:u64=db.exec_first("SELECT id FROM co_periodos WHERE id_empresa=? AND nombre='Actual'",(empresa,)).unwrap().unwrap();
        let numero:u64=db.exec_first("SELECT MAX(numero)+1 FROM co_asientos WHERE id_empresa=?",(empresa,)).unwrap().unwrap();
        let fuente_asiento=insertar_id(&mut db,"INSERT INTO co_asientos(id_empresa,id_periodo,numero,fecha,concepto,total) VALUES (?,?,?,?,'Mano de obra aplicada',1000)",(empresa,periodo,numero,&hoy)).unwrap();
        let fuente_linea=insertar_id(&mut db,"INSERT INTO co_lineas(id_empresa,id_asiento,id_cuenta,debe,haber) VALUES (?,?,?,1000,0)",(empresa,fuente_asiento,merma)).unwrap();
        db.exec_drop("INSERT INTO co_lineas(id_empresa,id_asiento,id_cuenta,debe,haber) VALUES (?,?,?,0,1000)",(empresa,fuente_asiento,recepciones_por_facturar)).unwrap();
        assert!(get(&format!("{parcial}/costos-disponibles?q=obra")).to_string().contains("Mano de obra aplicada"));
        let mut conversion=json!({"clase_conversion":"mano_obra","id_fuente_linea":fuente_linea,"importe":"2.00","clave_operacion":"1b3445c6-e873-4a44-82ee-b4a3ff32c184"});
        pedir("POST",&format!("{movimientos}/convertir"),&sesion_ajena,&conversion.to_string(),"application/json","application/json",404);
        let lote_conversion=post(&format!("{movimientos}/convertir"),conversion.clone(),201)["data"]["lote"].as_u64().unwrap();
        assert_eq!(estado_parcial()["saldo_proceso"],1080);
        let asiento_conversion:u64=db.exec_first("SELECT id_asiento FROM inv_fabricacion_lotes WHERE id=?",(lote_conversion,)).unwrap().unwrap();
        let partidas:Vec<(u64,u64,u64)>=db.exec("SELECT id_cuenta,debe,haber FROM co_lineas WHERE id_empresa=? AND id_asiento=? ORDER BY debe DESC",(empresa,asiento_conversion)).unwrap();
        assert_eq!(partidas,[(proceso,200,0),(merma,0,200)]);
        let fuente_reversion=format!("/contabilidad/asientos/{fuente_asiento}/revertir");
        post(&fuente_reversion,json!({"fecha":hoy,"motivo":"Reversión con costo asignado"}),409);
        let gasto_proyecto=insertar_id(&mut db,"INSERT INTO co_cuentas(id_empresa,codigo,nombre,clase,auxiliar,activo,efectivo) VALUES (?,'511','Gasto proyecto MRP','gasto',TRUE,TRUE,FALSE)",(empresa,)).unwrap();
        let proyecto=post("/proyectos",json!({"nombre":"Proyecto comparte gasto de fábrica","inicio":hoy,"clave_operacion":"1b3445c6-e873-4a44-82ee-b4a3ff32c193"}),201)["data"]["id"].as_u64().unwrap();
        post(&format!("/proyectos/{proyecto}/estado"),json!({"estado":"activo","motivo":"Prueba de disponibilidad"}),200);
        let ruta_costos=format!("/proyectos/{proyecto}/costos");
        let mut costo_proyecto=json!({"id_fuente_linea":fuente_linea,"id_cuenta_proyecto":gasto_proyecto,"tipo":"mano_obra","importe":"8.01","motivo":"Asignación compartida","clave_operacion":"1b3445c6-e873-4a44-82ee-b4a3ff32c194"});
        post(&ruta_costos,costo_proyecto.clone(),422);
        costo_proyecto["importe"]=json!("1.00");
        let registro_costo=post(&ruta_costos,costo_proyecto,201)["data"]["registro"].as_u64().unwrap();
        assert!(get(&format!("{parcial}/costos-disponibles?q=obra")).to_string().contains("USD 7.00 disponible"));
        let mut compartido=conversion.clone();compartido["importe"]=json!("7.01");compartido["clave_operacion"]=json!("1b3445c6-e873-4a44-82ee-b4a3ff32c195");
        post(&format!("{movimientos}/convertir"),compartido,422);
        post(&format!("{ruta_costos}/{registro_costo}/revertir"),json!({"motivo":"Liberar costo de proyecto"}),200);
        let mut exceso=conversion.clone(); exceso["importe"]=json!("8.01"); exceso["clave_operacion"]=json!("1b3445c6-e873-4a44-82ee-b4a3ff32c185");
        post(&format!("{movimientos}/convertir"),exceso,422);
        post(&format!("{movimientos}/{lote_consumo}/revertir"),json!({"motivo":"Fuera de secuencia"}),409);
        for _ in 0..2 {post(&format!("{movimientos}/{lote_conversion}/revertir"),json!({"motivo":"Corregir asignación"}),200);}
        assert_eq!(estado_parcial()["saldo_proceso"],880);
        conversion["clave_operacion"]=json!("1b3445c6-e873-4a44-82ee-b4a3ff32c186");
        post(&format!("{movimientos}/convertir"),conversion,201);
        let primera_produccion=json!({"cantidad":"2","importe":"5.40","clave_operacion":"1b3445c6-e873-4a44-82ee-b4a3ff32c187"});
        post(&format!("{movimientos}/producir"),primera_produccion.clone(),409);
        post(&format!("{parcial}/calidad"),json!({"resultado":"aprobada","cantidad_aceptada":"2","observacion":"Primer lote conforme","clave_operacion":"1b3445c6-e873-4a44-82ee-b4a3ff32c188"}),200);
        post(&format!("{movimientos}/producir"),primera_produccion,201);
        assert_eq!(estado_parcial()["saldo_proceso"],540);
        assert_eq!(existencia(&mut db,terminado),Some((2000,27000)));
        post(&format!("{movimientos}/consumir"),json!({"cantidad_real":{(linea_parcial.to_string()):"4"},"merma_real":{(linea_parcial.to_string()):"0.3"},"clave_operacion":"1b3445c6-e873-4a44-82ee-b4a3ff32c189"}),201);
        assert_eq!(estado_parcial()["saldo_proceso"],1400);
        assert_eq!(existencia(&mut db,materia),Some((2200,20000)));
        post(&format!("{movimientos}/convertir"),json!({"clase_conversion":"indirectos","id_fuente_linea":fuente_linea,"importe":"1.00","clave_operacion":"1b3445c6-e873-4a44-82ee-b4a3ff32c190"}),201);
        assert_eq!(estado_parcial()["saldo_proceso"],1500);
        post(&format!("{parcial}/calidad"),json!({"resultado":"aprobada","cantidad_aceptada":"4","observacion":"Segundo lote conforme","clave_operacion":"1b3445c6-e873-4a44-82ee-b4a3ff32c191"}),200);
        post(&format!("{movimientos}/producir"),json!({"cantidad":"2","importe":"15.00","clave_operacion":"1b3445c6-e873-4a44-82ee-b4a3ff32c192"}),201);
        let estado=estado_parcial();
        assert_eq!(estado["saldo_proceso"],0);
        assert_eq!(estado["cantidad_producida"],4000);
        assert_eq!(estado["costo_terminado"],2040);
        assert_eq!(estado["costos_conversion"],300);
        assert_eq!(existencia(&mut db,terminado),Some((4000,51000)));
        let cierre=json!({"motivo":"Lotes inspeccionados y costos aplicados"});
        for _ in 0..2 {post(&format!("{movimientos}/cerrar"),cierre.clone(),200);}
        assert_eq!(db.exec_first::<String,_>("SELECT estado FROM inv_fabricacion_ordenes WHERE id=?",(orden_parcial,)).unwrap().as_deref(),Some("completada"));
        for _ in 0..2 {post(&format!("{parcial}/revertir"),json!({"motivo":"Revertir fabricación parcial"}),200);}
        let estado=estado_parcial();
        let lotes=estado["lotes"].as_array().unwrap();
        assert_eq!(lotes.len(),7);
        assert!(lotes.iter().all(|l| l[8].is_u64()&&l[9].is_u64()));
        assert_eq!(estado["saldo_proceso"],0);
        assert_eq!(existencia(&mut db,materia),Some((11000,20000)));
        assert_eq!(existencia(&mut db,terminado).unwrap().0,0);
        for lote in lotes {for id in [lote[8].as_u64().unwrap(),lote[9].as_u64().unwrap()] {let (debe,haber):(u64,u64)=db.exec_first("SELECT SUM(debe),SUM(haber) FROM co_lineas WHERE id_empresa=? AND id_asiento=?",(empresa,id)).unwrap().unwrap(); assert_eq!(debe,haber);}}
        let balance=pedir("GET",&format!("/contabilidad/reportes/balance-financiero?hasta={hoy}"),&sesion,"","text/plain","text/html",200);
        assert!(balance.contains(r#"<td>Movimientos parciales de fabricación</td><td class="text-end">7</td><td class="text-end">0</td>"#));
        assert!(balance.contains(r#"<td>Reversiones parciales de fabricación</td><td class="text-end">7</td><td class="text-end">0</td>"#));
        assert!(!balance.contains("Movimientos valorados de inventario"),"Los movimientos de fabricación ya están asociados a sus asientos");
        post(&fuente_reversion,json!({"fecha":hoy,"motivo":"Costo liberado"}),200);
    }).await.unwrap();
    servidor.abort();
}

#[tokio::test]
#[ignore = "requiere PostgreSQL local descartable aitrol_pruebas"]
async fn pos_y_notas_credito_recibidas_en_postgresql() {
    use serde_json::{Value,json};
    use aitrol::fiscal::{DatosEmision,TipoDocumento,identidad};
    let perfil=std::env::var_os("AITROL_PRUEBA_PERFIL_POSTGRES").unwrap();
    let valores:HashMap<_,_>=dotenvy::from_path_iter(perfil).unwrap().map(Result::unwrap).collect();
    assert_eq!(valores["DB_HOST"],"127.0.0.1");
    assert_eq!(valores["DB_DATABASE"],"aitrol_pruebas");
    let base=configurar_base(&valores).unwrap();
    let mut db=Conexion::abrir(base.clone()).unwrap();
    assert_eq!(db.exec_first::<String,_>("SELECT current_database()",()).unwrap().as_deref(),Some("aitrol_pruebas"));
    let pid=u64::from(std::process::id());
    let ruc=format!("4{:09}001",pid*10+1);let ruc_proveedor=format!("4{:09}001",pid*10+3);
    let empresa=|db:&mut Conexion,ruc:&str|insertar_id(db,"INSERT INTO erp_empresas(ruc,razon_social,direccion,configuracion_inicial_pendiente) VALUES (?,'Empresa descartable POS','Matriz',FALSE)",(ruc,)).unwrap();
    let propia=empresa(&mut db,&ruc);let ajena=empresa(&mut db,&format!("4{:09}001",pid*10+2));
    let usuario=|db:&mut Conexion,empresa|insertar_id(db,"INSERT INTO users(id_empresa,name,email,password,is_admin,activo) VALUES (?,'Prueba POS',?,'prueba',TRUE,TRUE)",(empresa,format!("pos-{empresa}@example.invalid"))).unwrap();
    let admin=usuario(&mut db,propia);let externo=usuario(&mut db,ajena);
    let supervisor=insertar_id(&mut db,"INSERT INTO users(id_empresa,name,email,password,is_admin,activo) VALUES (?,'Supervisor POS',?,'prueba',TRUE,TRUE)",(propia,format!("pos-supervisor-{propia}@example.invalid"))).unwrap();
    let lector=insertar_id(&mut db,"INSERT INTO users(id_empresa,name,email,password,is_admin,activo) VALUES (?,'Lector POS',?,'prueba',FALSE,TRUE)",(propia,format!("pos-lector-{propia}@example.invalid"))).unwrap();
    let sucursal=|db:&mut Conexion,empresa|insertar_id(db,"INSERT INTO erp_sucursales(id_empresa,codigo,nombre,establecimiento_sri,punto_emision_sri) VALUES (?,'M','Matriz','001','001')",(empresa,)).unwrap();
    let matriz=sucursal(&mut db,propia);sucursal(&mut db,ajena);
    let (hoy,anio)=infraestructura::fecha(&mut db).unwrap();let inicio=format!("{anio}-01-01");let fin=format!("{anio}-12-31");
    let periodo=insertar_id(&mut db,"INSERT INTO co_periodos(id_empresa,nombre,desde,hasta) VALUES (?,'Prueba POS',?,?)",(propia,&inicio,&fin)).unwrap();
    let cuenta=|db:&mut Conexion,codigo:&str,clase:&str,efectivo|insertar_id(db,"INSERT INTO co_cuentas(id_empresa,codigo,nombre,clase,auxiliar,activo,efectivo) VALUES (?,?,?,?,TRUE,TRUE,?)",(propia,codigo,codigo,clase,efectivo)).unwrap();
    let clientes=cuenta(&mut db,"120","activo",false);let ventas=cuenta(&mut db,"410","ingreso",false);
    let proveedores=cuenta(&mut db,"210","pasivo",false);let gasto=cuenta(&mut db,"510","gasto",false);let gasto2=cuenta(&mut db,"511","gasto",false);
    let inventario=cuenta(&mut db,"130","activo",false);let costo=cuenta(&mut db,"520","gasto",false);
    let efectivo=cuenta(&mut db,"110","activo",true);let efectivo_banco=cuenta(&mut db,"111","activo",true);
    let caja=insertar_id(&mut db,"INSERT INTO cb_cuentas(id_empresa,id_sucursal,codigo,nombre,tipo,moneda,saldo) VALUES (?,?,'C','Caja','caja','USD',0)",(propia,matriz)).unwrap();
    let banco=insertar_id(&mut db,"INSERT INTO cb_cuentas(id_empresa,id_sucursal,codigo,nombre,tipo,moneda,saldo) VALUES (?,?,'B','Banco','banco','USD',0)",(propia,matriz)).unwrap();
    let cierre=insertar_id(&mut db,"INSERT INTO cb_cierres(id_empresa,id_cuenta,saldo_apertura,id_usuario_creacion,created_at,updated_at) VALUES (?,?,0,?,CURRENT_TIMESTAMP AT TIME ZONE 'UTC',CURRENT_TIMESTAMP AT TIME ZONE 'UTC')",(propia,caja,admin)).unwrap();
    db.exec_drop("INSERT INTO co_integraciones(id_empresa,activa,fecha_inicio,reglas,tesoreria) VALUES (?,TRUE,?,?,?)",(propia,&inicio,json!({"clientes":clientes,"ventas":ventas,"proveedores":proveedores,"compras":gasto,"inventario":inventario,"costo_ventas":costo}).to_string(),json!({(caja.to_string()):efectivo,(banco.to_string()):efectivo_banco}).to_string())).unwrap();
    let persona=insertar_id(&mut db,"INSERT INTO personas(id_tipo_identificacion,identificacion,nombre) VALUES (2,?,'Persona de prueba')",(&ruc_proveedor,)).unwrap();
    let cliente=insertar_id(&mut db,"INSERT INTO erp_clientes(id_empresa,id_persona,activo) VALUES (?,?,TRUE)",(propia,persona)).unwrap();
    let proveedor=insertar_id(&mut db,"INSERT INTO erp_proveedores(id_empresa,id_persona,tipo_identificacion,identificacion,nombre,activo) VALUES (?,?,'ruc',?,'Proveedor de prueba',TRUE)",(propia,persona,&ruc_proveedor)).unwrap();
    let producto=insertar_id(&mut db,"INSERT INTO inv_productos(id_empresa,codigo,nombre,unidad,tipo_producto,iva_codigo,precio_venta,codigo_barras,activo) VALUES (?,'POS-01','Mercadería POS','UN','producto',0,12.50,'POS-BARRA',TRUE)",(propia,)).unwrap();
    let servicio=insertar_id(&mut db,"INSERT INTO inv_productos(id_empresa,codigo,nombre,unidad,tipo_producto,iva_codigo,precio_venta,activo) VALUES (?,'POS-S','Servicio POS','UN','servicio',0,50.00,TRUE)",(propia,)).unwrap();
    let bodega=insertar_id(&mut db,"INSERT INTO inv_bodegas(id_empresa,id_sucursal,codigo,nombre,activo) VALUES (?,?,'B','Bodega',TRUE)",(propia,matriz)).unwrap();
    db.exec_drop("INSERT INTO inv_existencias(id_empresa,id_producto,id_bodega,cantidad,costo_promedio) VALUES (?,?,?,3000,40000)",(propia,producto,bodega)).unwrap();
    let compra=insertar_id(&mut db,"INSERT INTO com_documentos(id_empresa,id_sucursal,modulo,tipo,numero,id_proveedor,tercero,fecha,subtotal,impuesto,total) VALUES (?,?,'compras','documentos','001-001-000000040',?,'Proveedor de prueba',?,2000,0,2000)",(propia,matriz,proveedor,&hoy)).unwrap();
    db.exec_drop("INSERT INTO com_lineas(id_empresa,id_documento,descripcion,cantidad,precio,tasa,subtotal,impuesto,total) VALUES (?,?,'Servicio',1000,200000,0,2000,0,2000)",(propia,compra)).unwrap();
    let asiento=insertar_id(&mut db,"INSERT INTO co_asientos(id_empresa,id_periodo,numero,fecha,concepto,total,origen,id_origen) VALUES (?,?,1,?,'Servicio',2000,'comercial.documento',?)",(propia,periodo,&hoy,compra)).unwrap();
    db.exec_drop("INSERT INTO co_lineas(id_empresa,id_asiento,id_cuenta,debe,haber) VALUES (?,?,?,1200,0),(?,?,?,800,0),(?,?,?,0,2000)",(propia,asiento,gasto,propia,asiento,gasto2,propia,asiento,proveedores)).unwrap();
    drop(db);
    let clave=identidad(DatosEmision{fecha:&hoy,tipo:TipoDocumento::NotaCredito,ruc:&ruc_proveedor,ambiente:1,establecimiento:"001",punto_emision:"001",secuencial:41,codigo_numerico:12345678}).unwrap().clave_acceso;
    let fecha=format!("{}/{}/{}",&hoy[8..],&hoy[5..7],&hoy[..4]);
    let comprobante=format!(r##"<notaCredito id="comprobante" version="1.1.0"><infoTributaria><ambiente>1</ambiente><tipoEmision>1</tipoEmision><razonSocial>Proveedor de prueba</razonSocial><ruc>{ruc_proveedor}</ruc><claveAcceso>{clave}</claveAcceso><codDoc>04</codDoc><estab>001</estab><ptoEmi>001</ptoEmi><secuencial>000000041</secuencial><dirMatriz>Matriz</dirMatriz></infoTributaria><infoNotaCredito><fechaEmision>{fecha}</fechaEmision><tipoIdentificacionComprador>04</tipoIdentificacionComprador><razonSocialComprador>Empresa de prueba</razonSocialComprador><identificacionComprador>{ruc}</identificacionComprador><codDocModificado>01</codDocModificado><numDocModificado>001-001-000000040</numDocModificado><fechaEmisionDocSustento>{fecha}</fechaEmisionDocSustento><totalSinImpuestos>5.00</totalSinImpuestos><valorModificacion>5.00</valorModificacion><moneda>DOLAR</moneda><totalConImpuestos><totalImpuesto><codigo>2</codigo><codigoPorcentaje>0</codigoPorcentaje><baseImponible>5.00</baseImponible><valor>0.00</valor></totalImpuesto></totalConImpuestos><motivo>Descuento de servicio</motivo></infoNotaCredito><detalles><detalle><codigoInterno>S</codigoInterno><descripcion>Servicio</descripcion><cantidad>1.000</cantidad><precioUnitario>5.00</precioUnitario><descuento>0.00</descuento><precioTotalSinImpuesto>5.00</precioTotalSinImpuesto><impuestos><impuesto><codigo>2</codigo><codigoPorcentaje>0</codigoPorcentaje><tarifa>0.00</tarifa><baseImponible>5.00</baseImponible><valor>0.00</valor></impuesto></impuestos></detalle></detalles><ds:Signature xmlns:ds="http://www.w3.org/2000/09/xmldsig#"><ds:SignedInfo><ds:CanonicalizationMethod Algorithm="http://www.w3.org/TR/2001/REC-xml-c14n-20010315"/><ds:SignatureMethod Algorithm="http://www.w3.org/2000/09/xmldsig#rsa-sha1"/><ds:Reference URI="#comprobante"><ds:DigestMethod Algorithm="http://www.w3.org/2000/09/xmldsig#sha1"/><ds:DigestValue>YQ==</ds:DigestValue></ds:Reference></ds:SignedInfo><ds:SignatureValue>YQ==</ds:SignatureValue></ds:Signature></notaCredito>"##);
    let xml=format!(r#"<autorizacion><estado>AUTORIZADO</estado><numeroAutorizacion>{clave}</numeroAutorizacion><fechaAutorizacion>{hoy}T10:00:00</fechaAutorizacion><ambiente>PRUEBAS</ambiente><comprobante><![CDATA[{comprobante}]]></comprobante></autorizacion>"#);
    let mut estado=pruebas::estado_prueba();estado.base=base.clone();
    let autorizaciones=Arc::new(std::sync::Mutex::new(HashMap::from([(clave.clone(),xml.clone())])));let simulacion=autorizaciones.clone();
    let vigencias=Arc::new(std::sync::Mutex::new(HashMap::<String,String>::new()));
    let vigencias_simuladas=vigencias.clone();
    estado.sri_simulado=Some(Arc::new(move|url,soap|{
        let xml=simulacion.lock().unwrap();
        let (clave_sri,xml_sri)=xml.iter().find(|(clave,_)|soap.contains(clave.as_str())).expect("Clave registrada en el simulador");
        if url.ends_with("/ConsultaComprobante") {
            let estados=vigencias_simuladas.lock().unwrap();
            let estado=estados.get(clave_sri).map(String::as_str).unwrap_or("AUTORIZADO");
            if estado=="ERROR" { return (503,"Servicio simulado no disponible".into()); }
            return (200,format!("<Envelope><Body><consultarEstadoAutorizacionComprobanteResponse><EstadoAutorizacionComprobante><claveAcceso>{clave_sri}</claveAcceso><estadoAutorizacion>{estado}</estadoAutorizacion></EstadoAutorizacionComprobante></consultarEstadoAutorizacionComprobanteResponse></Body></Envelope>"));
        }
        (200,format!("<Envelope><Body><autorizacionComprobanteResponse><RespuestaAutorizacionComprobante><claveAccesoConsultada>{clave_sri}</claveAccesoConsultada><numeroComprobantes>1</numeroComprobantes><autorizaciones>{xml_sri}</autorizaciones></RespuestaAutorizacionComprobante></autorizacionComprobanteResponse></Body></Envelope>"))
    }));
    let cookie=|usuario|emitir_sesion(&estado,&HeaderMap::new(),usuario,false).headers()[header::SET_COOKIE].to_str().unwrap().split(';').next().unwrap().to_owned();
    let sesion=cookie(admin);let sesion_ajena=cookie(externo);let sesion_lector=cookie(lector);let sesion_supervisor=cookie(supervisor);
    let app=crate::modulos::comercial::http::rutas().merge(crate::modulos::clientes::http::rutas()).merge(crate::modulos::inventarios::rutas()).merge(crate::modulos::contabilidad::rutas()).with_state(estado);
    let socket=tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();let direccion=socket.local_addr().unwrap();let servidor=tokio::spawn(async move{axum::serve(socket,app).await.unwrap()});
    tokio::task::spawn_blocking(move||{
        let mut db=Conexion::abrir(base).unwrap();
        let pedir=|metodo:&str,ruta:&str,sesion:&str,cuerpo:Option<Value>,acepta:&str,status:u16|{
            let cuerpo=cuerpo.map(|v|v.to_string()).unwrap_or_default();let mut tcp=std::net::TcpStream::connect(direccion).unwrap();tcp.set_read_timeout(Some(Duration::from_secs(30))).unwrap();
            write!(tcp,"{metodo} {ruta} HTTP/1.1\r\nHost: 127.0.0.1:8083\r\nOrigin: http://127.0.0.1:8083\r\nCookie: {sesion}\r\nAccept: {acepta}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{cuerpo}",cuerpo.len()).unwrap();let mut respuesta=String::new();tcp.read_to_string(&mut respuesta).unwrap();
            assert!(respuesta.starts_with(&format!("HTTP/1.1 {status} ")),"{metodo} {ruta}: {respuesta:.2500}");respuesta.split_once("\r\n\r\n").unwrap().1.to_owned()
        };
        let pos="/ventas/punto-de-venta";let notas="/compras/notas-credito/importar";
        assert!(pedir("GET",pos,&sesion,None,"text/html",200).contains("data-pos-cobrar"));
        assert!(pedir("GET",&format!("{pos}/productos?q=POS-BARRA"),&sesion,None,"application/json",200).contains("POS-BARRA"));
        assert!(!pedir("GET",&format!("{pos}/productos?q=POS-BARRA"),&sesion_ajena,None,"application/json",200).contains("POS-BARRA"));
        let contexto=format!("{propia}:{matriz}:{admin}");
        let terminal=pedir("GET",&format!("{pos}/terminal"),"",None,"text/html",200);
        assert!(terminal.contains("pos-terminal-almacen.js")&&terminal.contains("data-terminal-desbloquear")&&!terminal.contains("Empresa descartable POS")&&!terminal.contains("POS-BARRA"));
        if let Some(ruta)=std::env::var_os("AITROL_PRUEBA_TERMINAL_HTML") {std::fs::write(ruta,&terminal).unwrap();}
        let preparar=format!("{pos}/terminal/preparar");
        pedir("GET",&preparar,"",None,"application/json",401);
        pedir("GET",&preparar,&sesion_lector,None,"application/json",403);
        let opciones:Value=serde_json::from_str(&pedir("GET",&preparar,&sesion,None,"application/json",200)).unwrap();
        assert_eq!(opciones["data"]["identidad"]["contexto"],contexto);
        assert_eq!(opciones["data"]["identidad"]["periodo_abierto"],true);
        assert_eq!(opciones["data"]["cajas"][0]["id"],cierre);
        assert_eq!(opciones["data"]["bodegas"][0]["id"],bodega);
        let ruta_preparar=format!("{preparar}?cierre={cierre}&bodega={bodega}");
        pedir("GET",&ruta_preparar,&sesion_ajena,None,"application/json",404);
        let perfil:Value=serde_json::from_str(&pedir("GET",&ruta_preparar,&sesion,None,"application/json",200)).unwrap();
        let datos=&perfil["data"];
        assert_eq!(datos["identidad"]["contexto"],contexto);
        assert_eq!(datos["caja"]["id"],cierre);
        assert_eq!(datos["bodega"]["id"],bodega);
        assert_eq!(datos["productos"][0]["id"],producto);
        assert_eq!(datos["productos"][0]["stock"],3000);
        assert_eq!(datos["productos"][0]["precio"],1250);
        assert_eq!(datos["productos"][1]["id"],servicio);
        assert_eq!(datos["clientes"][0]["id"],cliente);
        db.exec_drop("UPDATE co_periodos SET cerrado_at=CURRENT_TIMESTAMP WHERE id=?",(periodo,)).unwrap();
        let cerrado:Value=serde_json::from_str(&pedir("GET",&preparar,&sesion,None,"application/json",200)).unwrap();
        assert_eq!(cerrado["data"]["identidad"]["periodo_abierto"],false);
        pedir("GET",&ruta_preparar,&sesion,None,"application/json",409);
        db.exec_drop("UPDATE co_periodos SET cerrado_at=NULL WHERE id=?",(periodo,)).unwrap();
        let catalogo:Value=serde_json::from_str(&pedir("GET",&format!("{pos}/productos?q=POS-BARRA&bodega={bodega}"),&sesion,None,"application/json",200)).unwrap();
        assert_eq!(catalogo["results"][0]["stock"],3000);
        let venta=json!({"clave_operacion":"d83221cc-e858-4d9c-9f1c-94c4f74c1882","contexto":contexto,"fecha_operacion":hoy,"id_cierre":cierre,"id_cliente":cliente,"id_bodega":bodega,"lineas":[{"id_producto":producto,"cantidad":"1.000","precio":"12.50","iva":0}],"pagos":[{"forma_pago":"01","importe":"5.00","recibido":"10.00"},{"forma_pago":"20","importe":"7.50","id_cuenta":banco,"referencia":"TEST-TRANSFERENCIA-01"}]});
        let mut anterior=venta.clone();anterior["fecha_operacion"]=json!("2001-01-01");
        pedir("POST",pos,&sesion,Some(anterior),"application/json",409);
        let mut cambio_iva=venta.clone();cambio_iva["lineas"][0]["iva"]=json!(1500);
        pedir("POST",pos,&sesion,Some(cambio_iva),"application/json",409);
        let mut sin_referencia=venta.clone();sin_referencia["pagos"][1]["referencia"]=Value::Null;
        pedir("POST",pos,&sesion,Some(sin_referencia),"application/json",422);
        let ruta_operacion=format!("{pos}/operaciones/{}?contexto={contexto}",venta["clave_operacion"].as_str().unwrap());
        pedir("GET",&ruta_operacion,&sesion,None,"application/json",404);
        let mut invalida=venta.clone();invalida["pagos"][1]["importe"]=json!("7.00");
        pedir("POST",pos,&sesion,Some(invalida),"application/json",422);
        assert_eq!(db.exec_first::<u64,_>("SELECT COUNT(*) FROM com_documentos WHERE id_empresa=? AND modulo='ventas'",(propia,)).unwrap(),Some(0));
        assert_eq!(db.exec_first::<u64,_>("SELECT cantidad FROM inv_existencias WHERE id_empresa=? AND id_producto=?",(propia,producto)).unwrap(),Some(3000));
        pedir("POST",pos,&sesion_ajena,Some(venta.clone()),"application/json",409);
        let resultado=serde_json::from_str::<Value>(&pedir("POST",pos,&sesion,Some(venta.clone()),"application/json",200)).unwrap();let factura=resultado["data"]["id"].as_u64().unwrap();
        assert_eq!(resultado["data"]["total"],"12.50");assert_eq!(resultado["data"]["cobros"][0]["cambio"],"5.00");
        assert_eq!(resultado["data"]["cobros"][1]["referencia"],"TEST-TRANSFERENCIA-01");
        let estado:Value=serde_json::from_str(&pedir("GET",&ruta_operacion,&sesion,None,"application/json",200)).unwrap();
        assert_eq!(estado["data"]["id"],factura);
        pedir("GET",&ruta_operacion,&sesion_ajena,None,"application/json",409);
        let mut duplicada=venta.clone();duplicada["clave_operacion"]=json!("d83221cc-e858-4d9c-9f1c-94c4f74c1883");
        pedir("POST",pos,&sesion,Some(duplicada),"application/json",409);
        let resumen:Value=serde_json::from_str(&pedir("GET",&format!("{pos}/cajas/{cierre}/resumen"),&sesion,None,"application/json",200)).unwrap();
        assert_eq!(resumen["data"]["ventas"],1);assert_eq!(resumen["data"]["ventas_total"],"12.50");assert_eq!(resumen["data"]["ingresos"],"5.00");assert_eq!(resumen["data"]["saldo"],"5.00");
        pedir("GET",&format!("{pos}/cajas/{cierre}/resumen"),&sesion_ajena,None,"application/json",404);
        let repetida=serde_json::from_str::<Value>(&pedir("POST",pos,&sesion,Some(venta.clone()),"application/json",200)).unwrap();assert_eq!(repetida["data"]["id"],factura);
        assert_eq!(db.exec_first::<u64,_>("SELECT cantidad FROM inv_existencias WHERE id_empresa=? AND id_producto=?",(propia,producto)).unwrap(),Some(2000));
        assert_eq!(db.exec_first::<u64,_>("SELECT saldo FROM cb_cuentas WHERE id=?",(caja,)).unwrap(),Some(500));assert_eq!(db.exec_first::<u64,_>("SELECT saldo FROM cb_cuentas WHERE id=?",(banco,)).unwrap(),Some(750));
        assert_eq!(db.exec_first::<u64,_>("SELECT COUNT(*) FROM cb_operaciones WHERE id_empresa=? AND id_factura_venta=?",(propia,factura)).unwrap(),Some(2));
        let fiscal=pedir("GET",&format!("/tributario/comprobantes-electronicos/facturas/{factura}/xml/generado"),&sesion,None,"text/html",200);
        assert!(fiscal.contains("<formaPago>01</formaPago><total>5.00</total>")&&fiscal.contains("<formaPago>20</formaPago><total>7.50</total>"));
        let historial=format!("{pos}/historial");let ticket=format!("{pos}/{factura}/ticket");
        assert!(pedir("GET",&historial,&sesion,None,"text/html",200).contains("Persona de prueba"));
        assert!(!pedir("GET",&historial,&sesion_ajena,None,"text/html",200).contains("Persona de prueba"));
        let impreso=pedir("GET",&ticket,&sesion,None,"text/html",200);assert!(impreso.contains("Mercadería POS")&&impreso.contains("12.50")&&impreso.contains("data-pos-imprimir"));
        assert!(impreso.contains("TEST-TRANSFERENCIA-01")&&impreso.contains("ticket-80"));
        assert!(pedir("GET",&format!("{ticket}?ancho=58"),&sesion,None,"text/html",200).contains("ticket-58"));
        pedir("GET",&ticket,&sesion_ajena,None,"text/html",404);
        let autorizar=|db:&mut Conexion,id:u64,tipo:&str,comprobante:&str|{
            let clave:String=db.exec_first("SELECT datos_factura->>'clave_acceso' FROM com_documentos WHERE id=?",(id,)).unwrap().unwrap();
            let contenido=format!("<autorizacion><estado>AUTORIZADO</estado><numeroAutorizacion>{clave}</numeroAutorizacion><fechaAutorizacion>{hoy}T10:00:00</fechaAutorizacion><ambiente>PRUEBAS</ambiente><comprobante><![CDATA[{comprobante}]]></comprobante></autorizacion>");
            autorizaciones.lock().unwrap().insert(clave,contenido);
            let accion=if tipo=="notas-credito" {"vigencia"}else{"consultar"};
            pedir("POST",&format!("/tributario/comprobantes-electronicos/{tipo}/{id}/accion/{accion}"),&sesion,Some(json!({})),"application/json",200);
        };
        let reembolso=format!("{pos}/{factura}/reembolsos");
        let devolver=json!({"clave_operacion":"550e8400-e29b-41d4-a716-446655440010","id_cuenta":caja,"importe":"5.00","referencia":"Entrega de efectivo"});
        pedir("POST",&reembolso,&sesion,Some(devolver.clone()),"application/json",422);
        autorizar(&mut db,factura,"facturas",&fiscal);
        let ruta_nota=format!("/ventas/documentos/{factura}/nota-credito");
        assert!(pedir("GET",&ruta_nota,&sesion,None,"text/html",200).contains("Mercadería POS"));
        let nota_venta=serde_json::from_str::<Value>(&pedir("POST",&ruta_nota,&sesion,Some(json!({"alcance":"total","reponer":1,"motivo":"Devolución de mercadería POS","clave_operacion":"550e8400-e29b-41d4-a716-446655440011"})),"application/json",201)).unwrap()["data"]["id"].as_u64().unwrap();
        let xml_nota=pedir("GET",&format!("/tributario/comprobantes-electronicos/notas-credito/{nota_venta}/xml/generado"),&sesion,None,"text/html",200);
        pedir("POST",&reembolso,&sesion,Some(devolver.clone()),"application/json",422);
        let historial_producto=format!("/inventarios/productos/{producto}/historial");
        assert!(pedir("GET",&historial_producto,&sesion,None,"text/html",200).contains("Pendiente de aplicación"));
        autorizar(&mut db,nota_venta,"notas-credito",&xml_nota);
        assert_eq!(db.exec_first::<u64,_>("SELECT cantidad FROM inv_existencias WHERE id_empresa=? AND id_producto=?",(propia,producto)).unwrap(),Some(3000));
        let partidas:Vec<(u64,u64,u64)>=db.exec("SELECT l.id_cuenta,l.debe,l.haber FROM co_asientos a JOIN co_lineas l ON l.id_empresa=a.id_empresa AND l.id_asiento=a.id WHERE a.id_empresa=? AND a.origen='comercial.documento' AND a.id_origen=? ORDER BY l.id",(propia,nota_venta)).unwrap();
        assert_eq!(partidas,vec![(clientes,0,1250),(ventas,1250,0),(inventario,400,0),(costo,0,400)]);
        assert!(pedir("GET",&historial_producto,&sesion,None,"text/html",200).contains("Devuelto al inventario"));
        pedir("POST",&format!("/tributario/comprobantes-electronicos/notas-credito/{nota_venta}/accion/aplicar"),&sesion,Some(json!({})),"application/json",200);
        assert_eq!(db.exec_first::<u64,_>("SELECT cantidad FROM inv_existencias WHERE id_empresa=? AND id_producto=?",(propia,producto)).unwrap(),Some(3000));
        assert!(pedir("GET",&reembolso,&sesion,None,"text/html",200).contains("12.50"));
        pedir("POST",&reembolso,&sesion_ajena,Some(devolver.clone()),"application/json",404);
        let mut excesivo=devolver.clone();excesivo["importe"]=json!("5.01");pedir("POST",&reembolso,&sesion,Some(excesivo),"application/json",422);
        let primero=serde_json::from_str::<Value>(&pedir("POST",&reembolso,&sesion,Some(devolver.clone()),"application/json",200)).unwrap()["data"]["id"].as_u64().unwrap();
        assert_eq!(serde_json::from_str::<Value>(&pedir("POST",&reembolso,&sesion,Some(devolver.clone()),"application/json",200)).unwrap()["data"]["id"],primero);
        assert_eq!(db.exec_first::<u64,_>("SELECT saldo FROM cb_cuentas WHERE id=?",(caja,)).unwrap(),Some(0));
        let segundo=json!({"clave_operacion":"550e8400-e29b-41d4-a716-446655440012","id_cuenta":banco,"importe":"7.50","referencia":"Transferencia de devolución"});pedir("POST",&reembolso,&sesion,Some(segundo),"application/json",200);
        assert_eq!(db.exec_first::<u64,_>("SELECT saldo FROM cb_cuentas WHERE id=?",(banco,)).unwrap(),Some(0));
        assert_eq!(db.exec_first::<u64,_>("SELECT COUNT(*) FROM cb_operaciones WHERE id_empresa=? AND id_factura_venta=? AND tipo='egreso'",(propia,factura)).unwrap(),Some(2));
        let cartera=pedir("GET",&format!("/clientes/{cliente}/estado-de-cuenta"),&sesion,None,"text/html",200);assert!(cartera.contains("Reembolso")&&cartera.contains("Transferencia de devolución"));
        let trazabilidad=pedir("GET",&format!("/ventas/documentos/{factura}/trazabilidad"),&sesion,None,"text/html",200);assert!(trazabilidad.contains("Reembolso")&&trazabilidad.contains("Transferencia de devolución"));
        let mut consumidor=json!({"clave_operacion":"550e8400-e29b-41d4-a716-446655440013","id_cierre":cierre,"id_cliente":null,"consumidor_final":true,"id_bodega":bodega,"lineas":[{"id_producto":servicio,"cantidad":"1.000","precio":"50.00"}],"pagos":[{"forma_pago":"01","importe":"50.00","recibido":"50.00"}]});
        let mut supera=consumidor.clone();supera["lineas"][0]["cantidad"]=json!("1.001");supera["pagos"][0]["importe"]=json!("50.05");supera["pagos"][0]["recibido"]=json!("50.05");
        pedir("POST",pos,&sesion,Some(supera),"application/json",422);
        consumidor["id_cliente"]=json!(cliente);pedir("POST",pos,&sesion,Some(consumidor.clone()),"application/json",422);consumidor["id_cliente"]=Value::Null;
        let factura_cf=serde_json::from_str::<Value>(&pedir("POST",pos,&sesion,Some(consumidor),"application/json",200)).unwrap()["data"]["id"].as_u64().unwrap();
        let xml_cf=pedir("GET",&format!("/tributario/comprobantes-electronicos/facturas/{factura_cf}/xml/generado"),&sesion,None,"text/html",200);assert!(xml_cf.contains("<tipoIdentificacionComprador>07</tipoIdentificacionComprador>")&&xml_cf.contains("<identificacionComprador>9999999999999</identificacionComprador>"));
        assert_eq!(db.exec_first::<bool,_>("SELECT id_cliente IS NULL FROM com_documentos WHERE id=?",(factura_cf,)).unwrap(),Some(true));
        autorizar(&mut db,factura_cf,"facturas",&xml_cf);
        pedir("POST",&format!("/ventas/documentos/{factura_cf}/nota-credito"),&sesion,Some(json!({"alcance":"total","motivo":"Prueba consumidor final"})),"application/json",409);
        pedir("GET",notas,&sesion,None,"text/html",200);
        pedir("POST",notas,&sesion_ajena,Some(json!({"id_documento_origen":compra,"xml":xml})),"application/json",404);
        pedir("POST",notas,&sesion,Some(json!({"id_documento_origen":compra,"xml":xml.replace(&ruc,"0000000000001")})),"application/json",422);
        let ruta_cuentas=format!("{notas}/cuentas/{compra}");
        let cuentas:Value=serde_json::from_str(&pedir("GET",&ruta_cuentas,&sesion,None,"application/json",200)).unwrap();
        assert_eq!(cuentas["data"][0]["disponible"],"12.00");assert_eq!(cuentas["data"][1]["disponible"],"8.00");
        pedir("GET",&ruta_cuentas,&sesion_ajena,None,"application/json",404);
        pedir("POST",notas,&sesion,Some(json!({"id_documento_origen":compra,"xml":xml})),"application/json",422);
        pedir("POST",notas,&sesion,Some(json!({"id_documento_origen":compra,"xml":xml,"distribucion":{(gasto.to_string()):"3.00",(gasto2.to_string()):"3.00"}})),"application/json",422);
        let resultado=serde_json::from_str::<Value>(&pedir("POST",notas,&sesion,Some(json!({"id_documento_origen":compra,"xml":xml,"distribucion":{(gasto.to_string()):"3.00",(gasto2.to_string()):"2.00"}})),"application/json",200)).unwrap();let nota=resultado["data"]["id"].as_u64().unwrap();
        let cuentas:Value=serde_json::from_str(&pedir("GET",&ruta_cuentas,&sesion,None,"application/json",200)).unwrap();
        assert_eq!(cuentas["data"][0]["disponible"],"9.00");assert_eq!(cuentas["data"][1]["disponible"],"6.00");
        assert!(pedir("GET",&format!("/compras/notas-credito/{nota}/xml"),&sesion,None,"application/xml",200).contains(&clave));
        let repetida=serde_json::from_str::<Value>(&pedir("POST",notas,&sesion,Some(json!({"id_documento_origen":compra,"clave_acceso":clave})),"application/json",200)).unwrap();assert_eq!(repetida["data"]["id"],nota);
        assert_eq!(db.exec_first::<u64,_>("SELECT COUNT(*) FROM com_sri_consultas WHERE id_empresa=? AND id_documento=? AND estado='AUTORIZADO'",(propia,nota)).unwrap(),Some(1));
        assert_eq!(db.exec_first::<u64,_>("SELECT COUNT(*) FROM co_asientos WHERE id_empresa=? AND origen='comercial.documento' AND id_origen=?",(propia,nota)).unwrap(),Some(1));
        assert_eq!(db.exec_first::<u64,_>("SELECT l.haber FROM co_asientos a JOIN co_lineas l ON l.id_asiento=a.id AND l.id_empresa=a.id_empresa WHERE a.id_empresa=? AND a.id_origen=? AND a.origen='comercial.documento' AND l.id_cuenta=?",(propia,nota,gasto)).unwrap(),Some(300));
        assert_eq!(db.exec_first::<u64,_>("SELECT l.haber FROM co_asientos a JOIN co_lineas l ON l.id_asiento=a.id AND l.id_empresa=a.id_empresa WHERE a.id_empresa=? AND a.id_origen=? AND a.origen='comercial.documento' AND l.id_cuenta=?",(propia,nota,gasto2)).unwrap(),Some(200));
        assert_eq!(db.exec_first::<u64,_>("SELECT l.debe FROM co_asientos a JOIN co_lineas l ON l.id_asiento=a.id AND l.id_empresa=a.id_empresa WHERE a.id_empresa=? AND a.id_origen=? AND a.origen='comercial.documento' AND l.id_cuenta=?",(propia,nota,proveedores)).unwrap(),Some(500));
        let ruta_recibida=format!("/tributario/comprobantes-electronicos/notas-credito-recibidas/{nota}");
        let motivo=json!({"motivo":"Conciliación de anulación fiscal confirmada"});
        assert!(pedir("GET",&ruta_recibida,&sesion,None,"text/html",200).contains("Actualizar vigencia SRI"));
        pedir("POST",&format!("{ruta_recibida}/accion/reprocesar"),&sesion,Some(json!({})),"application/json",409);
        pedir("POST",&format!("{ruta_recibida}/anular-local"),&sesion,Some(motivo.clone()),"application/json",409);
        pedir("POST",&format!("{ruta_recibida}/accion/vigencia"),&sesion_ajena,Some(json!({})),"application/json",404);
        let actualizar=|ruta:&str,clave:&str,estado:&str|{
            vigencias.lock().unwrap().insert(clave.to_owned(),estado.to_owned());
            pedir("POST",&format!("{ruta}/accion/vigencia"),&sesion,Some(json!({})),"application/json",200)
        };
        actualizar(&ruta_recibida,&clave,"PENDIENTE DE ANULAR");
        assert!(pedir("GET",&ruta_recibida,&sesion,None,"text/html",200).contains("Pendiente de anulación"));
        actualizar(&ruta_recibida,&clave,"ERROR");
        assert!(pedir("GET",&ruta_recibida,&sesion,None,"text/html",200).contains("Pendiente de anulación"));
        actualizar(&ruta_recibida,&clave,"AUTORIZADO");
        assert!(pedir("GET",&ruta_recibida,&sesion,None,"text/html",200).contains("Descargar PDF"));
        actualizar(&ruta_recibida,&clave,"ANULADO");
        let anulada=pedir("GET",&ruta_recibida,&sesion,None,"text/html",200);
        assert!(anulada.contains("Anulado por el SRI")&&anulada.contains("Conciliar anulación fiscal")&&!anulada.contains("Descargar PDF"));
        assert!(pedir("GET",&format!("{ruta_recibida}/xml/autorizado"),&sesion,None,"application/xml",200).contains(&clave));
        pedir("GET",&format!("{ruta_recibida}/xml/pdf"),&sesion,None,"text/html",404);
        pedir("POST",&format!("{ruta_recibida}/anular-local"),&sesion_ajena,Some(motivo.clone()),"application/json",404);
        pedir("POST",&format!("{ruta_recibida}/anular-local"),&sesion,Some(motivo.clone()),"application/json",200);
        pedir("POST",&format!("{ruta_recibida}/anular-local"),&sesion,Some(motivo.clone()),"application/json",200);
        assert_eq!(db.exec_first::<bool,_>("SELECT anulado_at IS NOT NULL FROM com_documentos WHERE id=?",(nota,)).unwrap(),Some(true));
        let cuentas:Value=serde_json::from_str(&pedir("GET",&ruta_cuentas,&sesion,None,"application/json",200)).unwrap();
        assert_eq!(cuentas["data"][0]["disponible"],"12.00");assert_eq!(cuentas["data"][1]["disponible"],"8.00");
        assert_eq!(db.exec_first::<u64,_>("SELECT COUNT(*) FROM co_asientos WHERE id_empresa=? AND origen='comercial.anulacion' AND id_origen=?",(propia,nota)).unwrap(),Some(1));
        actualizar(&ruta_recibida,&clave,"AUTORIZADO");
        assert!(pedir("GET",&ruta_recibida,&sesion,None,"text/html",200).contains("Anulado por el SRI"));

        // Una factura a crédito y su nota de crédito con reposición se concilian
        // en orden inverso. Cada reversión debe dejar las existencias y el mayor correctos.
        let venta_credito=json!({"fecha":hoy,"id_tercero":cliente,"forma_pago":"20","plazo_dias":30,"lineas":[{"id_producto":producto,"id_bodega":bodega,"cantidad":"1.000","precio":"12.50","iva_codigo":0}]});
        let credito:Value=serde_json::from_str(&pedir("POST","/ventas/documentos",&sesion,Some(venta_credito),"application/json",201)).unwrap();
        let id_credito=credito["data"]["id"].as_u64().unwrap();
        let clave_credito=credito["data"]["clave_acceso"].as_str().unwrap();
        let ruta_credito=format!("/tributario/comprobantes-electronicos/facturas/{id_credito}");
        let contenido=pedir("GET",&format!("{ruta_credito}/xml/generado"),&sesion,None,"text/html",200);
        autorizar(&mut db,id_credito,"facturas",&contenido);
        let ruta_nota_credito=format!("/ventas/documentos/{id_credito}/nota-credito");
        let id_nota:Value=serde_json::from_str(&pedir("POST",&ruta_nota_credito,&sesion,Some(json!({"alcance":"total","reponer":true,"motivo":"Devolución a crédito","clave_operacion":"550e8400-e29b-41d4-a716-446655440014"})),"application/json",201)).unwrap();
        let id_nota=id_nota["data"]["id"].as_u64().unwrap();
        let ruta_nota=format!("/tributario/comprobantes-electronicos/notas-credito/{id_nota}");
        let clave_nota:String=db.exec_first("SELECT datos_factura->>'clave_acceso' FROM com_documentos WHERE id=?",(id_nota,)).unwrap().unwrap();
        let contenido=pedir("GET",&format!("{ruta_nota}/xml/generado"),&sesion,None,"text/html",200);
        autorizar(&mut db,id_nota,"notas-credito",&contenido);
        assert_eq!(db.exec_first::<u64,_>("SELECT cantidad FROM inv_existencias WHERE id_empresa=? AND id_producto=?",(propia,producto)).unwrap(),Some(3000));
        actualizar(&ruta_nota,&clave_nota,"ANULADO");
        pedir("POST",&format!("{ruta_nota}/anular-local"),&sesion,Some(motivo.clone()),"application/json",200);
        assert_eq!(db.exec_first::<u64,_>("SELECT cantidad FROM inv_existencias WHERE id_empresa=? AND id_producto=?",(propia,producto)).unwrap(),Some(2000));
        assert_eq!(db.exec_first::<String,_>("SELECT datos_factura->>'credito_total' FROM com_documentos WHERE id=?",(id_credito,)).unwrap().as_deref(),Some("0"));
        actualizar(&ruta_credito,clave_credito,"ANULADO");
        pedir("POST",&format!("{ruta_credito}/anular-local"),&sesion,Some(motivo.clone()),"application/json",200);
        pedir("POST",&format!("{ruta_credito}/anular-local"),&sesion,Some(motivo.clone()),"application/json",200);
        pedir("POST",&format!("{ruta_credito}/accion/reprocesar"),&sesion,Some(json!({})),"application/json",409);
        assert_eq!(db.exec_first::<u64,_>("SELECT cantidad FROM inv_existencias WHERE id_empresa=? AND id_producto=?",(propia,producto)).unwrap(),Some(3000));
        assert_eq!(db.exec_first::<u64,_>("SELECT COUNT(*) FROM co_asientos WHERE id_empresa=? AND origen='comercial.anulacion' AND id_origen IN (?,?)",(propia,id_credito,id_nota)).unwrap(),Some(2));

        // Documentos de una devolución física ya contabilizada, con una
        // factura electrónica de proveedor como sustento del transporte.
        let identidad_compra=identidad(DatosEmision{fecha:&hoy,tipo:TipoDocumento::Factura,ruc:&ruc_proveedor,ambiente:1,establecimiento:"001",punto_emision:"001",secuencial:50,codigo_numerico:12345678}).unwrap();
        let compra_fisica=insertar_id(&mut db,"INSERT INTO com_documentos(id_empresa,id_sucursal,modulo,tipo,numero,id_proveedor,tercero,fecha,subtotal,impuesto,total,datos_factura) VALUES (?,?,'compras','documentos',?,?,'Proveedor de prueba',?,400,0,400,?)",(propia,matriz,&identidad_compra.numero,proveedor,&hoy,json!({"clave_acceso":identidad_compra.clave_acceso}).to_string())).unwrap();
        let recepcion=insertar_id(&mut db,"INSERT INTO com_documentos(id_empresa,id_sucursal,modulo,tipo,numero,id_proveedor,tercero,fecha,subtotal,impuesto,total) VALUES (?,?,'compras','recepciones','REC-FISCAL',?,'Proveedor de prueba',?,400,0,400)",(propia,matriz,proveedor,&hoy)).unwrap();
        let linea_recepcion=insertar_id(&mut db,"INSERT INTO com_lineas(id_empresa,id_documento,id_producto,id_bodega,descripcion,cantidad,precio,tasa,subtotal,impuesto,total) VALUES (?,?,?,?,'Mercadería POS',1000,40000,0,400,0,400)",(propia,recepcion,producto,bodega)).unwrap();
        let devolucion=insertar_id(&mut db,"INSERT INTO com_documentos(id_empresa,id_sucursal,modulo,tipo,numero,id_proveedor,emisor,id_documento_origen,tercero,fecha,subtotal,impuesto,total) VALUES (?,?,'compras','notas-credito','NC-FISICA',?,?,?,'Proveedor de prueba',?,200,0,200)",(propia,matriz,proveedor,proveedor,compra_fisica,&hoy)).unwrap();
        let salida=insertar_id(&mut db,"INSERT INTO inv_operaciones(id_empresa,id_usuario,id_producto,id_bodega,tipo,cantidad,costo_unitario,motivo,referencia,huella,created_at) VALUES (?,?,?,?,'salida',500,40000,'Devolución de compra',?, ?,CURRENT_TIMESTAMP)",(propia,admin,producto,bodega,format!("devoluciones-compra/{devolucion}"),format!("{propia:064x}"))).unwrap();
        db.exec_drop("UPDATE inv_existencias SET cantidad=cantidad-500 WHERE id_empresa=? AND id_producto=? AND id_bodega=?",(propia,producto,bodega)).unwrap();
        db.exec_drop("INSERT INTO com_lineas(id_empresa,id_documento,id_linea_recepcion,id_producto,id_bodega,id_operacion,descripcion,cantidad,precio,tasa,subtotal,impuesto,total) VALUES (?,?,?,?,?,?,'Mercadería POS',500,40000,0,200,0,200)",(propia,devolucion,linea_recepcion,producto,bodega,salida)).unwrap();
        let numero_asiento:u64=db.exec_first("SELECT COALESCE(MAX(numero),0)+1 FROM co_asientos WHERE id_empresa=?",(propia,)).unwrap().unwrap();
        let asiento_dev=insertar_id(&mut db,"INSERT INTO co_asientos(id_empresa,id_periodo,numero,fecha,concepto,total,origen,id_origen) VALUES (?,?,?,?,'Devolución física de prueba',200,'comercial.documento',?)",(propia,periodo,numero_asiento,&hoy,devolucion)).unwrap();
        db.exec_drop("INSERT INTO co_lineas(id_empresa,id_asiento,id_cuenta,debe,haber) VALUES (?,?,?,200,0),(?,?,?,0,200)",(propia,asiento_dev,proveedores,propia,asiento_dev,inventario)).unwrap();
        let ruta_guia=format!("/compras/notas-credito/{devolucion}/guia-remision");
        assert!(pedir("GET",&ruta_guia,&sesion,None,"text/html",200).contains("Mercadería POS"));
        pedir("GET",&ruta_guia,&sesion_ajena,None,"text/html",404);
        let transporte=json!({"id_bodega":bodega,"direccion_origen":"Bodega matriz","direccion_destino":"Proveedor","transportista":"Transporte de prueba","identificacion_transportista":ruc_proveedor,"tipo_transportista":"04","placa":"ABC1234","ruta":"Matriz a proveedor","fecha_inicio":hoy,"fecha_fin":hoy});
        pedir("POST",&ruta_guia,&sesion,Some(transporte.clone()),"application/json",200);
        pedir("POST",&ruta_guia,&sesion,Some(transporte),"application/json",200);
        let (clave_guia,xml_guia):(String,String)=db.exec_first("SELECT clave_acceso,xml_generado FROM inv_guias_remision WHERE id_empresa=? AND id_operacion=?",(propia,salida)).unwrap().unwrap();
        assert!(xml_guia.contains("<codDoc>06</codDoc>")&&xml_guia.contains("<motivoTraslado>Devolución de mercadería a proveedor</motivoTraslado>")&&xml_guia.contains(&identidad_compra.numero)&&xml_guia.contains("<cantidad>0.500</cantidad>"));
        assert!(pedir("GET",&format!("/inventarios/movimientos/{salida}/guia-remision"),&sesion,None,"text/html",200).contains("Devolución de compra"));
        let ruta_guia_sri=format!("/tributario/comprobantes-electronicos/guias/{salida}");
        autorizaciones.lock().unwrap().insert(clave_guia.clone(),format!("<autorizacion><estado>AUTORIZADO</estado><numeroAutorizacion>{clave_guia}</numeroAutorizacion><fechaAutorizacion>{hoy}T10:00:00</fechaAutorizacion><comprobante><![CDATA[{xml_guia}]]></comprobante></autorizacion>"));
        pedir("POST",&format!("{ruta_guia_sri}/accion/consultar"),&sesion,Some(json!({})),"application/json",200);
        actualizar(&ruta_guia_sri,&clave_guia,"PENDIENTE DE ANULAR");
        actualizar(&ruta_guia_sri,&clave_guia,"ANULADO");
        assert_eq!(db.exec_first::<String,_>("SELECT estado_sri FROM inv_guias_remision WHERE id_empresa=? AND id_operacion=?",(propia,salida)).unwrap().as_deref(),Some("ANULADO"));
        assert_eq!(db.exec_first::<u64,_>("SELECT cantidad FROM inv_existencias WHERE id_empresa=? AND id_producto=?",(propia,producto)).unwrap(),Some(2500));
        pedir("POST",&format!("{ruta_guia_sri}/accion/reprocesar"),&sesion,Some(json!({})),"application/json",409);
        pedir("POST",&format!("{ruta_guia_sri}/anular-local"),&sesion,Some(motivo),"application/json",403);

        // La casilla desmarcada es un crédito exclusivamente financiero, incluso con IVA.
        let impuesto_ventas=insertar_id(&mut db,"INSERT INTO co_cuentas(id_empresa,codigo,nombre,clase,auxiliar,activo,efectivo) VALUES (?,'220','IVA ventas','pasivo',TRUE,TRUE,FALSE)",(propia,)).unwrap();
        let reglas:String=db.exec_first("SELECT reglas FROM co_integraciones WHERE id_empresa=?",(propia,)).unwrap().unwrap();
        let mut reglas:Value=serde_json::from_str(&reglas).unwrap();reglas["impuesto_ventas"]=json!(impuesto_ventas);
        db.exec_drop("UPDATE co_integraciones SET reglas=? WHERE id_empresa=?",(reglas.to_string(),propia)).unwrap();
        db.exec_drop("INSERT INTO erp_parametros_fiscales(id_empresa,concepto,codigo,nombre,unidad,valor,vigente_desde,activo) VALUES (?,'iva','4','IVA general','porcentaje',15,?,TRUE)",(propia,&hoy)).unwrap();
        db.exec_drop("UPDATE inv_productos SET iva_codigo=4 WHERE id_empresa=? AND id=?",(propia,producto)).unwrap();
        let venta:Value=serde_json::from_str(&pedir("POST","/ventas/documentos",&sesion,Some(json!({"fecha":hoy,"id_tercero":cliente,"forma_pago":"20","plazo_dias":30,"lineas":[{"id_producto":producto,"id_bodega":bodega,"cantidad":"1.000","precio":"12.50","iva_codigo":4}]})),"application/json",201)).unwrap();
        let factura=venta["data"]["id"].as_u64().unwrap();
        let contenido=pedir("GET",&format!("/tributario/comprobantes-electronicos/facturas/{factura}/xml/generado"),&sesion,None,"text/html",200);
        autorizar(&mut db,factura,"facturas",&contenido);
        let antes=db.exec_first::<u64,_>("SELECT cantidad FROM inv_existencias WHERE id_empresa=? AND id_producto=? AND id_bodega=?",(propia,producto,bodega)).unwrap();
        let nota:Value=serde_json::from_str(&pedir("POST",&format!("/ventas/documentos/{factura}/nota-credito"),&sesion,Some(json!({"alcance":"total","motivo":"Descuento comercial sin devolución"})),"application/json",201)).unwrap();
        let nota=nota["data"]["id"].as_u64().unwrap();
        let contenido=pedir("GET",&format!("/tributario/comprobantes-electronicos/notas-credito/{nota}/xml/generado"),&sesion,None,"text/html",200);
        autorizar(&mut db,nota,"notas-credito",&contenido);
        assert_eq!(db.exec_first::<u64,_>("SELECT cantidad FROM inv_existencias WHERE id_empresa=? AND id_producto=? AND id_bodega=?",(propia,producto,bodega)).unwrap(),antes);
        assert_eq!(db.exec_first::<u64,_>("SELECT COUNT(*) FROM com_lineas WHERE id_empresa=? AND id_documento=? AND id_operacion IS NOT NULL",(propia,nota)).unwrap(),Some(0));
        let partidas:Vec<(u64,u64,u64)>=db.exec("SELECT l.id_cuenta,l.debe,l.haber FROM co_asientos a JOIN co_lineas l ON l.id_empresa=a.id_empresa AND l.id_asiento=a.id WHERE a.id_empresa=? AND a.origen='comercial.documento' AND a.id_origen=? ORDER BY l.id",(propia,nota)).unwrap();
        assert_eq!(partidas,vec![(clientes,0,1438),(ventas,1250,0),(impuesto_ventas,188,0)]);

        // El supervisor recupera la venta pactada que quedó pendiente al cerrar la caja.
        let conciliar=format!("{pos}/terminal/conciliar");let revisar=format!("{conciliar}/revisar");
        let pendiente=json!({"clave_operacion":"550e8400-e29b-41d4-a716-446655440081","contexto":contexto,"fecha_operacion":hoy,"id_cierre":cierre,"id_cliente":cliente,"consumidor_final":false,"id_bodega":bodega,"lineas":[{"id_producto":producto,"cantidad":"1.000","precio":"12.50","iva":1500}],"pagos":[{"forma_pago":"01","importe":"14.38","recibido":"15.00"}]});
        for opcion in ["ventas.documentos.index","caja-bancos.movimientos.index"] {
            let permiso=insertar_id(&mut db,"INSERT INTO permisos(id_empresa,opcion,accion) VALUES (?,?,'escribir')",(propia,opcion)).unwrap();
            db.exec_drop("INSERT INTO permiso_usuario(id_empresa,id_usuario,id_permiso,permitido) VALUES (?,?,?,TRUE)",(propia,lector,permiso)).unwrap();
        }
        pedir("POST",&revisar,"",Some(pendiente.clone()),"application/json",401);
        pedir("POST",&revisar,&sesion_lector,Some(pendiente.clone()),"application/json",403);
        pedir("POST",&revisar,&sesion_ajena,Some(pendiente.clone()),"application/json",404);
        let vigente:Value=serde_json::from_str(&pedir("POST",&revisar,&sesion_supervisor,Some(pendiente.clone()),"application/json",200)).unwrap();assert_eq!(vigente["data"]["cerrada"],false);
        let saldo_antes:u64=db.exec_first("SELECT saldo FROM cb_cuentas WHERE id=?",(caja,)).unwrap().unwrap();
        let contado=saldo_antes+1438;
        pedir("POST",&format!("/caja-bancos/cierres/{cierre}/cerrar"),&sesion,Some(json!({"efectivo_contado":format!("{}.{:02}",contado/100,contado%100),"observacion":"Sobrante por venta capturada sin conexión"})),"application/json",200);
        let receptor:Value=serde_json::from_str(&pedir("POST","/caja-bancos/cierres",&sesion_supervisor,Some(json!({"id_cuenta":caja})),"application/json",201)).unwrap();
        let nuevo_cierre=receptor["data"]["id"].as_u64().unwrap();
        let opciones:Value=serde_json::from_str(&pedir("POST",&revisar,&sesion_supervisor,Some(pendiente.clone()),"application/json",200)).unwrap();
        assert_eq!(opciones["data"]["diferencia"],1438);assert_eq!(opciones["data"]["cajas"][0]["id"],nuevo_cierre);
        let solicitud=json!({"venta":pendiente,"id_cierre_destino":nuevo_cierre,"motivo":"Efectivo verificado en arqueo <supervisado>","incluido_arqueo":true,"efectivo_verificado":true});
        let mut sin_entrega=solicitud.clone();sin_entrega["efectivo_verificado"]=json!(false);
        pedir("POST",&conciliar,&sesion_supervisor,Some(sin_entrega),"application/json",422);
        pedir("POST",&conciliar,&sesion_lector,Some(solicitud.clone()),"application/json",403);
        pedir("POST",&conciliar,&sesion_ajena,Some(solicitud.clone()),"application/json",404);
        let mut caja_cerrada=solicitud.clone();caja_cerrada["id_cierre_destino"]=json!(cierre);
        pedir("POST",&conciliar,&sesion_supervisor,Some(caja_cerrada),"application/json",422);
        db.exec_drop("UPDATE inv_productos SET precio_venta=13.00 WHERE id_empresa=? AND id=?",(propia,producto)).unwrap();
        let conciliada:Value=serde_json::from_str(&pedir("POST",&conciliar,&sesion_supervisor,Some(solicitud.clone()),"application/json",200)).unwrap();
        let id=conciliada["data"]["id"].as_u64().unwrap();let cobro=conciliada["data"]["cobros"][0]["id"].as_u64().unwrap();
        assert_eq!(conciliada["data"]["total"],"14.38");assert_eq!(conciliada["data"]["requiere_revision_fiscal"],false);
        assert_eq!(db.exec_first::<u64,_>("SELECT saldo FROM cb_cuentas WHERE id=?",(caja,)).unwrap(),Some(saldo_antes+1438));
        assert_eq!(db.exec_first::<u64,_>("SELECT cantidad FROM inv_existencias WHERE id_empresa=? AND id_producto=? AND id_bodega=?",(propia,producto,bodega)).unwrap(),Some(antes.unwrap()-1000));
        assert_eq!(db.exec_first::<u64,_>("SELECT id_usuario_creacion FROM com_documentos WHERE id=?",(id,)).unwrap(),Some(supervisor));
        assert_eq!(db.exec_first::<u64,_>("SELECT id_cierre FROM cb_asientos WHERE id_operacion=? AND id_empresa=?",(cobro,propia)).unwrap(),Some(nuevo_cierre));
        assert_eq!(db.exec_first::<i64,_>("SELECT diferencia FROM cb_cierres WHERE id=?",(cierre,)).unwrap(),Some(1438));
        let partidas:Vec<(u64,u64,u64)>=db.exec("SELECT l.id_cuenta,l.debe,l.haber FROM co_asientos a JOIN co_lineas l ON l.id_asiento=a.id AND l.id_empresa=a.id_empresa WHERE a.id_empresa=? AND a.origen='tesoreria.operacion' AND a.id_origen=? ORDER BY l.id",(propia,cobro)).unwrap();
        assert_eq!(partidas,vec![(efectivo,1438,0),(clientes,0,1438)]);
        let repetida:Value=serde_json::from_str(&pedir("POST",&conciliar,&sesion_supervisor,Some(solicitud.clone()),"application/json",200)).unwrap();assert_eq!(repetida["data"]["id"],id);
        let repetida:Value=serde_json::from_str(&pedir("POST",pos,&sesion,Some(pendiente.clone()),"application/json",200)).unwrap();assert_eq!(repetida["data"]["id"],id);
        let revisada:Value=serde_json::from_str(&pedir("POST",&revisar,&sesion_supervisor,Some(pendiente.clone()),"application/json",200)).unwrap();assert_eq!(revisada["data"]["registrada"]["id"],id);
        let referencia=pendiente["clave_operacion"].as_str().unwrap();
        assert!(pedir("GET",&format!("{pos}/operaciones/{referencia}?contexto={contexto}"),&sesion,None,"application/json",200).contains("14.38"));
        assert!(pedir("GET",&format!("{pos}/{id}/ticket"),&sesion,None,"text/html",200).contains("Venta conciliada"));
        let detalle=pedir("GET",&format!("/caja-bancos/cierres/{cierre}"),&sesion,None,"text/html",200);assert!(detalle.contains("Sobrante pendiente de explicar")&&detalle.contains("&lt;supervisado&gt;")&&!detalle.contains("<supervisado>"));
        let mut duplicada=solicitud.clone();duplicada["venta"]["clave_operacion"]=json!("550e8400-e29b-41d4-a716-446655440082");
        pedir("POST",&conciliar,&sesion_supervisor,Some(duplicada),"application/json",409);
        let mut modificada=solicitud.clone();modificada["venta"]["pagos"][0]["recibido"]=json!("16.00");
        pedir("POST",&conciliar,&sesion_supervisor,Some(modificada),"application/json",409);
        assert_eq!(db.exec_first::<u64,_>("SELECT COUNT(*) FROM cb_operaciones WHERE id_empresa=? AND id_factura_venta=?",(propia,id)).unwrap(),Some(1));

        // El turno anterior conserva la fecha de venta y registra la entrega del efectivo en la caja actual.
        let ayer:String=db.exec_first("SELECT to_char(CURRENT_TIMESTAMP AT TIME ZONE 'America/Guayaquil' - INTERVAL '1 day','YYYY-MM-DD')",()).unwrap().unwrap();
        if ayer[..4]!=hoy[..4] {
            let inicio_anterior=format!("{}-01-01",&ayer[..4]);let fin_anterior=format!("{}-12-31",&ayer[..4]);
            db.exec_drop("INSERT INTO co_periodos(id_empresa,nombre,desde,hasta) VALUES (?,'Ejercicio anterior de prueba',?,?)",(propia,&inicio_anterior,&fin_anterior)).unwrap();
            db.exec_drop("UPDATE co_integraciones SET fecha_inicio=? WHERE id_empresa=?",(&inicio_anterior,propia)).unwrap();
        }
        let cierre_anterior=insertar_id(&mut db,"INSERT INTO cb_cierres(id_empresa,id_cuenta,saldo_apertura,saldo_cierre,efectivo_contado,diferencia,id_usuario_creacion,created_at,updated_at,cerrado_at) VALUES (?,?,0,0,0,0,?,(CURRENT_TIMESTAMP AT TIME ZONE 'UTC')-INTERVAL '1 day',(CURRENT_TIMESTAMP AT TIME ZONE 'UTC')-INTERVAL '1 day',(CURRENT_TIMESTAMP AT TIME ZONE 'UTC')-INTERVAL '1 day')",(propia,caja,admin)).unwrap();
        let historica=json!({"venta":{"clave_operacion":"550e8400-e29b-41d4-a716-446655440083","contexto":contexto,"fecha_operacion":ayer,"id_cierre":cierre_anterior,"id_cliente":cliente,"consumidor_final":false,"id_bodega":bodega,"lineas":[{"id_producto":servicio,"cantidad":"1.000","precio":"50.00","iva":0}],"pagos":[{"forma_pago":"01","importe":"50.00","recibido":"50.00"}]},"id_cierre_destino":nuevo_cierre,"motivo":"Entrega posterior de efectivo separado y verificado","incluido_arqueo":false,"efectivo_verificado":true});
        let anterior:Value=serde_json::from_str(&pedir("POST",&conciliar,&sesion_supervisor,Some(historica),"application/json",200)).unwrap();
        let id_anterior=anterior["data"]["id"].as_u64().unwrap();let cobro_anterior=anterior["data"]["cobros"][0]["id"].as_u64().unwrap();
        assert_eq!(anterior["data"]["requiere_revision_fiscal"],true);
        assert_eq!(db.exec_first::<String,_>("SELECT CAST(fecha AS TEXT) FROM com_documentos WHERE id=?",(id_anterior,)).unwrap().as_deref(),Some(ayer.as_str()));
        assert_eq!(db.exec_first::<String,_>("SELECT CAST(fecha AS TEXT) FROM co_asientos WHERE id_empresa=? AND id_origen=? AND origen='comercial.documento'",(propia,id_anterior)).unwrap().as_deref(),Some(ayer.as_str()));
        assert_eq!(db.exec_first::<String,_>("SELECT CAST(fecha AS TEXT) FROM co_asientos WHERE id_empresa=? AND id_origen=? AND origen='tesoreria.operacion'",(propia,cobro_anterior)).unwrap().as_deref(),Some(hoy.as_str()));
        assert_eq!(db.exec_first::<u64,_>("SELECT saldo FROM cb_cuentas WHERE id=?",(caja,)).unwrap(),Some(saldo_antes+6438));

        // Las capturas por tarjeta cancelan la cartera, pero el efectivo llega al liquidar el adquirente.
        let puente=insertar_id(&mut db,"INSERT INTO co_cuentas(id_empresa,codigo,nombre,clase,auxiliar,activo,efectivo) VALUES (?,'125','Cobros por liquidar','activo',TRUE,TRUE,FALSE)",(propia,)).unwrap();
        let deduccion=insertar_id(&mut db,"INSERT INTO co_cuentas(id_empresa,codigo,nombre,clase,auxiliar,activo,efectivo) VALUES (?,'126','Deducciones por conciliar','activo',TRUE,TRUE,FALSE)",(propia,)).unwrap();
        let mut reglas:Value=serde_json::from_str(&db.exec_first::<String,_>("SELECT reglas FROM co_integraciones WHERE id_empresa=?",(propia,)).unwrap().unwrap()).unwrap();
        reglas["comisiones"]=json!(gasto2);
        db.exec_drop("UPDATE co_integraciones SET reglas=? WHERE id_empresa=?",(reglas.to_string(),propia)).unwrap();
        let ruta_adq=format!("{pos}/adquirentes");
        let datos_adq=json!({"codigo":"ADQ1","nombre":"Adquirente POS de prueba","id_banco":banco,"id_cuenta_contable":puente});
        pedir("POST",&ruta_adq,&sesion_lector,Some(datos_adq.clone()),"application/json",403);
        pedir("POST",&ruta_adq,&sesion_ajena,Some(datos_adq.clone()),"application/json",422);
        let id_adq=serde_json::from_str::<Value>(&pedir("POST",&ruta_adq,&sesion,Some(datos_adq.clone()),"application/json",201)).unwrap()["data"]["id"].as_u64().unwrap();
        pedir("POST",&ruta_adq,&sesion,Some(datos_adq),"application/json",409);
        let integracion=json!({"activa":true,"fecha_inicio":inicio,"reglas":reglas,"tesoreria":{(caja.to_string()):efectivo,(banco.to_string()):efectivo_banco}});
        let mut invalida=integracion.clone();invalida["reglas"]["clientes"]=json!(puente);pedir("PUT","/contabilidad/integraciones",&sesion,Some(invalida),"application/json",422);
        pedir("PUT","/contabilidad/integraciones",&sesion,Some(integracion),"application/json",303);
        let enlaces:Value=serde_json::from_str(&db.exec_first::<String,_>("SELECT tesoreria FROM co_integraciones WHERE id_empresa=?",(propia,)).unwrap().unwrap()).unwrap();assert_eq!(enlaces[id_adq.to_string()],puente);
        assert!(pedir("GET",pos,&sesion,None,"text/html",200).contains("Por liquidar · Adquirente POS de prueba"));
        let flujo=format!("/contabilidad/reportes/flujo-caja/exportar?desde={inicio}&hasta={hoy}");
        let efectivo_previo=pedir("GET",&flujo,&sesion,None,"text/csv",200);
        let saldo_banco:u64=db.exec_first("SELECT saldo FROM cb_cuentas WHERE id=?",(banco,)).unwrap().unwrap();
        let captura1=json!({"clave_operacion":"550e8400-e29b-41d4-a716-446655440091","contexto":contexto,"fecha_operacion":hoy,"id_cierre":nuevo_cierre,"id_cliente":cliente,"id_bodega":bodega,"lineas":[{"id_producto":servicio,"cantidad":"0.400","precio":"50.00","iva":0}],"pagos":[{"forma_pago":"16","importe":"20.00","id_cuenta":id_adq,"referencia":"AUT-01"}]});
        let mut transferencia=captura1.clone();transferencia["pagos"][0]["forma_pago"]=json!("20");pedir("POST",pos,&sesion,Some(transferencia),"application/json",422);
        let venta1:Value=serde_json::from_str(&pedir("POST",pos,&sesion,Some(captura1.clone()),"application/json",200)).unwrap();
        let factura1=venta1["data"]["id"].as_u64().unwrap();let cobro1=venta1["data"]["cobros"][0]["id"].as_u64().unwrap();
        let mut captura2=captura1.clone();captura2["clave_operacion"]=json!("550e8400-e29b-41d4-a716-446655440092");captura2["lineas"][0]["cantidad"]=json!("0.600");captura2["pagos"][0]["importe"]=json!("30.00");captura2["pagos"][0]["forma_pago"]=json!("19");
        pedir("POST",pos,&sesion,Some(captura2.clone()),"application/json",409);
        captura2["pagos"][0]["referencia"]=json!("AUT-02");
        let venta2:Value=serde_json::from_str(&pedir("POST",pos,&sesion,Some(captura2),"application/json",200)).unwrap();let cobro2=venta2["data"]["cobros"][0]["id"].as_u64().unwrap();let factura2=venta2["data"]["id"].as_u64().unwrap();
        assert_eq!(db.exec_first::<u64,_>("SELECT saldo FROM cb_cuentas WHERE id=?",(id_adq,)).unwrap(),Some(5000));
        assert_eq!(db.exec_first::<u64,_>("SELECT saldo FROM cb_cuentas WHERE id=?",(banco,)).unwrap(),Some(saldo_banco));
        assert_eq!(pedir("GET",&flujo,&sesion,None,"text/csv",200),efectivo_previo);
        let partidas:Vec<(u64,u64,u64)>=db.exec("SELECT l.id_cuenta,l.debe,l.haber FROM co_asientos a JOIN co_lineas l ON l.id_asiento=a.id AND l.id_empresa=a.id_empresa WHERE a.id_empresa=? AND a.origen='tesoreria.operacion' AND a.id_origen=? ORDER BY l.id",(propia,cobro1)).unwrap();assert_eq!(partidas,vec![(puente,2000,0),(clientes,0,2000)]);
        let liquidaciones=format!("{ruta_adq}/{id_adq}/liquidaciones");
        pedir("GET",&liquidaciones,&sesion_ajena,None,"application/json",404);
        assert!(pedir("GET",&liquidaciones,&sesion,None,"text/html",200).contains("AUT-01"));
        pedir("POST",&format!("{ruta_adq}/{id_adq}/estado"),&sesion,Some(json!({"activo":false})),"application/json",409);
        let liquidacion=json!({"clave_operacion":"550e8400-e29b-41d4-a716-446655440093","fecha":hoy,"referencia":"LIQ-POS-01","cobros":{(cobro1.to_string()):"10.00",(cobro2.to_string()):"30.00"},"neto":"36.00","comision":"3.00","deducciones":"1.00","cuenta_deduccion":deduccion,"sustento":"Comprobante de descuento"});
        let mut incorrecta=liquidacion.clone();incorrecta["neto"]=json!("35.00");pedir("POST",&liquidaciones,&sesion,Some(incorrecta),"application/json",422);
        let liquidada=serde_json::from_str::<Value>(&pedir("POST",&liquidaciones,&sesion,Some(liquidacion.clone()),"application/json",200)).unwrap()["data"]["id"].as_u64().unwrap();
        assert_eq!(serde_json::from_str::<Value>(&pedir("POST",&liquidaciones,&sesion,Some(liquidacion.clone()),"application/json",200)).unwrap()["data"]["id"],liquidada);
        let mut repetida=liquidacion.clone();repetida["clave_operacion"]=json!("550e8400-e29b-41d4-a716-446655440094");pedir("POST",&liquidaciones,&sesion,Some(repetida),"application/json",409);
        assert_eq!(db.exec_first::<u64,_>("SELECT saldo FROM cb_cuentas WHERE id=?",(id_adq,)).unwrap(),Some(1000));
        assert_eq!(db.exec_first::<u64,_>("SELECT saldo FROM cb_cuentas WHERE id=?",(banco,)).unwrap(),Some(saldo_banco+3600));
        let balance=pedir("GET",&format!("/contabilidad/reportes/balance-financiero/exportar?hasta={hoy}"),&sesion,None,"text/csv",200);
        assert!(balance.lines().any(|l|l.contains("Cobros por liquidar")&&l.ends_with(";10.00")),"{balance}");
        assert!(balance.lines().any(|l|l.contains("Deducciones por conciliar")&&l.ends_with(";1.00")));
        let efectivo_liquidado=pedir("GET",&flujo,&sesion,None,"text/csv",200);
        let operacion_neta=|csv:&str|csv.lines().find(|l|l.starts_with("operacion;")).unwrap().rsplit(';').next().unwrap().parse::<f64>().unwrap();
        assert!((operacion_neta(&efectivo_liquidado)-operacion_neta(&efectivo_previo)-36.0).abs()<0.001);
        let diario=pedir("GET",&format!("/contabilidad/reportes/libro-diario/exportar?desde={inicio}&hasta={hoy}"),&sesion,None,"text/csv",200);assert!(diario.contains("Liquidación POS"));
        let comprobacion=pedir("GET",&format!("/contabilidad/reportes/balance-comprobacion/exportar?desde={inicio}&hasta={hoy}"),&sesion,None,"text/csv",200);assert!(comprobacion.contains("Cobros por liquidar")&&comprobacion.contains("Deducciones por conciliar"));
        pedir("GET",&format!("/contabilidad/reportes/estado-resultados/exportar?desde={inicio}&hasta={hoy}"),&sesion,None,"text/csv",200);
        pedir("GET",&format!("/contabilidad/reportes/cambios-patrimonio/exportar?desde={inicio}&hasta={hoy}"),&sesion,None,"text/csv",200);
        let partidas:Vec<(u64,u64,u64)>=db.exec("SELECT l.id_cuenta,l.debe,l.haber FROM co_asientos a JOIN co_lineas l ON l.id_asiento=a.id AND l.id_empresa=a.id_empresa WHERE a.id_empresa=? AND a.origen='tesoreria.operacion' AND a.id_origen=? ORDER BY l.id",(propia,liquidada)).unwrap();assert_eq!(partidas,vec![(puente,0,4000),(efectivo_banco,3600,0),(gasto2,300,0),(deduccion,100,0)]);
        let datos:Value=serde_json::from_str(&pedir("GET",&liquidaciones,&sesion,None,"application/json",200)).unwrap();assert_eq!(datos["data"]["saldo"],"10.00");assert_eq!(datos["data"]["capturas"][0]["pendiente"],"10.00");
        let revertir=format!("{liquidaciones}/{liquidada}/revertir");let cancelar=format!("{ruta_adq}/{id_adq}/cobros/{cobro1}/revertir");let motivo=json!({"motivo":"Operación revertida en adquirente","confirmada":true});
        pedir("POST",&cancelar,&sesion,Some(motivo.clone()),"application/json",409);
        let extracto=insertar_id(&mut db,"INSERT INTO cb_extractos(id_empresa,id_cuenta,nombre,importadas,omitidas) VALUES (?,?,'POS-LIQ',1,0)",(propia,banco)).unwrap();
        let linea=insertar_id(&mut db,"INSERT INTO cb_lineas_extracto(id_empresa,id_extracto,id_cuenta,fecha,referencia,descripcion,importe) VALUES (?,?,?,?,'LIQ-POS-01','Liquidación POS',3600)",(propia,extracto,banco,&hoy)).unwrap();
        let partida:u64=db.exec_first("SELECT id FROM cb_asientos WHERE id_empresa=? AND id_operacion=? AND id_cuenta=?",(propia,liquidada,banco)).unwrap().unwrap();
        pedir("POST",&format!("/caja-bancos/conciliacion/{linea}/conciliar"),&sesion,Some(json!({"id_asiento":partida})),"application/json",200);
        pedir("POST",&revertir,&sesion,Some(motivo.clone()),"application/json",409);
        pedir("POST",&format!("/caja-bancos/conciliacion/{linea}/desconciliar"),&sesion,Some(motivo.clone()),"application/json",200);
        pedir("POST",&revertir,&sesion,Some(motivo.clone()),"application/json",200);
        assert_eq!(db.exec_first::<u64,_>("SELECT saldo FROM cb_cuentas WHERE id=?",(id_adq,)).unwrap(),Some(5000));
        assert_eq!(db.exec_first::<u64,_>("SELECT saldo FROM cb_cuentas WHERE id=?",(banco,)).unwrap(),Some(saldo_banco));
        pedir("POST",&cancelar,&sesion,Some(json!({"motivo":"Sin confirmación"})),"application/json",422);
        pedir("POST",&cancelar,&sesion,Some(motivo),"application/json",200);
        assert_eq!(db.exec_first::<u64,_>("SELECT saldo FROM cb_cuentas WHERE id=?",(id_adq,)).unwrap(),Some(3000));
        assert!(pedir("GET",&format!("{pos}/{factura1}/ticket"),&sesion,None,"text/html",200).contains("revertido"));
        let abono=json!({"clave_operacion":"550e8400-e29b-41d4-a716-446655440095","fecha":hoy,"referencia":"LIQ-POS-02","cobros":{(cobro2.to_string()):"30.00"},"neto":"30.00","comision":"0.00","deducciones":"0.00"});
        let abono=serde_json::from_str::<Value>(&pedir("POST",&liquidaciones,&sesion,Some(abono),"application/json",200)).unwrap()["data"]["id"].as_u64().unwrap();
        let xml_factura=pedir("GET",&format!("/tributario/comprobantes-electronicos/facturas/{factura2}/xml/generado"),&sesion,None,"text/html",200);autorizar(&mut db,factura2,"facturas",&xml_factura);
        let credito=serde_json::from_str::<Value>(&pedir("POST",&format!("/ventas/documentos/{factura2}/nota-credito"),&sesion,Some(json!({"alcance":"total","motivo":"Servicio cobrado mediante adquirente cancelado"})),"application/json",201)).unwrap()["data"]["id"].as_u64().unwrap();
        let xml_nota=pedir("GET",&format!("/tributario/comprobantes-electronicos/notas-credito/{credito}/xml/generado"),&sesion,None,"text/html",200);autorizar(&mut db,credito,"notas-credito",&xml_nota);
        let ruta_reembolso=format!("{pos}/{factura2}/reembolsos");
        assert!(pedir("GET",&ruta_reembolso,&sesion,None,"text/html",200).contains("30.00"));
        let devolver=json!({"clave_operacion":"550e8400-e29b-41d4-a716-446655440096","id_cuenta":banco,"importe":"30.00","referencia":"Devolución abonada desde banco"});
        pedir("POST",&ruta_reembolso,&sesion,Some(devolver),"application/json",200);
        assert_eq!(db.exec_first::<u64,_>("SELECT saldo FROM cb_cuentas WHERE id=?",(id_adq,)).unwrap(),Some(0));
        assert_eq!(db.exec_first::<u64,_>("SELECT saldo FROM cb_cuentas WHERE id=?",(banco,)).unwrap(),Some(saldo_banco));
        pedir("POST",&format!("{liquidaciones}/{abono}/revertir"),&sesion,Some(json!({"motivo":"Revertir con reembolso"})),"application/json",409);

        // Reembolso parcial compensado por el adquirente antes de depositar el resto.
        let mut captura3=captura1.clone();captura3["clave_operacion"]=json!("550e8400-e29b-41d4-a716-446655440101");captura3["lineas"][0]["cantidad"]=json!("1.000");captura3["pagos"][0]["importe"]=json!("50.00");captura3["pagos"][0]["referencia"]=json!("AUT-03");
        let venta3:Value=serde_json::from_str(&pedir("POST",pos,&sesion,Some(captura3.clone()),"application/json",200)).unwrap();let factura3=venta3["data"]["id"].as_u64().unwrap();let cobro3=venta3["data"]["cobros"][0]["id"].as_u64().unwrap();
        let ruta_ajuste=format!("{ruta_adq}/{id_adq}/cobros/{cobro3}/ajustes");
        assert!(pedir("GET",&ruta_ajuste,&sesion,None,"text/html",200).contains("Reembolso por nota de crédito"));
        let refund=json!({"tipo":"reembolso","clave_operacion":"550e8400-e29b-41d4-a716-446655440102","fecha":hoy,"referencia":"RF-03","motivo":"Reembolso confirmado por el adquirente","pendiente":"12.00","banco":"0.00","comision_pendiente":"1.00","comision_banco":"0.00","confirmada":true});
        pedir("POST",&ruta_ajuste,&sesion_ajena,Some(refund.clone()),"application/json",404);
        pedir("POST",&ruta_ajuste,&sesion_lector,Some(refund.clone()),"application/json",403);
        pedir("POST",&ruta_ajuste,&sesion,Some(refund.clone()),"application/json",422);
        let xml_factura=pedir("GET",&format!("/tributario/comprobantes-electronicos/facturas/{factura3}/xml/generado"),&sesion,None,"text/html",200);autorizar(&mut db,factura3,"facturas",&xml_factura);
        let linea_factura:u64=db.exec_first("SELECT id FROM com_lineas WHERE id_empresa=? AND id_documento=?",(propia,factura3)).unwrap().unwrap();
        let nc=serde_json::from_str::<Value>(&pedir("POST",&format!("/ventas/documentos/{factura3}/nota-credito"),&sesion,Some(json!({"alcance":"parcial","motivo":"Descuento parcial tarjeta",(format!("cantidad_{linea_factura}")):"0.400"})),"application/json",201)).unwrap()["data"]["id"].as_u64().unwrap();
        let xml_nota=pedir("GET",&format!("/tributario/comprobantes-electronicos/notas-credito/{nc}/xml/generado"),&sesion,None,"text/html",200);autorizar(&mut db,nc,"notas-credito",&xml_nota);
        let mut sin_confirmar=refund.clone();sin_confirmar["confirmada"]=json!(false);pedir("POST",&ruta_ajuste,&sesion,Some(sin_confirmar),"application/json",422);
        let flujo_inicial=pedir("GET",&flujo,&sesion,None,"text/csv",200);
        let r=serde_json::from_str::<Value>(&pedir("POST",&ruta_ajuste,&sesion,Some(refund.clone()),"application/json",200)).unwrap()["data"]["id"].as_u64().unwrap();
        assert_eq!(serde_json::from_str::<Value>(&pedir("POST",&ruta_ajuste,&sesion,Some(refund.clone()),"application/json",200)).unwrap()["data"]["id"],r);
        assert_eq!(db.exec_first::<u64,_>("SELECT saldo FROM cb_cuentas WHERE id=?",(id_adq,)).unwrap(),Some(3700));
        assert_eq!(db.exec_first::<u64,_>("SELECT saldo FROM cb_cuentas WHERE id=?",(banco,)).unwrap(),Some(saldo_banco));
        assert_eq!(pedir("GET",&flujo,&sesion,None,"text/csv",200),flujo_inicial);
        let partidas:Vec<(u64,u64,u64)>=db.exec("SELECT l.id_cuenta,l.debe,l.haber FROM co_asientos a JOIN co_lineas l ON l.id_asiento=a.id AND l.id_empresa=a.id_empresa WHERE a.id_empresa=? AND a.origen='tesoreria.operacion' AND a.id_origen=? ORDER BY l.id",(propia,r)).unwrap();assert_eq!(partidas,vec![(clientes,1200,0),(gasto2,100,0),(puente,0,1300)]);
        let mut excesivo=refund.clone();excesivo["clave_operacion"]=json!("550e8400-e29b-41d4-a716-446655440103");excesivo["referencia"]=json!("RF-EXCESO");excesivo["pendiente"]=json!("9.00");pedir("POST",&ruta_ajuste,&sesion,Some(excesivo),"application/json",422);
        let reversar=format!("{ruta_adq}/{id_adq}/ajustes/{r}/revertir");
        pedir("POST",&reversar,&sesion,Some(json!({"motivo":"Sin confirmación"})),"application/json",422);
        let reversa=json!({"motivo":"El adquirente devolvió el cargo","confirmada":true});
        let rev=serde_json::from_str::<Value>(&pedir("POST",&reversar,&sesion,Some(reversa.clone()),"application/json",200)).unwrap()["data"]["id"].as_u64().unwrap();
        assert_eq!(serde_json::from_str::<Value>(&pedir("POST",&reversar,&sesion,Some(reversa.clone()),"application/json",200)).unwrap()["data"]["id"],rev);
        assert_eq!(db.exec_first::<u64,_>("SELECT saldo FROM cb_cuentas WHERE id=?",(id_adq,)).unwrap(),Some(5000));
        let mut refund2=refund;refund2["clave_operacion"]=json!("550e8400-e29b-41d4-a716-446655440104");refund2["referencia"]=json!("RF-03B");pedir("POST",&ruta_ajuste,&sesion,Some(refund2),"application/json",200);
        let deposito=json!({"clave_operacion":"550e8400-e29b-41d4-a716-446655440105","fecha":hoy,"referencia":"LIQ-POS-03","cobros":{(cobro3.to_string()):"37.00"},"neto":"37.00","comision":"0.00","deducciones":"0.00"});
        pedir("POST",&liquidaciones,&sesion,Some(deposito),"application/json",200);
        let reembolso3=format!("{pos}/{factura3}/reembolsos");
        pedir("POST",&reembolso3,&sesion,Some(json!({"clave_operacion":"550e8400-e29b-41d4-a716-446655440106","id_cuenta":banco,"importe":"8.00","referencia":"Reembolso bancario saldo nota de crédito"})),"application/json",200);
        assert_eq!(db.exec_first::<u64,_>("SELECT saldo FROM cb_cuentas WHERE id=?",(id_adq,)).unwrap(),Some(0));
        assert_eq!(db.exec_first::<u64,_>("SELECT saldo FROM cb_cuentas WHERE id=?",(banco,)).unwrap(),Some(saldo_banco+2900));
        assert!(pedir("GET",&format!("/ventas/documentos/{factura3}/trazabilidad"),&sesion,None,"text/html",200).contains("RF-03B"));

        // Contracargo confirmado, con cargo distribuido entre pendiente y banco y comisiones separadas.
        let mut captura4=captura3;captura4["clave_operacion"]=json!("550e8400-e29b-41d4-a716-446655440110");captura4["pagos"][0]["referencia"]=json!("AUT-04");
        let venta4:Value=serde_json::from_str(&pedir("POST",pos,&sesion,Some(captura4),"application/json",200)).unwrap();let factura4=venta4["data"]["id"].as_u64().unwrap();let cobro4=venta4["data"]["cobros"][0]["id"].as_u64().unwrap();
        let deposito4=json!({"clave_operacion":"550e8400-e29b-41d4-a716-446655440111","fecha":hoy,"referencia":"LIQ-POS-04","cobros":{(cobro4.to_string()):"20.00"},"neto":"20.00","comision":"0.00","deducciones":"0.00"});let liquidada4=serde_json::from_str::<Value>(&pedir("POST",&liquidaciones,&sesion,Some(deposito4),"application/json",200)).unwrap()["data"]["id"].as_u64().unwrap();
        let ruta4=format!("{ruta_adq}/{id_adq}/cobros/{cobro4}/ajustes");
        let cb=json!({"tipo":"contracargo","clave_operacion":"550e8400-e29b-41d4-a716-446655440112","fecha":hoy,"referencia":"CB-04","motivo":"Contracargo del emisor confirmado","pendiente":"10.00","banco":"5.00","comision_pendiente":"1.00","comision_banco":"2.00","confirmada":true});
        let previo=pedir("GET",&flujo,&sesion,None,"text/csv",200);
        let mut mal=cb.clone();mal["pendiente"]=json!("30.00");pedir("POST",&ruta4,&sesion,Some(mal),"application/json",422);
        let cargo=serde_json::from_str::<Value>(&pedir("POST",&ruta4,&sesion,Some(cb.clone()),"application/json",200)).unwrap()["data"]["id"].as_u64().unwrap();
        assert_eq!(serde_json::from_str::<Value>(&pedir("POST",&ruta4,&sesion,Some(cb.clone()),"application/json",200)).unwrap()["data"]["id"],cargo);
        let mut repetido=cb.clone();repetido["clave_operacion"]=json!("550e8400-e29b-41d4-a716-446655440113");pedir("POST",&ruta4,&sesion,Some(repetido),"application/json",409);
        assert_eq!(db.exec_first::<u64,_>("SELECT saldo FROM cb_cuentas WHERE id=?",(id_adq,)).unwrap(),Some(1900));
        assert_eq!(db.exec_first::<u64,_>("SELECT saldo FROM cb_cuentas WHERE id=?",(banco,)).unwrap(),Some(saldo_banco+4200));
        let partidas:Vec<(u64,u64,u64)>=db.exec("SELECT l.id_cuenta,l.debe,l.haber FROM co_asientos a JOIN co_lineas l ON l.id_asiento=a.id AND l.id_empresa=a.id_empresa WHERE a.id_empresa=? AND a.origen='tesoreria.operacion' AND a.id_origen=? ORDER BY l.id",(propia,cargo)).unwrap();assert_eq!(partidas,vec![(clientes,1500,0),(gasto2,300,0),(puente,0,1100),(efectivo_banco,0,700)]);
        let posterior=pedir("GET",&flujo,&sesion,None,"text/csv",200);assert!((operacion_neta(&posterior)-operacion_neta(&previo)+7.0).abs()<0.001);
        let datos:Value=serde_json::from_str(&pedir("GET",&ruta4,&sesion,None,"application/json",200)).unwrap();assert_eq!(datos["data"]["pendiente"],"19.00");assert_eq!(datos["data"]["banco"],"16.00");
        assert!(pedir("GET",&format!("/clientes/{cliente}/estado-de-cuenta"),&sesion,None,"text/html",200).contains("Contracargo"));
        let numero4:String=db.exec_first("SELECT numero FROM com_documentos WHERE id=?",(factura4,)).unwrap().unwrap();
        let por_cobrar=format!("/clientes/reportes/cuentas-por-cobrar?q={numero4}");
        let reporte=pedir("GET",&por_cobrar,&sesion,None,"text/html",200);assert!(reporte.contains(&numero4)&&reporte.contains("USD 15.00"));
        assert!(pedir("GET","/clientes/documentos/comprobantes-de-pago?q=CB-04",&sesion,None,"text/html",200).contains("Contracargo"));
        assert!(pedir("GET",&format!("{pos}/{factura4}/ticket"),&sesion,None,"text/html",200).contains("Contracargo"));
        let reversa4=format!("{ruta_adq}/{id_adq}/ajustes/{cargo}/revertir");
        pedir("POST",&format!("{liquidaciones}/{liquidada4}/revertir"),&sesion,Some(json!({"motivo":"Abono con contracargo activo"})),"application/json",409);
        let extracto=insertar_id(&mut db,"INSERT INTO cb_extractos(id_empresa,id_cuenta,nombre,importadas,omitidas) VALUES (?,?,'POS-CB',1,0)",(propia,banco)).unwrap();
        let linea=insertar_id(&mut db,"INSERT INTO cb_lineas_extracto(id_empresa,id_extracto,id_cuenta,fecha,referencia,descripcion,importe) VALUES (?,?,?,?,'CB-04','Contracargo POS',-700)",(propia,extracto,banco,&hoy)).unwrap();
        let partida:u64=db.exec_first("SELECT id FROM cb_asientos WHERE id_empresa=? AND id_operacion=? AND id_cuenta=?",(propia,cargo,banco)).unwrap().unwrap();
        pedir("POST",&format!("/caja-bancos/conciliacion/{linea}/conciliar"),&sesion,Some(json!({"id_asiento":partida})),"application/json",200);
        pedir("POST",&reversa4,&sesion,Some(reversa.clone()),"application/json",409);
        pedir("POST",&format!("/caja-bancos/conciliacion/{linea}/desconciliar"),&sesion,Some(json!({"motivo":"Contracargo resuelto a favor"})),"application/json",200);
        pedir("POST",&reversa4,&sesion,Some(reversa.clone()),"application/json",200);
        assert_eq!(db.exec_first::<u64,_>("SELECT saldo FROM cb_cuentas WHERE id=?",(id_adq,)).unwrap(),Some(3000));
        assert_eq!(db.exec_first::<u64,_>("SELECT saldo FROM cb_cuentas WHERE id=?",(banco,)).unwrap(),Some(saldo_banco+4900));
        assert!(!pedir("GET",&por_cobrar,&sesion,None,"text/html",200).contains("USD 15.00"));
        let solo_banco=json!({"tipo":"contracargo","clave_operacion":"550e8400-e29b-41d4-a716-446655440114","fecha":hoy,"referencia":"CB-04B","motivo":"Cargo bancario por contracargo","pendiente":"0.00","banco":"3.00","comision_pendiente":"0.00","comision_banco":"1.00","confirmada":true});
        let cargo_banco=serde_json::from_str::<Value>(&pedir("POST",&ruta4,&sesion,Some(solo_banco),"application/json",200)).unwrap()["data"]["id"].as_u64().unwrap();
        assert_eq!(db.exec_first::<u64,_>("SELECT COUNT(*) FROM cb_asientos WHERE id_empresa=? AND id_operacion=? AND id_cuenta=?",(propia,cargo_banco,id_adq)).unwrap(),Some(0));
        let datos:Value=serde_json::from_str(&pedir("GET",&ruta4,&sesion,None,"application/json",200)).unwrap();assert_eq!(datos["data"]["banco"],"17.00");
        pedir("POST",&format!("{ruta_adq}/{id_adq}/ajustes/{cargo_banco}/revertir"),&sesion,Some(reversa.clone()),"application/json",200);
        pedir("POST",&format!("{liquidaciones}/{liquidada4}/revertir"),&sesion,Some(json!({"motivo":"Abono revertido externamente"})),"application/json",200);
        assert_eq!(db.exec_first::<u64,_>("SELECT saldo FROM cb_cuentas WHERE id=?",(id_adq,)).unwrap(),Some(5000));

        // Una disputa conserva sus notificaciones, plazos y resolución sin contabilizar hasta el débito efectivo.
        let ruta_disputa=format!("{ruta_adq}/{id_adq}/cobros/{cobro4}/disputas");
        let ruta_disputas=format!("{ruta_adq}/{id_adq}/disputas");
        let apertura=json!({"clave_operacion":"550e8400-e29b-41d4-a716-446655440120","referencia":"DIS-04","motivo":"Cliente desconoce parte de la compra","evidencia":"Notificación adquirente 04","fecha_apertura":hoy,"fecha_limite":hoy,"importe":"20.00","confirmada":true});
        let movimientos_antes:u64=db.exec_first("SELECT COUNT(*) FROM cb_operaciones WHERE id_empresa=?",(propia,)).unwrap().unwrap();
        let asientos_antes:u64=db.exec_first("SELECT COUNT(*) FROM co_asientos WHERE id_empresa=?",(propia,)).unwrap().unwrap();
        pedir("POST",&ruta_disputa,&sesion_ajena,Some(apertura.clone()),"application/json",404);
        pedir("POST",&ruta_disputa,&sesion_lector,Some(apertura.clone()),"application/json",403);
        let mut invalida=apertura.clone();invalida["confirmada"]=json!(false);pedir("POST",&ruta_disputa,&sesion,Some(invalida),"application/json",422);
        let mut exceso=apertura.clone();exceso["importe"]=json!("50.01");pedir("POST",&ruta_disputa,&sesion,Some(exceso),"application/json",422);
        let caso=serde_json::from_str::<Value>(&pedir("POST",&ruta_disputa,&sesion,Some(apertura.clone()),"application/json",200)).unwrap()["data"]["id"].as_str().unwrap().to_string();
        assert_eq!(serde_json::from_str::<Value>(&pedir("POST",&ruta_disputa,&sesion,Some(apertura.clone()),"application/json",200)).unwrap()["data"]["id"],caso);
        let mut distinta=apertura.clone();distinta["motivo"]=json!("Motivo modificado");pedir("POST",&ruta_disputa,&sesion,Some(distinta),"application/json",409);
        let mut duplicada=apertura.clone();duplicada["clave_operacion"]=json!("550e8400-e29b-41d4-a716-446655440121");pedir("POST",&ruta_disputa,&sesion,Some(duplicada.clone()),"application/json",409);
        duplicada["referencia"]=json!("DIS-04-EXCESO");duplicada["importe"]=json!("31.00");pedir("POST",&ruta_disputa,&sesion,Some(duplicada),"application/json",422);
        assert_eq!(db.exec_first::<u64,_>("SELECT COUNT(*) FROM cb_operaciones WHERE id_empresa=?",(propia,)).unwrap(),Some(movimientos_antes));
        assert_eq!(db.exec_first::<u64,_>("SELECT COUNT(*) FROM co_asientos WHERE id_empresa=?",(propia,)).unwrap(),Some(asientos_antes));
        let ruta_estado=format!("{ruta_disputa}/{caso}/estado");
        let caso_actual=||serde_json::from_str::<Value>(&pedir("GET",&ruta_disputa,&sesion,None,"application/json",200)).unwrap()["data"]["casos"][0].clone();
        assert_eq!(caso_actual()["estado"],"abierta");assert_eq!(caso_actual()["debitado"],"0.00");
        assert!(pedir("GET",&ruta_disputas,&sesion,None,"text/html",200).contains("DIS-04"));
        assert!(pedir("GET",&format!("{ruta4}?caso={caso}"),&sesion,None,"text/html",200).contains("DIS-04"));
        let cancelar_captura=format!("{ruta_adq}/{id_adq}/cobros/{cobro4}/revertir");
        pedir("POST",&cancelar_captura,&sesion,Some(json!({"motivo":"Cancelación durante disputa","confirmada":true})),"application/json",409);
        let evidencia=json!({"clave_operacion":"550e8400-e29b-41d4-a716-446655440122","accion":"evidencia","fecha":hoy,"motivo":"Factura y autorización aportadas","evidencia":"SUST-04","confirmada":true});
        pedir("POST",&ruta_estado,&sesion_lector,Some(evidencia.clone()),"application/json",403);
        pedir("POST",&ruta_estado,&sesion,Some(evidencia.clone()),"application/json",200);
        pedir("POST",&ruta_estado,&sesion,Some(evidencia),"application/json",200);
        assert_eq!(caso_actual()["estado"],"respondida");assert_eq!(caso_actual()["eventos"].as_array().unwrap().len(),2);
        let resolucion=json!({"clave_operacion":"550e8400-e29b-41d4-a716-446655440123","accion":"resolver","resultado":"perdida","fecha":hoy,"motivo":"Resultado comunicado","evidencia":"RES-04","confirmada":true});
        pedir("POST",&ruta_estado,&sesion,Some(resolucion.clone()),"application/json",409);
        let mut debito_caso=cb.clone();debito_caso["clave_operacion"]=json!("550e8400-e29b-41d4-a716-446655440124");debito_caso["referencia"]=json!("CB-DIS-04");debito_caso["pendiente"]=json!("12.00");debito_caso["banco"]=json!("0.00");debito_caso["comision_pendiente"]=json!("1.00");debito_caso["comision_banco"]=json!("0.00");
        pedir("POST",&ruta4,&sesion,Some(debito_caso.clone()),"application/json",422);
        debito_caso["caso"]=json!(caso);
        let cargo_caso=serde_json::from_str::<Value>(&pedir("POST",&ruta4,&sesion,Some(debito_caso.clone()),"application/json",200)).unwrap()["data"]["id"].as_u64().unwrap();
        assert_eq!(serde_json::from_str::<Value>(&pedir("POST",&ruta4,&sesion,Some(debito_caso.clone()),"application/json",200)).unwrap()["data"]["id"],cargo_caso);
        assert_eq!(caso_actual()["debitado"],"12.00");assert_eq!(caso_actual()["restante"],"8.00");assert_eq!(caso_actual()["eventos"][2]["operacion"],cargo_caso);
        assert_eq!(db.exec_first::<u64,_>("SELECT saldo FROM cb_cuentas WHERE id=?",(id_adq,)).unwrap(),Some(3700));
        let mut exceso=debito_caso.clone();exceso["clave_operacion"]=json!("550e8400-e29b-41d4-a716-446655440125");exceso["referencia"]=json!("CB-DIS-EXCESO");exceso["pendiente"]=json!("9.00");pedir("POST",&ruta4,&sesion,Some(exceso.clone()),"application/json",422);
        let mut parcial=resolucion.clone();parcial["resultado"]=json!("parcial");pedir("POST",&ruta_estado,&sesion,Some(parcial),"application/json",200);
        assert_eq!(caso_actual()["estado"],"parcial");
        exceso["pendiente"]=json!("1.00");pedir("POST",&ruta4,&sesion,Some(exceso),"application/json",409);
        let revertir_caso=format!("{ruta_adq}/{id_adq}/ajustes/{cargo_caso}/revertir");
        let reversion_caso=serde_json::from_str::<Value>(&pedir("POST",&revertir_caso,&sesion,Some(reversa.clone()),"application/json",200)).unwrap()["data"]["id"].as_u64().unwrap();
        assert_eq!(caso_actual()["estado"],"respondida");assert_eq!(caso_actual()["debitado"],"0.00");assert_eq!(caso_actual()["eventos"][4]["operacion"],reversion_caso);
        assert_eq!(db.exec_first::<u64,_>("SELECT saldo FROM cb_cuentas WHERE id=?",(id_adq,)).unwrap(),Some(5000));
        let mut ganada=resolucion.clone();ganada["clave_operacion"]=json!("550e8400-e29b-41d4-a716-446655440126");ganada["resultado"]=json!("ganada");pedir("POST",&ruta_estado,&sesion,Some(ganada.clone()),"application/json",200);assert_eq!(caso_actual()["estado"],"ganada");
        let reapertura=json!({"clave_operacion":"550e8400-e29b-41d4-a716-446655440127","accion":"reabrir","fecha":hoy,"fecha_limite":hoy,"motivo":"Reconsideración del adquirente","evidencia":"REAP-04","confirmada":true});
        pedir("POST",&ruta_estado,&sesion,Some(reapertura),"application/json",200);assert_eq!(caso_actual()["estado"],"abierta");
        debito_caso["clave_operacion"]=json!("550e8400-e29b-41d4-a716-446655440128");debito_caso["referencia"]=json!("CB-DIS-04B");debito_caso["pendiente"]=json!("20.00");debito_caso["comision_pendiente"]=json!("0.00");
        let ultimo=serde_json::from_str::<Value>(&pedir("POST",&ruta4,&sesion,Some(debito_caso),"application/json",200)).unwrap()["data"]["id"].as_u64().unwrap();
        let mut perdida=resolucion;perdida["clave_operacion"]=json!("550e8400-e29b-41d4-a716-446655440129");pedir("POST",&ruta_estado,&sesion,Some(perdida),"application/json",200);assert_eq!(caso_actual()["estado"],"perdida");
        assert_eq!(caso_actual()["debitado"],"20.00");assert_eq!(caso_actual()["restante"],"0.00");
        pedir("POST",&format!("{ruta_adq}/{id_adq}/ajustes/{ultimo}/revertir"),&sesion,Some(reversa),"application/json",200);
        ganada["clave_operacion"]=json!("550e8400-e29b-41d4-a716-446655440130");pedir("POST",&ruta_estado,&sesion,Some(ganada),"application/json",200);
        pedir("POST",&cancelar_captura,&sesion,Some(json!({"motivo":"Cancelación confirmada después del cierre del caso","confirmada":true})),"application/json",200);
        assert_eq!(db.exec_first::<u64,_>("SELECT saldo FROM cb_cuentas WHERE id=?",(id_adq,)).unwrap(),Some(0));
        let archivada:Value=serde_json::from_str(&pedir("GET",&ruta_disputa,&sesion,None,"application/json",200)).unwrap();assert_eq!(archivada["data"]["revertida"],true);assert_eq!(archivada["data"]["casos"][0]["estado"],"ganada");
        let lista:Value=serde_json::from_str(&pedir("GET",&format!("{ruta_disputas}?estado=ganada&q=DIS-04"),&sesion,None,"application/json",200)).unwrap();assert_eq!(lista["data"]["casos"][0]["caso"]["id"],caso);assert_eq!(lista["data"]["casos"][0]["revertida"],true);
        assert_eq!(db.exec_first::<u64,_>("SELECT COUNT(*) FROM (SELECT a.id FROM co_asientos a JOIN co_lineas l ON l.id_asiento=a.id AND l.id_empresa=a.id_empresa WHERE a.id_empresa=? GROUP BY a.id HAVING SUM(l.debe)<>SUM(l.haber)) x",(propia,)).unwrap(),Some(0));
    }).await.unwrap();servidor.abort();
}

#[tokio::test]
#[ignore = "requiere PostgreSQL local descartable aitrol_pruebas"]
async fn rutas_finales_documentos_clinica_vicky_e_infraestructura_en_postgresql(){
    use serde_json::{Value,json};
    use hmac::{Hmac,Mac};
    use sha2::Sha256;
    use std::sync::atomic::{AtomicUsize,Ordering};
    let perfil=std::env::var_os("AITROL_PRUEBA_PERFIL_POSTGRES").unwrap();
    let valores:HashMap<_,_>=dotenvy::from_path_iter(&perfil).unwrap().map(Result::unwrap).collect();
    assert_eq!(valores["DB_HOST"],"127.0.0.1");assert_eq!(valores["DB_DATABASE"],"aitrol_pruebas");
    let base=configurar_base(&valores).unwrap();let mut db=Conexion::abrir(base.clone()).unwrap();
    assert_eq!(db.exec_first::<String,_>("SELECT current_database()",()).unwrap().as_deref(),Some("aitrol_pruebas"));
    let pid=std::process::id();
    let ruc=format!("9{:012}",u64::from(pid)*10+1);
    let emisor=format!("9{:012}",u64::from(pid)*10+3);
    let empresa=|db:&mut Conexion,ruc:&str|insertar_id(db,"INSERT INTO erp_empresas(ruc,razon_social,configuracion_inicial_pendiente) VALUES (?,'Rutas finales descartable',FALSE)",(ruc,)).unwrap();
    let propia=empresa(&mut db,&ruc);let otra=empresa(&mut db,&format!("9{:012}",u64::from(pid)*10+2));
    let usuario=|db:&mut Conexion,empresa,rol:&str,admin|insertar_id(db,"INSERT INTO users(id_empresa,name,email,password,is_admin,activo) VALUES (?,?,?,'prueba',?,TRUE)",(empresa,rol,format!("final-{empresa}-{rol}@example.invalid"),admin)).unwrap();
    let admin=usuario(&mut db,propia,"administrador",true);let externo=usuario(&mut db,otra,"externo",true);let limitado=usuario(&mut db,propia,"limitado",false);
    let sucursal=|db:&mut Conexion,empresa|insertar_id(db,"INSERT INTO erp_sucursales(id_empresa,codigo,nombre) VALUES (?,'M','Matriz')",(empresa,)).unwrap();
    let matriz=sucursal(&mut db,propia);sucursal(&mut db,otra);
    let persona=insertar_id(&mut db,"INSERT INTO personas(id_tipo_identificacion,identificacion,nombre) VALUES (2,?,'Emisor de prueba')",(&emisor,)).unwrap();
    let cliente=insertar_id(&mut db,"INSERT INTO erp_clientes(id_empresa,id_persona,activo) VALUES (?,?,TRUE)",(propia,persona)).unwrap();
    let paciente=insertar_id(&mut db,"INSERT INTO amb_pacientes(id_empresa,id_persona) VALUES (?,?)",(propia,persona)).unwrap();
    let turno=insertar_id(&mut db,"INSERT INTO amb_turnos(id_empresa,id_paciente,id_profesional,id_creador,inicio,fin,tipo,estado) VALUES (?,?,?,?,NOW(),NOW(),'consulta','atencion')",(propia,paciente,admin,admin)).unwrap();
    let (hoy,anio)=infraestructura::fecha(&mut db).unwrap();let inicio=format!("{anio}-01-01");let fin=format!("{anio}-12-31");
    let periodo=insertar_id(&mut db,"INSERT INTO co_periodos(id_empresa,nombre,desde,hasta) VALUES (?,'Apertura de prueba',?,?)",(propia,&inicio,&fin)).unwrap();
    let cuenta=|db:&mut Conexion,codigo:&str,clase:&str|insertar_id(db,"INSERT INTO co_cuentas(id_empresa,codigo,nombre,clase,auxiliar,activo) VALUES (?,?,?,?,TRUE,TRUE)",(propia,codigo,codigo,clase)).unwrap();
    let cartera=cuenta(&mut db,"120","activo");let retencion=cuenta(&mut db,"145","activo");let ingreso=cuenta(&mut db,"410","ingreso");
    db.exec_drop("INSERT INTO co_integraciones(id_empresa,activa,fecha_inicio,reglas,tesoreria) VALUES (?,TRUE,?,?,?)",(propia,&inicio,json!({"clientes":cartera,"retencion_ventas":retencion,"ventas":ingreso}).to_string(),"{}")).unwrap();
    let factura=insertar_id(&mut db,"INSERT INTO com_documentos(id_empresa,id_sucursal,modulo,tipo,numero,id_cliente,tercero,fecha,subtotal,impuesto,total) VALUES (?,?,'ventas','documentos','001-001-000000001',?,'Emisor de prueba',?,5000,0,5000)",(propia,matriz,cliente,&hoy)).unwrap();
    let asiento=insertar_id(&mut db,"INSERT INTO co_asientos(id_empresa,id_periodo,numero,fecha,concepto,total,origen,id_origen) VALUES (?,?,1,?,'Venta de prueba',5000,'comercial.documento',?)",(propia,periodo,&hoy,factura)).unwrap();
    db.exec_drop("INSERT INTO co_lineas(id_empresa,id_asiento,id_cuenta,debe,haber) VALUES (?,?,?,5000,0),(?,?,?,0,5000)",(propia,asiento,cartera,propia,asiento,ingreso)).unwrap();
    drop(db);
    let contador=Arc::new(AtomicUsize::new(0));let usado=contador.clone();
    let core=Router::new()
        .route("/v1/business/consult/aitrol_2026",post(|Json(datos):Json<Value>|async move{
            assert_eq!(datos["workflow"],"accounting");
            Json(json!({"answer":"Guía de prueba","requestId":datos["requestId"],"agent":"accounting"}))
        }))
        .route("/v1/business/feedback/aitrol_2026",post(move|Json(datos):Json<Value>|{let usado=usado.clone();async move{
            assert_eq!(datos["rating"],"needs_review");assert_eq!(datos["correction"]["step"],"journal_entry");assert_eq!(datos["tenantKey"].as_str().unwrap().len(),64);
            usado.fetch_add(1,Ordering::SeqCst);StatusCode::NO_CONTENT
        }}));
    let core_socket=tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();let url_core=format!("http://{}",core_socket.local_addr().unwrap());
    let core_servidor=tokio::spawn(async move{axum::serve(core_socket,core).await.unwrap()});
    let mut estado=pruebas::estado_prueba();estado.base=base.clone();
    let cifrado=Arc::new(crate::modulos::clinica::cifrado::CifradoClinico::nuevo(&"F".repeat(32),"").unwrap());estado.cifrado_clinico=Some(cifrado.clone());
    let fecha=format!("{}/{}/{}",&hoy[8..],&hoy[5..7],&hoy[..4]);
    let llave_base=format!("{}07{emisor}1001001000000001000000011",fecha.replace('/',""));
    assert_eq!(llave_base.len(),48);
    let clave=format!("{llave_base}{}",aitrol::fiscal::verificador(&llave_base).unwrap());
    let xml=format!(r#"<comprobanteRetencion version="2.0.0"><infoTributaria><claveAcceso>{clave}</claveAcceso><ruc>{emisor}</ruc><codDoc>07</codDoc><ambiente>1</ambiente><tipoEmision>1</tipoEmision><estab>001</estab><ptoEmi>001</ptoEmi><secuencial>000000001</secuencial></infoTributaria><infoCompRetencion><fechaEmision>{fecha}</fechaEmision><tipoIdentificacionSujetoRetenido>04</tipoIdentificacionSujetoRetenido><identificacionSujetoRetenido>{ruc}</identificacionSujetoRetenido></infoCompRetencion><docsSustento><docSustento><codDocSustento>01</codDocSustento><numDocSustento>001001000000001</numDocSustento><fechaEmisionDocSustento>{fecha}</fechaEmisionDocSustento><retenciones><retencion><codigo>1</codigo><codigoRetencion>303</codigoRetencion><baseImponible>20.00</baseImponible><porcentajeRetener>10.00</porcentajeRetener><valorRetenido>2.00</valorRetenido></retencion></retenciones></docSustento></docsSustento></comprobanteRetencion>"#);
    let base_sri=llave_base.replace("001001000000001","001001000000002");
    let clave_sri=format!("{base_sri}{}",aitrol::fiscal::verificador(&base_sri).unwrap());
    let xml_sri=xml.replace(&clave,&clave_sri).replace("<secuencial>000000001</secuencial>","<secuencial>000000002</secuencial>");
    let clave_consulta=clave_sri.clone();
    estado.sri_simulado=Some(Arc::new(move |_,soap|{
        assert!(soap.contains(&clave_consulta));
        (200,format!(r#"<Envelope><Body><autorizacionComprobanteResponse><RespuestaAutorizacionComprobante><claveAccesoConsultada>{clave_consulta}</claveAccesoConsultada><numeroComprobantes>1</numeroComprobantes><autorizaciones><autorizacion><estado>AUTORIZADO</estado><numeroAutorizacion>{clave_consulta}</numeroAutorizacion><fechaAutorizacion>2026-12-20T10:00:00</fechaAutorizacion><ambiente>PRUEBAS</ambiente><comprobante><![CDATA[{xml_sri}]]></comprobante></autorizacion></autorizaciones></RespuestaAutorizacionComprobante></autorizacionComprobanteResponse></Body></Envelope>"#))
    }));

    estado.vicky=crate::modulos::vicky::Configuracion::leer(&estado.raiz_proyecto,&|clave|match clave{"VICKY_CORE_URL"=>url_core.clone(),"VICKY_CORE_ERP_TOKEN"=>"a".repeat(40),"VICKY_CORREO"=>"true".into(),_=>String::new()});
    let clave_storage="F".repeat(32);
    estado.infraestructura_http=super::infraestructura_http::Configuracion::nueva("local",&clave_storage,"");
    let carpeta=std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target").join(format!("rutas-finales-{pid}"));
    std::fs::create_dir(&carpeta).unwrap();estado.archivos_privados=carpeta.clone();
    let cookie=|usuario|format!("Cookie: {}",emitir_sesion(&estado,&HeaderMap::new(),usuario,false).headers()[header::SET_COOKIE].to_str().unwrap().split(';').next().unwrap());
    let sesion=cookie(admin);let externa=cookie(externo);let restringida=cookie(limitado);
    let app=crate::modulos::clinica::http::rutas().merge(crate::modulos::comercial::http::rutas()).merge(crate::modulos::vicky::rutas()).merge(super::infraestructura_http::rutas()).with_state(estado);
    let socket=tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();let direccion=socket.local_addr().unwrap();
    let servidor=tokio::spawn(async move{axum::serve(socket,app).await.unwrap()});
    let carpeta_prueba=carpeta.clone();
    tokio::task::spawn_blocking(move||{
        let mut db=Conexion::abrir(base).unwrap();
        let pedir=|metodo:&str,ruta:&str,credencial:&str,cuerpo:&str,tipo:&str,acepta:&str,status:u16|{
            let mut tcp=std::net::TcpStream::connect(direccion).unwrap();tcp.set_read_timeout(Some(Duration::from_secs(30))).unwrap();
            let credencial=if credencial.is_empty(){"User-Agent: Aitrol Test"}else{credencial};
            write!(tcp,"{metodo} {ruta} HTTP/1.1\r\nHost: 127.0.0.1:8083\r\nOrigin: http://127.0.0.1:8083\r\n{credencial}\r\nAccept: {acepta}\r\nContent-Type: {tipo}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{cuerpo}",cuerpo.len()).unwrap();
            let mut respuesta=String::new();tcp.read_to_string(&mut respuesta).unwrap();
            assert!(respuesta.starts_with(&format!("HTTP/1.1 {status} ")),"{metodo} {ruta}: {respuesta:.2000}");
            respuesta
        };
        let web=|metodo:&str,ruta:&str,sesion:&str,datos:Value,status|{
            let cuerpo=if datos.is_null(){String::new()}else{datos.to_string()};
            let respuesta=pedir(metodo,ruta,sesion,&cuerpo,"application/json","application/json",status);
            serde_json::from_str::<Value>(respuesta.split_once("\r\n\r\n").unwrap().1).unwrap_or(Value::Null)
        };
        let ruta=format!("/ambulatorio/turnos/{turno}/antecedentes/patologicos");
        let editor=web("GET",&ruta,&sesion,Value::Null,200);
        assert!(editor["formulario"].as_str().unwrap().contains("Hipertensión arterial"));
        web("GET",&ruta,&externa,Value::Null,404);web("GET",&ruta,&restringida,Value::Null,403);
        let antecedente=json!({"clave":"ff84d620-23fc-4e79-a80a-4a39360c7aa1","revision":0,"amb_observacion":"Seguimiento","amb_seleccion":[{"nombre":"Hipertensión arterial","paciente":false,"parentescos":["Padre"],"familiares":[{"parentesco":"Padre","situacion":"actual","edad_diagnostico":50,"nota":"Control"}]}]});
        web("POST",&ruta,&sesion,antecedente.clone(),200);web("POST",&ruta,&sesion,antecedente.clone(),200);
        let actual=web("GET",&ruta,&sesion,Value::Null,200);
        assert_eq!(actual["actual"]["amb_seleccion"]["Hipertensión arterial"]["familiares"]["Padre"]["edad_diagnostico"],50);
        assert!(actual["actual"]["amb_detalle"].as_str().unwrap().contains("HIPERTENSIÓN"));
        let mut cambio=antecedente.clone();cambio["clave"]=json!("ff84d620-23fc-4e79-a80a-4a39360c7aa2");web("POST",&ruta,&sesion,cambio.clone(),422);
        cambio["revision"]=actual["revision"].clone();cambio["amb_seleccion"]=json!([{"nombre":"Inventado","paciente":true}]);web("POST",&ruta,&sesion,cambio,422);
        let historial=db.exec_first::<String,_>("SELECT contenido FROM amb_registros WHERE id_turno=?",(turno,)).unwrap().unwrap();
        assert!(!historial.contains("Hipertensión"));assert_eq!(cifrado.abrir(&historial).unwrap()["amb_observacion"],"SEGUIMIENTO");
        let portada=pedir("GET","/hospital",&sesion,"","text/plain","text/html",200);
        let mut orden=portada.split("data-hosp-area=\"").skip(1).map(|s|s.split('"').next().unwrap()).collect::<Vec<_>>();
        assert!(orden.len()>2);orden.reverse();
        let orden_ruta="/hospital/servicios/orden-personal";
        web("PUT",orden_ruta,&restringida,json!({"orden":orden}),403);
        web("PUT",orden_ruta,&sesion,json!({"orden":["emergencia","emergencia"]}),422);
        web("PUT",orden_ruta,&sesion,json!({"orden":orden}),204);
        let portada=pedir("GET","/hospital",&sesion,"","text/plain","text/html",200);
        assert_eq!(portada.split("data-hosp-area=\"").nth(1).unwrap().split('"').next(),orden.first().copied());
        assert_eq!(db.exec_first::<u64,_>("SELECT COUNT(*) FROM hosp_servicios_preferencias WHERE id_empresa=? AND id_usuario=?",(otra,externo)).unwrap(),Some(0));
        let ruta_imp="/ventas/retenciones/importar";
        web("POST",ruta_imp,&externa,json!({"xml_retencion":xml}),422);
        web("POST",ruta_imp,&restringida,json!({"xml_retencion":xml}),403);
        web("POST",ruta_imp,&sesion,json!({"xml_retencion":xml.replace("<valorRetenido>2.00","<valorRetenido>3.00")}),422);
        let carga=web("POST",ruta_imp,&sesion,json!({"xml_retencion":xml}),200);
        let id=carga["data"]["id"].as_u64().unwrap();
        assert_eq!(db.exec_first::<(u64,u64),_>("SELECT total,id_documento_origen FROM com_documentos WHERE id=?",(id,)).unwrap(),Some((200,factura)));
        assert_eq!(db.exec_first::<u64,_>("SELECT base_retencion FROM com_lineas WHERE id_documento=?",(id,)).unwrap(),Some(2000));
        assert_eq!(db.exec_first::<(u64,u64),_>("SELECT SUM(l.debe),SUM(l.haber) FROM co_lineas l JOIN co_asientos a ON a.id=l.id_asiento WHERE a.id_empresa=? AND a.origen='comercial.documento' AND a.id_origen=?",(propia,id)).unwrap(),Some((200,200)));
        web("POST",ruta_imp,&sesion,json!({"xml_retencion":xml}),422);
        assert!(pedir("GET",&format!("/ventas/retenciones/{id}/xml"),&sesion,"","text/plain","application/xml",200).contains(&clave));
        let autorizada=web("POST",ruta_imp,&sesion,json!({"clave_acceso":clave_sri}),200)["data"]["id"].as_u64().unwrap();
        let fiscal=serde_json::from_str::<Value>(&db.exec_first::<String,_>("SELECT datos_factura FROM com_documentos WHERE id=?",(autorizada,)).unwrap().unwrap()).unwrap();
        assert_eq!(fiscal["estado_retencion"],"Autorizada en el SRI");
        assert_eq!(db.exec_first::<u64,_>("SELECT total FROM com_documentos WHERE id=?",(autorizada,)).unwrap(),Some(200));
        let base_antigua=llave_base.replace("001001000000001","001001000000003");
        let clave_antigua=format!("{base_antigua}{}",aitrol::fiscal::verificador(&base_antigua).unwrap());
        let xml_anterior=xml.split_once("<docsSustento>").unwrap().0.replace(&clave,&clave_antigua).replace("<secuencial>000000001</secuencial>","<secuencial>000000003</secuencial>").replace("2.0.0","1.0.0");
        let xml_anterior=format!(r#"{xml_anterior}<impuestos><impuesto><codigo>1</codigo><codigoRetencion>303</codigoRetencion><baseImponible>10.00</baseImponible><porcentajeRetener>10.00</porcentajeRetener><valorRetenido>1.00</valorRetenido><codDocSustento>01</codDocSustento><numDocSustento>001001000000001</numDocSustento><fechaEmisionDocSustento>{fecha}</fechaEmisionDocSustento></impuesto></impuestos></comprobanteRetencion>"#);
        let antigua=web("POST",ruta_imp,&sesion,json!({"xml_retencion":xml_anterior}),200)["data"]["id"].as_u64().unwrap();
        assert_eq!(db.exec_first::<u64,_>("SELECT total FROM com_documentos WHERE id=?",(antigua,)).unwrap(),Some(100));

        let vicky = "/asistente/vicky";
        let diagnostico = |sesion: &str, tema, status| web("POST", vicky, sesion, json!({"diagnostico":tema}), status);
        let sano = diagnostico(&sesion, "contabilidad", 200);
        assert_eq!(sano["control"], json!({"inconsistentes":0,"sin_asiento":0}));
        let sin_partidas = insertar_id(&mut db,
            "INSERT INTO co_asientos(id_empresa,id_periodo,numero,fecha,concepto,total) VALUES (?,?,900,?,'Asiento sin partidas',1000)",
            (propia,periodo,&hoy)).unwrap();
        let sin_asiento = insertar_id(&mut db,
            "INSERT INTO com_documentos(id_empresa,id_sucursal,modulo,tipo,numero,id_cliente,tercero,fecha,subtotal,impuesto,total) VALUES (?,?,'ventas','documentos','001-001-000009000',?,'Venta pendiente del diario',?,100,0,100)",
            (propia,matriz,cliente,&hoy)).unwrap();
        let consulta_faustito = |credencial: &str, pregunta: &str, tema, estado| web("POST", vicky, credencial,
            json!({"asistente":"faustito","pregunta":pregunta,"tema_anterior":tema}), estado);
        let revision = consulta_faustito(&sesion, "¿Y ahora qué hago?", "contabilidad", 200);
        assert_eq!(revision["control"], json!({"inconsistentes":1,"sin_asiento":1}));
        assert!(revision["respuesta"].as_str().unwrap().contains("N.º 900"));
        assert!(revision["respuesta"].as_str().unwrap().contains("Ventas (1)"));
        let auditoria_ajena = web("POST", vicky, &externa, json!({"diagnostico":"contabilidad","id_empresa":propia}),200);
        assert_eq!(auditoria_ajena["control"], json!({"inconsistentes":0,"sin_asiento":0}));
        consulta_faustito(&restringida, "¿Y ahora qué hago?", "contabilidad", 403);
        diagnostico(&restringida, "emision", 403);
        diagnostico(&sesion, "otro", 422);
        db.exec_drop("DELETE FROM co_asientos WHERE id_empresa=? AND id=?", (propia,sin_partidas)).unwrap();
        db.exec_drop("DELETE FROM com_documentos WHERE id_empresa=? AND id=?", (propia,sin_asiento)).unwrap();

        let emision = consulta_faustito(&sesion, "No me deja facturar", "", 200);
        assert_eq!(emision["tema"], "emision");
        let pendientes = emision["pendientes"].to_string();
        assert!(pendientes.contains("punto de emisión") && pendientes.contains("firma electrónica") && pendientes.contains("tarifa activa y vigente"));
        assert!(pendientes.contains("integración contable") && !pendientes.contains("período contable"));
        db.exec_drop("UPDATE erp_sucursales SET establecimiento_sri='001',punto_emision_sri='001' WHERE id_empresa=? AND id=?", (propia,matriz)).unwrap();
        db.exec_drop("INSERT INTO erp_parametros_fiscales (id_empresa,concepto,codigo,nombre,unidad,valor,vigente_desde,activo)
            VALUES (?,'iva','IVA-001','IVA general','porcentaje',15,?,TRUE)", (propia,&hoy)).unwrap();
        let pendientes = diagnostico(&sesion, "emision", 200)["pendientes"].to_string();
        assert!(!pendientes.contains("punto de emisión") && !pendientes.contains("tarifa activa y vigente"));
        let pendientes_ajenos = diagnostico(&externa, "emision", 200)["pendientes"].to_string();
        assert!(pendientes_ajenos.contains("punto de emisión") && pendientes_ajenos.contains("tarifa activa y vigente"));
        let solicitud_correo = consulta_faustito(&sesion, "Redacta un correo", "", 200);
        assert!(solicitud_correo["componer_correo"].is_null());

        let guia=web("POST","/asistente/vicky",&sesion,json!({"pregunta":"Cómo funciona contabilidad"}),200);
        let consulta_id=guia["consulta_id"].as_str().unwrap();
        let valoracion=json!({"consulta_id":consulta_id,"valoracion":"needs_review","confirmada":true,"correccion":{"step":"journal_entry","relation":"before","relatedStep":"ledger"}});
        web("POST","/asistente/vicky/valoracion",&externa,valoracion.clone(),404);
        let mut invalida=valoracion.clone();invalida["correccion"]["relatedStep"]=json!("journal_entry");
        web("POST","/asistente/vicky/valoracion",&sesion,invalida,422);
        assert_eq!(web("POST","/asistente/vicky/valoracion",&sesion,valoracion,200)["guardada"],true);
        let correo=json!({"destinatario":"prueba@example.invalid","asunto":"Prueba","mensaje":"Mensaje sintético","confirmado":false});
        web("POST","/asistente/vicky/correo",&sesion,correo.clone(),422);
        web("POST","/asistente/vicky/correo",&restringida,correo.clone(),403);
        let mut correo=correo;correo["confirmado"]=json!(true);web("POST","/asistente/vicky/correo",&sesion,correo,503);
        let csrf=pedir("GET","/sanctum/csrf-cookie","","","text/plain","application/json",204);
        assert!(csrf.to_lowercase().contains("set-cookie: xsrf-token="));
        assert!(pedir("GET","/adminlte/index.html","","","text/plain","text/html",200).contains("AdminLTE"));
        assert!(pedir("GET","/adminlte/css/adminlte.min.css","","","text/plain","text/css",200).contains("text/css"));
        pedir("GET","/storage/prueba.txt","","","text/plain","text/plain",404);
        let firma=|subir:bool|{
            let vence=std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs()+60;
            let mut ruta=format!("/storage/sub/prueba.txt?expires={vence}");
            if subir{ruta.push_str("&upload=1");}
            let mut mac=Hmac::<Sha256>::new_from_slice(clave_storage.as_bytes()).unwrap();mac.update(ruta.as_bytes());
            format!("{ruta}&signature={:x}",mac.finalize().into_bytes())
        };
        let subida=firma(true);let descarga=firma(false);
        pedir("PUT",&descarga,"","archivo de prueba","text/plain","text/plain",404);
        pedir("PUT",&subida,"","archivo de prueba","text/plain","text/plain",204);
        pedir("GET",&subida,"","","text/plain","text/plain",404);
        assert!(pedir("GET",&descarga,"","","text/plain","text/plain",200).ends_with("archivo de prueba"));
        assert_eq!(std::fs::read_to_string(carpeta_prueba.join("sub/prueba.txt")).unwrap(),"archivo de prueba");
    }).await.unwrap();
    assert_eq!(contador.load(Ordering::SeqCst),1);
    servidor.abort();core_servidor.abort();
    std::fs::remove_file(carpeta.join("sub/prueba.txt")).unwrap();
    std::fs::remove_dir(carpeta.join("sub")).unwrap();
    std::fs::remove_dir(carpeta).unwrap();
}

#[tokio::test]
#[ignore = "requiere PostgreSQL local descartable aitrol_pruebas"]
async fn recuperacion_usuarios_y_agenda_nativos_en_postgresql() {
    use serde_json::{Value, json};
    use sha2::{Digest, Sha256};
    let perfil = std::env::var_os("AITROL_PRUEBA_PERFIL_POSTGRES").unwrap();
    let valores: HashMap<_, _> = dotenvy::from_path_iter(perfil).unwrap().map(Result::unwrap).collect();
    assert_eq!(valores["DB_HOST"], "127.0.0.1");
    assert_eq!(valores["DB_DATABASE"], "aitrol_pruebas");
    let base = configurar_base(&valores).unwrap();
    let mut db = Conexion::abrir(base.clone()).unwrap();
    assert_eq!(db.exec_first::<String,_>("SELECT current_database()",()).unwrap().as_deref(),Some("aitrol_pruebas"));
    let pid = std::process::id();
    let empresa = |db: &mut Conexion, n:u64| {
        let empresa=insertar_id(db,"INSERT INTO erp_empresas(ruc,razon_social,configuracion_inicial_pendiente) VALUES (?,'Ruta descartable',FALSE)",(format!("8{:012}",u64::from(pid)*10+n),)).unwrap();
        insertar_id(db,"INSERT INTO erp_sucursales(id_empresa,codigo,nombre) VALUES (?,'M','Matriz')",(empresa,)).unwrap();
        empresa
    };
    let propia=empresa(&mut db,1); let otra=empresa(&mut db,2);
    let usuario=|db:&mut Conexion,empresa,rol:&str,admin|{
        insertar_id(db,"INSERT INTO users(id_empresa,name,email,password,is_admin,activo,debe_cambiar_clave) VALUES (?,?,?,'prueba',?,TRUE,FALSE)",(empresa,rol,format!("ruta-{empresa}-{rol}@example.invalid"),admin)).unwrap()
    };
    let administrador=usuario(&mut db,propia,"admin",true);
    let cirujano=usuario(&mut db,propia,"cirujano",false);
    let anestesia=usuario(&mut db,propia,"anestesia",false);
    let externo=usuario(&mut db,otra,"admin",true);
    let token=|db:&mut Conexion,empresa,usuario,nombre:&str,alcances:Value|{
        let clave=format!("ruta-{pid}-{nombre}");
        let huella=format!("{:x}",Sha256::digest(clave.as_bytes()));
        let id=insertar_id(db,"INSERT INTO personal_access_tokens(id_empresa,tokenable_type,tokenable_id,name,token,abilities) VALUES (?,?,?,?,?,?)",(empresa,r"App\Models\User",usuario,nombre,huella,alcances.to_string())).unwrap();
        format!("{id}|{clave}")
    };
    let completa=token(&mut db,propia,administrador,"completa",json!(["usuarios:leer","usuarios:escribir"]));
    let lectura=token(&mut db,propia,administrador,"lectura",json!(["usuarios:leer"]));
    let ajena=token(&mut db,otra,externo,"externo",json!(["usuarios:leer","usuarios:escribir"]));
    let correo=format!("ruta-{propia}-admin@example.invalid");
    let crate::credenciales::CodigoRecuperacion::Emitido(codigo)=crate::credenciales::emitir_recuperacion(&mut db,&correo,false).unwrap() else {panic!("No se generó código")};
    assert!(matches!(crate::credenciales::emitir_recuperacion(&mut db,&correo,true).unwrap(),crate::credenciales::CodigoRecuperacion::Espera));
    assert_ne!(db.exec_first::<String,_>("SELECT token FROM password_reset_tokens WHERE email=?",(&correo,)).unwrap().as_deref(),Some(codigo.as_str()));
    let persona=insertar_id(&mut db,"INSERT INTO personas(id_tipo_identificacion,identificacion,nombre,apellido) VALUES (3,?,'Paciente','Agenda')",(format!("AGENDA-{pid}"),)).unwrap();
    let estancia=insertar_id(&mut db,"INSERT INTO hosp_estancias(id_empresa,id_persona,id_persona_activa,id_ingreso,unidad,procedencia,motivo,ingreso_at) VALUES (?,?,?,?,'emergencia','domicilio','Prueba',CURRENT_TIMESTAMP)",(propia,persona,persona,administrador)).unwrap();
    drop(db);
    let mut estado=pruebas::estado_prueba();
    estado.base=base.clone();
    estado.cifrado_clinico=Some(Arc::new(crate::modulos::clinica::cifrado::CifradoClinico::nuevo(&"A".repeat(32),"").unwrap()));
    let cookie=|usuario| emitir_sesion(&estado,&HeaderMap::new(),usuario,false).headers()[header::SET_COOKIE].to_str().unwrap().split(';').next().unwrap().to_owned();
    let sesion=format!("Cookie: {}",cookie(administrador));
    let externa=format!("Cookie: {}",cookie(externo));
    let restringida=format!("Cookie: {}",cookie(cirujano));
    let memoria=estado.memoria.clone();
    let app=super::recuperacion::rutas().merge(crate::modulos::configuracion::http::rutas()).merge(crate::modulos::clinica::http::rutas()).with_state(estado);
    let socket=tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let direccion=socket.local_addr().unwrap();
    let servidor=tokio::spawn(async move{axum::serve(socket,app).await.unwrap()});
    tokio::task::spawn_blocking(move||{
        let mut db=Conexion::abrir(base).unwrap();
        let pedir=|metodo:&str,ruta:&str,credencial:&str,datos:Value,acepta:&str,status:u16|{
            let cuerpo=if datos.is_null(){String::new()}else{datos.to_string()};
            let credencial=if credencial.is_empty(){"User-Agent: Aitrol Test"}else{credencial};
            let mut tcp=std::net::TcpStream::connect(direccion).unwrap();
            tcp.set_read_timeout(Some(Duration::from_secs(30))).unwrap();
            write!(tcp,"{metodo} {ruta} HTTP/1.1\r\nHost: 127.0.0.1:8083\r\nOrigin: http://127.0.0.1:8083\r\n{credencial}\r\nAccept: {acepta}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{cuerpo}",cuerpo.len()).unwrap();
            let mut respuesta=String::new();tcp.read_to_string(&mut respuesta).unwrap();
            assert!(respuesta.starts_with(&format!("HTTP/1.1 {status} ")),"{metodo} {ruta}: {respuesta:.2000}");
            respuesta.split_once("\r\n\r\n").unwrap().1.to_owned()
        };
        let api=|metodo:&str,ruta:&str,token:&str,datos:Value,status|{
            let respuesta=pedir(metodo,ruta,&format!("Authorization: Bearer {token}"),datos,"application/json",status);
            serde_json::from_str::<Value>(&respuesta).unwrap_or(Value::Null)
        };
        let web=|metodo:&str,ruta:&str,sesion:&str,datos:Value,status|{
            let respuesta=pedir(metodo,ruta,sesion,datos,"application/json",status);
            serde_json::from_str::<Value>(&respuesta).unwrap_or(Value::Null)
        };
        api("GET","/api/v1/usuarios",&completa,Value::Null,200);
        api("GET",&format!("/api/v1/usuarios/{cirujano}"),&ajena,Value::Null,404);
        api("POST","/api/v1/usuarios",&lectura,json!({}),403);
        api("PUT",&format!("/api/v1/usuarios/{administrador}"),&completa,json!({}),403);
        let alta=json!({"tipo_identificacion":"pasaporte","identificacion":format!("USUARIO-{pid}"),"primer_nombre":"Nuevo","primer_apellido":"Usuario","email":format!("nuevo-{pid}@example.invalid")});
        let creado=api("POST","/api/v1/usuarios",&completa,alta.clone(),201);
        let id=creado["data"]["id"].as_u64().unwrap();
        assert_eq!(db.exec_first::<bool,_>("SELECT debe_cambiar_clave FROM users WHERE id=?",(id,)).unwrap(),Some(true));
        api("GET",&format!("/api/v1/usuarios/{id}"),&completa,Value::Null,200);
        api("PUT",&format!("/api/v1/usuarios/{id}"),&completa,alta,200);
        api("POST",&format!("/api/v1/usuarios/{id}/invitacion"),&completa,Value::Null,200);
        let base_ruta="/hospital/servicios/cirugia";
        let censo=pedir("GET",base_ruta,&sesion,Value::Null,"text/html",200);
        assert!(censo.contains("Censo de pacientes") && censo.contains("vista=agenda"));
        assert!(pedir("GET",&format!("{base_ruta}?vista=agenda"),&sesion,Value::Null,"text/html",200).contains("Programar cirugía"));
        let salas=format!("{base_ruta}/quirofanos");
        web("POST",&salas,&restringida,json!({"nombre":"Restringido"}),403);
        let sala=web("POST",&salas,&sesion,json!({"nombre":"QUIRÓFANO PRUEBA"}),201)["data"]["id"].as_u64().unwrap();
        web("POST",&salas,&sesion,json!({"nombre":"QUIRÓFANO PRUEBA"}),422);
        let casos=format!("{base_ruta}/casos");
        let horario=json!({"clave":"36abf408-3157-4d87-a320-3aefa011f626","estancia":estancia,"quirofano":sala,"cirujano":cirujano,"anestesia":anestesia,"inicio":"2026-12-20T09:00","preparacion":30,"duracion":60,"limpieza":30,"prioridad":"normal","procedimiento":"Procedimiento reservado"});
        let respuesta=web("POST",&casos,&sesion,horario.clone(),201);
        let caso=respuesta["data"]["id"].as_u64().unwrap();
        assert_eq!(web("POST",&casos,&sesion,horario.clone(),201)["data"]["id"],caso);
        let mut cruce=horario.clone();
        cruce["clave"]=json!("36abf408-3157-4d87-a320-3aefa011f627");
        web("POST",&casos,&sesion,cruce,422);
        let bloques=web("POST",&format!("{base_ruta}/disponibilidad"),&sesion,horario.clone(),200);
        assert!(!bloques["bloques"].as_array().unwrap().is_empty());
        assert_eq!(web("POST",&format!("{base_ruta}/estancias/buscar"),&sesion,json!({"q":"Paciente Agenda"}),200)["results"][0]["id"],estancia);
        let ruta=format!("{casos}/{caso}");
        assert!(pedir("GET",&ruta,&sesion,Value::Null,"text/html",200).contains("Procedimiento reservado"));
        pedir("GET",&ruta,&externa,Value::Null,"text/html",404);
        assert!(pedir("GET",&format!("{base_ruta}?fecha=2026-12-20"),&sesion,Value::Null,"text/html",200).contains("Procedimiento reservado"));
        let mut cambio=horario.clone();cambio["inicio"]=json!("2026-12-20T14:00");cambio["detalle"]=json!("Cambio de horario");
        web("POST",&format!("{ruta}/reprogramar"),&sesion,cambio,200);
        let avanzar=format!("{ruta}/avanzar");
        web("POST",&avanzar,&sesion,json!({"estado":"preparacion","detalle":"Preparado"}),200);
        web("POST",&avanzar,&sesion,json!({"estado":"anestesia","detalle":"Preparado"}),422);
        for destino in ["anestesia","cirugia","recuperacion","finalizada"]{
            web("POST",&avanzar,&sesion,json!({"estado":destino,"detalle":"Verificación de prueba","verificado":true}),200);
        }
        assert_eq!(db.exec_first::<String,_>("SELECT estado FROM hosp_cirugias WHERE id=?",(caso,)).unwrap().as_deref(),Some("finalizada"));
        assert!(!db.exec_first::<String,_>("SELECT contenido FROM hosp_cirugias WHERE id=?",(caso,)).unwrap().unwrap().contains("Procedimiento reservado"));
        assert_eq!(db.exec_first::<u64,_>("SELECT COUNT(*) FROM hosp_cirugia_eventos WHERE id_cirugia=?",(caso,)).unwrap(),Some(7));
        let reset=json!({"email":correo,"token":codigo,"password":"NuevaClaveSegura123","password_confirmation":"NuevaClaveSegura123"});
        pedir("GET","/forgot-password","",Value::Null,"text/html",200);
        web("POST","/reset-password","",reset.clone(),200);
        web("POST","/reset-password","",reset,422);
        assert_eq!(db.exec_first::<u64,_>("SELECT COUNT(*) FROM password_reset_tokens WHERE email=?",(correo,)).unwrap(),Some(0));
        assert_eq!(db.exec_first::<u64,_>("SELECT COUNT(*) FROM personal_access_tokens WHERE tokenable_id=?",(administrador,)).unwrap(),Some(0));
        assert!(memoria.lock().unwrap().sesiones.values().all(|s|s.usuario!=administrador));
    }).await.unwrap();
    servidor.abort();
}

#[tokio::test]
#[ignore = "requiere PostgreSQL local descartable aitrol_pruebas"]
async fn identificacion_compartida_prioriza_registros_en_postgresql() {
    use serde_json::{Value, json};
    let perfil = std::env::var_os("AITROL_PRUEBA_PERFIL_POSTGRES").unwrap();
    let valores: HashMap<_,_> = dotenvy::from_path_iter(&perfil).unwrap().map(Result::unwrap).collect();
    assert_eq!(valores["DB_HOST"],"127.0.0.1");
    assert_eq!(valores["DB_DATABASE"],"aitrol_pruebas");
    let base = configurar_base(&valores).unwrap();
    let mut db = Conexion::abrir(base.clone()).unwrap();
    assert_eq!(db.exec_first::<String,_>("SELECT current_database()",()).unwrap().as_deref(),Some("aitrol_pruebas"));
    let pid = std::process::id();
    let empresa = |db: &mut Conexion, n:u64| insertar_id(db,"INSERT INTO erp_empresas(ruc,razon_social,configuracion_inicial_pendiente) VALUES (?,'Identificación descartable',FALSE)",(format!("6{:012}",u64::from(pid)*10+n),)).unwrap();
    let propia = empresa(&mut db,1);
    let ajena = empresa(&mut db,2);
    let usuario = |db: &mut Conexion, empresa, rol:&str, admin| insertar_id(db,"INSERT INTO users(id_empresa,name,email,password,is_admin,activo) VALUES (?,'Usuario de prueba',?,'prueba',?,TRUE)",(empresa,format!("identificacion-{empresa}-{rol}@example.invalid"),admin)).unwrap();
    let administrador=usuario(&mut db,propia,"admin",true);
    let externo=usuario(&mut db,ajena,"admin",true);
    let limitado=usuario(&mut db,propia,"limitado",false);
    let sucursal=|db:&mut Conexion,empresa|insertar_id(db,"INSERT INTO erp_sucursales(id_empresa,codigo,nombre) VALUES (?,'M','Matriz')",(empresa,)).unwrap();
    let _matriz=sucursal(&mut db,propia);
    let _=sucursal(&mut db,ajena);
    let identificacion=format!("PERSONA-{pid}");
    let persona=insertar_id(&mut db,"INSERT INTO personas(id_tipo_identificacion,identificacion,nombre,apellido,primer_nombre,segundo_nombre,primer_apellido,segundo_apellido,email,telefono,observacion) VALUES (3,?,'Ana Maria','Prueba Uno','Ana','Maria','Prueba','Uno','ana@example.invalid','0991111111','Nota reservada')",(&identificacion,)).unwrap();
    let identificacion_documento=format!("DOC-{pid}");
    let persona_documento=insertar_id(&mut db,"INSERT INTO personas(id_tipo_identificacion,identificacion,nombre,apellido) VALUES (3,?,'Persona Documento','Apellido compartido')",(&identificacion_documento,)).unwrap();
    drop(db);
    let mut estado=pruebas::estado_prueba();
    estado.base=base.clone();
    let cookie=|usuario|emitir_sesion(&estado,&HeaderMap::new(),usuario,false).headers()[header::SET_COOKIE].to_str().unwrap().split(';').next().unwrap().to_owned();
    let (sesion,otra,restringida)=(cookie(administrador),cookie(externo),cookie(limitado));
    let app=crate::modulos::personas::rutas().merge(crate::modulos::clientes::http::rutas())
        .merge(crate::modulos::proveedores::rutas()).merge(crate::modulos::configuracion::http::rutas())
        .merge(crate::modulos::rrhh::rutas()).merge(crate::modulos::clinica::http::rutas())
        .merge(crate::modulos::comercial::http::rutas())
        .route_layer(axum::middleware::from_fn_with_state(estado.clone(), crate::modulos::saas::limitar_operacion))
        .with_state(estado);
    let socket=tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let direccion=socket.local_addr().unwrap();
    let servidor=tokio::spawn(async move{axum::serve(socket,app).await.unwrap()});
    tokio::task::spawn_blocking(move||{
        let mut db=Conexion::abrir(base).unwrap();
        let pedir=|metodo:&str,ruta:&str,cookie:&str,datos:Value,status:u16| {
            let cuerpo=if datos.is_null(){String::new()}else{datos.to_string()};
            let mut tcp=std::net::TcpStream::connect(direccion).unwrap();
            tcp.set_read_timeout(Some(Duration::from_secs(30))).unwrap();
            write!(tcp,"{metodo} {ruta} HTTP/1.1\r\nHost: 127.0.0.1:8083\r\nOrigin: http://127.0.0.1:8083\r\nCookie: {cookie}\r\nAccept: application/json\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{cuerpo}",cuerpo.len()).unwrap();
            let mut respuesta=String::new();tcp.read_to_string(&mut respuesta).unwrap();
            assert!(respuesta.starts_with(&format!("HTTP/1.1 {status} ")),"{metodo} {ruta}: {respuesta:.2000}");
            serde_json::from_str::<Value>(respuesta.split_once("\r\n\r\n").unwrap().1).unwrap_or(Value::Null)
        };
        let buscar=|module:&str,cookie:&str,numero:&str,status| pedir("POST",&format!("/personas/formularios/{module}"),cookie,json!({"q":numero,"tipo":"pasaporte","exacta":true}),status)["data"].clone();
        let liquidacion="/comercial/terceros/liquidacion";
        let consulta=format!("{liquidacion}?q={identificacion_documento}");
        let origen=pedir("GET",&consulta,&sesion,Value::Null,200);
        assert_eq!(origen["results"][0]["id"],format!("persona:{persona_documento}"));
        assert_eq!(origen["results"][0]["origen"],"persona");
        pedir("GET",&consulta,&restringida,Value::Null,403);
        pedir("POST",liquidacion,&restringida,json!({"persona":persona_documento}),403);
        let proveedor=pedir("POST",liquidacion,&sesion,json!({"persona":persona_documento}),200)["data"]["id"].as_u64().unwrap();
        assert_eq!(pedir("POST",liquidacion,&sesion,json!({"persona":persona_documento}),200)["data"]["id"],proveedor);
        assert_eq!(pedir("GET",&consulta,&sesion,Value::Null,200)["results"][0]["id"],proveedor);
        assert_eq!(pedir("GET",&consulta,&otra,Value::Null,200)["results"][0]["id"],format!("persona:{persona_documento}"));
        for contexto in ["orden-compra","importacion","reposicion"] {
            assert_eq!(pedir("GET",&format!("/comercial/terceros/{contexto}?q={identificacion_documento}"),&sesion,Value::Null,200)["results"][0]["id"],proveedor);
        }
        let cliente=pedir("POST","/comercial/terceros/cotizacion",&sesion,json!({"persona":persona_documento}),200)["data"]["id"].as_u64().unwrap();
        for contexto in ["pos","crm","cotizacion"] {
            assert_eq!(pedir("GET",&format!("/comercial/terceros/{contexto}?q={identificacion_documento}"),&sesion,Value::Null,200)["results"][0]["id"],cliente);
        }
        assert_eq!(pedir("GET",&format!("{liquidacion}?q=INEXISTENTE-{pid}"),&sesion,Value::Null,200)["results"][0]["origen"],"nuevo");
        for tabla in ["erp_proveedores","erp_clientes"] {
            assert_eq!(db.exec_first::<u64,_>(format!("SELECT COUNT(*) FROM {tabla} WHERE id_empresa=? AND id_persona=?"),(propia,persona_documento)).unwrap(),Some(1));
        }
        for modulo in ["clientes","proveedores","usuarios","empleados"] {
            let datos=buscar(modulo,&sesion,&identificacion,200);
            assert_eq!(datos["origen"],"personas");
            assert_eq!(datos["primer_nombre"],"Ana");
            assert_eq!(datos["primer_apellido"],"Prueba");
            assert!(datos.get("registro").is_none() && datos.get("observacion").is_none());
            buscar(modulo,&restringida,&identificacion,403);
        }
        buscar("proveedores",&sesion,&format!("NUEVA-{pid}"),404);
        pedir("POST","/personas/formularios/clientes",&sesion,json!({"q":"123","tipo":"cedula","exacta":true}),422);
        let alta=json!({"tipo_identificacion":"pasaporte","identificacion":identificacion,"activo":"1"});
        pedir("POST","/proveedores",&sesion,alta.clone(),201);
        let datos=buscar("proveedores",&sesion,&identificacion,200);
        assert_eq!(datos["origen"],"registro");
        assert_eq!(datos["registro"]["nombre"],"Ana Maria Prueba Uno");
        assert_eq!(datos["email"],"ana@example.invalid");
        assert_eq!(buscar("clientes",&sesion,&identificacion,200)["origen"],"personas");
        assert_eq!(buscar("proveedores",&otra,&identificacion,200)["origen"],"personas");
        pedir("POST","/proveedores",&sesion,alta.clone(),422);
        pedir("POST","/clientes",&sesion,alta.clone(),201);
        assert_eq!(buscar("clientes",&sesion,&identificacion,200)["origen"],"registro");
        pedir("POST","/clientes",&sesion,alta.clone(),422);
        let datos_usuario=json!({"tipo_identificacion":"pasaporte","identificacion":identificacion,"email":format!("persona-{pid}@example.invalid"),"password":"ClaveTemporalPrueba123","password_confirmation":"ClaveTemporalPrueba123"});
        pedir("POST","/configuraciones/usuarios",&sesion,datos_usuario,201);
        assert_eq!(buscar("usuarios",&sesion,&identificacion,200)["origen"],"registro");
        pedir("POST","/rrhh/empleados",&sesion,alta.clone(),200);
        assert_eq!(buscar("empleados",&sesion,&identificacion,200)["origen"],"registro");
        pedir("POST","/rrhh/empleados",&sesion,alta,422);
        for tabla in ["erp_clientes","erp_proveedores","users","rh_empleados"] {
            assert_eq!(db.exec_first::<u64,_>(format!("SELECT COUNT(*) FROM {tabla} WHERE id_empresa=? AND id_persona=?"),(propia,persona)).unwrap(),Some(1));
        }
        assert_eq!(db.exec_first::<String,_>("SELECT observacion FROM personas WHERE id=?",(persona,)).unwrap().as_deref(),Some("Nota reservada"));
        assert_eq!(db.exec_first::<u64,_>("SELECT COUNT(*) FROM personas WHERE id_tipo_identificacion=3 AND identificacion=?",(&identificacion,)).unwrap(),Some(1));
        let solicitud=json!({"tipo_documento":3,"amb_documento":identificacion});
        assert_eq!(pedir("POST","/ambulatorio/pacientes/identificar",&sesion,solicitud.clone(),200)["paciente"]["origen"],"personas");
        insertar_id(&mut db,"INSERT INTO amb_pacientes(id_empresa,id_persona) VALUES (?,?)",(propia,persona)).unwrap();
        assert_eq!(pedir("POST","/ambulatorio/pacientes/identificar",&sesion,solicitud.clone(),200)["paciente"]["origen"],"pacientes");
        assert_eq!(pedir("POST","/ambulatorio/pacientes/identificar",&otra,solicitud,200)["paciente"]["origen"],"personas");
        let ingreso=json!({"tipo_documento":3,"hosp_documento":identificacion});
        assert_eq!(pedir("POST","/hospital/recepcion/identificar",&sesion,ingreso.clone(),200)["persona"]["origen"],"personas");
        let estancia=insertar_id(&mut db,"INSERT INTO hosp_estancias(id_empresa,id_persona,id_persona_activa,id_ingreso,unidad,procedencia,motivo,ingreso_at) VALUES (?,?,?,?,'emergencia','domicilio','Motivo de prueba',CURRENT_TIMESTAMP)",(propia,persona,persona,administrador)).unwrap();
        let hospital=pedir("POST","/hospital/recepcion/identificar",&sesion,ingreso.clone(),200);
        assert_eq!(hospital["persona"]["origen"],"pacientes");
        assert_eq!(hospital["persona"]["estancia_activa"],estancia);
        assert!(pedir("POST","/hospital/recepcion/identificar",&otra,ingreso,200)["persona"].get("estancia_activa").is_none());

        // La segunda empresa contrata liquidaciones sin el directorio de proveedores.
        let opcion = db.exec_first::<u64,_>(
            "SELECT id FROM menu WHERE activo AND ruta='proveedores.documentos.liquidaciones-de-compra' ORDER BY id LIMIT 1", ()
        ).unwrap().unwrap();
        db.exec_drop("INSERT INTO saas_cuentas(id_usuario,correo_verificado,verificado_at)
            SELECT id,email,CURRENT_TIMESTAMP FROM users WHERE id=?", (externo,)).unwrap();
        let solicitud = insertar_id(&mut db, "INSERT INTO saas_empresas(id_cuenta,id_empresa,id_usuario_empresa,ruc,razon_social,vence_el)
            SELECT ?,id,?,ruc,razon_social,CURRENT_DATE+30 FROM erp_empresas WHERE id=?", (externo,externo,ajena)).unwrap();
        let condiciones = json!({"opciones":[[opcion,"Liquidaciones de compra"]]}).to_string();
        db.exec_drop("INSERT INTO saas_pagos(id_saas_empresa,referencia,plan,meses,monto,gravado,impuesto,correo,modo,estado,vence_el,condiciones_plan)
            VALUES (?,?,'mensual',1,100,100,0,'prueba@example.invalid','test','aplicado',CURRENT_DATE+30,?)",
            (solicitud,format!("plan-liquidacion-{pid}"),condiciones)).unwrap();

        pedir("GET","/proveedores",&otra,Value::Null,403);
        pedir("GET","/comercial/terceros/orden-compra?q=Documento",&otra,Value::Null,403);
        pedir("POST","/comercial/terceros/orden-compra",&otra,json!({"persona":persona_documento}),403);
        let personas = pedir("GET","/comercial/terceros/liquidacion?q=documento",&otra,Value::Null,200);
        assert!(personas["results"].as_array().unwrap().iter().any(|r| r["id"] == format!("persona:{persona_documento}")));
        assert_eq!(pedir("GET",&consulta,&otra,Value::Null,200)["results"][0]["origen"],"persona");
        assert_eq!(pedir("GET",&format!("{liquidacion}?q=INEXISTENTE-{pid}"),&otra,Value::Null,200)["results"],json!([]));
        assert_eq!(db.exec_first::<u64,_>("SELECT COUNT(*) FROM erp_proveedores WHERE id_empresa=?", (ajena,)).unwrap(),Some(0));
        let seleccion = json!({"persona":persona_documento.to_string(),"id_empresa":propia});
        let vinculado = pedir("POST",liquidacion,&otra,seleccion.clone(),200)["data"]["id"].as_u64().unwrap();
        assert_ne!(vinculado,proveedor);
        assert_eq!(pedir("POST",liquidacion,&otra,seleccion,200)["data"]["id"],vinculado);
        assert_eq!(pedir("GET",&consulta,&otra,Value::Null,200)["results"][0]["id"],vinculado);
        assert_eq!(pedir("GET",&consulta,&sesion,Value::Null,200)["results"][0]["id"],proveedor);
        assert_eq!(db.exec::<(u64,u64,u64),_>("SELECT id,id_persona,id_usuario_creacion FROM erp_proveedores WHERE id_empresa=?",
            (ajena,)).unwrap(),vec![(vinculado,persona_documento,externo)]);

        // Compras y ventas pueden usar personas sin contratar la administración de directorios.
        let opciones = db.exec::<(u64,String),_>("SELECT id,nombre FROM menu WHERE activo AND ruta IN
            ('compras.documentos.index','compras.ordenes-compra.index','ventas.documentos.index','ventas.cotizaciones.index')",()).unwrap();
        assert_eq!(opciones.len(),4);
        db.exec_drop("UPDATE saas_pagos SET condiciones_plan=? WHERE id_saas_empresa=?",
            (json!({"opciones":opciones}).to_string(),solicitud)).unwrap();
        pedir("GET",&consulta,&otra,Value::Null,403);
        pedir("POST",liquidacion,&otra,json!({"persona":persona}),403);
        for (directorio,documento,contexto,tabla) in [
            ("proveedores","compras","orden-compra","erp_proveedores"),
            ("clientes","ventas","cotizacion","erp_clientes"),
        ] {
            pedir("GET",&format!("/{directorio}"),&otra,Value::Null,403);
            let base = format!("/{documento}/documentos/{directorio}");
            let consulta = format!("{base}/buscar?q={identificacion}");
            let compartida = format!("/comercial/terceros/{contexto}");
            let por_contexto = format!("{compartida}?q={identificacion}");
            for ruta in [&consulta,&por_contexto] {
                assert_eq!(pedir("GET",ruta,&otra,Value::Null,200)["results"][0]["id"],format!("persona:{persona}"));
            }
            let seleccion = json!({"persona":persona.to_string()});
            let id = pedir("POST",&format!("{base}/vincular-persona"),&otra,seleccion.clone(),200)["data"]["id"].as_u64().unwrap();
            assert_eq!(pedir("POST",&compartida,&otra,seleccion,200)["data"]["id"],id);
            assert_eq!(pedir("GET",&consulta,&otra,Value::Null,200)["results"][0]["id"],id);
            assert_eq!(db.exec::<u64,_>(format!("SELECT id FROM {tabla} WHERE id_empresa=? AND id_persona=?"),
                (ajena,persona)).unwrap(),vec![id]);
        }
    }).await.unwrap();
    servidor.abort();
}

#[tokio::test]
#[ignore = "requiere PostgreSQL local descartable aitrol_pruebas con el esquema de importaciones"]
async fn importaciones_datos_y_compras_en_postgresql() {
    use serde_json::{Value,json};
    let perfil=std::env::var_os("AITROL_PRUEBA_PERFIL_POSTGRES").unwrap();
    let valores:HashMap<_,_>=dotenvy::from_path_iter(&perfil).unwrap().map(Result::unwrap).collect();
    assert_eq!(valores["DB_HOST"],"127.0.0.1");assert_eq!(valores["DB_DATABASE"],"aitrol_pruebas");
    let base=configurar_base(&valores).unwrap();let mut db=Conexion::abrir(base.clone()).unwrap();
    assert_eq!(db.exec_first::<String,_>("SELECT current_database()",()).unwrap().as_deref(),Some("aitrol_pruebas"));
    let pid=std::process::id();let empresa=|db:&mut Conexion,n:u32|insertar_id(db,"INSERT INTO erp_empresas(ruc,razon_social,configuracion_inicial_pendiente) VALUES (?,'Importaciones descartables',FALSE)",(format!("7{:012}",u64::from(pid)*10+u64::from(n)),)).unwrap();
    let propia=empresa(&mut db,1);let ajena=empresa(&mut db,2);let usuario=|db:&mut Conexion,empresa:u64|insertar_id(db,"INSERT INTO users(id_empresa,name,email,password,is_admin,activo) VALUES (?,'Administrador de prueba',?,'prueba',TRUE,TRUE)",(empresa,format!("importaciones-{empresa}@example.invalid"))).unwrap();
    let admin=usuario(&mut db,propia);let externo=usuario(&mut db,ajena);
    let diagnostico = |db: &mut Conexion, usuario| {
        let cuenta = infraestructura::Cuenta::cargar(db, usuario).unwrap().unwrap();
        let (hoy, anio) = infraestructura::fecha(db).unwrap();
        let cabecera = cuenta.cabecera(db, None, anio).unwrap();
        crate::modulos::configuracion::guia::pendientes(db, &cuenta, &cabecera, &hoy, "/")
    };
    let pendientes = diagnostico(&mut db, admin);
    assert!(pendientes.contains("Falta tu primera sucursal") && pendientes.contains("Configurar período"));
    assert!(pendientes.contains("Revisar tarifas de IVA"));
    let sucursal=|db:&mut Conexion,empresa:u64|insertar_id(db,"INSERT INTO erp_sucursales(id_empresa,codigo,nombre) VALUES (?,'M','Matriz')",(empresa,)).unwrap();let matriz=sucursal(&mut db,propia);let _=sucursal(&mut db,ajena);
    let lector=insertar_id(&mut db,"INSERT INTO users(id_empresa,name,email,password,is_admin,activo) VALUES (?,'Lector de prueba',?,'prueba',FALSE,TRUE)",(propia,format!("importaciones-lector-{propia}@example.invalid"))).unwrap();
    let (hoy,anio)=infraestructura::fecha(&mut db).unwrap();let inicio=format!("{anio}-01-01");let fin=format!("{anio}-12-31");let periodo=insertar_id(&mut db,"INSERT INTO co_periodos(id_empresa,nombre,desde,hasta) VALUES (?,'Período de prueba',?,?)",(propia,&inicio,&fin)).unwrap();
    let actual = diagnostico(&mut db, admin);
    assert!(!actual.contains("primera sucursal") && !actual.contains("Configurar período"));
    let limitado = diagnostico(&mut db, lector);
    assert!(limitado.contains("administrador") && !limitado.contains("/empresas/parametros"));
    assert!(diagnostico(&mut db, externo).contains("Configurar período"));
    let guia_importacion = format!("712e795d-8577-49b9-be65-{pid:012}");
    let preparacion = json!({"rust_revision": true, "version": 5, "rust_filas": [{"codigo":"GUIA", "nombre":"Producto de prueba", "iva":"Sí"}],
        "filas_invalidas": 1, "incidencias": [{"fila": 1, "motivo": "No se puede determinar la tarifa general vigente de IVA. Indica el porcentaje o código SRI del producto."}]}).to_string();
    db.exec_drop("INSERT INTO inv_importaciones(id,id_empresa,id_usuario,archivo,formato,estado,total,preparacion) VALUES (?,?,?,'guia.xlsx','xlsx','por_confirmar',1,?)",
        (&guia_importacion, ajena, externo, &preparacion)).unwrap();
    let cuenta=|db:&mut Conexion,codigo:&str,clase:&str,efectivo:bool|insertar_id(db,"INSERT INTO co_cuentas(id_empresa,codigo,nombre,clase,auxiliar,activo,efectivo) VALUES (?,?,?,?,TRUE,TRUE,?)",(propia,codigo,codigo,clase,efectivo)).unwrap();
    let activo=cuenta(&mut db,"140","activo",false);let cliente_cuenta=cuenta(&mut db,"120","activo",false);let pasivo=cuenta(&mut db,"210","pasivo",false);let gasto=cuenta(&mut db,"510","gasto",false);let efectivo=cuenta(&mut db,"110","activo",true);let inventario=cuenta(&mut db,"130","activo",false);let transito=cuenta(&mut db,"135","activo",false);let patrimonio=cuenta(&mut db,"310","patrimonio",false);let impuesto=cuenta(&mut db,"145","activo",false);
    let cuenta_prestamo=cuenta(&mut db,"125","activo",false);let obligacion=cuenta(&mut db,"220","pasivo",false);
    let otro_pasivo=cuenta(&mut db,"230","pasivo",false);let efectivo_caja=cuenta(&mut db,"111","activo",true);
    let banco=insertar_id(&mut db,"INSERT INTO cb_cuentas(id_empresa,id_sucursal,codigo,nombre,tipo,moneda,saldo) VALUES (?,?,'BANCO','Banco','banco','USD',0)",(propia,matriz)).unwrap();
    let caja=insertar_id(&mut db,"INSERT INTO cb_cuentas(id_empresa,id_sucursal,codigo,nombre,tipo,moneda,saldo) VALUES (?,?,'CAJA','Caja','caja','USD',0)",(propia,matriz)).unwrap();
    let empleado=insertar_id(&mut db,"INSERT INTO rh_empleados(id_empresa,id_sucursal,creado_por,codigo,nombre,ingreso) VALUES (?,?,?,'EMP-AP','Empleado de apertura',?)",(propia,matriz,admin,&inicio)).unwrap();
    db.exec_drop("INSERT INTO co_integraciones(id_empresa,activa,fecha_inicio,reglas,tesoreria) VALUES (?,TRUE,?,?,?)",(propia,&inicio,json!({"activo_fijo":activo,"clientes":cliente_cuenta,"proveedores":pasivo,"inventario":inventario,"compras":gasto,"impuesto_compras":impuesto}).to_string(),json!({(banco.to_string()):efectivo,(caja.to_string()):efectivo_caja}).to_string())).unwrap();
    let grupo=insertar_id(&mut db,"INSERT INTO af_catalogos(id_empresa,clase,codigo,nombre,activo) VALUES (?,'grupos','G','Equipos',TRUE)",(propia,)).unwrap();let tipo=insertar_id(&mut db,"INSERT INTO af_catalogos(id_empresa,clase,codigo,nombre,id_padre,activo) VALUES (?,'tipos','T','Equipos',?,TRUE)",(propia,grupo)).unwrap();let _subtipo=insertar_id(&mut db,"INSERT INTO af_catalogos(id_empresa,clase,codigo,nombre,id_padre,activo) VALUES (?,'subtipos','S','Portátiles',?,TRUE)",(propia,tipo)).unwrap();let _ubicacion=insertar_id(&mut db,"INSERT INTO af_catalogos(id_empresa,clase,codigo,nombre,activo) VALUES (?,'ubicaciones','U','Oficina',TRUE)",(propia,)).unwrap();
    let plantilla=insertar_id(&mut db,"INSERT INTO inv_plantillas_contables(id_empresa,codigo,nombre,cuentas,activo) VALUES (?,'MED','MEDICAMENTOS',?,TRUE)",(propia,json!({"inventario":inventario}).to_string())).unwrap();
    let _categoria=insertar_id(&mut db,"INSERT INTO inv_categorias(id_empresa,codigo,nombre,id_plantilla_contable,activo) VALUES (?,'MED','MEDICAMENTOS',?,TRUE)",(propia,plantilla)).unwrap();
    let tipo:u64=db.exec_first("SELECT id FROM tipos_identificacion WHERE codigo='ruc' LIMIT 1",()).unwrap().unwrap();let identificacion=format!("8{:012}",u64::from(pid));let persona=insertar_id(&mut db,"INSERT INTO personas(id_tipo_identificacion,identificacion,nombre) VALUES (?,?,'Persona de prueba')",(tipo,&identificacion)).unwrap();let _cliente=insertar_id(&mut db,"INSERT INTO erp_clientes(id_empresa,id_persona,activo) VALUES (?,?,TRUE)",(propia,persona)).unwrap();let proveedor=insertar_id(&mut db,"INSERT INTO erp_proveedores(id_empresa,id_persona,tipo_identificacion,identificacion,nombre,activo) VALUES (?,?,'ruc',?,'Proveedor de prueba',TRUE)",(propia,persona,&identificacion)).unwrap();
    let producto=insertar_id(&mut db,"INSERT INTO inv_productos(id_empresa,codigo,nombre,unidad,tipo_producto,activo) VALUES (?,'IMP-MAT','Mercadería','UN','producto',TRUE)",(propia,)).unwrap();let bodega=insertar_id(&mut db,"INSERT INTO inv_bodegas(id_empresa,id_sucursal,codigo,nombre,activo) VALUES (?,?,'B','Bodega',TRUE)",(propia,matriz)).unwrap();
    let orden=insertar_id(&mut db,"INSERT INTO com_documentos(id_empresa,id_sucursal,modulo,tipo,numero,id_proveedor,tercero,fecha,subtotal,impuesto,total,estado_aprobacion) VALUES (?,?,'compras','ordenes-compra','OC-IMP',?,'Proveedor de prueba',?,20000,0,20000,'aprobada')",(propia,matriz,proveedor,&inicio)).unwrap();let linea=insertar_id(&mut db,"INSERT INTO com_lineas(id_empresa,id_documento,id_producto,descripcion,cantidad,precio,tasa,subtotal,impuesto,total) VALUES (?,?,?,'Mercadería',2000,1000000,0,20000,0,20000)",(propia,orden,producto)).unwrap();
    let local=insertar_id(&mut db,"INSERT INTO com_documentos(id_empresa,id_sucursal,modulo,tipo,numero,id_proveedor,tercero,fecha,subtotal,impuesto,total) VALUES (?,?,'compras','documentos','GASTO-LOCAL',?,'Proveedor de prueba',?,1000,150,1150)",(propia,matriz,proveedor,&inicio)).unwrap();let asiento=insertar_id(&mut db,"INSERT INTO co_asientos(id_empresa,id_periodo,numero,fecha,concepto,total,origen,id_origen) VALUES (?,?,1,?,'Gasto local',1150,'comercial.documento',?)",(propia,periodo,&inicio,local)).unwrap();db.exec_drop("INSERT INTO co_lineas(id_empresa,id_asiento,id_cuenta,debe,haber) VALUES (?,?,?,1000,0),(?,?,?,150,0),(?,?,?,0,1150)",(propia,asiento,gasto,propia,asiento,impuesto,propia,asiento,pasivo)).unwrap();
    drop(db);let mut estado=pruebas::estado_prueba();estado.base=base.clone();let cookie=|usuario|emitir_sesion(&estado,&HeaderMap::new(),usuario,false).headers()[header::SET_COOKIE].to_str().unwrap().split(';').next().unwrap().to_owned();let cookie_admin=cookie(admin);let cookie_ajeno=cookie(externo);let cookie_lector=cookie(lector);
    let app=crate::modulos::configuracion::importaciones::rutas().merge(crate::modulos::configuracion::http::rutas()).merge(crate::modulos::comercial::http::rutas()).merge(crate::modulos::clientes::http::rutas()).merge(crate::modulos::contabilidad::rutas()).merge(crate::modulos::activos_fijos::rutas()).merge(crate::modulos::vicky::rutas()).with_state(estado);let socket=tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();let direccion=socket.local_addr().unwrap();let servidor=tokio::spawn(async move{axum::serve(socket,app).await.unwrap()});
    tokio::task::spawn_blocking(move||{
        let mut db=Conexion::abrir(base).unwrap();
        let peticion_binaria=|metodo:&str,ruta:&str,cookie:&str,cuerpo:&[u8],tipo:&str,acepta:&str,status:u16| {
            let mut tcp=std::net::TcpStream::connect(direccion).unwrap();
            tcp.set_read_timeout(Some(Duration::from_secs(30))).unwrap();
            write!(tcp,"{metodo} {ruta} HTTP/1.1\r\nHost: 127.0.0.1:8083\r\nOrigin: http://127.0.0.1:8083\r\nCookie: {cookie}\r\nAccept: {acepta}\r\nContent-Type: {tipo}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",cuerpo.len()).unwrap();
            tcp.write_all(cuerpo).unwrap();
            let mut respuesta=Vec::new();tcp.read_to_end(&mut respuesta).unwrap();
            assert!(respuesta.starts_with(format!("HTTP/1.1 {status} ").as_bytes()),"{metodo} {ruta}: {:.3000}",String::from_utf8_lossy(&respuesta));
            let limite=respuesta.windows(4).position(|v|v==b"\r\n\r\n").unwrap();
            (String::from_utf8(respuesta[..limite].to_vec()).unwrap(),respuesta[limite+4..].to_vec())
        };
        let peticion=|metodo:&str,ruta:&str,cookie:&str,cuerpo:&str,tipo:&str,acepta:&str,status:u16|String::from_utf8(peticion_binaria(metodo,ruta,cookie,cuerpo.as_bytes(),tipo,acepta,status).1).unwrap();
        let revision_guia = format!("/configuraciones/importaciones/productos/{guia_importacion}/revisar");
        let html = peticion("GET", &revision_guia, &cookie_ajeno, "", "text/plain", "text/html", 200);
        assert!(html.contains("Revisemos el IVA de tu empresa") && html.contains("Falta un período contable para hoy"));
        assert!(html.contains("Volver a validar") && !html.contains("Confirmar e importar"));
        peticion("GET", &revision_guia, &cookie_admin, "", "text/plain", "text/html", 404);
        peticion("GET", &revision_guia, &cookie_lector, "", "text/plain", "text/html", 403);
        db.exec_drop("UPDATE erp_empresas SET configuracion_inicial_pendiente=TRUE WHERE id=?", (ajena,)).unwrap();
        let vicky = |pregunta: &str, estado| {
            let cuerpo = json!({"pregunta":pregunta}).to_string();
            peticion("POST", "/asistente/vicky", &cookie_ajeno, &cuerpo, "application/json", "application/json", estado)
        };
        let ayuda: Value = serde_json::from_str(&vicky("Cómo configuro mi empresa", 200)).unwrap();
        assert_eq!(ayuda["destino"]["url"], "/configuracion/importaciones");
        assert!(ayuda["respuesta"].as_str().unwrap().contains("Faustito"));
        vicky("¿Cuántos clientes tengo?", 409);
        vicky("Cómo funciona contabilidad", 409);
        db.exec_drop("UPDATE erp_empresas SET configuracion_inicial_pendiente=FALSE WHERE id=?", (ajena,)).unwrap();
        let json_http=|m:&str,r:&str,d:Value,status|{let cuerpo=d.to_string();serde_json::from_str::<Value>(&peticion(m,r,&cookie_admin,&cuerpo,"application/json","application/json",status)).unwrap_or(Value::Null)};
        let subir=|clase:&str,csv:&str|{let ruta=format!("/configuracion/importaciones/datos/{clase}");let cuerpo=format!("--AITROLTEST\r\nContent-Disposition: form-data; name=\"archivo\"; filename=\"prueba.csv\"\r\nContent-Type: text/csv\r\n\r\n{csv}\r\n--AITROLTEST--\r\n");let r=peticion("POST",&ruta,&cookie_admin,&cuerpo,"multipart/form-data; boundary=AITROLTEST","application/json",201);serde_json::from_str::<Value>(&r).unwrap()["data"]["id"].as_u64().unwrap()};
        let subir_excel=|clase:&str,libro:&[u8]| {
            let ruta=format!("/configuracion/importaciones/datos/{clase}");
            let mut cuerpo=b"--AITROLTEST\r\nContent-Disposition: form-data; name=\"archivo\"; filename=\"prueba.xlsx\"\r\nContent-Type: application/vnd.openxmlformats-officedocument.spreadsheetml.sheet\r\n\r\n".to_vec();
            cuerpo.extend_from_slice(libro);
            cuerpo.extend_from_slice(b"\r\n--AITROLTEST--\r\n");
            let respuesta=peticion_binaria("POST",&ruta,&cookie_admin,&cuerpo,"multipart/form-data; boundary=AITROLTEST","application/json",201).1;
            serde_json::from_slice::<Value>(&respuesta).unwrap()["data"]["id"].as_u64().unwrap()
        };
        for clase in ["activos","medicamentos","saldos-clientes","saldos-proveedores","saldos-bancos","saldos-cajas","saldos-obligaciones","saldos-prestamos","saldos-contables"] {
            let ruta=format!("/configuracion/importaciones/datos/{clase}/plantilla-excel");
            let (cabeceras,libro)=peticion_binaria("GET",&ruta,&cookie_admin,b"","text/plain","*/*",200);
            assert!(cabeceras.contains("application/vnd.openxmlformats-officedocument.spreadsheetml.sheet"));
            assert!(cabeceras.contains(&format!("plantilla-{clase}.xlsx")));
            assert!(libro.starts_with(b"PK\x03\x04"));
        }
        let confirmar=|clase:&str,id:u64,status|json_http("POST",&format!("/configuracion/importaciones/datos/{clase}/{id}/confirmar"),json!({}),status);
        let panel=peticion("GET","/configuracion/importaciones",&cookie_admin,"","text/plain","text/html",200);for titulo in ["Activos fijos","Medicamentos","Saldos iniciales de clientes","Saldos iniciales de proveedores","Saldos iniciales de bancos","Importaciones de compras"]{assert!(panel.contains(titulo),"Opción ausente {titulo}");}
        let malas=format!("codigo_banco;fecha;importe;cuenta_patrimonio\nBANCO;{inicio};500.00;310\nINVALIDO;{inicio};20;310");let carga=subir("saldos-bancos",&malas);let ruta=format!("/configuracion/importaciones/datos/saldos-bancos/{carga}");assert!(peticion("GET",&ruta,&cookie_admin,"","text/plain","text/html",200).contains("1 con errores"));peticion("GET",&ruta,&cookie_ajeno,"","text/plain","text/html",404);confirmar("saldos-bancos",carga,422);assert_eq!(db.exec_first::<u64,_>("SELECT saldo FROM cb_cuentas WHERE id=?",(banco,)).unwrap(),Some(0));
        let banco_csv=format!("codigo_banco;fecha;importe;cuenta_patrimonio\nBANCO;{inicio};500.00;310");let carga=subir("saldos-bancos",&banco_csv);let operacion=confirmar("saldos-bancos",carga,200)["data"][0]["id"].as_u64().unwrap();assert_eq!(subir("saldos-bancos",&banco_csv),carga);assert_eq!(confirmar("saldos-bancos",carga,200)["data"][0]["id"],operacion);assert_eq!(db.exec_first::<u64,_>("SELECT saldo FROM cb_cuentas WHERE id=?",(banco,)).unwrap(),Some(50000));
        let carga=subir("activos",&format!("codigo;nombre;subtipo;ubicacion;fecha;valor_apertura;vida_util_meses;cuenta_patrimonio\nAF-IMP;Portátil;S;U;{inicio};1000;36;310"));let bien=confirmar("activos",carga,200)["data"][0]["id"].as_u64().unwrap();assert_eq!(db.exec_first::<u64,_>("SELECT costo FROM af_activos WHERE id=?",(bien,)).unwrap(),Some(100000));
        let ficha_activo=format!("/activos-fijos/activos/{bien}");
        assert!(peticion("GET",&format!("{ficha_activo}/editar"),&cookie_admin,"","text/plain","text/html",200).contains("name=\"activo\""));
        json_http("PUT",&ficha_activo,json!({"codigo":"AF-IMP","nombre":"Portátil","activo":false}),200);
        assert_eq!(db.exec_first::<(bool,bool,u64),_>("SELECT activo,fecha_baja IS NULL,costo FROM af_activos WHERE id=?",(bien,)).unwrap(),Some((false,true,100000)));
        assert!(peticion("GET","/activos-fijos/activos?activo=2",&cookie_admin,"","text/plain","text/html",200).contains("AF-IMP"));
        json_http("PUT",&ficha_activo,json!({"codigo":"AF-IMP","nombre":"Portátil","activo":true}),200);
        assert_eq!(db.exec_first::<bool,_>("SELECT activo FROM af_activos WHERE id=?",(bien,)).unwrap(),Some(true));
        assert_eq!(db.exec_first::<u64,_>("SELECT COUNT(*) FROM co_asientos WHERE id_empresa=? AND origen='activos.alta' AND id_origen=?",(propia,bien)).unwrap(),Some(1));
        let carga=subir_excel("medicamentos",include_bytes!("prueba-importacion-medicamentos.xlsx"));let med=confirmar("medicamentos",carga,200)["data"][0]["id"].as_u64().unwrap();assert_eq!(db.exec_first::<(String,Option<u64>),_>("SELECT categoria,iva_codigo FROM inv_productos WHERE id=?",(med,)).unwrap(),Some(("MEDICAMENTOS".into(),Some(0))));assert_eq!(db.exec_first::<(u64,u64),_>("SELECT cantidad,costo_promedio FROM inv_existencias WHERE id_empresa=? AND id_producto=? AND id_bodega=?",(propia,med,bodega)).unwrap(),Some((10000,20000)));
        let cliente_csv=format!("identificacion;referencia;fecha;importe;plazo_dias;cuenta_patrimonio\n{identificacion};C-001;{inicio};150;30;310");let carga=subir("saldos-clientes",&cliente_csv);let saldo_cliente=confirmar("saldos-clientes",carga,200)["data"][0]["id"].as_u64().unwrap();let proveedor_csv=format!("identificacion;referencia;fecha;importe;plazo_dias;cuenta_patrimonio\n{identificacion};P-001;{inicio};200;30;310");let carga=subir("saldos-proveedores",&proveedor_csv);let saldo_proveedor=confirmar("saldos-proveedores",carga,200)["data"][0]["id"].as_u64().unwrap();
        assert!(peticion("GET","/clientes/reportes/cuentas-por-cobrar",&cookie_admin,"","text/plain","text/html",200).contains("SALDO-C-001"));assert!(peticion("GET","/proveedores/reportes/cuentas-por-pagar",&cookie_admin,"","text/plain","text/html",200).contains("SALDO-P-001"));assert!(peticion("GET",&format!("/ventas/documentos/{saldo_cliente}/cobro"),&cookie_admin,"","text/plain","text/html",200).contains("SALDO-C-001"));assert!(peticion("GET",&format!("/proveedores/pagos/{saldo_proveedor}/crear"),&cookie_admin,"","text/plain","text/html",200).contains("SALDO-P-001"));
        json_http("POST",&format!("/ventas/documentos/{saldo_cliente}/cobro"),json!({"id_cuenta":banco,"fecha":hoy,"importe":"5.00","referencia":"COBRO-APERTURA","clave_operacion":"aa98c6b3-52d1-4a32-9529-f23696e680b6"}),200);
        json_http("POST",&format!("/proveedores/pagos/{saldo_proveedor}"),json!({"id_cuenta":banco,"fecha":hoy,"importe":"10.00","referencia":"PAGO-APERTURA","clave_operacion":"0349b599-8685-4e54-a564-9bde7030c8f7"}),201);
        assert_eq!(db.exec_first::<u64,_>("SELECT saldo FROM cb_cuentas WHERE id=?",(banco,)).unwrap(),Some(49500));
        for (clase,titulo) in [("saldos-cajas","Saldos iniciales de cajas"),("saldos-obligaciones","Saldos iniciales de obligaciones bancarias"),("saldos-prestamos","Saldos iniciales de préstamos a empleados"),("saldos-contables","Otros saldos iniciales contables")] {
            assert!(panel.contains(titulo),"Falta {titulo}");
            let html=peticion("GET",&format!("/configuracion/importaciones/datos/{clase}"),&cookie_admin,"","text/plain","text/html",200);
            assert!(html.contains("Plantilla Excel")&&html.contains("Registro manual"));
        }
        let manual="/configuracion/importaciones/datos/saldos-clientes/manual";
        assert!(peticion("GET",manual,&cookie_admin,"","text/plain","text/html",200).contains("Revisar y contabilizar"));
        let datos=json!({"identificacion":identificacion,"referencia":"C-002","fecha":inicio,"importe":"25.00","plazo_dias":"15","cuenta_patrimonio":"310"});
        let carga=json_http("POST",manual,datos.clone(),201)["data"]["id"].as_u64().unwrap();
        let registrado=confirmar("saldos-clientes",carga,200)["data"][0]["id"].as_u64().unwrap();
        assert_eq!(json_http("POST",manual,datos,201)["data"]["id"].as_u64(),Some(carga));
        assert_eq!(db.exec_first::<u64,_>("SELECT total FROM com_documentos WHERE id_empresa=? AND id=? AND tipo='saldos-iniciales'",(propia,registrado)).unwrap(),Some(2500));

        let identificacion_saldo = format!("0{:09}", u64::from(pid));
        let nombre_saldo = format!("APERTURA{pid}");
        let persona_saldo = insertar_id(&mut db,"INSERT INTO personas(id_tipo_identificacion,identificacion,nombre,apellido) VALUES (1,?,?,'Prueba')",(&identificacion_saldo,&nombre_saldo)).unwrap();
        for (clase, rol, tabla, modulo, cuenta_debe, cuenta_haber) in [
            ("saldos-proveedores", "proveedor", "erp_proveedores", "compras", patrimonio, pasivo),
            ("saldos-clientes", "cliente", "erp_clientes", "ventas", cliente_cuenta, patrimonio),
        ] {
            let ruta = format!("/configuracion/importaciones/datos/{clase}");
            let opciones = format!("{ruta}/opciones/identificacion");
            let html = peticion("GET", &format!("{ruta}/manual"), &cookie_admin, "", "text/plain", "text/html", 200);
            assert!(html.contains(&format!("data-tercero-vincular=\"{rol}\"")) && html.contains("data-tercero-valor=\"identificacion\""));
            let buscar = |termino: &str, sesion: &str| serde_json::from_str::<Value>(&peticion("GET", &format!("{opciones}?q={termino}"), sesion, "", "text/plain", "application/json", 200)).unwrap();
            assert_eq!(buscar(&identificacion,&cookie_admin)["results"][0]["id"], identificacion);
            assert_eq!(buscar(&nombre_saldo,&cookie_admin)["results"][0]["id"], format!("persona:{persona_saldo}"));
            assert_eq!(buscar(&identificacion_saldo,&cookie_admin)["results"][0]["origen"], "persona");
            assert_eq!(db.exec_first::<u64,_>(format!("SELECT COUNT(*) FROM {tabla} WHERE id_empresa=? AND id_persona=?"),(propia,persona_saldo)).unwrap(),Some(0));
            peticion("GET", &format!("{opciones}?q={identificacion_saldo}"), &cookie_lector, "", "text/plain", "application/json", 403);
            peticion("POST", &opciones, &cookie_lector, &json!({"persona":persona_saldo}).to_string(), "application/json", "application/json", 403);
            json_http("POST",&opciones,json!({"persona":0}),422);
            let vinculo = json_http("POST",&opciones,json!({"persona":persona_saldo,"id_empresa":ajena}),200);
            let tercero = vinculo["data"]["id"].as_u64().unwrap();
            assert_eq!(vinculo["data"]["identificacion"], identificacion_saldo);
            assert_eq!(json_http("POST",&opciones,json!({"persona":persona_saldo}),200)["data"]["id"],tercero);
            let registro = buscar(&identificacion_saldo,&cookie_admin);
            assert_eq!(registro["results"][0]["id"], identificacion_saldo);
            assert!(registro["results"][0].get("origen").is_none());
            assert_eq!(buscar(&identificacion_saldo,&cookie_ajeno)["results"][0]["id"],format!("persona:{persona_saldo}"));
            assert_eq!(db.exec_first::<u64,_>(format!("SELECT COUNT(*) FROM {tabla} WHERE id_empresa=? AND id_persona=?"),(propia,persona_saldo)).unwrap(),Some(1));
            assert_eq!(db.exec_first::<u64,_>(format!("SELECT COUNT(*) FROM {tabla} WHERE id_empresa=? AND id_persona=?"),(ajena,persona_saldo)).unwrap(),Some(0));
            assert_eq!(buscar(&format!("SINAPERTURA{pid}"),&cookie_admin)["results"][0]["origen"],"nuevo");
            let saldo = json!({"identificacion":identificacion_saldo,"referencia":format!("PERSONA-{rol}"),"fecha":inicio,"importe":"12.34","cuenta_patrimonio":"310"});
            let lote = json_http("POST",&format!("{ruta}/manual"),saldo.clone(),201)["data"]["id"].as_u64().unwrap();
            let documento = confirmar(clase,lote,200)["data"][0]["id"].as_u64().unwrap();
            assert_eq!(db.exec_first::<(u64,u64,String),_>("SELECT emisor,total,modulo FROM com_documentos WHERE id_empresa=? AND id=? AND tipo='saldos-iniciales'",(propia,documento)).unwrap(),Some((tercero,1234,modulo.into())));
            let partidas:Vec<(u64,u64,u64)>=db.exec("SELECT l.id_cuenta,l.debe,l.haber FROM co_lineas l JOIN co_asientos a ON a.id_empresa=l.id_empresa AND a.id=l.id_asiento WHERE a.id_empresa=? AND a.origen='comercial.documento' AND a.id_origen=?",(propia,documento)).unwrap();
            assert_eq!(partidas.len(),2);
            assert!(partidas.contains(&(cuenta_debe,1234,0)) && partidas.contains(&(cuenta_haber,0,1234)));
            assert_eq!(json_http("POST",&format!("{ruta}/manual"),saldo,201)["data"]["id"],lote);
        }
        assert_eq!(db.exec_first::<u64,_>("SELECT COUNT(*) FROM personas WHERE identificacion=?",(&identificacion_saldo,)).unwrap(),Some(1));
        let carga=subir("saldos-cajas",&format!("codigo_caja;fecha;importe;cuenta_patrimonio\nCAJA;{inicio};75.00;310"));
        confirmar("saldos-cajas",carga,200);
        assert_eq!(db.exec_first::<u64,_>("SELECT saldo FROM cb_cuentas WHERE id=?",(caja,)).unwrap(),Some(7500));
        let carga=subir("saldos-obligaciones",&format!("acreedor;referencia;fecha;vencimiento;importe;cuenta;cuenta_patrimonio\nBanco de prueba;PREST-01;{inicio};{fin};1000.00;220;310\nBanco de prueba;PREST-02;{inicio};{fin};250.00;220;310"));
        let resultado=confirmar("saldos-obligaciones",carga,200);
        let asiento=resultado["data"][0]["id"].as_u64().unwrap();
        assert_eq!(db.exec_first::<(u64,u64),_>("SELECT id_cuenta,haber FROM co_lineas WHERE id_empresa=? AND id_asiento=? AND haber>0",(propia,asiento)).unwrap(),Some((obligacion,100000)));
        assert_eq!(db.exec_first::<u64,_>("SELECT COUNT(*) FROM co_saldos_iniciales WHERE id_empresa=? AND clase='saldos-obligaciones' AND id_asiento IS NOT NULL",(propia,)).unwrap(),Some(2));
        assert_eq!(confirmar("saldos-obligaciones",carga,200),resultado);
        let carga=subir("saldos-prestamos",&format!("codigo_empleado;referencia;fecha;importe;cuenta;cuenta_patrimonio\nEMP-AP;EMP-PREST-01;{inicio};300.00;125;310"));
        let prestamo=confirmar("saldos-prestamos",carga,200)["data"][0]["id"].as_u64().unwrap();
        assert_eq!(db.exec_first::<(u64,u64,String),_>("SELECT id_empleado,importe,estado FROM rh_procesos WHERE id_empresa=? AND id=?",(propia,prestamo)).unwrap(),Some((empleado,30000,"aprobado".into())));
        assert_eq!(db.exec_first::<(u64,u64,String),_>("SELECT l.id_cuenta,l.debe,a.flujo FROM co_asientos a JOIN co_lineas l ON l.id_empresa=a.id_empresa AND l.id_asiento=a.id WHERE a.id_empresa=? AND a.origen='rrhh.prestamo' AND a.id_origen=? AND l.debe>0",(propia,prestamo)).unwrap(),Some((cuenta_prestamo,30000,"apertura".into())));
        let carga=subir("saldos-contables",&format!("referencia;fecha;importe;naturaleza;cuenta;cuenta_patrimonio\nOTRO-PASIVO;{inicio};125.00;haber;230;310"));
        let asiento=confirmar("saldos-contables",carga,200)["data"][0]["id"].as_u64().unwrap();
        assert_eq!(db.exec_first::<(u64,u64),_>("SELECT id_cuenta,haber FROM co_lineas WHERE id_empresa=? AND id_asiento=? AND haber>0",(propia,asiento)).unwrap(),Some((otro_pasivo,12500)));
        let incorrecta=subir("saldos-contables",&format!("referencia;fecha;importe;naturaleza;cuenta;cuenta_patrimonio\nDUPLICA-CARTERA;{inicio};10.00;debe;120;310"));
        confirmar("saldos-contables",incorrecta,422);
        assert_eq!(db.exec_first::<u64,_>("SELECT saldo FROM cb_cuentas WHERE id=?",(banco,)).unwrap(),Some(49500));
        let base_ruta="/compras/importaciones";
        let listado_vacio=peticion("GET",base_ruta,&cookie_admin,"","text/plain","text/html",200);
        for texto in ["clientes-directorio", "clientes-busqueda", "clientes-tabla-cabecera", "clientes-vacio", "0 importaciones", "0 registros"] {
            assert!(listado_vacio.contains(texto), "Falta {texto} en el listado de importaciones");
        }
        let captura=peticion("GET",&format!("{base_ruta}/crear"),&cookie_admin,"","text/plain","text/html",200);
        for texto in ["factura-venta.css","factura-distribucion","Orden de compra y expediente","Logística y destino","Resumen de la orden","data-importacion-proveedor","data-importacion-importe"]{assert!(captura.contains(texto),"Falta {texto}");}
        let opciones=format!("{base_ruta}/opciones/ordenes?q=OC-IMP");
        let catalogo:Value=serde_json::from_str(&peticion("GET",&opciones,&cookie_admin,"","text/plain","application/json",200)).unwrap();
        assert_eq!(catalogo["results"][0]["id"],orden.to_string());
        assert_eq!(catalogo["results"][0]["proveedor"],"Proveedor de prueba");
        assert_eq!(catalogo["results"][0]["id_proveedor"],proveedor.to_string());
        assert_eq!(catalogo["results"][0]["subtotal"],"200.00");
        assert_eq!(catalogo["results"][0]["impuesto"],"0.00");
        assert_eq!(catalogo["results"][0]["total"],"200.00");
        let ajeno:Value=serde_json::from_str(&peticion("GET",&opciones,&cookie_ajeno,"","text/plain","application/json",200)).unwrap();
        assert_eq!(ajeno["results"],json!([]));
        let pais=db.exec_first::<(u64,String),_>("SELECT id,nombre FROM paises WHERE codigo='CA'",()).unwrap().unwrap();
        let paises:Value=serde_json::from_str(&peticion("GET",&format!("{base_ruta}/opciones/paises?q=CA"),&cookie_admin,"","text/plain","application/json",200)).unwrap();
        assert!(paises["results"].as_array().unwrap().iter().any(|v|v["id"]==pais.0.to_string()));
        let filtradas:Value=serde_json::from_str(&peticion("GET",&format!("{opciones}&id_proveedor={proveedor}"),&cookie_admin,"","text/plain","application/json",200)).unwrap();
        assert_eq!(filtradas["results"][0]["id"],orden.to_string());
        let formulario=format!("numero=EXP-001&id_orden={orden}&id_proveedor={proveedor}&id_bodega={bodega}&id_cuenta_transito={transito}&id_pais={}&observacion=Embarque+de+prueba&fecha={inicio}",pais.0);
        peticion("POST",base_ruta,&cookie_admin,&formulario.replace(&format!("id_proveedor={proveedor}"),"id_proveedor=999999999"),"application/x-www-form-urlencoded","application/json",422);
        let exp=serde_json::from_str::<Value>(&peticion("POST",base_ruta,&cookie_admin,&formulario,"application/x-www-form-urlencoded","application/json",201)).unwrap()["data"]["id"].as_u64().unwrap();
        let listado=peticion("GET",&format!("{base_ruta}?q=EXP-001&page=999"),&cookie_admin,"","text/plain","text/html",200);
        assert!(listado.contains("1 importación") && listado.contains("Mostrando 1 de 1 registro") && listado.contains(&format!("{base_ruta}/{exp}")));
        assert!(peticion("GET",&format!("{base_ruta}?q=sin-coincidencia"),&cookie_admin,"","text/plain","text/html",200).contains("No hay coincidencias"));
        assert!(peticion("GET",base_ruta,&cookie_ajeno,"","text/plain","text/html",200).contains("0 importaciones"));
        assert_eq!(db.exec_first::<String,_>("SELECT procedencia FROM com_importaciones_compra WHERE id=?",(exp,)).unwrap(),Some(pais.1));
        let ruta=format!("{base_ruta}/{exp}");let detalle=peticion("GET",&ruta,&cookie_admin,"","text/plain","text/html",200);
        for texto in ["Registrar factura internacional","factura-distribucion","Resumen del costo","Embarque de prueba"]{assert!(detalle.contains(texto),"Falta {texto}");}
        peticion("GET",&ruta,&cookie_ajeno,"","text/plain","text/html",404);
        json_http("POST",&format!("/compras/ordenes-compra/{orden}/recepciones"),json!({"id_bodega":bodega,"clave_operacion":"f64c2a34-eca3-4d9b-9bc2-50f0bc0b1f48","lineas":[{"id_linea_orden":linea,"cantidad":"2.000"}]}),409);
        json_http("POST",&format!("{ruta}/facturas"),json!({"id_proveedor":proveedor,"clase":"mercaderia","referencia":"EX-1","fecha":inicio,"moneda":"EUR","importe":"100.00","tipo_cambio":"2.000000","plazo_dias":30}),200);json_http("POST",&format!("{ruta}/facturas"),json!({"id_proveedor":proveedor,"clase":"gasto","referencia":"FLETE-1","fecha":inicio,"moneda":"USD","importe":"20.00","tipo_cambio":"1","plazo_dias":30}),200);json_http("POST",&format!("{ruta}/gastos"),json!({"id_documento":local}),200);
        assert!(peticion("GET",&format!("/compras/ordenes-compra/{orden}"),&cookie_admin,"","text/plain","text/html",200).contains(&format!("/compras/importaciones/{exp}")));
        if let Some(destino)=std::env::var_os("AITROL_PRUEBA_IMPORTACIONES_VISTA") { let destino=std::path::PathBuf::from(destino);assert!(destino.starts_with(std::path::PathBuf::from(&perfil).parent().unwrap()));std::fs::write(destino.join("vista-datos-importacion.html"),panel).unwrap();std::fs::write(destino.join("vista-nueva-importacion.html"),captura).unwrap();std::fs::write(destino.join("vista-expediente-importacion.html"),peticion("GET",&ruta,&cookie_admin,"","text/plain","text/html",200)).unwrap();std::fs::write(destino.join("vista-listado-importacion-vacio.html"),listado_vacio).unwrap();std::fs::write(destino.join("vista-listado-importacion.html"),listado).unwrap();std::fs::write(destino.join("vista-listado-clientes.html"),peticion("GET","/clientes",&cookie_ajeno,"","text/plain","text/html",200)).unwrap(); }
        if let Some(destino)=std::env::var_os("AITROL_PRUEBA_VISTA_MOVIL") {
            let destino=std::path::PathBuf::from(destino);assert!(destino.starts_with(std::path::PathBuf::from(&perfil).parent().unwrap()));
            let compras=peticion("GET","/compras/documentos",&cookie_admin,"","text/plain","text/html",200);
            assert!(compras.contains("listado-cabecera-accion") && compras.contains("Seguimiento de abastecimiento"));
            std::fs::write(destino.join("vista-compras-movil.html"),compras).unwrap();
            std::fs::write(destino.join("vista-crm-movil.html"),peticion("GET","/clientes/crm",&cookie_admin,"","text/plain","text/html",200)).unwrap();
        }
        json_http("POST",&format!("{ruta}/liquidar"),json!({"fecha":hoy}),200);json_http("POST",&format!("{ruta}/liquidar"),json!({"fecha":hoy}),200);assert_eq!(db.exec_first::<(u64,u64),_>("SELECT cantidad,costo_promedio FROM inv_existencias WHERE id_empresa=? AND id_producto=? AND id_bodega=?",(propia,producto,bodega)).unwrap(),Some((2000,1150000)));
        assert_eq!(db.exec_first::<u64,_>("SELECT total FROM co_asientos WHERE id_empresa=? AND origen='comercial.importacion-liquidacion' AND id_origen=?",(propia,exp)).unwrap(),Some(23000));assert_eq!(db.exec_first::<u64,_>("SELECT COUNT(*) FROM com_partidas_importacion WHERE id_empresa=? AND id_importacion=?",(propia,exp)).unwrap(),Some(1));let saldo: (u64,u64)=db.exec_first("SELECT CAST(SUM(debe) AS BIGINT),CAST(SUM(haber) AS BIGINT) FROM co_lineas WHERE id_empresa=?",(propia,)).unwrap().unwrap();assert_eq!(saldo.0,saldo.1);assert!(peticion("GET",&ruta,&cookie_admin,"","text/plain","text/html",200).contains("Liquidada"));
        let informe=peticion("GET",&format!("/contabilidad/reportes/balance-financiero?hasta={hoy}"),&cookie_admin,"","text/plain","text/html",200);assert!(informe.contains("Liquidaciones de importaciones")&&!informe.contains("operación(es) por revisar sin asiento vinculado"));
        let _=patrimonio;
    }).await.unwrap();servidor.abort();
}

#[tokio::test]
#[ignore = "requiere PostgreSQL local descartable aitrol_pruebas"]
async fn registro_activos_y_directorios_api_en_postgresql() {
    use serde_json::{Value,json};
    use sha2::{Digest,Sha256};
    let perfil=std::env::var_os("AITROL_PRUEBA_PERFIL_POSTGRES").unwrap();
    let valores:HashMap<_,_>=dotenvy::from_path_iter(&perfil).unwrap().map(Result::unwrap).collect();
    assert_eq!(valores["DB_HOST"],"127.0.0.1");assert_eq!(valores["DB_DATABASE"],"aitrol_pruebas");
    let base=configurar_base(&valores).unwrap();
    let mut db=Conexion::abrir(base.clone()).unwrap();
    assert_eq!(db.exec_first::<String,_>("SELECT current_database()",()).unwrap().as_deref(),Some("aitrol_pruebas"));
    let pid=std::process::id();
    let empresa=|db:&mut Conexion,n:u32|insertar_id(db,"INSERT INTO erp_empresas(ruc,razon_social,configuracion_inicial_pendiente) VALUES (?,'Directorio descartable',FALSE)",(format!("5{:012}",u64::from(pid)*10+u64::from(n)),)).unwrap();
    let propia=empresa(&mut db,1);let ajena=empresa(&mut db,2);
    let usuario=|db:&mut Conexion,empresa:u64|insertar_id(db,"INSERT INTO users(id_empresa,name,email,password,is_admin,activo) VALUES (?,'Administrador de prueba',?,'prueba',TRUE,TRUE)",(empresa,format!("directorio-{empresa}@example.invalid"))).unwrap();
    let admin=usuario(&mut db,propia);let externo=usuario(&mut db,ajena);
    let sucursal=|db:&mut Conexion,empresa:u64|insertar_id(db,"INSERT INTO erp_sucursales(id_empresa,codigo,nombre) VALUES (?,'M','Matriz de prueba')",(empresa,)).unwrap();
    let matriz=sucursal(&mut db,propia);let _=sucursal(&mut db,ajena);
    let token=|db:&mut Conexion,empresa,usuario,alcances:Value,nombre:&str|{
        let clave=format!("directorios-{pid}-{nombre}");let huella=format!("{:x}",Sha256::digest(clave.as_bytes()));
        let id=insertar_id(db,"INSERT INTO personal_access_tokens(id_empresa,tokenable_type,tokenable_id,name,token,abilities) VALUES (?,?,?,?,?,?)",(empresa,r"App\Models\User",usuario,nombre,huella,alcances.to_string())).unwrap();format!("{id}|{clave}")
    };
    let completa=token(&mut db,propia,admin,json!(["clientes:leer","clientes:escribir","proveedores:leer","proveedores:escribir","proveedores:eliminar","proveedores:pagar","compras:leer","compras:escribir","ventas:leer","ventas:escribir","ventas:cobrar"]),"completa");
    let lectura=token(&mut db,propia,admin,json!(["clientes:leer","proveedores:leer","compras:leer","ventas:leer"]),"lectura");
    let ajeno=token(&mut db,ajena,externo,json!(["clientes:leer","proveedores:leer","compras:leer","compras:escribir","ventas:leer","ventas:escribir","ventas:cobrar"]),"ajeno");
    let vendedor=insertar_id(&mut db,"INSERT INTO users(id_empresa,name,email,password,is_admin,activo) VALUES (?,'Vendedor de prueba',?,'prueba',TRUE,TRUE)",(propia,format!("cotizaciones-{propia}@example.invalid"))).unwrap();
    let ventas_token=token(&mut db,propia,vendedor,json!(["ventas:leer","ventas:escribir"]),"ventas");
    let terceros_token=token(&mut db,propia,vendedor,json!(["ventas:escribir","clientes:escribir"]),"terceros");
    let administrador_global = insertar_id(&mut db,
        "INSERT INTO users(id_empresa,name,email,password,is_admin,is_admin_global,activo)
         VALUES (?,'Integración Personas',?,'prueba',TRUE,TRUE,TRUE)",
        (propia, format!("personas-{pid}@example.invalid"))).unwrap();
    let personas_token = token(&mut db, propia, administrador_global, json!(["personas:leer"]), "personas");
    let (hoy,anio)=infraestructura::fecha(&mut db).unwrap();let inicio=format!("{anio}-01-01");let fin=format!("{anio}-12-31");
    let periodo=insertar_id(&mut db,"INSERT INTO co_periodos(id_empresa,nombre,desde,hasta) VALUES (?,'Período de prueba',?,?)",(propia,&inicio,&fin)).unwrap();
    let cuenta=|db:&mut Conexion,codigo:&str,clase:&str,efectivo:bool|insertar_id(db,"INSERT INTO co_cuentas(id_empresa,codigo,nombre,clase,auxiliar,activo,efectivo) VALUES (?,?,?,?,TRUE,TRUE,?)",(propia,codigo,codigo,clase,efectivo)).unwrap();
    let activo=cuenta(&mut db,"140","activo",false);let pasivo=cuenta(&mut db,"210","pasivo",false);let gasto=cuenta(&mut db,"510","gasto",false);let efectivo=cuenta(&mut db,"110","activo",true);
    let inventario=cuenta(&mut db,"130","activo",false);let transitoria=cuenta(&mut db,"220","pasivo",false);let depreciacion=cuenta(&mut db,"520","gasto",false);let acumulada=cuenta(&mut db,"149","activo",false);
    let clientes_cuenta=cuenta(&mut db,"120","activo",false);let ingresos=cuenta(&mut db,"410","ingreso",false);let ajuste=cuenta(&mut db,"530","gasto",false);
    let banco=insertar_id(&mut db,"INSERT INTO cb_cuentas(id_empresa,id_sucursal,codigo,nombre,tipo,moneda,saldo) VALUES (?,?,'BANCO','Banco de prueba','banco','USD',100000)",(propia,matriz)).unwrap();
    db.exec_drop("INSERT INTO co_integraciones(id_empresa,activa,fecha_inicio,reglas,tesoreria) VALUES (?,TRUE,?,?,?)",(propia,&inicio,json!({"activo_fijo":activo,"pasivo_activo":pasivo,"proveedores":pasivo,"inventario":inventario,"recepciones_por_facturar":transitoria,"compras":gasto,"depreciacion":depreciacion,"depreciacion_acumulada":acumulada,"clientes":clientes_cuenta,"ventas":ingresos,"ajustes_inventario":ajuste}).to_string(),json!({(banco.to_string()):efectivo}).to_string())).unwrap();
    let grupo=insertar_id(&mut db,"INSERT INTO af_catalogos(id_empresa,clase,codigo,nombre,activo) VALUES (?,'grupos','G','Equipos',TRUE)",(propia,)).unwrap();
    let tipo=insertar_id(&mut db,"INSERT INTO af_catalogos(id_empresa,clase,codigo,nombre,id_padre,activo) VALUES (?,'tipos','T','Computación',?,TRUE)",(propia,grupo)).unwrap();
    let subtipo=insertar_id(&mut db,"INSERT INTO af_catalogos(id_empresa,clase,codigo,nombre,id_padre,vida_util_meses,activo) VALUES (?,'subtipos','S','Portátiles',?,36,TRUE)",(propia,tipo)).unwrap();
    let ubicacion=insertar_id(&mut db,"INSERT INTO af_catalogos(id_empresa,clase,codigo,nombre,activo) VALUES (?,'ubicaciones','U','Oficina',TRUE)",(propia,)).unwrap();
    drop(db);
    let mut estado=pruebas::estado_prueba();estado.base=base.clone();
    let cookie=emitir_sesion(&estado,&HeaderMap::new(),admin,false).headers()[header::SET_COOKIE].to_str().unwrap().split(';').next().unwrap().to_owned();
    let cookie_externa=emitir_sesion(&estado,&HeaderMap::new(),externo,false).headers()[header::SET_COOKIE].to_str().unwrap().split(';').next().unwrap().to_owned();
    let app=crate::modulos::activos_fijos::rutas().merge(crate::modulos::clientes::http::rutas()).merge(crate::modulos::proveedores::rutas()).merge(crate::modulos::comercial::http::rutas())
        .merge(crate::modulos::configuracion::importaciones::rutas()).with_state(estado);
    let socket=tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();let direccion=socket.local_addr().unwrap();
    let servidor=tokio::spawn(async move{axum::serve(socket,app).await.unwrap()});
    tokio::task::spawn_blocking(move||{
        let mut db=Conexion::abrir(base).unwrap();
        let peticion=|metodo:&str,ruta:&str,credencial:&str,cuerpo:&str,tipo:&str,acepta:&str,codigo:u16|{
            let mut tcp=std::net::TcpStream::connect(direccion).unwrap();tcp.set_read_timeout(Some(Duration::from_secs(20))).unwrap();
            write!(tcp,"{metodo} {ruta} HTTP/1.1\r\nHost: 127.0.0.1:8083\r\nOrigin: http://127.0.0.1:8083\r\n{credencial}\r\nAccept: {acepta}\r\nContent-Type: {tipo}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{cuerpo}",cuerpo.len()).unwrap();
            let mut respuesta=String::new();tcp.read_to_string(&mut respuesta).unwrap();assert!(respuesta.starts_with(&format!("HTTP/1.1 {codigo} ")),"{metodo} {ruta}: {respuesta:.2000}");respuesta.split_once("\r\n\r\n").unwrap().1.to_owned()
        };
        let api=|metodo:&str,ruta:&str,token:&str,datos:Value,codigo:u16|{
            let cuerpo=if datos.is_null(){String::new()}else{datos.to_string()};
            let respuesta=peticion(metodo,ruta,&format!("Authorization: Bearer {token}"),&cuerpo,"application/json","application/json",codigo);
            serde_json::from_str::<Value>(&respuesta).unwrap_or(Value::Null)
        };
        let sesion=format!("Cookie: {cookie}");let af="/activos-fijos/activos";
        let html=peticion("GET",&format!("{af}/crear"),&sesion,"","application/x-www-form-urlencoded","text/html",200);
        for texto in ["ficha-activo-fijo","required autofocus","Si lo dejas vacío, se usa la vida útil del subtipo","data-select2-placeholder=\"Seleccionar\"","bi-check2 me-1",">Registrar</button>","data-usuario-tab=\"general\"","data-usuario-tab=\"adquisicion\"","data-usuario-tab=\"contabilidad\"","140 · 140","Depreciación acumulada (USD)"]{assert!(html.contains(texto),"Falta {texto}");}
        let opciones=peticion("GET",&format!("{af}/opciones/subtipos?q=Port"),&sesion,"","application/json","application/json",200);
        let subtipo_opcion=serde_json::from_str::<Value>(&opciones).unwrap()["results"][0].clone();
        assert_eq!(subtipo_opcion["id"],subtipo.to_string());assert_eq!(subtipo_opcion["tipo"],"Computación");assert_eq!(subtipo_opcion["grupo"],"Equipos");assert_eq!(subtipo_opcion["vida_util_meses"],36);
        if let Some(ruta)=std::env::var_os("AITROL_PRUEBA_VISTA_ACTIVO") {
            let destino=std::path::PathBuf::from(ruta);
            assert!(destino.starts_with(std::path::PathBuf::from(perfil).parent().unwrap()));
            std::fs::write(destino,html).unwrap();
        }
        let datos=format!("codigo=AF-WEB&nombre=Equipo+portatil&id_subtipo={subtipo}&id_ubicacion={ubicacion}&fecha_adquisicion={inicio}&costo=1200.00&valor_residual=0.00");
        let respuesta=peticion("POST",af,&sesion,&datos,"application/x-www-form-urlencoded","application/json",201);
        let bien=serde_json::from_str::<Value>(&respuesta).unwrap()["data"]["id"].as_u64().unwrap();
        assert_eq!(db.exec_first::<u64,_>("SELECT vida_util_meses FROM af_activos WHERE id=? AND id_empresa=?",(bien,propia)).unwrap(),Some(36));
        let detalle=format!("{af}/{bien}");
        let vista=peticion("GET",&format!("{detalle}/editar"),&sesion,"","application/x-www-form-urlencoded","text/html",200);
        assert!(vista.contains(">Guardar cambios</button>")&&vista.contains("1200.00")&&!vista.contains("name=\"fecha_adquisicion\"")&&vista.contains("Asiento de alta N.º")&&vista.contains("210 · 210"));
        let actualizacion="_method=PUT&codigo=AF-WEB&nombre=Equipo+actualizado&vida_util_meses=36&costo=1200.00&valor_residual=0.00";
        peticion("POST",&detalle,&sesion,actualizacion,"application/x-www-form-urlencoded","application/json",200);
        peticion("POST",&detalle,&sesion,&actualizacion.replace("1200.00","1300.00"),"application/x-www-form-urlencoded","application/json",409);
        let vista=peticion("GET",&detalle,&sesion,"","application/x-www-form-urlencoded","text/html",200);
        assert!(vista.contains("Equipo actualizado")&&vista.contains("Asiento N.º")&&vista.contains("Creado el"));
        assert_eq!(db.exec_first::<u64,_>("SELECT COUNT(*) FROM co_asientos WHERE id_empresa=? AND origen='activos.alta' AND id_origen=?",(propia,bien)).unwrap(),Some(1));
        let respuesta=peticion("POST","/activos-fijos/depreciaciones",&sesion,&format!("id_activo={bien}&periodo={anio}-01"),"application/x-www-form-urlencoded","application/json",201);
        let cuota=serde_json::from_str::<Value>(&respuesta).unwrap()["data"]["id"].as_u64().unwrap();
        assert_eq!(db.exec_first::<u64,_>("SELECT depreciado FROM af_activos WHERE id_empresa=? AND id=?",(propia,bien)).unwrap(),Some(3333));
        assert_eq!(db.exec_first::<u64,_>("SELECT total FROM co_asientos WHERE id_empresa=? AND origen='activos.depreciacion' AND id_origen=?",(propia,cuota)).unwrap(),Some(3333));
        let vista=peticion("GET",&format!("{detalle}/editar"),&sesion,"","application/x-www-form-urlencoded","text/html",200);
        assert!(vista.contains("33.33")&&vista.contains("1166.67")&&vista.contains("149 · 149"));
        let clientes="/api/v1/clientes";
        let identificacion=format!("C{pid}PRUEBA");
        let carga=json!({"tipo_identificacion":"pasaporte","identificacion":identificacion,"primer_nombre":"Ana","primer_apellido":"Prueba","email":"ana@example.invalid","ciudad":"Guayaquil","latitud":-2.19,"longitud":-79.88,"contactos":[{"nombre":"Contacto de prueba","telefono":"123"}]});
        api("POST",clientes,&lectura,carga.clone(),403);
        let cliente=api("POST",clientes,&completa,carga.clone(),201)["data"].clone();
        let id_cliente=cliente["id"].as_u64().unwrap();let persona=cliente["id_persona"].as_u64().unwrap();
        assert_eq!(cliente["nombre"],"Ana Prueba");assert_eq!(cliente["ciudad"],"Guayaquil");assert_eq!(cliente["contactos"][0]["nombre"],"Contacto de prueba");
        let lista=api("GET",&format!("{clientes}?q=Ana%20Prueba"),&lectura,Value::Null,200);
        assert_eq!(lista["meta"]["total"],1);assert_eq!(lista["data"][0]["id"],id_cliente);
        let ficha_cliente=format!("{clientes}/{id_cliente}");api("GET",&ficha_cliente,&ajeno,Value::Null,404);
        let actualizado=api("PUT",&ficha_cliente,&completa,json!({"tipo_identificacion":"pasaporte","identificacion":identificacion,"nombre":"Ana Prueba","activo":true}),200)["data"].clone();
        assert_eq!(actualizado["nombres"],"Ana");assert_eq!(actualizado["apellidos"],"Prueba");assert_eq!(actualizado["email"],"ana@example.invalid");assert_eq!(actualizado["ciudad"],"Guayaquil");assert_eq!(actualizado["contactos"][0]["nombre"],"Contacto de prueba");
        api("POST",clientes,&completa,carga,422);
        let proveedores="/api/v1/proveedores";
        let proveedor=api("POST",proveedores,&completa,json!({"tipo_identificacion":"pasaporte","identificacion":identificacion,"nombres":"Ana","apellidos":"Prueba","telefono":"555","provincia":"Guayas"}),201)["data"].clone();
        let id_proveedor=proveedor["id"].as_u64().unwrap();assert_eq!(proveedor["id_persona"],persona);assert_eq!(proveedor["email"],"ana@example.invalid");
        let ficha_proveedor=format!("{proveedores}/{id_proveedor}");api("GET",&ficha_proveedor,&ajeno,Value::Null,404);
        let actualizado=api("PUT",&ficha_proveedor,&completa,json!({"tipo_identificacion":"pasaporte","identificacion":identificacion,"nombres":"Ana","apellidos":"Prueba","activo":true}),200)["data"].clone();
        assert_eq!(actualizado["telefono"],"555");assert_eq!(actualizado["provincia"],"Guayas");
        assert_eq!(api("GET",proveedores,&lectura,Value::Null,200)["meta"]["total"],1);
        let factura=insertar_id(&mut db,"INSERT INTO com_documentos(id_empresa,id_sucursal,modulo,tipo,numero,id_proveedor,tercero,fecha,subtotal,impuesto,total,datos_factura) VALUES (?,?,'compras','documentos','FACT-PRUEBA',?,'Ana Prueba',?,10000,0,10000,?)",(propia,matriz,id_proveedor,&inicio,r#"{"plazo_dias":0}"#)).unwrap();
        let asiento=insertar_id(&mut db,"INSERT INTO co_asientos(id_empresa,id_periodo,numero,fecha,concepto,total,origen,id_origen) VALUES (?,?,1001,?,'Compra de prueba',10000,'comercial.documento',?)",(propia,periodo,&inicio,factura)).unwrap();
        db.exec_drop("INSERT INTO co_lineas(id_empresa,id_asiento,id_cuenta,debe,haber) VALUES (?,?,?,10000,0),(?,?,?,0,10000)",(propia,asiento,gasto,propia,asiento,pasivo)).unwrap();
        db.exec_drop("INSERT INTO com_lineas(id_empresa,id_documento,descripcion,cantidad,precio,tasa,subtotal,impuesto,total) VALUES (?,?,'Equipo adquirido',1000,1000000,0,10000,0,10000)",(propia,factura)).unwrap();
        let opciones=peticion("GET",&format!("{af}/opciones/compras?q=FACT"),&sesion,"","application/json","application/json",200);
        let compra_opcion=serde_json::from_str::<Value>(&opciones).unwrap()["results"][0].clone();
        assert_eq!(compra_opcion["id"],factura.to_string());assert_eq!(compra_opcion["proveedor"],"Ana Prueba");assert_eq!(compra_opcion["disponible"],10000);
        let alta=format!("codigo=AF-COMPRA&nombre=Equipo+comprado&id_subtipo={subtipo}&id_ubicacion={ubicacion}&id_compra={factura}&fecha_adquisicion={inicio}&costo=100.00&valor_residual=0");
        let respuesta=peticion("POST",af,&sesion,&alta,"application/x-www-form-urlencoded","application/json",201);
        let comprado=serde_json::from_str::<Value>(&respuesta).unwrap()["data"]["id"].as_u64().unwrap();
        let contrapartida=db.exec_first::<u64,_>("SELECT l.id_cuenta FROM co_asientos a JOIN co_lineas l ON l.id_empresa=a.id_empresa AND l.id_asiento=a.id WHERE a.id_empresa=? AND a.id_origen=? AND a.origen='activos.alta' AND l.haber=10000",(propia,comprado)).unwrap();assert_eq!(contrapartida,Some(gasto));
        let opciones=peticion("GET",&format!("{af}/opciones/compras?q=FACT"),&sesion,"","application/json","application/json",200);
        assert_eq!(serde_json::from_str::<Value>(&opciones).unwrap()["results"][0]["disponible"],0);
        peticion("POST",af,&sesion,&alta.replace("AF-COMPRA","AF-EXCESO"),"application/x-www-form-urlencoded","application/json",422);
        let cuenta_pagar=format!("{proveedores}/reportes/cuentas-por-pagar");
        let reporte=api("GET",&cuenta_pagar,&lectura,Value::Null,200);
        assert_eq!(reporte["totales"]["pendiente"],10000);assert_eq!(reporte["resultados"]["data"][0]["id_asiento"],asiento);assert_eq!(reporte["resultados"]["data"][0]["vencimiento"],inicio);
        assert_eq!(api("GET",&format!("{proveedores}/reportes/saldos-por-proveedor"),&lectura,Value::Null,200)["resultados"]["data"][0]["pendiente"],10000);
        assert_eq!(api("GET",&format!("{proveedores}/reportes/antiguedad-de-saldos"),&lectura,Value::Null,200)["resultados"]["data"][0]["pendiente"],10000);
        api("GET",&format!("{proveedores}/reportes/pagos-vencidos"),&lectura,Value::Null,200);
        let pago=format!("{proveedores}/pagos/{factura}");let datos=json!({"id_cuenta":banco,"fecha":hoy,"importe":"35.00","referencia":"PAGO-PRUEBA","clave_operacion":"8d23b4a8-24d0-4e41-a1f2-e86fa757c185"});
        api("POST",&pago,&lectura,datos.clone(),403);
        let recibido=api("POST",&pago,&completa,datos.clone(),201)["data"].clone();let operacion=recibido["id"].as_u64().unwrap();assert_eq!(recibido["importe_centavos"],3500);
        assert_eq!(api("POST",&pago,&completa,datos,200)["data"]["id"],operacion);
        assert_eq!(api("GET",&cuenta_pagar,&lectura,Value::Null,200)["totales"]["pendiente"],6500);
        let comprobantes=api("GET",&format!("{proveedores}/documentos/comprobantes-de-pago"),&lectura,Value::Null,200);
        assert_eq!(comprobantes["resultados"]["data"][0]["importe"],3500);assert_eq!(comprobantes["resultados"]["data"][0]["id_factura_compra"],factura);
        assert_eq!(db.exec_first::<u64,_>("SELECT COUNT(*) FROM co_asientos WHERE id_empresa=? AND origen='tesoreria.operacion' AND id_origen=?",(propia,operacion)).unwrap(),Some(1));
        let producto=insertar_id(&mut db,"INSERT INTO inv_productos(id_empresa,codigo,nombre,unidad,tipo_producto,activo) VALUES (?,'P','Producto de prueba','UN','producto',TRUE)",(propia,)).unwrap();
        let bodega=insertar_id(&mut db,"INSERT INTO inv_bodegas(id_empresa,id_sucursal,codigo,nombre,activo) VALUES (?,?,'B','Bodega de prueba',TRUE)",(propia,matriz)).unwrap();
        let orden=insertar_id(&mut db,"INSERT INTO com_documentos(id_empresa,id_sucursal,modulo,tipo,numero,id_proveedor,tercero,fecha,subtotal,impuesto,total,estado_aprobacion) VALUES (?,?,'compras','ordenes-compra','OC-PRUEBA',?,'Ana Prueba',?,10000,0,10000,'aprobada')",(propia,matriz,id_proveedor,&inicio)).unwrap();
        let linea=insertar_id(&mut db,"INSERT INTO com_lineas(id_empresa,id_documento,id_producto,descripcion,cantidad,precio,tasa,subtotal,impuesto,total) VALUES (?,?,?,'Producto de prueba',1000,1000000,0,10000,0,10000)",(propia,orden,producto)).unwrap();
        let ruta=format!("/api/v1/compras/ordenes-compra/{orden}/recepciones");
        let datos=json!({"id_bodega":bodega,"clave_operacion":"f64c2a34-eca3-4d9b-9bc2-50f0bc0b1f48","lineas":[{"id_linea_orden":linea,"cantidad":"1.000"}]});
        let seguimiento=api("GET",&ruta,&lectura,Value::Null,200)["data"].clone();
        assert_eq!(seguimiento["lineas"][0]["pendiente"],"1.000");assert_eq!(seguimiento["recepciones"]["total"],0);
        api("GET",&ruta,&ajeno,Value::Null,404);
        api("POST",&ruta,&lectura,datos.clone(),403);api("POST",&ruta,&ajeno,datos.clone(),404);
        let recibida=api("POST",&ruta,&completa,datos.clone(),201)["data"].clone();let recepcion=recibida["id"].as_u64().unwrap();assert_eq!(recibida["total"],"100.00");
        assert_eq!(api("POST",&ruta,&completa,datos,200)["data"]["id"],recepcion);
        assert_eq!(db.exec_first::<u64,_>("SELECT cantidad FROM inv_existencias WHERE id_empresa=? AND id_producto=? AND id_bodega=?",(propia,producto,bodega)).unwrap(),Some(1000));
        let seguimiento=api("GET",&ruta,&lectura,Value::Null,200)["data"].clone();
        assert_eq!(seguimiento["lineas"][0]["pendiente"],"0.000");assert_eq!(seguimiento["recepciones"]["data"][0]["base_por_facturar"],"100.00");assert_eq!(seguimiento["recepciones"]["data"][0]["facturable"],true);
        let parcial=insertar_id(&mut db,"INSERT INTO com_documentos(id_empresa,id_sucursal,modulo,tipo,numero,id_proveedor,id_documento_origen,tercero,fecha,subtotal,impuesto,total,datos_factura) VALUES (?,?,'compras','documentos','FACT-PARCIAL',?,?,'Ana Prueba',?,5000,0,5000,?)",(propia,matriz,id_proveedor,orden,&inicio,r#"{"cotejo":{}}"#)).unwrap();
        let partida:u64=db.exec_first("SELECT id FROM com_lineas WHERE id_empresa=? AND id_documento=?",(propia,recepcion)).unwrap().unwrap();
        db.exec_drop("INSERT INTO com_facturas_recepciones(id_empresa,id_factura,id_recepcion) VALUES (?,?,?)",(propia,parcial,recepcion)).unwrap();
        db.exec_drop("INSERT INTO com_aplicaciones_recepcion(id_empresa,id_factura,id_linea_recepcion,cantidad,subtotal,impuesto) VALUES (?,?,?,500,5000,0)",(propia,parcial,partida)).unwrap();
        db.exec_drop("INSERT INTO com_lineas(id_empresa,id_documento,id_producto,id_linea_orden,descripcion,cantidad,precio,tasa,subtotal,impuesto,total) VALUES (?,?,?,?,'Compra cotejada',500,1000000,0,5000,0,5000)",(propia,parcial,producto,linea)).unwrap();
        let consecutivo:u64=db.exec_first("SELECT COALESCE(MAX(numero),0)+1 FROM co_asientos WHERE id_empresa=?",(propia,)).unwrap().unwrap();
        let asiento_parcial=insertar_id(&mut db,"INSERT INTO co_asientos(id_empresa,id_periodo,numero,fecha,concepto,total,origen,id_origen) VALUES (?,?,?,?,'Cotejo de prueba',5000,'comercial.documento',?)",(propia,periodo,consecutivo,&inicio,parcial)).unwrap();
        db.exec_drop("INSERT INTO co_lineas(id_empresa,id_asiento,id_cuenta,debe,haber) VALUES (?,?,?,5000,0),(?,?,?,0,5000)",(propia,asiento_parcial,transitoria,propia,asiento_parcial,pasivo)).unwrap();
        let seguimiento=api("GET",&ruta,&lectura,Value::Null,200)["data"]["recepciones"]["data"][0].clone();
        assert_eq!(seguimiento["base_por_facturar"],"50.00");assert_eq!(seguimiento["lineas"][0]["cantidad_por_facturar"],"0.500");assert_eq!(seguimiento["id_factura"],parcial);
        api("POST",&format!("{ruta}/{recepcion}/anular"),&completa,json!({"motivo":"Factura vigente"}),409);
        let devoluciones=format!("/api/v1/compras/documentos/{parcial}/devoluciones");
        let ver=api("GET",&devoluciones,&lectura,Value::Null,200)["data"].clone();
        assert_eq!(ver["factura"]["id"],parcial);assert_eq!(ver["lineas"][0]["id_linea_recepcion"],partida);assert_eq!(ver["lineas"][0]["cantidad_disponible"],"0.500");assert_eq!(ver["notas"]["total"],0);
        api("GET",&devoluciones,&ajeno,Value::Null,404);
        let devolucion=json!({"numero":"NC-API","motivo":"Devolución parcial","lineas":[{"id_linea_recepcion":partida,"cantidad":"0.250"}]});
        api("POST",&devoluciones,&lectura,devolucion.clone(),403);api("POST",&devoluciones,&ajeno,devolucion.clone(),404);
        let nota=api("POST",&devoluciones,&completa,devolucion.clone(),201)["data"].clone();let nota_id=nota["id"].as_u64().unwrap();assert_eq!(nota["total"],"25.00");
        assert_eq!(api("GET",&devoluciones,&lectura,Value::Null,200)["data"]["notas"]["data"][0]["id"],nota_id);
        assert_eq!(db.exec_first::<u64,_>("SELECT cantidad FROM inv_existencias WHERE id_empresa=? AND id_producto=? AND id_bodega=?",(propia,producto,bodega)).unwrap(),Some(750));
        api("POST",&devoluciones,&completa,devolucion,409);
        let anular_parcial=format!("/api/v1/compras/documentos/{parcial}/anular");
        let motivo=json!({"motivo":"Reversión de prueba"});api("POST",&anular_parcial,&completa,motivo.clone(),409);
        peticion("POST",&format!("/compras/notas-credito/{nota_id}/anular"),&sesion,&motivo.to_string(),"application/json","application/json",200);
        api("POST",&anular_parcial,&completa,motivo.clone(),200);
        api("POST",&format!("{ruta}/{recepcion}/anular"),&completa,json!({"motivo":"Prueba de reversión"}),204);
        assert_eq!(db.exec_first::<u64,_>("SELECT cantidad FROM inv_existencias WHERE id_empresa=? AND id_producto=? AND id_bodega=?",(propia,producto,bodega)).unwrap(),Some(0));
        assert_eq!(db.exec_first::<u64,_>("SELECT COUNT(*) FROM co_asientos WHERE id_empresa=? AND id_origen=? AND origen IN ('comercial.recepcion','comercial.anulacion-recepcion')",(propia,recepcion)).unwrap(),Some(2));
        let seguimiento=api("GET",&ruta,&lectura,Value::Null,200)["data"].clone();
        assert_eq!(seguimiento["lineas"][0]["pendiente"],"1.000");assert_eq!(seguimiento["recepciones"]["data"][0]["base_por_facturar"],"0.00");assert_eq!(seguimiento["recepciones"]["data"][0]["facturable"],false);
        db.exec_drop("UPDATE inv_bodegas SET es_principal=TRUE WHERE id_empresa=? AND id=?",(propia,bodega)).unwrap();
        let compras="/api/v1/compras/documentos";
        let compra=|numero:&str,precio:&str|json!({"numero":numero,"fecha":hoy,"id_tercero":id_proveedor,"lineas":[{"id_producto":producto,"cantidad":"2.000","precio":precio,"tasa":"0"}]});
        api("POST",compras,&lectura,compra("COMPRA-API-1","10"),403);
        let primera=api("POST",compras,&completa,compra("COMPRA-API-1","10"),201)["data"].clone();let primera_id=primera["id"].as_u64().unwrap();assert_eq!(primera["total"],"20.00");
        api("POST",compras,&completa,compra("COMPRA-API-1","10"),409);
        let segunda=api("POST",compras,&completa,compra("COMPRA-API-2","30"),201)["data"]["id"].as_u64().unwrap();
        let anular_primera=format!("{compras}/{primera_id}/anular");api("POST",&anular_primera,&ajeno,motivo.clone(),404);api("POST",&anular_primera,&lectura,motivo.clone(),403);
        assert_eq!(api("POST",&anular_primera,&completa,motivo.clone(),200)["data"]["id"],primera_id);
        api("POST",&anular_primera,&completa,motivo.clone(),409);
        assert_eq!(db.exec_first::<(u64,u64),_>("SELECT cantidad,costo_promedio FROM inv_existencias WHERE id_empresa=? AND id_producto=? AND id_bodega=?",(propia,producto,bodega)).unwrap(),Some((2000,200000)));
        assert_eq!(db.exec_first::<(u64,u64),_>("SELECT SUM(l.debe),SUM(l.haber) FROM co_asientos a JOIN co_lineas l ON l.id_empresa=a.id_empresa AND l.id_asiento=a.id WHERE a.id_empresa=? AND a.origen='comercial.ajuste-anulacion' AND a.id_origen=?",(propia,primera_id)).unwrap(),Some((2000,2000)));
        api("POST",&format!("{compras}/{segunda}/anular"),&completa,motivo.clone(),200);
        assert_eq!(db.exec_first::<u64,_>("SELECT cantidad FROM inv_existencias WHERE id_empresa=? AND id_producto=? AND id_bodega=?",(propia,producto,bodega)).unwrap(),Some(0));
        let crear_venta=|db:&mut Conexion,numero:&str|{
            let factura=insertar_id(db,"INSERT INTO com_documentos(id_empresa,id_sucursal,modulo,tipo,numero,id_cliente,tercero,fecha,subtotal,impuesto,total) VALUES (?,?,'ventas','documentos',?,?,'Ana Prueba',?,5000,0,5000)",(propia,matriz,numero,id_cliente,&inicio)).unwrap();
            let consecutivo:u64=db.exec_first("SELECT COALESCE(MAX(numero),0)+1 FROM co_asientos WHERE id_empresa=?",(propia,)).unwrap().unwrap();
            let asiento=insertar_id(db,"INSERT INTO co_asientos(id_empresa,id_periodo,numero,fecha,concepto,total,origen,id_origen) VALUES (?,?,?,?,'Venta de prueba',5000,'comercial.documento',?)",(propia,periodo,consecutivo,&inicio,factura)).unwrap();
            db.exec_drop("INSERT INTO co_lineas(id_empresa,id_asiento,id_cuenta,debe,haber) VALUES (?,?,?,5000,0),(?,?,?,0,5000)",(propia,asiento,clientes_cuenta,propia,asiento,ingresos)).unwrap();factura
        };
        let venta=crear_venta(&mut db,"VENTA-API-COBRO");
        let cobro=format!("/api/v1/ventas/documentos/{venta}/cobro");let datos=json!({"id_cuenta":banco,"fecha":hoy,"importe":"10.00","referencia":"COBRO-API","clave_operacion":"9a323656-a598-4b0c-a897-b00af7c18686"});
        api("POST",&cobro,&lectura,datos.clone(),403);api("POST",&cobro,&ajeno,datos.clone(),404);api("POST",&cobro,&completa,datos.clone(),200);api("POST",&cobro,&completa,datos,200);
        assert_eq!(db.exec_first::<u64,_>("SELECT COUNT(*) FROM cb_operaciones WHERE id_empresa=? AND id_factura_venta=?",(propia,venta)).unwrap(),Some(1));
        assert_eq!(db.exec_first::<u64,_>("SELECT COUNT(*) FROM co_asientos a JOIN cb_operaciones o ON o.id_empresa=a.id_empresa AND o.id=a.id_origen WHERE a.id_empresa=? AND a.origen='tesoreria.operacion' AND o.id_factura_venta=?",(propia,venta)).unwrap(),Some(1));
        api("POST",&format!("/api/v1/ventas/documentos/{venta}/anular"),&completa,motivo.clone(),409);
        let venta_sin_cobro=crear_venta(&mut db,"VENTA-API-ANULAR");let anular=format!("/api/v1/ventas/documentos/{venta_sin_cobro}/anular");
        api("POST",&anular,&ajeno,motivo.clone(),404);api("POST",&anular,&completa,motivo,200);
        assert_eq!(db.exec_first::<u64,_>("SELECT COUNT(*) FROM co_asientos WHERE id_empresa=? AND id_origen=? AND origen='comercial.anulacion'",(propia,venta_sin_cobro)).unwrap(),Some(1));
        let cotizaciones="/ventas/cotizaciones";
        assert!(peticion("GET",cotizaciones,&sesion,"","application/json","text/html",200).contains("Nueva cotización"));
        let vista=peticion("GET",&format!("{cotizaciones}/crear"),&sesion,"","application/json","text/html",200);
        assert!(vista.contains("factura-distribucion")&&vista.contains("/comercial/terceros/cotizacion")&&vista.contains("data-tercero-vincular=\"cliente\"")&&vista.contains("/ventas/cotizaciones/opciones/productos"));
        let opciones_compartidas=peticion("GET","/comercial/terceros/cotizacion?q=Ana",&sesion,"","application/json","application/json",200);
        assert!(opciones_compartidas.contains("Ana Prueba"));
        let opciones=peticion("GET",&format!("{cotizaciones}/opciones/terceros?q=Ana"),&sesion,"","application/json","application/json",200);
        assert!(opciones.contains("Ana Prueba"));
        let carga=|numero:&str|json!({"numero":numero,"fecha":hoy,"id_tercero":id_cliente,"lineas":[{"id_producto":producto,"cantidad":"2.000","precio":"15.00","tasa":"15.00"}]});
        let ruta_api="/api/v1/ventas/cotizaciones";
        api("POST",ruta_api,&lectura,carga("COT-API"),403);
        let cotizacion=api("POST",ruta_api,&ventas_token,carga("COT-API"),201)["data"].clone();let cotizacion_id=cotizacion["id"].as_u64().unwrap();assert_eq!(cotizacion["total"],"34.50");
        api("POST",ruta_api,&ventas_token,carga("COT-API"),409);
        assert_eq!(db.exec_first::<u64,_>("SELECT COUNT(*) FROM co_asientos WHERE id_empresa=? AND id_origen=? AND origen='comercial.documento'",(propia,cotizacion_id)).unwrap(),Some(0));
        assert_eq!(db.exec_first::<u64,_>("SELECT cantidad FROM inv_existencias WHERE id_empresa=? AND id_producto=? AND id_bodega=?",(propia,producto,bodega)).unwrap(),Some(0));
        let cancelar=format!("{ruta_api}/{cotizacion_id}/anular");let motivo=json!({"motivo":"El cliente desistió"});
        api("POST",&cancelar,&ajeno,motivo.clone(),404);api("POST",&cancelar,&ventas_token,motivo.clone(),200);api("POST",&cancelar,&ventas_token,motivo.clone(),409);
        let web=peticion("POST",cotizaciones,&sesion,&carga("COT-WEB").to_string(),"application/json","application/json",201);
        let id=serde_json::from_str::<Value>(&web).unwrap()["data"]["id"].as_u64().unwrap();
        assert!(peticion("GET",&format!("{cotizaciones}/{id}"),&sesion,"","application/json","text/html",200).contains("Anular cotización"));
        let cancelar=format!("{cotizaciones}/{id}/anular");assert!(peticion("GET",&cancelar,&sesion,"","application/json","text/html",200).contains("Confirmar anulación"));
        peticion("POST",&cancelar,&sesion,&motivo.to_string(),"application/json","application/json",200);
        assert_eq!(db.exec_first::<bool,_>("SELECT anulado_at IS NOT NULL FROM com_documentos WHERE id_empresa=? AND id=?",(propia,id)).unwrap(),Some(true));
        api("DELETE",&ficha_proveedor,&lectura,Value::Null,403);api("DELETE",&ficha_proveedor,&completa,Value::Null,204);
        api("GET",&ficha_proveedor,&lectura,Value::Null,404);
        assert_eq!(api("GET",&ficha_cliente,&completa,Value::Null,200)["data"]["id_persona"],persona);
        let buscar_cli="/ventas/documentos/clientes/buscar";
        let buscar_pro="/compras/documentos/proveedores/buscar";
        let api_buscar="/api/v1/ventas/documentos/clientes/buscar";
        let api_vincular="/api/v1/ventas/documentos/clientes/vincular";
        let formulario_venta=peticion("GET","/ventas/documentos/crear",&sesion,"","application/json","text/html",200);
        assert!(formulario_venta.contains(buscar_cli)&&formulario_venta.contains("data-venta-abrir-cliente"));
        let formulario_compra=peticion("GET","/compras/documentos/crear",&sesion,"","application/json","text/html",200);
        assert!(formulario_compra.contains(buscar_pro)&&formulario_compra.contains("data-compra-crear-proveedor"));
        let web = |metodo:&str, ruta:&str, sesion:&str, datos:Value, codigo:u16| {
            let cuerpo=if datos.is_null(){String::new()}else{datos.to_string()};
            serde_json::from_str::<Value>(&peticion(metodo,ruta,sesion,&cuerpo,"application/json","application/json",codigo)).unwrap_or(Value::Null)
        };
        assert_eq!(web("GET",&format!("{buscar_cli}?q={identificacion}"),&sesion,Value::Null,200)["results"][0]["id"],id_cliente);
        let identidad=format!("TERCERO{pid}");
        let persona_nueva=insertar_id(&mut db,"INSERT INTO personas(id_tipo_identificacion,identificacion,nombre,apellido,email) VALUES (3,?,'Tercero','Prueba','tercero@example.invalid')",(&identidad,)).unwrap();
        let seleccion=json!({"persona":persona_nueva});
        let opcion=format!("persona:{persona_nueva}");
        assert_eq!(web("GET",&format!("{buscar_cli}?q={identidad}"),&sesion,Value::Null,200)["results"][0]["id"],opcion);
        assert_eq!(web("GET",&format!("{buscar_pro}?q={identidad}"),&sesion,Value::Null,200)["results"][0]["id"],opcion);
        assert_eq!(api("GET",&format!("{api_buscar}?q={identidad}"),&ventas_token,Value::Null,200)["results"],json!([]));
        assert_eq!(api("GET",&format!("{api_buscar}?q={identidad}"),&terceros_token,Value::Null,200)["results"][0]["id"],opcion);
        assert_eq!(api("GET",&format!("{api_buscar}?q=NoExiste{pid}&page=2"),&terceros_token,Value::Null,200)["results"],json!([]));
        api("GET",&format!("{api_buscar}?page=0"),&terceros_token,Value::Null,422);
        assert_eq!(web("GET",&format!("{buscar_cli}?q=NoExiste{pid}"),&sesion,Value::Null,200)["results"][0]["id"],"nuevo");
        assert_eq!(api("GET",&format!("{api_buscar}?q=NoExiste{pid}"),&terceros_token,Value::Null,200)["results"],json!([]));
        assert_eq!(web("GET",&format!("{buscar_pro}?q=%25"),&sesion,Value::Null,200)["results"],json!([]));
        let ruta_cliente="/ventas/documentos/clientes/vincular-persona";
        let nuevo=web("POST",ruta_cliente,&sesion,seleccion.clone(),200)["data"]["id"].as_u64().unwrap();
        assert_eq!(web("POST",ruta_cliente,&sesion,seleccion.clone(),200)["data"]["id"],nuevo);
        let datos_cliente=json!({"tipo_identificacion":"pasaporte","identificacion":identidad,"nombre":"Nombre ignorado"});
        api("POST",api_vincular,&ventas_token,datos_cliente.clone(),403);
        let vinculado=api("POST",api_vincular,&terceros_token,datos_cliente,200)["data"].clone();
        assert_eq!(vinculado["id"],nuevo);assert_eq!(vinculado["nombre"],"Tercero Prueba");
        let cedula = format!("092{pid:07}");
        let ciudad = db.exec_first::<u64,_>("SELECT id FROM ciudades WHERE nombre='Guayaquil' ORDER BY id LIMIT 1",()).unwrap().unwrap();
        let alta=json!({"tipo_identificacion":"cedula","identificacion":cedula,"nombre":"Nueva ficha","email":"nueva@example.invalid",
            "ciudad":"Guayaquil","id_ciudad":ciudad,"direccion":"Av. de prueba 123","telefono":"0987654321"});
        let nuevo_api=api("POST",api_vincular,&terceros_token,alta.clone(),200)["data"].clone();
        assert_eq!(nuevo_api["nombre"],"Nueva ficha");assert_eq!(nuevo_api["ciudad"],"Guayaquil");assert_eq!(api("POST",api_vincular,&terceros_token,alta,200)["data"]["id"],nuevo_api["id"]);
        let contacto_persona = api("POST", "/api/v1/personas/consultar", &personas_token, json!({"identificacion":cedula}), 200);
        assert_eq!(contacto_persona["data"]["ciudad"], "Guayaquil");
        assert_eq!(contacto_persona["data"]["direccion"], "Av. de prueba 123");
        assert_eq!(contacto_persona["data"]["telefono"], "0987654321");
        let ruta_proveedor="/compras/documentos/proveedores/vincular-persona";
        web("POST",ruta_proveedor,&sesion,json!({"persona":persona_nueva,"importacion_compra":"b41fa89b-5e7e-43fa-b0f8-838dd83ab66b"}),422);
        let nuevo_proveedor=web("POST",ruta_proveedor,&sesion,seleccion.clone(),200)["data"]["id"].as_u64().unwrap();
        assert_eq!(web("POST",ruta_proveedor,&sesion,seleccion,200)["data"]["id"],nuevo_proveedor);
        assert_eq!(db.exec_first::<u64,_>("SELECT COUNT(*) FROM erp_proveedores WHERE id_empresa=? AND id_persona=?",(propia,persona_nueva)).unwrap(),Some(1));
        let contacto=format!("/ventas/documentos/cliente/{nuevo}/contacto");
        assert_eq!(web("GET",&contacto,&sesion,Value::Null,200)["email"],"tercero@example.invalid");
        let otra_sesion=format!("Cookie: {cookie_externa}");
        web("GET",&contacto,&otra_sesion,Value::Null,404);
        let campos=json!({"direccion":"Nueva dirección","telefono":"0999999999","email":"actualizado@example.invalid"});
        web("PATCH",&contacto,&otra_sesion,campos.clone(),404);
        web("PATCH",&contacto,&sesion,json!({"direccion":"Falta teléfono","email":null}),422);
        web("PATCH",&contacto,&sesion,json!({"direccion":null,"telefono":null,"email":"incorrecto"}),422);
        web("PATCH",&contacto,&sesion,campos.clone(),200);
        assert_eq!(web("GET",&contacto,&sesion,Value::Null,200),campos);
        assert_eq!(db.exec_first::<u64,_>("SELECT id_usuario_modificacion FROM erp_clientes WHERE id_empresa=? AND id=?",(propia,nuevo)).unwrap(),Some(admin));
        db.exec_drop("UPDATE erp_clientes SET activo=FALSE WHERE id=?",(nuevo,)).unwrap();
        web("GET",&contacto,&sesion,Value::Null,404);
        web("POST",ruta_cliente,&sesion,json!({"persona":persona_nueva}),409);
        db.exec_drop("UPDATE erp_proveedores SET activo=FALSE WHERE id=?",(nuevo_proveedor,)).unwrap();
        let inactivo=web("GET",&format!("{buscar_pro}?q={identidad}"),&sesion,Value::Null,200)["results"][0].clone();
        assert_eq!(inactivo["activo"],false);assert_eq!(inactivo["disabled"],false);
        web("POST",ruta_proveedor,&sesion,json!({"persona":persona_nueva}),409);
    }).await.unwrap();
    servidor.abort();
}

#[tokio::test]
#[ignore = "requiere PostgreSQL local descartable aitrol_pruebas"]
async fn api_activos_inventarios_reconoce_operaciones_en_postgresql() {
    use serde_json::{Value, json};
    use sha2::{Digest, Sha256};
    let perfil = std::env::var_os("AITROL_PRUEBA_PERFIL_POSTGRES").unwrap();
    let valores: HashMap<_, _> = dotenvy::from_path_iter(&perfil).unwrap().map(Result::unwrap).collect();
    assert_eq!(valores["DB_HOST"], "127.0.0.1");
    assert_eq!(valores["DB_DATABASE"], "aitrol_pruebas");
    let base = configurar_base(&valores).unwrap();
    let mut db = Conexion::abrir(base.clone()).unwrap();
    assert_eq!(db.exec_first::<String,_>("SELECT current_database()",()).unwrap().as_deref(),Some("aitrol_pruebas"));
    let pid = std::process::id();
    let empresa = |db: &mut Conexion, n: u32| insertar_id(db,"INSERT INTO erp_empresas(ruc,razon_social,configuracion_inicial_pendiente) VALUES (?,'Paridad API descartable',FALSE)",(format!("3{:012}",u64::from(pid)*10+u64::from(n)),)).unwrap();
    let propia=empresa(&mut db,1);
    let ajena=empresa(&mut db,2);
    let usuario=|db:&mut Conexion,empresa:u64| insertar_id(db,"INSERT INTO users(id_empresa,name,email,password,is_admin,activo) VALUES (?,'Prueba',?,'prueba',TRUE,TRUE)",(empresa,format!("paridad-{empresa}@example.invalid"))).unwrap();
    let administrador=usuario(&mut db,propia);
    let externo=usuario(&mut db,ajena);
    let sucursal=|db:&mut Conexion,empresa,codigo:&str| insertar_id(db,"INSERT INTO erp_sucursales(id_empresa,codigo,nombre) VALUES (?,?,?)",(empresa,codigo,codigo)).unwrap();
    let matriz=sucursal(&mut db,propia,"M");
    let otra=sucursal(&mut db,propia,"S");
    let exterior=sucursal(&mut db,ajena,"E");
    let token=|db:&mut Conexion,empresa,usuario,alcances:Value,nombre:&str|{
        let clave=format!("paridad-api-{pid}-{nombre}");
        let huella=format!("{:x}",Sha256::digest(clave.as_bytes()));
        let id=insertar_id(db,"INSERT INTO personal_access_tokens(id_empresa,tokenable_type,tokenable_id,name,token,abilities) VALUES (?,?,?,?,?,?)",(empresa,r"App\Models\User",usuario,nombre,huella,alcances.to_string())).unwrap();
        format!("{id}|{clave}")
    };
    let escritura=token(&mut db,propia,administrador,json!(["activos-fijos:leer","activos-fijos:escribir","inventarios:leer","inventarios:escribir","caja-bancos:leer","caja-bancos:escribir"]),"escritura");
    let lectura=token(&mut db,propia,administrador,json!(["activos-fijos:leer","inventarios:leer","caja-bancos:leer"]),"lectura");
    let extranjero=token(&mut db,ajena,externo,json!(["activos-fijos:leer","inventarios:leer","caja-bancos:leer"]),"afuera");
    let fiscal=token(&mut db,propia,administrador,json!(["tributario:leer","tributario:escribir"]),"fiscal");
    let fiscal_externo=token(&mut db,ajena,externo,json!(["tributario:leer"]),"fiscal-externo");
    let (hoy,anio)=infraestructura::fecha(&mut db).unwrap();
    let inicio=format!("{anio}-01-01");
    let fin=format!("{anio}-12-31");
    db.exec_drop("INSERT INTO co_periodos (id_empresa,nombre,desde,hasta) VALUES (?,'Prueba',?,?)",(propia,&inicio,&fin)).unwrap();
    let cuenta=|db:&mut Conexion,codigo:&str,clase:&str| insertar_id(db,"INSERT INTO co_cuentas(id_empresa,codigo,nombre,clase,auxiliar,activo) VALUES (?,?,?,?,TRUE,TRUE)",(propia,codigo,codigo,clase)).unwrap();
    let activo=cuenta(&mut db,"140","activo");
    let pasivo=cuenta(&mut db,"210","pasivo");
    let inventario=cuenta(&mut db,"130","activo");
    let gasto=cuenta(&mut db,"510","gasto");
    let acumulada=cuenta(&mut db,"149","activo");
    let banco_contable=cuenta(&mut db,"110","activo");
    db.exec_drop("UPDATE co_cuentas SET efectivo=TRUE WHERE id_empresa=? AND id=?",(propia,banco_contable)).unwrap();
    let reglas=json!({"activo_fijo":activo,"pasivo_activo":pasivo,"inventario":inventario,"ajustes_inventario":gasto,"depreciacion":gasto,"depreciacion_acumulada":acumulada,"baja_activo":gasto,"puente_tesoreria":pasivo});
    db.exec_drop("INSERT INTO co_integraciones (id_empresa,activa,fecha_inicio,reglas,tesoreria) VALUES (?,TRUE,?,?,'{}')",(propia,&inicio,reglas.to_string())).unwrap();
    let producto=insertar_id(&mut db,"INSERT INTO inv_productos(id_empresa,codigo,nombre,unidad,tipo_producto,activo) VALUES (?,'P','Producto de prueba','UN','producto',TRUE)",(propia,)).unwrap();
    let bodega=insertar_id(&mut db,"INSERT INTO inv_bodegas(id_empresa,id_sucursal,codigo,nombre,activo) VALUES (?,?,'B','Bodega de prueba',TRUE)",(propia,matriz)).unwrap();
    drop(db);
    let mut estado=pruebas::estado_prueba();
    estado.base=base.clone();
    estado.archivos_privados=std::path::PathBuf::from(perfil).parent().unwrap().join(format!("archivos-paridad-{pid}"));
    let app=crate::modulos::activos_fijos::rutas().merge(crate::modulos::inventarios::rutas()).merge(crate::modulos::comercial::http::rutas()).merge(crate::modulos::tributario::rutas()).with_state(estado);
    let socket=tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let direccion=socket.local_addr().unwrap();
    let servidor=tokio::spawn(async move { axum::serve(socket,app).await.unwrap() });
    tokio::task::spawn_blocking(move || {
        let mut db=Conexion::abrir(base).unwrap();
        let pedir=|metodo:&str,ruta:&str,token:&str,datos:Value,codigo:u16| {
            let cuerpo=if datos.is_null(){String::new()}else{datos.to_string()};
            let mut tcp=std::net::TcpStream::connect(direccion).unwrap();
            tcp.set_read_timeout(Some(Duration::from_secs(20))).unwrap();
            write!(tcp,"{metodo} {ruta} HTTP/1.1\r\nHost: 127.0.0.1:8083\r\nOrigin: http://127.0.0.1:8083\r\nAuthorization: Bearer {token}\r\nAccept: application/json\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{cuerpo}",cuerpo.len()).unwrap();
            let mut respuesta=String::new();
            tcp.read_to_string(&mut respuesta).unwrap();
            assert!(respuesta.starts_with(&format!("HTTP/1.1 {codigo} ")),"{metodo} {ruta}: {respuesta}");
            let cuerpo=respuesta.split_once("\r\n\r\n").unwrap().1;
            serde_json::from_str::<Value>(cuerpo).unwrap_or_else(|_|json!(cuerpo))
        };
        let af="/api/v1/activos-fijos";
        pedir("GET",&format!("{af}/grupos"),"",Value::Null,401);
        pedir("POST",&format!("{af}/grupos"),&lectura,json!({"codigo":"G","nombre":"Grupo"}),403);
        let catalogo=|seccion:&str,padre:Option<u64>| {
            let creado=pedir("POST",&format!("{af}/{seccion}"),&escritura,json!({"codigo":"P","nombre":"Prueba","id_padre":padre}),201);
            creado["data"]["id"].as_u64().unwrap()
        };
        let grupo=catalogo("grupos",None);
        let tipo=catalogo("tipos",Some(grupo));
        let subtipo=catalogo("subtipos",Some(tipo));
        let ubicacion=catalogo("ubicaciones",None);
        assert_eq!(pedir("GET",&format!("{af}/grupos/{grupo}"),&lectura,Value::Null,200)["data"]["codigo"],"P");
        pedir("GET",&format!("{af}/grupos/{grupo}"),&extranjero,Value::Null,404);
        pedir("GET",&format!("{af}/activos"),&lectura,Value::Null,422);
        let carga=json!({"codigo":"ACT","nombre":"Activo nativo","id_subtipo":subtipo,"id_ubicacion":ubicacion,"fecha_adquisicion":inicio,"vida_util_meses":12,"costo":"1200.00"});
        let ruta=format!("{af}/activos?id_sucursal={matriz}");
        let registro=pedir("POST",&ruta,&escritura,carga.clone(),201);
        let bien=registro["data"]["id"].as_u64().unwrap();
        assert_eq!(registro["data"]["costo"],"1200.00");
        assert!(registro["data"]["id_asiento"].is_u64());
        pedir("GET",&format!("{af}/activos/{bien}?id_sucursal={otra}"),&lectura,Value::Null,404);
        pedir("GET",&format!("{af}/activos/{bien}?id_sucursal={exterior}"),&lectura,Value::Null,422);
        pedir("GET",&format!("{af}/activos/{bien}"),&extranjero,Value::Null,404);
        let reporte=pedir("GET",&format!("{af}/reportes?id_sucursal={matriz}"),&lectura,Value::Null,200);
        assert_eq!(reporte["resumen"]["costo"],"1200.00");
        assert!(pedir("GET",&format!("{af}/reportes/exportar?id_sucursal={matriz}"),&lectura,Value::Null,200).as_str().unwrap().contains("ACT"));
        let inv="/api/v1/inventarios";
        let movimientos=format!("{inv}/movimientos?id_sucursal={matriz}");
        let entrada=json!({"tipo":"entrada","id_producto":producto,"id_bodega":bodega,"cantidad":"10","costo_unitario":"10","motivo":"Ingreso por prueba","clave_operacion":"b0e88c40-0b9b-44a3-9156-41604b5fc72e"});
        pedir("POST",&movimientos,&lectura,entrada.clone(),403);
        let registro=pedir("POST",&movimientos,&escritura,entrada.clone(),201);
        let movimiento=registro["data"]["id"].as_u64().unwrap();
        assert!(registro["data"]["id_asiento"].is_u64());
        assert_eq!(pedir("POST",&movimientos,&escritura,entrada,200)["data"]["id"],movimiento);
        let ajuste=json!({"tipo":"ajuste_salida","id_producto":producto,"id_bodega":bodega,"cantidad":"2","motivo":"Ajuste por prueba"});
        let ajustes=format!("{inv}/ajustes?id_sucursal={matriz}");
        let salida=pedir("POST",&ajustes,&escritura,ajuste.clone(),201);
        assert!(salida["data"]["id_asiento"].is_u64());
        assert_eq!(pedir("GET",&format!("{inv}/existencias?id_sucursal={matriz}"),&lectura,Value::Null,200)["data"][0]["cantidad"],"8.000");
        assert_eq!(pedir("GET",&format!("{inv}/kardex?id_sucursal={matriz}"),&lectura,Value::Null,200)["total"],2);
        assert!(pedir("GET",&format!("{inv}/reportes/exportar?id_sucursal={matriz}"),&lectura,Value::Null,200).as_str().unwrap().contains("Producto de prueba"));
        pedir("GET",&format!("{inv}/movimientos/{movimiento}?id_sucursal={otra}"),&lectura,Value::Null,404);
        pedir("GET",&format!("{inv}/movimientos/{movimiento}"),&extranjero,Value::Null,404);
        let cb="/api/v1/caja-bancos";
        let cuentas=format!("{cb}/cuentas?id_sucursal={matriz}");
        let banco=json!({"codigo":"BANCO","nombre":"Banco de prueba","tipo":"banco","moneda":"USD","banco":"Banco de prueba"});
        pedir("POST",&cuentas,&lectura,banco.clone(),403);
        let cuenta=pedir("POST",&cuentas,&escritura,banco,201)["data"]["id"].as_u64().unwrap();
        db.exec_drop("UPDATE co_integraciones SET tesoreria=? WHERE id_empresa=?",(json!({(cuenta.to_string()):banco_contable}).to_string(),propia)).unwrap();
        pedir("GET",&format!("{cb}/cuentas/{cuenta}?id_sucursal={otra}"),&lectura,Value::Null,404);
        let movimiento_cb=json!({"tipo":"ingreso","id_cuenta":cuenta,"importe":"50","fecha":hoy,"concepto":"Ingreso de prueba","referencia":"INGRESO-PRUEBA","clave_operacion":"8daee198-1750-40b0-aa8f-d501ebd5b611"});
        let movimientos_cb=format!("{cb}/movimientos?id_sucursal={matriz}");
        let ingreso=pedir("POST",&movimientos_cb,&escritura,movimiento_cb.clone(),201);
        let id=ingreso["data"]["id"].as_u64().unwrap();
        assert_eq!(ingreso["data"]["importe"],"50.00");
        assert!(ingreso["data"]["id_asiento"].is_u64());
        assert_eq!(ingreso["data"]["asientos"][0]["variacion"],"50.00");
        assert_eq!(pedir("POST",&movimientos_cb,&escritura,movimiento_cb,200)["data"]["id"],id);
        let extracto=json!({"id_cuenta":cuenta,"nombre":"Extracto de prueba","lineas":[{"fecha":hoy,"referencia":"INGRESO-PRUEBA","descripcion":"Ingreso bancario","importe":"50"}]});
        pedir("POST",&format!("{cb}/extractos?id_sucursal={matriz}"),&escritura,extracto,201);
        let conciliable=pedir("GET",&format!("{cb}/conciliacion?id_sucursal={matriz}"),&lectura,Value::Null,200)["data"][0]["id"].as_u64().unwrap();
        let partida=pedir("GET",&format!("{cb}/conciliacion/{conciliable}/candidatos?id_sucursal={matriz}"),&escritura,Value::Null,200)["data"][0]["id"].as_u64().unwrap();
        let conciliacion=format!("{cb}/conciliacion/{conciliable}");
        let conciliar=pedir("POST",&format!("{conciliacion}/conciliar?id_sucursal={matriz}"),&escritura,json!({"id_asiento":partida}),200);
        assert_eq!(conciliar["data"]["id_asiento"],partida);
        assert_eq!(conciliar["data"]["historial"].as_array().unwrap().len(),1);
        let reversa=format!("{cb}/movimientos/{id}/revertir?id_sucursal={matriz}");
        pedir("POST",&reversa,&escritura,json!({"motivo":"Prueba"}),409);
        pedir("POST",&format!("{conciliacion}/desconciliar?id_sucursal={matriz}"),&escritura,json!({"motivo":"Prueba"}),200);
        let reversado=pedir("POST",&reversa,&escritura,json!({"motivo":"Prueba"}),200);
        assert_eq!(reversado["data"]["asientos"][0]["variacion"],"-50.00");
        let caja=pedir("GET",&format!("{cb}/reportes?id_sucursal={matriz}"),&lectura,Value::Null,200);
        assert_eq!(caja["resumen"][0]["ingresos"],"50.00");assert_eq!(caja["resumen"][0]["egresos"],"50.00");
        assert!(pedir("GET",&format!("{cb}/reportes/exportar?id_sucursal={matriz}"),&lectura,Value::Null,200).as_str().unwrap().contains("Ingreso de prueba"));
        let tr="/api/v1/tributario";
        let formulario=format!("{tr}/formulario-103");
        let borrador=pedir("POST",&formulario,&fiscal,json!({"ejercicio":anio,"mes":1,"base_nomina":"100","retencion_nomina":"10"}),200);
        let papel=borrador["data"]["id"].as_u64().unwrap();
        assert_eq!(borrador["data"]["resumen"]["renta_retenida"],"10.00");
        let detalle=format!("{formulario}/{papel}");
        pedir("GET",&detalle,&fiscal_externo,Value::Null,404);
        pedir("GET",&detalle,&lectura,Value::Null,403);
        assert_eq!(pedir("GET",&format!("{formulario}?ejercicio={anio}"),&fiscal,Value::Null,200)["total"],1);
        assert!(pedir("GET",&format!("{detalle}/exportar"),&fiscal,Value::Null,200).as_str().unwrap().contains("Nómina informada"));
        assert_eq!(pedir("POST",&format!("{detalle}/revisar"),&fiscal,json!({"motivo":"Revisión"}),200)["data"]["estado"],"revisado");
        assert_eq!(pedir("POST",&format!("{detalle}/reabrir"),&fiscal,json!({"motivo":"Corrección"}),200)["data"]["estado"],"borrador");
        pedir("POST",&format!("{detalle}/revisar"),&fiscal,json!({"motivo":"Revisión final"}),200);
        let carga=format!("--paridad\r\nContent-Disposition: form-data; name=\"id_declaracion\"\r\n\r\n{papel}\r\n--paridad\r\nContent-Disposition: form-data; name=\"tipo\"\r\n\r\nacuse\r\n--paridad\r\nContent-Disposition: form-data; name=\"nombre\"\r\n\r\nRespaldo fiscal\r\n--paridad\r\nContent-Disposition: form-data; name=\"archivo\"; filename=\"acuse.csv\"\r\nContent-Type: text/csv\r\n\r\nacuse;prueba\n\r\n--paridad--\r\n");
        let mut tcp=std::net::TcpStream::connect(direccion).unwrap();
        tcp.set_read_timeout(Some(Duration::from_secs(20))).unwrap();
        write!(tcp,"POST {tr}/documentos HTTP/1.1\r\nHost: 127.0.0.1:8083\r\nAuthorization: Bearer {fiscal}\r\nContent-Type: multipart/form-data; boundary=paridad\r\nAccept: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{carga}",carga.len()).unwrap();
        let mut respuesta=String::new();tcp.read_to_string(&mut respuesta).unwrap();
        assert!(respuesta.starts_with("HTTP/1.1 201 "),"{respuesta}");
        let documento=serde_json::from_str::<Value>(respuesta.split_once("\r\n\r\n").unwrap().1).unwrap()["data"]["id"].as_u64().unwrap();
        assert!(pedir("GET",&format!("{tr}/documentos/{documento}/descargar"),&fiscal,Value::Null,200).as_str().unwrap().contains("acuse;prueba"));
        assert_eq!(pedir("POST",&format!("{detalle}/registrar-entrega"),&fiscal,json!({"referencia_externa":"ACUSE-PRUEBA","fecha_externa":hoy}),200)["data"]["estado"],"presentado");
        assert!(pedir("GET",&format!("{tr}/procesos"),&fiscal,Value::Null,200)["total"].as_u64().unwrap()>=5);
        db.exec_drop("UPDATE co_integraciones SET activa=FALSE WHERE id_empresa=?",(propia,)).unwrap();
        pedir("POST",&ajustes,&escritura,ajuste,422);
        assert_eq!(db.exec_first::<u64,_>("SELECT cantidad FROM inv_existencias WHERE id_empresa=? AND id_producto=?",(propia,producto)).unwrap(),Some(8000));
        let (debe,haber):(u64,u64)=db.exec_first("SELECT CAST(SUM(l.debe) AS BIGINT),CAST(SUM(l.haber) AS BIGINT) FROM co_lineas l JOIN co_asientos a ON a.id_empresa=l.id_empresa AND a.id=l.id_asiento WHERE a.id_empresa=?",(propia,)).unwrap().unwrap();
        assert_eq!((debe,haber),(142000,142000));
        assert_eq!(db.exec_first::<u64,_>("SELECT COUNT(*) FROM co_asientos WHERE id_empresa=? AND origen='inventario.movimiento' AND fecha=?",(propia,hoy)).unwrap(),Some(2));
    }).await.unwrap();
    servidor.abort();
}

#[tokio::test]
#[ignore = "requiere la instancia MariaDB descartable aitrol_pruebas_compras en loopback"]
async fn solicitudes_y_presupuestos_completan_el_ciclo_nativo() {
    let url=std::env::var("AITROL_PRUEBA_COMPRAS_MYSQL").unwrap();
    let opciones=mysql::Opts::from_url(&url).unwrap();
    assert_eq!(opciones.get_ip_or_hostname(),"127.0.0.1");
    assert_eq!(opciones.get_db_name(),Some("aitrol_pruebas_compras"));
    let base=Base::Maria(opciones);
    let mut db=Conexion::abrir(base.clone()).unwrap();
    assert_eq!(db.exec_first::<String,_>("SELECT DATABASE()",()).unwrap().as_deref(),Some("aitrol_pruebas_compras"));
    drop(db);
    ciclo_compras_proveedores(base).await;
}

#[tokio::test]
#[ignore = "requiere el perfil PostgreSQL local descartable aitrol_pruebas"]
async fn compras_y_evaluacion_proveedores_en_postgresql() {
    let perfil=std::env::var_os("AITROL_PRUEBA_PERFIL_POSTGRES").unwrap();
    let valores:HashMap<_,_>=dotenvy::from_path_iter(&perfil).unwrap().map(Result::unwrap).collect();
    assert_eq!(valores["DB_HOST"],"127.0.0.1");
    assert_eq!(valores["DB_DATABASE"],"aitrol_pruebas");
    let base=configurar_base(&valores).unwrap();
    let mut db=Conexion::abrir(base.clone()).unwrap();
    assert_eq!(db.exec_first::<String,_>("SELECT current_database()",()).unwrap().as_deref(),Some("aitrol_pruebas"));
    drop(db);
    ciclo_compras_proveedores(base).await;
}

async fn ciclo_compras_proveedores(base: Base) {
    use serde_json::{Value,json};
    use sha2::{Digest,Sha256};
    let mut db=Conexion::abrir(base.clone()).unwrap();
    let pid=std::process::id();
    let empresa=|db:&mut Conexion,n:u32|insertar_id(db,"INSERT INTO erp_empresas(ruc,razon_social,configuracion_inicial_pendiente) VALUES (?,'Compras nativas de prueba',FALSE)",(format!("7{:012}",u64::from(pid)*10+u64::from(n)),)).unwrap();
    let propia=empresa(&mut db,1);let ajena=empresa(&mut db,2);
    let usuario=|db:&mut Conexion,empresa,nombre:&str|insertar_id(db,"INSERT INTO users(id_empresa,name,email,password,is_admin,activo) VALUES (?,?,?,'prueba',TRUE,TRUE)",(empresa,nombre,format!("{nombre}-{empresa}@example.invalid"))).unwrap();
    let creador=usuario(&mut db,propia,"creador");let revisor=usuario(&mut db,propia,"revisor");let externo=usuario(&mut db,ajena,"externo");let comprador=usuario(&mut db,propia,"comprador");let lector_comercial=usuario(&mut db,propia,"lector-comercial");
    let sucursal=|db:&mut Conexion,empresa,codigo:&str|insertar_id(db,"INSERT INTO erp_sucursales(id_empresa,codigo,nombre) VALUES (?,?,?)",(empresa,codigo,codigo)).unwrap();
    let matriz=sucursal(&mut db,propia,"M");let _=sucursal(&mut db,ajena,"A");
    let centro=insertar_id(&mut db,"INSERT INTO co_centros_costos(id_empresa,codigo,nombre,activo) VALUES (?,'COM','Compras',TRUE)",(propia,)).unwrap();
    let producto=insertar_id(&mut db,"INSERT INTO inv_productos(id_empresa,codigo,nombre,unidad,activo,stock_minimo) VALUES (?,'MAT','Material','UN',TRUE,10000)",(propia,)).unwrap();
    let tipo:u64=db.exec_first("SELECT id FROM tipos_identificacion WHERE codigo='ruc' LIMIT 1",()).unwrap().unwrap();
    let ruc=format!("6{:012}",u64::from(pid));
    let persona=insertar_id(&mut db,"INSERT INTO personas(id_tipo_identificacion,identificacion,nombre) VALUES (?,?,'Proveedor de prueba')",(tipo,&ruc)).unwrap();
    let proveedor=insertar_id(&mut db,"INSERT INTO erp_proveedores(id_empresa,id_persona,tipo_identificacion,identificacion,nombre,activo) VALUES (?,?,'ruc',?,'Proveedor de prueba',TRUE)",(propia,persona,&ruc)).unwrap();
    let token=|db:&mut Conexion,empresa,usuario,alcances:Value,nombre:&str|{
        let clave=format!("compras-prueba-{pid}-{nombre}");
        let huella=format!("{:x}",Sha256::digest(clave.as_bytes()));
        let id=insertar_id(db,"INSERT INTO personal_access_tokens(id_empresa,tokenable_type,tokenable_id,name,token,abilities) VALUES (?,?,?,?,?,?)",(empresa,r"App\Models\User",usuario,nombre,huella,alcances.to_string())).unwrap();format!("{id}|{clave}")
    };
    let operador=token(&mut db,propia,creador,json!(["compras:leer","compras:escribir","compras:presupuestar","compras:aprobar","compras:configurar-aprobaciones","inventarios:leer","inventarios:escribir"]),"operador");
    let revision=token(&mut db,propia,revisor,json!(["compras:leer","compras:aprobar"]),"revision");
    let lectura=token(&mut db,propia,creador,json!(["compras:leer"]),"lectura");
    let inventario=token(&mut db,propia,creador,json!(["inventarios:leer"]),"solo-inventarios");
    let ajeno=token(&mut db,ajena,externo,json!(["compras:leer"]),"ajeno");
    let ofertas_token=token(&mut db,propia,comprador,json!(["compras:leer","compras:escribir","compras:presupuestar","ventas:leer"]),"ofertas");
    let documentos_token=token(&mut db,propia,lector_comercial,json!(["compras:leer","ventas:leer"]),"documentos");
    let mut estado=pruebas::estado_prueba();estado.base=base.clone();
    let cookie=emitir_sesion(&estado,&HeaderMap::new(),creador,false).headers()[header::SET_COOKIE].to_str().unwrap().split(';').next().unwrap().to_owned();
    let cookie_ajena=emitir_sesion(&estado,&HeaderMap::new(),externo,false).headers()[header::SET_COOKIE].to_str().unwrap().split(';').next().unwrap().to_owned();
    let app=crate::modulos::comercial::http::rutas().merge(crate::modulos::inventarios::rutas()).with_state(estado);
    let socket=tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();let direccion=socket.local_addr().unwrap();
    let servidor=tokio::spawn(async move{axum::serve(socket,app).await.unwrap()});
    let prueba=tokio::task::spawn_blocking(move|| {
        let mut db=Conexion::abrir(base).unwrap();
        let pedir=|metodo:&str,ruta:&str,token:&str,cuerpo:Value,esperado:u16|{
            let cuerpo=if cuerpo.is_null(){String::new()}else{cuerpo.to_string()};
            let mut tcp=std::net::TcpStream::connect(direccion).unwrap();tcp.set_read_timeout(Some(Duration::from_secs(20))).unwrap();
            write!(tcp,"{metodo} {ruta} HTTP/1.1\r\nHost: 127.0.0.1:8083\r\nOrigin: http://127.0.0.1:8083\r\nAuthorization: Bearer {token}\r\nAccept: application/json\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{cuerpo}",cuerpo.len()).unwrap();
            let mut respuesta=String::new();tcp.read_to_string(&mut respuesta).unwrap();if esperado!=0{assert!(respuesta.starts_with(&format!("HTTP/1.1 {esperado} ")),"{metodo} {ruta}: {respuesta}");}
            serde_json::from_str::<Value>(respuesta.split_once("\r\n\r\n").unwrap().1).unwrap_or(Value::Null)
        };
        let compras="/api/v1/compras";
        let (_,anio)=infraestructura::fecha(&mut db).unwrap();let fecha=format!("{anio}-01-15");
        let web=|ruta:&str,sesion:&str,codigo:u16| {
            let mut tcp=std::net::TcpStream::connect(direccion).unwrap();tcp.set_read_timeout(Some(Duration::from_secs(20))).unwrap();
            write!(tcp,"GET {ruta} HTTP/1.1\r\nHost: 127.0.0.1:8083\r\nCookie: {sesion}\r\nConnection: close\r\n\r\n").unwrap();
            let mut respuesta=String::new();tcp.read_to_string(&mut respuesta).unwrap();assert!(respuesta.starts_with(&format!("HTTP/1.1 {codigo} ")),"{ruta}: {respuesta:.500}");respuesta
        };
        let carga=json!({"id_centro_costo":centro,"anio":anio,"monto":"100.00"});
        pedir("PUT",&format!("{compras}/presupuestos"),&lectura,carga.clone(),403);
        let resultado=pedir("PUT",&format!("{compras}/presupuestos"),&operador,carga.clone(),200);
        assert_eq!(resultado["data"]["disponible"],"100.00");let presupuesto=resultado["data"]["id"].as_u64().unwrap();
        let html=web("/compras/presupuestos",&cookie,200);assert!(html.contains("100.00")&&html.contains("Solicitar compra"));
        let listado=web("/compras/ordenes-compra",&cookie,200);
        for campo in ["data-workspace-link=\"compras.ordenes-compra.create\"","Nueva orden de compra","Creado por","Modificado el","Solicitudes","Presupuestos"] {assert!(listado.contains(campo),"{campo}");}
        assert!(!listado.contains("data-ajax-open=\"Nueva orden de compra\""));
        for ruta in ["/compras/ordenes-compra/crear".to_owned(),format!("/compras/presupuestos/{presupuesto}/solicitar")] {
            let html=web(&ruta,&cookie,200);
            for clase in ["factura-distribucion","factura-resumen","factura-linea","data-orden-total=\"subtotal\"","data-orden-historial"] { assert!(html.contains(clase),"{ruta}: {clase}"); }
            assert_eq!(html.contains("data-orden-presupuesto"),ruta.contains("solicitar"));
        }
        let html=web("/compras/seguimiento",&cookie,200);assert!(html.contains("Seguimiento de abastecimiento")&&html.contains("USD 100.00"));
        let solicitud_html=pedir("POST",&format!("{compras}/solicitudes"),&ofertas_token,json!({"id_presupuesto":presupuesto,"fecha":fecha,"motivo":"Comparador de prueba","lineas":[{"id_producto":producto,"cantidad":"1","precio":"10","tasa":"15"}]}),201)["data"]["solicitud"]["id"].as_u64().unwrap();
        let html=web(&format!("/compras/solicitudes/{solicitud_html}/ofertas"),&cookie,200);assert!(html.contains("Cotizaciones de proveedores")&&html.contains("Registrar oferta")&&html.contains("factura-distribucion"));
        assert!(web(&format!("/compras/solicitudes/{solicitud_html}"),&cookie,200).contains("Comparar ofertas"));
        pedir("POST",&format!("{compras}/solicitudes/{solicitud_html}/cancelar"),&ofertas_token,json!({"motivo":"Cierre de prueba de interfaz"}),200);
        let factura=|db:&mut Conexion,numero:&str,dia:&str,precio:u64,anulada:bool| {
            let id=insertar_id(db,"INSERT INTO com_documentos(id_empresa,id_sucursal,modulo,tipo,numero,tercero,id_proveedor,fecha,subtotal,impuesto,total) VALUES (?,?,'compras','documentos',?,'Proveedor de prueba',?,?,1000,0,1000)",(propia,matriz,numero,proveedor,dia)).unwrap();
            db.exec_drop("INSERT INTO com_lineas(id_empresa,id_documento,id_producto,descripcion,cantidad,precio,tasa,subtotal,impuesto,total) VALUES(?,?,?,'Material',1000,?,0,1000,0,1000)",(propia,id,producto,precio)).unwrap();
            if anulada {db.exec_drop("UPDATE com_documentos SET anulado_at=CURRENT_TIMESTAMP WHERE id=?",(id,)).unwrap();}
        };
        factura(&mut db,"HIST-ANTERIOR",&format!("{anio}-01-01"),100000,false);
        factura(&mut db,"HIST-VIGENTE",&fecha,125000,false);
        factura(&mut db,"HIST-ANULADA",&format!("{anio}-01-16"),500000,true);
        let historial=format!("/compras/ordenes-compra/historial-precios/{producto}");
        let html=web(&historial,&cookie,200);let historial_json:Value=serde_json::from_str(html.split_once("\r\n\r\n").unwrap().1).unwrap();
        assert_eq!(historial_json["data"].as_array().unwrap().len(),1);assert_eq!(historial_json["data"][0]["numero"],"HIST-VIGENTE");assert_eq!(historial_json["data"][0]["precio"],"12.5000");
        web(&historial,&cookie_ajena,404);
        db.exec_drop("UPDATE erp_proveedores SET nombre='Proveedor <prueba>' WHERE id=?",(proveedor,)).unwrap();
        let html=web("/compras/reportes/proveedores?q=Proveedor",&cookie,200);
        assert!(html.contains("Evaluación de proveedores")&&html.contains("Proveedor &lt;prueba&gt;")&&!html.contains("Proveedor <prueba>"));
        assert!(web("/compras/reportes",&cookie,200).contains("/compras/reportes/proveedores"));
        db.exec_drop("UPDATE erp_proveedores SET nombre='Proveedor de prueba' WHERE id=?",(proveedor,)).unwrap();
        let otra=sucursal(&mut db,propia,"N");
        let seguimiento=format!("{compras}/seguimiento?id_sucursal={matriz}&periodo={anio}");
        let resumen=|token:&str|pedir("GET",&seguimiento,token,Value::Null,200)["data"].clone();
        assert_eq!(resumen(&lectura)["presupuesto"]["saldo"],"100.00");
        assert_eq!(pedir("GET",&format!("{compras}/seguimiento?id_sucursal={otra}"),&operador,Value::Null,200)["data"]["presupuesto"]["monto"],"0.00");
        assert_eq!(pedir("GET",&format!("{compras}/seguimiento"),&ajeno,Value::Null,200)["data"]["presupuesto"]["monto"],"0.00");
        let cuenta=insertar_id(&mut db,"INSERT INTO co_cuentas(id_empresa,codigo,nombre,clase,auxiliar,activo) VALUES (?,'120','Inventario prueba','activo',TRUE,TRUE)",(propia,)).unwrap();
        let inv="/api/v1/inventarios";
        pedir("GET",&format!("{inv}/marcas"),&lectura,Value::Null,403);
        let mut plantilla=None;
        for catalogo in ["plantillas-contables","categorias","marcas","unidades","bodegas"] {
            let ruta=format!("{inv}/{catalogo}");let mut cuerpo=json!({"codigo":"PRUEBA","nombre":"Catálogo de prueba","activo":true});
            if catalogo=="plantillas-contables"{cuerpo["cuentas"]=json!({"inventario":cuenta});}
            if catalogo=="categorias"{cuerpo["id_plantilla_contable"]=json!(plantilla);}
            let creado=pedir("POST",&format!("{ruta}?id_sucursal={matriz}"),&operador,cuerpo.clone(),201);
            let id=creado["data"]["id"].as_u64().unwrap();assert_eq!(creado["data"]["id_empresa"],propia);
            if catalogo=="plantillas-contables"{plantilla=Some(id);assert_eq!(creado["data"]["cuentas"]["inventario"],cuenta);}
            let detalle=format!("{ruta}/{id}?id_sucursal={matriz}");
            assert_eq!(pedir("GET",&detalle,&operador,Value::Null,200)["data"]["codigo"],"PRUEBA");
            cuerpo["nombre"]=json!("Catálogo editado");assert_eq!(pedir("PUT",&detalle,&operador,cuerpo,200)["data"]["nombre"],"Catálogo editado");
            assert_eq!(pedir("GET",&format!("{ruta}?id_sucursal={matriz}&q=PRUEBA"),&operador,Value::Null,200)["total"],1);
            if catalogo=="bodegas"{pedir("GET",&format!("{ruta}/{id}?id_sucursal={otra}"),&operador,Value::Null,404);}
        }
        let datos=json!({"id_presupuesto":presupuesto,"fecha":fecha,"motivo":"Reponer material","lineas":[{"id_producto":producto,"cantidad":"6","precio":"10","tasa":"15"}]});
        pedir("POST",&format!("{compras}/solicitudes?id_sucursal={otra}"),&operador,datos.clone(),404);
        let resultado=pedir("POST",&format!("{compras}/solicitudes?id_sucursal={matriz}"),&operador,datos.clone(),201);
        assert_eq!(resultado["data"]["solicitud"]["total"],"69.00");let solicitud=resultado["data"]["solicitud"]["id"].as_u64().unwrap();
        let ruta=format!("{compras}/solicitudes/{solicitud}");
        pedir("GET",&format!("{ruta}?id_sucursal={otra}"),&operador,Value::Null,404);
        pedir("GET",&ruta,&ajeno,Value::Null,404);
        pedir("POST",&format!("{ruta}/decidir?id_sucursal={matriz}"),&operador,json!({"decision":"reservada"}),403);
        let resultado=pedir("POST",&format!("{ruta}/decidir?id_sucursal={matriz}"),&revision,json!({"decision":"reservada"}),200);
        assert_eq!(resultado["data"]["presupuesto"]["reservado"],"69.00");
        let indicadores=resumen(&lectura);assert_eq!(indicadores["presupuesto"]["reservado"],"69.00");assert_eq!(indicadores["presupuesto"]["saldo"],"31.00");assert_eq!(indicadores["solicitudes"]["reservada"]["cantidad"],1);
        let mut menor=carga.clone();menor["monto"]=json!("68.00");pedir("PUT",&format!("{compras}/presupuestos?id_sucursal={matriz}"),&operador,menor,422);
        let segundo=pedir("POST",&format!("{compras}/solicitudes?id_sucursal={matriz}"),&operador,datos.clone(),201)["data"]["solicitud"]["id"].as_u64().unwrap();
        pedir("POST",&format!("{compras}/solicitudes/{segundo}/decidir?id_sucursal={matriz}"),&revision,json!({"decision":"reservada"}),422);
        let orden=json!({"id_tercero":proveedor,"numero":"OC-NATIVA","fecha":fecha});
        let resultado=pedir("POST",&format!("{ruta}/generar-orden?id_sucursal={matriz}"),&operador,orden.clone(),201);
        let id_orden=resultado["data"]["orden"]["id"].as_u64().unwrap();assert_eq!(resultado["data"]["presupuesto"]["comprometido"],"69.00");
        let indicadores=resumen(&lectura);assert_eq!(indicadores["presupuesto"]["comprometido"],"69.00");assert_eq!(indicadores["ordenes"]["no_requerida"]["cantidad"],1);assert_eq!(indicadores["pendientes_acumulados"]["por_recibir"],1);
        let reposicion=format!("/api/v1/inventarios/reportes/reposicion?id_sucursal={matriz}");
        pedir("GET",&reposicion,&lectura,Value::Null,403);
        let sugerencia=pedir("GET",&reposicion,&operador,Value::Null,200);assert_eq!(sugerencia["data"][0]["pendiente_recepcion"],"6.000");assert_eq!(sugerencia["data"][0]["cantidad_sugerida"],"4.000");
        pedir("POST",&format!("{ruta}/generar-orden?id_sucursal={matriz}"),&operador,orden,409);
        pedir("POST",&format!("{compras}/ordenes-compra/{id_orden}/anular?id_sucursal={matriz}"),&operador,json!({"motivo":"Compra cancelada"}),200);
        let resultado=pedir("GET",&format!("{ruta}?id_sucursal={matriz}"),&operador,Value::Null,200);assert_eq!(resultado["data"]["presupuesto"]["disponible"],"100.00");assert_eq!(resultado["data"]["solicitud"]["estado"],"cancelada");
        let indicadores=resumen(&lectura);assert_eq!(indicadores["ordenes"]["anulada"]["cantidad"],1);assert_eq!(indicadores["presupuesto"]["saldo"],"100.00");assert_eq!(indicadores["pendientes_acumulados"]["por_recibir"],0);
        let sugerencia=pedir("GET",&reposicion,&operador,Value::Null,200);assert_eq!(sugerencia["data"][0]["pendiente_recepcion"],"0.000");assert_eq!(sugerencia["data"][0]["cantidad_sugerida"],"10.000");
        pedir("PUT",&format!("{compras}/ordenes-compra/politica-aprobacion"),&operador,json!({"activa":true,"monto_minimo":"0.00"}),200);
        pedir("POST",&format!("{compras}/solicitudes/{segundo}/decidir?id_sucursal={matriz}"),&revision,json!({"decision":"reservada"}),200);
        let id_orden=pedir("POST",&format!("{compras}/solicitudes/{segundo}/generar-orden?id_sucursal={matriz}"),&operador,json!({"id_tercero":proveedor,"numero":"OC-RECHAZADA","fecha":fecha}),201)["data"]["orden"]["id"].as_u64().unwrap();
        pedir("POST",&format!("{compras}/ordenes-compra/{id_orden}/aprobacion?id_sucursal={matriz}"),&revision,json!({"decision":"rechazada","motivo":"Cambio de plan"}),200);
        let resultado=pedir("GET",&format!("{compras}/solicitudes/{segundo}?id_sucursal={matriz}"),&operador,Value::Null,200);assert_eq!(resultado["data"]["presupuesto"]["comprometido"],"0.00");
        pedir("POST",&format!("{compras}/ordenes-compra/{id_orden}/anular?id_sucursal={matriz}"),&operador,json!({"motivo":"Cerrar orden rechazada"}),200);
        assert_eq!(db.exec_first::<u64,_>("SELECT COUNT(*) FROM com_eventos_solicitud_compra WHERE id_empresa=? AND id_solicitud=?",(propia,segundo)).unwrap(),Some(4));
        assert_eq!(db.exec_first::<u64,_>("SELECT COUNT(*) FROM com_documentos WHERE id_empresa=? AND tipo='ordenes-compra'",(propia,)).unwrap(),Some(2));
        assert_eq!(db.exec_first::<u64,_>("SELECT COUNT(*) FROM inv_operaciones WHERE id_empresa=?",(propia,)).unwrap(),Some(0));
        let ids:Vec<_>=(0..2).map(|_|pedir("POST",&format!("{compras}/solicitudes?id_sucursal={matriz}"),&operador,datos.clone(),201)["data"]["solicitud"]["id"].as_u64().unwrap()).collect();
        let revisar=|id|pedir("POST",&format!("{compras}/solicitudes/{id}/decidir?id_sucursal={matriz}"),&revision,json!({"decision":"reservada"}),0);
        let concurrentes=std::thread::scope(|scope| {
            let uno=scope.spawn(||revisar(ids[0]));let dos=scope.spawn(||revisar(ids[1]));[uno.join().unwrap(),dos.join().unwrap()]
        });
        assert_eq!(concurrentes.iter().filter(|r|r["data"]["solicitud"]["estado"]=="reservada").count(),1);
        assert_eq!(concurrentes.iter().filter(|r|r["errors"]["presupuesto"].is_array()).count(),1);
        let reservado:u64=db.exec_first("SELECT COALESCE(SUM(total),0) FROM com_solicitudes_compra WHERE id_empresa=? AND id_presupuesto=? AND estado='reservada'",(propia,presupuesto)).unwrap().unwrap();assert_eq!(reservado,6900);

        // Documentos sintéticos para medir el estado de recepciones de varias órdenes.
        let orden_indicador=|db:&mut Conexion,numero:&str,estado:Option<&str>,producto:Option<u64>|{
            let id=insertar_id(db,"INSERT INTO com_documentos(id_empresa,id_sucursal,modulo,tipo,numero,tercero,id_proveedor,fecha,subtotal,impuesto,total,estado_aprobacion) VALUES (?,?,'compras','ordenes-compra',?,'Nombre histórico',?,?,1000,0,1000,?)",(propia,matriz,numero,proveedor,&fecha,estado)).unwrap();
            let linea=insertar_id(db,"INSERT INTO com_lineas(id_empresa,id_documento,id_producto,descripcion,cantidad,precio,tasa,subtotal,impuesto,total) VALUES(?,?,?,'Partida de prueba',10000,10000,0,1000,0,1000)",(propia,id,producto)).unwrap();
            (id,linea)
        };
        let completa=orden_indicador(&mut db,"EV-COMPLETA",Some("aprobada"),Some(producto));
        let parcial=orden_indicador(&mut db,"EV-PARCIAL",None,Some(producto));
        let sin_recibir=orden_indicador(&mut db,"EV-SIN-RECEPCION",Some("aprobada"),Some(producto));
        orden_indicador(&mut db,"EV-SERVICIO",None,None);
        orden_indicador(&mut db,"EV-PENDIENTE",Some("pendiente"),Some(producto));
        let recepcion=|db:&mut Conexion,numero:&str,orden:(u64,u64),local,dia:&str,cantidad:u64,anulada:bool|{
            let id=insertar_id(db,"INSERT INTO com_documentos(id_empresa,id_sucursal,modulo,tipo,numero,tercero,id_proveedor,id_documento_origen,fecha,subtotal,impuesto,total) VALUES (?,?,'compras','recepciones',?,'Proveedor de prueba',?,?,?,1000,0,1000)",(propia,local,numero,proveedor,orden.0,dia)).unwrap();
            db.exec_drop("INSERT INTO com_lineas(id_empresa,id_documento,id_linea_orden,id_producto,descripcion,cantidad,precio,tasa,subtotal,impuesto,total) VALUES(?,?,?,?,'Material',?,10000,0,1000,0,1000)",(propia,id,orden.1,producto,cantidad)).unwrap();
            if anulada{db.exec_drop("UPDATE com_documentos SET anulado_at=CURRENT_TIMESTAMP WHERE id=?",(id,)).unwrap();}
        };
        recepcion(&mut db,"EV-RC-UNO",completa,matriz,&format!("{anio}-01-17"),4000,false);
        recepcion(&mut db,"EV-RC-DOS",completa,matriz,&format!("{}-01-02",anio+1),6000,false);
        recepcion(&mut db,"EV-RC-PARCIAL",parcial,matriz,&format!("{anio}-01-19"),4000,false);
        recepcion(&mut db,"EV-RC-ANULADA",sin_recibir,matriz,&format!("{anio}-01-16"),10000,true);
        recepcion(&mut db,"EV-RC-OTRA",sin_recibir,otra,&format!("{anio}-01-16"),10000,false);
        let ruc_alterno=format!("8{:012}",u64::from(pid));
        let persona_alterna=insertar_id(&mut db,"INSERT INTO personas(id_tipo_identificacion,identificacion,nombre) VALUES (?,?,'Alternativo')",(tipo,&ruc_alterno)).unwrap();
        let alterno=insertar_id(&mut db,"INSERT INTO erp_proveedores(id_empresa,id_persona,tipo_identificacion,identificacion,nombre,activo) VALUES (?,?,'ruc',?,'Alternativo',TRUE)",(propia,persona_alterna,&ruc_alterno)).unwrap();
        insertar_id(&mut db,"INSERT INTO com_documentos(id_empresa,id_sucursal,modulo,tipo,numero,tercero,id_proveedor,fecha,subtotal,impuesto,total) VALUES (?,?,'compras','documentos','EV-FACTURA','Alternativo',?,?,3000,0,3000)",(propia,matriz,alterno,&fecha)).unwrap();
        let evaluacion=format!("{compras}/reportes/proveedores?id_sucursal={matriz}&periodo={anio}");
        pedir("GET",&evaluacion,&inventario,Value::Null,403);
        pedir("GET",&evaluacion,"invalido",Value::Null,401);
        pedir("GET",&format!("{evaluacion}&page=0"),&lectura,Value::Null,422);
        pedir("GET",&evaluacion,&ajeno,Value::Null,422);
        assert_eq!(pedir("GET",&format!("{compras}/reportes/proveedores?id_sucursal={otra}&periodo={anio}"),&lectura,Value::Null,200)["total"],0);
        assert_eq!(pedir("GET",&format!("{compras}/reportes/proveedores"),&ajeno,Value::Null,200)["total"],0);
        let reporte=pedir("GET",&evaluacion,&lectura,Value::Null,200);
        assert_eq!(reporte["total"],2);assert_eq!(reporte["resumen"]["importe_facturado_bruto"],"50.00");
        assert_eq!(reporte["data"][0]["id_proveedor"],alterno);assert!(reporte["data"][0]["indicadores"]["porcentaje_completas"].is_null());
        assert_eq!(reporte["data"][1]["id_proveedor"],proveedor);
        let medidas=&reporte["data"][1]["indicadores"];
        assert_eq!(medidas["ordenes"],4);assert_eq!(medidas["importe_ordenado"],"40.00");assert_eq!(medidas["facturas"],2);assert_eq!(medidas["importe_facturado_bruto"],"20.00");
        assert_eq!(medidas["ordenes_recepcionables"],3);assert_eq!(medidas["ordenes_sin_recepcion_fisica"],1);assert_eq!(medidas["recepciones_completas"],1);assert_eq!(medidas["recepciones_parciales"],1);assert_eq!(medidas["sin_recepcion"],1);assert_eq!(medidas["porcentaje_completas"],"33.33");assert_eq!(medidas["dias_promedio_primera_recepcion"],"3.0");
        let filtrado=pedir("GET",&format!("{evaluacion}&q={ruc}"),&lectura,Value::Null,200);assert_eq!(filtrado["total"],1);assert_eq!(filtrado["data"][0]["id_proveedor"],proveedor);
        assert_eq!(pedir("GET",&format!("{evaluacion}&page=2"),&lectura,Value::Null,200)["data"],json!([]));

        let resumen=pedir("GET",&format!("{compras}/reportes?id_sucursal={matriz}"),&ofertas_token,Value::Null,200);assert_eq!(resumen["data"]["neto"],"50.00");
        let ventas=pedir("GET",&format!("/api/v1/ventas/reportes?id_sucursal={matriz}"),&ofertas_token,Value::Null,200);assert_eq!(ventas["data"]["neto"],"0.00");
        let pendientes=pedir("GET",&format!("{compras}/reportes/pendientes?id_sucursal={matriz}&estado=por-recibir"),&ofertas_token,Value::Null,200);assert_eq!(pendientes["data"]["totales"]["ordenes"],2);assert_eq!(pendientes["data"]["filas"]["total"],2);
        for (modulo,importe) in [("compras","50.00"),("ventas","0.00")] {
            let mut tcp=std::net::TcpStream::connect(direccion).unwrap();tcp.set_read_timeout(Some(Duration::from_secs(20))).unwrap();
            write!(tcp,"GET /api/v1/{modulo}/reportes/exportar?id_sucursal={matriz} HTTP/1.1\r\nHost: 127.0.0.1:8083\r\nAuthorization: Bearer {ofertas_token}\r\nAccept: text/csv\r\nConnection: close\r\n\r\n").unwrap();let mut respuesta=String::new();tcp.read_to_string(&mut respuesta).unwrap();assert!(respuesta.starts_with("HTTP/1.1 200 ")&&respuesta.contains("text/csv")&&respuesta.contains(&format!("Importe neto;;;;;{importe}")),"{respuesta}");
        }

        let centro_ofertas=insertar_id(&mut db,"INSERT INTO co_centros_costos(id_empresa,codigo,nombre,activo) VALUES (?,'COT','Cotizaciones',TRUE)",(propia,)).unwrap();
        let presupuesto_ofertas=pedir("PUT",&format!("{compras}/presupuestos?id_sucursal={matriz}"),&ofertas_token,json!({"id_centro_costo":centro_ofertas,"anio":anio,"monto":"100.00"}),200)["data"]["id"].as_u64().unwrap();
        let solicitud_ofertas=pedir("POST",&format!("{compras}/solicitudes?id_sucursal={matriz}"),&ofertas_token,json!({"id_presupuesto":presupuesto_ofertas,"fecha":fecha,"motivo":"Compra competitiva","lineas":[{"id_producto":producto,"cantidad":"6","precio":"10","tasa":"15"}]}),201)["data"]["solicitud"]["id"].as_u64().unwrap();
        let url_ofertas=format!("{compras}/solicitudes/{solicitud_ofertas}/ofertas");
        let resultado=pedir("GET",&format!("{url_ofertas}?id_sucursal={matriz}"),&ofertas_token,Value::Null,200);
        let linea=resultado["data"]["partidas"][0]["id"].as_u64().unwrap().to_string();
        let (hoy,_)=infraestructura::fecha(&mut db).unwrap();
        let ruc_tercero=format!("9{:012}",u64::from(pid));
        let persona_tercera=insertar_id(&mut db,"INSERT INTO personas(id_tipo_identificacion,identificacion,nombre) VALUES (?,?,'Tercera oferta')",(tipo,&ruc_tercero)).unwrap();
        let tercero=insertar_id(&mut db,"INSERT INTO erp_proveedores(id_empresa,id_persona,tipo_identificacion,identificacion,nombre,activo) VALUES (?,?,'ruc',?,'Tercera oferta',TRUE)",(propia,persona_tercera,&ruc_tercero)).unwrap();
        let carga_oferta=|proveedor,referencia:&str,precio:&str,plazo|json!({"id_proveedor":proveedor,"referencia":referencia,"fecha":hoy,"vigente_hasta":format!("{anio}-12-31"),"plazo_dias":plazo,"condiciones":"Pago al recibir","precios":{(linea.clone()):precio}});
        let cotizar=|cuerpo:Value,codigo|pedir("POST",&format!("{url_ofertas}?id_sucursal={matriz}"),&ofertas_token,cuerpo,codigo);
        let mut incompleta=carga_oferta(proveedor,"FALTA","20",5);incompleta["precios"]=json!({});cotizar(incompleta,422);
        let alta=cotizar(carga_oferta(proveedor,"C-1","20",5),201)["id_oferta"].as_u64().unwrap();
        cotizar(carga_oferta(proveedor,"C-1","20",5),409);
        cotizar(carga_oferta(alterno,"C-2","11",3),201);
        let baja=cotizar(carga_oferta(tercero,"C-3","9",4),201)["id_oferta"].as_u64().unwrap();
        let comparativo=pedir("GET",&format!("{url_ofertas}?id_sucursal={matriz}"),&ofertas_token,Value::Null,200);assert_eq!(comparativo["data"]["ofertas"].as_array().unwrap().len(),3);assert_eq!(comparativo["data"]["ofertas"][0]["total"],"62.10");
        pedir("GET",&url_ofertas,&ajeno,Value::Null,404);pedir("GET",&format!("{url_ofertas}?id_sucursal={otra}"),&ofertas_token,Value::Null,404);
        let decidir=|id,token:&str,codigo|pedir("POST",&format!("{url_ofertas}/{id}/adjudicar?id_sucursal={matriz}"),token,json!({"motivo":"Comparación de precio y plazo"}),codigo);
        decidir(baja,&ofertas_token,403);decidir(alta,&revision,422);
        pedir("POST",&format!("{compras}/solicitudes/{solicitud_ofertas}/decidir?id_sucursal={matriz}"),&revision,json!({"decision":"reservada"}),409);
        let adjudicada=decidir(baja,&revision,200);assert_eq!(adjudicada["data"]["adjudicacion"]["total_estimado"],"69.00");assert_eq!(adjudicada["data"]["solicitud"]["total"],"62.10");assert_eq!(adjudicada["data"]["solicitud"]["estado"],"reservada");
        decidir(baja,&revision,409);
        let ruta_solicitud=format!("{compras}/solicitudes/{solicitud_ofertas}");
        let detalle=pedir("GET",&format!("{ruta_solicitud}?id_sucursal={matriz}"),&ofertas_token,Value::Null,200);assert_eq!(detalle["data"]["presupuesto"]["reservado"],"62.10");assert_eq!(detalle["data"]["presupuesto"]["disponible"],"37.90");
        pedir("POST",&format!("{ruta_solicitud}/generar-orden?id_sucursal={matriz}"),&ofertas_token,json!({"id_tercero":alterno,"numero":"OC-COTIZADA","fecha":hoy}),422);
        let orden=pedir("POST",&format!("{ruta_solicitud}/generar-orden?id_sucursal={matriz}"),&ofertas_token,json!({"id_tercero":tercero,"numero":"OC-COTIZADA","fecha":hoy}),201);let id_orden=orden["data"]["orden"]["id"].as_u64().unwrap();assert_eq!(orden["data"]["presupuesto"]["comprometido"],"62.10");
        assert_eq!(db.exec_first::<(u64,u64),_>("SELECT id_proveedor,total FROM com_documentos WHERE id_empresa=? AND id=?",(propia,id_orden)).unwrap(),Some((tercero,6210)));
        pedir("POST",&format!("{compras}/ordenes-compra/{id_orden}/anular?id_sucursal={matriz}"),&ofertas_token,json!({"motivo":"Cierre de compra cotizada"}),200);
        assert_eq!(pedir("GET",&format!("{ruta_solicitud}?id_sucursal={matriz}"),&ofertas_token,Value::Null,200)["data"]["presupuesto"]["disponible"],"100.00");

        let alta_directa=pedir("POST",&format!("{compras}/ordenes-compra?id_sucursal={matriz}"),&ofertas_token,json!({"id_tercero":proveedor,"numero":"OC-API-DIRECTA","fecha":hoy,"lineas":[{"id_producto":producto,"cantidad":"2","precio":"10","tasa":"15"}]}),201);
        let directa=alta_directa["data"]["id"].as_u64().unwrap();assert_eq!(alta_directa["data"]["total"],"23.00");assert_eq!(alta_directa["data"]["lineas"][0]["cantidad"],"2.000");
        let lista=pedir("GET",&format!("{compras}/ordenes-compra?id_sucursal={matriz}&q=OC-API-DIRECTA&per_page=1"),&documentos_token,Value::Null,200);assert_eq!(lista["total"],1);assert_eq!(lista["data"][0]["id"],directa);assert_eq!(lista["data"][0]["estado_aprobacion"],"pendiente");assert!(lista["data"][0].get("datos_factura").is_none());
        let detalle=pedir("GET",&format!("{compras}/ordenes-compra/{directa}?id_sucursal={matriz}&periodo={anio}"),&documentos_token,Value::Null,200);assert_eq!(detalle["data"]["lineas"][0]["precio"],"10.0000");assert_eq!(detalle["data"]["lineas"][0]["tasa"],"15.00");
        pedir("GET",&format!("{compras}/ordenes-compra/{directa}?id_sucursal={otra}"),&documentos_token,Value::Null,404);
        pedir("GET",&format!("{compras}/ordenes-compra/{directa}"),&ajeno,Value::Null,404);
        pedir("POST",&format!("{compras}/ordenes-compra/{directa}/anular?id_sucursal={matriz}"),&ofertas_token,json!({"motivo":"Cierre de orden API"}),200);
        let venta=insertar_id(&mut db,"INSERT INTO com_documentos(id_empresa,id_sucursal,modulo,tipo,numero,tercero,fecha,subtotal,impuesto,total,datos_factura) VALUES (?,?,'ventas','documentos','V-API','Cliente prueba',?,2000,300,2300,?)",(propia,matriz,&fecha,json!({"forma_pago":"01","xml_recibido":"privado","emisor":{"nombre":"reservado"}}).to_string())).unwrap();
        db.exec_drop("INSERT INTO com_lineas(id_empresa,id_documento,descripcion,cantidad,precio,tasa,subtotal,impuesto,total) VALUES(?,?,'Servicio',2000,100000,1500,2000,300,2300)",(propia,venta)).unwrap();
        for (modulo,tipos) in [("compras",["documentos","ordenes-compra","notas-credito","notas-debito","retenciones","anulaciones"]),("ventas",["documentos","cotizaciones","notas-credito","notas-debito","retenciones","anulaciones"])] {
            for seccion in tipos {let ruta=format!("/api/v1/{modulo}/{seccion}");let res=pedir("GET",&format!("{ruta}?id_sucursal={matriz}&periodo={anio}&per_page=1"),&documentos_token,Value::Null,200);assert_eq!(res["per_page"],1);if let Some(id)=res["data"][0]["id"].as_u64(){let detalle=pedir("GET",&format!("{ruta}/{id}?id_sucursal={matriz}"),&documentos_token,Value::Null,200);assert_eq!(detalle["data"]["id"],id);assert!(detalle["data"]["lineas"].is_array());}}
        }
        let detalle=pedir("GET",&format!("/api/v1/ventas/documentos/{venta}?id_sucursal={matriz}"),&documentos_token,Value::Null,200);assert_eq!(detalle["data"]["forma_pago"],"01");assert!(detalle["data"].get("emisor").is_none()&&detalle["data"].get("xml_recibido").is_none()&&detalle["data"].get("datos_factura").is_none());
    }).await;
    servidor.abort();prueba.unwrap();
}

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
        .merge(crate::modulos::personas::rutas())
        .merge(crate::modulos::contabilidad::rutas())
        .merge(crate::modulos::proyectos::rutas())
        .merge(crate::modulos::inventarios::rutas())
        .merge(crate::modulos::clinica::http::rutas())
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
                "302"|"303"|"403" if matches!(clave.as_str(),"configuracion.mantenimiento.index"|"configuracion.ubicaciones.index"|"disenador-formularios.index"|"formularios-dinamicos.index"|"contabilidad.consolidaciones.index") => restringidas.push(clave),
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
        let empresa_ajena:u64=db.exec_first("SELECT id_empresa FROM users WHERE id=?",(otro,)).unwrap().unwrap();
        let sucursal_ajena:u64=db.exec_first("SELECT id FROM erp_sucursales WHERE id_empresa=? AND codigo='AJENA'",(empresa_ajena,)).unwrap().unwrap();
        // Una liquidación pertenece al período tributario de la empresa, independientemente de su sucursal.
        for (numero,empresa_doc,sucursal_doc,fecha_doc,base,iva,anulada) in [
            ("TR-LIQ-GASTO",empresa,sucursal,fecha.clone(),1000,150,false),
            ("TR-LIQ-INVENTARIO",empresa,segunda,fecha.clone(),2000,300,false),
            ("TR-LIQ-ANULADA",empresa,sucursal,fecha.clone(),5000,750,true),
            ("TR-LIQ-OTRA-EMPRESA",empresa_ajena,sucursal_ajena,fecha.clone(),10000,1500,false),
            ("TR-LIQ-OTRO-PERIODO",empresa,sucursal,format!("{anio}-02-01"),10000,1500,false),
        ] {
            let id=insertar_id(&mut db,"INSERT INTO com_documentos(id_empresa,id_sucursal,modulo,tipo,numero,tercero,fecha,subtotal,impuesto,total,anulado_at) VALUES(?,?,'compras','liquidaciones',?,'Proveedor sintético',?,?,?,?,CASE WHEN ? THEN CURRENT_TIMESTAMP ELSE NULL END)",
                (empresa_doc,sucursal_doc,numero,&fecha_doc,base,iva,base+iva,anulada)).unwrap();
            let producto_linea=(empresa_doc==empresa && numero=="TR-LIQ-INVENTARIO").then_some(producto);
            db.exec_drop("INSERT INTO com_lineas(id_empresa,id_documento,id_producto,descripcion,cantidad,precio,tasa,subtotal,impuesto,total) VALUES(?,?,?,'Concepto liquidación',1000,?,1500,?,?,?)",
                (empresa_doc,id,producto_linea,base*100,base,iva,base+iva)).unwrap();
        }
        for clave in ["formulario-103","formulario-104","formulario-107","ats"]{
            let url=format!("/tributario/{clave}");
            pedir("GET",&url,&propia,"",200);
            pedir("GET",&format!("{url}/crear"),&propia,"",200);
            enviar(&url,json!({"mes":1,"base_nomina":"600","retencion_nomina":"10"}),200);
            let (id,resumen,detalle):(u64,String,String)=db.exec_first("SELECT id,resumen::text,detalle::text FROM tr_declaraciones WHERE id_empresa=? AND formato=?",(empresa,clave)).unwrap().unwrap();
            let resumen:serde_json::Value=serde_json::from_str(&resumen).unwrap();
            let detalle:serde_json::Value=serde_json::from_str(&detalle).unwrap();
            match clave{
                "formulario-104"=>{
                    assert_eq!(resumen["iva_ventas"],4500);
                    assert_eq!(resumen["iva_compras"],450);
                    assert!(detalle.as_array().unwrap().iter().any(|fila|fila["modulo"]=="compras" && fila["base"]==3000 && fila["impuesto"]==450));
                }
                "ats"=>{
                    assert_eq!(resumen["comprobantes"],5);
                    assert_eq!(resumen["anulados"],1);
                    let liquidaciones=detalle.as_array().unwrap().iter().filter(|fila|fila["tipo"]=="liquidaciones").collect::<Vec<_>>();
                    assert_eq!(liquidaciones.len(),3);
                    assert!(liquidaciones.iter().any(|fila|fila["numero"]=="TR-LIQ-ANULADA" && fila["anulado_at"].is_string()));
                    assert!(!liquidaciones.iter().any(|fila|fila["numero"]=="TR-LIQ-OTRA-EMPRESA" || fila["numero"]=="TR-LIQ-OTRO-PERIODO"));
                }
                _=>assert_eq!(resumen["renta_retenida"],1000),
            }
            let url=format!("{url}/{id}");
            pedir("GET",&url,&propia,"",200);
            pedir("GET",&url,&ajena,"",404);
            let csv=pedir("GET",&format!("{url}/exportar"),&propia,"",200);
            if clave=="formulario-107"{assert!(csv.contains("'=Prueba"));}
            if clave=="ats"{assert!(csv.contains("TR-LIQ-GASTO") && csv.contains("TR-LIQ-INVENTARIO") && csv.contains("TR-LIQ-ANULADA") && !csv.contains("TR-LIQ-OTRA-EMPRESA"));}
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

        // Las liquidaciones registradas, tanto de servicios como de inventario,
        // deben integrarse al importe comercial de la sucursal y del período seleccionado.
        let febrero = format!("{anio}-02-01");
        let anterior = format!("{}-12-01", anio - 1);
        let empresa_ajena: u64 = db.exec_first("SELECT id_empresa FROM users WHERE id=?", (otro,)).unwrap().unwrap();
        let sucursal_ajena: u64 = db.exec_first("SELECT id FROM erp_sucursales WHERE id_empresa=?", (empresa_ajena,)).unwrap().unwrap();
        for (numero, propietario, local, tipo, fecha_doc, total, anulada, aplicada) in [
            ("LIQ-GASTO", empresa, sucursal, "liquidaciones", fecha.as_str(), 150, false, "1"),
            ("LIQ-INVENTARIO", empresa, sucursal, "liquidaciones", febrero.as_str(), 2000, false, "1"),
            ("LIQ-ANULADA", empresa, sucursal, "liquidaciones", fecha.as_str(), 90000, true, "1"),
            ("COMPRA-REGULAR", empresa, sucursal, "documentos", fecha.as_str(), 10000, false, "1"),
            ("COMPRA-NC", empresa, sucursal, "notas-credito", febrero.as_str(), 500, false, "1"),
            ("COMPRA-ND", empresa, sucursal, "notas-debito", febrero.as_str(), 100, false, "1"),
            ("COMPRA-ND-PEND", empresa, sucursal, "notas-debito", febrero.as_str(), 900, false, "0"),
            ("LIQ-OTRA-SUCURSAL", empresa, segunda, "liquidaciones", fecha.as_str(), 800, false, "1"),
            ("LIQ-OTRA-EMPRESA", empresa_ajena, sucursal_ajena, "liquidaciones", fecha.as_str(), 100000, false, "1"),
            ("LIQ-PERIODO-ANTERIOR", empresa, sucursal, "liquidaciones", anterior.as_str(), 700, false, "1"),
        ] {
            let documento = insertar_id(&mut db,"INSERT INTO com_documentos(id_empresa,id_sucursal,modulo,tipo,numero,tercero,fecha,subtotal,impuesto,total,datos_factura)
                VALUES (?,?,'compras',?,?,'Proveedor prueba',?,?,0,?,?)",(propietario,local,tipo,numero,fecha_doc,total,total,json!({"nota_debito_aplicada":aplicada}).to_string())).unwrap();
            if anulada {
                db.exec_drop("UPDATE com_documentos SET anulado_at=CURRENT_TIMESTAMP WHERE id_empresa=? AND id=?", (propietario,documento)).unwrap();
            }
        }
        let datos = cuenta.datos(&mut db, &cab, &format!("{anio}-12-31"), [false;2]).unwrap();
        assert_eq!(datos.indicadores.iter().find(|i| i.id=="compras").unwrap().valores, vec![("USD".into(),24400)]);
        assert_eq!(datos.indicadores.iter().find(|i| i.id=="ventas").unwrap().valores, vec![("USD".into(),11500)]);
        let compras = datos.series.iter().find(|serie| serie["id"]=="compras").unwrap();
        assert_eq!(compras["valores"], json!([113.0,131.0,0.0,0.0,0.0,0.0,0.0,0.0,0.0,0.0,0.0,0.0]));
        let periodo = format!("desde={anio}-01-01&hasta={anio}-12-31");
        let reporte = pedir("GET", &format!("/compras/reportes?{periodo}"), &propia, "", 200);
        assert!(reporte.contains("Liquidaciones de compra") && reporte.contains("244.00"));
        let csv = pedir("GET", &format!("/compras/reportes/exportar?{periodo}"), &propia, "", 200);
        assert!(csv.contains("Liquidaciones de compra;Vigente;4;131.50;16.50;148.00"));
        assert!(csv.contains("Importe neto;;;;;244.00"));
        assert!(fallos.is_empty(),"{fallos:?}");
    }).await.unwrap();
    servidor.abort();
}

#[tokio::test]
#[ignore = "requiere PostgreSQL local descartable aitrol_pruebas y el cliente Inertia compilado"]
async fn listados_inertia_respetan_empresa_permisos_y_escrituras() {
    let perfil = std::env::var_os("AITROL_PRUEBA_PERFIL_POSTGRES").unwrap();
    let valores = leer_perfil(Path::new(&perfil)).unwrap();
    assert_eq!(valores["DB_HOST"], "127.0.0.1");
    assert_eq!(valores["DB_DATABASE"], "aitrol_pruebas");
    let mut estado = pruebas::estado_prueba();
    estado.base = configurar_base(&valores).unwrap();
    let mut db = Conexion::abrir(estado.base.clone()).unwrap();
    let (admin, externo, lector, _) = crate::modulos::rrhh::pruebas::datos(&mut db);
    let (hoy, _) = infraestructura::fecha(&mut db).unwrap();
    let (empresa, sucursal): (u64, u64) = db.exec_first(
        "SELECT u.id_empresa,s.id FROM users u JOIN erp_sucursales s ON s.id_empresa=u.id_empresa WHERE u.id=? AND s.codigo='PRINCIPAL'",
        (admin,),
    ).unwrap().unwrap();
    estado.piloto = configuracion::formularios::Piloto::leer(&estado.raiz_proyecto, &|k| match k {
        "INERTIA_ENABLED" | "INERTIA_RRHH" | "INERTIA_INVENTARIOS" | "INERTIA_COMPRAS"
        | "INERTIA_VENTAS" | "INERTIA_CAJA_BANCOS" => "true".into(),
        "INERTIA_EMPRESAS_IDS" => empresa.to_string(),
        _ => String::new(),
    });
    let cookie = |id| {
        emitir_sesion(&estado, &HeaderMap::new(), id, false).headers()[header::SET_COOKIE]
            .to_str().unwrap().split(';').next().unwrap().to_owned()
    };
    let (propia, ajena, lectura) = (cookie(admin), cookie(externo), cookie(lector));
    let base = estado.base.clone();
    drop(db);
    let app = Router::new()
        .route("/configuraciones/contexto-operativo", post(panel::http::contexto))
        .merge(crate::modulos::rrhh::rutas())
        .merge(crate::modulos::comercial::http::rutas())
        .merge(crate::modulos::inventarios::rutas())
        .with_state(estado);
    let socket = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let direccion = socket.local_addr().unwrap();
    let servidor = tokio::spawn(async move { axum::serve(socket, app).await.unwrap() });
    tokio::task::spawn_blocking(move || {
        let visita = "X-Inertia: true\r\nX-Requested-With: XMLHttpRequest\r\n";
        let fragmento = "X-Aitrol-Fragmento: contenido\r\nX-Requested-With: XMLHttpRequest\r\n";
        let pedir = |ruta: &str, sesion: &str, extra: &str, cuerpo: &str, codigo: u16| {
            let mut tcp = std::net::TcpStream::connect(direccion).unwrap();
            tcp.set_read_timeout(Some(Duration::from_secs(30))).unwrap();
            let metodo = if cuerpo.is_empty() { "GET" } else { "POST" };
            write!(tcp, "{metodo} {ruta} HTTP/1.1\r\nHost: 127.0.0.1:8083\r\nOrigin: http://127.0.0.1:8083\r\nCookie: {sesion}\r\n{extra}Accept: text/html\r\nContent-Type: application/x-www-form-urlencoded\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{cuerpo}", cuerpo.len()).unwrap();
            let mut bytes = Vec::new();
            tcp.read_to_end(&mut bytes).unwrap();
            let respuesta = String::from_utf8(bytes).unwrap();
            assert!(respuesta.starts_with(&format!("HTTP/1.1 {codigo} ")), "{metodo} {ruta} esperado {codigo}: {:.240}", respuesta);
            respuesta
        };
        for sesion in [&propia, &lectura] {
            pedir("/configuraciones/contexto-operativo", sesion, "", &format!("id_sucursal={sucursal}"), 302);
        }
        let ruta = "/rrhh/empleados";
        let nuevo = format!("codigo=EMP-INERTIA&nombre=Prueba+Inertia&ingreso={hoy}&tipo_identificacion=pasaporte&identificacion=INER{}", std::process::id());
        pedir(ruta, &lectura, "", &nuevo, 403);
        pedir(ruta, &propia, "", &nuevo, 303);
        let mut db = Conexion::abrir(base).unwrap();
        let alta: u64 = db.exec_first("SELECT COUNT(*) FROM rh_empleados WHERE id_empresa=? AND codigo='EMP-INERTIA' AND id_persona IS NOT NULL", (empresa,)).unwrap().unwrap();
        assert_eq!(alta, 1);
        let html = pedir(ruta, &propia, "", "", 200);
        assert!(html.contains("Administracion/Listado") && html.contains(r#"data-ajax-open="Nuevo empleado""#));
        let ficha = pedir("/rrhh/empleados/crear", &propia, fragmento, "", 200);
        assert!(ficha.contains("ficha-empleado") && ficha.contains("data-ajax-form"));
        assert!(!ficha.contains("data-workspace-initial"));
        assert!(ficha.to_ascii_lowercase().contains("cache-control: private, no-store"));
        let ficha_directa = pedir("/rrhh/empleados/crear", &propia, "", "", 200);
        assert!(ficha_directa.contains("data-workspace-initial") && ficha_directa.contains("ficha-empleado"));
        let tam_ficha = ficha.split_once("\r\n\r\n").unwrap().1.len();
        let tam_directa = ficha_directa.split_once("\r\n\r\n").unwrap().1.len();
        assert!(tam_ficha < tam_directa);
        println!("HTML de nuevo empleado (bytes): ficha {tam_ficha}, página {tam_directa}");
        pedir("/rrhh/empleados/crear", &lectura, fragmento, "", 403);
        let solo_lectura = pedir(ruta, &lectura, visita, "", 200);
        assert!(solo_lectura.contains("EMP-INERTIA") && !solo_lectura.contains("Nuevo empleado"));
        let otra = pedir(ruta, &ajena, "", "", 200);
        assert!(!otra.contains("EMP-INERTIA") && !otra.contains("Administracion/Listado"));
        pedir(ruta, &ajena, visita, "", 409);
        let visita_obsoleta = format!("{visita}X-Inertia-Version: obsoleta\r\n");
        for listado in [ruta, "/compras/documentos", "/ventas/retenciones", "/caja-bancos/movimientos"] {
            let destino = format!("{listado}?q=prueba");
            let recarga = pedir(&destino, &propia, &visita_obsoleta, "", 409);
            let (cabeceras, cuerpo) = recarga.split_once("\r\n\r\n").unwrap();
            let ubicacion = cabeceras.lines().filter_map(|linea| linea.split_once(':'))
                .find(|(nombre, _)| nombre.eq_ignore_ascii_case("x-inertia-location"))
                .unwrap_or_else(|| panic!("Falta la ubicación de recarga de {listado}: {cabeceras}"))
                .1.trim().parse::<axum::http::Uri>().unwrap();
            assert_eq!(ubicacion.path(), listado);
            let filtros = axum::extract::Query::<HashMap<String, String>>::try_from_uri(&ubicacion).unwrap().0;
            assert_eq!(filtros["q"], "prueba");
            assert!(cuerpo.is_empty());
        }
        for ruta in ["/compras/documentos", "/ventas/retenciones", "/caja-bancos/movimientos", "/inventarios/movimientos"] {
            let respuesta = pedir(ruta, &propia, visita, "", 200);
            assert!(respuesta.to_lowercase().contains("x-inertia: true"), "{ruta}");
            assert!(respuesta.contains("Administracion/"), "{ruta}");
        }
    }).await.unwrap();
    servidor.abort();
}
