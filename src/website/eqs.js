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

/*global Handlebars*/
/*eslint no-undef: "error"*/

import { getEQdata } from './download.js';
import { bindEqPresetSelector, closeModal, getEqPresetOptions, getID, openModal, sanitizeFilename } from './misc.js';
import { process, setupEventListener, urlParameters2Sort } from './search.js';
import { pagination } from './pagination.js';
import { createEqComparisonModal } from './eq_comparison_modal.js';

function getPictureEqCompare(brand, model, suffix) {
    return encodeURI('speakers/' + sanitizeFilename(brand) + ' ' + sanitizeFilename(model) + '/eq_compare.' + suffix);
}

function getPictureEqDetails(brand, model, version) {
    return encodeURI('speakers/' + sanitizeFilename(brand) + ' ' + sanitizeFilename(model) + '/' + version + '/filters');
}

getEQdata()
    .then((metadata) => {
        const source = document.querySelector('#templateEQ').innerHTML;
        const template = Handlebars.compile(source);
        const speakerContainer = document.querySelector('[data-num="0"]');
        const modalUpdates = new WeakMap();
        window.addEventListener('spinorama-config-change', () => {
            for (const modal of speakerContainer.querySelectorAll('.modal.is-active')) {
                modalUpdates.get(modal)?.();
            }
        });

        function getContext(pValue) {
            const { primary, alternatives } = getEqPresetOptions(pValue);
            const origin = pValue.measurements?.[pValue.default_measurement]?.origin?.replace('Vendors-', '');
            return {
                id: getID(pValue.brand, pValue.model),
                brand: pValue.brand,
                model: pValue.model,
                has_comparison: Boolean(pValue.eqs.autoeq) && alternatives.length > 0,
                has_details: primary.key === 'autoeq' && Boolean(origin),
                img_eq_compare: {
                    webp: getPictureEqCompare(pValue.brand, pValue.model, 'webp'),
                    jpg: getPictureEqCompare(pValue.brand, pValue.model, 'jpg'),
                },
                img_eq_details: origin ? getPictureEqDetails(pValue.brand, pValue.model, origin) : '',
                primary,
                alternatives,
            };
        }

        function addModalEventsTag(divEQ, context, tag) {
            const click = [...divEQ.querySelectorAll('[data-target]')].find((button) => button.id === tag + '-' + context.id);
            if (click) {
                const target = click.dataset.target;
                const modal = [...divEQ.querySelectorAll('.modal')].find((dialog) => dialog.id === target);
                if (modal) {
                    const speaker = `${sanitizeFilename(context.brand)} ${sanitizeFilename(context.model)}`;
                    const targets = [...modal.querySelectorAll('picture')].map(picture => ({
                        picture, update: createEqComparisonModal(modal, speaker, picture),
                    }));
                    let observer;
                    const visible = new Set();
                    const updateVisible = () => targets.forEach(target => {
                        if (!observer || visible.has(target.picture)) target.update();
                    });
                    click.addEventListener('click', () => {
                        openModal(modal);
                        if (!observer && typeof IntersectionObserver !== 'undefined') {
                            observer = new IntersectionObserver(entries => entries.forEach(entry => {
                                const target = targets.find(item => item.picture === entry.target);
                                if (entry.isIntersecting) {
                                    visible.add(entry.target);
                                    target.update();
                                } else visible.delete(entry.target);
                            }), { root: modal.querySelector('.modal-card-body'), rootMargin: '100px' });
                            targets.forEach(target => observer.observe(target.picture));
                        } else updateVisible();
                    });
                    modalUpdates.set(modal, updateVisible);
                    const childs = modal.querySelectorAll(
                        '.modal-background, .modal-close, .modal-card-head .delete, .modal-card-foot .button'
                    );
                    childs.forEach((closeable) => {
                        const target = closeable.closest('.modal');
                        closeable.addEventListener('click', () => closeModal(target));
                    });
                }
            }
        }

        function addModalEvents(divEQ, context) {
            addModalEventsTag(divEQ, context, 'eq-button-compare');
            addModalEventsTag(divEQ, context, 'eq-button-details-autoeq');
        }

        function printEQ(_key, _index, pValue) {
            const divEQ = document.createElement('div');
            divEQ.setAttribute('class', 'column is-narrow searchable');
            divEQ.setAttribute('id', getID(pValue.brand, pValue.model));
            const context = getContext(pValue);
            divEQ.innerHTML = template(context);
            bindEqPresetSelector(divEQ);
            addModalEvents(divEQ, context);
            return divEQ;
        }

        function display(data, speakerHtml) {
            const url = new URL(window.location);
            const params = urlParameters2Sort(url);
            return process(data, params, speakerHtml);
        }

        const [maxResults, fragment] = display(metadata, printEQ);
        speakerContainer.appendChild(fragment);
        pagination(maxResults);
        setupEventListener(metadata, printEQ, speakerContainer);

        // should be done once
        speakerContainer.addEventListener('keydown', (event) => {
            const e = event || window.event;
            if (e.keyCode === 27) {
                // Escape key
                document.querySelectorAll('.modal').forEach((modal) => closeModal(modal));
            }
        });
    })
    .catch((err) => console.log(err));
