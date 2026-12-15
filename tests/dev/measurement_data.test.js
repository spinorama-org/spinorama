import { expect, it } from 'vitest';

const origin = process.env.SPINORAMA_TEST_URL || 'https://measurements.dev.spinorama.org';

function samples(axis) {
    if (Array.isArray(axis)) return axis;
    const bytes = Buffer.from(axis.bdata, 'base64');
    const stride = { f8: 8, f4: 4 }[axis.dtype];
    if (!stride) throw new Error(`Unexpected published array type ${axis.dtype}`);
    return Array.from({ length: bytes.length / stride }, (_, i) => stride === 8
        ? bytes.readDoubleLE(i * stride) : bytes.readFloatLE(i * stride));
}

it.each([
    ['Cambridge Audio LR S', 'eac', 'CEA2034', ['Early Reflections']],
    ['KEF R3', 'asr', 'Early Reflections', ['Total Early Reflection', 'Floor Bounce', 'Ceiling Bounce']],
])('serves public %s API data for %s', async (speaker, version, measurement, names) => {
    const path = `/v1/speaker/${encodeURIComponent(speaker)}/version/${encodeURIComponent(version)}/measurements/${encodeURIComponent(measurement)}`;
    const response = await fetch(new URL(path, origin), { signal: AbortSignal.timeout(12000) });
    expect(response.status).toBe(200);
    const payload = await response.json();
    const figure = typeof payload === 'string' ? JSON.parse(payload) : payload;
    const traces = figure.data || [];
    for (const name of names) {
        const trace = traces.find(entry => entry.name === name);
        expect(trace, name).toBeDefined();
        const x = samples(trace.x);
        const y = samples(trace.y);
        expect(y).toHaveLength(x.length);
        expect(x.some((frequency, i) => frequency >= 950 && frequency <= 1050 && Number.isFinite(y[i]))).toBe(true);
    }
});
