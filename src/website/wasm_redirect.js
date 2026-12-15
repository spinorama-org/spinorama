// Redirect interactive graph/compare/similar pages to the GPUI WebGPU/WASM app
// when the browser supports WebGPU, while preserving static HTML + .webp
// pictures for crawlers, non-WebGPU browsers, and explicit ?static=1 requests.

export function buildWasmAppUrl(pathname, search = '') {
    const target = `${pathname || '/'}${search || ''}`;
    return `/app/?open=${encodeURIComponent(target)}`;
}

export function shouldRedirectToWasm(search = '') {
    const params = new URLSearchParams(search);
    const staticParam = params.get('static');
    if (staticParam === '1' || staticParam === 'true') {
        return false;
    }
    return true;
}

export async function maybeRedirectToWasm() {
    if (typeof window === 'undefined' || typeof navigator === 'undefined') {
        return false;
    }
    if (window.location.pathname.startsWith('/app/')) {
        return false;
    }
    if (!shouldRedirectToWasm(window.location.search)) {
        return false;
    }
    if (!navigator.gpu || typeof navigator.gpu.requestAdapter !== 'function') {
        return false;
    }
    try {
        const adapter = await navigator.gpu.requestAdapter();
        if (!adapter) {
            return false;
        }
        window.location.replace(
            buildWasmAppUrl(window.location.pathname, window.location.search)
        );
        return true;
    } catch {
        return false;
    }
}
