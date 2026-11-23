export const STORAGE_KEY = 'spinorama-graph-options';

export const DEFAULTS = { markers_bw: true, markers_color: false, trend: true, zones: true, annotations: true, grid: true, legend: true, legend_position: 'default', legend_label: 'default', legend_x: '0', legend_y: '0', phase: true, group_delay: true, phase_wrap: true, phase_remove_delay: true, smooth: '0', splrange: '', palette: 'default', contour_scale: 'default', colorbar: true, colorbar_thickness: '0', colorbar_length: '0', fontdelta: '0', font_family: 'default', font_color: '', layout_direction: 'default', margin_l: '0', margin_r: '0', margin_t: '0', margin_b: '0' };

const LEGACY_KEY = 'spinorama-plot-config';

function migrateLegacy(old) {
    const options = { ...DEFAULTS };
    if (!old || typeof old !== 'object' || Array.isArray(old)) return options;
    const flag = (key, value) => { if (typeof value === 'boolean') options[key] = value; };
    const choice = (key, value, allowed) => { if (allowed.includes(value)) options[key] = value; };
    const number = (key, value, min, max) => {
        if (typeof value === 'number' && Number.isFinite(value)) options[key] = String(Math.min(max, Math.max(min, value)));
    };
    flag('grid', old.grid?.show);
    flag('legend', old.legend?.show);
    flag('annotations', old.annotations?.show);
    flag('trend', old.trendlines?.show);
    flag('zones', old.zones?.show);
    flag('phase', old.phase?.show);
    flag('group_delay', old.phase?.groupDelay);
    flag('phase_wrap', old.phase?.wrap);
    flag('phase_remove_delay', old.phase?.removeDelay);
    flag('colorbar', old.colorbar?.show);
    choice('legend_position', old.legend?.position, ['top', 'right', 'bottom', 'left']);
    choice('legend_label', old.legend?.label, ['short', 'long']);
    choice('palette', old.colors?.palette, ['klippel', 'vibrant', 'pastel', 'dark', 'monochrome']);
    choice('contour_scale', old.contour?.colorscale, ['viridis', 'plasma', 'cool', 'hot']);
    choice('layout_direction', old.layout?.direction, ['horizontal', 'vertical']);
    const families = new Map([['Arial, sans-serif', 'arial'], ['Helvetica, Arial, sans-serif', 'helvetica'], ['Georgia, serif', 'georgia'], ['Times New Roman, serif', 'times'], ['Courier New, monospace', 'courier']]);
    options.font_family = families.get(old.font?.family) || 'default';
    if (typeof old.font?.color === 'string' && /^#[0-9a-f]{6}$/i.test(old.font.color)) options.font_color = old.font.color;
    number('fontdelta', old.font?.size, -6, 6);
    number('legend_x', old.legend?.xoffset, -1, 1);
    number('legend_y', old.legend?.yoffset, -1, 1);
    for (const side of ['l', 'r', 't', 'b']) number(`margin_${side}`, old.margins?.[side], 0, 160);
    const spl = Number.parseInt(old.layout?.splRange, 10);
    if ([20, 30, 40, 50].includes(spl)) options.splrange = String(spl);
    if (typeof old.colorbar?.thickness === 'number' && old.colorbar.thickness !== 0) number('colorbar_thickness', 15 + old.colorbar.thickness, 1, 50);
    if (typeof old.colorbar?.len === 'number' && old.colorbar.len !== 0) number('colorbar_length', Math.round(50 + old.colorbar.len * 100), 1, 100);
    return options;
}

export function loadOptions() {
    try {
        const saved = localStorage.getItem(STORAGE_KEY);
        if (saved !== null) return { ...DEFAULTS, ...JSON.parse(saved) };
        const legacy = localStorage.getItem(LEGACY_KEY);
        if (legacy === null) return { ...DEFAULTS };
        const old = JSON.parse(legacy);
        const options = migrateLegacy(old);
        try {
            localStorage.setItem(STORAGE_KEY, JSON.stringify(options));
            if (['default', 'klippel', 'vibrant', 'pastel', 'dark', 'monochrome'].includes(old?.colors?.palette) && localStorage.getItem('spinorama-graph-colors') === null) {
                localStorage.setItem('spinorama-graph-colors', 'color');
                window.dispatchEvent(new Event('spinorama-graph-colors-change'));
            }
        } catch { /* storage may be read-only */ }
        return options;
    } catch {
        return { ...DEFAULTS };
    }
}

export function applyPlotLayout() {
    document.documentElement.dataset.plotLayout = loadOptions().layout_direction;
}

