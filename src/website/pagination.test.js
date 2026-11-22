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

import { describe, expect, it } from 'vitest';
import { pagination, urlChangePage } from './pagination.js';

describe('check pagination', () => {
    it('testing default url', () => {
        const url = 'https://www.spinorama.org';
        const newUrl = urlChangePage(url, 2);
        expect(newUrl).toContain('page=2');
    });

    it('testing preserve parameters', () => {
        const url = 'https://www.spinorama.org/?brand=JBL';
        const newUrl = urlChangePage(url, 2);
        expect(newUrl).toContain('page=2');
        expect(newUrl).toContain('brand=JBL');
    });
});

it('links every page of a five-page catalogue and disables Next on the last', () => {
    document.body.innerHTML = '<div id="pagination"></div>';
    window.history.replaceState({}, '', '/?page=5');
    pagination(105);
    expect([...document.querySelectorAll('.pagination-link')].map((el) => el.textContent)).toEqual(['1', '2', '3', '4', '5']);
    expect(document.querySelector('[aria-current="page"]').textContent).toBe('5');
    expect(document.querySelector('.pagination-next').hasAttribute('href')).toBe(false);
    window.history.replaceState({}, '', '/?page=6');
    pagination(210);
    expect([...document.querySelectorAll('.pagination-link')].map((el) => el.textContent)).toEqual(['1', '4', '5', '6', '7', '8', '10']);
});
