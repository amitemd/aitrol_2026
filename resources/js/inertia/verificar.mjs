import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';

const directorio = process.argv[2] ?? fileURLToPath(new URL('../../../public/', import.meta.url));
const archivos = new Set(['inertia-formularios.js']);
for (const archivo of archivos) {
    const codigo = readFileSync(join(directorio, archivo), 'utf8');
    if (!codigo.trim()) throw new Error(`Archivo vacío en Inertia: ${archivo}`);
    for (const [, modulo] of codigo.matchAll(/["']\.\/(inertia-chunk-[\w.-]+\.js)["']/g)) {
        archivos.add(modulo);
    }
}
if (archivos.size === 1) throw new Error('La entrada de Inertia no contiene módulos de producción.');
console.log(`Inertia verificado con ${archivos.size} archivos.`);
