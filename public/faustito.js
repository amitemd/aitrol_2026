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
        status.textContent = count ? `${count} ${count === 1 ? 'resultado' : 'resultados'}.` :
            'No encontré una guía o módulo. Prueba con otra palabra o prepara un reporte de soporte.';
    }

    launcher.addEventListener('click', () => {
        askVicky.hidden = !document.querySelector('[data-vicky-open]');
        dialog.showModal();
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
})();
