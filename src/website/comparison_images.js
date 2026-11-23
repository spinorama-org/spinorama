// The renderer accepts one image at a time; serialize requests within this page.
let queue = Promise.resolve();

async function waitWhileConnected(image, milliseconds) {
    const end = Date.now() + milliseconds;
    while (image.isConnected && Date.now() < end) {
        await new Promise(resolve => setTimeout(resolve, Math.min(250, end - Date.now())));
    }
}

export function loadComparisonImage(image, url, onFailure) {
    image.setAttribute('aria-busy', 'true');
    image.dataset.renderUrl = url;
    const render = async () => {
        if (!image.isConnected) return;
        try {
            let response;
            for (let attempt = 0; attempt < 5; attempt++) {
                response = await fetch(url);
                if (!image.isConnected) return;
                if (response.status !== 503 || attempt === 4) break;
                const retry = response.headers.get('Retry-After');
                const seconds = retry && /^\d+$/.test(retry) ? Number(retry) :
                    retry ? (Date.parse(retry) - Date.now()) / 1000 : 2 ** attempt;
                await waitWhileConnected(image, Math.max(0, Number.isFinite(seconds) ? seconds : 1) * 1000);
                if (!image.isConnected) return;
            }
            if (!response.ok) throw new Error(`HTTP ${response.status}`);
            const blob = await response.blob();
            if (!image.isConnected) return;
            const objectUrl = URL.createObjectURL(blob);
            const observer = new MutationObserver(() => {
                if (!image.isConnected) cleanup();
            });
            const cleanup = () => {
                observer.disconnect();
                URL.revokeObjectURL(objectUrl);
                image.onload = null;
                image.onerror = null;
            };
            observer.observe(document, { childList: true, subtree: true });
            image.onload = () => {
                cleanup();
                image.removeAttribute('aria-busy');
            };
            image.onerror = () => {
                cleanup();
                if (image.isConnected) onFailure();
            };
            image.src = objectUrl;
        } catch {
            if (image.isConnected) onFailure();
        }
    };
    queue = queue.then(render, render);
}

export function loadPreferredSingleImage(image, url) {
    if (!url) return;
    const fallback = image.getAttribute('src');
    const status = document.createElement('span');
    status.className = 'is-size-7';
    status.setAttribute('role', 'status');
    image.after(status);
    loadComparisonImage(image, url, () => {
        image.removeAttribute('aria-busy');
        if (fallback) image.src = fallback;
        status.textContent = 'Graph preferences could not be applied.';
    });
}
