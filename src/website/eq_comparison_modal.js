import { buildGraphUrl, isDefaultOptions, parseGraphPath } from './graph_options.js';
import { loadOptions } from './graph_preferences.js';

let renderQueue = Promise.resolve();

function waitForRetry(milliseconds, signal) {
    return new Promise((resolve, reject) => {
        if (signal.aborted) { reject(new DOMException('Cancelled', 'AbortError')); return; }
        const timer = setTimeout(() => { signal.removeEventListener('abort', cancel); resolve(); }, milliseconds);
        const cancel = () => { clearTimeout(timer); reject(new DOMException('Cancelled', 'AbortError')); };
        signal.addEventListener('abort', cancel, { once: true });
    });
}

function fetchGraph(url, signal) {
    const render = async () => {
        for (let attempt = 0; attempt < 5; attempt++) {
            if (signal.aborted) throw new DOMException('Cancelled', 'AbortError');
            const response = await fetch(url, { signal });
            if (response.status === 503 && attempt < 4) {
                const retry = response.headers.get('Retry-After');
                const seconds = retry && /^\d+$/.test(retry) ? Number(retry) :
                    retry ? (Date.parse(retry) - Date.now()) / 1000 : 2 ** attempt;
                await waitForRetry(Math.max(0, Number.isFinite(seconds) ? seconds : 1) * 1000, signal);
                continue;
            }
            if (!response.ok) throw new Error(`HTTP ${response.status}`);
            return response.blob();
        }
    };
    const result = renderQueue.then(render, render);
    renderQueue = result.then(() => {}, () => {});
    return result;
}

export function createEqComparisonModal(modal, speaker, picture = modal.querySelector('picture')) {
    const image = picture.querySelector('img');
    const source = picture.querySelector('source');
    const staticPath = new URL(source.getAttribute('srcset'), window.location.href).pathname.replace(/\.webp$/, '.html');
    const graphInfo = parseGraphPath(staticPath) || { speaker, origin: 'overview', version: 'overview', measurement: 'eq_compare', kind: 'speaker-overview' };
    const staticSrc = image.getAttribute('src');
    const sourceMedia = source.getAttribute('media');
    const status = document.createElement('span');
    status.setAttribute('role', 'status');
    image.closest('picture').after(status);
    let controller;
    let objectUrl;
    let sequence = 0;
    let appliedUrl;

    const restore = () => {
        if (sourceMedia === null) source.removeAttribute('media');
        else source.setAttribute('media', sourceMedia);
        image.src = staticSrc;
        delete image.dataset.renderUrl;
        if (objectUrl) URL.revokeObjectURL(objectUrl);
        objectUrl = null;
        appliedUrl = undefined;
    };
    return async () => {
        const current = ++sequence;
        controller?.abort();
        controller = new AbortController();
        const options = { ...loadOptions(),
            dark: document.documentElement.dataset.theme === 'dark',
            colorful: localStorage.getItem('spinorama-graph-colors') === 'color',
        };
        if (isDefaultOptions(options)) {
            restore();
            image.removeAttribute('aria-busy');
            status.textContent = '';
            return;
        }
        const url = buildGraphUrl(graphInfo, options, 900);
        if (url === appliedUrl) {
            image.removeAttribute('aria-busy');
            status.textContent = '';
            return;
        }
        image.setAttribute('aria-busy', 'true');
        status.textContent = 'Loading graph…';
        try {
            const blob = await fetchGraph(url, controller.signal);
            if (current !== sequence) return;
            const next = URL.createObjectURL(blob);
            const probe = new Image();
            try {
                await new Promise((resolve, reject) => {
                    probe.onload = resolve;
                    probe.onerror = reject;
                    probe.src = next;
                });
            } catch (error) {
                URL.revokeObjectURL(next);
                throw error;
            }
            if (current !== sequence) { URL.revokeObjectURL(next); return; }
            source.setAttribute('media', 'not all');
            image.src = next;
            image.dataset.renderUrl = url;
            appliedUrl = url;
            if (objectUrl) URL.revokeObjectURL(objectUrl);
            objectUrl = next;
            status.textContent = '';
        } catch {
            if (current !== sequence) return;
            restore();
            status.textContent = 'Graph preferences could not be applied.';
        } finally {
            if (current === sequence) image.removeAttribute('aria-busy');
        }
    };
}
