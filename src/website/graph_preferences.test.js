import { afterEach, expect, it } from 'vitest';
import { DEFAULTS, STORAGE_KEY, loadOptions } from './graph_preferences.js';

afterEach(() => localStorage.clear());

it('migrates supported production settings once and keeps the original record', () => {
    const legacy = {
        font: { family: 'Courier New, monospace', size: 4, color: '#aa2244' },
        colors: { palette: 'vibrant' }, contour: { colorscale: 'viridis' },
        grid: { show: false }, legend: { show: false, position: 'right', label: 'short', xoffset: 0.2, yoffset: -0.1 },
        margins: { l: 20, r: 0, t: 0, b: 0 }, layout: { direction: 'vertical', splRange: '20 dB' },
        colorbar: { show: false, thickness: 5, len: 0.2 },
        annotations: { show: false }, trendlines: { show: false }, zones: { show: false },
        phase: { show: false, groupDelay: true, wrap: false, removeDelay: false },
    };
    localStorage.setItem('spinorama-plot-config', JSON.stringify(legacy));
    const options = loadOptions();
    expect(options).toMatchObject({ font_family: 'courier', fontdelta: '4', font_color: '#aa2244', palette: 'vibrant', contour_scale: 'viridis', grid: false, legend: false, legend_position: 'right', legend_label: 'short', legend_x: '0.2', legend_y: '-0.1', margin_l: '20', layout_direction: 'vertical', splrange: '20', colorbar: false, colorbar_thickness: '20', colorbar_length: '70', annotations: false, trend: false, zones: false, phase: false, group_delay: true, phase_wrap: false, phase_remove_delay: false });
    expect(JSON.parse(localStorage.getItem(STORAGE_KEY))).toEqual(options);
    expect(JSON.parse(localStorage.getItem('spinorama-plot-config'))).toEqual(legacy);
    expect(localStorage.getItem('spinorama-graph-colors')).toBe('color');
});

it('keeps new preferences and an explicit color choice over old settings', () => {
    localStorage.setItem('spinorama-plot-config', JSON.stringify({ grid: { show: false }, colors: { palette: 'dark' } }));
    localStorage.setItem(STORAGE_KEY, JSON.stringify({ grid: true }));
    localStorage.setItem('spinorama-graph-colors', 'black');
    expect(loadOptions()).toMatchObject({ ...DEFAULTS, grid: true });
    expect(localStorage.getItem('spinorama-graph-colors')).toBe('black');
});

it('does not replace an existing black graph preference while migrating a palette', () => {
    localStorage.setItem('spinorama-plot-config', JSON.stringify({ colors: { palette: 'vibrant' } }));
    localStorage.setItem('spinorama-graph-colors', 'black');
    expect(loadOptions().palette).toBe('vibrant');
    expect(localStorage.getItem('spinorama-graph-colors')).toBe('black');
});

it('ignores malformed legacy settings and bounds numeric values', () => {
    localStorage.setItem('spinorama-plot-config', '{broken');
    expect(loadOptions()).toEqual(DEFAULTS);
    localStorage.setItem('spinorama-plot-config', JSON.stringify({ font: { size: 100, color: 'bad' }, margins: { l: 999 }, legend: { xoffset: -3 } }));
    expect(loadOptions()).toMatchObject({ fontdelta: '6', font_color: '', margin_l: '160', legend_x: '-1' });
});
