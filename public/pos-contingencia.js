(() => {
    'use strict';

    // Cada referencia tiene su propia entrada para que dos pestañas puedan
    // conservar ventas diferentes sin sobrescribirse.
    class PersistenciaPos {
        constructor(contexto, almacenamiento) {
            this.prefijo = 'aitrol.pos.v1.' + contexto + '.';
            this.almacenamiento = almacenamiento;
            this.memoria = new Map();
            this.catalogo = new Map();
            try {
                const cache = JSON.parse(almacenamiento?.getItem(this.prefijo + 'catalogo') || '[]');
                for (const producto of cache) this.catalogo.set(producto.bodega + ':' + producto.id, producto);
            } catch {
                // La sesión todavía puede consultar el catálogo por el servidor.
            }
        }

        guardar(venta) {
            const clave = venta.datos.clave_operacion;
            try {
                if (!this.almacenamiento) throw new Error('Almacenamiento no disponible');
                this.almacenamiento.setItem(this.prefijo + 'venta.' + clave, JSON.stringify(venta));
                this.memoria.delete(clave);
                return true;
            } catch {
                this.memoria.set(clave, venta);
                return false;
            }
        }

        listar() {
            const ventas = new Map();
            try {
                for (let i = 0; i < (this.almacenamiento?.length ?? 0); i++) {
                    const clave = this.almacenamiento.key(i);
                    if (!clave?.startsWith(this.prefijo + 'venta.')) continue;
                    try {
                        const venta = JSON.parse(this.almacenamiento.getItem(clave));
                        if (venta?.datos?.clave_operacion && clave === this.prefijo + 'venta.' + venta.datos.clave_operacion) {
                            ventas.set(venta.datos.clave_operacion, venta);
                        }
                    } catch {
                        // Una entrada dañada nunca se envía automáticamente.
                    }
                }
            } catch {
                // Conserva las operaciones abiertas en esta sesión.
            }
            for (const [clave, venta] of this.memoria) ventas.set(clave, venta);
            return [...ventas.values()].sort((a, b) => a.capturada.localeCompare(b.capturada));
        }

        eliminar(clave) {
            this.memoria.delete(clave);
            try {
                this.almacenamiento?.removeItem(this.prefijo + 'venta.' + clave);
            } catch {
                // El servidor reconoce el mismo identificador si se reintenta.
            }
        }

        guardarProductos(productos, bodega) {
            for (const producto of productos) {
                const clave = bodega + ':' + producto.id;
                this.catalogo.delete(clave);
                this.catalogo.set(clave, { ...producto, bodega });
            }
            while (this.catalogo.size > 600) this.catalogo.delete(this.catalogo.keys().next().value);
            try {
                this.almacenamiento?.setItem(this.prefijo + 'catalogo', JSON.stringify([...this.catalogo.values()]));
            } catch {
                // El catálogo permanece disponible en la pestaña actual.
            }
        }

        buscar(texto, bodega) {
            const termino = texto.toLocaleLowerCase('es');
            return [...this.catalogo.values()]
                .filter(p => p.bodega === bodega && [p.codigo, p.nombre, p.codigo_barras].some(v => v?.toLocaleLowerCase('es').includes(termino)))
                .sort((a, b) => Number([b.codigo, b.codigo_barras].some(v => v?.toLocaleLowerCase('es') === termino))
                    - Number([a.codigo, a.codigo_barras].some(v => v?.toLocaleLowerCase('es') === termino)))
                .slice(0, 20);
        }
    }

    globalThis.AitrolPosPersistencia = PersistenciaPos;
})();
