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

import { show, hide } from './misc.js';
import { urlParameters2Sort } from './search.js';

export function urlChangePage(url, newpage) {
    const newUrl = new URL(url);
    newUrl.searchParams.set('page', newpage);
    return newUrl.toString();
}

export function pagination(numberSpeakers) {
    const navigationContainer = document.querySelector('#pagination');
    const url = new URL(window.location.href);
    const { page, count } = urlParameters2Sort(url)[3];
    const last = Math.ceil(numberSpeakers / count);
    const current = Math.min(page, last);
    navigationContainer.replaceChildren();
    if (!numberSpeakers) {
        hide(navigationContainer);
        return;
    }
    show(navigationContainer);
    const total = document.createElement('p');
    total.className = 'has-text-centered has-text-grey mb-2';
    total.textContent = numberSpeakers + ' speakers';
    navigationContainer.append(total);
    if (last === 1) return;

    function link(label, destination, className, enabled = true) {
        const el = document.createElement(enabled ? 'a' : 'span');
        el.textContent = label;
        el.className = className;
        if (enabled) el.href = urlChangePage(url, destination);
        else {
            el.classList.add('is-disabled');
            el.setAttribute('aria-disabled', 'true');
        }
        return el;
    }

    const nav = document.createElement('nav');
    nav.className = 'pagination';
    nav.setAttribute('aria-label', 'Pagination');
    nav.append(link('Prev', current - 1, 'pagination-previous', current > 1));
    nav.append(link('Next', current + 1, 'pagination-next', current < last));
    const list = document.createElement('ul');
    list.className = 'pagination-list';
    let previous = 0;
    for (let n = 1; n <= last; n++) {
        if (last > 7 && n !== 1 && n !== last && Math.abs(n - current) > 2) continue;
        if (n > previous + 1) {
            const gap = document.createElement('li');
            gap.innerHTML = '<span class="pagination-ellipsis">&hellip;</span>';
            list.append(gap);
        }
        const item = document.createElement('li');
        const pageLink = link(String(n), n, 'pagination-link');
        pageLink.setAttribute('aria-label', 'Go to page ' + n);
        if (n === current) {
            pageLink.classList.add('is-current');
            pageLink.setAttribute('aria-current', 'page');
        }
        item.append(pageLink);
        list.append(item);
        previous = n;
    }
    nav.append(list);
    navigationContainer.append(nav);
}
