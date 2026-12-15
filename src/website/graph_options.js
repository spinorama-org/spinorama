// -*- coding: utf-8 -*-
// A library to display spinorama charts
//
// Copyright (C) 2020-2025 Pierre Aubert pierre(at)spinorama(dot)org
//
// This program is free software: you can redistribute it and/or modify
// it under the terms of the GNU General Public License as published by
// the Free Software Foundation, either version 3 of the License, or
// (at your option) any later version.
//
// This program is distributed in the hope that it will be useful,
// but WITHOUT ANY WARRANTY; without even the implied warranty of
// MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.  See the
// GNU General Public License for more details.
//
// You should have received a copy of the GNU General Public License
// along with this program.  If not, see <https://www.gnu.org/licenses/>.

/*eslint no-undef: "error"*/

// Interactive plots use the public measurement API. The image renderer
// handles unavailable measurements and additional display options.

const DYNAMIC_MEASUREMENTS = new Set([
    'CEA2034',
    'CEA2034 Normalized',
    'On Axis',
    'Group Delay',
    'Estimated In-Room Response',
    'Estimated In-Room Response Normalized',
    'Early Reflections',
    'Horizontal Reflections',
    'Vertical Reflections',
    'Horizontal Directivity',
    'Vertical Directivity',
    'SPL Horizontal',
    'SPL Vertical',
    'SPL Horizontal Normalized',
    'SPL Vertical Normalized',
    'SPL Horizontal Contour',
    'SPL Horizontal Contour Normalized',
    'SPL Vertical Contour',
    'SPL Vertical Contour Normalized',
    'SPL Horizontal Contour 3D',
    'SPL Horizontal Contour Normalized 3D',
    'SPL Vertical Contour 3D',
    'SPL Vertical Contour Normalized 3D',
    'SPL Horizontal Radar',
    'SPL Vertical Radar',
    'SPL Horizontal Globe',
    'SPL Vertical Globe',
    'SPL Horizontal Globe Normalized',
    'SPL Vertical Globe Normalized',
    'filters_eq', 'filters_eq_full', 'filters_spin_noeq', 'filters_spin_auto',
    'filters_on_noeq', 'filters_on_auto', 'filters_lw_noeq', 'filters_lw_auto',
    'filters_pir_noeq', 'filters_pir_auto',
    'filters_on_hist_fullrange', 'filters_on_hist_midrange',
    'filters_lw_hist_fullrange', 'filters_lw_hist_midrange',
    'filters_pir_hist_fullrange', 'filters_pir_hist_midrange',
    'filters_auto_eq', 'eq_compare', 'spider',
    'Frequency Response', 'Frequency Response Compensated', 'Target Deviation',
]);

export function isDynamicMeasurement(measurement) {
    return DYNAMIC_MEASUREMENTS.has(measurement);
}

import { maybeRedirectToWasm } from './wasm_redirect.js';
import { DEFAULTS, STORAGE_KEY, loadOptions, applyPlotLayout } from './graph_preferences.js';

export function parseGraphPath(pathname) {
    const segments = pathname.split('/').filter(Boolean).map(decodeURIComponent);
    if (segments.length === 3 && segments[0] === 'speakers' && ['eq_compare.html', 'spider.html'].includes(segments[2])) {
        return { speaker: segments[1], origin: 'overview', version: 'overview', measurement: segments[2].slice(0, -'.html'.length), kind: 'speaker-overview' };
    }
    if (segments.length === 4 && segments[0] === 'speakers' && segments[3].endsWith('.html')) {
        const measurement = segments[3].slice(0, -'.html'.length);
        if (measurement.startsWith('filters_') && isDynamicMeasurement(measurement)) {
            return { speaker: segments[1], origin: segments[2], version: 'filters', measurement };
        }
    }
    // /speakers/<speaker>/<origin>/<version>/<graph>.html
    if (segments.length !== 5 || !['speakers', 'headphones'].includes(segments[0]) || !segments[4].endsWith('.html')) {
        return null;
    }
    const info = {
        speaker: segments[1],
        origin: segments[2],
        version: segments[3],
        measurement: segments[4].slice(0, -'.html'.length),
    };
    if (segments[0] === 'headphones') info.kind = 'headphone';
    return info;
}

export function buildGraphUrl(info, options, width) {
    const params = new URLSearchParams({
        render_version: renderVersion(info.measurement),
        measurement: info.measurement,
        speaker: info.speaker,
        origin: info.origin,
        version: info.version,
        w: String(width),
        trend: options.trend ? '1' : '0',
        zones: options.zones ? '1' : '0',
        annotations: (options.annotations ?? true) ? '1' : '0',
        grid: options.grid ? '1' : '0',
        legend: options.legend ? '1' : '0',
        smooth: options.smooth,
        dark: options.dark ? '1' : '0',
        colorful: options.colorful ? '1' : '0',
        markers: (options.colorful ? options.markers_color === true : options.markers_bw !== false) ? '1' : '0',
        palette: options.palette || 'default',
        contour_scale: options.contour_scale || 'default',
        colorbar: options.colorbar === false ? '0' : '1',
        phase: options.phase === false ? '0' : '1',
        group_delay: options.group_delay === false ? '0' : '1',
        phase_wrap: options.phase_wrap === false ? '0' : '1',
        phase_remove_delay: options.phase_remove_delay === false ? '0' : '1',
        legend_position: options.legend_position || 'default',
        legend_label: options.legend_label || 'default',
        font_family: options.font_family || 'default',
    });
    if (info.kind) params.set('kind', info.kind);
    for (const key of ['fontdelta', 'margin_l', 'margin_r', 'margin_t', 'margin_b', 'colorbar_thickness', 'colorbar_length', 'legend_x', 'legend_y']) {
        if (options[key] && options[key] !== '0') params.set(key, options[key]);
    }
    if (options.splrange) {
        params.set('splrange', options.splrange);
    }
    if (options.font_color) params.set('font_color', options.font_color);
    return `/graph-render/graph.webp?${params.toString()}`;
}

function renderVersion(measurement) {
    if (measurement.includes(' Globe')) return '21';
    if (measurement === 'Group Delay') return '20';
    return '19';
}

export function isDefaultOptions(options) {
    return (
        !options.dark && !options.colorful && options.markers_bw !== false &&
        (options.font_family || 'default') === 'default' && !options.font_color &&
        (options.legend_position || 'default') === 'default' && (options.legend_label || 'default') === 'default' &&
        ['legend_x', 'legend_y'].every(key => !options[key] || Number(options[key]) === 0) &&
        options.phase !== false && options.phase_wrap !== false && options.phase_remove_delay !== false &&
        (options.contour_scale || 'default') === 'default' && options.colorbar !== false &&
        ['colorbar_thickness', 'colorbar_length'].every(key => !options[key] || options[key] === '0') &&
        ['fontdelta', 'margin_l', 'margin_r', 'margin_t', 'margin_b'].every(key => !options[key] || options[key] === '0') &&
        options.trend === DEFAULTS.trend &&
        options.zones === DEFAULTS.zones &&
        (options.annotations ?? true) === DEFAULTS.annotations &&
        options.grid === DEFAULTS.grid &&
        options.legend === DEFAULTS.legend &&
        options.smooth === DEFAULTS.smooth &&
        options.splrange === DEFAULTS.splrange
    );
}

function showPicture(target) {
    target.img.hidden = false;
}

export function initGraphOptions() {
    void maybeRedirectToWasm();
    const bar = document.getElementById('graph-options');
    if (!bar) return;
    applyPlotLayout();
    const updateGroupDelayVisibility = () => {
        const show = loadOptions().group_delay !== false;
        document.querySelectorAll('[data-group-delay]').forEach(cell => { cell.hidden = !show; });
    };
    updateGroupDelayVisibility();
    const targets = [...document.querySelectorAll('.graph img, .graph-grid img, .directivity-plot img, .eq-graph img')].map(img => {
        const staticSrc = img.getAttribute('src');
        const path = new URL(staticSrc, window.location.href).pathname.replace(/\.webp$/, '.html');
        return { img, staticSrc, info: parseGraphPath(path) };
    }).filter(target => target.info && isDynamicMeasurement(target.info.measurement));
    if (!targets.length) { bar.remove(); return; }
    const options = loadOptions();
    const isContourLike = name => name.includes(' Contour') || name.includes(' Globe');
    const isRadar = name => name.includes(' Radar');
    const allContour = targets.every(t => isContourLike(t.info.measurement));
    const allRadar = targets.every(t => isRadar(t.info.measurement));
    const hideControl = name => {
        const el = bar.querySelector(`[name="${name}"]`);
        const wrapper = el?.closest('.control');
        if (wrapper) wrapper.hidden = true;
    };
    if (allContour) {
        for (const name of ['trend', 'zones', 'annotations', 'legend', 'smooth', 'splrange']) {
            hideControl(name);
        }
        const fieldRow = bar.querySelector('.field');
        const resetWrapper = bar.querySelector('[data-action="reset"]')?.closest('.control');
        if (fieldRow && !bar.querySelector('[name="contour_scale"]')) {
            const scaleWrap = document.createElement('span');
            scaleWrap.className = 'control';
            scaleWrap.innerHTML = '<label>Colorscale <span class="select is-small"><select name="contour_scale">'
                + '<option value="default">Default</option><option value="viridis">Viridis</option>'
                + '<option value="plasma">Plasma</option><option value="cool">Cool</option>'
                + '<option value="hot">Hot</option></select></span></label>';
            const barWrap = document.createElement('label');
            barWrap.className = 'control checkbox';
            barWrap.innerHTML = '<input type="checkbox" name="colorbar" checked> Colorbar';
            if (resetWrapper) {
                fieldRow.insertBefore(scaleWrap, resetWrapper);
                fieldRow.insertBefore(barWrap, resetWrapper);
            } else {
                fieldRow.append(scaleWrap, barWrap);
            }
        }
    } else if (allRadar) {
        for (const name of ['trend', 'zones', 'annotations', 'smooth', 'splrange']) {
            hideControl(name);
        }
    }
    const fields = {
        trend: bar.querySelector('[name="trend"]'),
        zones: bar.querySelector('[name="zones"]'),
        annotations: bar.querySelector('[name="annotations"]'),
        grid: bar.querySelector('[name="grid"]'),
        legend: bar.querySelector('[name="legend"]'),
        smooth: bar.querySelector('[name="smooth"]'),
        splrange: bar.querySelector('[name="splrange"]'),
        contour_scale: bar.querySelector('[name="contour_scale"]'),
        colorbar: bar.querySelector('[name="colorbar"]'),
    };
    for (const key of ['trend', 'zones', 'annotations', 'grid', 'legend', 'colorbar']) {
        if (fields[key]) fields[key].checked = options[key];
    }
    if (fields.smooth) fields.smooth.value = options.smooth;
    if (fields.splrange) fields.splrange.value = options.splrange;
    if (fields.contour_scale) fields.contour_scale.value = options.contour_scale;

    let observer;
    const visible = new Set();
    let rendering = false;
    for (const target of targets) {
        target.wanted = target.staticSrc;
        target.applied = target.staticSrc;
        target.status = document.createElement('span');
        target.status.setAttribute('role', 'status');
        target.img.after(target.status);
    }
    const renderNext = async () => {
        if (rendering) return;
        rendering = true;
        try {
            let target;
            while ((target = targets.find(t => t.wanted !== t.applied && !t.failed &&
                (!observer || visible.has(t.observed))))) {
                const { img, wanted: source, staticSrc } = target;
                target.loading = source;
                let picture = target.fallback;
                try {
                    if (picture !== staticSrc) {
                        for (let attempt = 0; ; attempt++) {
                            const response = await fetch(picture);
                            if (source !== target.wanted) break;
                            if (response.status === 503 && attempt < 4) {
                                const retry = response.headers.get('Retry-After');
                                const seconds = retry && /^\d+$/.test(retry) ? Number(retry) :
                                    retry ? (Date.parse(retry) - Date.now()) / 1000 : 2 ** attempt;
                                await new Promise(resolve => setTimeout(resolve,
                                    Math.max(0, Number.isFinite(seconds) ? seconds : 1) * 1000));
                                if (source !== target.wanted) break;
                                continue;
                            }
                            if (!response.ok) throw new Error(`HTTP ${response.status}`);
                            picture = URL.createObjectURL(await response.blob());
                            break;
                        }
                    }
                    if (source !== target.wanted) {
                        if (picture.startsWith('blob:')) URL.revokeObjectURL(picture);
                        continue;
                    }
                    const probe = new Image();
                    await new Promise((resolve, reject) => {
                        probe.onload = resolve;
                        probe.onerror = () => reject(new Error('Invalid picture'));
                        probe.src = picture;
                    });
                    if (source !== target.wanted) {
                        if (picture.startsWith('blob:')) URL.revokeObjectURL(picture);
                        continue;
                    }
                    img.src = picture;
                    showPicture(target);
                    if (target.objectUrl) URL.revokeObjectURL(target.objectUrl);
                    target.objectUrl = picture.startsWith('blob:') ? picture : null;
                    target.applied = source;
                    img.dataset.renderUrl = target.fallback;
                    if (source === target.wanted) {
                        img.style.visibility = '';
                        img.removeAttribute('aria-busy');
                        target.status.textContent = '';
                    }
                } catch {
                    if (picture.startsWith('blob:') && picture !== target.objectUrl) URL.revokeObjectURL(picture);
                    if (source === target.wanted) {
                        target.failed = true;
                        img.removeAttribute('aria-busy');
                        if (target.useSavedPictureOnError) {
                            showPicture(target);
                            if (target.applied !== staticSrc) img.src = staticSrc;
                            if (target.objectUrl) URL.revokeObjectURL(target.objectUrl);
                            target.objectUrl = null;
                            target.applied = staticSrc;
                            delete img.dataset.renderUrl;
                            img.style.visibility = '';
                            target.status.textContent = 'Showing the saved graph.';
                        } else {
                            target.status.textContent = 'Graph could not be loaded. Change an option to retry.';
                        }
                    }
                } finally {
                    target.loading = null;
                    if (target.wanted === target.applied) {
                        img.style.visibility = '';
                        img.removeAttribute('aria-busy');
                        target.status.textContent = '';
                    }
                }
            }
        } finally {
            rendering = false;
        }
    };
    const updateImage = (target) => {
        const { img, staticSrc, info } = target;
        const effective = { ...options,
            annotations: info.measurement.startsWith('CEA2034') ? options.annotations : true,
            dark: document.documentElement.dataset.theme === 'dark',
            colorful: localStorage.getItem('spinorama-graph-colors') === 'color',
        };
        const needsOverlay = info.measurement === 'On Axis' && img.hasAttribute('data-phase-available') && effective.group_delay !== false;
        const needsSurface = info.measurement.endsWith(' 3D');
        const isGlobe = info.measurement.includes(' Globe');
        const defaults = isDefaultOptions(effective);
        const needsDynamic = info.measurement === 'Group Delay' || needsOverlay || needsSurface || isGlobe || !defaults;
        const source = needsDynamic ? buildGraphUrl(info, effective, 1400) : staticSrc;
        target.useSavedPictureOnError = defaults && isGlobe;
        target.fallback = source;
        target.wanted = source;
        target.failed = false;
        const pending = target.wanted !== target.applied || Boolean(target.loading);
        img.style.visibility = pending ? 'hidden' : '';
        img.setAttribute('aria-busy', String(pending));
        target.status.textContent = pending ? 'Loading graph…' : '';
        // Start after this change has updated every image's desired state.
        queueMicrotask(renderNext);
    };
    const apply = () => {
        for (const key of ['trend', 'zones', 'annotations', 'grid', 'legend', 'colorbar']) {
            if (fields[key]) options[key] = fields[key].checked;
        }
        if (fields.smooth) options.smooth = fields.smooth.value;
        if (fields.splrange) options.splrange = fields.splrange.value;
        if (fields.contour_scale) options.contour_scale = fields.contour_scale.value;
        try {
            localStorage.setItem(STORAGE_KEY, JSON.stringify(options));
        } catch {
            // storage unavailable: options last for this page only
        }
        for (const target of targets) {
            updateImage(target);
        }
    };

    if (typeof IntersectionObserver !== 'undefined' && targets.length > 1) {
        const byImage = new Map();
        observer = new IntersectionObserver(entries => {
            for (const entry of entries) {
                if (entry.isIntersecting) {
                    visible.add(entry.target);
                    const target = byImage.get(entry.target);
                    if (target) updateImage(target);
                } else {
                    visible.delete(entry.target);
                }
            }
        });
        for (const target of targets) {
            const cell = target.img;
            byImage.set(cell, target);
            observer.observe(cell);
            target.observed = cell;
        }
    }

    window.addEventListener('spinorama-config-change', () => { applyPlotLayout(); updateGroupDelayVisibility(); targets.forEach(updateImage); });
    bar.addEventListener('change', apply);
    bar.querySelector('[data-action="reset"]')?.addEventListener('click', () => {
        for (const key of ['trend', 'zones', 'annotations', 'grid', 'legend', 'colorbar']) {
            if (fields[key]) fields[key].checked = DEFAULTS[key];
        }
        if (fields.smooth) fields.smooth.value = DEFAULTS.smooth;
        if (fields.splrange) fields.splrange.value = DEFAULTS.splrange;
        if (fields.contour_scale) fields.contour_scale.value = DEFAULTS.contour_scale;
        apply();
    });

    targets.forEach(updateImage);
}

if (typeof document !== 'undefined') {
    if (document.readyState === 'loading') {
        document.addEventListener('DOMContentLoaded', initGraphOptions);
    } else {
        initGraphOptions();
    }
}
