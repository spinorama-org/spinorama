import { afterEach, expect, it } from 'vitest';
import { initPlotPreferences } from './customization.js';
import { buildGraphUrl } from './graph_options.js';
import { loadOptions } from './graph_preferences.js';

afterEach(() => { document.body.innerHTML = ''; localStorage.clear(); });

it('persists plot settings for graph rendering and resets them', () => {
    document.body.innerHTML = `<form id="plot-preferences">
        <input type="checkbox" name="markers_bw"><input type="checkbox" name="markers_color">
        <input type="checkbox" name="grid"><input type="checkbox" name="legend">
        <input type="checkbox" name="annotations"><input type="checkbox" name="trend">
        <input type="checkbox" name="zones">
        <input type="number" name="fontdelta"><input type="number" name="margin_l">
        <select name="font_family"><option value="default">Default</option><option value="courier">Courier</option></select>
        <select name="layout_direction"><option value="default">Default</option><option value="vertical">Vertical</option></select>
        <input type="checkbox" name="font_color_enabled"><input type="color" name="font_color">
        <input type="number" name="margin_r"><input type="number" name="margin_t"><input type="number" name="margin_b">
        <select name="palette"><option value="default">Default</option><option value="klippel">Klippel</option><option value="vibrant">Vibrant</option><option value="pastel">Pastel</option><option value="dark">Dark</option><option value="monochrome">Monochrome</option></select>
        <div data-palette-preview="palette"></div>
        <select name="contour_scale"><option value="default">Default</option><option value="viridis">Viridis</option><option value="plasma">Plasma</option><option value="cool">Cool</option><option value="hot">Hot</option></select>
        <div data-palette-preview="contour_scale"></div>
        <input type="checkbox" name="colorbar"><input type="number" name="colorbar_thickness"><input type="number" name="colorbar_length">
        <input type="checkbox" name="phase"><input type="checkbox" name="group_delay"><input type="checkbox" name="phase_wrap"><input type="checkbox" name="phase_remove_delay">
        <select name="legend_position"><option value="default">Default</option><option value="right">Right</option></select>
        <select name="legend_label"><option value="default">Default</option><option value="short">Short</option></select>
        <input type="number" name="legend_x"><input type="number" name="legend_y">
        <select name="smooth"><option value="0">None</option><option value="0.1667">1/6</option></select>
        <select name="splrange"><option value="">Auto</option><option value="50">50</option></select>
        <button type="button" data-action="reset">Reset</button></form>`;
    initPlotPreferences();
    const form = document.querySelector('form');
    expect(form.elements.grid.checked).toBe(true);
    expect(form.elements.markers_bw.checked).toBe(true);
    expect(form.elements.markers_color.checked).toBe(false);
    form.elements.markers_bw.checked = false;
    form.elements.markers_color.checked = true;
    form.elements.markers_color.dispatchEvent(new Event('change', { bubbles: true }));
    expect(loadOptions().markers_bw).toBe(false);
    expect(loadOptions().markers_color).toBe(true);
    const vibrant = form.querySelector('[data-palette-preview="palette"] [data-value="vibrant"]');
    expect(vibrant.getAttribute('aria-pressed')).toBe('false');
    expect(vibrant.querySelectorAll('.palette-preview__colors span')).toHaveLength(8);
    expect(vibrant.querySelector('.palette-preview__colors span').style.backgroundColor).toBe('rgb(217, 64, 64)');
    localStorage.setItem('spinorama-graph-colors', 'black');
    vibrant.click();
    expect(localStorage.getItem('spinorama-graph-colors')).toBe('color');
    expect(loadOptions().palette).toBe('vibrant');
    expect(form.elements.palette.value).toBe('vibrant');
    expect(vibrant.getAttribute('aria-pressed')).toBe('true');
    const viridis = form.querySelector('[data-palette-preview="contour_scale"] [data-value="viridis"]');
    expect(viridis.querySelectorAll('.palette-preview__colors span')).toHaveLength(9);
    viridis.click();
    expect(loadOptions().contour_scale).toBe('viridis');
    expect(viridis.getAttribute('aria-pressed')).toBe('true');
    form.elements.grid.checked = false;
    form.elements.splrange.value = '50';
    form.elements.margin_l.value = '40';
    form.elements.palette.value = 'vibrant';
    form.elements.contour_scale.value = 'viridis';
    form.elements.colorbar.checked = false;
    form.elements.colorbar_thickness.value = '20';
    form.elements.phase_wrap.checked = false;
    form.elements.group_delay.checked = false;
    form.elements.legend_position.value = 'right';
    form.elements.legend_label.value = 'short';
    form.elements.legend_x.value = '0.15';
    form.elements.font_family.value = 'courier';
    form.elements.layout_direction.value = 'vertical';
    form.elements.font_color_enabled.checked = true;
    form.elements.font_color.value = '#b02040';
    form.elements.splrange.dispatchEvent(new Event('change', { bubbles: true }));
    const query = new URL(buildGraphUrl({ measurement: 'On Axis', speaker: 'Example', origin: 'Lab', version: 'test' }, loadOptions(), 1400), location.href).searchParams;
    expect(query.get('grid')).toBe('0');
    expect(query.get('splrange')).toBe('50');
    expect(query.get('margin_l')).toBe('40');
    expect(query.get('palette')).toBe('vibrant');
    expect(query.get('contour_scale')).toBe('viridis');
    expect(query.get('colorbar')).toBe('0');
    expect(query.get('colorbar_thickness')).toBe('20');
    expect(query.get('phase_wrap')).toBe('0');
    expect(loadOptions().group_delay).toBe(false);
    expect(query.get('group_delay')).toBe('0');
    expect(query.get('legend_position')).toBe('right');
    expect(query.get('legend_label')).toBe('short');
    expect(query.get('legend_x')).toBe('0.15');
    expect(query.get('font_family')).toBe('courier');
    expect(query.get('font_color')).toBe('#b02040');
    expect(loadOptions().layout_direction).toBe('vertical');
    form.querySelector('[data-action="reset"]').click();
    expect(loadOptions().grid).toBe(true);
    expect(loadOptions().markers_bw).toBe(true);
    expect(loadOptions().markers_color).toBe(false);
    expect(loadOptions().splrange).toBe('');
    expect(loadOptions().palette).toBe('default');
    expect(loadOptions().font_color).toBe('');
    expect(vibrant.getAttribute('aria-pressed')).toBe('false');
    expect(form.querySelector('[data-palette-preview="palette"] [data-value="default"]').getAttribute('aria-pressed')).toBe('true');
});
