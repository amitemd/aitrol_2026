import assert from 'node:assert/strict';
import {readFile} from 'node:fs/promises';
import {setImmediate as procesar} from 'node:timers/promises';
import {test} from 'node:test';
import {runInNewContext} from 'node:vm';

const script = await readFile(new URL('../public/empresa-catastro.js', import.meta.url), 'utf8');
const inicial = '1799876546001';
const nuevo = '0912345678001';

function formulario(rechazado = true) {
    function elemento(valor = '') {
        return Object.assign(new EventTarget(), {
            value: valor, defaultValue: valor, hidden: false,
            setAttribute() {}, removeAttribute() {}, setCustomValidity() {},
            classList: {toggle() {}}, querySelectorAll: () => [],
        });
    }
    const empresa = elemento();
    const campos = {
        ruc: elemento(inicial), razon_social: elemento('Empresa anterior'),
        nombre_comercial: elemento('Local anterior'), direccion: elemento('Calle anterior'),
        email: elemento('anterior@example.invalid'), telefono: elemento('1234567'),
    };
    const error = rechazado ? elemento() : null;
    const detalle = elemento();
    const estado = elemento();
    empresa.dataset = {rucUrl: '/registro/consultar-ruc', rucNoEncontrado: 'Sin datos', rucErrorConsulta: 'Error'};
    empresa.elements = {namedItem: nombre => campos[nombre]};
    empresa.hasAttribute = nombre => nombre === 'data-ruc-compacto';
    empresa.querySelector = selector => ({
        '#ruc-error': error, '#ruc-consulta-estado': estado, '[data-ruc-detalle]': detalle,
    })[selector];
    const solicitudes = [];
    runInNewContext(script, {
        document: {querySelector: () => empresa}, AbortController, URLSearchParams,
        fetch: (url, opciones) => new Promise(resolve => solicitudes.push({
            url, ...opciones, responder: datos => resolve({ok: true, json: async () => datos}),
        })),
    });
    function cambiar(valor, salir = true) {
        campos.ruc.value = valor;
        campos.ruc.dispatchEvent(new Event('input'));
        if (salir) {
            campos.ruc.dispatchEvent(new Event('change'));
            campos.ruc.dispatchEvent(new Event('blur'));
        }
    }
    const enviar = () => empresa.dispatchEvent(new Event('submit', {cancelable: true}));
    return {campos, error, detalle, estado, solicitudes, cambiar, enviar};
}

function ficha(ruc, campos) {
    return {estado: 'encontrado', datos: {ruc, campos}};
}

test('el rechazo pertenece al RUC anterior y se reemplazan los datos devueltos por el servidor', async () => {
    const {campos, error, solicitudes, cambiar, enviar} = formulario();
    campos.ruc.dispatchEvent(new Event('blur'));
    assert.equal(error.hidden, false);
    cambiar('0912345678');
    assert.equal(error.hidden, true);
    assert.equal(solicitudes.length, 1);
    assert.equal(solicitudes[0].body.get('ruc'), '0912345678');
    assert.equal(enviar(), false);
    solicitudes[0].responder(ficha(nuevo, {razon_social: 'Empresa nueva', direccion: 'Calle nueva'}));
    await procesar();
    assert.equal(campos.ruc.value, nuevo);
    assert.equal(campos.razon_social.value, 'Empresa nueva');
    assert.equal(campos.direccion.value, 'Calle nueva');
    for (const campo of ['nombre_comercial', 'telefono', 'email']) assert.equal(campos[campo].value, '');
    assert.equal(enviar(), true);
});

test('Enter consulta antes de enviar y una respuesta tardía no sustituye el último RUC', async () => {
    const {campos, solicitudes, cambiar, enviar} = formulario();
    cambiar('1790000000001', false);
    assert.equal(enviar(), false);
    cambiar(nuevo);
    assert.equal(solicitudes[0].signal.aborted, true);
    campos.direccion.value = 'Editada durante la consulta';
    solicitudes[1].responder(ficha(nuevo, {razon_social: 'Nueva', nombre_comercial: 'Local', direccion: 'Otra'}));
    await procesar();
    solicitudes[0].responder(ficha('1790000000001', {razon_social: 'Tardía'}));
    await procesar();
    campos.ruc.dispatchEvent(new Event('blur'));
    assert.equal(solicitudes.length, 2);
    assert.equal(campos.razon_social.value, 'Nueva');
    assert.equal(campos.nombre_comercial.value, 'Local');
    assert.equal(campos.direccion.value, 'Editada durante la consulta');
});

test('un resultado ausente o de otro titular no arrastra datos y permite ingreso manual', async () => {
    const {campos, estado, detalle, solicitudes, cambiar, enviar} = formulario(false);
    cambiar(nuevo);
    solicitudes[0].responder(ficha(inicial, {razon_social: 'Incorrecta'}));
    await procesar();
    assert.equal(estado.textContent, 'Error');
    assert.equal(campos.razon_social.value, '');
    campos.razon_social.value = 'Manual';
    cambiar('1790000000001');
    solicitudes[1].responder({estado: 'no_encontrado'});
    await procesar();
    assert.equal(estado.textContent, 'Sin datos');
    assert.equal(detalle.hidden, true);
    assert.equal(campos.razon_social.value, '');
    campos.razon_social.value = 'Nueva manual';
    assert.equal(enviar(), true);
});

test('volver al RUC de origen vuelve a consultar, incluso si el navegador solo envía blur', async () => {
    const {campos, solicitudes, cambiar} = formulario();
    cambiar(nuevo);
    solicitudes[0].responder(ficha(nuevo, {razon_social: 'Empresa nueva', direccion: 'Calle nueva'}));
    await procesar();
    campos.ruc.value = inicial;
    campos.ruc.dispatchEvent(new Event('blur'));
    assert.equal(solicitudes[1].body.get('ruc'), inicial);
    solicitudes[1].responder(ficha(inicial, {razon_social: 'Anterior actualizada'}));
    await procesar();
    assert.equal(campos.razon_social.value, 'Anterior actualizada');
    assert.equal(campos.direccion.value, '');
});
