(() => {
    if (window !== window.top || !document.querySelector('[data-workspace]')) return;

    const avatar = new URL('faustito.png', document.currentScript.src).href;
    const template = document.createElement('template');
    template.innerHTML = `
        <button class="faustito-launcher" type="button" aria-label="Abrir ayuda con Faustito"
                aria-haspopup="dialog" aria-controls="faustito-help">
            <img class="faustito-figure" alt="" width="44" height="102">
            <span class="faustito-label">Faustito</span>
        </button>
        <aside class="faustito-suggestion" aria-label="Sugerencia de Faustito" hidden>
            <button class="faustito-dismiss" type="button" aria-label="Cerrar sugerencia">×</button>
            <div role="status"><strong></strong><p></p></div>
            <button class="faustito-read" type="button" aria-haspopup="dialog" aria-controls="faustito-help">Ver pasos</button>
        </aside>
        <dialog class="faustito-dialog" id="faustito-help" aria-labelledby="faustito-title">
            <header class="faustito-heading">
                <span class="faustito-portrait"><img alt="" width="33" height="77"></span>
                <div>
                    <h2 id="faustito-title">Faustito</h2>
                    <p class="faustito-welcome">Estoy para ayudarte.</p>
                </div>
                <form method="dialog">
                    <button type="submit" class="faustito-close" aria-label="Cerrar ayuda">×</button>
                </form>
            </header>
            <div class="faustito-content">
                <section class="faustito-context" hidden></section>
                <details class="faustito-settings">
                    <summary>Personalizar mi ayuda</summary>
                    <form>
                        <label for="faustito-name">¿Cómo quieres que te llame?</label>
                        <input id="faustito-name" type="text" maxlength="32" placeholder="Tu nombre o apodo (opcional)" autocomplete="off">
                        <label><input type="checkbox" checked> Mostrar sugerencias automáticamente</label>
                        <small>Se guarda en este navegador para tu usuario y empresa. Siempre puedes pulsar mi avatar.</small>
                        <button type="submit">Guardar preferencias</button>
                        <p class="faustito-status" role="status"></p>
                    </form>
                </details>
                <div class="faustito-conversation" role="log" aria-label="Conversación con Faustito"></div>
                <form class="faustito-search">
                    <label for="faustito-query">¿En qué te puedo ayudar?</label>
                    <div>
                        <input id="faustito-query" type="text" maxlength="1000" placeholder="Ej. No puedo emitir una factura" autocomplete="off" autofocus required>
                        <button type="submit">Preguntar</button>
                    </div>
                </form>
                <div class="faustito-topics" role="group" aria-label="Temas de ayuda">
                    <button type="button" data-faustito-topic="empresa">Empresa</button>
                    <button type="button" data-faustito-topic="iva">IVA</button>
                    <button type="button" data-faustito-topic="sucursal">Sucursal</button>
                    <button type="button" data-faustito-topic="permisos">Permisos</button>
                    <button type="button" data-faustito-topic="importaciones">Importaciones</button>
                    <button type="button" data-faustito-topic="error">Errores</button>
                </div>
                <p class="faustito-status" role="status"></p>
                <div class="faustito-results"></div>
                <button type="button" class="faustito-vicky" hidden>Abrir el chat de Vicky ↗</button>
                <details class="faustito-report">
                    <summary>Preparar un reporte de soporte</summary>
                    <form>
                        <label for="faustito-issue">¿Qué pasó y cómo se puede reproducir?</label>
                        <textarea id="faustito-issue" rows="3" maxlength="1200" required
                                  placeholder="Incluye el módulo, los pasos y el mensaje de error"></textarea>
                        <small>El reporte se descarga para que lo compartas con soporte. Omite contraseñas y datos de pacientes.</small>
                        <button type="submit">Descargar reporte</button>
                        <p class="faustito-status" role="status"></p>
                    </form>
                </details>
            </div>
        </dialog>`;
    template.content.querySelectorAll('img').forEach((img) => { img.src = avatar; });
    document.body.append(template.content);

    const launcher = document.querySelector('.faustito-launcher');
    const dialog = document.querySelector('#faustito-help');
    const search = dialog.querySelector('.faustito-search');
    const input = search.querySelector('input');
    const send = search.querySelector('button[type="submit"]');
    const results = dialog.querySelector('.faustito-results');
    const status = dialog.querySelector('.faustito-status');
    const conversation = dialog.querySelector('.faustito-conversation');
    const askVicky = dialog.querySelector('.faustito-vicky');
    const report = dialog.querySelector('.faustito-report form');
    let gesture = () => {};
    const questions = {
        empresa: '¿Qué me falta para facturar?',
        iva: '¿Está configurado el IVA de mi empresa?',
        sucursal: '¿Qué debo revisar en la sucursal para emitir una factura?',
        permisos: '¿Qué hago si me faltan permisos?',
        importaciones: '¿Dónde reviso los errores de importaciones?',
        error: '¿Dónde veo un error y cómo pido ayuda?',
    };
    const guides = [
        ['Preparar tu empresa', 'empresa configuracion inicio configurar', 'En Panel general, abre «Revisar configuración de la empresa» si hay avisos pendientes. Comprueba la sucursal, el período y las tarifas de IVA. En Importaciones puedes revisar también las bodegas y las cuentas.'],
        ['IVA de productos', 'iva impuestos impuesto tarifas tarifa', '«Sí» necesita una única tarifa general vigente en la empresa. Si hay varias, especifica «IVA porcentaje» o «IVA código» en el archivo. Si corregiste la configuración, vuelve a validar el archivo guardado.'],
        ['Sucursal y período', 'sucursal sucursales empresa periodo año matriz', 'Abre el selector de contexto de la barra superior para cambiar de sucursal o período. Si te falta una sucursal, solicita a tu administrador que revise la configuración de la empresa.'],
        ['Acceso y permisos', 'permiso permisos acceso rol usuario usuarios bloqueado contraseña', 'Confirma que estás en la empresa y sucursal correctas. Si una opción falta en el menú o aparece un aviso de acceso, pide a tu administrador que revise el permiso de tu rol.'],
        ['Importaciones', 'importaciones importacion importar excel xlsx csv cola archivo productos personas', 'Abre el historial de importaciones para ver el estado, las filas procesadas y los errores. Si sigue en cola, comparte con soporte la referencia de la importación.'],
        ['Errores del sistema', 'error errores falla fallo problema soporte ayuda', 'Anota el módulo, los pasos que seguiste y el mensaje recibido. Puedes descargar un reporte de soporte desde aquí.'],
    ];

    const normalize = (text) => text.normalize('NFD').replace(/\p{Diacritic}/gu, '').toLowerCase().trim();

    function matchHelp(value, fallback = false) {
        const term = normalize(value);
        results.replaceChildren();
        if (!term) {
            status.textContent = 'Escribe un tema o el nombre de un módulo.';
            return;
        }

        const words = (term.match(/[\p{L}\p{N}]+/gu) || []).filter((word) => word.length > 2);
        const articles = guides.filter(([, keywords]) => words.some((word) => normalize(keywords).split(' ').includes(word)));
        articles.forEach(([title, , text]) => {
            const article = document.createElement('article');
            const heading = document.createElement('h3');
            const paragraph = document.createElement('p');
            heading.textContent = title;
            paragraph.textContent = text;
            article.append(heading, paragraph);
            results.append(article);
        });

        const modules = [...document.querySelectorAll('#navigation a[data-workspace-link]')]
            .filter((link) => normalize(link.dataset.workspaceLabel || link.textContent).includes(term))
            .slice(0, 5);
        modules.forEach((option) => {
            const link = document.createElement('a');
            link.href = option.href;
            link.dataset.workspaceLink = option.dataset.workspaceLink;
            link.textContent = option.dataset.workspaceLabel || option.textContent.trim();
            link.addEventListener('click', () => dialog.close());
            results.append(link);
        });

        const count = articles.length + modules.length;
        gesture(count ? 'nod' : 'tilt');
        status.textContent = count ? 'También tengo estas guías que te pueden servir.' :
            fallback ? '' : 'Cuéntame en qué módulo estabas o prepara un reporte si el problema sigue.';
    }

    const workspace = document.querySelector('[data-workspace]');
    const content = workspace.querySelector('[data-workspace-content]');
    const bubble = document.querySelector('.faustito-suggestion');
    const context = dialog.querySelector('.faustito-context');
    const settings = dialog.querySelector('.faustito-settings');
    const alias = settings.querySelector('input[type="text"]');
    const automatic = settings.querySelector('input[type="checkbox"]');
    const preferenceKey = 'aitrol.faustito.' + workspace.dataset.workspaceSession;
    const seen = new WeakMap();
    let activeRoot;
    let observedRoot;
    let currentKey;
    let focusAfterClose;
    let pending;
    let questionRequest;
    let diagnosticRequest;
    let previousTopic;

    // Solo preferencias de esta cuenta y empresa. No se guardan avisos ni datos del archivo.
    try {
        const saved = JSON.parse(localStorage.getItem(preferenceKey) || '{}');
        if (typeof saved.name === 'string') alias.value = saved.name.slice(0, 32);
        automatic.checked = saved.automatic !== false;
    } catch { /* La ayuda también funciona sin almacenamiento local. */ }

    function greeting() {
        const name = alias.value.trim();
        return name ? 'Hola, ' + name + '.' : 'Hola, soy Faustito.';
    }

    settings.addEventListener('submit', (event) => {
        event.preventDefault();
        const confirmation = settings.querySelector('[role="status"]');
        try {
            localStorage.setItem(preferenceKey, JSON.stringify({ name: alias.value.trim(), automatic: automatic.checked }));
            confirmation.textContent = 'Preferencias guardadas para esta empresa en este navegador.';
        } catch {
            confirmation.textContent = 'Usaré estas preferencias mientras tengas abierta esta página.';
        }
        if (!automatic.checked) bubble.hidden = true;
        dialog.querySelector('.faustito-welcome').textContent = greeting() + ' Cuéntame qué estás intentando hacer.';
    });

    function screen() {
        const panel = content?.querySelector(':scope > :not([hidden])');
        const frame = panel?.querySelector('iframe[data-workspace-frame]');
        return frame ? frame.contentDocument?.querySelector('[data-workspace-initial]') : panel;
    }

    const label = (element) => (element?.querySelector('strong') || element)?.textContent.trim();
    const visible = (element) => element.getClientRects().length && !element.closest('[hidden], [aria-hidden="true"]');
    const navigation = (key) => document.querySelector('#navigation a[data-workspace-link="' + key + '"]');

    function setupGuide(config, next) {
        if (config.dataset.faustitoConfig === 'solicitar') {
            return { key: 'administrador', title: 'Tu empresa está en preparación', text: label(config) };
        }
        const steps = [...config.querySelectorAll('[data-faustito-paso]')];
        const missing = steps.filter((item) => item.dataset.listo === 'false');
        const initial = config.dataset.faustitoConfig === 'inicial';
        if (!missing.length) {
            return {
                key: 'lista', title: 'Tu empresa está lista para operar',
                text: 'Completaste los pasos necesarios. Puedes añadir productos y servicios cuando quieras.',
                quiet: !initial, focus: next, diagnostic: 'emision',
            };
        }
        const first = missing[0];
        const prepare = next && ['categorias', 'plantillas'].includes(first.dataset.faustitoPaso);
        return {
            key: 'config-' + first.dataset.faustitoPaso,
            title: 'Vamos a preparar tu empresa',
            text: 'Llevas ' + (steps.length - missing.length) + ' de ' + steps.length + ' pasos. ' +
                (prepare ? 'Usa «Configurar mi empresa» para preparar las categorías y plantillas.' :
                    'Empecemos por ' + label(first) + '. ' + (label(first.querySelector('small')) || '')),
            steps: missing.map(label), links: prepare ? [] : [first], focus: prepare ? next : null, diagnostic: 'emision',
        };
    }

    function alertGuide(root, notice) {
        const message = normalize(notice.textContent);
        // Se reconoce el tipo de aviso en el navegador. El contenido original no se copia al diálogo.
        const rules = [
            [/permiso|acceso denegado/, 'Revisemos tu acceso', 'Comprueba la empresa y la sucursal. Pide al administrador que revise tu rol y las opciones de tu plan.'],
            [/sin asiento|asientos?.*(inconsisten|descuadr|partidas invalidas|diferencia)|debe y haber/, 'Revisemos el asiento', 'Abre el documento de origen y comprueba el vínculo con su asiento. Si hay una diferencia, pide a contabilidad que revise las partidas.', 'contabilidad.asientos.index', 'contabilidad'],
            [/\biva\b|tarifa general/, 'Revisemos el IVA', 'Verifica el porcentaje o código y su vigencia para esta empresa. Si no puedes hacerlo, consulta al administrador.', 'configuracion.empresas.parametros', 'emision'],
            [/plantilla contable|plantillas contables/, 'Falta revisar una plantilla', 'Busca la categoría del producto y comprueba que tenga una plantilla activa con las cuentas requeridas.', 'inventarios.plantillas-contables.index', 'emision'],
            [/cuenta contable|integracion contable|contabilizacion/, 'Revisemos la configuración contable', 'Comprueba la cuenta vinculada a esta operación. Si tienes dudas, pide a tu contador que confirme la cuenta antes de continuar.', 'contabilidad.integraciones.index', 'emision'],
            [/periodo contable|periodo abierto|periodo cerrado/, 'Revisemos el período', 'Compara la fecha del documento con el período activo. Si está cerrado, pide a contabilidad que revise el caso.', 'contabilidad.periodos.index', 'emision'],
            [/certificado|firma electronica|razon social|punto de emision|establecimiento sri|codigo.*retencion/, 'Revisemos los datos para emitir', 'Comprueba la información fiscal de tu empresa y la sucursal que seleccionaste para este documento.', 'configuracion.empresas.index', 'emision'],
            [/bodega/, 'Revisemos la bodega', 'Comprueba si hay una bodega activa para esta empresa y selecciónala en el formulario.', 'inventarios.bodegas.index', 'emision'],
            [/sucursal/, 'Revisemos la sucursal', 'Comprueba la sucursal seleccionada en la barra superior y si está activa para esta empresa.', 'configuracion.sucursales.index', 'emision'],
        ];
        const rule = rules.find(([pattern]) => pattern.test(message));
        const field = [...root.querySelectorAll('[aria-invalid="true"], .is-invalid')].find(visible);
        return {
            key: rule?.[1] || 'validacion', title: rule?.[1] || 'Vamos a revisar este aviso',
            text: rule?.[2] || (field ? 'Te muestro el primer campo marcado. Revisa su contenido antes de volver a guardar.' :
                'Te muestro dónde está el aviso. Si necesitas ayuda, puedes preparar un reporte con los pasos que seguiste.'),
            focus: field || notice, focusLabel: field ? 'Ir al campo' : 'Ver aviso',
            links: rule?.[3] ? [navigation(rule[3])] : [],
            diagnostic: rule?.[4],
        };
    }

    function companySteps(pending) {
        return [...(pending?.querySelectorAll('[data-faustito-tema]') || [])].map((el) => ({
            topic: el.dataset.faustitoTema, title: label(el) + '.',
            text: label(el.querySelector('p')), link: el.querySelector('a'),
        }));
    }

    function companyGuide(pending, config, next) {
        const steps = companySteps(pending);
        const topics = steps.map((step) => step.topic);
        const other = config?.querySelectorAll('[data-faustito-paso][data-listo="false"]') || [];
        for (const item of other) {
            if (!topics.includes(item.dataset.faustitoPaso)) {
                steps.push({ title: label(item) + '.', text: label(item.querySelector('small')), link: item });
            }
        }
        const title = steps.length === 1 ? steps[0].title : 'Hay ' + steps.length + ' puntos que podemos revisar juntos';
        return {
            key: 'empresa-' + topics.join('-'), title, steps,
            text: 'Vamos paso a paso. Cuando guardes los cambios, vuelve aquí y pulsa «Actualizar revisión».',
            links: [pending.querySelector('[data-faustito-actualizar]')],
            focus: other.length ? next : null, diagnostic: 'emision',
        };
    }

    function guideFor(root) {
        if (!root) return;
        const next = root.querySelector('[data-faustito-siguiente]');
        const guide = root.querySelector('[data-faustito-guia]');
        const pending = root.querySelector('[data-faustito-pendientes]');
        const notice = [...root.querySelectorAll('.alert-danger, .alert-warning, [role="alert"]:not(.alert-success, .alert-info)'),
            root.ownerDocument.querySelector('[data-ajax-status].alert-danger')]
            .find((el) => el && visible(el) && el.textContent.trim());
        if (notice) return alertGuide(root, notice);
        if (guide) {
            const key = guide.dataset.faustitoGuia;
            const retry = ['iva-ausente', 'iva-listo', 'iva-consulta'].includes(key);
            return {
                key, title: label(guide.querySelector('[data-faustito-titulo]')),
                text: label(guide.querySelector('[data-faustito-explicacion]')),
                steps: [...guide.querySelectorAll('[data-faustito-pasos] li')].map(label),
                additional: companySteps(pending).filter((step) => step.topic !== 'iva' || !key.startsWith('iva-')),
                links: [...guide.querySelectorAll('a[data-faustito-accion]')],
                focus: retry ? next : root.querySelector('[data-faustito-observaciones] summary'),
                diagnostic: 'emision',
            };
        }
        const config = root.querySelector('[data-faustito-config]');
        if (pending) return companyGuide(pending, config, next);
        if (config) return setupGuide(config, next);
        const rate = root.querySelector('[data-ajax-open="Nueva tarifa"]');
        if (rate && root.querySelector('[data-faustito-iva-pendiente]')) return {
            key: 'tarifa', title: '¿Necesitas configurar el IVA?',
            text: 'Primero busca si la tarifa ya existe y revisa su fecha de vigencia.',
            steps: ['Si falta, pulsa «Nueva tarifa». En Concepto elige IVA y en Unidad de cálculo, Porcentaje.',
                'Completa el código, la descripción, la tarifa y la fecha de inicio según lo confirmado con tu contador.',
                'Después de guardar, vuelve a la revisión del archivo y pulsa «Volver a validar».'],
            focus: rate, focusLabel: 'Ubicar «Nueva tarifa»', diagnostic: 'emision',
        };
        const start = root.querySelector('[data-faustito-inicio]');
        if (start) return {
            key: 'inicio', title: '¿Por dónde empezamos?', quiet: !start.open,
            text: 'Elige una tarea y te acompaño. Puedes volver a pulsar mi avatar cuando necesites ayuda.',
            links: [...start.querySelectorAll('a[data-workspace-link]')],
            diagnostic: 'emision',
        };
    }

    function button(parent, title, action) {
        const item = document.createElement('button');
        item.type = 'button';
        item.textContent = title;
        item.addEventListener('click', action);
        parent.append(item);
    }

    // Reutiliza enlaces autorizados del módulo activo. Las acciones de escritura solo reciben foco.
    function linkAction(parent, link, name) {
        if (!link?.matches('a[href]') || link.origin !== location.origin) return;
        button(parent, name || label(link), () => {
            const root = screen();
            if (!root || root !== activeRoot || !link.isConnected) return;
            dialog.close();
            link.click();
        });
    }

    function renderReply(output, payload, vicky) {
        output.replaceChildren();
        if (Array.isArray(payload.pendientes) && payload.pendientes.length) {
            const list = document.createElement('ol');
            for (const next of payload.pendientes) {
                const item = document.createElement('li');
                item.textContent = next;
                list.append(item);
            }
            output.append('Esto es lo que encontré con Vicky. Podemos empezar por el primer punto.', list);
        } else {
            vicky.presentarRespuesta(output, payload);
        }
        if (payload.destino?.ruta && /^[a-z0-9.-]+$/.test(payload.destino.ruta)) {
            const link = navigation(payload.destino.ruta);
            if (link) linkAction(output, link, payload.destino.titulo);
        }
    }

    function vickyDiagnostic(actions, result, topic, automaticReview) {
        const vicky = window.aitrolVicky;
        if (!topic || !vicky?.diagnosticos) return;
        const output = document.createElement('div');
        output.className = 'faustito-diagnostic';
        output.setAttribute('role', 'status');
        result.append(output);
        const control = document.createElement('button');
        control.type = 'button';
        control.textContent = 'Revisar con Vicky';
        actions.append(control);
        async function review() {
            const request = new AbortController();
            const root = activeRoot;
            const current = () => !request.signal.aborted && dialog.open && output.isConnected && root === screen();
            if (!current()) return;
            diagnosticRequest?.abort();
            diagnosticRequest = request;
            control.disabled = true;
            output.textContent = 'Déjame comprobarlo con Vicky…';
            try {
                const { ok, status, payload } = await vicky.consultar({ diagnostico: topic }, request.signal);
                if (!current()) return;
                if (!ok || typeof payload?.respuesta !== 'string') {
                    output.textContent = status === 403
                        ? 'Tu administrador puede comprobar este punto. Mientras tanto, te dejo la orientación de esta pantalla.'
                        : vicky.errorMessage(status, payload);
                    control.textContent = 'Volver a intentar';
                    return;
                }
                renderReply(output, payload, vicky);
                if (!questionRequest && !conversation.childElementCount) {
                    previousTopic = payload.tema;
                }
                control.textContent = 'Volver a comprobar';
            } catch {
                if (current()) {
                    output.textContent = 'Vicky no respondió. Te dejo los pasos de esta pantalla y podemos intentarlo otra vez.';
                    control.textContent = 'Volver a intentar';
                }
            } finally {
                if (diagnosticRequest === request) {
                    diagnosticRequest = null;
                    control.disabled = false;
                }
            }
        }
        control.addEventListener('click', review);
        if (automaticReview) review();
    }

    function resetConversation() {
        questionRequest?.abort();
        diagnosticRequest?.abort();
        questionRequest = null;
        diagnosticRequest = null;
        previousTopic = null;
        conversation.replaceChildren();
        results.replaceChildren();
        status.textContent = '';
        input.value = '';
        send.disabled = false;
    }

    function turn(type, text) {
        const message = document.createElement('div');
        message.className = 'faustito-turn faustito-turn--' + type;
        message.textContent = text;
        conversation.append(message);
        while (conversation.childElementCount > 12) conversation.firstElementChild.remove();
        conversation.scrollTop = conversation.scrollHeight;
        return message;
    }

    async function ask(raw) {
        const question = raw.trim();
        if (!question || questionRequest) return;
        const vicky = window.aitrolVicky;
        if (!vicky) {
            matchHelp(question);
            return;
        }
        const request = new AbortController();
        const root = activeRoot;
        const current = () => !request.signal.aborted && dialog.open && root === screen();
        questionRequest = request;
        send.disabled = true;
        input.value = '';
        results.replaceChildren();
        status.textContent = '';
        turn('user', question);
        const reply = turn('assistant', 'Un momento, lo reviso con Vicky…');
        try {
            const { ok, status, payload } = await vicky.consultar({
                asistente: 'faustito', pregunta: question, tema_anterior: previousTopic ?? null,
            }, request.signal);
            if (!current()) return;
            if (!ok || typeof payload?.respuesta !== 'string') {
                reply.textContent = vicky.errorMessage(status, payload);
                input.value ||= question;
                if (status >= 500) matchHelp(question, true);
                return;
            }
            renderReply(reply, payload, vicky);
            previousTopic = payload.tema ?? null;
            if (payload.orientacion) matchHelp(question, true);
            gesture('nod');
        } catch {
            if (current()) {
                reply.textContent = 'No logré conectar con Vicky. Dejé tu pregunta lista para volver a enviarla.';
                input.value ||= question;
                matchHelp(question, true);
            }
        } finally {
            if (questionRequest === request) {
                questionRequest = null;
                send.disabled = false;
                conversation.scrollTop = conversation.scrollHeight;
            }
        }
    }

    function showGuide(guide) {
        diagnosticRequest?.abort();
        context.replaceChildren();
        context.hidden = !guide;
        if (!guide) return;
        const title = document.createElement('h3');
        title.textContent = guide.title;
        const text = document.createElement('p');
        text.textContent = guide.text;
        context.append(title, text);
        const appendSteps = (steps) => {
            const list = document.createElement('ol');
            for (const step of steps) {
                const item = document.createElement('li');
                if (typeof step === 'string') {
                    item.textContent = step;
                } else {
                    const heading = document.createElement('strong');
                    heading.textContent = step.title;
                    item.append(heading, document.createTextNode(' ' + step.text));
                    linkAction(item, step.link);
                }
                list.append(item);
            }
            context.append(list);
        };
        if (guide.steps?.length) appendSteps(guide.steps);
        const actions = document.createElement('div');
        actions.className = 'faustito-actions';
        for (const link of guide.links || []) linkAction(actions, link);
        if (guide.focus) {
            button(actions, guide.focusLabel || 'Ver «' + label(guide.focus) + '»', () => {
                if (activeRoot !== screen() || !guide.focus.isConnected) return;
                focusAfterClose = guide.focus;
                dialog.close();
            });
        }
        const result = document.createElement('div');
        context.append(actions, result);
        vickyDiagnostic(actions, result, guide.diagnostic, !guide.quiet);
        if (guide.additional?.length) {
            const other = document.createElement('h4');
            other.className = 'faustito-additional';
            other.textContent = 'También puedes revisar';
            context.append(other);
            appendSteps(guide.additional);
        }
    }

    function openHelp() {
        bubble.hidden = true;
        activeRoot = screen();
        const guide = guideFor(activeRoot);
        dialog.querySelector('.faustito-welcome').textContent = greeting() + ' Cuéntame qué estás intentando hacer.';
        askVicky.hidden = !document.querySelector('[data-vicky-open]');
        send.textContent = window.aitrolVicky ? 'Preguntar' : 'Buscar guías';
        input.autofocus = !guide;
        dialog.showModal();
        showGuide(guide);
        dialog.scrollTop = 0;
        gesture('nod');
    }

    launcher.addEventListener('click', openHelp);
    bubble.querySelector('.faustito-read').addEventListener('click', openHelp);
    bubble.querySelector('.faustito-dismiss').addEventListener('click', () => {
        bubble.hidden = true;
        launcher.focus({ preventScroll: true });
    });
    dialog.addEventListener('close', () => {
        resetConversation();
        const target = focusAfterClose;
        focusAfterClose = null;
        if (!target?.isConnected || activeRoot !== screen()) return;
        const details = target.closest('details');
        if (details) details.open = true;
        if (target.tabIndex < 0 && !target.hasAttribute('tabindex')) target.tabIndex = -1;
        target.focus({ preventScroll: true });
        target.scrollIntoView({ block: 'center' });
    });

    // Un aviso por situación y pestaña. Ignora los módulos ocultos y los mensajes de éxito.
    const changes = new MutationObserver(schedule);
    function refresh() {
        const root = screen();
        if (observedRoot !== root) {
            changes.disconnect();
            observedRoot = root;
            if (activeRoot !== root) resetConversation();
            activeRoot = root;
            currentKey = null;
            bubble.hidden = true;
            if (root) {
                const options = { childList: true, subtree: true, attributes: true, attributeFilter: ['hidden', 'aria-invalid'] };
                changes.observe(root, options);
                const status = root.ownerDocument.querySelector('[data-ajax-status]');
                if (status) changes.observe(status, options);
            }
        }
        const guide = guideFor(root);
        if (guide?.key === currentKey) return;
        currentKey = guide?.key;
        bubble.hidden = true;
        if (dialog.open) showGuide(guide);
        if (!guide || guide.quiet || !automatic.checked || dialog.open) return;
        if (!seen.has(root)) seen.set(root, new Set());
        if (seen.get(root).has(guide.key)) return;
        if (document.querySelector('dialog[open]') || root.ownerDocument.querySelector('dialog[open]')) return;
        seen.get(root).add(guide.key);
        bubble.querySelector('strong').textContent = greeting() + ' Si quieres, lo vemos juntos.';
        bubble.querySelector('p').textContent = guide.title;
        bubble.hidden = false;
        gesture('wave');
    }

    function schedule() {
        clearTimeout(pending);
        pending = setTimeout(refresh, 250);
    }

    if (content) {
        new MutationObserver(schedule).observe(content, {
            childList: true, subtree: true, attributes: true, attributeFilter: ['hidden'],
        });
        content.addEventListener('load', (event) => {
            if (event.target.matches('iframe[data-workspace-frame]')) schedule();
        }, true);
        schedule();
    }
    search.addEventListener('submit', (event) => {
        event.preventDefault();
        ask(input.value);
    });
    dialog.querySelectorAll('[data-faustito-topic]').forEach((button) => {
        button.addEventListener('click', () => {
            const topic = button.dataset.faustitoTopic;
            ask(window.aitrolVicky ? questions[topic] : topic);
        });
    });
    askVicky.addEventListener('click', () => {
        dialog.close();
        document.querySelector('[data-vicky-open]')?.click();
    });
    report.addEventListener('submit', (event) => {
        event.preventDefault();
        const issue = report.querySelector('textarea').value.trim();
        const notice = report.querySelector('[role="status"]');
        if (!issue) {
            notice.textContent = 'Describe el problema para preparar el reporte.';
            return;
        }
        const file = new Blob(['Reporte de soporte · AITROL\n\n', issue, '\n'], { type: 'text/plain;charset=utf-8' });
        const location = URL.createObjectURL(file);
        const download = document.createElement('a');
        download.href = location;
        download.download = 'aitrol-reporte-soporte.txt';
        download.click();
        setTimeout(() => URL.revokeObjectURL(location), 1000);
        notice.textContent = 'Reporte preparado para descargar.';
    });

    // Las articulaciones están medidas sobre el PNG original de 127 × 300.
    function animateAvatar() {
        if (figure.naturalWidth !== 127 || figure.naturalHeight !== 300 || !window.Path2D) return;
        const portrait = dialog.querySelector('.faustito-portrait img');
        const reduced = window.matchMedia('(prefers-reduced-motion: reduce)');
        const body = document.createElement('canvas');
        body.className = 'faustito-figure';
        body.width = 184;
        body.height = 316;
        const face = document.createElement('canvas');
        face.width = face.height = 116;
        body.setAttribute('aria-hidden', 'true');
        face.setAttribute('aria-hidden', 'true');
        const full = body.getContext('2d');
        const closeup = face.getContext('2d');
        if (!full || !closeup) return;

        const legs = new Path2D('M0 173 H100 V212 H127 V300 H0 Z');
        const shirt = new Path2D('M17 139 L18 120 L24 115 L45 89 L56 85 L58 81 Q72 91 85 81 L86 85 L127 96 V212 H100 V175 Q72 181 35 175 V130 Z');
        const head = new Path2D('M31 0 H110 V70 H94 C90 81 80 90 72 90 C63 90 52 82 48 70 H31 Z');
        const forearm = new Path2D('M5 100 H23 L24 115 Q30 131 21 138 L5 143 Z');
        const hand = new Path2D('M4 64 H32 L40 78 V93 L24 105 L22 108 H4 Z');
        const radians = Math.PI / 180;

        function part(ctx, path) {
            ctx.save();
            ctx.clip(path);
            ctx.drawImage(figure, 0, 0);
            ctx.restore();
        }

        function turn(ctx, x, y, degrees) {
            ctx.translate(x, y);
            ctx.rotate(degrees * radians);
            ctx.translate(-x, -y);
        }

        function eyelid(ctx, x, y, closed) {
            const edge = y - 3 + closed * 5;
            ctx.beginPath();
            ctx.moveTo(x - 5.5, y + 1);
            ctx.quadraticCurveTo(x, y - 5, x + 5.5, y + 1);
            ctx.quadraticCurveTo(x, edge, x - 5.5, y + 1);
            ctx.fillStyle = '#cb8058';
            ctx.fill();
            ctx.beginPath();
            ctx.moveTo(x - 5.5, y + 1);
            ctx.quadraticCurveTo(x, edge, x + 5.5, y + 1);
            ctx.strokeStyle = '#582f26';
            ctx.stroke();
        }

        function draw(ctx, time, progress, closed) {
            const breath = Math.sin(time * 1.52) + .17 * Math.sin(time * 2.8);
            const sway = Math.sin(time * .83);
            const intensity = Math.sin(Math.PI * progress);
            const lift = action === 'wave' ? intensity : 0;
            const sweep = progress * Math.PI * 4;
            const nod = action === 'nod' ? intensity ** 2 : 0;
            const tilt = action === 'tilt' ? intensity ** 2 : 0;

            ctx.clearRect(0, 0, ctx.canvas.width, ctx.canvas.height);
            ctx.save();
            if (ctx === full) {
                ctx.translate(20, 8);
                part(ctx, legs);
            } else {
                ctx.translate(-14, 3);
            }

            // El peso se desplaza desde la cintura, con los zapatos apoyados.
            turn(ctx, 70, 174, .65 * sway - 1.5 * lift);
            ctx.translate(0, 174);
            ctx.scale(1, 1 + .014 * breath);
            ctx.translate(0, -174);
            part(ctx, shirt);

            // La muñeca sigue el giro del codo con un pequeño retraso.
            ctx.save();
            turn(ctx, 17, 128, -2 + 1.4 * breath + lift * (10 * Math.sin(sweep) - 3));
            part(ctx, forearm);
            turn(ctx, 17, 105, 2 * sway + 19 * lift * Math.sin(sweep - .65));
            part(ctx, hand);
            ctx.restore();

            ctx.translate(0, 4 * nod - lift);
            turn(ctx, 72, 84, 1.6 * Math.sin(time * .93) + 4.5 * lift + 6 * tilt - 2 * nod);
            part(ctx, head);
            if (closed > 0) {
                eyelid(ctx, 61.3, 51.5, closed);
                eyelid(ctx, 84, 51.5, closed);
            }
            ctx.restore();
        }

        const duration = { wave: 1650, nod: 680, tilt: 1200 };
        let action = 'wave';
        let started = performance.now();
        let blinkAt = started + 2450;
        let frame;
        let timer;

        function stop() {
            cancelAnimationFrame(frame);
            clearTimeout(timer);
        }

        function tick(now) {
            const progress = Math.min(1, Math.max(0, now - started) / duration[action]);
            if (now > blinkAt + 210) blinkAt = now + 2700 + Math.random() * 3700;
            const blink = now - blinkAt;
            const closed = Math.max(0, Math.min(blink / 75, (210 - blink) / 135));
            draw(dialog.open ? closeup : full, now / 1000, progress, closed);
            // En reposo basta una frecuencia baja para acompañar la respiración.
            if (progress < 1 || blink > -100) {
                frame = requestAnimationFrame(tick);
            } else {
                timer = setTimeout(() => { frame = requestAnimationFrame(tick); }, 70);
            }
        }

        function resume() {
            stop();
            if (!document.hidden && !reduced.matches) frame = requestAnimationFrame(tick);
        }

        gesture = (next) => {
            if (reduced.matches || document.hidden) return;
            const now = performance.now();
            if (next === action && now - started < duration[action]) return;
            action = next;
            started = now;
            resume();
        };

        function preference() {
            if (reduced.matches) {
                body.replaceWith(figure);
                face.replaceWith(portrait);
            } else {
                figure.replaceWith(body);
                portrait.replaceWith(face);
            }
            resume();
        }

        launcher.addEventListener('pointerenter', (event) => {
            if (event.pointerType !== 'touch' && !dialog.open) gesture('wave');
        });
        launcher.addEventListener('focus', () => {
            if (launcher.matches(':focus-visible')) gesture('wave');
        });
        dialog.addEventListener('close', () => gesture('nod'));
        document.addEventListener('visibilitychange', resume);
        reduced.addEventListener('change', preference);
        preference();
    }

    const figure = launcher.querySelector('img');
    if (figure.complete) animateAvatar();
    else figure.addEventListener('load', animateAvatar, { once: true });
})();
