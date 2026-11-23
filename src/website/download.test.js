import { afterEach, expect, it } from 'vitest';
import { constructCompareUrl, constructPreferredSpeakerImageUrl } from './download.js';

afterEach(() => { localStorage.clear(); document.documentElement.removeAttribute('data-theme'); });

it('uses saved plot and appearance preferences for comparison images', () => {
    localStorage.setItem('spinorama-graph-options', JSON.stringify({ grid: false, trend: false, splrange: '40', palette: 'pastel', legend_position: 'left', legend_label: 'short', legend_y: '0.1', font_family: 'georgia', font_color: '#bb2244' }));
    localStorage.setItem('spinorama-graph-colors', 'color');
    document.documentElement.dataset.theme = 'dark';
    const metadata = {
        A: { default_measurement: 'asr', measurements: { asr: { origin: 'ASR' } } },
        B: { default_measurement: 'asr', measurements: { asr: { origin: 'ASR' } } },
    };
    const side = speaker => ({ speaker, origin: 'ASR', version: 'asr' });
    const query = new URL(constructCompareUrl(metadata, 'CEA2034', side('A'), side('B'), 900), location.href).searchParams;
    expect(query.get('grid')).toBe('0');
    expect(query.get('trend')).toBe('0');
    expect(query.get('splrange')).toBe('40');
    expect(query.get('dark')).toBe('1');
    expect(query.get('colorful')).toBe('1');
    expect(query.get('palette')).toBe('pastel');
    expect(query.get('legend_position')).toBe('left');
    expect(query.get('legend_label')).toBe('short');
    expect(query.get('legend_y')).toBe('0.1');
    expect(query.get('font_family')).toBe('georgia');
    expect(query.get('font_color')).toBe('#bb2244');
});

it('requests styled single contours for comparison fallbacks', () => {
    const metadata = { A: { default_measurement: 'asr', measurements: { asr: { origin: 'ASR' } } } };
    const defaultUrl = constructPreferredSpeakerImageUrl(metadata, 'SPL Horizontal Contour 3D', 'A', 'ASR', 'asr', 900);
    expect(new URL(defaultUrl, location.href).searchParams.get('measurement')).toBe('SPL Horizontal Contour 3D');
    expect(constructPreferredSpeakerImageUrl(metadata, 'SPL Horizontal Contour', 'A', 'ASR', 'asr', 900)).toBeNull();
    localStorage.setItem('spinorama-graph-options', JSON.stringify({ contour_scale: 'viridis', colorbar: false }));
    document.documentElement.dataset.theme = 'dark';
    const url = constructPreferredSpeakerImageUrl(metadata, 'SPL Horizontal Contour 3D', 'A', 'ASR', 'asr', 900);
    const query = new URL(url, location.href).searchParams;
    expect(query.get('measurement')).toBe('SPL Horizontal Contour 3D');
    expect(query.get('contour_scale')).toBe('viridis');
    expect(query.get('colorbar')).toBe('0');
    expect(query.get('dark')).toBe('1');
    expect(new URL(constructPreferredSpeakerImageUrl(metadata, 'SPL Horizontal Globe', 'A', 'ASR', 'asr', 900), location.href).searchParams.get('contour_scale')).toBe('viridis');
    expect(constructPreferredSpeakerImageUrl(metadata, 'Filters', 'A', 'ASR', 'asr', 900)).toBeNull();
});
