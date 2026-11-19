import { DEFAULTS, STORAGE_KEY, loadOptions } from './graph_preferences.js';

// These are the light-theme color stops used by the graph renderer.
const PREVIEWS = {
    palette: {
        klippel: ['#5c77a5', '#dc842a', '#c85857', '#89b5b1', '#71a152', '#bab0ac', '#e15759', '#b07aa1', '#76b7b2', '#ff9da7'],
        default: ['#1f77b4', '#d62728', '#2c8c40', '#944baf', '#d26e14', '#148c96', '#8c502d', '#be3778'],
        vibrant: ['#d94040', '#008787', '#1f77b4', '#2b8c4c', '#ca8b00', '#a044a8', '#008c70', '#c35e15'],
        pastel: ['#be5569', '#b2732f', '#698937', '#388d68', '#557db9', '#8670b4', '#ab6091', '#9b744a'],
        dark: ['#4e58a0', '#ac4739', '#1a7d4c', '#996c14', '#7f4884', '#415a82', '#9f4522', '#3b787e'],
        monochrome: ['#232b37', '#414a56', '#5f6771', '#767e84', '#91979a', '#4b5055', '#696e73', '#82878c'],
    },
    contour_scale: {
        default: ['#1800a5', '#004aff', '#0098ff', '#4affa1', '#a1ff4a', '#ffff00', '#ea9f00', '#ff4a00', '#fd0e0d'],
        viridis: ['#440154', '#472c7a', '#3b518b', '#2c718e', '#21908d', '#27ad81', '#5cc863', '#aadc32', '#fde725'],
        plasma: ['#0d0887', '#4b03a1', '#7d03a8', '#a82296', '#cb4679', '#e56b5d', '#f89441', '#fdc328', '#f0f921'],
        cool: ['#00ffff', '#40bfff', '#8080ff', '#bf40ff', '#ff00ff'],
        hot: ['#000000', '#8c0000', '#ff2800', '#ffa500', '#ffff00', '#ffffff'],
    },
};

export function initPlotPreferences() {
    const form = document.getElementById('plot-preferences');
    if (!form) return;
    const booleanKeys = ['markers_bw', 'markers_color', 'grid', 'legend', 'annotations', 'trend', 'zones', 'colorbar', 'phase', 'group_delay', 'phase_wrap', 'phase_remove_delay'];
    const valueKeys = ['smooth', 'splrange', 'palette', 'contour_scale', 'colorbar_thickness', 'colorbar_length', 'fontdelta', 'font_family', 'layout_direction', 'margin_l', 'margin_r', 'margin_t', 'margin_b', 'legend_position', 'legend_label', 'legend_x', 'legend_y'];
    const options = loadOptions();
    const previewButtons = [];
    for (const [key, choices] of Object.entries(PREVIEWS)) {
        const container = form.querySelector(`[data-palette-preview="${key}"]`);
        if (!container) continue;
        for (const [value, colors] of Object.entries(choices)) {
            const button = document.createElement('button');
            button.type = 'button';
            button.className = 'palette-preview';
            button.dataset.value = value;
            const label = document.createElement('span');
            label.textContent = form.elements[key].querySelector(`option[value="${value}"]`).textContent;
            const swatches = document.createElement('span');
            swatches.className = 'palette-preview__colors';
            swatches.setAttribute('aria-hidden', 'true');
            for (const color of colors) {
                const swatch = document.createElement('span');
                swatch.style.backgroundColor = color;
                swatches.append(swatch);
            }
            button.append(label, swatches);
            button.addEventListener('click', () => {
                form.elements[key].value = value;
                form.elements[key].dispatchEvent(new Event('change', { bubbles: true }));
            });
            container.append(button);
            previewButtons.push({ button, key, value });
        }
    }
    const renderPreviews = () => {
        for (const { button, key, value } of previewButtons) {
            button.setAttribute('aria-pressed', String(options[key] === value));
        }
    };
    const render = () => {
        for (const key of booleanKeys) form.elements[key].checked = options[key];
        for (const key of valueKeys) form.elements[key].value = options[key];
        form.elements.font_color_enabled.checked = Boolean(options.font_color);
        form.elements.font_color.value = options.font_color || '#000000';
        renderPreviews();
    };
    const save = () => {
        for (const key of booleanKeys) options[key] = form.elements[key].checked;
        for (const key of valueKeys) options[key] = form.elements[key].value;
        options.font_color = form.elements.font_color_enabled.checked ? form.elements.font_color.value : '';
        localStorage.setItem(STORAGE_KEY, JSON.stringify(options));
        renderPreviews();
    };
    form.addEventListener('change', event => {
        save();
        if (event.target.name === 'palette') {
            localStorage.setItem('spinorama-graph-colors', 'color');
            window.dispatchEvent(new Event('spinorama-graph-colors-change'));
            window.dispatchEvent(new CustomEvent('spinorama-config-change'));
        }
    });
    form.querySelector('[data-action="reset"]').addEventListener('click', () => {
        Object.assign(options, DEFAULTS);
        render();
        save();
    });
    render();
}

if (document.readyState === 'loading') {
    document.addEventListener('DOMContentLoaded', initPlotPreferences);
} else {
    initPlotPreferences();
}
