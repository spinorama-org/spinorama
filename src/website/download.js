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

import { urlSite, metadataFilenameHead, metadataFilenameChunks, eqdataFilename } from './meta.js';
import { getID, sanitizeFilename } from './misc.js';
import { loadOptions } from './graph_preferences.js';
import { buildGraphUrl, isDefaultOptions, isDynamicMeasurement } from './graph_options.js';

function processOrigin(origin) {
    if (origin.includes('Vendors-')) {
        return origin.slice(8);
    }
    return origin;
}

function processGraph(name) {
    return name;
}

function getOrigin(metaSpeakers, speaker, origin) {
    // console.log('getOrigin ' + speaker + ' origin=' + origin)
    const measurements = Object.keys(metaSpeakers[speaker].measurements);
    const origins = new Set();
    for (const key in measurements) {
        origins.add(metaSpeakers[speaker].measurements[measurements[key]].origin);
    }
    if (origin == null || origin === '' || !origins.has(origin)) {
        const defaultMeasurement = metaSpeakers[speaker].default_measurement;
        const defaultOrigin = metaSpeakers[speaker].measurements[defaultMeasurement].origin;
        // console.log('getOrigin default=' + defaultOrigin)
        return processOrigin(defaultOrigin);
    }
    return processOrigin(origin);
}

function getVersion(metaSpeakers, speaker, origin, version) {
    const versions = Object.keys(metaSpeakers[speaker].measurements);
    let matches = new Set();
    versions.forEach((val) => {
        const current = metaSpeakers[speaker].measurements[val];
        if (current.origin === origin || origin === '' || origin == null) {
            matches.add(val);
            matches.add(val + '_eq');
        }
    });
    if (version == null || version === '' || !matches.has(version)) {
        const defaultVersion = metaSpeakers[speaker].default_measurement;
        return defaultVersion;
    }
    return version;
}

export function getSpeakerDescriptor(metaSpeakers, speaker, origin, version) {
    return {
        speaker: sanitizeFilename(speaker),
        origin: getOrigin(metaSpeakers, speaker, origin),
        version: getVersion(metaSpeakers, speaker, origin, version),
    };
}

export function constructSpeakerImageUrl(metaSpeakers, graph, speaker, origin, version) {
    const d = getSpeakerDescriptor(metaSpeakers, speaker, origin, version);
    return (
        urlSite +
        'speakers/' +
        encodeURIComponent(d.speaker) +
        '/' +
        encodeURIComponent(d.origin) +
        '/' +
        encodeURIComponent(d.version) +
        '/' +
        encodeURIComponent(processGraph(graph)) +
        '.webp'
    );
}

export function constructPreferredSpeakerImageUrl(metaSpeakers, graph, speaker, origin, version, width) {
    const measurement = processGraph(graph);
    if (!isDynamicMeasurement(measurement)) return null;
    const options = {
        ...loadOptions(),
        dark: document.documentElement.dataset.theme === 'dark',
        colorful: localStorage.getItem('spinorama-graph-colors') === 'color',
    };
    if (!measurement.endsWith(' 3D') && isDefaultOptions(options)) return null;
    const descriptor = getSpeakerDescriptor(metaSpeakers, speaker, origin, version);
    return buildGraphUrl({ ...descriptor, measurement }, options, width);
}

const COMPARE_OVERLAY_MEASUREMENTS = new Set([
    'CEA2034',
    'CEA2034 Normalized',
    'On Axis',
    'Estimated In-Room Response',
    'Estimated In-Room Response Normalized',
    'Early Reflections',
    'Horizontal Reflections',
    'Vertical Reflections',
    'SPL Horizontal',
    'SPL Horizontal Normalized',
    'SPL Vertical',
    'SPL Vertical Normalized',
    'Horizontal Directivity',
    'Vertical Directivity',
]);

export function isCompareOverlayMeasurement(graph) {
    return COMPARE_OVERLAY_MEASUREMENTS.has(graph);
}

export function constructCompareUrl(metaSpeakers, graph, sideA, sideB, width) {
    const a = getSpeakerDescriptor(metaSpeakers, sideA.speaker, sideA.origin, sideA.version);
    const b = getSpeakerDescriptor(metaSpeakers, sideB.speaker, sideB.origin, sideB.version);
    const params = new URLSearchParams({
        measurement: processGraph(graph),
        a_speaker: a.speaker,
        a_origin: a.origin,
        a_version: a.version,
        b_speaker: b.speaker,
        b_origin: b.origin,
        b_version: b.version,
        w: String(width),
    });
    const options = loadOptions();
    params.set('render_version', '12');
    params.set('palette', options.palette);
    params.set('legend_position', options.legend_position);
    params.set('legend_label', options.legend_label);
    params.set('font_family', options.font_family);
    if (options.font_color) params.set('font_color', options.font_color);
    for (const key of ['trend', 'zones', 'annotations', 'grid', 'legend', 'phase', 'group_delay', 'phase_wrap', 'phase_remove_delay']) {
        params.set(key, options[key] ? '1' : '0');
    }
    for (const key of ['fontdelta', 'margin_l', 'margin_r', 'margin_t', 'margin_b', 'legend_x', 'legend_y']) {
        if (options[key] && options[key] !== '0') params.set(key, options[key]);
    }
    params.set('smooth', options.smooth);
    if (options.splrange) params.set('splrange', options.splrange);
    params.set('dark', document.documentElement.dataset.theme === 'dark' ? '1' : '0');
    const colorful = localStorage.getItem('spinorama-graph-colors') === 'color';
    params.set('colorful', colorful ? '1' : '0');
    params.set('markers', (colorful ? options.markers_color === true : options.markers_bw !== false) ? '1' : '0');
    return '/compare-render/compare.webp?' + params.toString();
}

function cleanupCache(url) {
    caches.open(urlSite).then((cache) => {
        cache.delete(url).then(() => console.info('deleted ' + url + ' from cache.'));
    });
}

function updateCache() {
    const urlMeta = '/js/meta-v3.min.js';
    cleanupCache(urlMeta);
    const request = new Request(urlMeta, { cache: 'reload' });
    const spec = fetch(request).then((response) => {
        console.log('cache uploaded: ' + response.text());
        // metadataFilenameHead = response.metadataFilenameHead;
    });
    return spec;
}

export function getAllSpeakers(table) {
    const metaSpeakers = {};
    const speakers = [];
    table.forEach((value) => {
        const speaker = value.brand + ' ' + value.model;
        speakers.push(speaker);
        metaSpeakers[speaker] = value;
    });
    return [metaSpeakers, speakers.sort()];
}

function fetchDataAndMap(url, encoding, state) {
    // console.log('fetching url=' + url + ' encoding=' + encoding);
    const spec = fetch(url, { headers: { 'Accept-Encoding': encoding, 'Content-Type': 'application/json' } })
        .then((response) => {
            if (!response.ok) {
                console.log('ERROR fetchData for ' + url + ' yield a ' + response.status);
                return null;
            }
            if (state === 1 && response.status === 404) {
                const newUrl = updateCache();
                return fetchDataAndMap(newUrl, encoding, 2);
            }
            return response.json();
        })
        .catch((error) => {
            console.log('ERROR fetchData for ' + url + ' yield a json error: ' + error);
            return null;
        })
        .then((data) => {
            if (!data) {
                console.log('ERROR fetchData for ' + url + ' yield empty data!');
                return null;
            }
            return new Map(Object.values(data).map((speaker) => [getID(speaker.brand, speaker.model), speaker]));
        });
    return spec;
}

export function getMetadataHead() {
    const url = urlSite + metadataFilenameHead;
    return fetchDataAndMap(url, 'bz2, zip, deflate', 1);
}

export function getMetadataTail(metadataHead) {
    const promisedChunks = [];
    for (let i in metadataFilenameChunks) {
        const url = urlSite + metadataFilenameChunks[i];
        promisedChunks.push(fetchDataAndMap(url, 1));
    }
    return Promise.all(promisedChunks).then((chunks) => {
        const merged = new Map(metadataHead);
        for (const chunk of chunks) {
            if (chunk) {
                for (const [key, value] of chunk) {
                    merged.set(key, value);
                }
            }
        }
        return merged;
    });
}

export function getMetadata() {
    return getMetadataHead().then((data) => getMetadataTail(data));
}

export function getEQdata() {
    const metaDataPromise = getMetadata();
    const url = urlSite + eqdataFilename;
    const eqDataPromise = fetchDataAndMap(url, 'bz2, gzip, zip, deflate', 1).catch((error) => {
        console.log('ERROR getEQdata for ' + url + 'yield a 404 with error: ' + error);
        return null;
    });

    return Promise.all([metaDataPromise, eqDataPromise]).then(([metaData, eqData]) => {
        const mergedData = new Map();
        metaData.forEach((speaker, key) => {
            if (eqData.has(key)) {
                const eqs = eqData.get(key);
                if (eqs.eqs) {
                    speaker['eqs'] = eqs.eqs;
                }
            }
            mergedData.set(key, speaker);
        });
        return mergedData;
    });
}

export function assignOptions(textArray, selector, textSelected) {
    // console.log('assignOptions: selected = ' + textSelected)
    // textArray.forEach( item => // console.log('assignOptions: '+item));
    while (selector.firstChild) {
        selector.firstChild.remove();
    }
    for (const element of textArray) {
        const currentOption = document.createElement('option');
        currentOption.value = element;
        currentOption.text = element.replace('Vendors-', '').replace('vendor-pattern-', 'Pattern ');
        if (element === textSelected) {
            currentOption.selected = true;
        }
        if (textArray.length === 1) {
            currentOption.disabled = true;
        }
        selector.appendChild(currentOption);
    }
}
