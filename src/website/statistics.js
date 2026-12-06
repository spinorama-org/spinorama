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

import { getMetadata } from './download.js';

// Minimal SVG chart renderer covering the trace/layout subset used by
// this page (histogram, scatter markers/lines, bar, box, violin).
// It replaces the Plotly dependency: charts are static SVG with a
// <title> tooltip per point.
const SVG_NS = 'http://www.w3.org/2000/svg';

function svgEl(name, attrs = {}, text = null) {
    const node = document.createElementNS(SVG_NS, name);
    for (const [key, value] of Object.entries(attrs)) {
        node.setAttribute(key, value);
    }
    if (text !== null) node.textContent = text;
    return node;
}

function fmtTick(v) {
    if (!isFinite(v)) return '';
    const a = Math.abs(v);
    if (a >= 1000) return String(Math.round(v));
    if (a >= 100) return String(parseFloat(v.toFixed(1)));
    if (a >= 1) return String(parseFloat(v.toFixed(2)));
    return String(parseFloat(v.toFixed(3)));
}

function niceScale(min, max, count = 5) {
    if (!isFinite(min) || !isFinite(max) || min === max) {
        min = (min || 0) - 1;
        max = (max || 0) + 1;
    }
    const span = max - min;
    const step0 = span / count;
    const mag = Math.pow(10, Math.floor(Math.log10(step0)));
    const norm = step0 / mag;
    const step = (norm >= 5 ? 10 : norm >= 2 ? 5 : norm >= 1 ? 2 : 1) * mag;
    const lo = Math.floor(min / step) * step;
    const hi = Math.ceil(max / step) * step;
    const ticks = [];
    for (let v = lo; v <= hi + step * 1e-9; v += step) ticks.push(parseFloat(v.toFixed(10)));
    return { lo, hi, ticks };
}

function logScale(min, max) {
    const lo = Math.pow(10, Math.floor(Math.log10(Math.max(min, 1e-9))));
    const hi = Math.pow(10, Math.ceil(Math.log10(Math.max(max, lo * 10))));
    const ticks = [];
    for (let v = lo; v <= hi * 1.0001; v *= 10) ticks.push(v);
    return { lo, hi, ticks };
}

function extent(values, positiveOnly = false) {
    let lo = Infinity;
    let hi = -Infinity;
    for (const v of values) {
        if (typeof v !== 'number' || !isFinite(v)) continue;
        if (positiveOnly && v <= 0) continue;
        if (v < lo) lo = v;
        if (v > hi) hi = v;
    }
    return [lo, hi];
}

function fitsAxis(value, scale) {
    return Number.isFinite(value) && (scale !== 'log' || value > 0);
}

export function newPlot(divname, data, layout) {
    const target = document.getElementById(divname);
    if (!target) return;
    target.innerHTML = '';

    const width = 760;
    const height = layout.height || 400;
    const margin = { l: 58, r: 16, t: 36, b: 72 };
    const plotW = width - margin.l - margin.r;
    const plotH = height - margin.t - margin.b;

    const svg = svgEl('svg', {
        viewBox: `0 0 ${width} ${height}`,
        width: '100%',
        role: 'img',
        style: 'max-width:100%;height:auto;font-family:inherit;',
    });
    const dark = document.documentElement.dataset.theme === 'dark';
    const gridColor = dark ? '#343a46' : '#e5e5e5';
    const axisColor = dark ? '#7c8599' : '#999';
    const textColor = dark ? '#e3e1e9' : '#4a4a4a';
    const fontSize = 11;

    const title = layout.title?.text || '';
    if (title) {
        svg.appendChild(svgEl('text', { x: margin.l, y: 20, 'font-size': 14, 'font-weight': 600, fill: textColor }, title));
    }

    const kinds = new Set(data.map((t) => t.type || 'scatter'));
    const isHistogram = kinds.has('histogram');
    const isDistribution = kinds.has('box') || kinds.has('violin');

    let xTicks = [];
    let drawLegend = [];

    function drawAxes(xScale, yScale, xTickList, yTickList) {
        for (const t of yTickList) {
            const y = yScale(t);
            svg.appendChild(svgEl('line', { x1: margin.l, x2: margin.l + plotW, y1: y, y2: y, stroke: gridColor, 'stroke-width': 1 }));
            svg.appendChild(
                svgEl('text', { x: margin.l - 6, y: y + 4, 'text-anchor': 'end', 'font-size': fontSize, fill: textColor }, fmtTick(t))
            );
        }
        for (const t of xTickList) {
            const x = xScale(t);
            svg.appendChild(
                svgEl('text', { x, y: margin.t + plotH + 16, 'text-anchor': 'middle', 'font-size': fontSize, fill: textColor }, fmtTick(t))
            );
        }
        svg.appendChild(
            svgEl('line', { x1: margin.l, x2: margin.l, y1: margin.t, y2: margin.t + plotH, stroke: axisColor, 'stroke-width': 1 })
        );
        svg.appendChild(
            svgEl('line', {
                x1: margin.l,
                x2: margin.l + plotW,
                y1: margin.t + plotH,
                y2: margin.t + plotH,
                stroke: axisColor,
                'stroke-width': 1,
            })
        );
        const xTitle = typeof layout.xaxis?.title === 'string' ? layout.xaxis.title : '';
        const yTitle = typeof layout.yaxis?.title === 'string' ? layout.yaxis.title : '';
        if (xTitle) {
            svg.appendChild(
                svgEl(
                    'text',
                    { x: margin.l + plotW / 2, y: margin.t + plotH + 34, 'text-anchor': 'middle', 'font-size': 12, fill: textColor },
                    xTitle
                )
            );
        }
        if (yTitle) {
            svg.appendChild(
                svgEl(
                    'text',
                    {
                        x: 14,
                        y: margin.t + plotH / 2,
                        'text-anchor': 'middle',
                        'font-size': 12,
                        fill: textColor,
                        transform: `rotate(-90 14 ${margin.t + plotH / 2})`,
                    },
                    yTitle
                )
            );
        }
    }

    function makeScale(axisLayout, values, rangeLo, rangeHi, forceZero = false) {
        const isLog = axisLayout?.type === 'log';
        let [lo, hi] = axisLayout?.range ? [...axisLayout.range] : extent(values, isLog);
        if (forceZero && !isLog) lo = Math.min(lo, 0);
        const scaled = isLog ? logScale(lo, hi) : niceScale(axisLayout?.range ? lo : lo, axisLayout?.range ? hi : hi);
        if (axisLayout?.range && !isLog) {
            scaled.lo = lo;
            scaled.hi = hi;
            scaled.ticks = niceScale(lo, hi).ticks.filter((t) => t >= lo && t <= hi);
        }
        const domain = isLog ? [Math.log10(scaled.lo), Math.log10(scaled.hi)] : [scaled.lo, scaled.hi];
        const scale = (v) => {
            const x = isLog ? Math.log10(Math.max(v, 1e-12)) : v;
            return rangeLo + ((x - domain[0]) / (domain[1] - domain[0])) * (rangeHi - rangeLo);
        };
        return { scale, ticks: scaled.ticks, lo: scaled.lo, hi: scaled.hi };
    }

    if (isHistogram) {
        const allX = data.flatMap((t) => t.x || []);
        const [dataLo, dataHi] = layout.xaxis?.range ?? extent(allX);
        const first = data[0] || {};
        const start = first.xbins?.start ?? dataLo;
        const end = first.xbins?.end ?? (dataHi === dataLo ? dataHi + Math.max(Math.abs(dataLo), 1) * 0.01 : dataHi);
        const binSize = first.xbins?.size;
        const requestedCount = first.nbinsx ?? 20;
        if (!Number.isFinite(dataLo) || !Number.isFinite(dataHi)) {
            target.textContent = 'No samples match these filters.';
            return;
        }
        if (!Number.isInteger(requestedCount) || requestedCount < 1 || requestedCount > 200) {
            target.textContent = 'Enter a whole number between 1 and 200 bins.';
            return;
        }
        if (binSize != null && (!Number.isFinite(binSize) || binSize <= 0)) {
            target.textContent = 'Bin width must be positive.';
            return;
        }
        const span = end - start;
        if (!Number.isFinite(span) || span <= 0) {
            target.textContent = 'The last bin edge must be above the first.';
            return;
        }
        const count = binSize == null ? requestedCount : Math.ceil(span / binSize);
        if (count < 1 || count > 200) {
            target.textContent = 'Choose between 1 and 200 histogram bins.';
            return;
        }
        const width = binSize ?? span / count;
        const binEdges = Array.from({ length: count }, (_, i) => start + i * width);
        binEdges.push(end);
        const counts = data.map((trace) => {
            const bins = Array.from({ length: binEdges.length - 1 }, () => 0);
            for (const v of trace.x || []) {
                if (typeof v !== 'number' || !isFinite(v) || v < binEdges[0] || v > binEdges[binEdges.length - 1]) continue;
                let idx = binEdges.findIndex((e, i) => i > 0 && v <= e) - 1;
                if (idx < 0) idx = 0;
                bins[Math.min(idx, bins.length - 1)]++;
            }
            return bins;
        });
        const maxCount = Math.max(1, ...counts.flat());
        const xs = makeScale({ range: [binEdges[0], binEdges[binEdges.length - 1]] }, [], margin.l, margin.l + plotW);
        const ys = makeScale(null, [0, maxCount], margin.t + plotH, margin.t, true);
        drawAxes(xs.scale, ys.scale, xs.ticks, ys.ticks);
        data.forEach((trace, ti) => {
            const color = trace.marker?.color || '#1f77b4';
            counts[ti].forEach((count, bi) => {
                if (count === 0) return;
                const x0 = xs.scale(binEdges[bi]);
                const x1 = xs.scale(binEdges[bi + 1]);
                const y0 = ys.scale(count);
                const rect = svgEl('rect', {
                    x: x0 + 0.5,
                    y: y0,
                    width: Math.max(x1 - x0 - 1, 1),
                    height: margin.t + plotH - y0,
                    fill: color,
                    'fill-opacity': trace.opacity ?? 0.6,
                });
                const lowerBracket = bi === 0 ? '[' : '(';
                rect.appendChild(svgEl('title', {}, `${trace.name || ''}: ${count} in ${lowerBracket}${fmtTick(binEdges[bi])}, ${fmtTick(binEdges[bi + 1])}]`));
                svg.appendChild(rect);
            });
            if (trace.name) drawLegend.push({ name: trace.name, color });
        });
        xTicks = xs.ticks;
    } else if (isDistribution) {
        const allY = data.flatMap((t) => (t.y || []).filter((v) => typeof v === 'number' && isFinite(v)));
        const ys = makeScale(layout.yaxis, allY, margin.t + plotH, margin.t);
        const catW = plotW / Math.max(data.length, 1);
        const xs = (i) => margin.l + catW * (i + 0.5);
        drawAxes(() => 0, ys.scale, [], ys.ticks);
        data.forEach((trace, ti) => {
            const values = (trace.y || []).filter((v) => typeof v === 'number' && isFinite(v)).sort((a, b) => a - b);
            if (values.length === 0) return;
            const color = trace.marker?.color || '#1f77b4';
            const cx = xs(ti);
            const quantile = (q) => values[Math.min(values.length - 1, Math.floor(q * values.length))];
            if (trace.type === 'violin') {
                const mean = values.reduce((a, b) => a + b, 0) / values.length;
                const sd = Math.sqrt(values.reduce((a, b) => a + (b - mean) ** 2, 0) / values.length) || 1;
                const bw = Math.max(1.06 * sd * Math.pow(values.length, -0.2), (values[values.length - 1] - values[0]) / 50 || 1);
                const pts = [];
                let maxD = 0;
                for (let i = 0; i <= 40; i++) {
                    const v = values[0] + ((values[values.length - 1] - values[0]) * i) / 40;
                    let d = 0;
                    for (const u of values) d += Math.exp(-0.5 * ((v - u) / bw) ** 2);
                    pts.push([v, d]);
                    if (d > maxD) maxD = d;
                }
                const half = catW * 0.42;
                const left = pts.map(([v, d]) => `${cx - (d / maxD) * half},${ys.scale(v)}`).join(' ');
                const right = pts
                    .slice()
                    .reverse()
                    .map(([v, d]) => `${cx + (d / maxD) * half},${ys.scale(v)}`)
                    .join(' ');
                svg.appendChild(svgEl('polygon', { points: `${left} ${right}`, fill: color, 'fill-opacity': 0.5, stroke: color }));
            } else {
                const q1 = quantile(0.25);
                const med = quantile(0.5);
                const q3 = quantile(0.75);
                const w = catW * 0.5;
                svg.appendChild(
                    svgEl('line', { x1: cx, x2: cx, y1: ys.scale(values[0]), y2: ys.scale(values[values.length - 1]), stroke: color })
                );
                svg.appendChild(
                    svgEl('rect', {
                        x: cx - w / 2,
                        y: ys.scale(q3),
                        width: w,
                        height: Math.max(ys.scale(q1) - ys.scale(q3), 1),
                        fill: color,
                        'fill-opacity': 0.5,
                        stroke: color,
                    })
                );
                svg.appendChild(svgEl('line', { x1: cx - w / 2, x2: cx + w / 2, y1: ys.scale(med), y2: ys.scale(med), stroke: color, 'stroke-width': 2 }));
            }
            svg.appendChild(
                svgEl('text', { x: cx, y: margin.t + plotH + 16, 'text-anchor': 'middle', 'font-size': fontSize, fill: textColor }, trace.name || '')
            );
        });
    } else {
        const allX = data.flatMap((t) => t.x || []);
        const allY = data.flatMap((t) => t.y || []);
        const hasBar = kinds.has('bar');
        const xs = makeScale(layout.xaxis, allX, margin.l, margin.l + plotW);
        const ys = makeScale(layout.yaxis, allY, margin.t + plotH, margin.t, hasBar);
        drawAxes(xs.scale, ys.scale, xs.ticks, ys.ticks);
        xTicks = xs.ticks;
        for (const trace of data) {
            const color = trace.marker?.color || trace.line?.color || '#1f77b4';
            if (trace.name) drawLegend.push({ name: trace.name, color });
            if (trace.type === 'bar') {
                const sortedX = [...new Set(trace.x || [])].sort((a, b) => a - b);
                let minGap = plotW / 20;
                for (let i = 1; i < sortedX.length; i++) minGap = Math.min(minGap, Math.abs(xs.scale(sortedX[i]) - xs.scale(sortedX[i - 1])));
                const w = Math.max(minGap * 0.8, 2);
                (trace.x || []).forEach((xv, i) => {
                    const yv = trace.y?.[i];
                    if (!isFinite(xv) || !isFinite(yv)) return;
                    const y0 = ys.scale(Math.max(yv, 0));
                    const rect = svgEl('rect', {
                        x: xs.scale(xv) - w / 2,
                        y: y0,
                        width: w,
                        height: Math.max(margin.t + plotH - y0, 0),
                        fill: color,
                        'fill-opacity': trace.opacity ?? 0.8,
                    });
                    rect.appendChild(svgEl('title', {}, `${trace.text?.[i] || trace.name || ''}: ${fmtTick(xv)}, ${fmtTick(yv)}`));
                    svg.appendChild(rect);
                });
                continue;
            }
            const mode = trace.mode || 'lines';
            if (mode.includes('lines')) {
                const pts = (trace.x || [])
                    .map((xv, i) => [xv, trace.y?.[i]])
                    .filter(([xv, yv]) => isFinite(xv) && isFinite(yv) && (!layout.xaxis || layout.xaxis.type !== 'log' || xv > 0))
                    .map(([xv, yv]) => `${xs.scale(xv)},${ys.scale(yv)}`)
                    .join(' ');
                if (pts) {
                    svg.appendChild(
                        svgEl('polyline', {
                            points: pts,
                            fill: 'none',
                            stroke: trace.line?.color || color,
                            'stroke-width': trace.line?.width || 1.5,
                            'stroke-dasharray': trace.line?.dash === 'dash' ? '6 4' : trace.line?.dash === 'dot' ? '2 3' : 'none',
                        })
                    );
                }
            }
            if (mode.includes('markers')) {
                const r = (trace.marker?.size || 8) / 2;
                (trace.x || []).forEach((xv, i) => {
                    const yv = trace.y?.[i];
                    if (!isFinite(xv) || !isFinite(yv)) return;
                    if (layout.xaxis?.type === 'log' && xv <= 0) return;
                    const circle = svgEl('circle', {
                        cx: xs.scale(xv),
                        cy: ys.scale(yv),
                        r,
                        fill: color,
                        'fill-opacity': trace.opacity ?? 0.8,
                        stroke: trace.marker?.line?.color || 'none',
                        'stroke-width': trace.marker?.line?.width || 0,
                    });
                    circle.appendChild(svgEl('title', {}, `${trace.text?.[i] || trace.name || ''}: ${fmtTick(xv)}, ${fmtTick(yv)}`));
                    svg.appendChild(circle);
                });
            }
        }
    }

    if (!isDistribution && drawLegend.length > 0) {
        const maxEntries = 24;
        const visibleEntries = drawLegend.slice(0, maxEntries);
        let lx = margin.l;
        let ly = margin.t + plotH + 54;
        for (const entry of visibleEntries) {
            const w = 18 + entry.name.length * 6.5 + 16;
            if (lx + w > width - margin.r && lx > margin.l) {
                lx = margin.l;
                ly += 16;
            }
            svg.appendChild(svgEl('rect', { x: lx, y: ly - 9, width: 12, height: 12, fill: entry.color, 'fill-opacity': 0.8 }));
            svg.appendChild(svgEl('text', { x: lx + 16, y: ly + 2, 'font-size': fontSize, fill: textColor }, entry.name));
            lx += w;
        }
        const totalHeight = Math.max(height, ly + 26);
        svg.setAttribute('viewBox', `0 0 ${width} ${totalHeight}`);
        svg.appendChild(
            svgEl(
                'text',
                { x: width - margin.r, y: totalHeight - 6, 'text-anchor': 'end', 'font-size': 9, fill: axisColor },
                'Data: spinorama.org · CC BY-NC-SA 4.0'
            )
        );
    } else {
        svg.appendChild(
            svgEl(
                'text',
                { x: width - margin.r, y: height - 6, 'text-anchor': 'end', 'font-size': 9, fill: axisColor },
                'Data: spinorama.org · CC BY-NC-SA 4.0'
            )
        );
    }

    target.appendChild(svg);
    return xTicks;
}

getMetadata()
    .then((metadata) => {
        function plotScoreDistribution(scores, scoresEQ) {
            const traceScores = {
                x: scores,
                type: 'histogram',
                opacity: 0.5,
                marker: {
                    color: 'blue',
                },
                name: 'Score',
            };
            const traceScoresEQ = {
                x: scoresEQ,
                type: 'histogram',
                opacity: 0.5,
                marker: {
                    color: 'orange',
                },
                name: 'Score w/EQ',
            };
            const data = [traceScores, traceScoresEQ];
            const layout = {
                autosize: true,
                height: 280,
                title: { text: 'Distribution of scores' },
                xaxis: {
                    title: 'Score',
                    range: [0, 10],
                },
                yaxis: { title: 'Count', nticks: 5 },
                barmode: 'overlay',
                legend: {
                    orientation: 'h',
                    y: -0.2,
                },
                margin: { l: 50, r: 20, t: 40, b: 40 },
            };
            newPlot('visScoreDistribution', data, layout, { responsive: true });
        }

        function plotScoreDistributionWsub(scores, scoresEQ) {
            const traceScores = {
                x: scores,
                type: 'histogram',
                opacity: 0.5,
                marker: {
                    color: 'blue',
                },
                name: 'Score w/Sub',
            };
            const traceScoresEQ = {
                x: scoresEQ,
                type: 'histogram',
                opacity: 0.5,
                marker: {
                    color: 'orange',
                },
                name: 'Score w/Sub+w/EQ',
            };
            const data = [traceScores, traceScoresEQ];
            const layout = {
                autosize: true,
                height: 280,
                title: { text: 'Distribution of scores with a perfect subwoofer' },
                xaxis: {
                    title: 'Score',
                    range: [0, 10],
                },
                yaxis: {
                    title: 'Count',
                    nticks: 5,
                },
                barmode: 'overlay',
                legend: {
                    orientation: 'h',
                    y: -0.2,
                },
                margin: { l: 50, r: 20, t: 40, b: 40 },
            };
            newPlot('visScoreDistributionWsub', data, layout, { responsive: true });
        }

        function computeParetoFrontier(points, maximize) {
            const direction = maximize ? 1 : -1;
            const sorted = [...points].sort((a, b) => a.x - b.x || direction * (b.y - a.y));
            const frontier = [];
            for (const point of sorted) {
                const group = frontier[frontier.length - 1];
                const previous = group?.[0];
                if (!previous || direction * (point.y - previous.y) > 0) {
                    frontier.push([point]);
                } else if (point.x === previous.x && point.y === previous.y) {
                    group.push(point);
                }
            }
            return frontier;
        }

        function computeLinearRegression(xValues, yValues, options = {}) {
            const { logX = false, logY = false } = options;
            const [minX, maxX] = extent(xValues);
            if (!(maxX > minX)) return null;
            const scaledX = logX ? xValues.map(Math.log10) : xValues;
            const scaledY = logY ? yValues.map(Math.log10) : yValues;
            const meanX = scaledX.reduce((sum, x) => sum + x, 0) / scaledX.length;
            const meanY = scaledY.reduce((sum, y) => sum + y, 0) / scaledY.length;
            const variance = scaledX.reduce((sum, x) => sum + (x - meanX) ** 2, 0);
            if (variance === 0) return null;
            const covariance = scaledX.reduce((sum, x, i) => sum + (x - meanX) * (scaledY[i] - meanY), 0);
            const slope = covariance / variance;
            return {
                x: [minX, maxX],
                y: [minX, maxX].map((x) => {
                    const position = logX ? Math.log10(x) : x;
                    const y = meanY + slope * (position - meanX);
                    return logY ? 10 ** y : y;
                }),
            };
        }

        function plotValueChart(prices, scores, names, divname, options = {}) {
            const {
                metricLabel = 'Preference Score',
                priceScale = 'log',
                showTrend = false,
            } = options;
            const points = prices.map((x, i) => ({ x, y: scores[i], name: names[i] }));
            const pareto = computeParetoFrontier(points.filter((p) => p.x > 0 && p.y > 0), true);
            const paretoSet = new Set(pareto.flat());
            const rest = points.filter((point) => !paretoSet.has(point));

            const nonPareto = {
                x: rest.map((p) => p.x),
                y: rest.map((p) => p.y),
                mode: 'markers',
                type: 'scatter',
                name: 'Other speakers',
                text: rest.map((p) => p.name),
                marker: {
                    size: 8,
                    color: 'rgba(100, 100, 100, 0.5)',
                },
            };

            const paretoTrace = {
                x: pareto.map(([p]) => p.x),
                y: pareto.map(([p]) => p.y),
                mode: 'markers',
                type: 'scatter',
                name: 'Best Value (Pareto)',
                text: pareto.map((group) => group.map((p) => p.name).sort().join(', ')),
                marker: {
                    size: 12,
                    color: 'red',
                    line: {
                        color: 'darkred',
                        width: 2,
                    },
                },
            };

            const paretoLine = {
                x: paretoTrace.x,
                y: paretoTrace.y,
                mode: 'lines',
                type: 'scatter',
                name: 'Pareto Frontier',
                line: {
                    color: 'red',
                    width: 2,
                    dash: 'dash',
                },
                hoverinfo: 'skip',
            };

            const data = [nonPareto, paretoTrace, paretoLine];
            if (showTrend && prices.length >= 2) {
                const regression = computeLinearRegression(prices, scores, {
                    logX: priceScale === 'log',
                    logY: false,
                });
                if (regression) {
                    data.push({
                        x: regression.x,
                        y: regression.y,
                        mode: 'lines',
                        type: 'scatter',
                        name: 'Trend Line',
                        line: {
                            color: document.documentElement.dataset.theme === 'dark' ? '#cbd5e1' : 'black',
                            width: 2,
                            dash: 'dot',
                        },
                        hoverinfo: 'skip',
                    });
                }
            }
            const layout = {
                autosize: true,
                title: { text: `Value Chart: Price vs ${metricLabel}` },
                xaxis: {
                    title: 'Price (USD, each)',
                    type: priceScale,
                },
                yaxis: {
                    title: metricLabel,
                    range: [0, 10],
                },
                legend: {
                    orientation: 'h',
                    y: -0.2,
                },
                hovermode: 'closest',
                margin: { l: 50, r: 20, t: 40, b: 40 },
            };
            newPlot(divname, data, layout, { responsive: true });
        }

        function plotParameters(name, title, param, scores, names, divname) {
            const trace = {
                x: scores,
                y: param,
                mode: 'markers',
                type: 'scatter',
                name: name,
                text: names,
            };
            const data = [trace];
            const layout = {
                autosize: true,
                title: { text: title },
                legend: {
                    orientation: 'h',
                    y: -0.2,
                },
                xaxis: {
                    title: 'Score',
                },
                yaxis: {
                    title: name,
                },
                margin: { l: 50, r: 20, t: 40, b: 40 },
            };
            newPlot(divname, data, layout, { responsive: true });
        }

        function getFilterFromURL() {
            const params = new URLSearchParams(window.location.search);
            return {
                brand: params.get('brand') || '',
                shape: params.get('shape') || '',
                power: params.get('power') || '',
                quality: qualityFilter(params.get('quality') || ''),
                priceMin: parseFloat(params.get('priceMin')) || 0,
                priceMax: parseFloat(params.get('priceMax')) || Infinity,
                scoreMin: parseFloat(params.get('scoreMin')) || 0,
                scoreMax: parseFloat(params.get('scoreMax')) || 10,
            };
        }

        function qualityFilter(value) {
            return value.split(',').map((quality) => quality.trim().toLowerCase()).filter(Boolean);
        }

        function matchesFilter(speaker, filter) {
            const categories = [
                [filter.brand, speaker.brand],
                [filter.shape, speaker.shape],
                [filter.power, speaker.type],
            ];
            if (categories.some(([wanted, actual]) => wanted && wanted.toLowerCase() !== actual?.toLowerCase())) return false;
            const quality = getFieldValue(speaker, 'quality');
            return filter.quality.length === 0 || filter.quality.includes(quality?.toLowerCase());
        }

        function stats() {
            const filter = getFilterFromURL();
            const paretoMetricEl = document.getElementById('paretoMetric');
            const paretoScaleEl = document.getElementById('paretoScale');
            const paretoPriceMaxEl = document.getElementById('paretoPriceMax');
            const paretoScoreMinEl = document.getElementById('paretoScoreMin');
            const paretoTrendEl = document.getElementById('paretoTrend');
            const paretoMetric = paretoMetricEl?.value || 'score';
            const paretoMetricLabel = paretoMetricEl?.selectedOptions?.[0]?.text || 'Preference Score';
            const paretoScale = paretoScaleEl?.value || 'log';
            const uiPriceMax = paretoPriceMaxEl && paretoPriceMaxEl.value !== '' ? parseFloat(paretoPriceMaxEl.value) : NaN;
            const uiScoreMin = paretoScoreMinEl && paretoScoreMinEl.value !== '' ? parseFloat(paretoScoreMinEl.value) : NaN;
            const effectivePriceMax = Number.isFinite(uiPriceMax) ? Math.min(filter.priceMax, uiPriceMax) : filter.priceMax;
            const effectiveScoreMin = Number.isFinite(uiScoreMin) ? Math.max(filter.scoreMin, uiScoreMin) : filter.scoreMin;
            const scores = [];
            const scoresEQ = [];
            const scoresWsub = [];
            const scoresWsubEQ = [];
            const lfx = [];
            const nbdON = [];
            const nbdPIR = [];
            const smPIR = [];
            const componentNames = [];
            const names = [];
            const prices = [];
            const scoresForPrice = [];
            metadata.forEach((value) => {
                if (!matchesFilter(value, filter)) {
                    return;
                }
                const fullName = value.brand + ' ' + value.model;
                if (
                    value.measurements &&
                    value.measurements[value.default_measurement] &&
                    value.measurements[value.default_measurement].pref_rating &&
                    value.measurements[value.default_measurement].pref_rating.pref_score
                ) {
                    // gather various scores
                    scores.push(value.measurements[value.default_measurement].pref_rating.pref_score);
                    scoresWsub.push(value.measurements[value.default_measurement].pref_rating.pref_score_wsub);
                    // components of the score
                    lfx.push(value.measurements[value.default_measurement].pref_rating.lfx_hz);
                    nbdON.push(value.measurements[value.default_measurement].pref_rating.nbd_on_axis);
                    nbdPIR.push(value.measurements[value.default_measurement].pref_rating.nbd_pred_in_room);
                    smPIR.push(value.measurements[value.default_measurement].pref_rating.sm_pred_in_room);
                    componentNames.push(fullName);
                }
                const priceVal = getFieldValue(value, 'price');
                const paretoScore = getFieldValue(value, paretoMetric);
                if (
                    priceVal !== null &&
                    priceVal > 0 &&
                    paretoScore !== null &&
                    priceVal >= filter.priceMin &&
                    priceVal <= effectivePriceMax &&
                    paretoScore >= effectiveScoreMin &&
                    paretoScore <= filter.scoreMax
                ) {
                    prices.push(priceVal);
                    names.push(fullName);
                    scoresForPrice.push(paretoScore);
                }
                if (
                    value.measurements &&
                    value.measurements[value.default_measurement] &&
                    value.measurements[value.default_measurement].pref_rating_eq &&
                    value.measurements[value.default_measurement].pref_rating_eq.pref_score
                ) {
                    // gather various scores
                    scoresEQ.push(value.measurements[value.default_measurement].pref_rating_eq.pref_score);
                    scoresWsubEQ.push(value.measurements[value.default_measurement].pref_rating_eq.pref_score_wsub);
                }
            });
            // console.log('found ' + scores.length + ' scores')
            plotScoreDistribution(scores, scoresEQ);
            plotScoreDistributionWsub(scoresWsub, scoresWsubEQ);
            plotValueChart(prices, scoresForPrice, names, 'visValueChart', {
                metricLabel: paretoMetricLabel,
                priceScale: paretoScale,
                showTrend: Boolean(paretoTrendEl?.checked),
            });
            plotParameters('LFX (Hz)', 'Low Frequency eXtension (LFX) v.s. Score', lfx, scores, componentNames, 'visDistributionLfxHz');
            plotParameters(
                'NBD ON',
                'Narrow Bandwidth On Axis (NBD ON) v.s. Score',
                nbdON,
                scores,
                componentNames,
                'visDistributionNbdOn'
            );
            plotParameters(
                'NBD PIR',
                'Narrow Bandwidth Predicted In Room (NBD PIR) v.s. Score',
                nbdPIR,
                scores,
                componentNames,
                'visDistributionNbdPir'
            );
            plotParameters(
                'SM PIR',
                'Smoothness Predicted In Room (SM PIR) v.s. Score',
                smPIR,
                scores,
                componentNames,
                'visDistributionSmPir'
            );
        }

        function getFieldValue(speaker, field) {
            const msr = speaker.measurements?.[speaker.default_measurement];
            switch (field) {
                case 'brand':
                    return speaker.brand;
                case 'model':
                    return speaker.model;
                case 'price': {
                    if (!speaker.price || speaker.price === '') return null;
                    let price = parseFloat(speaker.price);
                    if (isNaN(price)) return null;
                    return !speaker.amount || speaker.amount === 'pair' ? price / 2 : price;
                }
                case 'type':
                    return speaker.type;
                case 'shape':
                    return speaker.shape;
                case 'score':
                    return msr?.pref_rating?.pref_score ?? null;
                case 'scoreWsub':
                    return msr?.pref_rating?.pref_score_wsub ?? null;
                case 'scoreEQ':
                    return msr?.pref_rating_eq?.pref_score ?? null;
                case 'scoreEQWsub':
                    return msr?.pref_rating_eq?.pref_score_wsub ?? null;
                case 'lfx':
                    return msr?.pref_rating?.lfx_hz ?? null;
                case 'sensitivity':
                    return (msr?.computed_sensitivity ?? msr?.sensitivity)?.computed ?? null;
                case 'impedance':
                    return msr?.specifications?.impedance ? parseInt(msr.specifications.impedance) : null;
                case 'weight':
                    return msr?.specifications?.weight ? parseFloat(msr.specifications.weight) : null;
                case 'width':
                    return msr?.specifications?.size?.width ? parseInt(msr.specifications.size.width) : null;
                case 'height':
                    return msr?.specifications?.size?.height ? parseInt(msr.specifications.size.height) : null;
                case 'depth':
                    return msr?.specifications?.size?.depth ? parseInt(msr.specifications.size.depth) : null;
                case 'f3':
                    return msr?.estimates?.ref_3dB ? parseFloat(msr.estimates.ref_3dB) : null;
                case 'f6':
                    return msr?.estimates?.ref_6dB ? parseFloat(msr.estimates.ref_6dB) : null;
                case 'bandwidth':
                    return msr?.estimates?.ref_band ? parseFloat(msr.estimates.ref_band) : null;
                case 'quality':
                    return msr?.quality ?? null;
                default:
                    return null;
            }
        }

        const filterControls = [
            ['brand', 'filterBrand', 'brand'],
            ['shape', 'filterShape', 'shape'],
            ['power', 'filterPower', 'type'],
            ['quality', 'filterQuality', 'quality'],
        ];
        const chartControls = [
            ...filterControls,
            ...['chartType', 'xAxis', 'yAxis', 'xScale', 'yScale', 'colorBy', 'numBins', 'binSize', 'binStart',
                'binEnd', 'showTrendLine', 'showParetoCurve'].map((id) => [id, id]),
        ];

        function addOption(select, value) {
            const option = document.createElement('option');
            option.value = value;
            option.textContent = value;
            select.add(option);
        }

        function populateFilterOptions() {
            for (const [, id, field] of filterControls) {
                const select = document.getElementById(id);
                const existing = new Set(Array.from(select.options, (option) => option.value));
                const values = new Set();
                metadata.forEach((speaker) => {
                    const value = getFieldValue(speaker, field);
                    if (value) values.add(value);
                });
                for (const value of [...values].sort()) {
                    if (!existing.has(value)) addOption(select, value);
                }
            }
        }

        function restoreCustomControls(params) {
            for (const [key, id, field] of chartControls) {
                const wanted = params.get(key);
                if (wanted === null) continue;
                const control = document.getElementById(id);
                if (control.type === 'checkbox') {
                    control.checked = wanted === 'true';
                } else if (control.tagName === 'SELECT') {
                    const matching = Array.from(control.options).find((option) => field
                        ? option.value.toLowerCase() === wanted.toLowerCase() : option.value === wanted);
                    if (matching) {
                        control.value = matching.value;
                    } else if (field) {
                        addOption(control, wanted);
                        control.value = wanted;
                    }
                } else {
                    control.value = wanted;
                }
            }
            updateHistogramOptions();
        }

        function renderCustomChart() {
            const chartType = document.getElementById('chartType').value;
            const supportsCurves = chartType === 'scatter' || chartType === 'bar';
            const xField = document.getElementById('xAxis').value;
            const yField = document.getElementById('yAxis').value;
            const xScale = supportsCurves ? document.getElementById('xScale').value : 'linear';
            const yScale = chartType === 'histogram' ? 'linear' : document.getElementById('yScale').value;
            const colorField = document.getElementById('colorBy').value;
            const filter = Object.fromEntries(filterControls.map(([key, id]) => [key, document.getElementById(id).value]));
            filter.quality = qualityFilter(filter.quality);
            const showTrendLine = document.getElementById('showTrendLine')?.checked ?? false;
            const showParetoCurve = document.getElementById('showParetoCurve')?.checked ?? false;

            const numberInput = (id) => {
                const input = document.getElementById(id);
                return input.value === '' ? null : input.valueAsNumber;
            };
            const histogramBinCount = numberInput('numBins') ?? 20;
            const histogramOptions = {
                size: numberInput('binSize'),
                start: numberInput('binStart'),
                end: numberInput('binEnd'),
            };

            const data = [];
            const groups = new Map();

            metadata.forEach((speaker) => {
                if (!matchesFilter(speaker, filter)) return;

                const xVal = getFieldValue(speaker, xField);
                const yVal = getFieldValue(speaker, yField);

                if (!fitsAxis(xVal, xScale) || !fitsAxis(yVal, yScale)) return;

                const groupKey = colorField === 'none' ? 'all' : getFieldValue(speaker, colorField) || 'Unknown';

                if (!groups.has(groupKey)) {
                    groups.set(groupKey, { x: [], y: [], text: [] });
                }
                groups.get(groupKey).x.push(xVal);
                groups.get(groupKey).y.push(yVal);
                groups.get(groupKey).text.push(speaker.brand + ' ' + speaker.model);
            });

            if (groups.size === 0) {
                document.getElementById('visCustomChart').textContent = 'No samples match these filters.';
                return;
            }

            const colors = [
                '#1f77b4',
                '#ff7f0e',
                '#2ca02c',
                '#d62728',
                '#9467bd',
                '#8c564b',
                '#e377c2',
                '#7f7f7f',
                '#bcbd22',
                '#17becf',
            ];
            let colorIdx = 0;

            groups.forEach((group, key) => {
                const trace = {
                    x: group.x,
                    y: group.y,
                    text: group.text,
                    name: key === 'all' ? 'All' : key,
                };

                if (chartType === 'scatter') {
                    trace.mode = 'markers';
                    trace.type = 'scatter';
                    trace.marker = { size: 8, color: colors[colorIdx % colors.length] };
                } else if (chartType === 'histogram') {
                    trace.type = 'histogram';
                    trace.marker = { color: colors[colorIdx % colors.length] };
                    trace.nbinsx = histogramBinCount;
                    trace.xbins = histogramOptions;
                } else if (chartType === 'box') {
                    trace.type = 'box';
                    trace.marker = { color: colors[colorIdx % colors.length] };
                } else if (chartType === 'violin') {
                    trace.type = 'violin';
                    trace.marker = { color: colors[colorIdx % colors.length] };
                } else if (chartType === 'bar') {
                    trace.type = 'bar';
                    trace.marker = { color: colors[colorIdx % colors.length] };
                }

                data.push(trace);
                colorIdx++;
            });

            if (supportsCurves && (showTrendLine || showParetoCurve)) {
                const allX = Array.from(groups.values()).flatMap((group) => group.x);
                const allY = Array.from(groups.values()).flatMap((group) => group.y);
                if (showTrendLine) {
                    const regression = computeLinearRegression(allX, allY, {
                        logX: xScale === 'log',
                        logY: yScale === 'log',
                    });
                    if (regression) {
                        data.push({
                            x: regression.x,
                            y: regression.y,
                            mode: 'lines',
                            type: 'scatter',
                            name: 'Trend Line',
                            line: {
                                color: 'black',
                                width: 2,
                                dash: 'dot',
                            },
                            hoverinfo: 'skip',
                        });
                    }
                }

                if (showParetoCurve) {
                    const points = allX.map((x, i) => ({ x, y: allY[i] }));
                    for (const [maximize, name, color] of [
                        [true, 'Pareto (Best Value)', 'red'],
                        [false, 'Pareto (Worst Value)', 'gray'],
                    ]) {
                        const frontier = computeParetoFrontier(points, maximize);
                        data.push({
                            x: frontier.map(([p]) => p.x),
                            y: frontier.map(([p]) => p.y),
                            mode: 'lines',
                            type: 'scatter',
                            name,
                            line: {
                                color,
                                width: 2,
                                dash: 'dash',
                            },
                            hoverinfo: 'skip',
                        });
                    }
                }
            }

            const xLabel = document.getElementById('xAxis').selectedOptions[0].text;
            const yLabel = document.getElementById('yAxis').selectedOptions[0].text;

            const layout = {
                autosize: true,
                title: { text: `Custom Chart: ${yLabel} vs ${xLabel}` },
                xaxis: { title: xLabel, type: xScale },
                yaxis: { title: chartType === 'histogram' ? 'Count' : yLabel, type: yScale },
                legend: { orientation: 'h', y: -0.2 },
                hovermode: 'closest',
                margin: { l: 50, r: 20, t: 40, b: 40 },
            };

            if (chartType === 'histogram') {
                layout.barmode = 'overlay';
            }

            newPlot('visCustomChart', data, layout, { responsive: true });
        }

        function updateHistogramOptions() {
            const chartType = document.getElementById('chartType').value;
            const histOptions = document.getElementById('histogramOptions');
            const curveOptions = document.getElementById('curveOptions');
            if (chartType === 'histogram') {
                histOptions.style.display = 'flex';
            } else {
                histOptions.style.display = 'none';
            }
            if (chartType === 'scatter' || chartType === 'bar') {
                curveOptions.style.display = 'flex';
            } else {
                curveOptions.style.display = 'none';
            }
        }

        const statisticsTabs = Array.from(document.querySelectorAll('#navtab [data-statistics-view]'));
        const fixedChartLinks = Array.from(document.querySelectorAll('[data-statistics-plot]'));

        function statisticsViewUrl(view) {
            const url = new URL(window.location.href);
            if (view === 'value') url.searchParams.delete('view');
            else url.searchParams.set('view', view);
            url.searchParams.delete('subwoofer');
            url.searchParams.delete('component');
            return url;
        }

        function updateFixedChartLinks() {
            for (const link of fixedChartLinks) {
                const { component, subwoofer } = link.dataset;
                const url = statisticsViewUrl(component ? 'components' : 'distribution');
                if (component) url.searchParams.set('component', component);
                else url.searchParams.set('subwoofer', subwoofer);
                link.href = url;
            }
        }

        function scrollToFixedChart(link) {
            document.getElementById(link.dataset.statisticsPlot)?.scrollIntoView({ block: 'nearest' });
        }

        function renderAndShareCustomChart() {
            renderCustomChart();
            const url = statisticsViewUrl('custom');
            for (const [key, id] of chartControls) {
                const control = document.getElementById(id);
                let value = control.value;
                if (control.type === 'checkbox') value = control.checked ? 'true' : '';
                if (control.type === 'number' && Number.isFinite(control.valueAsNumber)) value = String(control.valueAsNumber);
                if (value === '') url.searchParams.delete(key);
                else url.searchParams.set(key, value);
            }
            window.history.replaceState(window.history.state, '', url);
            updateFixedChartLinks();
        }

        function resetCustomChart() {
            for (const [, id] of chartControls) {
                const control = document.getElementById(id);
                if (control.type === 'checkbox') {
                    control.checked = control.defaultChecked;
                } else if (control.tagName === 'SELECT') {
                    control.selectedIndex = Math.max(0, Array.from(control.options).findIndex((option) => option.defaultSelected));
                } else {
                    control.value = control.defaultValue;
                }
            }
            updateHistogramOptions();
            renderAndShareCustomChart();
        }

        populateFilterOptions();
        for (const id of ['paretoMetric', 'paretoScale', 'paretoPriceMax', 'paretoScoreMin', 'paretoTrend']) {
            document.getElementById(id)?.addEventListener('change', stats);
        }
        document.getElementById('chartType')?.addEventListener('change', updateHistogramOptions);
        document.getElementById('renderCustomChart')?.addEventListener('click', renderAndShareCustomChart);
        document.getElementById('resetCustomChart')?.addEventListener('click', resetCustomChart);
        const params = new URLSearchParams(window.location.search);
        const view = params.get('view');
        statisticsTabs.find((tab) => tab.dataset.statisticsView === view)?.click();
        if (view === 'custom') {
            restoreCustomControls(params);
            renderCustomChart();
        }
        stats();
        updateFixedChartLinks();
        const linkedChart = fixedChartLinks.find(({ dataset }) =>
            (view === 'distribution' && dataset.subwoofer === params.get('subwoofer'))
            || (view === 'components' && dataset.component === params.get('component')));
        if (linkedChart) scrollToFixedChart(linkedChart);

        for (const tab of statisticsTabs) {
            const destination = tab.dataset.statisticsView;
            if (destination === 'custom') {
                tab.addEventListener('click', renderAndShareCustomChart);
                continue;
            }
            tab.addEventListener('click', () => {
                const previous = new URLSearchParams(window.location.search).get('view');
                window.history.replaceState(window.history.state, '', statisticsViewUrl(destination));
                if (previous === 'custom') stats();
                updateFixedChartLinks();
            });
        }
        for (const link of fixedChartLinks) {
            link.addEventListener('click', (event) => {
                if (event.button !== 0 || event.ctrlKey || event.metaKey || event.shiftKey || event.altKey) return;
                event.preventDefault();
                window.history.replaceState(window.history.state, '', link.href);
                scrollToFixedChart(link);
            });
        }
    })
    .catch((err) => console.log(err.message));
