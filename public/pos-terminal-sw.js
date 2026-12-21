'use strict';
// El único documento que se conserva es la plantilla pública sin datos de caja.
const CACHE = 'aitrol-pos-terminal-estatico-v6';
const TERMINAL = '/ventas/punto-de-venta/terminal';
const RECURSOS = [TERMINAL, '/favicon.ico', '/adminlte/css/adminlte.min.css',
    '/adminlte/css/select2-4.0.13.min.css', '/adminlte/css/adminlte-select2.min.css',
    '/aitrol-select2.css', '/factura-venta.css', '/pos-terminal.css',
    '/adminlte/js/jquery-3.7.1.min.js', '/adminlte/js/select2-4.0.13.full.min.js',
    '/pos-nativo.js', '/pos-terminal-almacen.js', '/pos-terminal.js'];
const permitidos = new Set(RECURSOS);

async function conservarRecursos() {
    const cache = await caches.open(CACHE);
    const disponibles = await Promise.all(RECURSOS.map(r=>cache.match(r)));
    if (disponibles.every(Boolean)) return;
    await cache.addAll(RECURSOS.map(r => new Request(r, {credentials:'omit', cache:'reload', redirect:'error'})));
}

self.addEventListener('install', evento => {
    evento.waitUntil((async () => {
        // Nunca incluir respuestas de sesiones, catálogos ni operaciones fiscales.
        await conservarRecursos();
    })());
});

self.addEventListener('message', evento => {
    if (evento.data!=='verificar-recursos' || !evento.ports[0] || !evento.source?.url || new URL(evento.source.url).pathname!==TERMINAL) return;
    evento.waitUntil(conservarRecursos().then(()=>evento.ports[0].postMessage(true),()=>evento.ports[0].postMessage(false)));
});

self.addEventListener('activate', evento => {
    evento.waitUntil((async () => {
        for (const nombre of await caches.keys()) {
            if (nombre.startsWith('aitrol-pos-terminal-estatico-') && nombre !== CACHE) await caches.delete(nombre);
        }
        await self.clients.claim();
    })());
});

self.addEventListener('fetch', evento => {
    const url = new URL(evento.request.url);
    if (evento.request.method !== 'GET' || url.origin !== self.location.origin || url.search || !permitidos.has(url.pathname)) return;
    if (url.pathname === TERMINAL && evento.request.mode !== 'navigate') return;
    evento.respondWith((async () => {
        const cache = await caches.open(CACHE);
        const copia = await cache.match(url.pathname);
        if (copia) return copia;
        return fetch(new Request(url.pathname, {credentials:'omit', redirect:'error'}));
    })());
});
