import { afterEach, expect, it, vi } from 'vitest';
import { loadComparisonImage, loadPreferredSingleImage } from './comparison_images.js';

const image = () => {
    const img = document.createElement('img');
    document.body.appendChild(img);
    return img;
};
afterEach(() => { document.body.innerHTML = ''; vi.restoreAllMocks(); vi.unstubAllGlobals(); });

it('serializes comparisons and retries busy renders', async () => {
    let finish;
    const first = new Promise(resolve => { finish = resolve; });
    const blob = new Blob(['image'], { type: 'image/webp' });
    const fetch = vi.fn()
        .mockReturnValueOnce(first)
        .mockResolvedValueOnce({ ok: true, blob: async () => blob })
        .mockResolvedValueOnce({ ok: true, blob: async () => blob });
    vi.stubGlobal('fetch', fetch);
    vi.spyOn(URL, 'createObjectURL').mockReturnValue('blob:picture');
    vi.spyOn(URL, 'revokeObjectURL').mockImplementation(() => {});
    const a = image();
    const b = image();
    const failed = vi.fn();
    loadComparisonImage(a, '/a', failed);
    loadComparisonImage(b, '/b', failed);
    await vi.waitFor(() => expect(fetch).toHaveBeenCalledTimes(1));
    finish({ status: 503, headers: new Headers({ 'Retry-After': '0' }) });
    await vi.waitFor(() => expect(fetch).toHaveBeenCalledTimes(3));
    expect(fetch.mock.calls.map(call => call[0])).toEqual(['/a', '/a', '/b']);
    expect(a.src).toBe('blob:picture');
    expect(b.src).toBe('blob:picture');
    a.dispatchEvent(new Event('load'));
    expect(a.hasAttribute('aria-busy')).toBe(false);
    b.remove();
    await vi.waitFor(() => expect(URL.revokeObjectURL).toHaveBeenCalledTimes(2));
    expect(failed).not.toHaveBeenCalled();
});

it('does not replace a newer image when an obsolete request fails', async () => {
    let finish;
    vi.stubGlobal('fetch', vi.fn(() => new Promise(resolve => { finish = resolve; })));
    const stale = image();
    const failed = vi.fn();
    loadComparisonImage(stale, '/stale', failed);
    await vi.waitFor(() => expect(finish).toBeTypeOf('function'));
    stale.remove();
    finish({ ok: false, status: 404 });
    await new Promise(resolve => setTimeout(resolve, 0));
    expect(failed).not.toHaveBeenCalled();
});

it('keeps the static picture and reports when its preferences cannot be rendered', async () => {
    vi.stubGlobal('fetch', vi.fn().mockResolvedValue({ ok: false, status: 404 }));
    const img = image();
    img.src = '/fallback.webp';
    loadPreferredSingleImage(img, '/graph-render');
    await vi.waitFor(() => expect(document.querySelector('[role="status"]').textContent).toContain('could not be applied'));
    expect(img.getAttribute('src')).toBe('/fallback.webp');
    expect(img.hasAttribute('aria-busy')).toBe(false);
});
