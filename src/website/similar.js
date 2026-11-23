// -*- coding: utf-8 -*-
// Similar speakers as pictures: server-rendered overlays when available,
// side-by-side single pictures otherwise.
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
import { applyPlotLayout } from './graph_preferences.js';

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

function makeFigure(src, alt, caption) {
    const figure = document.createElement('figure');
    const cap = document.createElement('figcaption');
    cap.className = 'is-size-7 has-text-weight-semibold';
    cap.textContent = caption;
    figure.appendChild(cap);
    figure.appendChild(makeImage(src, alt));
    return figure;
}

getMetadata()
    .then((metadata) => {
        const urlSimilar = '/similar.html?';
        const urlParams = new URLSearchParams(window.location.search);
        const plotContainer = document.querySelector('[data-num="0"]');
        applyPlotLayout();
        const formContainer = plotContainer.querySelector('.plotForm');
        const graphSelector = formContainer.querySelector('#similar-select-graph');
        const speakerSelector = formContainer.querySelector('#similar-select-speaker');
        const [metaSpeakers, speakers] = getNearSpeakers(metadata);

        function defaultSide(speakerName) {
            return { speaker: speakerName, origin: null, version: null };
        }

        function pairInto(container, measurement, nameA, nameB) {
            container.replaceChildren();
            container.classList.remove('graph-similar-pair');
            // Stacked like the Python site: the reference speaker on
            // top of each comparison, the neighbour below, each
            // captioned with its name.
            const showSideBySide = () => {
                container.classList.add('graph-similar-pair');
                container.replaceChildren(
                    makeFigure(
                        constructSpeakerImageUrl(metaSpeakers, measurement, nameA, null, null),
                        `${measurement} for ${nameA}`,
                        `${nameA} (reference)`
                    ),
                    makeFigure(constructSpeakerImageUrl(metaSpeakers, measurement, nameB, null, null), `${measurement} for ${nameB}`, nameB)
                );
                for (const [index, speaker] of [nameA, nameB].entries()) {
                    const image = container.querySelectorAll('figure img')[index];
                    loadPreferredSingleImage(image, constructPreferredSpeakerImageUrl(metaSpeakers, measurement, speaker, null, null, 900));
                }
            };
            if (!isCompareOverlayMeasurement(measurement)) {
                showSideBySide();
                return;
            }
            const figure = makeFigure(
                null,
                `${measurement} comparison: ${nameA} vs ${nameB}`,
                `${nameA} (reference) vs ${nameB}`
            );
            container.appendChild(figure);
            loadComparisonImage(figure.querySelector('img'),
                constructCompareUrl(metaSpeakers, measurement, defaultSide(nameA), defaultSide(nameB), 900),
                showSideBySide);
        }

        function updatePlots(updateHistory = true) {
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
                else el.replaceChildren();
            }
            urlParams.set('measurement', graphName);
            urlParams.set('speaker0', speakerName);
            if (updateHistory === true) history.pushState({ page: 1 }, 'Change measurement', urlSimilar + urlParams.toString());
        }

        const initSpeaker = (() => {
            const wanted = urlParams.get('speaker0');
            if (wanted && speakers.includes(wanted)) return wanted;
            return speakers[Math.floor(Math.random() * speakers.length)];
        })();
        assignOptions(speakers, speakerSelector, initSpeaker);
        assignOptions(knownMeasurements, graphSelector, knownMeasurements[0]);
        graphSelector.addEventListener('change', () => updatePlots(), false);
        speakerSelector.addEventListener('change', () => updatePlots(), false);
        window.addEventListener('spinorama-config-change', () => { applyPlotLayout(); updatePlots(false); });
        updatePlots();
    })
    .catch((err) => console.log(err.message));
