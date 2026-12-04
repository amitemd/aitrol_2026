import { mkdir, writeFile } from 'node:fs/promises';
import { join } from 'node:path';

const [laravel, rust, ruta, salida, accion] = process.argv.slice(2);
if (!laravel || !rust || !ruta?.startsWith('/') || ruta.startsWith('//') || !salida) {
    throw new Error('Uso: node rust/comparar-pantallas.mjs <origen Laravel> <origen Rust> <ruta> <salida> [selector para abrir diálogo]');
}

function destino(origen) {
    const base = new URL(origen);
    const url = new URL(ruta, base);
    if (!['localhost', '127.0.0.1', '[::1]'].includes(base.hostname) ||
        !['http:', 'https:'].includes(base.protocol) || url.origin !== base.origin) {
        throw new Error('Usa servidores de prueba locales y una ruta relativa al mismo origen.');
    }
    return url.href;
}

const destinos = [destino(laravel), destino(rust)];
if (destinos[0] === destinos[1]) {
    throw new Error('Laravel y Rust necesitan puertos de prueba distintos.');
}
const modulo = process.env.AITROL_PLAYWRIGHT_MODULE || 'playwright';
const { chromium } = await import(modulo);
const navegador = await chromium.launch({ headless: true });
const estados = [process.env.AITROL_LARAVEL_STORAGE_STATE, process.env.AITROL_RUST_STORAGE_STATE];
const resoluciones = [[1440, 900], [1280, 720], [820, 1180], [390, 844]];
const informe = [];

try {
    await mkdir(salida, { recursive: true });
    for (const [width, height] of resoluciones) {
        const capturas = [];
        for (const [indice, nombre] of ['laravel', 'rust'].entries()) {
            const contexto = await navegador.newContext({
                viewport: { width, height }, locale: 'es-EC', timezoneId: 'America/Guayaquil',
                storageState: estados[indice], reducedMotion: 'reduce',
            });
            try {
                const pagina = await contexto.newPage();
                const respuesta = await pagina.goto(destinos[indice], { waitUntil: 'load' });
                const efectiva = new URL(pagina.url());
                const esperada = new URL(destinos[indice]);
                if (!respuesta?.ok() || efectiva.origin !== esperada.origin || efectiva.pathname !== esperada.pathname) {
                    throw new Error(`${nombre} no abrió la ruta esperada. Comprueba la sesión aislada y el estado HTTP.`);
                }
                const runtime = respuesta.headers()['x-aitrol-runtime'];
                if ((nombre === 'rust') !== (runtime === 'rust-native')) {
                    throw new Error(`El servidor configurado como ${nombre} devolvió un runtime inesperado.`);
                }
                if (accion) await pagina.locator(accion).click();
                await pagina.evaluate(() => document.fonts.ready);
                capturas.push(await pagina.screenshot({
                    path: join(salida, `${nombre}-${width}x${height}.png`),
                    animations: 'disabled', caret: 'hide', scale: 'css',
                }));
            } finally {
                await contexto.close();
            }
        }
        const lienzo = await navegador.newPage();
        try {
            const diferencia = await lienzo.evaluate(async (pngs) => {
                const pixeles = await Promise.all(pngs.map(async (png) => {
                    const imagen = new Image();
                    imagen.src = `data:image/png;base64,${png}`;
                    await imagen.decode();
                    const canvas = document.createElement('canvas');
                    canvas.width = imagen.width;
                    canvas.height = imagen.height;
                    const contexto = canvas.getContext('2d');
                    contexto.drawImage(imagen, 0, 0);
                    return contexto.getImageData(0, 0, canvas.width, canvas.height).data;
                }));
                let distintos = 0;
                for (let i = 0; i < pixeles[0].length; i += 4) {
                    if (pixeles[0][i] !== pixeles[1][i] || pixeles[0][i + 1] !== pixeles[1][i + 1] ||
                        pixeles[0][i + 2] !== pixeles[1][i + 2] || pixeles[0][i + 3] !== pixeles[1][i + 3]) {
                        distintos++;
                    }
                }
                return distintos;
            }, capturas.map((png) => png.toString('base64')));
            informe.push({ ancho: width, alto: height, pixelesDistintos: diferencia });
        } finally {
            await lienzo.close();
        }
    }
    await writeFile(join(salida, 'comparacion.json'), JSON.stringify({ ruta, informe }, null, 2) + '\n');
} finally {
    await navegador.close();
}
