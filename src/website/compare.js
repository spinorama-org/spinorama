// -*- coding: utf-8 -*-
// Compare two speakers with an overlay or individual plot images.
//
// Copyright (C) 2020-2025 Pierre Aubert pierre(at)spinorama(dot)org
// Licensed under the GNU General Public License v3 or later.

/*eslint no-undef: "error"*/

import {
    getMetadata,
    assignOptions,
    getAllSpeakers,
    getSpeakerDescriptor,
    constructSpeakerImageUrl,
    constructPreferredSpeakerImageUrl,
    constructCompareUrl,
    isCompareOverlayMeasurement,
} from './download.js';
import { knownMeasurements } from './plot-labels.js';
import { loadComparisonImage, loadPreferredSingleImage } from './comparison_images.js';
import { hasBrowserPlotOptions, purgeMeasurementPlots, renderMeasurementPlot } from './measurement_plot.js';
import { applyPlotLayout, loadOptions, STORAGE_KEY } from './graph_preferences.js';

function updateVersion(metaSpeakers, speaker, selector, origin, version) {
    const versions = Object.keys(metaSpeakers[speaker].measurements);
    const matches = new Set();
    versions.forEach((val) => {
        const current = metaSpeakers[speaker].measurements[val];
        if (current.origin === origin || origin === '' || origin == null) {
            matches.add(val);
            matches.add(val + '_eq');
        }
    });
    const [first] = matches;
    let correct = first;
    if (version != null && matches.has(version)) correct = version;
    else if (selector.value != null && matches.has(selector.value)) correct = selector.value;
    assignOptions(Array.from(matches), selector, correct);
}

function updateOriginAndVersion(metaSpeakers, speaker, originSelector, versionSelector, origin, version) {
    const measurements = Object.keys(metaSpeakers[speaker].measurements);
    const origins = new Set();
    for (const key in measurements) origins.add(metaSpeakers[speaker].measurements[measurements[key]].origin);
    const [first] = origins;
    const correctOrigin = origin != null && origins.has(origin) ? origin : first;
    assignOptions(Array.from(origins), originSelector, correctOrigin);
    updateVersion(metaSpeakers, speaker, versionSelector, correctOrigin, version);
}

function makeImage(src, alt) {
    const img = document.createElement('img');
    if (src) img.src = src;
    img.alt = alt;
    img.loading = 'lazy';
    img.decoding = 'async';
    img.style.maxWidth = '100%';
    img.style.height = 'auto';
    return img;
}

getMetadata()
    .then((metadata) => {
        const root = document.querySelector('[data-num="0"]');
        applyPlotLayout();
        const plotZone = root.querySelector('#plotZone');
        const plotError = root.querySelector('#plotError');
        const containers = [root.querySelector('#plot0'), root.querySelector('#plot1'), root.querySelector('#plot2')];
        const form = root.querySelector('#plotForm');
        const graphsSelector = form.querySelector('#compare-select-graph');
        const layoutSelector = form.querySelector('#compare-select-layout');

        const [metaSpeakers, speakers] = getAllSpeakers(metadata);
        const defaultSpeakers = [0, 1].map(() => speakers[Math.floor(Math.random() * speakers.length)]);
        const speakersSelector = [];
        const originsSelector = [];
        const versionsSelector = [];
        const fieldsetOriginsSelector = [];
        const fieldsetVersionsSelector = [];

        let preferredLayout = 'overlay';

        function side(pos) {
            return {
                speaker: speakersSelector[pos].value,
                origin: originsSelector[pos].value,
                version: versionsSelector[pos].value,
            };
        }

        function clearPlots() {
            plotError.style.display = 'none';
            plotZone.classList.remove('graph-grid--compare-pair');
            for (const c of containers) {
                c.style.display = 'none';
                purgeMeasurementPlots(c);
                c.replaceChildren();
            }
        }

        function displayPlot(container, measurement, sides, fallback) {
            const options = loadOptions();
            const graphs = sides.map(side => {
                const { version, origin } = getSpeakerDescriptor(metaSpeakers, side.speaker, side.origin, side.version);
                const versions = metaSpeakers[side.speaker].measurements;
                const source = versions[version] ?? versions[version.replace(/_eq$/, '')];
                return { speaker: side.speaker, version, origin, measurement, publicApi: source?.public_api };
            });
            options.colorful = localStorage.getItem('spinorama-graph-colors') === 'color';
            if (!hasBrowserPlotOptions(options)) {
                fallback();
                return;
            }
            const plot = document.createElement('div');
            container.append(plot);
            renderMeasurementPlot(plot, graphs, options).then(rendered => {
                if (!rendered && plot.isConnected) {
                    plot.remove();
                    fallback();
                }
            });
        }

        function showSideBySide(measurement, sides) {
            clearPlots();
            plotZone.classList.add('graph-grid--compare-pair');
            sides.forEach((s, i) => {
                containers[i].style.display = 'block';
                displayPlot(containers[i], measurement, [s], () => {
                    const img = makeImage(constructSpeakerImageUrl(metaSpeakers, measurement, s.speaker, s.origin, s.version), `${measurement} for ${s.speaker}`);
                    containers[i].appendChild(img);
                    const width = window.innerWidth * (window.devicePixelRatio || 1) > 1100 ? 1400 : 900;
                    loadPreferredSingleImage(img, constructPreferredSpeakerImageUrl(metaSpeakers, measurement, s.speaker, s.origin, s.version, width));
                });
            });
        }

        function showComparison() {
            const measurement = graphsSelector.value;
            const sides = [side(0), side(1)];
            document.title = `Spinorama: compare ${measurement} graphs for speakers ${sides[0].speaker} v.s. ${sides[1].speaker}`;
            const canOverlay = isCompareOverlayMeasurement(measurement);
            layoutSelector.disabled = !canOverlay;
            layoutSelector.value = canOverlay ? preferredLayout : 'paired';
            if (layoutSelector.value === 'paired') {
                showSideBySide(measurement, sides);
                return;
            }
            clearPlots();
            containers[0].style.display = 'block';
            const width = window.innerWidth * (window.devicePixelRatio || 1) > 1100 ? 1400 : 900;
            displayPlot(containers[0], measurement, sides, () => {
                const img = makeImage(
                    null,
                    `${measurement} comparison: ${sides[0].speaker} vs ${sides[1].speaker}`
                );
                containers[0].appendChild(img);
                loadComparisonImage(img, constructCompareUrl(metaSpeakers, measurement, sides[0], sides[1], width),
                    () => { if (img.isConnected) showSideBySide(measurement, sides); });
            });
        }

        function selectionUrl() {
            const url = new URL(window.location.href);
            for (const pos of [0, 1]) {
                for (const [key, value] of Object.entries(side(pos))) {
                    url.searchParams.set(key + pos, value);
                }
            }
            url.searchParams.set('measurement', graphsSelector.value);
            if (preferredLayout === 'paired') url.searchParams.set('layout', 'paired');
            else url.searchParams.delete('layout');
            return url;
        }

        function changeSelection() {
            const url = selectionUrl();
            if (url.href !== window.location.href) window.history.pushState(null, '', url);
            showComparison();
        }

        function updateSide(pos, origin, version) {
            updateOriginAndVersion(
                metaSpeakers,
                speakersSelector[pos].value,
                originsSelector[pos],
                versionsSelector[pos],
                origin,
                version,
            );
            fieldsetOriginsSelector[pos].disabled = originsSelector[pos].childElementCount === 1;
            fieldsetVersionsSelector[pos].disabled = versionsSelector[pos].childElementCount === 1;
        }

        function restoreSelection() {
            const params = new URLSearchParams(window.location.search);
            for (const pos of [0, 1]) {
                const speaker = params.get('speaker' + pos);
                speakersSelector[pos].value = speakers.includes(speaker) ? speaker : defaultSpeakers[pos];
                versionsSelector[pos].selectedIndex = -1;
                updateSide(pos, params.get('origin' + pos), params.get('version' + pos));
            }
            const measurement = params.get('measurement');
            graphsSelector.value = knownMeasurements.includes(measurement) ? measurement : knownMeasurements[0];
            preferredLayout = params.get('layout') === 'paired' ? 'paired' : 'overlay';
            showComparison();
        }

        for (const pos of [0, 1]) {
            speakersSelector[pos] = form.querySelector('#compare-select-speaker' + pos);
            originsSelector[pos] = form.querySelector('#compare-select-origin' + pos);
            versionsSelector[pos] = form.querySelector('#compare-select-version' + pos);
            fieldsetOriginsSelector[pos] = form.querySelector('#compare-fieldset-origin' + pos);
            fieldsetVersionsSelector[pos] = form.querySelector('#compare-fieldset-version' + pos);
            assignOptions(speakers, speakersSelector[pos], defaultSpeakers[pos]);
            speakersSelector[pos].addEventListener('change', () => {
                updateSide(pos);
                changeSelection();
            });
            originsSelector[pos].addEventListener('change', () => {
                updateSide(pos, originsSelector[pos].value);
                changeSelection();
            });
            versionsSelector[pos].addEventListener('change', changeSelection);
        }
        assignOptions(knownMeasurements, graphsSelector, knownMeasurements[0]);
        graphsSelector.addEventListener('change', changeSelection);
        layoutSelector.addEventListener('change', () => {
            preferredLayout = layoutSelector.value;
            changeSelection();
        });
        window.addEventListener('popstate', restoreSelection);

        document.addEventListener('keydown', (event) => {
            if (event.key === 'a' || event.key === '1') speakersSelector[0].focus();
            else if (event.key === 'b' || event.key === '2') speakersSelector[1].focus();
            else if (event.key === 'g' || event.key === 'c' || event.key === '3') graphsSelector.focus();
        });

        // Quick config (same checkboxes and storage as the speaker
        // pages): trend lines, recommended zones, annotations. The
        // compare and side-by-side URL builders re-read the stored
        // options on every render, so persisting + re-rendering is
        // all it takes.
        const optionFields = {
            trend: root.querySelector('#compare-graph-options [name="trend"]'),
            zones: root.querySelector('#compare-graph-options [name="zones"]'),
            annotations: root.querySelector('#compare-graph-options [name="annotations"]'),
        };
        const storedOptions = loadOptions();
        for (const key of Object.keys(optionFields)) {
            if (optionFields[key]) optionFields[key].checked = storedOptions[key];
        }
        const optionsForm = root.querySelector('#compare-graph-options');
        if (optionsForm) {
            optionsForm.addEventListener('change', () => {
                const updated = loadOptions();
                for (const key of Object.keys(optionFields)) {
                    if (optionFields[key]) updated[key] = optionFields[key].checked;
                }
                try {
                    localStorage.setItem(STORAGE_KEY, JSON.stringify(updated));
                } catch {
                    // storage unavailable: options last for this page only
                }
                showComparison();
            });
        }

        window.addEventListener('spinorama-config-change', () => { applyPlotLayout(); showComparison(); });
        restoreSelection();
        window.history.replaceState(window.history.state, '', selectionUrl());
    })
    .catch((err) => console.log(err.message));
