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
        <dialog class="faustito-dialog" id="faustito-help" aria-labelledby="faustito-title">
            <header class="faustito-heading">
                <span class="faustito-portrait"><img alt="" width="33" height="77"></span>
                <div>
                    <h2 id="faustito-title">Faustito</h2>
                    <p>Ayuda y soporte de AITROL</p>
                </div>
                <form method="dialog">
                    <button type="submit" class="faustito-close" aria-label="Cerrar ayuda">×</button>
                </form>
            </header>
            <div class="faustito-content">
                <form class="faustito-search" role="search">
                    <label for="faustito-query">¿En qué te puedo ayudar?</label>
                    <div>
                        <input id="faustito-query" type="search" maxlength="120" placeholder="Ej. ventas o permisos" autofocus required>
                        <button type="submit">Buscar</button>
                    </div>
                </form>
                <div class="faustito-topics" role="group" aria-label="Temas de ayuda">
                    <button type="button" data-faustito-topic="sucursal">Sucursal</button>
                    <button type="button" data-faustito-topic="permisos">Permisos</button>
                    <button type="button" data-faustito-topic="importaciones">Importaciones</button>
                    <button type="button" data-faustito-topic="error">Errores</button>
                </div>
                <p class="faustito-status" role="status"></p>
                <div class="faustito-results"></div>
                <button type="button" class="faustito-vicky" hidden>Consultar con Vicky ↗</button>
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
    const results = dialog.querySelector('.faustito-results');
    const status = dialog.querySelector('.faustito-status');
    const askVicky = dialog.querySelector('.faustito-vicky');
    const report = dialog.querySelector('.faustito-report form');
    let gesture = () => {};
    const guides = [
        ['Sucursal y período', 'sucursal sucursales empresa periodo año matriz', 'Abre el selector de contexto de la barra superior para cambiar de sucursal o período. Si te falta una sucursal, solicita a tu administrador que revise la configuración de la empresa.'],
        ['Acceso y permisos', 'permiso permisos acceso rol usuario usuarios bloqueado contraseña', 'Confirma que estás en la empresa y sucursal correctas. Si una opción falta en el menú o aparece un aviso de acceso, pide a tu administrador que revise el permiso de tu rol.'],
        ['Importaciones', 'importaciones importacion importar excel xlsx csv cola archivo productos personas', 'Abre el historial de importaciones para ver el estado, las filas procesadas y los errores. Si sigue en cola, comparte con soporte la referencia de la importación.'],
        ['Errores del sistema', 'error errores falla fallo problema soporte ayuda', 'Anota el módulo, los pasos que seguiste y el mensaje recibido. Puedes descargar un reporte de soporte desde aquí.'],
    ];

    const normalize = (text) => text.normalize('NFD').replace(/\p{Diacritic}/gu, '').toLowerCase().trim();

    function matchHelp(value) {
        const term = normalize(value);
        results.replaceChildren();
        if (!term) {
            status.textContent = 'Escribe un tema o el nombre de un módulo.';
            return;
        }

        const words = term.split(/\s+/u).filter((word) => word.length > 2);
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
        status.textContent = count ? `${count} ${count === 1 ? 'resultado' : 'resultados'}.` :
            'No encontré una guía o módulo. Prueba con otra palabra o prepara un reporte de soporte.';
    }

    launcher.addEventListener('click', () => {
        askVicky.hidden = !document.querySelector('[data-vicky-open]');
        dialog.showModal();
        gesture('nod');
    });
    dialog.addEventListener('close', () => launcher.focus());
    search.addEventListener('submit', (event) => {
        event.preventDefault();
        matchHelp(input.value);
    });
    dialog.querySelectorAll('[data-faustito-topic]').forEach((button) => {
        button.addEventListener('click', () => {
            input.value = button.dataset.faustitoTopic;
            matchHelp(input.value);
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
