// Browser plots for measurements that the public API can distribute.

const PLOTLY_SRC = '/js3rd/plotly-VERSION.min.js';
const figures = new Map();
let plotlyReady;

function loadPlotly() {
    if (window.Plotly) return Promise.resolve(window.Plotly);
    plotlyReady ??= new Promise((resolve, reject) => {
        const script = document.createElement('script');
        script.src = PLOTLY_SRC;
        script.onload = () => resolve(window.Plotly);
        script.onerror = () => {
            plotlyReady = undefined;
            script.remove();
            reject(new Error('Could not load Plotly'));
        };
        document.head.append(script);
    });
    return plotlyReady;
}

export function measurementUrl({ speaker, version, measurement, kind }) {
    if (kind === 'speaker-overview' || version === 'filters') return null;
    const type = kind === 'headphone' ? 'headphone' : 'speaker';
    const eq = type === 'headphone' && /^(.*)_eq_(autoeq_flat|autoeq_score)$/.exec(version);
    const path = [type, speaker, 'version', eq ? eq[1] : version, 'measurements', measurement];
    return '/v1/' + path.map(encodeURIComponent).join('/') + (eq ? '?eq=' + eq[2] : '');
}

async function getFigure(url) {
    if (!url) return null;
    if (!figures.has(url)) {
        if (figures.size >= 40) figures.delete(figures.keys().next().value);
        figures.set(url, fetch(url)
            .then(response => response.ok ? response.json() : null)
            .then(figure => Array.isArray(figure?.data) ? figure : null)
            .catch(() => null)
            .then(figure => {
                if (!figure) figures.delete(url);
                return figure;
            }));
    }
    return figures.get(url);
}

function addCredit(element, metadata) {
    const credit = document.createElement('small');
    credit.className = 'is-size-7';
    const label = metadata.attribution || metadata.origin;
    if (metadata.source_url?.startsWith('https://')) {
        const source = document.createElement('a');
        source.href = metadata.source_url;
        source.textContent = label;
        credit.append(source);
    } else {
        credit.textContent = label || '';
    }
    if (metadata.license?.startsWith('https://')) {
        const license = document.createElement('a');
        license.href = metadata.license;
        license.rel = 'license';
        license.textContent = 'Measurement licence';
        credit.append(' · ', license);
    }
    element.append(credit);
}

export function purgeMeasurementPlots(container) {
    container.querySelectorAll('.js-plotly-plot').forEach(plot => window.Plotly?.purge(plot));
}

export async function renderMeasurementPlot(element, graphs, options) {
    try {
        const entries = await Promise.all(graphs.map(graph => getFigure(measurementUrl(graph))));
        if (entries.some(figure => !figure) || !element.isConnected) return false;
        const plotly = await loadPlotly();
        if (!element.isConnected) return false;
        const layout = structuredClone(entries[0].layout || {});
        delete layout.width;
        delete layout.height;
        layout.autosize = true;
        layout.showlegend = options.legend;
        layout.margin = { ...layout.margin, autoexpand: true };
        const dark = document.documentElement.dataset.theme === 'dark';
        if (dark) {
            layout.paper_bgcolor = '#181b21';
            layout.plot_bgcolor = '#181b21';
            layout.font = { ...layout.font, color: '#e8ecf2' };
        }
        for (const [axis, config] of Object.entries(layout)) {
            if (/^[xy]axis\d*$/.test(axis)) {
                config.showgrid = options.grid;
                config.automargin = true;
                if (dark) config.gridcolor = '#3c4658';
            }
        }
        if (!options.annotations) layout.annotations = [];
        const isTrend = trace => (trace.name || '').endsWith(' slope');
        const isZone = trace => (trace.name || '').startsWith('recommended ');
        const visible = trace => (options.trend !== false || !isTrend(trace)) &&
            (options.zones !== false || !isZone(trace));
        let traces;
        if (entries.length === 1) {
            traces = structuredClone(entries[0].data.filter(visible));
        } else {
            layout.title = { text: graphs[0].measurement };
            layout.legend = { ...layout.legend, groupclick: 'toggleitem' };
            for (const axis of ['xaxis', 'yaxis', 'yaxis2']) {
                const ranges = entries.map(figure => figure.layout?.[axis]?.range).filter(Array.isArray);
                if (layout[axis] && ranges.length === entries.length) {
                    layout[axis].range = [
                        Math.min(...ranges.map(range => range[0])),
                        Math.max(...ranges.map(range => range[1])),
                    ];
                }
            }
            traces = entries.flatMap((figure, index) => structuredClone(figure.data)
                .filter(trace => visible(trace) && !isZone(trace) && (trace.showlegend !== false || isTrend(trace)))
                .map(trace => {
                    const color = (dark ? ['#8bd0ff', '#ffba85'] : ['#174f81', '#9e401b'])[index];
                    return {
                        ...trace,
                        name: `${graphs[index].speaker} · ${trace.name || graphs[index].measurement}`,
                        legendgroup: String(index),
                        line: { ...trace.line, color, dash: index === 0 ? (trace.line?.dash || 'solid') : 'dot' },
                        marker: { ...trace.marker, color },
                    };
                }));
        }
        purgeMeasurementPlots(element);
        element.replaceChildren();
        const plot = document.createElement('div');
        plot.style.width = '100%';
        plot.style.height = 'clamp(300px, 65vw, 680px)';
        element.append(plot);
        await plotly.newPlot(plot, traces, layout, {
            responsive: true,
            displaylogo: false,
            scrollZoom: false,
            editable: false,
        });
        for (const { metadata } of entries) {
            if (metadata) {
                const line = document.createElement('div');
                addCredit(line, metadata);
                element.append(line);
            }
        }
        return true;
    } catch {
        purgeMeasurementPlots(element);
        element.replaceChildren();
        return false;
    }
}

// Custom settings that require the existing image renderer.
export function hasBrowserPlotOptions(options) {
    return Number(options.smooth || 0) === 0 && !options.splrange &&
        !options.colorful && options.markers_bw !== false &&
        options.phase !== false && options.phase_wrap !== false && options.phase_remove_delay !== false &&
        (options.legend_position || 'default') === 'default' && (options.legend_label || 'default') === 'default' &&
        (options.font_family || 'default') === 'default' && !options.font_color &&
        (options.contour_scale || 'default') === 'default' && options.colorbar !== false &&
        ['fontdelta', 'margin_l', 'margin_r', 'margin_t', 'margin_b', 'legend_x', 'legend_y', 'colorbar_thickness', 'colorbar_length']
            .every(key => Number(options[key] || 0) === 0);
}
