import { afterEach, expect, it, vi } from 'vitest';
import { createEqComparisonModal } from './eq_comparison_modal.js';

function modal() {
    document.body.innerHTML = '<div class="modal"><picture><source srcset="/static.webp" type="image/webp"><img src="/static.jpg"></picture></div>';
    return document.querySelector('.modal');
}

afterEach(() => {
    localStorage.clear();
    document.documentElement.dataset.theme = 'light';
    document.body.innerHTML = '';
    vi.restoreAllMocks();
    vi.unstubAllGlobals();
});

it('shows the selected dark comparison and restores the static picture for defaults', async () => {
    const root = modal();
    const image = root.querySelector('img');
    const source = root.querySelector('source');
    document.documentElement.dataset.theme = 'dark';
    vi.stubGlobal('fetch', vi.fn().mockResolvedValue({ ok: true, blob: async () => new Blob(['image']) }));
    vi.stubGlobal('Image', class { set src(value) { this.onload(); } });
    vi.spyOn(URL, 'createObjectURL').mockReturnValue('blob:dark');
    const revoke = vi.spyOn(URL, 'revokeObjectURL').mockImplementation(() => {});
    const update = createEqComparisonModal(root, 'Example Speaker');
    await update();
    expect(fetch.mock.calls[0][0]).toContain('dark=1');
    expect(fetch.mock.calls[0][0]).toContain('kind=speaker-overview');
    expect(source.media).toBe('not all');
    expect(image.getAttribute('src')).toBe('blob:dark');
    document.documentElement.dataset.theme = 'light';
    await update();
    expect(source.hasAttribute('media')).toBe(false);
    expect(image.getAttribute('src')).toBe('/static.jpg');
    expect(revoke).toHaveBeenCalledWith('blob:dark');
});

it('keeps the static comparison when rendering fails', async () => {
    const root = modal();
    document.documentElement.dataset.theme = 'dark';
    vi.stubGlobal('fetch', vi.fn().mockResolvedValue({ ok: false, status: 404 }));
    await createEqComparisonModal(root, 'Example Speaker')();
    expect(root.querySelector('source').hasAttribute('media')).toBe(false);
    expect(root.querySelector('img').getAttribute('src')).toBe('/static.jpg');
    expect(root.querySelector('[role=status]').textContent).toContain('could not be applied');
});

it('ignores an obsolete render after preferences return to defaults', async () => {
    const root = modal();
    let finish;
    document.documentElement.dataset.theme = 'dark';
    vi.stubGlobal('fetch', vi.fn(() => new Promise(resolve => { finish = resolve; })));
    const update = createEqComparisonModal(root, 'Example Speaker');
    const pending = update();
    await vi.waitFor(() => expect(finish).toBeTypeOf('function'));
    document.documentElement.dataset.theme = 'light';
    await update();
    finish({ ok: false, status: 404 });
    await pending;
    expect(root.querySelector('source').hasAttribute('media')).toBe(false);
    expect(root.querySelector('img').getAttribute('src')).toBe('/static.jpg');
    expect(root.querySelector('[role=status]').textContent).toBe('');
});

it('routes a detail picture to its own EQ graph', async () => {
    const root = modal();
    root.querySelector('source').setAttribute('srcset', '/speakers/Example%20Speaker/ASR/filters_on_auto.webp');
    document.documentElement.dataset.theme = 'dark';
    vi.stubGlobal('fetch', vi.fn().mockResolvedValue({ ok: true, blob: async () => new Blob(['image']) }));
    vi.stubGlobal('Image', class { set src(value) { this.onload(); } });
    vi.spyOn(URL, 'createObjectURL').mockReturnValue('blob:detail');
    vi.spyOn(URL, 'revokeObjectURL').mockImplementation(() => {});
    const update = createEqComparisonModal(root, 'Example Speaker');
    await update();
    const params = new URLSearchParams(fetch.mock.calls[0][0].split('?')[1]);
    expect(params.get('measurement')).toBe('filters_on_auto');
    expect(params.get('origin')).toBe('ASR');
    expect(params.get('version')).toBe('filters');
    await update();
    expect(fetch).toHaveBeenCalledTimes(1);
});

it('serializes visible graphs and skips an obsolete queued request', async () => {
    document.body.innerHTML = '<div class="modal"><picture><source srcset="/speakers/A/Lab/filters_on_auto.webp"><img src="/a.jpg"></picture><picture><source srcset="/speakers/A/Lab/filters_lw_auto.webp"><img src="/b.jpg"></picture></div>';
    const root = document.querySelector('.modal');
    const pictures = root.querySelectorAll('picture');
    document.documentElement.dataset.theme = 'dark';
    let finish;
    const fetchMock = vi.fn().mockImplementationOnce(() => new Promise(resolve => { finish = resolve; }));
    vi.stubGlobal('fetch', fetchMock);
    vi.stubGlobal('Image', class { set src(value) { this.onload(); } });
    vi.spyOn(URL, 'createObjectURL').mockReturnValue('blob:graph');
    vi.spyOn(URL, 'revokeObjectURL').mockImplementation(() => {});
    const first = createEqComparisonModal(root, 'A', pictures[0]);
    const second = createEqComparisonModal(root, 'A', pictures[1]);
    const pendingFirst = first();
    const pendingSecond = second();
    await vi.waitFor(() => expect(fetchMock).toHaveBeenCalledTimes(1));
    document.documentElement.dataset.theme = 'light';
    await second();
    finish({ ok: true, blob: async () => new Blob(['image']) });
    await Promise.all([pendingFirst, pendingSecond]);
    expect(fetchMock).toHaveBeenCalledTimes(1);
    expect(pictures[1].querySelector('img').getAttribute('src')).toBe('/b.jpg');
});

it('clears the loading indicator when returning to an already displayed preference', async () => {
    const root = modal();
    document.documentElement.dataset.theme = 'dark';
    let finish;
    const fetchMock = vi.fn().mockResolvedValueOnce({ ok: true, blob: async () => new Blob(['image']) })
        .mockImplementationOnce(() => new Promise(resolve => { finish = resolve; }));
    vi.stubGlobal('fetch', fetchMock);
    vi.stubGlobal('Image', class { set src(value) { this.onload(); } });
    vi.spyOn(URL, 'createObjectURL').mockReturnValue('blob:dark');
    vi.spyOn(URL, 'revokeObjectURL').mockImplementation(() => {});
    const update = createEqComparisonModal(root, 'Example');
    await update();
    localStorage.setItem('spinorama-graph-colors', 'color');
    const pending = update();
    await vi.waitFor(() => expect(finish).toBeTypeOf('function'));
    localStorage.removeItem('spinorama-graph-colors');
    await update();
    expect(root.querySelector('img').hasAttribute('aria-busy')).toBe(false);
    expect(root.querySelector('[role=status]').textContent).toBe('');
    finish({ ok: false, status: 404 });
    await pending;
    expect(root.querySelector('img').getAttribute('src')).toBe('blob:dark');
});
