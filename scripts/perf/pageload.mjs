#!/usr/bin/env node
// Measure cold page loads of the shipped HTML pages in headless Chrome over the
// DevTools protocol, with no dependency beyond Node's built-in WebSocket.
//
// usage: node scripts/perf/pageload.mjs <chrome> <base-url> <runs> <budget-ms> [--slow-flows] <page>...
// --slow-flows exercises the shipped site on 400 ms RTT, 500/250 kbit/s.
// It loads each page in English and Portuguese. Only the section deliberately
// moved by the final filter is reported separately from unexpected shifts.
//
// Every sample opens a fresh tab with the HTTP cache disabled, so it is a cold
// load of the page and every subresource it requests; one unmeasured load per
// page and viewport warms the browser process first. For each page at a
// desktop and a phone-sized viewport it reports the median, p95 and maximum
// of loadEventEnd and of largest contentful paint (milliseconds from
// navigation start) and the bytes transferred, with every raw sample.
// After load, image decode and font readiness, LCP must remain unchanged for
// 250 ms within a 5-second observation deadline. Later dynamic content is
// outside this bounded measurement; this is not a page-lifetime LCP metric.
//
// It fails closed: a sample counts only when the document and every
// subresource loaded, every image decoded, no Content-Security-Policy
// violation fired, and both timings are finite and positive. The run exits 1
// when any measured load or paint reaches the budget, and 2 on
// a broken sample or measurement error. Default runs are unthrottled.
import { spawn } from "node:child_process";
import { mkdtempSync, readFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

const [chrome, base, runsText, budgetText, ...pages] = process.argv.slice(2);
const slowFlows = pages[0] === "--slow-flows";
if (slowFlows) pages.shift();
const runs = Number(runsText);
const budget = Number(budgetText);
if (!chrome || !base || !Number.isInteger(runs) || runs < 1 || !Number.isFinite(budget) || budget <= 0 || pages.length === 0) {
  console.error("usage: pageload.mjs <chrome> <base-url> <runs> <budget-ms> [--slow-flows] <page>...");
  process.exit(2);
}
const VIEWPORTS = [
  { name: "desktop", width: 1280, height: 800, mobile: false, deviceScaleFactor: 1 },
  { name: "mobile", width: 390, height: 844, mobile: true, deviceScaleFactor: 3 },
];
const LOCALES = slowFlows ? ["en-US", "pt-BR"] : ["en-US"];
const STEP_DEADLINE_MS = 15_000;
const PAINT_DEADLINE_MS = 5_000;
const PAINT_QUIET_MS = 250;

const profile = mkdtempSync(join(tmpdir(), "devtrim-pageload-"));
const browser = spawn(chrome, [
  "--headless=new",
  "--lang=en-US",
  "--remote-debugging-port=0",
  `--user-data-dir=${profile}`,
  "--no-first-run",
  "--no-default-browser-check",
  "--disable-extensions",
  "--disable-background-networking",
  "--disable-component-update",
  "about:blank",
], { stdio: "ignore" });
let browserError;
browser.on("error", (error) => { browserError = error; });

// Chrome keeps writing its profile until it exits, so remove it only after exit.
async function cleanup() {
  if (browser.pid !== undefined && browser.exitCode === null && browser.signalCode === null) {
    const exited = new Promise((resolve) => browser.once("exit", resolve));
    browser.kill();
    await exited;
  }
  // A Chrome helper can finish a profile write after the parent exits.
  rmSync(profile, { recursive: true, force: true, maxRetries: 3 });
}

function deadline(promise, what) {
  let timer;
  const expired = new Promise((_, reject) => {
    timer = setTimeout(() => reject(new Error(`${what} did not finish within ${STEP_DEADLINE_MS} ms`)), STEP_DEADLINE_MS);
  });
  return Promise.race([promise, expired]).finally(() => clearTimeout(timer));
}

async function endpoint() {
  // Chrome can create the file before it has finished writing the port and browser UUID.
  const browserPath = /^\/devtools\/browser\/[0-9a-f]{8}(?:-[0-9a-f]{4}){3}-[0-9a-f]{12}$/i;
  for (let attempt = 0; attempt < 150; attempt++) {
    if (browserError) throw new Error(`Chrome could not start: ${browserError.message}`);
    if (browser.exitCode !== null || browser.signalCode !== null) {
      throw new Error(`Chrome exited before connecting (${browser.signalCode ?? browser.exitCode})`);
    }
    try {
      const [port, path, extra] = readFileSync(join(profile, "DevToolsActivePort"), "utf8").trim().split(/\r?\n/);
      if (extra === undefined && /^[1-9]\d{0,4}$/.test(port) && Number(port) <= 65535 && browserPath.test(path)) {
        return `ws://127.0.0.1:${port}${path}`;
      }
    } catch (error) {
      if (error.code !== "ENOENT") throw error;
    }
    await new Promise((resolve) => setTimeout(resolve, 100));
  }
  throw new Error("Chrome did not publish a DevTools endpoint");
}

function connect(url) {
  const socket = new WebSocket(url);
  let next = 0;
  const pending = new Map();
  const listeners = new Set();
  socket.onmessage = ({ data }) => {
    const message = JSON.parse(data);
    if (message.id !== undefined && pending.has(message.id)) {
      const { resolve, reject } = pending.get(message.id);
      pending.delete(message.id);
      if (message.error) reject(new Error(message.error.message));
      else resolve(message.result);
    } else {
      for (const listener of listeners) listener(message);
    }
  };
  const send = (method, params = {}, sessionId) =>
    deadline(new Promise((resolve, reject) => {
      const id = ++next;
      pending.set(id, { resolve, reject });
      socket.send(JSON.stringify({ id, method, params, sessionId }));
    }), method);
  const once = (method, sessionId) =>
    deadline(new Promise((resolve) => {
      const listener = (message) => {
        if (message.method === method && message.sessionId === sessionId) {
          listeners.delete(listener);
          resolve(message.params);
        }
      };
      listeners.add(listener);
    }), method);
  return new Promise((resolve, reject) => {
    socket.onopen = () => resolve({ send, once, close: () => socket.close() });
    socket.onerror = () => reject(new Error("DevTools connection failed"));
  });
}

// Runs before any page script; CDP-injected scripts are not subject to the
// page's CSP, so they can observe the violations it reports.
const observe = (locale) => `
  // Every sample is a first visit, with no language or theme saved by the last one.
  try { localStorage.clear(); } catch {}
  Object.defineProperty(navigator, "languages", { get: () => ["${locale}", "en"] });
  Object.defineProperty(navigator, "language", { get: () => "${locale}" });
  window.__shifts = [];
  if (${slowFlows} && !PerformanceObserver.supportedEntryTypes.includes("layout-shift")) {
    window.__shifts.push({error: "LayoutShift API unavailable"});
  }
  if (${slowFlows}) new PerformanceObserver((list) => {
    for (const entry of list.getEntries()) {
      window.__shifts.push({
        ms: entry.startTime, value: entry.value, recentInput: entry.hadRecentInput,
        sources: entry.sources.map(({ node }) => {
          const el = node?.nodeType === Node.TEXT_NODE ? node.parentElement : node;
          return el?.id || el?.className || el?.nodeName;
        }),
        movement: entry.sources.map(({ previousRect: a, currentRect: b }) =>
          [a.x, a.y, b.x, b.y]),
      });
    }
  }).observe({ type: "layout-shift", buffered: true });
  window.__lcp = 0;
  window.__lcpElementId = null;
  window.__csp = [];
  window.__paintWaiter = null;
  new PerformanceObserver((list) => {
    for (const entry of list.getEntries()) {
      window.__lcp = entry.startTime;
      window.__lcpElementId = entry.id || null;
    }
    if (window.__lcp > 0) window.__paintWaiter?.();
  }).observe({ type: "largest-contentful-paint", buffered: true });
  document.addEventListener("securitypolicyviolation", (event) => {
    window.__csp.push(event.violatedDirective + " " + event.blockedURI);
  });
`;

const READ = `(async () => {
  const images = [...document.images].filter((image) => image.loading !== "lazy" || image.complete);
  const undecoded = [];
  for (const image of images) {
    try { await image.decode(); } catch { undecoded.push(image.currentSrc || image.src); }
    if (image.naturalWidth === 0) undecoded.push(image.currentSrc || image.src);
  }
  await document.fonts.ready;
  // A first paint can precede a larger candidate. Require a quiet observation
  // window after readiness; a blank or continuously changing page times out.
  const paintSettled = await new Promise((resolve) => {
    let quietTimer;
    const finish = (settled) => {
      clearTimeout(quietTimer);
      clearTimeout(timer);
      window.__paintWaiter = null;
      resolve(settled);
    };
    const timer = setTimeout(() => finish(false), ${PAINT_DEADLINE_MS});
    window.__paintWaiter = () => {
      clearTimeout(quietTimer);
      quietTimer = setTimeout(() => finish(true), ${PAINT_QUIET_MS});
    };
    if (window.__lcp > 0) window.__paintWaiter();
  });
  const [navigation] = performance.getEntriesByType("navigation");
  const resources = performance.getEntriesByType("resource");
  return JSON.stringify({
    status: navigation.responseStatus,
    load: navigation.loadEventEnd,
    lcp: window.__lcp,
    lcp_element_id: window.__lcpElementId,
    paintSettled,
    visibility: document.visibilityState,
    bytes: navigation.transferSize + resources.reduce((sum, r) => sum + r.transferSize, 0),
    failed: resources.filter((r) => r.responseStatus >= 400 || r.responseStatus === 0).map((r) => r.name),
    undecoded,
    csp: window.__csp,
    shifts: window.__shifts,
  });
})()`;

async function exerciseSite() {
  const settle = () => new Promise(resolve => setTimeout(resolve, 300));
  const filter = document.querySelector("#filter");
  const list = document.querySelector("#folders");
  const language = document.querySelector("#lang-toggle");
  const page = location.pathname.split("/").at(-1);
  if (page === "dashboard.html" && !list) throw new Error("Missing dashboard folders");
  if (page === "MANUAL.html" && !filter) throw new Error("Missing manual search");
  // New static pages share the load checks without having to implement the
  // landing page's walkthrough, language picker or install command.
  if (!list && !["", "index.html", "MANUAL.html"].includes(page)) return {};
  const portuguese = language?.textContent === "PT";
  if (!list && language?.textContent !== (navigator.language === "pt-BR" ? "PT" : "EN")) {
    throw new Error("Page did not use the requested language");
  }
  const translated = () => {
    if (document.documentElement.lang !== "en") throw new Error("Only translated parts may say they are Portuguese");
    const guarantees = document.querySelector(".pillars");
    if (guarantees && guarantees.querySelectorAll("code").length !== 4) throw new Error("Translating dropped code markup");
  };
  translated();
  let find;
  const rows = new Set([...document.querySelectorAll(".bar-links a")].filter(a => a.offsetHeight).map(a => a.offsetTop));
  if (rows.size > 1) throw new Error("The header links take more than one row");
  if (list) {
    // Use a synthetic devtrim dashboard with at least 201 direct children.
    const more = document.querySelector("#more");
    const search = document.querySelector("#search");
    const first = list.firstElementChild;
    if (list.childElementCount !== 100 || more.hidden) throw new Error("Expected a paginated dashboard");
    more.focus();
    more.click();
    await settle();
    if (list.firstElementChild !== first || list.childElementCount !== 200 ||
        !list.children[100].contains(document.activeElement)) throw new Error("Pagination lost rows or focus");
    for (const query of ["<>[no-matches]⚡", ""]) {
      search.focus();
      search.value = query;
      search.dispatchEvent(new Event("input"));
      await settle();
      if (list.querySelectorAll(".folder-row").length !== (query ? 0 : 100)) {
        throw new Error("Dashboard search did not reset its results");
      }
    }
  } else if (filter) {
    const links = [...document.querySelectorAll("#toc-list a")];
    const sections = [...document.querySelectorAll("main > section")];
    if (!sections.length || sections.some(s => !links.some(a => a.hash === "#" + s.id))) {
      throw new Error("Missing contents link");
    }
    const scale = document.querySelector(".scale-strip");
    if (scale?.children.length !== 10 || !["flex", "grid"].includes(getComputedStyle(scale).display)) {
      throw new Error("Missing or unstyled danger scale");
    }
    if (innerWidth >= 1024 && document.querySelector(".toc").getBoundingClientRect().right >
        document.querySelector("main").getBoundingClientRect().left) throw new Error("Manual columns overlap");
    const background = () => getComputedStyle(document.body).backgroundColor;
    const original = background();
    document.querySelector("#theme-toggle").click();
    await settle();
    if (background() === original) throw new Error("Theme did not change the page background");
    find = async queries => {
      for (const query of queries) {
        filter.value = query;
        filter.dispatchEvent(new Event("input"));
        await settle();
        const visible = sections.filter(s => !s.hidden).length;
        const matches = sections.filter(s => s.textContent.toLowerCase().includes(query));
        if (visible !== matches.length || matches.some(s => s.hidden)) throw new Error("Filtering failed: " + query);
        if (query && matches.length) {
          const title = matches[0].querySelector("h2").getBoundingClientRect();
          if (title.top < document.querySelector(".bar").getBoundingClientRect().bottom || title.bottom > innerHeight) {
            throw new Error("The first matching heading is outside the viewport");
          }
        }
      }
    };
    await find(["docker", "no-such-section-xyz", ""]);
    const summary = document.querySelector("#toc-contents summary");
    if (summary.offsetHeight) {
      summary.click();
      await settle();
      if (!links[0].offsetHeight) throw new Error("Contents did not open");
      summary.click();
    }
  } else {
    const manual = document.querySelector(".get a");
    if (manual?.getAttribute("href") !== "MANUAL.html") throw new Error("Missing manual link");
    const tabs = document.querySelectorAll("[role=tab]");
    if (tabs.length < 2) throw new Error("No walkthrough tabs");
    for (const tab of tabs) {
      tab.click();
      await settle();
      if (tab.getAttribute("aria-selected") !== "true") throw new Error("Tab did not activate");
    }
    const videos = document.querySelectorAll("video");
    if (videos.length !== 2 || [...videos].some(v => v.poster)) throw new Error("Expected two deferred posters");
    for (const video of videos) {
      video.scrollIntoView({behavior: "instant", block: "center"});
      // A separate Image() would fetch the poster itself and hide a broken video.
      const loaded = () => video.poster && performance.getEntriesByName(video.poster, "resource")
        .some(entry => entry.responseStatus === 200 && entry.encodedBodySize > 0);
      for (let attempt = 0; attempt < 12 && !loaded(); attempt++) await settle();
      if (!loaded()) throw new Error("Missing poster request for " + video.src);
    }
  }
  if (!list) {
    // Simulate a blocked clipboard both with and without a selectable command.
    const copy = [...document.querySelectorAll("button[data-copy], .copy-btn")]
      .find(button => button.offsetWidth);
    if (!copy) throw new Error("Missing Copy button");
    copy.scrollIntoView({ behavior: "instant", block: "center" });
    await settle();
    const bounds = () => JSON.stringify(copy.getBoundingClientRect());
    const resting = bounds();
    const getSelection = window.getSelection;
    const selection = window.getSelection();
    for (const mode of filter ? ["copy", "blocked"] : ["copy", "selected", "blocked"]) {
      let text;
      Object.defineProperty(navigator, "clipboard", {
        configurable: true,
        value: { async writeText(value) {
          text = value;
          if (mode !== "copy") throw new Error("Clipboard blocked");
        } },
      });
      selection.removeAllRanges();
      if (mode === "blocked") window.getSelection = () => null;
      copy.click();
      await settle();
      window.getSelection = getSelection;
      const expected = {
        copy: ["Copied", "Copiado"],
        selected: ["Selected", "Selecionado"],
        blocked: filter ? ["Blocked", "Bloqueado"] : ["Select it", "Selecione"],
      }[mode][+portuguese];
      if (mode === "selected" && selection.toString() !== text) throw new Error("Wrong command selected");
      if (!text || copy.textContent !== expected || bounds() !== resting) {
        throw new Error(`Copy feedback: expected ${expected}, got ${copy.textContent}, ${resting} -> ${bounds()}`);
      }
      await new Promise(resolve => setTimeout(resolve, 1700));
      if (copy.textContent !== ["Copy", "Copiar"][+portuguese] || bounds() !== resting) {
        throw new Error("Copy did not reset");
      }
    }
  }
  await settle();
  if (language) {
    // Check the language control even for movements below Chrome's shift threshold.
    const bounds = () => JSON.stringify(language.getBoundingClientRect());
    const resting = bounds();
    const before = language.textContent;
    const version = document.querySelector(".manual-title .chip");
    const position = () => [version.offsetLeft, version.offsetTop].join(",");
    const original = version && position();
    language.click();
    await settle();
    if (bounds() !== resting) throw new Error("Translation moved the language control");
    if (version && original !== position()) throw new Error("Translation moved the manual version");
    if (language.textContent === before) throw new Error("The language did not change");
    translated();
  }
  const shifts = [...window.__shifts];
  if (language && find) {
    // Filtering from midway down the manual intentionally moves the surviving
    // section. Keep this separate from the language switch that precedes it.
    const heading = document.querySelector("#h-quickstart").textContent.toLowerCase();
    await find([heading, ""]);
  }
  const filter_shifts = window.__shifts.slice(shifts.length);
  if (filter_shifts.some(s => !s.sources?.length || s.sources.some(id => id !== "quickstart"))) {
    throw new Error("Unexpected shift during filtering: " + JSON.stringify(filter_shifts));
  }
  // Include deferred posters and any requests triggered by the interaction.
  // Chrome reports encoded response transfers, excluding upload and TLS costs.
  const entries = [...performance.getEntriesByType("navigation"), ...performance.getEntriesByType("resource")];
  return {
    shifts, filter_shifts, csp: window.__csp,
    flow_requests: entries.length,
    flow_response_bytes: entries.reduce((sum, entry) => sum + entry.transferSize, 0),
  };
}

async function sample(cdp, url, viewport, locale, exercise) {
  const { targetId } = await cdp.send("Target.createTarget", { url: "about:blank" });
  const { sessionId } = await cdp.send("Target.attachToTarget", { targetId, flatten: true });
  try {
    await cdp.send("Network.enable", {}, sessionId);
    await cdp.send("Network.setCacheDisabled", { cacheDisabled: true }, sessionId);
    if (slowFlows) {
      await cdp.send("Network.emulateNetworkConditions", {
        offline: false, latency: 400, downloadThroughput: 500000 / 8, uploadThroughput: 250000 / 8,
      }, sessionId);
    }
    await cdp.send("Emulation.setDeviceMetricsOverride", viewport, sessionId);
    await cdp.send("Page.enable", {}, sessionId);
    await cdp.send("Page.bringToFront", {}, sessionId);
    await cdp.send("Page.addScriptToEvaluateOnNewDocument", { source: observe(locale) }, sessionId);
    const loaded = cdp.once("Page.loadEventFired", sessionId);
    await cdp.send("Page.navigate", { url }, sessionId);
    await loaded;
    const { result } = await cdp.send(
      "Runtime.evaluate",
      { expression: READ, returnByValue: true, awaitPromise: true },
      sessionId,
    );
    const sample = JSON.parse(result.value);
    if (exercise) {
      const flow = await cdp.send("Runtime.evaluate", {
        expression: `(${exerciseSite})()`, returnByValue: true, awaitPromise: true,
      }, sessionId);
      if (flow.exceptionDetails) {
        const { exception, text } = flow.exceptionDetails;
        throw new Error(`${url} (${viewport.name}, ${locale}): ${exception?.description ?? text}`);
      }
      Object.assign(sample, flow.result.value);
    }
    return sample;
  } finally {
    await cdp.send("Target.closeTarget", { targetId });
  }
}

function broken(s) {
  const reasons = [];
  if (s.status !== 200) reasons.push(`document status ${s.status}`);
  if (s.failed.length) reasons.push(`failed requests ${s.failed.join(", ")}`);
  if (s.undecoded.length) reasons.push(`undecoded images ${s.undecoded.join(", ")}`);
  if (s.csp.length) reasons.push(`CSP violations ${s.csp.join("; ")}`);
  if (s.shifts?.length) reasons.push(`layout shifts ${JSON.stringify(s.shifts)}`);
  if (!(Number.isFinite(s.load) && s.load > 0)) reasons.push(`load ${s.load}`);
  if (!(Number.isFinite(s.lcp) && s.lcp > 0)) reasons.push(`no LCP observed (${s.lcp})`);
  if (s.visibility !== "visible") reasons.push(`document visibility ${s.visibility}`);
  if (!s.paintSettled) reasons.push(`LCP did not settle within ${PAINT_DEADLINE_MS} ms`);
  return reasons;
}

function percentile(values, fraction) {
  const sorted = values.toSorted((a, b) => a - b);
  return sorted[Math.min(sorted.length - 1, Math.ceil(fraction * sorted.length) - 1)];
}

const round = (value) => Math.round(value * 10) / 10;
const summary = (values) => ({
  median: round(percentile(values, 0.5)),
  p95: round(percentile(values, 0.95)),
  max: round(Math.max(...values)),
});

let exitCode = 0;
try {
  const cdp = await connect(await deadline(endpoint(), "Chrome start"));
  const report = [];
  const cases = pages.flatMap((page) => VIEWPORTS.flatMap((viewport) =>
    LOCALES.map((locale) => ({ page, viewport, locale }))));
  for (const { page, viewport, locale } of cases) {
    const url = new URL(page, base).href;
    await sample(cdp, url, viewport, locale, false); // warm the browser process, not the cache
    const samples = [];
    for (let run = 0; run < runs; run++) {
      const measured = await sample(cdp, url, viewport, locale, slowFlows && run === 0);
      const reasons = broken(measured);
      if (reasons.length) {
        throw new Error(`${url} (${viewport.name}, ${locale}) did not load correctly: ${reasons.join("; ")}`);
      }
      samples.push(measured);
    }
    const load = summary(samples.map((s) => s.load));
    const lcp = summary(samples.map((s) => s.lcp));
    const over = samples.some(s => s.load >= budget || s.lcp >= budget);
    if (over) exitCode = Math.max(exitCode, 1);
    report.push({
      page,
      viewport: viewport.name,
      locale,
      runs,
      budget_ms: budget,
      within_budget: !over,
      load_ms: load,
      lcp_ms: lcp,
      bytes: samples[0].bytes,
      samples: samples.map((s) => ({
        load: round(s.load),
        lcp: round(s.lcp),
        lcp_element_id: s.lcp_element_id,
        shifts: s.shifts, filter_shifts: s.filter_shifts,
        flow_requests: s.flow_requests, flow_response_bytes: s.flow_response_bytes,
      })),
    });
  }
  cdp.close();
  console.log(JSON.stringify(report, null, 2));
} catch (error) {
  console.error(`pageload: ${error.message}`);
  exitCode = 2;
} finally {
  await cleanup();
}
process.exit(exitCode);
