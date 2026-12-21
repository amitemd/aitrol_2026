for (const formulario of document.querySelectorAll('[data-access-language-form]')) {
    const selector = formulario.elements.namedItem('idioma');
    let idiomaActual = selector.value;
    selector.addEventListener('change', () => {
        if (selector.value && selector.value !== idiomaActual) {
            idiomaActual = selector.value;
            formulario.requestSubmit();
        }
    });
}

const showcase = document.querySelector('[data-auth-showcase]');
const brand = showcase.closest('.access-brand');
const slides = [...showcase.querySelectorAll('[data-showcase-slide]')];
const selectors = [...showcase.querySelectorAll('[data-showcase-select]')];
const controls = showcase.querySelector('[data-showcase-controls]');
const label = showcase.querySelector('[data-showcase-label]');
const title = brand.querySelector('[data-showcase-title]');
const description = brand.querySelector('[data-showcase-description]');
const playback = showcase.querySelector('[data-showcase-playback]');
const reducedMotion = window.matchMedia('(prefers-reduced-motion: reduce)');
const desktopShowcase = window.matchMedia('(min-width: 768px)');
const canvas = brand.querySelector('.access-network');
const context = canvas.getContext('2d');

const columns = 6;
const rows = 7;
const points = Array.from({ length: columns * rows }, (_, index) => {
    const angle = Math.random() * Math.PI * 2;
    const speed = .000035 + Math.random() * .00003;

    return {
        x: (index % columns + .15 + Math.random() * .7) / columns,
        y: (Math.floor(index / columns) + .15 + Math.random() * .7) / rows,
        dx: Math.cos(angle) * speed,
        dy: Math.sin(angle) * speed,
    };
});

let current = 0;
let pending = [];
let paused = false;
let rotation;
let animation;
let previousFrame;
let width;
let height;

function show(index) {
    current = index % slides.length;
    const slide = slides[current];
    label.textContent = selectors[current].getAttribute('aria-label');
    if (title && slide.dataset.slideTitle) title.textContent = slide.dataset.slideTitle;
    if (description && slide.dataset.slideDescription) description.textContent = slide.dataset.slideDescription;
    slides.forEach((slide, position) => {
        const active = position === current;
        slide.classList.toggle('is-active', active);
        slide.setAttribute('aria-hidden', String(!active));
        selectors[position].setAttribute('aria-current', String(active));
    });
}

function shuffle(indexes) {
    for (let position = indexes.length - 1; position > 0; position--) {
        const other = Math.floor(Math.random() * (position + 1));
        [indexes[position], indexes[other]] = [indexes[other], indexes[position]];
    }
    return indexes;
}

function nextSlide() {
    if (!pending.length) {
        pending = shuffle(slides.map((_, index) => index));
        if (pending.length > 1 && pending[0] === current) {
            [pending[0], pending[1]] = [pending[1], pending[0]];
        }
    }
    show(pending.shift());
}

function drawNetwork() {
    context.clearRect(0, 0, width, height);
    const range = Math.min(145, Math.min(width, height) * .3);
    const pointPositions = points.map(point => ({ x: point.x * width, y: point.y * height }));

    for (let index = 0; index < pointPositions.length; index++) {
        const from = pointPositions[index];

        for (let next = index + 1; next < pointPositions.length; next++) {
            const to = pointPositions[next];
            const distance = Math.hypot(to.x - from.x, to.y - from.y);
            if (distance >= range) continue;

            context.beginPath();
            context.moveTo(from.x, from.y);
            context.lineTo(to.x, to.y);
            context.strokeStyle = 'rgba(196, 222, 255, ' + .26 * (1 - distance / range) + ')';
            context.stroke();
        }

        context.beginPath();
        context.arc(from.x, from.y, 1.35, 0, Math.PI * 2);
        context.fillStyle = 'rgba(213, 233, 255, .42)';
        context.fill();
    }
}

function resizeNetwork() {
    if (!desktopShowcase.matches) return;

    const bounds = canvas.getBoundingClientRect();
    width = bounds.width;
    height = bounds.height;
    const ratio = Math.min(window.devicePixelRatio || 1, 2);
    canvas.width = Math.round(width * ratio);
    canvas.height = Math.round(height * ratio);
    context.setTransform(ratio, 0, 0, ratio, 0, 0);
    drawNetwork();
}

function animateNetwork(time) {
    const elapsed = Math.min(time - (previousFrame ?? time), 40);
    previousFrame = time;

    for (const point of points) {
        point.x = Math.min(1, Math.max(0, point.x + point.dx * elapsed));
        point.y = Math.min(1, Math.max(0, point.y + point.dy * elapsed));
        if (point.x === 0 || point.x === 1) point.dx *= -1;
        if (point.y === 0 || point.y === 1) point.dy *= -1;
    }

    drawNetwork();
    animation = window.requestAnimationFrame(animateNetwork);
}

function updatePlayback() {
    window.clearInterval(rotation);
    window.cancelAnimationFrame(animation);
    previousFrame = undefined;
    playback.hidden = reducedMotion.matches;
    playback.textContent = paused ? (playback.dataset.reanudar || 'Reanudar') : (playback.dataset.pausar || 'Pausar');

    const playing = desktopShowcase.matches && !paused && !reducedMotion.matches && !document.hidden;
    showcase.classList.toggle('is-playing', playing);
    if (!playing) return;

    rotation = window.setInterval(nextSlide, 7000);
    if (context) {
        resizeNetwork();
        animation = window.requestAnimationFrame(animateNetwork);
    }
}

if (!showcase.hasAttribute('data-showcase-shuffled')) {
    show(Math.floor(Math.random() * slides.length));
}
pending = shuffle(slides.map((_, index) => index).filter(index => index !== current));
controls.hidden = false;
selectors.forEach((selector, index) => {
    selector.addEventListener('click', () => {
        show(index);
        pending = shuffle(slides.map((_, position) => position).filter(position => position !== index));
        updatePlayback();
    });
});
playback.addEventListener('click', () => {
    paused = !paused;
    updatePlayback();
});
reducedMotion.addEventListener('change', updatePlayback);
desktopShowcase.addEventListener('change', updatePlayback);
document.addEventListener('visibilitychange', updatePlayback);

if (context) {
    resizeNetwork();
    new ResizeObserver(resizeNetwork).observe(canvas);
}

updatePlayback();
