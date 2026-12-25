#!/usr/bin/env node
/**
 * Serve build/wasm + dist assets with COOP/COEP headers and capture WebGPU
 * visual review screenshots across desktop, ultrawide, and phone viewports.
 */

import http from "node:http";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { chromium } from "playwright";

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const ROOT = path.resolve(__dirname, "..");

const args = process.argv.slice(2);
let outDir = path.join(ROOT, "target", "visual-review-wasm");
let wasmDir = path.join(ROOT, "build", "wasm");
let distDir = path.join(ROOT, "dist");

for (let i = 0; i < args.length; i++) {
  if (args[i] === "--output" && args[i + 1]) {
    outDir = path.resolve(args[++i]);
  } else if (args[i] === "--wasm-dir" && args[i + 1]) {
    wasmDir = path.resolve(args[++i]);
  } else if (args[i] === "--dist-dir" && args[i + 1]) {
    distDir = path.resolve(args[++i]);
  }
}

if (!fs.existsSync(path.join(wasmDir, "index.html"))) {
  console.error(`Missing WASM bundle at ${wasmDir}; run 'just build-wasm' first.`);
  process.exit(1);
}

const MIME = {
  ".html": "text/html; charset=utf-8",
  ".js": "application/javascript; charset=utf-8",
  ".wasm": "application/wasm",
  ".ttf": "font/ttf",
  ".json": "application/json; charset=utf-8",
  ".webp": "image/webp",
  ".jpg": "image/jpeg",
  ".jpeg": "image/jpeg",
  ".png": "image/png",
  ".svg": "image/svg+xml",
};

const VIEWPORTS = [
  { name: "desktop-1440", width: 1440, height: 900, scale: 1 },
  { name: "desktop-2560", width: 2560, height: 1440, scale: 1 },
  { name: "tablet-1024", width: 1024, height: 768, scale: 2 },
  { name: "phone-390", width: 390, height: 844, scale: 2 },
];

const server = http.createServer((req, res) => {
  const urlPath = decodeURIComponent((req.url || "/").split("?")[0]);
  const rel = urlPath === "/" ? "/index.html" : urlPath;
  const candidate = [path.join(wasmDir, rel), path.join(distDir, rel)].find(
    (p) => fs.existsSync(p) && fs.statSync(p).isFile(),
  );
  if (!candidate) {
    res.writeHead(404);
    res.end("not found");
    return;
  }
  res.writeHead(200, {
    "Content-Type": MIME[path.extname(candidate)] || "application/octet-stream",
    "Cross-Origin-Opener-Policy": "same-origin",
    "Cross-Origin-Embedder-Policy": "require-corp",
    "Cross-Origin-Resource-Policy": "same-origin",
  });
  fs.createReadStream(candidate).pipe(res);
});

await new Promise((resolve) => server.listen(0, "127.0.0.1", resolve));
const { port } = server.address();
const baseUrl = `http://127.0.0.1:${port}/`;

fs.mkdirSync(outDir, { recursive: true });
const manifest = [];
const failures = [];

let browser;
try {
  browser = await chromium.launch({
    headless: true,
    args: [
      "--enable-unsafe-webgpu",
      "--use-angle=metal",
      "--enable-features=Vulkan,WebGPU",
    ],
  });

  for (const vp of VIEWPORTS) {
    const page = await browser.newPage({
      viewport: { width: vp.width, height: vp.height },
      deviceScaleFactor: vp.scale,
    });
    const pageErrors = [];
    const failedUrls = [];
    page.on("pageerror", (err) => pageErrors.push(err.message));
    page.on("response", (resp) => {
      if (resp.status() >= 400 && !resp.url().includes("favicon.ico")) {
        failedUrls.push(`${resp.status()} ${resp.url()}`);
      }
    });

    await page.goto(baseUrl, { waitUntil: "domcontentloaded" });
    await page.waitForFunction(
      () =>
        document.documentElement.getAttribute("data-gpui-ready") === "true" ||
        Boolean(document.querySelector("#gpui-status.error")),
      { timeout: 20000 },
    );
    await page.waitForTimeout(2000);

    const status = await page.evaluate(() => ({
      ready: document.documentElement.getAttribute("data-gpui-ready") === "true",
      error: document.querySelector("#gpui-status.error")?.textContent || null,
      hasCanvas: Boolean(document.querySelector("canvas")),
    }));

    const pngPath = path.join(outDir, `wasm-browse-${vp.name}.png`);
    await page.screenshot({ path: pngPath });
    manifest.push({
      viewport: vp.name,
      width: vp.width,
      height: vp.height,
      scale: vp.scale,
      file: path.basename(pngPath),
      ready: status.ready,
      hasCanvas: status.hasCanvas,
      pageErrors,
      failedUrls,
    });

    if (!status.ready || !status.hasCanvas || status.error || pageErrors.length > 0) {
      failures.push(
        `${vp.name}: ready=${status.ready} canvas=${status.hasCanvas} error=${status.error} pageErrors=${JSON.stringify(pageErrors)}`,
      );
    }
    await page.close();
  }
} finally {
  if (browser) await browser.close();
  server.close();
}

fs.writeFileSync(
  path.join(outDir, "manifest.json"),
  JSON.stringify({ captures: manifest }, null, 2) + "\n",
);

console.log(`Captured ${manifest.length} WASM visual screenshots in ${outDir}`);
if (failures.length > 0) {
  console.error("WASM visual checks failed:\n" + failures.join("\n"));
  process.exit(1);
}
