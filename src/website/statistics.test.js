// -*- coding: utf-8 -*-
/*eslint no-undef: "error"*/

import { readFileSync } from 'node:fs';
import { JSDOM } from 'jsdom';
import { describe, it, expect, beforeEach, afterEach, vi } from 'vitest';

// statistics.js fetches metadata at import time; stub the network layer.
vi.mock('./download.js', () => ({
    getMetadata: vi.fn(() => new Promise(() => {})),
}));

import { getMetadata } from './download.js';
import { newPlot } from './statistics.js';

function makeDiv(id) {
    const div = document.createElement('div');
    div.id = id;
    document.body.appendChild(div);
    return div;
}

describe('statistics SVG renderer', () => {
    beforeEach(() => {
        document.body.innerHTML = '';
    });

    it('renders an overlay histogram as SVG rects', () => {
        makeDiv('h');
        newPlot(
            'h',
            [
                { x: [1, 2, 2, 3, 3, 3, 4, 5], type: 'histogram', opacity: 0.5, marker: { color: 'blue' }, name: 'Score' },
                { x: [2, 3, 4, 4, 5, 6], type: 'histogram', opacity: 0.5, marker: { color: 'orange' }, name: 'Score w/EQ' },
            ],
            { height: 280, title: { text: 'Distribution of scores' }, xaxis: { title: 'Score', range: [0, 10] }, yaxis: { title: 'Count' } }
        );
        const svg = document.querySelector('#h svg');
        expect(svg).not.toBeNull();
        expect(svg.querySelectorAll('rect').length).toBeGreaterThan(4);
        expect(svg.textContent).toContain('Distribution of scores');
        expect(svg.textContent).toContain('Score w/EQ');
    });

    it('renders a log-x scatter with markers and a dashed line', () => {
        makeDiv('s');
        newPlot(
            's',
            [
                { x: [100, 500, 2000], y: [3, 5, 7], mode: 'markers', type: 'scatter', name: 'Other speakers', text: ['A', 'B', 'C'], marker: { size: 8, color: 'gray' } },
                { x: [100, 2000], y: [3, 7], mode: 'lines', type: 'scatter', name: 'Pareto Frontier', line: { color: 'red', dash: 'dash' } },
            ],
            { title: { text: 'Value Chart' }, xaxis: { title: 'Price', type: 'log' }, yaxis: { title: 'Score', range: [0, 10] } }
        );
        const svg = document.querySelector('#s svg');
        expect(svg.querySelectorAll('circle').length).toBe(3);
        expect(svg.querySelectorAll('polyline').length).toBe(1);
        expect(svg.textContent).toContain('100');
        expect(svg.textContent).toContain('1000');
    });

    it('renders box and violin distributions', () => {
        makeDiv('d');
        const ys = Array.from({ length: 50 }, (_, i) => i / 5);
        newPlot('d', [{ y: ys, type: 'box', name: 'Boxed', marker: { color: '#1f77b4' } }], { title: { text: 'Box' }, yaxis: { title: 'Score' } });
        let svg = document.querySelector('#d svg');
        expect(svg.querySelectorAll('rect').length).toBeGreaterThan(0);
        expect(svg.textContent).toContain('Boxed');

        makeDiv('v');
        newPlot('v', [{ y: ys, type: 'violin', name: 'Viol', marker: { color: '#ff7f0e' } }], { title: { text: 'Violin' }, yaxis: { title: 'Score' } });
        svg = document.querySelector('#v svg');
        expect(svg.querySelectorAll('polygon').length).toBe(1);
    });

    it('renders bars from zero', () => {
        makeDiv('b');
        newPlot(
            'b',
            [{ x: [1, 2, 3], y: [4, 6, 5], type: 'bar', name: 'Bars', marker: { color: '#2ca02c' } }],
            { title: { text: 'Bars' }, xaxis: { title: 'X' }, yaxis: { title: 'Y' } }
        );
        const svg = document.querySelector('#b svg');
        const rects = svg.querySelectorAll('rect');
        expect(rects.length).toBeGreaterThanOrEqual(3);
    });
});

describe('Statistics charts with the shared catalog fixture', () => {
    let dom;
    let scrolledPlots;

    async function openStatistics(brand, reverse = false, query = '') {
        vi.resetModules();
        const metadata = JSON.parse(readFileSync('./crates/spinorama-native-ui/tests/fixtures/statistics.json', 'utf8'));
        const rows = Object.entries(metadata);
        getMetadata.mockResolvedValueOnce(new Map(reverse ? rows.reverse() : rows));
        dom = new JSDOM(readFileSync('./src/website/statistics.html', 'utf8'), {
            url: `https://www.spinorama.org/statistics.html?brand=${brand}${query}`,
            runScripts: 'outside-only',
        });
        scrolledPlots = [];
        dom.window.HTMLElement.prototype.scrollIntoView = function () {
            scrolledPlots.push(this.id);
        };
        dom.window.eval(readFileSync('./src/website/tabs.js', 'utf8'));
        vi.stubGlobal('window', dom.window);
        vi.stubGlobal('document', dom.window.document);
        await import('./statistics.js');
        await vi.waitFor(() => expect(document.querySelector('#visValueChart svg')).not.toBeNull());
        document.getElementById('filterBrand').value = brand;
    }

    afterEach(() => {
        dom.window.close();
        vi.unstubAllGlobals();
    });

    it('opens and updates a shared Custom histogram with its full cohort', async () => {
        await openStatistics('Tie', false, '&shape=bookshelves&power=passive&quality=high&view=custom&chartType=histogram&xAxis=price&yAxis=score&colorBy=type&numBins=3&binSize=50&binStart=0&binEnd=150');
        expect(document.getElementById('pane-4').style.display).toBe('block');
        const bins = () => Array.from(document.querySelectorAll('#visCustomChart rect title'), (node) => node.textContent);
        expect(bins()).toEqual(['passive: 1 in (50, 100]']);
        expect(document.getElementById('filterQuality').value).toBe('high');
        expect(document.getElementById('binStart').value).toBe('0');
        document.getElementById('filterQuality').value = '';
        document.getElementById('numBins').value = '3.0';
        document.getElementById('binEnd').value = '125';
        document.getElementById('renderCustomChart').click();
        expect(bins()).toEqual(['passive: 2 in (50, 100]']);
        const params = new URL(dom.window.location.href).searchParams;
        expect(Object.fromEntries(params)).toMatchObject({
            view: 'custom', chartType: 'histogram', xAxis: 'price', colorBy: 'type',
            brand: 'Tie', shape: 'bookshelves', power: 'passive', numBins: '3', binStart: '0', binEnd: '125',
        });
        expect(params.has('quality')).toBe(false);
    });

    it.each([
        ['distribution&subwoofer=false', 'pane-2', 'visScoreDistribution'],
        ['distribution&subwoofer=true', 'pane-2', 'visScoreDistributionWsub'],
        ['components&component=lfx', 'pane-3', 'visDistributionLfxHz'],
        ['components&component=nbdOn', 'pane-3', 'visDistributionNbdOn'],
        ['components&component=nbdRoom', 'pane-3', 'visDistributionNbdPir'],
        ['components&component=smoothRoom', 'pane-3', 'visDistributionSmPir'],
    ])('opens the linked fixed chart (%s)', async (detail, pane, plotId) => {
        await openStatistics('Tie', false, `&quality=high&view=${detail}`);
        expect(document.getElementById(pane).style.display).toBe('block');
        expect(document.querySelector(`#${plotId} svg`)).not.toBeNull();
        expect(scrolledPlots).toEqual([plotId]);
        const link = document.querySelector(`[data-statistics-plot="${plotId}"]`);
        expect(link.href).toBe(`https://www.spinorama.org/statistics.html?brand=Tie&quality=high&view=${detail}`);
    });

    it('updates the address when navigating between fixed charts and tabs', async () => {
        await openStatistics('Tie', false, '&quality=high&view=distribution&subwoofer=true');
        document.getElementById('3').click();
        let url = new URL(dom.window.location.href);
        expect(url.search).toBe('?brand=Tie&quality=high&view=components');
        document.querySelector('[data-statistics-plot="visDistributionNbdPir"]').click();
        url = new URL(dom.window.location.href);
        expect(url.search).toBe('?brand=Tie&quality=high&view=components&component=nbdRoom');
        expect(scrolledPlots.at(-1)).toBe('visDistributionNbdPir');
        document.getElementById('1').click();
        expect(dom.window.location.search).toBe('?brand=Tie&quality=high');
        expect(document.getElementById('pane-1').style.display).toBe('block');
    });

    it('uses both entered histogram edges without a bin width', async () => {
        await openStatistics('Test');
        document.getElementById('chartType').value = 'histogram';
        document.getElementById('xAxis').value = 'price';
        document.getElementById('numBins').value = '2';
        document.getElementById('binStart').value = '0';
        document.getElementById('binEnd').value = '100';
        document.getElementById('renderCustomChart').click();

        const bins = () => Array.from(document.querySelectorAll('#visCustomChart rect title'), (node) => node.textContent);
        expect(bins()).toEqual(['All: 3 in [0, 50]', 'All: 1 in (50, 100]']);
        document.getElementById('binSize').value = '50';
        document.getElementById('renderCustomChart').click();
        expect(bins()).toEqual(['All: 3 in [0, 50]', 'All: 1 in (50, 100]']);

        document.getElementById('binSize').value = '0';
        document.getElementById('renderCustomChart').click();
        expect(document.getElementById('visCustomChart').textContent).toBe('Bin width must be positive.');
    });

    it('fits its trend and both frontiers to the visible points on log axes', async () => {
        await openStatistics('Test');
        document.getElementById('xAxis').value = 'price';
        document.getElementById('xScale').value = 'log';
        document.getElementById('yScale').value = 'log';
        document.getElementById('showTrendLine').checked = true;
        document.getElementById('showParetoCurve').checked = true;
        document.getElementById('renderCustomChart').click();

        const chart = document.querySelector('#visCustomChart svg');
        const markers = Array.from(chart.querySelectorAll('circle'));
        const endpoints = [markers[0], markers.at(-1)].flatMap((marker) => [Number(marker.getAttribute('cx')), Number(marker.getAttribute('cy'))]);
        const trend = chart.querySelector('polyline[stroke-dasharray="2 3"]').getAttribute('points').split(/[ ,]+/).map(Number);
        expect(trend).toHaveLength(4);
        trend.forEach((coordinate, index) => expect(coordinate).toBeCloseTo(endpoints[index], 6));
        expect(markers.map((marker) => marker.textContent.split(':')[0])).toEqual(['Test Pair', 'Test Hundred', 'Test Thousand']);

        const best = chart.querySelector('polyline[stroke="red"]');
        const worst = chart.querySelector('polyline[stroke="gray"]');
        expect(best.getAttribute('points').split(' ')).toEqual(markers.map((marker) => `${marker.getAttribute('cx')},${marker.getAttribute('cy')}`));
        expect(worst.getAttribute('points')).toBe(`${markers[0].getAttribute('cx')},${markers[0].getAttribute('cy')}`);
        expect(Object.fromEntries(new URL(dom.window.location.href).searchParams)).toMatchObject({
            view: 'custom', xAxis: 'price', yAxis: 'score', xScale: 'log', yScale: 'log',
            showTrendLine: 'true', showParetoCurve: 'true',
        });
    });

    it.each([false, true])('uses the same frontiers with equal prices (reversed catalog %s)', async (reverse) => {
        await openStatistics('Tie', reverse);
        const valueFrontier = document.querySelectorAll('#visValueChart circle[fill="red"] title');
        expect(Array.from(valueFrontier, (title) => title.textContent)).toEqual([
            'Tie B High, Tie C Equal: 100, 7',
            'Tie E Top: 200, 8',
        ]);
        expect(document.querySelectorAll('#visValueChart circle[fill="rgba(100, 100, 100, 0.5)"]')).toHaveLength(3);

        document.getElementById('xAxis').value = 'price';
        document.getElementById('colorBy').value = 'shape';
        document.getElementById('showParetoCurve').checked = true;
        document.getElementById('renderCustomChart').click();
        const chart = document.querySelector('#visCustomChart svg');
        const markers = new Map(Array.from(chart.querySelectorAll('circle'), (marker) => [
            marker.textContent.split(':')[0],
            `${marker.getAttribute('cx')},${marker.getAttribute('cy')}`,
        ]));
        expect(markers.size).toBe(6);
        expect(chart.querySelector('polyline[stroke="red"]').getAttribute('points').split(' ')).toEqual([
            markers.get('Tie B High'), markers.get('Tie E Top'),
        ]);
        expect(chart.querySelector('polyline[stroke="gray"]').getAttribute('points')).toBe(markers.get('Tie F Lowest'));
    });
});
