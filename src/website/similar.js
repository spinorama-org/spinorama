// -*- coding: utf-8 -*-
// Similar speakers as interactive overlays or paired plots.
//
// Copyright (C) 2020-2025 Pierre Aubert pierre(at)spinorama(dot)org
// Licensed under the GNU General Public License v3 or later.

/*eslint no-undef: "error"*/

import {
    getMetadata,
    assignOptions,
    constructSpeakerImageUrl,
    constructPreferredSpeakerImageUrl,
    constructCompareUrl,
    isCompareOverlayMeasurement,
} from './download.js';
import { knownMeasurements } from './plot-labels.js';
import { loadComparisonImage, loadPreferredSingleImage } from './comparison_images.js';
import { hasBrowserPlotOptions, purgeMeasurementPlots, renderMeasurementPlot } from './measurement_plot.js';
import { applyPlotLayout, loadOptions } from './graph_preferences.js';

function getNearSpeakers(metadata) {
    const metaSpeakers = {};
    const speakers = [];
    metadata.forEach(function (value) {
        const speaker = value.brand + ' ' + value.model;
        metaSpeakers[speaker] = value;
        if (value.nearest && value.nearest.length > 0) {
            speakers.push(speaker);
        }
    });
    return [metaSpeakers, speakers.sort()];
}

function makeFigure(alt, caption) {
    const img = document.createElement('img');
    img.alt = alt;
    img.loading = 'lazy';
    img.decoding = 'async';
    img.style.maxWidth = '100%';
    img.style.height = 'auto';

    const figure = document.createElement('figure');
    const cap = document.createElement('figcaption');
    cap.className = 'is-size-7 has-text-weight-semibold';
    cap.textContent = caption;
    figure.appendChild(cap);
    figure.appendChild(img);
    return figure;
}

getMetadata()
    .then((metadata) => {
        const plotContainer = document.querySelector('[data-num="0"]');
        applyPlotLayout();
        const formContainer = plotContainer.querySelector('.plotForm');
        const graphSelector = formContainer.querySelector('#similar-select-graph');
        const speakerSelector = formContainer.querySelector('#similar-select-speaker');
        const [metaSpeakers, speakers] = getNearSpeakers(metadata);
        const defaultSpeaker = speakers[Math.floor(Math.random() * speakers.length)];

        function defaultSide(speakerName) {
            return { speaker: speakerName, origin: null, version: null };
        }

        function pairInto(container, measurement, nameA, nameB) {
            purgeMeasurementPlots(container);
            container.replaceChildren();
            container.classList.remove('graph-similar-pair');
            // Stacked like the Python site: the reference speaker on
            // top of each comparison, the neighbour below, each
            // captioned with its name.
            const showSideBySide = () => {
                container.classList.add('graph-similar-pair');
                container.replaceChildren(
                    makeFigure(
                        `${measurement} for ${nameA}`,
                        `${nameA} (reference)`
                    ),
                    makeFigure(`${measurement} for ${nameB}`, nameB)
                );
                for (const [index, speaker] of [nameA, nameB].entries()) {
                    const image = container.querySelectorAll('figure img')[index];
                    const loadPicture = () => {
                        image.src = constructSpeakerImageUrl(metaSpeakers, measurement, speaker, null, null);
                        loadPreferredSingleImage(image, constructPreferredSpeakerImageUrl(metaSpeakers, measurement, speaker, null, null, 900));
                    };
                    plotWhenVisible(image, [speaker], measurement, loadPicture);
                }
            };
            if (!isCompareOverlayMeasurement(measurement)) {
                showSideBySide();
                return;
            }
            const figure = makeFigure(
                `${measurement} comparison: ${nameA} vs ${nameB}`,
                `${nameA} (reference) vs ${nameB}`
            );
            container.appendChild(figure);
            const image = figure.querySelector('img');
            plotWhenVisible(image, [nameA, nameB], measurement, () => {
                loadComparisonImage(image,
                    constructCompareUrl(metaSpeakers, measurement, defaultSide(nameA), defaultSide(nameB), 900),
                    () => { if (image.isConnected) showSideBySide(); });
            });
        }

        function plotWhenVisible(image, names, measurement, fallback) {
            const options = loadOptions();
            options.colorful = localStorage.getItem('spinorama-graph-colors') === 'color';
            if (!hasBrowserPlotOptions(options)) {
                fallback();
                return;
            }
            const element = document.createElement('div');
            image.before(element);
            const graphs = names.map(speaker => {
                const { default_measurement: version, measurements } = metaSpeakers[speaker];
                return { speaker, measurement, version, origin: measurements[version]?.origin, publicApi: measurements[version]?.public_api };
            });
            const draw = () => renderMeasurementPlot(element, graphs, options).then(rendered => {
                if (!element.isConnected) return;
                if (rendered) image.remove();
                else {
                    element.remove();
                    fallback();
                }
            });
            if (typeof IntersectionObserver === 'undefined') {
                draw();
                return;
            }
            const observer = new IntersectionObserver(entries => {
                if (entries.some(entry => entry.isIntersecting)) {
                    observer.disconnect();
                    draw();
                }
            }, { rootMargin: '300px' });
            pendingObservers.push(observer);
            observer.observe(image.parentElement);
        }

        const pendingObservers = [];
        function renderPlots() {
            pendingObservers.splice(0).forEach(observer => observer.disconnect());
            const speakerName = speakerSelector.value;
            const graphName = graphSelector.value;
            const neighbors = [];
            const similars = metaSpeakers[speakerName]?.nearest || [];
            for (const [, neighborName] of similars) {
                if (!metaSpeakers[neighborName]) continue;
                neighbors.push(neighborName);
            }
            for (let i = 0; i < 10; i++) {
                const el = document.getElementById('plot' + i);
                if (!el) continue;
                if (i < neighbors.length) pairInto(el, graphName, speakerName, neighbors[i]);
                else {
                    purgeMeasurementPlots(el);
                    el.replaceChildren();
                }
            }
        }

        function selectionUrl() {
            const url = new URL(window.location.href);
            url.searchParams.set('speaker0', speakerSelector.value);
            url.searchParams.set('measurement', graphSelector.value);
            return url;
        }

        function restoreSelection() {
            const params = new URLSearchParams(window.location.search);
            const speaker = params.get('speaker0');
            const measurement = params.get('measurement');
            speakerSelector.value = speakers.includes(speaker) ? speaker : defaultSpeaker;
            graphSelector.value = knownMeasurements.includes(measurement) ? measurement : knownMeasurements[0];
            renderPlots();
        }

        function changeSelection() {
            renderPlots();
            window.history.pushState(null, '', selectionUrl());
        }

        assignOptions(speakers, speakerSelector, defaultSpeaker);
        assignOptions(knownMeasurements, graphSelector, knownMeasurements[0]);
        restoreSelection();
        window.history.replaceState(window.history.state, '', selectionUrl());
        graphSelector.addEventListener('change', changeSelection);
        speakerSelector.addEventListener('change', changeSelection);
        window.addEventListener('popstate', restoreSelection);
        window.addEventListener('spinorama-config-change', () => {
            applyPlotLayout();
            renderPlots();
        });
    })
    .catch((err) => console.log(err.message));
