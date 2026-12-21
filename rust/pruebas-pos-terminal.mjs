import http from 'node:http';
import {spawn} from 'node:child_process';
import fs from 'node:fs/promises';
import path from 'node:path';
import assert from 'node:assert/strict';

const raiz=process.cwd();
const destino=path.join(raiz,'rust','target','pos-terminal-browser');
const perfil=path.join(destino,'perfil-'+Date.now());
const terminal='/ventas/punto-de-venta/terminal';
const html=await fs.readFile(path.join(destino,'terminal.html')).catch(()=>{
    throw new Error('Ejecuta primero pos_y_notas_credito_recibidas_en_postgresql con AITROL_PRUEBA_TERMINAL_HTML apuntando a rust/target/pos-terminal-browser/terminal.html.');
});
const hoy=new Intl.DateTimeFormat('en-CA',{timeZone:'America/Guayaquil',year:'numeric',month:'2-digit',day:'2-digit'}).format(new Date());
const identidad={contexto:'1:2:3',empresa:'Empresa privada POS',sucursal:'Principal',cajero:'Cajero de prueba',fecha:hoy,periodo:Number(hoy.slice(0,4)),periodo_abierto:true};
const caja={id:4,cuenta:7,nombre:'Caja de prueba',saldo:0};
const bodega={id:5,nombre:'Bodega de prueba'};
const clientes=[{id:6,text:'1234567890 · Cliente privado POS'}];
const productos=[{id:11,codigo:'P001',nombre:'Producto privado POS',codigo_barras:'1234',precio:1250,iva:0,inventariable:true,stock:4000,bodega:5}];
const registradas=new Map();
let posts=0;
let contexto='1:2:3';
let perderRespuesta=false;
let periodoAbierto=true;
let conciliaciones=0;
let cajaCerrada=false;
const json=(res,data,status=200)=>{res.writeHead(status,{'Content-Type':'application/json','Cache-Control':'no-store'});res.end(JSON.stringify(data));};
const servidor=http.createServer(async(req,res)=>{
    const url=new URL(req.url,'http://127.0.0.1');
    if(url.pathname===terminal){res.writeHead(200,{'Content-Type':'text/html; charset=utf-8','Cache-Control':'no-store'});return res.end(html);}
    if(url.pathname===terminal+'/preparar'){
        const datos={identidad:{...identidad,contexto,periodo_abierto:periodoAbierto}};
        return json(res,{data:url.search?{...datos,caja,bodega,clientes,productos,puede_emitir:false}:{...datos,cajas:cajaCerrada?[{id:9,nombre:'Caja receptora',saldo:0}]:[caja],bodegas:[bodega]}});
    }
    if(req.method==='POST'&&url.pathname.startsWith(terminal+'/conciliar')){
        let cuerpo='';for await(const parte of req)cuerpo+=parte;const d=JSON.parse(cuerpo);
        if(contexto!=='1:2:9')return json(res,{message:'Administrador requerido'},403);
        if(url.pathname.endsWith('/revisar')){
            if(registradas.has(d.clave_operacion))return json(res,{data:{registrada:registradas.get(d.clave_operacion)}});
            assert.equal(d.contexto,'1:2:3');assert.equal(Number(d.id_cierre),4);
            return json(res,{data:{caja_original:'Caja de prueba',cierre_original:4,cerrada:true,diferencia:1250,fecha_cobro:hoy,periodo_abierto:true,cajas:[{id:9,nombre:'Caja receptora'}],requiere_revision_fiscal:false}});
        }
        assert.equal(d.venta.contexto,'1:2:3');assert.equal(Number(d.venta.id_cierre),4);assert.equal(Number(d.id_cierre_destino),9);
        assert.equal(d.incluido_arqueo,true);assert.equal(d.efectivo_verificado,true);
        conciliaciones++;
        if(conciliaciones===1)return json(res,{message:'Verificación pendiente de arqueo'},409);
        registradas.set(d.venta.clave_operacion,{id:99,numero:'001-001-000000099',total:'12.50',requiere_revision_fiscal:false});
        return json(res,{data:registradas.get(d.venta.clave_operacion)});
    }
    if(req.method==='POST'&&url.pathname==='/ventas/punto-de-venta'){
        let cuerpo='';for await(const parte of req)cuerpo+=parte;
        const d=JSON.parse(cuerpo);
        assert.equal(d.contexto,'1:2:3');assert.equal(d.fecha_operacion,hoy);assert.equal(d.pagos[0].forma_pago,'01');
        posts++;
        if(!registradas.has(d.clave_operacion))registradas.set(d.clave_operacion,{id:registradas.size+42,numero:`001-001-${String(registradas.size+42).padStart(9,'0')}`,total:'12.50'});
        if(perderRespuesta){perderRespuesta=false;res.writeHead(200,{'Content-Type':'application/json'});res.end('{');return;}
        return json(res,{data:registradas.get(d.clave_operacion)});
    }
    const ext=path.extname(url.pathname);
    if(['.js','.css','.ico'].includes(ext)){
        try{const contenido=await fs.readFile(path.join(raiz,'public',url.pathname.slice(1)));res.writeHead(200,{'Content-Type':ext==='.js'?'text/javascript':ext==='.css'?'text/css':'image/x-icon'});return res.end(contenido);}
        catch{return res.writeHead(404).end();}
    }
    res.writeHead(404).end();
});
await new Promise(r=>servidor.listen(0,'127.0.0.1',r));
const origen='http://127.0.0.1:'+servidor.address().port;
const navegador=process.env.AITROL_NAVEGADOR_EDGE || 'C:/Program Files (x86)/Microsoft/Edge/Application/msedge.exe';
const edge=spawn(navegador,['--headless=new','--remote-debugging-port=0','--user-data-dir='+perfil,'--no-first-run','--disable-gpu','about:blank'],{windowsHide:true,stdio:'ignore'});
const dormir=ms=>new Promise(r=>setTimeout(r,ms));
let ws;
try{
    let archivo;for(let i=0;i<100&&!archivo;i++){try{archivo=await fs.readFile(path.join(perfil,'DevToolsActivePort'),'utf8')}catch{await dormir(200)}}
    assert.ok(archivo);const [puerto]=archivo.split(/\r?\n/);
    const tabs=await(await fetch('http://127.0.0.1:'+puerto+'/json')).json();
    ws=new WebSocket(tabs.find(t=>t.type==='page').webSocketDebuggerUrl);
    await new Promise((r,j)=>{ws.addEventListener('open',r,{once:true});ws.addEventListener('error',j,{once:true});});
    let id=0;const pedidos=new Map();
    ws.addEventListener('message',e=>{const r=JSON.parse(e.data);if(r.id&&pedidos.has(r.id)){pedidos.get(r.id)(r);pedidos.delete(r.id);}});
    const cdp=(method,params={})=>new Promise(r=>{const n=++id;pedidos.set(n,r);ws.send(JSON.stringify({id:n,method,params}));});
    const evaluar=async expression=>{const r=await cdp('Runtime.evaluate',{expression,returnByValue:true,awaitPromise:true});if(r.result?.exceptionDetails)throw Error(JSON.stringify(r.result.exceptionDetails));return r.result?.result?.value;};
    const esperar=async expression=>{for(let i=0;i<150;i++){if(await evaluar(expression))return;await dormir(120);}throw Error('No se cumplió: '+expression+'\n'+await evaluar('document.body.innerText'));};
    const red=async offline=>{await cdp('Network.emulateNetworkConditions',{offline,latency:0,downloadThroughput:offline?0:-1,uploadThroughput:offline?0:-1});};
    const frase='Frase de terminal local 2026';
    const abrir=async(valor=frase)=>{
        await esperar("document.querySelector('[data-terminal-acceso]')?.hidden===false&&document.querySelector('[data-terminal-desbloquear]')?.hidden===false");
        await evaluar(`document.querySelector('#terminal-abrir-frase').value=${JSON.stringify(valor)};document.querySelector('[data-terminal-desbloquear]').requestSubmit();true`);
    };
    const esperarAbierta=()=>esperar("document.querySelector('[data-terminal-operacion]')?.hidden===false&&!!document.querySelector('[data-pos-pago]')");
    const buscar=async stock=>{
        await evaluar("(()=>{const b=document.querySelector('[data-pos-buscar]');b.value='P001';b.dispatchEvent(new Event('input'));return true})()");
        await esperar("!!document.querySelector('[data-pos-resultados] button')");
        assert.match(await evaluar("document.querySelector('[data-pos-resultados] button').textContent"),new RegExp(`Existencia consultada: ${stock}\\.000`));
    };
    const seleccionar=async()=>{
        await evaluar("document.querySelector('[data-pos-resultados] button').click();if(!document.querySelector('[data-pos-consumidor-final]').checked)document.querySelector('[data-pos-consumidor-final]').click();true");
        await esperar("!document.querySelector('[data-pos-cobrar]').disabled");
    };
    const cobrar=async()=>{
        await evaluar("document.querySelector('[data-pos-cobrar]').click();true");
        await esperar("document.querySelector('[data-pos-comprobante]').textContent.includes('guardada localmente')");
    };
    const registros=()=>evaluar(`new Promise((ok,fail)=>{const q=indexedDB.open('aitrol-pos-terminal');q.onsuccess=()=>{const tx=q.result.transaction('registros');const leer=tx.objectStore('registros').getAll();leer.onsuccess=()=>ok(leer.result.map(r=>({clave:r.clave,cifrado:r.contenido instanceof ArrayBuffer,iv:r.iv.length,campos:Object.keys(r),texto:JSON.stringify(r)})));leer.onerror=()=>fail(leer.error)};q.onerror=()=>fail(q.error)})`);
    await cdp('Page.enable');await cdp('Network.enable');
    await cdp('Page.navigate',{url:origen+terminal});
    await esperar("document.querySelector('[data-terminal-preparar]')?.hidden===false");
    await evaluar(`document.querySelector('#terminal-caja').value='4';document.querySelector('#terminal-bodega').value='5';document.querySelector('#terminal-frase').value=${JSON.stringify(frase)};document.querySelector('#terminal-confirmar').value=${JSON.stringify(frase)};document.querySelector('[data-terminal-preparar]').requestSubmit();true`);
    await esperarAbierta();
    await esperar("document.querySelector('[data-pos-estado-conexion]').textContent==='Conectado'");
    await cdp('Emulation.setDeviceMetricsOverride',{width:390,height:844,deviceScaleFactor:1,mobile:true});
    assert.equal(await evaluar('document.documentElement.scrollWidth<=window.innerWidth'),true);
    await cdp('Emulation.clearDeviceMetricsOverride');
    assert.equal(await evaluar("navigator.locks.request('aitrol-pos-terminal',{ifAvailable:true},bloqueo=>!!bloqueo)"),false);
    assert.equal(await evaluar("(async()=>{const nombre=(await caches.keys()).find(n=>n.startsWith('aitrol-pos-terminal-estatico-'));const cache=await caches.open(nombre);return (await cache.keys()).some(r=>r.url.includes('/preparar')||r.url.includes('cajas/'))})()"),false);
    await evaluar("jQuery('[data-pos-cliente]').select2('open');true");
    await esperar("!!document.querySelector('.select2-search__field')");
    await evaluar("(()=>{const b=document.querySelector('.select2-search__field');b.value='Cliente privado';b.dispatchEvent(new Event('input',{bubbles:true}));return true})()");
    await esperar("document.querySelector('.select2-results')?.textContent.includes('Cliente privado POS')");
    await evaluar("jQuery('[data-pos-cliente]').select2('close');true");
    await buscar(4);await seleccionar();await red(true);await cobrar();
    assert.equal(posts,0);
    assert.equal((await registros()).filter(r=>r.clave.startsWith('venta.')).length,1);
    assert.ok((await registros()).every(r=>r.cifrado&&r.iv===12&&!r.texto.includes('Cliente privado')&&!r.texto.includes('Producto privado')&&!r.texto.includes(frase)));
    assert.equal(await evaluar("Object.keys(localStorage).filter(k=>k.includes('.venta.')).length"),0);
    await evaluar("window.print=()=>{window.constanciaPrueba=document.querySelector('.terminal-ticket').textContent};document.querySelector('[data-pos-comprobante] button').click();true");
    assert.match(await evaluar('window.constanciaPrueba'),/Constancia provisional de cobro.*Pendiente de registro/);
    await evaluar("window.dispatchEvent(new Event('afterprint'));document.querySelector('[data-terminal-bloquear]').click();true");
    await abrir('Frase errada para terminal');
    await esperar("document.querySelector('[data-terminal-error]').textContent.includes('Frase incorrecta')");
    await abrir();await esperarAbierta();
    assert.equal(await evaluar("document.querySelector('[data-pos-numero-pendientes]').textContent"),'1 venta(s) pendientes');
    await buscar(3);
    await red(false);
    await esperar("document.querySelector('[data-pos-comprobante]').textContent.includes('confirmadas en el servidor')");
    assert.equal(posts,1);assert.equal(registradas.size,1);
    assert.equal((await registros()).filter(r=>r.clave.startsWith('venta.')).length,0);
    await evaluar("document.querySelector('[data-terminal-bloquear]').click();true");
    await abrir();await esperarAbierta();await buscar(3);await seleccionar();
    await red(true);await cobrar();
    assert.equal(posts,1);
    contexto='9:9:9';await red(false);
    await esperar("document.querySelector('[data-terminal-vigencia]').textContent.includes('originales')");
    assert.equal(posts,1);assert.equal((await registros()).filter(r=>r.clave.startsWith('venta.')).length,1);
    await red(true);await evaluar("document.querySelector('[data-terminal-bloquear]').click();true");
    await abrir();await esperarAbierta();await buscar(2);
    assert.match(await evaluar("document.querySelector('[data-terminal-vigencia]').textContent"),/originales/);
    await evaluar("document.querySelector('[data-pos-resultados] button').click();document.querySelector('[data-pos-consumidor-final]').click();true");
    assert.equal(await evaluar("document.querySelector('[data-pos-cobrar]').disabled"),true);
    await evaluar("document.querySelector('[aria-label^=Retirar]').click();true");
    contexto='1:2:3';await red(false);
    await esperar("document.querySelector('[data-pos-comprobante]').textContent.includes('confirmadas en el servidor')");
    assert.equal(posts,2);assert.equal(registradas.size,2);
    await buscar(2);await seleccionar();await red(true);
    await evaluar("window.guardarOriginal=AitrolTerminalAlmacen.prototype.guardar;AitrolTerminalAlmacen.prototype.guardar=async()=>false;document.querySelector('[data-pos-cobrar]').click();true");
    await esperar("document.querySelector('[data-pos-error]').textContent.includes('No se pudo guardar la venta cifrada')");
    assert.equal((await registros()).filter(r=>r.clave.startsWith('venta.')).length,0);
    assert.match(await evaluar("document.querySelector('[data-pos-carrito]').textContent"),/Producto privado POS/);
    await evaluar("AitrolTerminalAlmacen.prototype.guardar=window.guardarOriginal;true");
    await red(false);await esperar("!document.querySelector('[data-pos-cobrar]').disabled");
    perderRespuesta=true;
    await cobrar();
    assert.equal(registradas.size,3);assert.equal(posts,3);
    await evaluar("document.querySelector('[data-pos-sincronizar]').click();true");
    await esperar("document.querySelector('[data-pos-comprobante]').textContent.includes('confirmadas en el servidor')");
    assert.equal(registradas.size,3);assert.equal(posts,4);
    assert.equal((await registros()).filter(r=>r.clave.startsWith('venta.')).length,0);
    periodoAbierto=false;
    await red(true);await red(false);
    await esperar("document.querySelector('[data-terminal-vigencia]').textContent.includes('período contable del turno está cerrado')");
    assert.equal(await evaluar("document.querySelector('[data-pos-cobrar]').disabled"),true);
    periodoAbierto=true;await red(true);await red(false);
    await esperar("document.querySelector('[data-terminal-vigencia]').textContent.includes('cifrados')");
    await buscar(1);await seleccionar();await red(true);await cobrar();
    cajaCerrada=true;contexto='1:2:9';await red(false);
    await esperar("document.querySelector('[data-terminal-vigencia]').textContent.includes('originales')");
    const abrirConciliar=async()=>{
        await evaluar("Array.from(document.querySelectorAll('[data-pos-pendientes] button')).find(b=>b.textContent==='Conciliar').click();true");
        await esperar("document.querySelector('[data-pos-dialogo-conciliar]')?.open===true");
    };
    await abrirConciliar();
    await cdp('Emulation.setDeviceMetricsOverride',{width:390,height:844,deviceScaleFactor:1,mobile:true});
    assert.equal(await evaluar("document.querySelector('[data-pos-dialogo-conciliar]').getBoundingClientRect().width<=window.innerWidth"),true);
    await evaluar("document.querySelector('[data-pos-cancelar-conciliar]').click();true");
    await esperar("document.querySelector('[data-pos-dialogo-conciliar]').open===false");
    assert.equal((await registros()).filter(r=>r.clave.startsWith('venta.')).length,1);
    await abrirConciliar();
    await evaluar("(()=>{const f=document.querySelector('[data-pos-formulario-conciliar]');jQuery(f.elements.id_cierre_destino).val('9').trigger('change');f.elements.incluido_arqueo.value='si';f.elements.motivo.value='Efectivo entregado y verificado en el arqueo';f.elements.efectivo_verificado.checked=true;f.requestSubmit();return true})()");
    await esperar("document.querySelector('[data-pos-error-conciliar]').textContent.includes('Verificación pendiente')");
    assert.equal((await registros()).filter(r=>r.clave.startsWith('venta.')).length,1);
    await evaluar("document.querySelector('[data-pos-formulario-conciliar]').requestSubmit();true");
    await esperar("document.querySelector('[data-pos-comprobante]').textContent.includes('000000099')");
    assert.equal(conciliaciones,2);assert.equal(posts,4);assert.equal(registradas.size,4);
    assert.equal((await registros()).filter(r=>r.clave.startsWith('venta.')).length,0);
    console.log('Terminal POS en Edge: catálogo cifrado, Select2 local, vista móvil, recuperación y sincronización sin conexión, bloqueos de contexto y período, almacenamiento, respuesta incompleta y conciliación supervisada con cancelación y reintento aprobados.');
}finally{ws?.close();edge.kill();servidor.close();}
