import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import process from 'node:process';
import { chromium } from 'playwright';

const base = process.env.SPINORAMA_GRAPH_URL || 'http://127.0.0.1:8888';
const path = process.env.SPINORAMA_GRAPH_PATH || '/speakers/Moondrop%20MM3A/ASR/asr/On%20Axis.html';
const browser = await chromium.launch();
const page = await browser.newPage({ viewport: { width: 1400, height: 1100 } });
const graph = page.locator('.graph img');
const imageHash = async () => createHash('sha256').update(await graph.screenshot()).digest('hex');
async function choose(label, expected) {
    await page.getByRole('button', { name: 'menu-main' }).hover();
    await page.getByRole('button', { name: label, exact: true }).click();
    await page.waitForFunction(expected => {
        const image = document.querySelector('.graph img');
        const url = image.dataset.renderUrl;
        return url && url.includes(expected) && image.complete && image.naturalWidth && getComputedStyle(image).visibility === 'visible';
    }, expected, { timeout: 120000 });
    return imageHash();
}
try {
    await page.goto(new URL('/customization.html', base).href);
    await page.evaluate(() => {
        localStorage.clear();
        localStorage.setItem('spinorama-plot-config', JSON.stringify({ colors: { palette: 'default' }, layout: { direction: 'vertical' }, legend: { position: 'left' } }));
    });
    await page.reload();
    assert.equal(await page.locator('[name="layout_direction"]').inputValue(), 'vertical');
    assert.equal(await page.locator('[name="legend_position"]').inputValue(), 'left');
    assert.equal(await page.evaluate(() => localStorage.getItem('spinorama-graph-colors')), 'color');
    assert.equal(await page.locator('.graph-color-btn[data-graph-colors="color"]').first().getAttribute('aria-pressed'), 'true');
    console.log('Legacy plot settings migrated into the current controls.');
    await page.goto(new URL(path, base).href);
    await page.evaluate(() => localStorage.clear());
    await page.reload();
    await graph.waitFor({ state: 'visible' });
    const lightBlack = await imageHash();
    const lightColor = await choose('Colors', 'colorful=1');
    const darkColor = await choose('Dark theme', 'dark=1');
    const darkBlack = await choose('B&W', 'colorful=0');
    assert.notEqual(lightBlack, lightColor, 'Colors should change the graph image');
    assert.notEqual(lightColor, darkColor, 'Dark theme should change the graph image');
    assert.notEqual(darkColor, darkBlack, 'B&W should change the graph image');
    await page.goto(new URL('/customization.html', base).href);
    await page.getByRole('group', { name: 'Color palette previews' }).getByRole('button', { name: 'Vibrant', exact: true }).click();
    assert.equal(await page.locator('[name="palette"]').inputValue(), 'vibrant');
    assert.equal(await page.locator('.graph-color-btn[data-graph-colors="color"]').first().getAttribute('aria-pressed'), 'true');
    assert.equal(await page.getByRole('group', { name: 'Color palette previews' }).getByRole('button', { name: 'Vibrant', exact: true }).getAttribute('aria-pressed'), 'true');
    await page.goto(new URL(path, base).href);
    await page.waitForFunction(() => {
        const image = document.querySelector('.graph img');
        return image?.dataset.renderUrl?.includes('palette=vibrant') && image.dataset.renderUrl.includes('colorful=1') && image.complete && image.naturalWidth && getComputedStyle(image).visibility === 'visible';
    }, null, { timeout: 120000 });
    const vibrant = await imageHash();
    assert.notEqual(vibrant, darkColor, 'The selected palette should change the graph image');
    await page.goto(new URL('/customization.html', base).href);
    await page.locator('[name="fontdelta"]').fill('6');
    await page.locator('[name="margin_l"]').fill('80');
    await page.locator('[name="margin_l"]').dispatchEvent('change');
    await page.goto(new URL(path, base).href);
    await page.waitForFunction(() => {
        const image = document.querySelector('.graph img');
        return image?.dataset.renderUrl?.includes('fontdelta=6') &&
            image.dataset.renderUrl.includes('margin_l=80') && image.complete && image.naturalWidth &&
            getComputedStyle(image).visibility === 'visible';
    }, null, { timeout: 120000 });
    const adjusted = await imageHash();
    assert.notEqual(adjusted, vibrant, 'Font size and margin should change the graph image');
    console.log('Saved palette, font size, and margin changed the rendered graph.');
    await page.goto(new URL('/customization.html', base).href);
    await page.locator('[name="font_family"]').selectOption('courier');
    await page.locator('[name="font_color_enabled"]').check();
    await page.locator('[name="font_color"]').evaluate(input => {
        input.value = '#ff80a0';
        input.dispatchEvent(new Event('change', { bubbles: true }));
    });
    await page.goto(new URL(path, base).href);
    await page.waitForFunction(() => {
        const image = document.querySelector('.graph img');
        return image?.dataset.renderUrl?.includes('font_family=courier') && image.dataset.renderUrl.includes('font_color=%23ff80a0') && image.complete && image.naturalWidth && getComputedStyle(image).visibility === 'visible';
    }, null, { timeout: 120000 });
    const customFont = await imageHash();
    assert.notEqual(customFont, adjusted, 'Font family and color should change the rendered graph');
    await page.goto(new URL('/customization.html', base).href);
    await page.locator('[name="legend_position"]').selectOption('right');
    await page.locator('[name="legend_label"]').selectOption('short');
    await page.locator('[name="legend_x"]').fill('0.05');
    await page.locator('[name="legend_x"]').dispatchEvent('change');
    await page.goto(new URL(path, base).href);
    await page.waitForFunction(() => {
        const image = document.querySelector('.graph img');
        return image?.dataset.renderUrl?.includes('legend_position=right') && image.dataset.renderUrl.includes('legend_label=short') && image.dataset.renderUrl.includes('legend_x=0.05') && image.complete && image.naturalWidth && getComputedStyle(image).visibility === 'visible';
    }, null, { timeout: 120000 });
    assert.notEqual(await imageHash(), customFont, 'Legend settings should change the rendered graph');
    console.log('Legend position, labels, and offset changed the rendered graph.');
    const graphUrl = new URL(path, base);
    const parts = graphUrl.pathname.split('/');
    const version = parts.at(-2).replace(/_eq$/, '');
    const speakerPage = new URL(`../index_${version}.html`, graphUrl);
    await page.goto(speakerPage.href);
    await page.locator('#navtab [data-target="pane-1"] a').click();
    const directivity = page.locator('.directivity-plot img').first();
    if (await directivity.count()) {
        await page.getByRole('button', { name: 'menu-main' }).hover();
        await page.getByRole('button', { name: 'Colors', exact: true }).click();
        await directivity.scrollIntoViewIfNeeded();
        await page.waitForFunction(() => {
            const image = document.querySelector('.directivity-plot img');
            return image.dataset.renderUrl?.includes('dark=1') && image.dataset.renderUrl?.includes('colorful=1') && getComputedStyle(image).visibility === 'visible';
        }, null, { timeout: 120000 });
        console.log('Speaker data directivity graph refreshed with dark and color preferences.');
    }
    if (!process.env.SPINORAMA_GRAPH_PATH) {
        const eqGraph = page.locator('.eq-graph img[alt="Target v.s. EQ"]').first();
        await eqGraph.scrollIntoViewIfNeeded();
        await page.waitForFunction(() => {
            const image = document.querySelector('.eq-graph img[alt="Target v.s. EQ"]');
            return image?.dataset.renderUrl?.includes('version=filters') && image.dataset.renderUrl.includes('dark=1') && image.dataset.renderUrl.includes('colorful=1') && image.complete && image.naturalWidth && getComputedStyle(image).visibility === 'visible';
        }, null, { timeout: 120000 });
        const colorEq = createHash('sha256').update(await eqGraph.screenshot()).digest('hex');
        await page.getByRole('button', { name: 'menu-main' }).hover();
        await page.getByRole('button', { name: 'B&W', exact: true }).click();
        await eqGraph.scrollIntoViewIfNeeded();
        await page.waitForFunction(() => {
            const image = document.querySelector('.eq-graph img[alt="Target v.s. EQ"]');
            return image?.dataset.renderUrl?.includes('colorful=0') && image.complete && image.naturalWidth && getComputedStyle(image).visibility === 'visible';
        }, null, { timeout: 120000 });
        assert.notEqual(createHash('sha256').update(await eqGraph.screenshot()).digest('hex'), colorEq, 'EQ graph should change color mode');
        await page.getByRole('button', { name: 'menu-main' }).hover();
        await page.getByRole('button', { name: 'Colors', exact: true }).click();
        console.log('EQ response graph refreshed with the selected appearance.');
        const histogram = page.locator('.eq-graph img[alt="On Axis (fullrange)"]').first();
        await histogram.scrollIntoViewIfNeeded();
        await page.waitForFunction(() => {
            const image = document.querySelector('.eq-graph img[alt="On Axis (fullrange)"]');
            return image?.dataset.renderUrl?.includes('filters_on_hist_fullrange') && image.dataset.renderUrl.includes('dark=1') && image.dataset.renderUrl.includes('colorful=1') && image.complete && image.naturalWidth && getComputedStyle(image).visibility === 'visible';
        }, null, { timeout: 120000 });
        const darkHistogram = createHash('sha256').update(await histogram.screenshot()).digest('hex');
        await page.getByRole('button', { name: 'menu-main' }).hover();
        await page.getByRole('button', { name: 'Light theme', exact: true }).click();
        await histogram.scrollIntoViewIfNeeded();
        await page.waitForFunction(() => {
            const image = document.querySelector('.eq-graph img[alt="On Axis (fullrange)"]');
            return image?.dataset.renderUrl?.includes('dark=0') && image.complete && image.naturalWidth && getComputedStyle(image).visibility === 'visible';
        }, null, { timeout: 120000 });
        assert.notEqual(createHash('sha256').update(await histogram.screenshot()).digest('hex'), darkHistogram, 'Histogram should change theme');
        await page.getByRole('button', { name: 'menu-main' }).hover();
        await page.getByRole('button', { name: 'Dark theme', exact: true }).click();
        console.log('EQ histogram refreshed with the selected theme.');
        const summary = page.locator('.eq-graph img[alt="AutoEQ"]').first();
        await summary.scrollIntoViewIfNeeded();
        await page.waitForFunction(() => {
            const image = document.querySelector('.eq-graph img[alt="AutoEQ"]');
            return image?.dataset.renderUrl?.includes('measurement=filters_auto_eq') && image.dataset.renderUrl.includes('dark=1') && image.dataset.renderUrl.includes('colorful=1') && image.complete && image.naturalWidth && getComputedStyle(image).visibility === 'visible';
        }, null, { timeout: 120000 });
        const coloredSummary = createHash('sha256').update(await summary.screenshot()).digest('hex');
        await page.getByRole('button', { name: 'menu-main' }).hover();
        await page.getByRole('button', { name: 'B&W', exact: true }).click();
        await summary.scrollIntoViewIfNeeded();
        await page.waitForFunction(() => {
            const image = document.querySelector('.eq-graph img[alt="AutoEQ"]');
            return image?.dataset.renderUrl?.includes('colorful=0') && image.complete && image.naturalWidth && getComputedStyle(image).visibility === 'visible';
        }, null, { timeout: 120000 });
        assert.notEqual(createHash('sha256').update(await summary.screenshot()).digest('hex'), coloredSummary, 'EQ summary should change color mode');
        await page.getByRole('button', { name: 'menu-main' }).hover();
        await page.getByRole('button', { name: 'Colors', exact: true }).click();
        console.log('Combined EQ summary refreshed with the selected color mode.');
    }
    if (!process.env.SPINORAMA_GRAPH_PATH) {
        const contourPath = '/speakers/Moondrop%20MM3A/ASR/asr/SPL%20Horizontal%20Contour%20Normalized.html';
        await page.goto(new URL(contourPath, base).href);
        await page.waitForFunction(() => {
            const image = document.querySelector('.graph img');
            return image?.dataset.renderUrl?.includes('contour_scale=default') && image.complete && image.naturalWidth && getComputedStyle(image).visibility === 'visible';
        }, null, { timeout: 120000 });
        const defaultContour = await imageHash();
        await page.goto(new URL('/customization.html', base).href);
        await page.getByRole('group', { name: 'Contour colorscale previews' }).getByRole('button', { name: 'Viridis', exact: true }).click();
        assert.equal(await page.locator('[name="contour_scale"]').inputValue(), 'viridis');
        await page.locator('[name="colorbar"]').uncheck();
        await page.goto(new URL(contourPath, base).href);
        await page.waitForFunction(() => {
            const image = document.querySelector('.graph img');
            return image?.dataset.renderUrl?.includes('contour_scale=viridis') && image.dataset.renderUrl.includes('colorbar=0') && image.complete && image.naturalWidth && getComputedStyle(image).visibility === 'visible';
        }, null, { timeout: 120000 });
        assert.notEqual(await imageHash(), defaultContour, 'Contour colorscale and colorbar should change the picture');
        console.log('Contour colorscale and colorbar changed the rendered graph.');
        const surfacePath = '/speakers/Moondrop%20MM3A/ASR/asr/SPL%20Horizontal%20Contour%20Normalized%203D.html';
        await page.goto(new URL(surfacePath, base).href);
        await page.waitForFunction(() => {
            const image = document.querySelector('.graph img');
            return image?.dataset.renderUrl?.includes('contour_scale=viridis') && image.dataset.renderUrl.includes('colorbar=0') && image.complete && image.naturalWidth && getComputedStyle(image).visibility === 'visible';
        }, null, { timeout: 120000 });
        const viridisSurface = await imageHash();
        await page.goto(new URL('/customization.html', base).href);
        await page.locator('[name="contour_scale"]').selectOption('hot');
        await page.locator('[name="colorbar"]').check();
        await page.goto(new URL(surfacePath, base).href);
        await page.waitForFunction(() => {
            const image = document.querySelector('.graph img');
            return image?.dataset.renderUrl?.includes('contour_scale=hot') && image.dataset.renderUrl.includes('colorbar=1') && image.complete && image.naturalWidth && getComputedStyle(image).visibility === 'visible';
        }, null, { timeout: 120000 });
        assert.notEqual(await imageHash(), viridisSurface, '3D colorscale and colorbar should change the surface image');
        console.log('3D surface colorscale and colorbar changed the rendered graph.');
        const radarPath = '/speakers/Moondrop%20MM3A/ASR/asr/SPL%20Horizontal%20Radar.html';
        await page.goto(new URL(radarPath, base).href);
        await page.waitForFunction(() => {
            const image = document.querySelector('.graph img');
            return image?.dataset.renderUrl?.includes('colorful=1') && image.dataset.renderUrl.includes('dark=1') && image.complete && image.naturalWidth && getComputedStyle(image).visibility === 'visible';
        }, null, { timeout: 120000 });
        const colorRadar = await imageHash();
        const blackRadar = await choose('B&W', 'colorful=0');
        assert.notEqual(blackRadar, colorRadar, 'Radar graph should change when black + markers is selected');
        await choose('Colors', 'colorful=1');
        const lightRadar = await choose('Light theme', 'dark=0');
        assert.notEqual(lightRadar, colorRadar, 'Radar graph should change when the light theme is selected');
        await choose('Dark theme', 'dark=1');
        await page.goto(new URL('/customization.html', base).href);
        await page.locator('[name="legend_position"]').selectOption('left');
        await page.goto(new URL(radarPath, base).href);
        await page.waitForFunction(() => {
            const image = document.querySelector('.graph img');
            return image?.dataset.renderUrl?.includes('legend_position=left') && image.complete && image.naturalWidth && getComputedStyle(image).visibility === 'visible';
        }, null, { timeout: 120000 });
        assert.notEqual(await imageHash(), colorRadar, 'Radar legend position should change the picture');
        await page.goto(new URL('/customization.html', base).href);
        await page.locator('[name="legend_position"]').selectOption('right');
        console.log('Radar graph refreshed with the selected color mode and theme.');
        const globePath = '/speakers/Moondrop%20MM3A/ASR/asr/SPL%20Horizontal%20Globe.html';
        await page.goto(new URL(globePath, base).href);
        await page.waitForFunction(() => {
            const image = document.querySelector('.graph img');
            return image?.dataset.renderUrl?.includes('contour_scale=hot') && image.complete && image.naturalWidth && getComputedStyle(image).visibility === 'visible';
        }, null, { timeout: 120000 });
        const hotGlobe = await imageHash();
        await page.goto(new URL('/customization.html', base).href);
        await page.locator('[name="contour_scale"]').selectOption('viridis');
        await page.goto(new URL(globePath, base).href);
        await page.waitForFunction(() => {
            const image = document.querySelector('.graph img');
            return image?.dataset.renderUrl?.includes('contour_scale=viridis') && image.complete && image.naturalWidth && getComputedStyle(image).visibility === 'visible';
        }, null, { timeout: 120000 });
        assert.notEqual(await imageHash(), hotGlobe, 'Globe colorscale should change the picture');
        await page.goto(new URL('/customization.html', base).href);
        await page.locator('[name="contour_scale"]').selectOption('hot');
        console.log('Globe graph refreshed with the selected colorscale.');
        const headphonePath = '/headphones/Aune%20Audio%20AR9000/ASR/asr/Frequency%20Response%20Compensated.html';
        await page.goto(new URL(headphonePath, base).href);
        await page.waitForFunction(() => {
            const image = document.querySelector('.graph img');
            return image?.dataset.renderUrl?.includes('kind=headphone') && image.dataset.renderUrl.includes('dark=1') && image.dataset.renderUrl.includes('colorful=1') && image.complete && image.naturalWidth && getComputedStyle(image).visibility === 'visible';
        }, null, { timeout: 120000 });
        const darkHeadphone = await imageHash();
        const lightHeadphone = await choose('Light theme', 'dark=0');
        assert.notEqual(lightHeadphone, darkHeadphone, 'Headphone graph should change theme');
        await choose('Dark theme', 'dark=1');
        const blackHeadphone = await choose('B&W', 'colorful=0');
        assert.notEqual(blackHeadphone, darkHeadphone, 'Headphone graph should change color mode');
        await choose('Colors', 'colorful=1');
        await page.goto(new URL('/headphones/Aune%20Audio%20AR9000/ASR/index_asr.html', base).href);
        const headphonePicture = page.locator('#pane-2 .graph-grid img').first();
        await headphonePicture.scrollIntoViewIfNeeded();
        await page.waitForFunction(() => {
            const image = document.querySelector('#pane-2 .graph-grid img');
            return image?.dataset.renderUrl?.includes('kind=headphone') && image.dataset.renderUrl.includes('dark=1') && image.complete && image.naturalWidth && getComputedStyle(image).visibility === 'visible';
        }, null, { timeout: 120000 });
        console.log('Headphone graph pages and speaker-style grids followed appearance preferences.');
        for (const [pane, version] of [['pane-3', 'asr_eq_autoeq_flat'], ['pane-4', 'asr_eq_autoeq_score']]) {
            await page.locator(`#navtab [data-target="${pane}"] a`).click();
            const eqPicture = page.locator(`#${pane} .graph-grid img`).first();
            await eqPicture.scrollIntoViewIfNeeded();
            await page.waitForFunction(({ pane, version }) => {
                const image = document.querySelector(`#${pane} .graph-grid img`);
                return image?.dataset.renderUrl?.includes(`version=${version}`) && image.dataset.renderUrl.includes('dark=1') && image.dataset.renderUrl.includes('colorful=1') && image.complete && image.naturalWidth && getComputedStyle(image).visibility === 'visible';
            }, { pane, version }, { timeout: 120000 });
        }
        console.log('Both headphone EQ graph tabs followed appearance preferences.');
        const phasePath = '/speakers/Revel%20M16/Misc/misc-ageve/On%20Axis.html';
        await page.goto(new URL(phasePath, base).href);
        await page.waitForFunction(() => {
            const image = document.querySelector('.graph img');
            return image?.dataset.renderUrl?.includes('phase_wrap=1') && image.complete && image.naturalWidth && getComputedStyle(image).visibility === 'visible';
        }, null, { timeout: 120000 });
        const wrappedPhase = await imageHash();
        await page.goto(new URL('/customization.html', base).href);
        await page.locator('[name="phase_wrap"]').uncheck();
        await page.locator('[name="phase_remove_delay"]').uncheck();
        await page.goto(new URL(phasePath, base).href);
        await page.waitForFunction(() => {
            const image = document.querySelector('.graph img');
            return image?.dataset.renderUrl?.includes('phase_wrap=0') && image.dataset.renderUrl.includes('phase_remove_delay=0') && image.complete && image.naturalWidth && getComputedStyle(image).visibility === 'visible';
        }, null, { timeout: 120000 });
        const measuredWithGroup = await imageHash();
        assert.notEqual(measuredWithGroup, wrappedPhase, 'Phase wrapping and delay removal should change the picture');
        console.log('Measured unwrapped phase changed the rendered graph.');
        await page.goto(new URL('/customization.html', base).href);
        await page.locator('[name="phase"]').uncheck();
        await page.goto(new URL(phasePath, base).href);
        await page.waitForFunction(() => {
            const image = document.querySelector('.graph img');
            return image?.dataset.renderUrl?.includes('phase=0') && image.dataset.renderUrl.includes('group_delay=1') && image.complete && image.naturalWidth && getComputedStyle(image).visibility === 'visible';
        }, null, { timeout: 120000 });
        assert.notEqual(await imageHash(), measuredWithGroup, 'Phase can be hidden while group delay stays visible');
        await page.goto(new URL('/customization.html', base).href);
        await page.locator('[name="phase"]').check();
        const revelPage = new URL('/speakers/Revel%20M16/Misc/index_misc-ageve.html', base);
        await page.goto(revelPage.href);
        const delay = page.locator('#pane-2 [data-group-delay]');
        assert.equal(await delay.count(), 1, 'Group delay should be present when measurements include phase');
        await delay.scrollIntoViewIfNeeded();
        await page.waitForFunction(() => {
            const image = document.querySelector('#pane-2 [data-group-delay] img');
            return image?.dataset.renderUrl?.includes('measurement=Group+Delay') && image.complete && image.naturalWidth && getComputedStyle(image).visibility === 'visible';
        }, null, { timeout: 120000 });
        await page.goto(new URL('/customization.html', base).href);
        await page.locator('[name="group_delay"]').uncheck();
        await page.goto(new URL(phasePath, base).href);
        await page.waitForFunction(() => {
            const image = document.querySelector('.graph img');
            return image?.dataset.renderUrl?.includes('group_delay=0') && image.complete && image.naturalWidth && getComputedStyle(image).visibility === 'visible';
        }, null, { timeout: 120000 });
        assert.notEqual(await imageHash(), measuredWithGroup, 'Disabling group delay should remove its on-axis overlay');
        await page.goto(revelPage.href);
        assert.equal(await page.locator('[data-group-delay]:not([hidden])').count(), 0, 'Group delay preference should hide all matching graphs');
        console.log('Group-delay graph rendered and its visibility preference worked.');
        await page.goto(new URL('/compare.html?measurement=CEA2034&speaker0=Moondrop%20MM3A&speaker1=KEF%20R3', base).href);
        const comparison = page.locator('[data-num="0"] img[data-render-url]');
        await page.waitForFunction(() => {
            const img = document.querySelector('[data-num="0"] img[data-render-url]');
            return img?.dataset.renderUrl.includes('dark=1') && img.dataset.renderUrl.includes('colorful=1') && img.complete && img.naturalWidth;
        }, null, { timeout: 120000 });
        const colorImage = createHash('sha256').update(await comparison.screenshot()).digest('hex');
        const historyLength = await page.evaluate(() => history.length);
        await page.getByRole('button', { name: 'menu-main' }).hover();
        await page.getByRole('button', { name: 'B&W', exact: true }).click();
        await page.waitForFunction(() => {
            const img = document.querySelector('[data-num="0"] img[data-render-url]');
            return img?.dataset.renderUrl.includes('colorful=0') && img.complete && img.naturalWidth;
        }, null, { timeout: 120000 });
        const blackImage = createHash('sha256').update(await comparison.screenshot()).digest('hex');
        assert.notEqual(colorImage, blackImage, 'Comparison palette should change the rendered image');
        assert.equal(await page.evaluate(() => history.length), historyLength, 'Preference changes should not add history entries');
        console.log('Comparison image refreshed with the selected palette.');
        const comparisonPage = new URL('/compare.html?measurement=SPL%20Horizontal%20Contour%203D&speaker0=Moondrop%20MM3A&speaker1=KEF%20R3', base);
        await page.goto(new URL('/customization.html', base).href);
        await page.locator('[name="layout_direction"]').selectOption('vertical');
        await page.goto(comparisonPage.href);
        await page.waitForFunction(() => document.querySelectorAll('#plotZone.graph-grid--compare-pair img').length === 2, null, { timeout: 120000 });
        await page.waitForFunction(() => [...document.querySelectorAll('#plotZone.graph-grid--compare-pair img')].every(image => image.dataset.renderUrl?.includes('contour_scale=hot') && image.src.startsWith('blob:') && image.complete && image.naturalWidth), null, { timeout: 180000 });
        console.log('Side-by-side 3D surfaces followed the contour preferences.');
        let placement = await page.locator('#plotZone.graph-grid--compare-pair img').evaluateAll(images => images.map(image => ({ x: image.getBoundingClientRect().x, y: image.getBoundingClientRect().y })));
        assert.ok(placement[1].y > placement[0].y && Math.abs(placement[1].x - placement[0].x) < 2, 'Vertical layout should stack the comparison');
        await page.goto(revelPage.href);
        await page.locator('#navtab [data-target="pane-4"] a').click();
        placement = await page.locator('#pane-4 .graph-pair').first().locator('.graph-cell').evaluateAll(cells => cells.map(cell => ({ x: cell.getBoundingClientRect().x, y: cell.getBoundingClientRect().y })));
        assert.ok(placement[1].y > placement[0].y && Math.abs(placement[1].x - placement[0].x) < 2, 'Vertical layout should stack reference and EQ');
        await page.goto(new URL('/customization.html', base).href);
        await page.locator('[name="layout_direction"]').selectOption('horizontal');
        await page.goto(comparisonPage.href);
        await page.waitForFunction(() => document.querySelectorAll('#plotZone.graph-grid--compare-pair img').length === 2, null, { timeout: 120000 });
        placement = await page.locator('#plotZone.graph-grid--compare-pair img').evaluateAll(images => images.map(image => ({ x: image.getBoundingClientRect().x, y: image.getBoundingClientRect().y })));
        assert.ok(placement[1].x > placement[0].x && Math.abs(placement[1].y - placement[0].y) < 2, 'Horizontal layout should put the comparison side by side');
        await page.setViewportSize({ width: 390, height: 844 });
        placement = await page.locator('#plotZone.graph-grid--compare-pair img').evaluateAll(images => images.map(image => ({ x: image.getBoundingClientRect().x, y: image.getBoundingClientRect().y })));
        assert.ok(placement[1].y > placement[0].y, 'A narrow viewport should stack the comparison');
        console.log('Comparison and reference/EQ pairs followed the layout preference.');
    }
    await page.setViewportSize({ width: 1400, height: 1100 });
    await page.goto(new URL('/eqs.html', base).href);
    await page.locator('#pagination nav').waitFor();
    await page.locator('#pagination .pagination-next').click();
    await page.waitForURL(/page=2/);
    await page.goto(new URL('/eqs.html?search=Klipsch%20RP-500M%20II', base).href);
    await page.getByRole('button', { name: 'menu-main' }).hover();
    await page.getByRole('button', { name: 'Dark theme', exact: true }).click();
    const eqModal = page.locator('[id^="eq-modal-compare-"]').first();
    await eqModal.waitFor({ state: 'attached' });
    const eqModalId = await eqModal.getAttribute('id');
    await page.locator(`[data-target="${eqModalId}"]`).click();
    await page.waitForFunction(id => {
        const image = document.getElementById(id).querySelector('picture img');
        return image.dataset.renderUrl?.includes('dark=1') && image.complete && image.naturalWidth && !image.hasAttribute('aria-busy');
    }, eqModalId, { timeout: 120000 });
    assert.equal(await eqModal.locator('source').getAttribute('media'), 'not all');
    console.log('EQ pagination and the dark comparison modal worked.');
    await eqModal.getByRole('button', { name: 'close' }).click();
    const detailStatuses = [];
    const recordDetailStatus = response => {
        if (response.url().includes('/graph-render/graph.webp')) detailStatuses.push(response.status());
    };
    page.on('response', recordDetailStatus);
    const detailId = eqModalId.replace('eq-modal-compare-', 'eq-modal-details-autoeq-');
    await page.locator(`[data-target="${detailId}"]`).click();
    const detailModal = page.locator(`[id="${detailId}"]`);
    const detailImage = detailModal.locator('picture img').last();
    await detailImage.scrollIntoViewIfNeeded();
    await page.waitForFunction(id => {
        const images = document.getElementById(id).querySelectorAll('picture img');
        const image = images[images.length - 1];
        return image?.dataset.renderUrl?.includes('measurement=filters_pir_hist_midrange') && image.dataset.renderUrl.includes('dark=1') && image.complete && image.naturalWidth && !image.hasAttribute('aria-busy');
    }, detailId, { timeout: 120000 });
    page.off('response', recordDetailStatus);
    assert.ok(!detailStatuses.includes(503), 'EQ detail graphs should not compete for the renderer');
    console.log('EQ detail graphs followed the selected theme.');
    await page.goto(new URL('/speakers/Klipsch%20RP-500M%20II/ErinsAudioCorner/index_eac.html', base).href);
    await page.locator('span.is-hidden-mobile').filter({ hasText: 'Data & EQ' }).click();
    const spider = page.locator('img[alt="Improvements made by EQ"]');
    await spider.scrollIntoViewIfNeeded();
    await page.waitForFunction(() => {
        const image = document.querySelector('img[alt="Improvements made by EQ"]');
        return image?.dataset.renderUrl?.includes('measurement=spider') && image.dataset.renderUrl.includes('dark=1') && image.complete && image.naturalWidth && getComputedStyle(image).visibility === 'visible';
    }, null, { timeout: 120000 });
    console.log('EQ spider followed the selected theme.');
    await page.goto(new URL('/customization.html', base).href);
    await page.evaluate(() => localStorage.clear());
    await page.reload();
    assert.equal(await page.locator('[name="markers_bw"]').isChecked(), true);
    assert.equal(await page.locator('[name="markers_color"]').isChecked(), false);
    await page.goto(new URL(path, base).href);
    await graph.waitFor({ state: 'visible' });
    const bwWithMarkers = await imageHash();
    await page.goto(new URL('/customization.html', base).href);
    await page.locator('[name="markers_bw"]').uncheck();
    await page.goto(new URL(path, base).href);
    await page.waitForFunction(() => {
        const image = document.querySelector('.graph img');
        return image?.dataset.renderUrl?.includes('markers=0') && image.complete && image.naturalWidth && getComputedStyle(image).visibility === 'visible';
    }, null, { timeout: 120000 });
    assert.notEqual(await imageHash(), bwWithMarkers, 'Turning off B&W markers should change the graph');
    await page.goto(new URL('/customization.html', base).href);
    await page.locator('[name="palette"]').selectOption('klippel');
    await page.goto(new URL(path, base).href);
    await page.waitForFunction(() => {
        const image = document.querySelector('.graph img');
        return image?.dataset.renderUrl?.includes('palette=klippel') && image.dataset.renderUrl.includes('markers=0') && image.complete && image.naturalWidth && getComputedStyle(image).visibility === 'visible';
    }, null, { timeout: 120000 });
    const klippelWithoutMarkers = await imageHash();
    await page.goto(new URL('/customization.html', base).href);
    await page.locator('[name="markers_color"]').check();
    assert.equal(await page.locator('[name="markers_bw"]').isChecked(), false);
    await page.goto(new URL(path, base).href);
    await page.waitForFunction(() => {
        const image = document.querySelector('.graph img');
        return image?.dataset.renderUrl?.includes('palette=klippel') && image.dataset.renderUrl.includes('markers=1') && image.complete && image.naturalWidth && getComputedStyle(image).visibility === 'visible';
    }, null, { timeout: 120000 });
    assert.notEqual(await imageHash(), klippelWithoutMarkers, 'Turning on color markers should change the graph');
    console.log('Independent B&W and color marker settings and the Klippel palette worked.');
    console.log('Graph preferences passed: light/dark and black/color images changed.');
} finally {
    await browser.close();
}
