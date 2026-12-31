#!/usr/bin/env node
/**
 * Serve build/wasm + dist assets + a lightweight local /v1/ API fixture shim
 * with COOP/COEP headers and capture WebGPU visual review screenshots across
 * desktop, tablet, and comprehensive iPhone viewports (portrait 390x844,
 * iPhone SE 320x568, landscape 844x390, and dark mode).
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
let privateDir = path.join(ROOT, "dist-private");
const fixturesDir = path.join(ROOT, "crates", "spinorama-native-ui", "tests", "fixtures");
let iphoneOnly = false;

for (let i = 0; i < args.length; i++) {
  if (args[i] === "--output" && args[i + 1]) {
    outDir = path.resolve(args[++i]);
  } else if (args[i] === "--wasm-dir" && args[i + 1]) {
    wasmDir = path.resolve(args[++i]);
  } else if (args[i] === "--dist-dir" && args[i + 1]) {
    distDir = path.resolve(args[++i]);
  } else if (args[i] === "--private-dir" && args[i + 1]) {
    privateDir = path.resolve(args[++i]);
  } else if (args[i] === "--iphone-only") {
    iphoneOnly = true;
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

const COOP_HEADERS = {
  "Cross-Origin-Opener-Policy": "same-origin",
  "Cross-Origin-Embedder-Policy": "require-corp",
  "Cross-Origin-Resource-Policy": "same-origin",
};

const DESKTOP_AND_TABLET_CAPTURES = [
  { name: "browse-desktop-1440", width: 1440, height: 900, scale: 1, colorScheme: "light", open: null },
  { name: "browse-desktop-2560", width: 2560, height: 1440, scale: 1, colorScheme: "light", open: null },
  { name: "browse-tablet-1024", width: 1024, height: 768, scale: 2, colorScheme: "light", open: null },
  {
    name: "gallery-desktop-1200",
    width: 1200,
    height: 900,
    scale: 2,
    colorScheme: "light",
    open: "https://www.spinorama.org/speakers/KEF%20R3/ASR/index_asr.html",
    waitMs: 3000,
  },
  {
    name: "contour-desktop-1200",
    width: 1200,
    height: 900,
    scale: 2,
    colorScheme: "light",
    open: "https://www.spinorama.org/speakers/KEF%20R3/ASR/asr/SPL%20Horizontal%20Contour.html",
    waitMs: 2800,
  },
  {
    name: "contour3d-desktop-1200",
    width: 1200,
    height: 900,
    scale: 2,
    colorScheme: "light",
    open: "https://www.spinorama.org/speakers/KEF%20R3/ASR/asr/SPL%20Horizontal%20Contour%203D.html",
    waitMs: 3000,
  },
  {
    name: "compare-contour3d-desktop-1200",
    width: 1200,
    height: 900,
    scale: 2,
    colorScheme: "light",
    open: "https://www.spinorama.org/compare.html?speaker0=KEF+R3&origin0=ASR&version0=asr&speaker1=Genelec+8341A&origin1=ASR&version1=asr-vertical&measurement=SPL+Horizontal+Contour+3D",
    waitMs: 3200,
  },
];

const IPHONE_CAPTURES = [
  // Browse across iPhone 15 (390x844), iPhone SE (320x568), landscape (844x390 / 780x360), dark mode.
  { name: "browse-phone-390", width: 390, height: 844, scale: 3, colorScheme: "light", open: null, mobile: true },
  { name: "browse-phone-390-dark", width: 390, height: 844, scale: 3, colorScheme: "dark", open: null, mobile: true },
  { name: "browse-phone-small-320", width: 320, height: 568, scale: 2, colorScheme: "light", open: null, mobile: true },
  { name: "browse-phone-landscape-780", width: 780, height: 360, scale: 2, colorScheme: "light", open: null, mobile: true },
  // Core iPhone screen journeys via ?open= deep links.
  {
    name: "iphone-390-cea2034",
    width: 390,
    height: 844,
    scale: 3,
    colorScheme: "light",
    open: "https://www.spinorama.org/speakers/KEF%20R3/ASR/asr/CEA2034.html",
    mobile: true,
    waitMs: 2800,
  },
  {
    name: "iphone-390-cea2034-dark",
    width: 390,
    height: 844,
    scale: 3,
    colorScheme: "dark",
    open: "https://www.spinorama.org/speakers/KEF%20R3/ASR/asr/CEA2034.html",
    mobile: true,
    waitMs: 2800,
  },
  {
    name: "iphone-320-cea2034",
    width: 320,
    height: 568,
    scale: 2,
    colorScheme: "light",
    open: "https://www.spinorama.org/speakers/KEF%20R3/ASR/asr/CEA2034.html",
    mobile: true,
    waitMs: 2800,
  },
  {
    name: "iphone-844-landscape-cea2034",
    width: 844,
    height: 390,
    scale: 3,
    colorScheme: "light",
    open: "https://www.spinorama.org/speakers/KEF%20R3/ASR/asr/CEA2034.html",
    mobile: true,
    waitMs: 2800,
  },
  {
    name: "iphone-390-contour",
    width: 390,
    height: 844,
    scale: 3,
    colorScheme: "light",
    open: "https://www.spinorama.org/speakers/KEF%20R3/ASR/asr/SPL%20Horizontal%20Contour.html",
    mobile: true,
    waitMs: 2800,
  },
  {
    name: "iphone-390-contour3d",
    width: 390,
    height: 844,
    scale: 3,
    colorScheme: "light",
    open: "https://www.spinorama.org/speakers/KEF%20R3/ASR/asr/SPL%20Horizontal%20Contour%203D.html",
    mobile: true,
    waitMs: 3000,
  },
  {
    name: "iphone-390-compare-contour3d",
    width: 390,
    height: 844,
    scale: 3,
    colorScheme: "light",
    open: "https://www.spinorama.org/compare.html?speaker0=KEF+R3&origin0=ASR&version0=asr&speaker1=Genelec+8341A&origin1=ASR&version1=asr-vertical&measurement=SPL+Horizontal+Contour+3D",
    mobile: true,
    waitMs: 3200,
  },
  {
    name: "iphone-844-landscape-contour",
    width: 844,
    height: 390,
    scale: 3,
    colorScheme: "light",
    open: "https://www.spinorama.org/speakers/KEF%20R3/ASR/asr/SPL%20Horizontal%20Contour.html",
    mobile: true,
    waitMs: 2800,
  },
  {
    name: "iphone-390-gallery",
    width: 390,
    height: 844,
    scale: 3,
    colorScheme: "light",
    open: "https://www.spinorama.org/speakers/KEF%20R3/ASR/index_asr.html",
    mobile: true,
    waitMs: 3000,
  },
  {
    name: "iphone-390-compare",
    width: 390,
    height: 844,
    scale: 3,
    colorScheme: "light",
    open: "https://www.spinorama.org/compare.html?speaker0=KEF+R3&origin0=ASR&version0=asr&speaker1=Genelec+8341A&origin1=ASR&version1=asr-vertical&measurement=CEA2034",
    mobile: true,
    waitMs: 3000,
  },
  {
    name: "iphone-390-headphones",
    width: 390,
    height: 844,
    scale: 3,
    colorScheme: "light",
    open: "https://www.spinorama.org/headphones.html",
    mobile: true,
    waitMs: 2400,
  },
  {
    name: "iphone-390-ranking",
    width: 390,
    height: 844,
    scale: 3,
    colorScheme: "light",
    open: "https://www.spinorama.org/scores.html",
    mobile: true,
    waitMs: 2400,
  },
  {
    name: "iphone-390-statistics",
    width: 390,
    height: 844,
    scale: 3,
    colorScheme: "light",
    open: "https://www.spinorama.org/statistics.html",
    mobile: true,
    waitMs: 2400,
  },
  {
    name: "iphone-390-eq",
    width: 390,
    height: 844,
    scale: 3,
    colorScheme: "light",
    open: "https://www.spinorama.org/eqs.html",
    mobile: true,
    waitMs: 2400,
  },
  {
    name: "iphone-390-settings",
    width: 390,
    height: 844,
    scale: 3,
    colorScheme: "light",
    open: "https://www.spinorama.org/customization.html",
    mobile: true,
    waitMs: 2400,
  },
];

const CAPTURES = iphoneOnly
  ? IPHONE_CAPTURES
  : [...DESKTOP_AND_TABLET_CAPTURES, ...IPHONE_CAPTURES];

function findSpeakerVersionDir(speaker, version) {
  const speakerRoot = path.join(privateDir, "speakers", speaker);
  if (!fs.existsSync(speakerRoot)) return null;
  for (const origin of fs.readdirSync(speakerRoot)) {
    const candidate = path.join(speakerRoot, origin, version);
    if (fs.existsSync(candidate) && fs.statSync(candidate).isDirectory()) {
      return candidate;
    }
  }
  return null;
}

function readMeasurementJson(speaker, version, graph) {
  const dir = findSpeakerVersionDir(speaker, version);
  if (dir) {
    const file = path.join(dir, `${graph}.json`);
    if (fs.existsSync(file)) {
      return fs.readFileSync(file);
    }
  }
  // Offline fallback to checked-in fixtures when dist-private is absent.
  const lower = graph.toLowerCase();
  const fixture = lower.includes("contour") || lower.includes("globe")
    ? path.join(fixturesDir, "kef-r3-asr-contour.json")
    : path.join(fixturesDir, "kef-r3-asr-cea2034.json");
  return fs.existsSync(fixture) ? fs.readFileSync(fixture) : null;
}

function sendJson(res, status, payload) {
  const body = Buffer.isBuffer(payload) ? payload : Buffer.from(JSON.stringify(payload));
  res.writeHead(status, {
    ...COOP_HEADERS,
    "Content-Type": "application/json; charset=utf-8",
    "Content-Length": body.length,
  });
  res.end(body);
}

function handleApi(req, res, urlPath) {
  if (urlPath === "/v1/session") {
    sendJson(res, 200, {});
    return true;
  }
  if (urlPath === "/v1/catalog/speakers") {
    const meta = path.join(distDir, "json", "metadata.json");
    if (fs.existsSync(meta)) {
      sendJson(res, 200, fs.readFileSync(meta));
      return true;
    }
  }
  if (urlPath === "/v1/catalog/headphones") {
    const meta = path.join(distDir, "json", "headphone_metadata.json");
    if (fs.existsSync(meta)) {
      sendJson(res, 200, fs.readFileSync(meta));
      return true;
    }
  }
  if (urlPath === "/v1/speakers") {
    const meta = path.join(distDir, "json", "metadata.json");
    if (fs.existsSync(meta)) {
      const names = Object.keys(JSON.parse(fs.readFileSync(meta, "utf-8"))).sort();
      sendJson(res, 200, names);
      return true;
    }
  }
  const mList = urlPath.match(/^\/v1\/(?:app\/)?speaker\/([^/]+)\/version\/([^/]+)\/measurements$/);
  if (mList) {
    const [, speaker, version] = mList;
    const dir = findSpeakerVersionDir(speaker, version);
    const names = dir
      ? fs
          .readdirSync(dir)
          .filter((f) => f.endsWith(".json"))
          .map((f) => f.slice(0, -5))
          .sort()
      : ["CEA2034", "Early Reflections", "On Axis", "SPL Horizontal Contour"];
    sendJson(res, 200, names);
    return true;
  }
  const mBatch = urlPath.match(
    /^\/v1\/(?:app\/)?speaker\/([^/]+)\/version\/([^/]+)\/measurements\/batch$/,
  );
  if (mBatch && req.method === "POST") {
    const [, speaker, version] = mBatch;
    let raw = "";
    req.on("data", (chunk) => {
      raw += chunk;
    });
    req.on("end", () => {
      let graphs = [];
      try {
        const parsed = JSON.parse(raw || "{}");
        graphs = Array.isArray(parsed.graphs) ? parsed.graphs : [];
      } catch {
        graphs = [];
      }
      const out = {};
      for (const graph of graphs) {
        const data = readMeasurementJson(speaker, version, graph);
        if (data) {
          out[graph] = JSON.parse(data.toString("utf-8"));
        }
      }
      sendJson(res, 200, out);
    });
    return true;
  }
  const mSingle = urlPath.match(
    /^\/v1\/(?:app\/)?speaker\/([^/]+)\/version\/([^/]+)\/measurements\/(.+)$/,
  );
  if (mSingle) {
    const [, speaker, version, graph] = mSingle;
    const data = readMeasurementJson(speaker, version, graph);
    if (data) {
      sendJson(res, 200, data);
      return true;
    }
  }
  const mVersions = urlPath.match(/^\/v1\/(?:app\/)?speaker\/([^/]+)\/versions$/);
  if (mVersions) {
    const [, speaker] = mVersions;
    const speakerRoot = path.join(privateDir, "speakers", speaker);
    const versions = [];
    if (fs.existsSync(speakerRoot)) {
      for (const origin of fs.readdirSync(speakerRoot)) {
        const originDir = path.join(speakerRoot, origin);
        if (!fs.statSync(originDir).isDirectory()) continue;
        for (const v of fs.readdirSync(originDir)) {
          if (fs.statSync(path.join(originDir, v)).isDirectory()) versions.push(v);
        }
      }
    }
    sendJson(res, 200, versions.length > 0 ? versions : ["asr"]);
    return true;
  }
  return false;
}

const server = http.createServer((req, res) => {
  const urlPath = decodeURIComponent((req.url || "/").split("?")[0]);
  if (urlPath.startsWith("/v1/") && handleApi(req, res, urlPath)) {
    return;
  }
  const rel = urlPath === "/" ? "/index.html" : urlPath;
  const candidate = [
    path.join(wasmDir, rel),
    path.join(distDir, rel),
    path.join(privateDir, rel),
  ].find((p) => fs.existsSync(p) && fs.statSync(p).isFile());
  if (!candidate) {
    res.writeHead(404, COOP_HEADERS);
    res.end("not found");
    return;
  }
  res.writeHead(200, {
    ...COOP_HEADERS,
    "Content-Type": MIME[path.extname(candidate)] || "application/octet-stream",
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
  const launchArgs = [
    "--enable-unsafe-webgpu",
    "--enable-features=Vulkan,WebGPU",
  ];
  if (process.platform === "darwin") {
    launchArgs.push("--use-angle=metal");
  }
  browser = await chromium.launch({
    headless: true,
    args: launchArgs,
  });

  for (const vp of CAPTURES) {
    const context = await browser.newContext({
      viewport: { width: vp.width, height: vp.height },
      deviceScaleFactor: vp.scale,
      colorScheme: vp.colorScheme,
      hasTouch: Boolean(vp.mobile),
      isMobile: Boolean(vp.mobile),
    });
    const page = await context.newPage();
    const pageErrors = [];
    const failedUrls = [];
    page.on("pageerror", (err) => pageErrors.push(err.message));
    page.on("response", (resp) => {
      const url = resp.url();
      if (
        resp.status() >= 400 &&
        !url.includes("favicon.ico") &&
        !url.includes("/pictures/")
      ) {
        failedUrls.push(`${resp.status()} ${url}`);
      }
    });

    const targetUrl = vp.open
      ? `${baseUrl}?open=${encodeURIComponent(vp.open)}`
      : baseUrl;
    await page.goto(targetUrl, { waitUntil: "domcontentloaded" });
    await page.waitForFunction(
      () =>
        document.documentElement.getAttribute("data-gpui-ready") === "true" ||
        Boolean(document.querySelector("#gpui-status.error")),
      { timeout: 25000 },
    );
    await page.waitForTimeout(vp.waitMs || 2000);

    const status = await page.evaluate(() => ({
      ready: document.documentElement.getAttribute("data-gpui-ready") === "true",
      error: document.querySelector("#gpui-status.error")?.textContent || null,
      hasCanvas: Boolean(document.querySelector("canvas")),
    }));

    const pngPath = path.join(outDir, `wasm-${vp.name}.png`);
    await page.screenshot({ path: pngPath });
    manifest.push({
      capture: vp.name,
      width: vp.width,
      height: vp.height,
      scale: vp.scale,
      colorScheme: vp.colorScheme,
      open: vp.open,
      file: path.basename(pngPath),
      ready: status.ready,
      hasCanvas: status.hasCanvas,
      pageErrors,
      failedUrls,
    });

    if (
      !status.ready ||
      !status.hasCanvas ||
      status.error ||
      pageErrors.length > 0 ||
      failedUrls.length > 0
    ) {
      failures.push(
        `${vp.name}: ready=${status.ready} canvas=${status.hasCanvas} error=${status.error} pageErrors=${JSON.stringify(pageErrors)} failedUrls=${JSON.stringify(failedUrls)}`,
      );
    }
    await context.close();
  }

  // Verify direct /app/ load without WebGPU falls back cleanly instead of hanging.
  const noGpuContext = await browser.newContext({
    viewport: { width: 390, height: 844 },
    deviceScaleFactor: 3,
    hasTouch: true,
    isMobile: true,
  });
  const noGpuPage = await noGpuContext.newPage();
  await noGpuPage.addInitScript(() => {
    Object.defineProperty(navigator, "gpu", { value: undefined, configurable: true });
  });
  await noGpuPage.goto(`${baseUrl}?open=/speakers/KEF%20R3`, { waitUntil: "domcontentloaded" });
  await noGpuPage.waitForFunction(
    () =>
      Boolean(document.querySelector("#gpui-status.error")) ||
      window.location.search.includes("static=1"),
    { timeout: 10000 },
  );
  const noGpuStatus = await noGpuPage.evaluate(() => ({
    href: window.location.href,
    hasFallbackLink: Boolean(document.querySelector("#gpui-status a[href*='static=1']")),
  }));
  if (!noGpuStatus.href.includes("static=1") && !noGpuStatus.hasFallbackLink) {
    failures.push(`no-webgpu: expected static fallback redirect or link, got ${JSON.stringify(noGpuStatus)}`);
  }
  await noGpuContext.close();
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
