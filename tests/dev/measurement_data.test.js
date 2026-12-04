// @vitest-environment jsdom
import { afterEach, expect, it, vi } from 'vitest';
import { renderMeasurementPlot } from '../../src/website/measurement_plot.js';

const origin = process.env.SPINORAMA_TEST_URL || 'https://dev.spinorama.org';
const fetchData = globalThis.fetch;

function samples(axis) {
    if (Array.isArray(axis)) return axis;
    const bytes = Buffer.from(axis.bdata, 'base64');
    const stride = { f8: 8, f4: 4 }[axis.dtype];
    if (!stride) throw new Error(`Unexpected published array type ${axis.dtype}`);
    return Array.from({ length: bytes.length / stride }, (_, i) => stride === 8
        ? bytes.readDoubleLE(i * stride) : bytes.readFloatLE(i * stride));
}

it.each([
    ['Cambridge Audio LR S', 'ErinsAudioCorner', 'eac', ['Total Early Reflection']],
    ['KEF R3', 'ASR', 'asr', ['Total Early Reflection', 'Floor Bounce', 'Ceiling Bounce']],
])('renders public Early Reflections data for %s', async (speaker, source, version, names) => {
    vi.stubGlobal('fetch', url => fetchData(new URL(url, origin), { signal: AbortSignal.timeout(12000) }));
    const newPlot = vi.fn();
    vi.stubGlobal('Plotly', { newPlot });
    const host = document.body.appendChild(document.createElement('div'));
    const graph = { speaker, origin: source, version, measurement: 'Early Reflections' };
    expect(await renderMeasurementPlot(host, [graph], {})).toBe(true);
    const [, traces] = newPlot.mock.calls[0];
    for (const name of names) {
        const trace = traces.find(entry => entry.name === name);
        expect(trace, name).toBeDefined();
        const x = samples(trace.x);
        const y = samples(trace.y);
        expect(y).toHaveLength(x.length);
        expect(x.some((frequency, i) => frequency >= 950 && frequency <= 1050 && Number.isFinite(y[i]))).toBe(true);
    }
});

afterEach(() => {
    document.body.replaceChildren();
    vi.unstubAllGlobals();
});
