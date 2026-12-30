// Ejecutar con node rust/pruebas-faustito.mjs. No conecta al ERP ni usa una sesión real.
import assert from 'node:assert/strict';
import {spawn} from 'node:child_process';
import {createServer} from 'node:http';
import {mkdtemp, readFile} from 'node:fs/promises';
import {join} from 'node:path';
import {tmpdir} from 'node:os';

const vicky = (await readFile(new URL('./src/modulos/vicky.html', import.meta.url), 'utf8'))
    .replace('__PRESENTACION__', 'Te ayudo a encontrar los pasos para preparar tu empresa.')
    .replace('__ATAJOS__', '<button data-vicky-question="Cómo configuro mi empresa">Cómo configuro mi empresa</button>');
const page = `<!doctype html><meta charset="utf-8"><html lang="es">
<link rel="stylesheet" href="/faustito.css"><link rel="stylesheet" href="/vicky.css">
<style>body{font-family:system-ui;background:#edf3fa;color:#132d46}button{cursor:pointer}</style>
<main data-workspace data-workspace-session="prueba:1"><div data-workspace-content>
<div data-workspace-initial>
<details data-faustito-pendientes><summary>Revisar configuración</summary><ul>
<li data-faustito-tema="sucursales"><strong>Falta tu primera sucursal</strong><p>Indica código y nombre.</p><a href="/sucursal">Abrir sucursales</a></li>
<li data-faustito-tema="periodos"><strong>El período de hoy está cerrado</strong><p>Consulta con contabilidad.</p></li>
<li data-faustito-tema="iva"><strong>Falta el IVA</strong><p>Pide ayuda al administrador.</p></li>
</ul><a data-faustito-actualizar href="/">Actualizar revisión</a></details>
<div data-faustito-config="inicial">
<a data-faustito-paso="periodos" data-listo="false"><strong>Período</strong></a>
<a data-faustito-paso="bodegas" data-listo="true"><strong>Bodegas</strong></a>
</div></div>
<div hidden id="tab"><iframe data-workspace-frame srcdoc='<div data-workspace-initial>
<section data-faustito-guia="iva-ausente"><h3 data-faustito-titulo>Revisemos el IVA de tu empresa</h3>
<p data-faustito-explicacion>Falta una tarifa.</p>
<ol data-faustito-pasos><li>Comprueba la vigencia.</li></ol></section>
<details data-faustito-pendientes><summary>Revisar configuración</summary><ul>
<li data-faustito-tema="iva"><strong>Falta el IVA</strong><p>Ya tienes ayuda para el IVA.</p></li>
<li data-faustito-tema="periodos"><strong>Falta un período contable</strong><p>Crea un período abierto.</p><a href="/periodos">Configurar período</a></li>
<li data-faustito-tema="sucursales"><strong>Falta tu primera sucursal</strong><p>Registra tu matriz.</p></li>
</ul></details>
<form><button data-faustito-siguiente>Volver a validar</button></form></div>'></iframe></div>
</div></main>
${vicky}<script src="/faustito.js"></script><script src="/vicky.js"></script><script>
const get = (s) => document.querySelector(s);
const wait = () => new Promise(resolve => setTimeout(resolve, 500));
const check = (test, message) => { if (!test) throw Error(message); };
window.addEventListener('load', async () => {
    let error = '';
    try {
        await wait();
        const bubble = get('.faustito-suggestion');
        const guide = get('.faustito-context');
        const dialog = get('#faustito-help');
        check(!bubble.hidden && bubble.textContent.includes('3 puntos'), 'Revisión inicial');
        get('.faustito-read').click();
        check(dialog.open && guide.querySelectorAll('li').length === 3, 'Sin duplicados ni tareas completas');
        check(guide.querySelectorAll('li button').length === 1, 'Solo enlaces autorizados');
        const settings = get('.faustito-settings');
        settings.open = true;
        settings.querySelector('input[type=text]').value = 'Ana <b>';
        settings.querySelector('form').requestSubmit();
        check(!get('.faustito-welcome b') && get('.faustito-welcome').textContent.includes('Ana <b>'), 'Nombre como texto');
        dialog.close();
        get('[data-workspace-initial]').hidden = true;
        get('#tab').hidden = false;
        await wait();
        check(!bubble.hidden && bubble.textContent.includes('IVA de tu empresa'), 'Lectura de la pestaña activa');
        const doc = get('iframe').contentDocument;
        let submits = 0;
        doc.addEventListener('submit', e => { e.preventDefault(); submits++; });
        get('.faustito-read').click();
        check(guide.textContent.includes('Falta un período contable') && guide.textContent.includes('Falta tu primera sucursal') &&
            !guide.textContent.includes('Ya tienes ayuda para el IVA.'), 'La importación indica otros puntos sin repetir el IVA');
        check([...guide.querySelectorAll('li button')].map(b => b.textContent).join() === 'Configurar período', 'Permisos del módulo activo');
        get('.faustito-actions button').click();
        await wait();
        check(doc.activeElement.matches('[data-faustito-siguiente]') && submits === 0, 'Guiar sin enviar');
        doc.querySelector('div').insertAdjacentHTML('afterbegin', '<div role="alert">Configura la cuenta contable de esta operación. Dato privado.</div>');
        await wait();
        check(!bubble.hidden && bubble.textContent.includes('contable') && !bubble.textContent.includes('privado'), 'Ayuda ante un aviso nuevo');
        get('.faustito-dismiss').click();
        doc.querySelector('[role=alert]').textContent += ' ';
        await wait();
        check(bubble.hidden, 'Cierre sin repeticiones');
        get('.faustito-launcher').click();
        await wait();
        check(dialog.open && !get('#vicky-chat').open, 'Diagnóstico en el mismo modal de Faustito');
        check(guide.querySelector('[role=status]').textContent.includes('Revisa las cuentas de prueba.'), 'Revisión automática al abrir el aviso');
        check(!guide.textContent.includes('Dato privado'), 'El aviso original no se incluye en el diagnóstico');
        const conversation = get('.faustito-conversation');
        const question = get('#faustito-query');
        const send = value => { question.value = value; question.form.requestSubmit(); };
        send('¿Y ahora qué hago?');
        await wait();
        check(conversation.querySelector('strong')?.textContent === 'Integra las cuentas' &&
            !conversation.querySelector('img') && dialog.open, 'Seguimiento de Vicky en el mismo modal, como texto seguro');
        send('¿Cuánto vendí este mes?');
        await wait();
        check(conversation.textContent.includes('Tu usuario no tiene permiso') && question.value.includes('Cuánto'),
            'Los errores de permiso se explican y la pregunta queda disponible');
        get('[data-faustito-topic="importaciones"]').click();
        await wait();
        check(get('.faustito-results').textContent.includes('historial de importaciones'),
            'Si Vicky está indisponible, Faustito conserva la guía de importaciones');
        send('Necesito una respuesta lenta');
        await wait();
        dialog.close();
        await wait();
        get('.faustito-launcher').click();
        await wait();
        check(!conversation.textContent.includes('respuesta tardía') && !question.value, 'La conversación se limpia y descarta la respuesta al cerrar');
        settings.querySelector('input[type=checkbox]').checked = false;
        settings.querySelector('form').requestSubmit();
        dialog.close();
        doc.querySelector('[role=alert]').textContent = 'Selecciona una bodega.';
        await wait();
        check(bubble.hidden && JSON.parse(localStorage['aitrol.faustito.prueba:1']).automatic === false, 'Preferencia de silencio');
        get('.faustito-launcher').click();
        check(guide.textContent.includes('bodega'), 'Ayuda manual sobre bodegas');
        check(dialog.scrollWidth <= dialog.clientWidth, 'Desborde de ' + (dialog.scrollWidth - dialog.clientWidth) +
            ' px en ' + [...dialog.querySelectorAll('*')].filter(el => el.getBoundingClientRect().right >
                dialog.getBoundingClientRect().right).map(el => el.className || el.tagName).join(', '));
        check(!localStorage['aitrol.faustito.prueba:1'].includes('privado'), 'Privacidad');
        check(get('.faustito-launcher').getBoundingClientRect().bottom <= get('[data-vicky-open]').getBoundingClientRect().top,
            'Los dos asistentes se pueden alcanzar');
        get('.faustito-vicky').click();
        check(get('#vicky-chat').open && !dialog.open, 'Abrir Vicky desde Faustito');
        get('[data-vicky-question]').click();
        await wait();
        check(get('.vicky-conversation').textContent.includes('Te acompaño en la configuración inicial'), 'Consulta local de orientación');
        get('[data-vicky-close]').click();
        get('.faustito-launcher').click();
        settings.querySelector('input[type=checkbox]').checked = true;
        settings.querySelector('form').requestSubmit();
        dialog.close();
        doc.querySelector('[data-workspace-initial]').innerHTML = '<a href="/tarifas/crear" data-ajax-open="Nueva tarifa">Nueva tarifa</a><div data-ajax-list></div>';
        await wait();
        check(bubble.hidden, 'Nueva tarifa no indica que falta IVA');
        const tarifas = doc.querySelector('[data-ajax-list]');
        tarifas.innerHTML = '<div data-faustito-iva-pendiente></div>';
        await wait();
        check(!bubble.hidden && bubble.textContent.includes('configurar el IVA'), 'Aviso cuando falta una tarifa');
        tarifas.replaceChildren();
        await wait();
        check(bubble.hidden, 'El aviso se retira al actualizar las tarifas');
    } catch (e) { error = e.message; }
    await fetch('/resultado', { method: 'POST', body: JSON.stringify({ error }) });
});
</script></html>`;

const files = new Map();
for (const ext of ['css', 'js', 'png']) {
    files.set('/faustito.' + ext, await readFile(new URL('../public/faustito.' + ext, import.meta.url)));
}
for (const ext of ['css', 'js']) {
    files.set('/vicky.' + ext, await readFile(new URL('../public/vicky.' + ext, import.meta.url)));
}
let finish;
const result = new Promise(resolve => { finish = resolve; });
const server = createServer(async (req, res) => {
    if (req.url === '/asistente/vicky' && req.method === 'POST') {
        let body = '';
        for await (const chunk of req) body += chunk;
        const datos = JSON.parse(body);
        res.setHeader('Content-Type', 'application/json; charset=utf-8');
        if (datos.diagnostico) {
            if (body !== JSON.stringify({diagnostico: 'emision'})) {
                res.writeHead(400).end(JSON.stringify({ respuesta: 'El diagnóstico recibió datos inesperados.' }));
            } else {
                res.end(JSON.stringify({ respuesta: 'Quedan pasos pendientes.', tema: 'emision', pendientes: ['Revisa las cuentas de prueba.'] }));
            }
        } else if (datos.asistente === 'faustito') {
            if (Object.keys(datos).sort().join() !== 'asistente,pregunta,tema_anterior') {
                res.writeHead(400).end(JSON.stringify({ message: 'El mensaje adjuntó campos inesperados.' }));
            } else if (datos.pregunta === '¿Y ahora qué hago?' && datos.tema_anterior === 'emision') {
                res.end(JSON.stringify({ respuesta: '**Integra las cuentas**. <img src=x>', tema: 'emision' }));
            } else if (datos.pregunta === '¿Cuánto vendí este mes?') {
                res.writeHead(403).end();
            } else if (datos.pregunta === '¿Dónde reviso los errores de importaciones?') {
                res.writeHead(503).end();
            } else if (datos.pregunta === 'Necesito una respuesta lenta') {
                setTimeout(() => res.end(JSON.stringify({ respuesta: 'respuesta tardía' })), 1200);
            } else {
                res.writeHead(422).end(JSON.stringify({ message: 'Pregunta inesperada.' }));
            }
        } else {
            res.end(JSON.stringify({ respuesta: 'Te acompaño en la configuración inicial.' }));
        }
    } else if (req.url === '/resultado' && req.method === 'POST') {
        let body = '';
        for await (const chunk of req) body += chunk;
        res.end();
        finish(JSON.parse(body).error);
    } else if (files.has(req.url)) {
        res.setHeader('Content-Type', req.url.endsWith('.js') ? 'text/javascript' : req.url.endsWith('.css') ? 'text/css' : 'image/png');
        res.end(files.get(req.url));
    } else if (req.url === '/') {
        res.setHeader('Content-Type', 'text/html; charset=utf-8');
        res.end(page);
    } else res.writeHead(404).end();
});
const profile = await mkdtemp(join(tmpdir(), 'aitrol-faustito-'));
await new Promise(resolve => server.listen(0, '127.0.0.1', resolve));
const browser = spawn(process.env.AITROL_NAVEGADOR_EDGE || 'C:/Program Files (x86)/Microsoft/Edge/Application/msedge.exe', [
    '--headless=new', '--disable-gpu', '--no-first-run', '--disable-background-networking', '--window-size=480,800',
    '--user-data-dir=' + profile, 'http://127.0.0.1:' + server.address().port,
], {windowsHide: true, stdio: 'ignore'});
const timeout = setTimeout(() => finish('El navegador no respondió'), 30000);
browser.on('error', error => finish(error.message));
try {
    assert.equal(await result, '');
    console.log('Diagnóstico automático, conversación con Vicky, permisos, privacidad y preferencias verificados.');
} finally {
    clearTimeout(timeout);
    browser.kill();
    server.close();
    server.closeAllConnections();
}
