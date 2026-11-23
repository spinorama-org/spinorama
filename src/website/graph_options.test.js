// -*- coding: utf-8 -*-
/*eslint no-undef: "error"*/

import { describe, it, expect } from 'vitest';
import { parseGraphPath, buildGraphUrl, isDefaultOptions } from './graph_options.js';

describe('graph options', () => {
    it('parses speaker graph paths', () => {
        expect(parseGraphPath('/speakers/KEF%20R3/ASR/asr/CEA2034.html')).toEqual({
            speaker: 'KEF R3',
            origin: 'ASR',
            version: 'asr',
            measurement: 'CEA2034',
        });
        expect(parseGraphPath('/speakers/KEF%20R3/eq_compare.html')).toEqual({
            speaker: 'KEF R3', origin: 'overview', version: 'overview', measurement: 'eq_compare', kind: 'speaker-overview',
        });
        expect(parseGraphPath('/speakers/KEF%20R3/spider.html')).toEqual({
            speaker: 'KEF R3', origin: 'overview', version: 'overview', measurement: 'spider', kind: 'speaker-overview',
        });
        expect(parseGraphPath('/index.html')).toBeNull();
        expect(parseGraphPath('/speakers/KEF R3/ASR/index_asr.html')).toBeNull();
        expect(parseGraphPath('/speakers/KEF%20R3/ASR/filters_eq_full.html')).toEqual({
            speaker: 'KEF R3', origin: 'ASR', version: 'filters', measurement: 'filters_eq_full',
        });
        expect(parseGraphPath('/speakers/KEF%20R3/ASR/filters_auto_eq.html').version).toBe('filters');
        expect(parseGraphPath('/headphones/Aune%20Audio%20AR9000/ASR/asr/Frequency%20Response.html')).toEqual({
            speaker: 'Aune Audio AR9000', origin: 'ASR', version: 'asr', measurement: 'Frequency Response', kind: 'headphone',
        });
    });

    it('builds dynamic graph urls', () => {
        const url = buildGraphUrl(
            { speaker: 'KEF R3', origin: 'ASR', version: 'asr', measurement: 'On Axis' },
            { trend: false, zones: true, grid: true, legend: false, smooth: '0.0833', splrange: '30' },
            1400
        );
        expect(url).toContain('/graph-render/graph.webp?');
        expect(url).toContain('render_version=19');
        expect(url).toContain('measurement=On+Axis');
        expect(url).toContain('trend=0');
        expect(url).toContain('legend=0');
        expect(url).toContain('smooth=0.0833');
        expect(url).toContain('splrange=30');
    });

    it('detects default options', () => {
        expect(isDefaultOptions({ trend: true, zones: true, grid: true, legend: true, smooth: '0', splrange: '' })).toBe(true);
        expect(isDefaultOptions({ trend: false, zones: true, grid: true, legend: true, smooth: '0', splrange: '' })).toBe(false);
        expect(isDefaultOptions({ trend: true, zones: true, annotations: false, grid: true, legend: true, smooth: '0', splrange: '' })).toBe(false);
    });

    it('requests graph appearance and bypasses static images', () => {
        const options = { trend: true, zones: true, grid: true, legend: true, smooth: '0', splrange: '', dark: true, colorful: true };
        const url = buildGraphUrl({ speaker: 'Example', origin: 'Lab', version: 'test', measurement: 'CEA2034' }, options, 1400);
        const params = new URLSearchParams(url.split('?')[1]);
        expect(params.get('dark')).toBe('1');
        expect(params.get('colorful')).toBe('1');
        expect(isDefaultOptions(options)).toBe(false);
    });

    it('routes headphone pictures to headphone graph data', () => {
        const url = buildGraphUrl({ speaker: 'Example', origin: 'ASR', version: 'asr', measurement: 'Frequency Response', kind: 'headphone' }, { trend: true, zones: true, grid: true, legend: true, smooth: '0' }, 900);
        expect(new URLSearchParams(url.split('?')[1]).get('kind')).toBe('headphone');
    });

    it('uses independent marker settings for B&W and colors', () => {
        const info = { speaker: 'Example', origin: 'Lab', version: 'test', measurement: 'CEA2034' };
        const options = { trend: true, zones: true, grid: true, legend: true, smooth: '0', markers_bw: false, markers_color: true };
        const params = color => new URLSearchParams(buildGraphUrl(info, { ...options, colorful: color }, 900).split('?')[1]);
        expect(params(false).get('markers')).toBe('0');
        expect(params(true).get('markers')).toBe('1');
        expect(isDefaultOptions({ ...options, splrange: '' })).toBe(false);
    });

    it('requests annotation visibility from the server', () => {
        const url = buildGraphUrl(
            { speaker: 'Example', origin: 'Lab', version: 'test', measurement: 'CEA2034' },
            { trend: true, zones: true, annotations: false, grid: true, legend: true, smooth: '0' },
            1400
        );
        expect(new URLSearchParams(url.split('?')[1]).get('annotations')).toBe('0');
    });
});
