// @vitest-environment jsdom
import { afterEach, beforeEach, expect, it, vi } from 'vitest';

const TABLE = [
    { brand: 'Alpha', model: 'One', measurements: { asr: { origin: 'ASR' } } },
    { brand: 'Beta', model: 'Two', measurements: { asr: { origin: 'ASR' } } },
];

vi.mock('./download.js', async (importOriginal) => {
    const real = await importOriginal();
    return { ...real, getMetadata: async () => TABLE };
});

const flush = async () => { for (let i = 0; i < 30; i++) await Promise.resolve(); };
const picture = () => ({ ok: true, status: 200, blob: async () => new Blob(['image']) });

beforeEach(() => {
    localStorage.clear();
    document.body.innerHTML = `
      <div data-num="0">
        <form id="plotForm">
          <select id="compare-select-speaker0"></select>
          <select id="compare-select-speaker1"></select>
          <fieldset id="compare-fieldset-origin0"><select id="compare-select-origin0"></select></fieldset>
          <fieldset id="compare-fieldset-origin1"><select id="compare-select-origin1"></select></fieldset>
          <fieldset id="compare-fieldset-version0"><select id="compare-select-version0"></select></fieldset>
          <fieldset id="compare-fieldset-version1"><select id="compare-select-version1"></select></fieldset>
          <select id="compare-select-graph"></select>
        </form>
        <form id="compare-graph-options">
          <input type="checkbox" name="trend" checked>
          <input type="checkbox" name="zones" checked>
          <input type="checkbox" name="annotations" checked>
        </form>
        <div id="plotZone">
          <div id="plotError"></div>
          <div id="plot0"></div>
          <div id="plot1"></div>
          <div id="plot2"></div>
        </div>
      </div>`;
    window.history.replaceState(null, '', '/?measurement=CEA2034&speaker0=Alpha%20One&speaker1=Beta%20Two');
    vi.stubGlobal('fetch', vi.fn(async () => picture()));
    vi.spyOn(URL, 'createObjectURL').mockReturnValue('blob:picture');
    vi.spyOn(URL, 'revokeObjectURL').mockImplementation(() => {});
    vi.spyOn(HTMLImageElement.prototype, 'src', 'set').mockImplementation(function (value) {
        this.setAttribute('src', value);
        queueMicrotask(() => this.dispatchEvent(new Event('load')));
    });
});

afterEach(() => {
    document.body.innerHTML = '';
    localStorage.clear();
    vi.restoreAllMocks();
    vi.unstubAllGlobals();
});

it('compare page quick config persists options and re-renders with them', async () => {
    await import('./compare.js');
    await flush();

    const trend = document.querySelector('#compare-graph-options [name="trend"]');
    expect(trend.checked).toBe(true);
    const firstUrl = fetch.mock.calls.at(-1)[0];
    expect(new URL(firstUrl, location.href).searchParams.get('trend')).toBe('1');

    trend.checked = false;
    trend.dispatchEvent(new Event('change', { bubbles: true }));
    await flush();

    const saved = JSON.parse(localStorage.getItem('spinorama-graph-options'));
    expect(saved.trend).toBe(false);
    expect(saved.zones).toBe(true);
    const lastUrl = fetch.mock.calls.at(-1)[0];
    const params = new URL(lastUrl, location.href).searchParams;
    expect(params.get('trend')).toBe('0');
    expect(params.get('annotations')).toBe('1');
});
