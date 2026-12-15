// @vitest-environment jsdom
import { describe, expect, it } from 'vitest';
import { buildWasmAppUrl, shouldRedirectToWasm, maybeRedirectToWasm } from './wasm_redirect.js';

describe('wasm_redirect', () => {
    it('builds deep-link URLs into /app/', () => {
        expect(buildWasmAppUrl('/speakers/KEF%20R3/ASR/asr/CEA2034.html', '')).toBe(
            '/app/?open=%2Fspeakers%2FKEF%2520R3%2FASR%2Fasr%2FCEA2034.html'
        );
        expect(buildWasmAppUrl('/compare.html', '?speaker0=KEF+R3&speaker1=Genelec+8341A')).toBe(
            '/app/?open=%2Fcompare.html%3Fspeaker0%3DKEF%2BR3%26speaker1%3DGenelec%2B8341A'
        );
    });

    it('disables redirect when ?static=1 or ?static=true is present', () => {
        expect(shouldRedirectToWasm('')).toBe(true);
        expect(shouldRedirectToWasm('?speaker0=KEF')).toBe(true);
        expect(shouldRedirectToWasm('?static=1')).toBe(false);
        expect(shouldRedirectToWasm('?speaker0=KEF&static=true')).toBe(false);
    });

    it('does not redirect when navigator.gpu is absent', async () => {
        expect(await maybeRedirectToWasm()).toBe(false);
    });
});
