// -*- coding: utf-8 -*-
// A library to display spinorama charts
//
// Copyright (C) 2020-2026 Pierre Aubert pierre(at)spinorama(dot)org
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

import { urlSite } from './meta.js';
import { bindEqPresetSelector, getEqPresetOptions, getID } from './misc.js';
import { process, urlParameters2Sort, setupEventListener } from './search.js';
import { pagination } from './pagination.js';

function getHeadphoneEQData() {
    const metaUrl = urlSite + 'json/headphone_metadata.json';
    const eqUrl = urlSite + 'json/headphone_eqdata.json';

    const metaPromise = fetch(metaUrl).then((r) => r.json());
    const eqPromise = fetch(eqUrl)
        .then((r) => r.json())
        .catch(() => ({}));

    return Promise.all([metaPromise, eqPromise]).then(([metaData, eqData]) => {
        const merged = new Map();
        for (const [key, value] of Object.entries(metaData)) {
            const id = getID(value.brand, value.model);
            if (eqData[key] && eqData[key].eqs) {
                value.eqs = eqData[key].eqs;
                value.default_eq = eqData[key].default_eq;
            }
            if (value.eqs && Object.keys(value.eqs).length > 0) {
                merged.set(id, value);
            }
        }
        return merged;
    });
}

const source = document.querySelector('#templateEQ').innerHTML;
const template = Handlebars.compile(source);
const container = document.querySelector('[data-num="0"]');

function printEQ(_key, _index, value) {
    const { primary, alternatives } = getEqPresetOptions(value);
    const id = getID(value.brand, value.model);
    const div = document.createElement('div');
    div.className = 'cell';
    div.id = id;
    div.innerHTML = template({
        id,
        brand: value.brand,
        model: value.model,
        primary,
        alternatives,
        presets: [{ ...primary, selected: true }, ...alternatives],
    });
    bindEqPresetSelector(div);
    return div;
}

function clearContainer(c) {
    while (c.firstChild) {
        c.removeChild(c.firstChild);
    }
}

function display(data, parentDiv) {
    const url = new URL(window.location);
    const params = urlParameters2Sort(url);
    const [maxResults, fragment] = process(data, params, printEQ);
    if (fragment) {
        parentDiv.appendChild(fragment);
    }
    return maxResults;
}

getHeadphoneEQData()
    .then((metadata) => {
        setupEventListener(metadata, printEQ, container);
        clearContainer(container);
        const maxResults = display(metadata, container);
        pagination(maxResults);
    })
    .catch((error) => {
        console.error('Failed to load headphone EQ data:', error);
    });
