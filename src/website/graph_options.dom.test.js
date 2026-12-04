// @vitest-environment jsdom
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { initGraphOptions } from './graph_options.js';
import { readFileSync } from 'node:fs';

const flush = async () => { for (let i = 0; i < 20; i++) await Promise.resolve(); };
const picture = () => ({ ok: true, status: 200, blob: async () => new Blob(['image']) });
function change(name, checked) {
    const field = document.querySelector(`[name="${name}"]`);
    field.checked = checked;
    field.dispatchEvent(new Event('change', { bubbles: true }));
}
beforeEach(() => {
    localStorage.clear();
    document.body.innerHTML = `
        <form id="graph-options">
            <input type="checkbox" name="trend" checked>
            <input type="checkbox" name="zones" checked>
            <input type="checkbox" name="annotations" checked>
        </form>
        <div class="graph-grid">
            <img src="/speakers/Example/Lab/test/CEA2034.webp">
            <img src="/speakers/Example/Lab/test_eq/CEA2034.webp">
            <img src="/speakers/Example/Lab/test/SPL%20Horizontal%20Contour.webp">
        </div>`;
    vi.stubGlobal('fetch', vi.fn(async () => picture()));
    vi.spyOn(URL, 'createObjectURL').mockReturnValue('blob:picture');
    vi.spyOn(URL, 'revokeObjectURL').mockImplementation(() => {});
    // jsdom does not decode images; model the browser's successful load event.
    vi.spyOn(HTMLImageElement.prototype, 'src', 'set').mockImplementation(function(value) {
        this.setAttribute('src', value);
        queueMicrotask(() => this.dispatchEvent(new Event('load')));
    });
});
afterEach(() => {
    document.body.innerHTML = ''; localStorage.clear();
    vi.useRealTimers(); vi.restoreAllMocks(); vi.unstubAllGlobals();
});

it('shows or hides group-delay graphs according to the saved preference', async () => {
    document.querySelector('.graph-grid').insertAdjacentHTML('beforeend', '<div class="graph-cell" data-group-delay><img src="/speakers/Example/Lab/test/Group%20Delay.webp"></div>');
    localStorage.setItem('spinorama-graph-options', JSON.stringify({ group_delay: false }));
    initGraphOptions();
    const cell = document.querySelector('[data-group-delay]');
    expect(cell.hidden).toBe(true);
    localStorage.setItem('spinorama-graph-options', JSON.stringify({ group_delay: true }));
    window.dispatchEvent(new Event('spinorama-config-change'));
    expect(cell.hidden).toBe(false);
    await flush();
    const query = new URL(cell.querySelector('img').dataset.renderUrl, location.href).searchParams;
    expect(query.get('measurement')).toBe('Group Delay');
    expect(query.get('render_version')).toBe('20');
});

it('requests the default on-axis overlay only when phase measurements exist', async () => {
    document.body.innerHTML = `<form id="graph-options"></form><div class="graph-grid">
        <img data-phase-available src="/speakers/Phase/Lab/test/On%20Axis.webp">
        <img src="/speakers/NoPhase/Lab/test/On%20Axis.webp">
    </div>`;
    initGraphOptions();
    await flush();
    expect(fetch).toHaveBeenCalledTimes(1);
    const [withPhase, withoutPhase] = document.querySelectorAll('img');
    expect(new URL(withPhase.dataset.renderUrl, location.href).searchParams.get('group_delay')).toBe('1');
    expect(withoutPhase.getAttribute('src')).toBe('/speakers/NoPhase/Lab/test/On%20Axis.webp');
});

it('plots a public on-axis measurement and its group delay from anonymous data', async () => {
    document.body.dataset.productName = 'Public Example';
    document.body.innerHTML = `<form id="graph-options"></form><div class="graph">
        <img data-phase-available src="/speakers/Public%20Example/ErinsAudioCorner/eac/On%20Axis.webp">
    </div>`;
    const newPlot = vi.fn();
    vi.stubGlobal('Plotly', { newPlot });
    fetch.mockImplementation(async () => ({
        ok: true,
        json: async () => ({ data: [{ name: 'On Axis' }, {
            name: 'Phase', yaxis: 'y2', meta: { spinorama_phase: {
                freq: [100, 200, 300, 400, 500], measured: [-36, -72, null, -144, -216],
                corrected: [0, 0, null, 0, -36],
            } },
        }], layout: { yaxis2: {} } }),
    }));
    try {
        initGraphOptions();
        await vi.waitFor(() => expect(document.querySelector('img').hidden).toBe(true));
        expect(fetch.mock.calls).toEqual([
            ['/v1/speaker/Public%20Example/version/eac/measurements/On%20Axis'],
        ]);
        const [, traces, layout] = newPlot.mock.calls[0];
        expect(traces.map(({ name, yaxis }) => [name, yaxis])).toEqual([
            ['On Axis', undefined], ['Phase', 'y2'], ['Group Delay (ms)', 'y3'],
        ]);
        expect(layout.yaxis3.title.text).toBe('Group Delay (ms)');
        const delay = traces[2].y;
        expect(delay[0]).toBeCloseTo(0);
        expect(delay[1]).toBeCloseTo(0);
        expect(delay[2]).toBeNull();
        expect(delay[3]).toBeCloseTo(1);
        expect(delay[4]).toBeCloseTo(1);
    } finally {
        delete document.body.dataset.productName;
    }
});

it('keeps the visible live plot when grid changes are reversed during a redraw', async () => {
    document.body.dataset.productName = 'Grid Race';
    document.body.innerHTML = `<form id="graph-options"><input type="checkbox" name="grid"></form>
        <div class="graph"><img src="/speakers/Grid%20Race/Lab/test/CEA2034.webp"></div>`;
    const newPlot = vi.fn(async plot => { plot.classList.add('js-plotly-plot'); });
    const purge = vi.fn();
    vi.stubGlobal('Plotly', { newPlot, purge });
    fetch.mockResolvedValue({ ok: true, json: async () => ({ data: [{ name: 'On Axis' }] }) });
    try {
        initGraphOptions();
        await vi.waitFor(() => expect(document.querySelector('img').hidden).toBe(true));
        const committed = newPlot.mock.calls[0][0];
        let finish;
        newPlot.mockImplementationOnce(plot => {
            plot.classList.add('js-plotly-plot');
            return new Promise(resolve => { finish = resolve; });
        });
        change('grid', false);
        await vi.waitFor(() => expect(finish).toBeTypeOf('function'));
        change('grid', true);
        finish();
        await flush();
        expect(committed.isConnected).toBe(true);
        expect(committed.closest('[hidden]')).toBeNull();
        expect(purge).toHaveBeenCalledExactlyOnceWith(newPlot.mock.calls[1][0]);
        expect(document.querySelector('[role="status"]').textContent).toBe('');
    } finally {
        delete document.body.dataset.productName;
    }
});

it('renders the default 3D graph using the corrected frequency axis', async () => {
    document.body.innerHTML = `<form id="graph-options"></form><div class="graph"><img src="/speakers/Example/Lab/test/SPL%20Horizontal%20Contour%203D.webp"></div>`;
    initGraphOptions();
    await flush();
    expect(fetch).toHaveBeenCalledTimes(1);
    const url = new URL(document.querySelector('img').dataset.renderUrl, location.href);
    expect(url.searchParams.get('measurement')).toBe('SPL Horizontal Contour 3D');
});

it('renders the default Globe using the polar layout and can fall back to the saved picture', async () => {
    const saved = '/speakers/Example/Lab/test/SPL%20Vertical%20Globe%20Normalized.webp';
    document.body.innerHTML = `<form id="graph-options"></form><div class="graph"><img src="${saved}"></div>`;
    fetch.mockResolvedValueOnce({ ok: false, status: 404 });
    initGraphOptions();
    await flush();
    const img = document.querySelector('img');
    const query = new URL(fetch.mock.calls[0][0], location.href).searchParams;
    expect(query.get('measurement')).toBe('SPL Vertical Globe Normalized');
    expect(query.get('render_version')).toBe('21');
    expect(img.getAttribute('src')).toBe(saved);
    expect(img.style.visibility).toBe('');
    window.dispatchEvent(new Event('spinorama-config-change'));
    await flush();
    expect(img.getAttribute('src')).toBe('blob:picture');
});

it('serializes a speaker grid and refreshes contour images after changes', async () => {
    let finish;
    fetch.mockImplementationOnce(() => new Promise(resolve => { finish = resolve; }));
    initGraphOptions();
    change('annotations', false);
    await flush();
    change('trend', false);
    change('zones', false);
    expect(fetch).toHaveBeenCalledTimes(1);
    expect(document.querySelector('img').style.visibility).toBe('hidden');
    finish(picture());
    await flush();
    const [reference, eq, contour] = document.querySelectorAll('img');
    expect(fetch).toHaveBeenCalledTimes(4); // stale request and three current graphs
    for (const image of [reference, eq, contour]) {
        const url = new URL(image.dataset.renderUrl, location.href);
        expect(url.searchParams.get('trend')).toBe('0');
        expect(url.searchParams.get('zones')).toBe('0');
        expect(image.style.visibility).toBe('');
    }
    expect(new URL(eq.dataset.renderUrl, location.href).searchParams.get('version')).toBe('test_eq');
    expect(new URL(contour.dataset.renderUrl, location.href).searchParams.get('measurement')).toBe('SPL Horizontal Contour');
    change('annotations', true); change('trend', true); change('zones', true);
    await flush();
    expect(reference.getAttribute('src')).toBe('/speakers/Example/Lab/test/CEA2034.webp');
});

it('honors Retry-After on 503 and does not display a default graph on permanent failure', async () => {
    vi.useFakeTimers();
    fetch.mockResolvedValueOnce({ status: 503, headers: new Headers({ 'Retry-After': '2' }) });
    localStorage.setItem('spinorama-graph-options', JSON.stringify({ trend: false }));
    initGraphOptions();
    await flush();
    expect(fetch).toHaveBeenCalledTimes(1);
    await vi.advanceTimersByTimeAsync(1999);
    expect(fetch).toHaveBeenCalledTimes(1);
    await vi.advanceTimersByTimeAsync(1);
    await flush();
    expect(document.querySelector('img').style.visibility).toBe('');
    fetch.mockResolvedValue({ status: 404, ok: false });
    change('zones', false);
    await flush();
    expect(document.querySelector('img').style.visibility).toBe('hidden');
    expect(document.querySelector('[role="status"]').textContent).toContain('could not be loaded');
    expect(document.querySelector('[name="zones"]').checked).toBe(false);
});

it('defers hidden speaker graphs until they enter the viewport', async () => {
    let notify;
    vi.stubGlobal('IntersectionObserver', class {
        constructor(callback) { notify = callback; }
        observe() {}
    });
    initGraphOptions();
    const [reference, eq] = document.querySelectorAll('img');
    change('annotations', false);
    await flush();
    expect(fetch).not.toHaveBeenCalled();
    notify([{ target: reference, isIntersecting: true }]);
    await flush();
    expect(fetch).toHaveBeenCalledTimes(1);
    expect(eq.getAttribute('src')).toContain('CEA2034.webp');
    notify([{ target: eq, isIntersecting: true }]);
    await flush();
    expect(fetch).toHaveBeenCalledTimes(2);
});


it('reveals the matching static image when options reset during an outstanding fetch', async () => {
    let finish;
    fetch.mockImplementationOnce(() => new Promise(resolve => { finish = resolve; }));
    initGraphOptions();
    change('annotations', false);
    await flush();
    const image = document.querySelector('img');
    change('annotations', true);
    finish(picture());
    await flush();
    expect(image.getAttribute('src')).toBe('/speakers/Example/Lab/test/CEA2034.webp');
    expect(image.style.visibility).toBe('');
    expect(document.querySelector('[role="status"]').textContent).toBe('');
    expect(fetch).toHaveBeenCalledTimes(1);
});


it('retains the last successful picture when a response cannot be decoded', async () => {
    vi.stubGlobal('Image', class {
        set src(value) { queueMicrotask(() => this.onerror()); }
    });
    initGraphOptions();
    change('annotations', false);
    await flush();
    const image = document.querySelector('img');
    expect(document.querySelector('[role="status"]').textContent).toContain('could not be loaded');
    expect(image.getAttribute('src')).toBe('/speakers/Example/Lab/test/CEA2034.webp');
    change('annotations', true);
    await flush();
    expect(image.style.visibility).toBe('');
    expect(URL.revokeObjectURL).toHaveBeenCalled();
});


it('refreshes visible graph images when the menu color preference changes', async () => {
    document.body.insertAdjacentHTML('afterbegin', `
        <button type="button" class="graph-color-btn" data-graph-colors="black">Black</button>
        <button type="button" class="graph-color-btn" data-graph-colors="color">Colors</button>`);
    window.matchMedia = vi.fn(() => ({ matches: false, addEventListener() {} }));
    new Function(readFileSync('src/website/theme.js', 'utf8'))();
    document.dispatchEvent(new Event('DOMContentLoaded'));
    initGraphOptions();
    document.querySelector('[data-graph-colors="color"]').click();
    await flush();
    const image = document.querySelector('.graph-grid img');
    expect(new URL(image.dataset.renderUrl, location.href).searchParams.get('colorful')).toBe('1');
    document.querySelector('[data-graph-colors="black"]').click();
    await flush();
    expect(image.getAttribute('src')).toBe('/speakers/Example/Lab/test/CEA2034.webp');
});


it('refreshes directivity pictures in the speaker data view', async () => {
    document.body.insertAdjacentHTML('beforeend', `
        <div class="directivity-plot"><img src="/speakers/Example/Lab/test/Horizontal%20Directivity.webp"></div>`);
    initGraphOptions();
    localStorage.setItem('spinorama-graph-colors', 'color');
    window.dispatchEvent(new CustomEvent('spinorama-config-change'));
    await flush();
    const image = document.querySelector('.directivity-plot img');
    expect(new URL(image.dataset.renderUrl, location.href).searchParams.get('colorful')).toBe('1');
    document.documentElement.dataset.theme = 'dark';
    window.dispatchEvent(new CustomEvent('spinorama-config-change'));
    await flush();
    expect(new URL(image.dataset.renderUrl, location.href).searchParams.get('dark')).toBe('1');
    document.documentElement.dataset.theme = 'light';
});

it('refreshes supported EQ response pictures on the speaker page', async () => {
    document.body.insertAdjacentHTML('beforeend', '<div class="eq-graph"><img src="/speakers/Example/Lab/filters_eq_full.webp"></div>');
    initGraphOptions();
    localStorage.setItem('spinorama-graph-colors', 'color');
    window.dispatchEvent(new Event('spinorama-config-change'));
    await flush();
    const url = new URL(document.querySelector('.eq-graph img').dataset.renderUrl, location.href);
    expect(url.searchParams.get('measurement')).toBe('filters_eq_full');
    expect(url.searchParams.get('version')).toBe('filters');
    expect(url.searchParams.get('colorful')).toBe('1');
});

it('refreshes headphone pictures when the theme changes', async () => {
    document.body.innerHTML = `<div id="graph-options" hidden></div><div class="graph-grid"><img src="/headphones/Example/ASR/asr/Frequency%20Response.webp"></div>`;
    initGraphOptions();
    document.documentElement.dataset.theme = 'dark';
    window.dispatchEvent(new Event('spinorama-config-change'));
    await flush();
    const url = new URL(document.querySelector('img').dataset.renderUrl, location.href);
    expect(url.searchParams.get('kind')).toBe('headphone');
    expect(url.searchParams.get('dark')).toBe('1');
    document.documentElement.dataset.theme = 'light';
});

it('keeps licence-restricted graphs on pictures and never calls the trace API', async () => {
    document.body.dataset.productName = 'Example';
    document.body.innerHTML = `<form id="graph-options"><input type="checkbox" name="trend" checked></form><div class="graph-grid">
        <img data-public-api="false" src="/speakers/Example/Lab/test/CEA2034.webp">
    </div>`;
    initGraphOptions();
    await flush();
    change('trend', false);
    await flush();
    const img = document.querySelector('img');
    // No interactive Plotly container is created for restricted data.
    expect(img.nextElementSibling?.tagName).not.toBe('DIV');
    const urls = fetch.mock.calls.map(call => String(call[0]));
    expect(urls.some(url => url.startsWith('/v1/'))).toBe(false);
    delete document.body.dataset.productName;
});

it('draws the same recorded Cambridge reflection sample as the native gallery', async () => {
    const { renderMeasurementPlot } = await import('./measurement_plot.js');
    const figure = readFileSync('crates/spinorama-native-ui/tests/fixtures/cambridge-lr-s-eac-cea2034.json', 'utf8');
    const plot = document.body.appendChild(document.createElement('div'));
    const newPlot = vi.fn();
    vi.stubGlobal('Plotly', { newPlot });
    fetch.mockImplementation(async url => ({
        ok: url.endsWith('/eac/CEA2034.json'),
        json: async () => figure,
    }));
    const drawn = await renderMeasurementPlot(plot, [{
        speaker: 'Cambridge Audio LR S', origin: 'ErinsAudioCorner', version: 'eac', measurement: 'Early Reflections',
    }], { legend: true });
    expect(drawn).toBe(true);
    const [trace] = newPlot.mock.calls[0][1];
    expect(trace.name).toBe('Total Early Reflection');
    const frequencies = Buffer.from(trace.x.bdata, 'base64');
    const levels = Buffer.from(trace.y.bdata, 'base64');
    const offset = Array.from({ length: frequencies.length / 8 }, (_, i) => i * 8)
        .find(offset => frequencies.readDoubleLE(offset) === 1000);
    expect(levels.readDoubleLE(offset)).toBe(-0.8029482507288606);
    expect(fetch.mock.calls.every(([url]) => !url.includes('.webp'))).toBe(true);
});
