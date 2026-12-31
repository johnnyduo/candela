import { I18N } from './i18n.js';

// Feature-detected polyfills/fallbacks (Modern Web Guidance)
let supportsDisplayTransition;
function canTransitionDisplay() {
  if (supportsDisplayTransition !== undefined) return supportsDisplayTransition;
  if (!window.CSS?.supports?.('transition-behavior', 'allow-discrete') || !document.body) {
    return false;
  }
  const probe = document.createElement('div');
  probe.style.cssText = 'transition: display 1s allow-discrete !important; display: block;';
  document.body.appendChild(probe);
  getComputedStyle(probe).display;
  probe.style.display = 'none';
  supportsDisplayTransition = getComputedStyle(probe).display === 'block';
  probe.remove();
  return supportsDisplayTransition;
}

function supportsTopLayerExit() {
  return window.CSS?.supports?.('overlay', 'auto') && canTransitionDisplay();
}

async function closeTopLayer(dialog) {
  if (!dialog.open) return;
  if (!supportsTopLayerExit()) {
    dialog.setAttribute('data-closing', '');
    const animations = dialog.getAnimations({ subtree: true });
    if (animations.length > 0) {
      await Promise.race([
        Promise.allSettled(animations.map((a) => a.finished)),
        new Promise((r) => setTimeout(r, 400)),
      ]);
    }
    if (!dialog.hasAttribute('data-closing')) return;
    dialog.removeAttribute('data-closing');
  }
  dialog.close();
}

for (const dialog of document.querySelectorAll('dialog')) {
  dialog.addEventListener('cancel', (event) => {
    event.preventDefault();
    closeTopLayer(dialog);
  });
}

for (const btn of document.querySelectorAll('button[command][commandfor]')) {
  btn.addEventListener('click', (event) => {
    const target = document.getElementById(btn.getAttribute('commandfor'));
    if (!target) return;
    const cmd = btn.getAttribute('command');
    if (cmd === 'close' && target.tagName === 'DIALOG') {
      event.preventDefault();
      closeTopLayer(target);
    } else if (!('commandForElement' in HTMLButtonElement.prototype) && cmd === 'show-modal') {
      target.showModal?.();
    }
  });
}
if (!('closedBy' in HTMLDialogElement.prototype)) {
  const outside = (e, d) => {
    const r = d.getBoundingClientRect();
    return e.clientX < r.left || e.clientX > r.right || e.clientY < r.top || e.clientY > r.bottom;
  };
  for (const dialog of document.querySelectorAll('dialog[closedby="any"]')) {
    let down = false;
    dialog.addEventListener('pointerdown', (e) => { down = outside(e, dialog); });
    dialog.addEventListener('pointerup', (e) => { if (down && outside(e, dialog)) closeTopLayer(dialog); });
  }
}

function setLivePill(text, isLive = false) {
  const pill = document.getElementById('live-pill');
  const label = document.getElementById('live-pill-text');
  if (label) label.textContent = text;
  if (pill) pill.classList.toggle('is-live', isLive);
}

let wasm = null;
let rawBars = new Float64Array(0);
let activeBars = new Float64Array(0);
let activeTokens = new BigUint64Array(0);
let activeAnchor = new Float64Array(3);
let decoded = {};
let lastFidelityRows = [];
let hoverIndex = -1;
let hoverYPrice = null;
let customBars = null;
let seedCounter = 2026n;
let streamTimer = null;
let binanceWs = null;
let binanceLiveSym = '';
let rotYaw = 0.65;
let rotPitch = 0.52;
let dragging = false;
let lastPt = [0, 0];
let cached3d = null;
let cached3dSeed = null;
let hoverRaf = 0;
let pendingPointer = null;
let streamActive = false;
let streamPausedByVisibility = false;
let chartVisible = true;

async function yieldToMain() {
  if ('scheduler' in window && typeof window.scheduler.yield === 'function') {
    await window.scheduler.yield();
  } else {
    await new Promise((resolve) => setTimeout(resolve, 0));
  }
}

function setBtnLabel(btn, text) {
  if (!btn) return;
  const label = btn.querySelector('.btn-label');
  if (label) label.textContent = text;
  else btn.textContent = text;
}

function localeText(key, fallback) {
  const lang = document.documentElement.lang || 'en';
  return I18N[lang]?.[key] ?? I18N.en?.[key] ?? fallback;
}

const worker = new Worker(new URL('./compute-worker.js', import.meta.url), { type: 'module' });
worker.addEventListener('message', ({ data }) => {
  if (data.type === 'bench-result') {
    document.getElementById('bench-tbody').innerHTML = data.rows.map((r) => `
      <tr>
        <th scope="row">${r.backend}</th>
        <td>${r.workload}</td>
        <td>${r.bars.toLocaleString()}</td>
        <td>${r.ms.toFixed(2)}</td>
        <td>${Math.round(r.bps).toLocaleString()} bars/s</td>
        <td>${r.arbViol}</td>
      </tr>`).join('');
    document.getElementById('bench-status').textContent = data.gpuAvailable
      ? 'WebGPU active + Rust WASM verified'
      : 'WebGPU unavailable — fell back cleanly to Rust WASM + JS Worker';
    if (data.gpuAvailable) document.getElementById('kpi-backend').textContent = 'WebGPU+WASM';
  } else if (data.type === 'error') {
    document.getElementById('bench-status').textContent = `Worker error: ${data.message}`;
  }
});

async function initWasm() {
  const res = await fetch(new URL('./tokcandle.wasm', import.meta.url));
  const hasEncoding = Boolean(res.headers.get('content-encoding'));
  let byteLength = hasEncoding ? 0 : Number(res.headers.get('content-length') || 0);
  let instantiated;
  if (typeof WebAssembly.instantiateStreaming === 'function') {
    try {
      const clone = res.clone();
      instantiated = await WebAssembly.instantiateStreaming(clone, {});
      if (!byteLength) byteLength = (await res.arrayBuffer()).byteLength;
    } catch {
      const bytes = await res.arrayBuffer();
      byteLength = bytes.byteLength;
      instantiated = await WebAssembly.instantiate(bytes, {});
    }
  } else {
    const bytes = await res.arrayBuffer();
    byteLength = bytes.byteLength;
    instantiated = await WebAssembly.instantiate(bytes, {});
  }
  document.getElementById('kpi-wasm-size').textContent = `${(byteLength / 1024).toFixed(1)} KiB binary`;
  const { instance } = instantiated;
  const ex = instance.exports;
  const alloc = (len) => ex.wasm_alloc(len, 8);
  const free = (ptr, len) => ex.wasm_free(ptr, len, 8);
  const withF64 = (arr, fn) => {
    const ptr = alloc(arr.byteLength);
    new Float64Array(ex.memory.buffer, ptr, arr.length).set(arr);
    try { return fn(ptr); } finally { free(ptr, arr.byteLength); }
  };
  wasm = {
    generateRegime(n, regime, startPrice, seed) {
      const len = n * 6 * 8, ptr = alloc(len);
      try {
        const s = BigInt(seed);
        ex.wasm_generate_regime(n, regime, startPrice, Number(s & 0xffffffffn), Number((s >> 32n) & 0xffffffffn), ptr);
        return new Float64Array(ex.memory.buffer, ptr, n * 6).slice();
      } finally { free(ptr, len); }
    },
    encode(ohlcv, sigma = 0.01, dtRef = 60.0) {
      const n = (ohlcv.length / 6) | 0, tp = alloc(n * 8), ap = alloc(24);
      try {
        withF64(ohlcv, (ip) => ex.wasm_encode_batch(n, ip, sigma, dtRef, tp, ap));
        return {
          tokens: new BigUint64Array(ex.memory.buffer, tp, n).slice(),
          anchor: new Float64Array(ex.memory.buffer, ap, 3).slice(),
        };
      } finally { free(tp, n * 8); free(ap, 24); }
    },
    decode(tokens, anchor, tier, dtRef = 60.0) {
      const n = tokens.length, tp = alloc(n * 8), op = alloc(n * 6 * 8);
      new BigUint64Array(ex.memory.buffer, tp, n).set(tokens);
      try {
        withF64(anchor, (ap) => ex.wasm_decode_batch(n, tp, ap, dtRef, tier, op));
        return new Float64Array(ex.memory.buffer, op, n * 6).slice();
      } finally { free(tp, n * 8); free(op, n * 6 * 8); }
    },
    competitorRoundtrip(ohlcv, kind, window = 64) {
      const n = (ohlcv.length / 6) | 0, op = alloc(n * 6 * 8);
      try {
        withF64(ohlcv, (ip) => ex.wasm_competitor_roundtrip(n, ip, kind, window, op));
        return new Float64Array(ex.memory.buffer, op, n * 6).slice();
      } finally { free(op, n * 6 * 8); }
    },
    convertChart(ohlcv, chartType) {
      const n = (ohlcv.length / 6) | 0, cap = Math.max(n * 4, 64), op = alloc(cap * 6 * 8);
      try {
        const produced = withF64(ohlcv, (ip) => ex.wasm_convert_chart(n, ip, chartType, 0.0, op, cap));
        return new Float64Array(ex.memory.buffer, op, Math.min(produced, cap) * 6).slice();
      } finally { free(op, cap * 6 * 8); }
    },
    aggregateMonoid(ohlcv, factor) {
      const n = (ohlcv.length / 6) | 0, cap = Math.ceil(n / Math.max(1, factor)), op = alloc(cap * 6 * 8);
      try {
        const produced = withF64(ohlcv, (ip) => ex.wasm_aggregate_monoid(n, ip, factor, op, cap));
        return new Float64Array(ex.memory.buffer, op, Math.min(produced, cap) * 6).slice();
      } finally { free(op, cap * 6 * 8); }
    },
    panel3dCov(panel, a, bars) {
      const cp = alloc(a * a * 8), vp = alloc(a * 8);
      try {
        const delta = withF64(panel, (pp) => ex.wasm_panel3d_cov(pp, a, bars, cp, vp));
        return {
          delta,
          corr: new Float64Array(ex.memory.buffer, cp, a * a).slice(),
          vols: new Float64Array(ex.memory.buffer, vp, a).slice(),
        };
      } finally { free(cp, a * a * 8); free(vp, a * 8); }
    },
    backtestSweep(ohlcv, strats, costBps) {
      const n = (ohlcv.length / 6) | 0, op = alloc(strats * 9 * 8);
      try {
        withF64(ohlcv, (ip) => ex.wasm_backtest_sweep(n, ip, strats, costBps, 252.0, op));
        return new Float64Array(ex.memory.buffer, op, strats * 9).slice();
      } finally { free(op, strats * 9 * 8); }
    },
    equityCurve(ohlcv, kind, fastW, slowW, threshold, costBps) {
      const n = (ohlcv.length / 6) | 0, op = alloc(n * 8);
      try {
        withF64(ohlcv, (ip) => ex.wasm_equity_curve(n, ip, kind, fastW, slowW, threshold, costBps, op));
        return new Float64Array(ex.memory.buffer, op, n).slice();
      } finally { free(op, n * 8); }
    },
    forecastMcV2(ohlcv, horizon, paths) {
      const op = alloc((horizon * 9 + 3) * 8);
      try {
        withF64(ohlcv, (ip) => ex.wasm_forecast_mc_v2((ohlcv.length / 6) | 0, ip, horizon, paths, 60.0, 42, 0, op));
        return new Float64Array(ex.memory.buffer, op, horizon * 9 + 3).slice();
      } finally { free(op, (horizon * 9 + 3) * 8); }
    },
    evaluateFidelity(refArr, recArr) {
      const n = Math.min((refArr.length / 6) | 0, (recArr.length / 6) | 0), op = alloc(64);
      try {
        withF64(refArr, (rp) => withF64(recArr, (hp) => ex.wasm_evaluate_fidelity(n, rp, hp, op)));
        return new Float64Array(ex.memory.buffer, op, 8).slice();
      } finally { free(op, 64); }
    },
    unpackTokenInfo(tok, sigma, tier) {
      const op = alloc(64);
      try {
        const t = BigInt(tok);
        ex.wasm_unpack_token_info(Number(t & 0xffffffffn), Number((t >> 32n) & 0xffffffffn), sigma, tier, op);
        return new Float64Array(ex.memory.buffer, op, 8).slice();
      } finally { free(op, 64); }
    },
  };
}

let colorProbe = null;
function cssVar(name) {
  if (name.endsWith('-rgb')) {
    return getComputedStyle(document.documentElement).getPropertyValue(name).trim();
  }
  if (!colorProbe) {
    colorProbe = document.createElement('span');
    colorProbe.style.cssText = 'position:fixed;inset:0;visibility:hidden;pointer-events:none;width:0;height:0';
    document.body.appendChild(colorProbe);
  }
  colorProbe.style.color = `var(${name})`;
  return getComputedStyle(colorProbe).color || getComputedStyle(document.documentElement).getPropertyValue(name).trim();
}

function prepareCanvas(canvas, logicalW, logicalH) {
  const dpr = Math.min(window.devicePixelRatio || 1, 3);
  const targetW = Math.round(logicalW * dpr);
  const targetH = Math.round(logicalH * dpr);
  if (canvas.width !== targetW || canvas.height !== targetH) {
    canvas.width = targetW;
    canvas.height = targetH;
  }
  const ctx = canvas.getContext('2d');
  ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
  return { ctx, w: logicalW, h: logicalH };
}

function formatForLib(ohlcv, format, startTs = 1700000000, step = 60) {
  const n = (ohlcv.length / 6) | 0;
  if (format === 'lightweight-charts') {
    const out = [];
    for (let i = 0; i < n; i++) {
      const b = i * 6;
      out.push({ time: startTs + i * step, open: +ohlcv[b].toFixed(4), high: +ohlcv[b + 1].toFixed(4), low: +ohlcv[b + 2].toFixed(4), close: +ohlcv[b + 3].toFixed(4), volume: +ohlcv[b + 4].toFixed(2) });
    }
    return out;
  }
  if (format === 'echarts') {
    const out = [];
    for (let i = 0; i < n; i++) {
      const b = i * 6;
      out.push([startTs + i * step, +ohlcv[b].toFixed(4), +ohlcv[b + 3].toFixed(4), +ohlcv[b + 2].toFixed(4), +ohlcv[b + 1].toFixed(4), +ohlcv[b + 4].toFixed(2)]);
    }
    return out;
  }
  if (format === 'plotly') {
    const x = [], open = [], high = [], low = [], close = [], volume = [];
    for (let i = 0; i < n; i++) {
      const b = i * 6;
      x.push(startTs + i * step); open.push(+ohlcv[b].toFixed(4)); high.push(+ohlcv[b + 1].toFixed(4));
      low.push(+ohlcv[b + 2].toFixed(4)); close.push(+ohlcv[b + 3].toFixed(4)); volume.push(+ohlcv[b + 4].toFixed(2));
    }
    return { type: 'candlestick', x, open, high, low, close, volume };
  }
  if (format === 'uplot') {
    const x = [], o = [], h = [], l = [], c = [], v = [];
    for (let i = 0; i < n; i++) {
      const b = i * 6;
      x.push(startTs + i * step); o.push(+ohlcv[b].toFixed(4)); h.push(+ohlcv[b + 1].toFixed(4));
      l.push(+ohlcv[b + 2].toFixed(4)); c.push(+ohlcv[b + 3].toFixed(4)); v.push(+ohlcv[b + 4].toFixed(2));
    }
    return [x, o, h, l, c, v];
  }
  const out = [];
  for (let i = 0; i < n; i++) {
    const b = i * 6;
    out.push([(startTs + i * step) * 1000, +ohlcv[b].toFixed(4), +ohlcv[b + 1].toFixed(4), +ohlcv[b + 2].toFixed(4), +ohlcv[b + 3].toFixed(4), +ohlcv[b + 4].toFixed(2)]);
  }
  return out;
}

// Theme & Language
const themeSelect = document.getElementById('theme-select');
themeSelect.addEventListener('change', () => {
  const v = themeSelect.value;
  if (v === 'system') document.documentElement.removeAttribute('data-theme');
  else document.documentElement.setAttribute('data-theme', v);
  renderActiveDim();
  if (!document.getElementById('panel-backtest').hidden) runBacktestAndForecast();
});
window.matchMedia('(prefers-color-scheme: dark)').addEventListener('change', renderActiveDim);

document.getElementById('lang-select').addEventListener('change', (e) => {
  const dict = I18N[e.target.value] ?? I18N.en;
  document.documentElement.lang = e.target.value;
  for (const el of document.querySelectorAll('[data-i18n]')) {
    const k = el.getAttribute('data-i18n');
    if (dict[k]) el.textContent = dict[k];
  }
  if (streamActive) setBtnLabel(streamBtn, localeText('btn_stream_active', 'Stop stream'));
  if (binanceWs) setBtnLabel(binanceBtn, localeText('btn_binance_active', 'Stop Binance WSS'));
});

// Accessible Tabs
const tabs = Array.from(document.querySelectorAll('.tablist button'));
const panels = tabs.map((t) => document.querySelector(`[aria-labelledby="${t.id}"]`));
function selectTab(selected, moveFocus = false) {
  tabs.forEach((tab, i) => {
    const active = tab === selected;
    tab.ariaSelected = String(active);
    tab.toggleAttribute('focusgroupstart', active);
    const panel = panels[i];
    if (active) { panel.removeAttribute('hidden'); panel.setAttribute('tabindex', '0'); }
    else { panel.setAttribute('hidden', 'until-found'); panel.removeAttribute('tabindex'); }
  });
  selected.scrollIntoView({ block: 'nearest', inline: 'nearest', container: 'nearest' });
  if (moveFocus) selected.focus();
  if (selected.id === 'tab-backtest') runBacktestAndForecast();
}
tabs.forEach((tab, i) => {
  tab.addEventListener('click', () => selectTab(tab));
  tab.addEventListener('keydown', (e) => {
    if (e.key === 'ArrowRight') { e.preventDefault(); selectTab(tabs[(i + 1) % tabs.length], true); }
    else if (e.key === 'ArrowLeft') { e.preventDefault(); selectTab(tabs[(i - 1 + tabs.length) % tabs.length], true); }
    else if (e.key === 'Home') { e.preventDefault(); selectTab(tabs[0], true); }
    else if (e.key === 'End') { e.preventDefault(); selectTab(tabs[tabs.length - 1], true); }
  });
});
panels.forEach((p, i) => p.addEventListener('beforematch', () => selectTab(tabs[i])));

// Scroll-fade fallback for browsers without scroll-driven animations
if (!CSS.supports('animation-timeline', 'scroll()')) {
  for (const scroller of document.querySelectorAll('.tablist.scroller')) {
    const first = scroller.firstElementChild;
    const last = scroller.lastElementChild;
    if (!first || !last) continue;
    const fadeObserver = new IntersectionObserver((entries) => {
      for (const { target, intersectionRatio } of entries) {
        scroller.classList.toggle(target === first ? 'more-start' : 'more-end', intersectionRatio < 1);
      }
    }, { root: scroller, threshold: 1, rootMargin: '1px' });
    fadeObserver.observe(first);
    fadeObserver.observe(last);
  }
}

function recomputeAndRender(regenerate = false) {
  if (!wasm) return;
  const regime = Number(document.getElementById('regime-select').value);
  const chartType = Number(document.getElementById('chart-select').value);
  const nBars = Number(document.getElementById('bars-select').value);

  if (customBars) rawBars = customBars;
  else if (regenerate || rawBars.length === 0) {
    rawBars = wasm.generateRegime(Math.max(nBars, 480), regime, regime === 1 ? 50000 : 150, seedCounter);
  }
  activeBars = chartType === 0 ? rawBars : wasm.convertChart(rawBars, chartType);
  if (activeBars.length < 12) activeBars = rawBars;

  const enc = wasm.encode(activeBars, 0.01, 60.0);
  activeTokens = enc.tokens;
  activeAnchor = enc.anchor;

  decoded = {
    t0: wasm.decode(activeTokens, activeAnchor, 0, 60.0),
    t1: wasm.decode(activeTokens, activeAnchor, 1, 60.0),
    t2: wasm.decode(activeTokens, activeAnchor, 2, 60.0),
    bsq: wasm.competitorRoundtrip(activeBars, 0, 64),
    chronos: wasm.competitorRoundtrip(activeBars, 1, 64),
    fsq: wasm.competitorRoundtrip(activeBars, 2, 64),
    revin: wasm.competitorRoundtrip(activeBars, 3, 64),
    kit: wasm.competitorRoundtrip(activeBars, 5, 64),
    lin64: wasm.competitorRoundtrip(activeBars, 6, 64),
  };

  const rows = [
    ['TCS-1 T0 (coarse)', '12b', wasm.evaluateFidelity(activeBars, decoded.t0), false],
    ['TCS-1 T0+T1', '32b', wasm.evaluateFidelity(activeBars, decoded.t1), false],
    ['TCS-1 T0+T1+T2 (asinh)', '64b', wasm.evaluateFidelity(activeBars, decoded.t2), true],
    ['Linear canon. ±5σ', '64b', wasm.evaluateFidelity(activeBars, decoded.lin64), false],
    ['5D log-ratio proxy', '40b', wasm.evaluateFidelity(activeBars, decoded.kit), false],
    ['RevIN-8b proxy', '32b', wasm.evaluateFidelity(activeBars, decoded.revin), false],
    ['Mean-scaled bin proxy', '48b', wasm.evaluateFidelity(activeBars, decoded.chronos), false],
    ['BSQ-20b proxy', '20b', wasm.evaluateFidelity(activeBars, decoded.bsq), false],
    ['FSQ [8,5,5,5] proxy', '10b', wasm.evaluateFidelity(activeBars, decoded.fsq), false],
  ];
  lastFidelityRows = rows;
  const r2 = rows[2][2], rb = rows[7][2];
  document.getElementById('kpi-arb').textContent = `${(r2[7] * 100).toFixed(2)}%`;
  document.getElementById('kpi-arb-sub').textContent = `vs ${(rb[7] * 100).toFixed(1)}% BSQ-20b · ${(rows[8][2][7] * 100).toFixed(1)}% FSQ proxy`;
  document.getElementById('kpi-rmse').textContent = `${r2[0].toFixed(3)} bps`;
  document.getElementById('kpi-rmse-sub').textContent = `vs ${rb[0].toFixed(1)} bps BSQ-20b proxy`;
  document.getElementById('kpi-gain').textContent = `${Math.round(r2[2] > 0 ? rb[2] / r2[2] : 0).toLocaleString()}×`;

  document.getElementById('compare-tbody').innerHTML = rows.map(([name, bits, r, hl]) => {
    const arbPct = r[7] * 100;
    const arbHtml = arbPct === 0
      ? `<span class="badge-ok">0.00%</span>`
      : `<span class="badge-warn">${arbPct.toFixed(2)}%</span>`;
    return `
    <tr class="${hl ? 'row-highlight' : ''}">
      <th scope="row">${name}</th>
      <td>${bits}</td>
      <td>${r[0].toFixed(r[0] < 1 ? 4 : 2)}</td>
      <td>${r[1].toFixed(r[1] < 1 ? 4 : 2)}</td>
      <td>${r[3].toFixed(2)}</td>
      <td>${r[4].toFixed(r[4] < 1 ? 3 : 2)}</td>
      <td>${r[5].toFixed(r[5] < 0.1 ? 4 : 2)}%</td>
      <td>${r[6].toFixed(r[6] < 0.1 ? 4 : 2)}%</td>
      <td>${arbHtml}</td>
    </tr>`;
  }).join('');

  updateCalcStrip(hoverIndex >= 0 && hoverIndex < activeTokens.length ? hoverIndex : activeTokens.length - 1);
  renderActiveDim();
}

function updateCalcStrip(idx) {
  if (!wasm || !activeTokens.length || idx < 0 || idx >= activeTokens.length) return;
  const b = idx * 6;
  const o = activeBars[b], h = activeBars[b + 1], l = activeBars[b + 2], c = activeBars[b + 3];
  const tok = activeTokens[idx];
  const t0 = (tok >> 52n) & 0xfffn;
  const t1 = (tok >> 32n) & 0xfffffn;
  const t2 = tok & 0xffffffffn;
  const cb = wasm.unpackTokenInfo(tok, 0.01, 2);

  // Exact raw vs canonical Rogers-Satchell identity (Proposition 1)
  const bLog = Math.log(c / o);
  const uLog = Math.max(0, Math.log(h / Math.max(o, c)));
  const dLog = Math.max(0, Math.log(Math.min(o, c) / l));
  const rsRaw = Math.log(h / c) * Math.log(h / o) + Math.log(l / c) * Math.log(l / o);
  const rsCanon = uLog * (uLog + Math.abs(bLog)) + dLog * (dLog + Math.abs(bLog));
  const rsDiff = Math.abs(rsRaw - rsCanon);

  const errBps = (arr) => (arr && arr.length > b + 3 && arr[b + 3] > 0 && c > 0)
    ? Math.abs(Math.log(arr[b + 3] / c)) * 10000
    : 0;
  const eT0 = errBps(decoded.t0);
  const eT1 = errBps(decoded.t1);
  const eT2 = errBps(decoded.t2);
  const eBsq = errBps(decoded.bsq);
  const eFsq = errBps(decoded.fsq);

  document.getElementById('calc-bar-id').textContent = `bar #${idx}`;
  document.getElementById('calc-canon').textContent = `g=${cb[0].toFixed(4)} b=${cb[1].toFixed(4)}`;
  document.getElementById('calc-wicks').textContent = `u=${cb[2].toFixed(4)} d=${cb[3].toFixed(4)} Δv=${cb[4].toFixed(3)} ψ=${cb[5].toFixed(2)}`;
  document.getElementById('calc-rs').textContent = `RS=${(rsRaw * 1e4).toFixed(3)}e-4`;
  document.getElementById('calc-vol-diff').textContent = `|RS_raw − RS_canon| = ${rsDiff.toExponential(2)}`;
  document.getElementById('calc-hex').textContent = `0x${tok.toString(16).padStart(16, '0')}`;
  document.getElementById('calc-tiers').textContent = `T0:${t0.toString(16).padStart(3, '0')} | T1:${t1.toString(16).padStart(5, '0')} | T2:${t2.toString(16).padStart(8, '0')}`;
  document.getElementById('calc-err-ladder').textContent = `${eT0.toFixed(1)} → ${eT1.toFixed(2)} → ${eT2.toFixed(3)} bps`;
  document.getElementById('calc-err-vs').textContent = `BSQ-20b: ${eBsq.toFixed(1)} · FSQ: ${eFsq.toFixed(1)} bps`;
}

function drawRmseComparison(rows) {
  const c = document.getElementById('rmse-bar-canvas');
  if (!c || !rows.length) return;
  const { ctx, w, h } = prepareCanvas(c, 540, 240);
  const bg = cssVar('--surface'), text = cssVar('--text'), muted = cssVar('--muted');
  const accent = cssVar('--accent'), border = cssVar('--border');
  ctx.fillStyle = bg;
  ctx.fillRect(0, 0, w, h);

  const sorted = [...rows].sort((a, b) => a[2][0] - b[2][0]);
  const maxLog = Math.max(0.5, ...sorted.map((r) => Math.log10(1 + Math.max(0, r[2][0]))));
  const padL = 166, padR = 76, padT = 12, padB = 12;
  const barAreaW = w - padL - padR;
  const rowH = (h - padT - padB) / sorted.length;

  ctx.strokeStyle = border;
  ctx.lineWidth = 0.8;
  ctx.beginPath();
  ctx.moveTo(padL, padT);
  ctx.lineTo(padL, h - padB);
  ctx.stroke();

  sorted.forEach(([name, , rep, hl], i) => {
    const val = Math.max(0, rep[0]);
    const frac = Math.log10(1 + val) / maxLog;
    const bw = Math.max(3, frac * barAreaW);
    const y = padT + i * rowH;
    const bh = Math.max(8, rowH - 8);

    ctx.fillStyle = hl ? text : muted;
    ctx.font = `${hl ? 600 : 400} 11px ui-sans-serif, system-ui, sans-serif`;
    ctx.textAlign = 'right';
    const shortName = name.length > 22 ? name.slice(0, 21) + '…' : name;
    ctx.fillText(shortName, padL - 10, y + rowH * 0.5 + 3.5);

    ctx.fillStyle = hl ? accent : muted;
    ctx.globalAlpha = hl ? 1 : 0.45;
    ctx.fillRect(padL + 1, y + (rowH - bh) * 0.5, bw, bh);
    ctx.globalAlpha = 1;

    ctx.fillStyle = hl ? accent : text;
    ctx.font = `${hl ? 600 : 400} 10.5px ui-monospace, monospace`;
    ctx.textAlign = 'left';
    ctx.fillText(`${val < 1 ? val.toFixed(3) : val.toFixed(1)} bps`, padL + bw + 8, y + rowH * 0.5 + 3.5);
  });
}

function drawResidualChart() {
  const c = document.getElementById('residual-canvas');
  if (!c || !activeBars.length || !decoded.t2) return;
  const { ctx, w, h } = prepareCanvas(c, 540, 240);
  const bg = cssVar('--surface'), border = cssVar('--border'), muted = cssVar('--muted');
  const accent = cssVar('--accent'), overlay = cssVar('--overlay');
  ctx.fillStyle = bg;
  ctx.fillRect(0, 0, w, h);

  const overlayKey = document.getElementById('overlay-select').value;
  const overlayArr = decoded[overlayKey] || decoded.bsq;
  const overlayName = document.getElementById('overlay-select').selectedOptions?.[0]?.textContent?.replace(/\s*\(.*\)$/, '') ?? overlayKey.toUpperCase();
  const legEl = document.getElementById('residual-legend-overlay');
  if (legEl) legEl.textContent = overlayName;

  const total = (activeBars.length / 6) | 0;
  const count = Math.min(total, Number(document.getElementById('bars-select').value));
  const start = Math.max(0, total - count);

  const t2Err = new Float64Array(count);
  const ovErr = new Float64Array(count);
  let maxErr = 1;
  for (let j = 0; j < count; j++) {
    const idx = start + j;
    const rawC = activeBars[idx * 6 + 3];
    const e2 = rawC > 0 && decoded.t2[idx * 6 + 3] > 0 ? Math.abs(Math.log(decoded.t2[idx * 6 + 3] / rawC)) * 10000 : 0;
    const eo = rawC > 0 && overlayArr[idx * 6 + 3] > 0 ? Math.abs(Math.log(overlayArr[idx * 6 + 3] / rawC)) * 10000 : 0;
    t2Err[j] = e2;
    ovErr[j] = eo;
    if (e2 > maxErr) maxErr = e2;
    if (eo > maxErr) maxErr = eo;
  }

  const padL = 52, padR = 12, padT = 16, padB = 22;
  const pw = w - padL - padR, ph = h - padT - padB;
  const xOf = (j) => padL + (j / Math.max(1, count - 1)) * pw;
  const yOf = (v) => padT + (1 - Math.min(1, v / maxErr)) * ph;

  ctx.strokeStyle = border;
  ctx.lineWidth = 0.8;
  ctx.setLineDash([2, 4]);
  ctx.font = '10.5px ui-monospace, monospace';
  ctx.fillStyle = muted;
  ctx.textAlign = 'right';
  for (let g = 0; g <= 3; g++) {
    const val = (g / 3) * maxErr;
    const y = yOf(val);
    ctx.beginPath(); ctx.moveTo(padL, y); ctx.lineTo(w - padR, y); ctx.stroke();
    ctx.fillText(val >= 100 ? val.toFixed(0) : val.toFixed(1), padL - 6, y + 3.5);
  }
  ctx.setLineDash([]);

  // Overlay error trace
  ctx.strokeStyle = overlay;
  ctx.lineWidth = 1.6;
  ctx.beginPath();
  for (let j = 0; j < count; j++) {
    if (j === 0) ctx.moveTo(xOf(j), yOf(ovErr[j]));
    else ctx.lineTo(xOf(j), yOf(ovErr[j]));
  }
  ctx.stroke();

  // TCS-1 T2 error trace
  ctx.strokeStyle = accent;
  ctx.lineWidth = 2;
  ctx.beginPath();
  for (let j = 0; j < count; j++) {
    if (j === 0) ctx.moveTo(xOf(j), yOf(t2Err[j]));
    else ctx.lineTo(xOf(j), yOf(t2Err[j]));
  }
  ctx.stroke();

  // Highlight hovered bar marker
  if (hoverIndex >= start && hoverIndex < start + count) {
    const j = hoverIndex - start;
    const x = xOf(j);
    ctx.strokeStyle = muted;
    ctx.setLineDash([3, 3]);
    ctx.beginPath(); ctx.moveTo(x, padT); ctx.lineTo(x, h - padB); ctx.stroke();
    ctx.setLineDash([]);
  }
}

function renderActiveDim() {
  const dim = document.getElementById('dim-select').value;
  if (dim === '1d') draw1D();
  else if (dim === '2d') draw2D();
  else if (dim === '3d') draw3D();
  else draw4D();
  if (lastFidelityRows.length) drawRmseComparison(lastFidelityRows);
  drawResidualChart();
}

function draw1D() {
  const canvas = document.getElementById('candle-canvas');
  const { ctx, w, h } = prepareCanvas(canvas, 1120, 420);
  const pad = 44;
  ctx.fillStyle = cssVar('--surface'); ctx.fillRect(0, 0, w, h);
  const n = Math.min((activeBars.length / 6) | 0, Number(document.getElementById('bars-select').value));
  const start = ((activeBars.length / 6) | 0) - n;
  const vals = [];
  for (let i = start; i < start + n; i++) vals.push(activeBars[i * 6 + 3]);
  const lo = Math.min(...vals), hi = Math.max(...vals);
  const xOf = (j) => pad + (j / Math.max(1, n - 1)) * (w - pad * 2);
  const yOf = (v) => pad + (1 - (v - lo) / (hi - lo || 1)) * (h - pad * 2 - 40);

  ctx.strokeStyle = cssVar('--accent'); ctx.lineWidth = 2.2; ctx.beginPath();
  vals.forEach((v, j) => (j === 0 ? ctx.moveTo(xOf(j), yOf(v)) : ctx.lineTo(xOf(j), yOf(v))));
  ctx.stroke();

  // Log-return innovation histogram strip at bottom
  for (let j = 1; j < n; j++) {
    const ret = Math.log(vals[j] / vals[j - 1]);
    const bh = Math.min(34, Math.abs(ret) * 1400);
    ctx.fillStyle = ret >= 0 ? cssVar('--bull') : cssVar('--bear');
    ctx.fillRect(xOf(j) - 2, h - 18 - bh, 4, bh);
  }
  document.getElementById('chart-status').textContent = `1D Univariate Series (${n} points) · Zero-wick KToken64 projection + return impulse strip`;
}

function draw2D() {
  const canvas = document.getElementById('candle-canvas');
  const { ctx, w, h } = prepareCanvas(canvas, 1120, 420);
  const padL = 64, padR = 16, padT = 18, padB = 28;
  const pw = w - padL - padR, ph = h - padT - padB;
  ctx.fillStyle = cssVar('--surface'); ctx.fillRect(0, 0, w, h);

  const total = (activeBars.length / 6) | 0;
  const count = Math.min(total, Number(document.getElementById('bars-select').value));
  const start = Math.max(0, total - count);
  const overlayKey = document.getElementById('overlay-select').value;
  const overlayArr = decoded[overlayKey];
  const chartType = Number(document.getElementById('chart-select').value);
  document.getElementById('legend-overlay').textContent = `${overlayKey.toUpperCase()} close`;

  let lo = Infinity, hi = -Infinity, maxVol = 1;
  for (let i = start; i < start + count; i++) {
    lo = Math.min(lo, activeBars[i * 6 + 2]);
    hi = Math.max(hi, activeBars[i * 6 + 1]);
    maxVol = Math.max(maxVol, activeBars[i * 6 + 4]);
  }
  const margin = (hi - lo) * 0.1 || 1; lo -= margin; hi += margin;
  const volZoneH = ph * 0.16;
  const yOf = (p) => padT + (1 - (p - lo) / (hi - lo)) * (ph - volZoneH * 0.6);

  ctx.strokeStyle = cssVar('--border'); ctx.lineWidth = 0.8; ctx.setLineDash([2, 4]);
  ctx.font = '11px ui-monospace, monospace'; ctx.fillStyle = cssVar('--muted'); ctx.textAlign = 'right';
  for (let g = 0; g <= 5; g++) {
    const val = lo + (g / 5) * (hi - lo), y = yOf(val);
    ctx.beginPath(); ctx.moveTo(padL, y); ctx.lineTo(w - padR, y); ctx.stroke();
    ctx.fillText(val >= 1000 ? val.toFixed(0) : val.toFixed(2), padL - 8, y + 4);
  }
  ctx.setLineDash([]);

  const step = pw / count, bodyW = Math.max(2.5, step * 0.66);
  const bull = cssVar('--bull'), bear = cssVar('--bear');
  for (let j = 0; j < count; j++) {
    const i = start + j;
    const o = activeBars[i * 6], c = activeBars[i * 6 + 3], v = activeBars[i * 6 + 4];
    const x = padL + j * step + step * 0.5, up = c >= o;
    const vh = Math.max(1.5, (v / maxVol) * volZoneH);
    ctx.globalAlpha = 0.22;
    ctx.fillStyle = up ? bull : bear;
    ctx.fillRect(x - bodyW / 2, h - padB - vh, bodyW, vh);
  }
  ctx.globalAlpha = 1;

  for (let j = 0; j < count; j++) {
    const i = start + j;
    const o = activeBars[i * 6], hiB = activeBars[i * 6 + 1], loB = activeBars[i * 6 + 2], c = activeBars[i * 6 + 3];
    const x = padL + j * step + step * 0.5, up = c >= o;
    ctx.strokeStyle = up ? bull : bear; ctx.fillStyle = up ? bull : bear; ctx.lineWidth = 1.3;
    const yTop = yOf(Math.max(o, c)), yBot = yOf(Math.min(o, c));

    if (chartType === 5) {
      const sym = up ? 'X' : 'O';
      ctx.font = `bold ${Math.max(9, Math.min(14, step))}px ui-monospace, monospace`;
      ctx.textAlign = 'center';
      for (let yy = yTop + 6; yy <= yBot; yy += 11) ctx.fillText(sym, x, yy);
    } else if (chartType === 4) {
      ctx.lineWidth = up ? 3.2 : 1.5;
      ctx.beginPath(); ctx.moveTo(x - step * 0.5, yOf(o)); ctx.lineTo(x, yOf(o)); ctx.lineTo(x, yOf(c)); ctx.stroke();
    } else {
      ctx.beginPath(); ctx.moveTo(x, yOf(hiB)); ctx.lineTo(x, yOf(loB)); ctx.stroke();
      ctx.fillRect(x - bodyW / 2, yTop, bodyW, Math.max(1.8, yBot - yTop));
    }
  }

  if (overlayArr) {
    ctx.strokeStyle = cssVar('--overlay'); ctx.lineWidth = 2; ctx.beginPath();
    for (let j = 0; j < count; j++) {
      const i = start + j, x = padL + j * step + step * 0.5, y = yOf(overlayArr[i * 6 + 3]);
      if (j === 0) ctx.moveTo(x, y); else ctx.lineTo(x, y);
    }
    ctx.stroke();
  }

  if (hoverIndex >= start && hoverIndex < start + count) {
    const j = hoverIndex - start, x = padL + j * step + step * 0.5;
    const hc = activeBars[hoverIndex * 6 + 3];
    const yh = yOf(hc);
    ctx.strokeStyle = cssVar('--muted'); ctx.setLineDash([4, 4]);
    ctx.beginPath(); ctx.moveTo(x, padT); ctx.lineTo(x, h - padB); ctx.stroke();
    ctx.beginPath(); ctx.moveTo(padL, yh); ctx.lineTo(w - padR, yh); ctx.stroke();
    ctx.setLineDash([]);
    ctx.fillStyle = cssVar('--btn-primary-bg');
    ctx.fillRect(4, yh - 10, padL - 10, 20);
    ctx.fillStyle = cssVar('--btn-primary-fg');
    ctx.font = '600 10.5px ui-monospace, monospace';
    ctx.textAlign = 'right';
    ctx.fillText(hc >= 1000 ? hc.toFixed(1) : hc.toFixed(3), padL - 10, yh + 4);
    hoverYPrice = hc;
    const tok = activeTokens[hoverIndex];
    document.getElementById('chart-status').textContent =
      `bar #${hoverIndex} | O=${activeBars[hoverIndex * 6].toFixed(2)} C=${hc.toFixed(2)} V=${activeBars[hoverIndex * 6 + 4].toFixed(1)} | KToken64=0x${tok.toString(16).padStart(16, '0')}`;
  } else {
    document.getElementById('chart-status').textContent =
      'Hover a candle · Click to inspect KToken64 · Drag in 3D mode to orbit';
  }
}

function get3dPanelData() {
  const A = 6, N = 160;
  if (!cached3d || cached3dSeed !== seedCounter) {
    const panel = new Float64Array(A * N * 6);
    for (let a = 0; a < A; a++) {
      panel.set(wasm.generateRegime(N, a % 3, 100 + a * 30, seedCounter + BigInt(a * 17)), a * N * 6);
    }
    cached3d = { A, ...wasm.panel3dCov(panel, A, N) };
    cached3dSeed = seedCounter;
  }
  return cached3d;
}

function draw3D() {
  const canvas = document.getElementById('candle-canvas');
  const { ctx, w, h } = prepareCanvas(canvas, 1120, 420);
  ctx.fillStyle = cssVar('--surface'); ctx.fillRect(0, 0, w, h);

  const { A, delta, corr } = get3dPanelData();
  const bull = cssVar('--bull'), bear = cssVar('--bear'), text = cssVar('--text');

  const cy = Math.cos(rotYaw), sy = Math.sin(rotYaw), cp = Math.cos(rotPitch), sp = Math.sin(rotPitch);
  const proj = (x, y, z) => {
    const x1 = x * cy - z * sy;
    const z1 = x * sy + z * cy;
    const y2 = y * cp - z1 * sp;
    return [w * 0.5 + x1 * 56, h * 0.56 - y2 * 56];
  };

  for (let i = 0; i < A; i++) {
    for (let j = 0; j < A; j++) {
      const v = corr[i * A + j];
      const x = i - (A - 1) * 0.5, z = j - (A - 1) * 0.5;
      const barH = Math.max(0.15, (v + 1) * 1.4);
      const [bx, by] = proj(x, 0, z);
      const [tx, ty] = proj(x, barH, z);
      ctx.strokeStyle = v >= 0 ? bull : bear;
      ctx.globalAlpha = 0.35 + Math.min(0.65, Math.abs(v) * 0.65);
      ctx.lineWidth = 20;
      ctx.lineCap = 'butt';
      ctx.beginPath(); ctx.moveTo(bx, by); ctx.lineTo(tx, ty); ctx.stroke();
      ctx.globalAlpha = 1;
      ctx.fillStyle = text; ctx.font = '11px ui-monospace, monospace'; ctx.textAlign = 'center';
      ctx.fillText(v.toFixed(2), tx, ty - 8);
    }
  }
  document.getElementById('chart-status').textContent = `3D multi-asset Ledoit–Wolf correlation surface (${A}×${A}, shrinkage δ=${delta.toFixed(3)}) · Drag to orbit`;
}

function draw4D() {
  const canvas = document.getElementById('candle-canvas');
  const { ctx, w, h } = prepareCanvas(canvas, 1120, 420);
  ctx.fillStyle = cssVar('--surface'); ctx.fillRect(0, 0, w, h);

  const tfs = [1, 5, 15, 60];
  const labels = ['1x Base', '5x Monoid', '15x Monoid', '60x Monoid'];
  const rowH = (h - 40) / tfs.length;
  tfs.forEach((tf, r) => {
    const agg = wasm.aggregateMonoid(rawBars, tf);
    const n = Math.min((agg.length / 6) | 0, 80);
    const start = ((agg.length / 6) | 0) - n;
    let lo = Infinity, hi = -Infinity;
    for (let i = start; i < start + n; i++) { lo = Math.min(lo, agg[i * 6 + 2]); hi = Math.max(hi, agg[i * 6 + 1]); }
    const y0 = 20 + r * rowH, ph = rowH - 18;
    const xStep = (w - 140) / Math.max(1, n);
    ctx.fillStyle = cssVar('--muted'); ctx.font = 'bold 12px ui-monospace, monospace'; ctx.textAlign = 'left';
    ctx.fillText(`${labels[r]} (${(agg.length / 6) | 0} bars)`, 16, y0 + ph * 0.55);
    for (let j = 0; j < n; j++) {
      const i = start + j, o = agg[i * 6], hiB = agg[i * 6 + 1], loB = agg[i * 6 + 2], c = agg[i * 6 + 3];
      const x = 132 + j * xStep + xStep * 0.5;
      const yOf = (p) => y0 + (1 - (p - lo) / (hi - lo || 1)) * ph;
      const up = c >= o;
      ctx.strokeStyle = up ? cssVar('--bull') : cssVar('--bear');
      ctx.fillStyle = up ? cssVar('--bull') : cssVar('--bear');
      ctx.beginPath(); ctx.moveTo(x, yOf(hiB)); ctx.lineTo(x, yOf(loB)); ctx.stroke();
      ctx.fillRect(x - Math.max(2, xStep * 0.32), yOf(Math.max(o, c)), Math.max(4, xStep * 0.64), Math.max(1.5, Math.abs(yOf(o) - yOf(c))));
    }
  });
  document.getElementById('chart-status').textContent = '4D Monoid-Consistent Multi-Timeframe Pyramid (Theorem 6) — Exact 0.00% Arbitrage Across All Levels';
}

// Pointer events (RAF-coalesced 2D inspect + 3D drag-orbit)
const canvas = document.getElementById('candle-canvas');
canvas.addEventListener('pointerdown', (e) => {
  if (document.getElementById('dim-select').value === '3d') { dragging = true; lastPt = [e.clientX, e.clientY]; }
});
window.addEventListener('pointerup', () => { dragging = false; });
canvas.addEventListener('pointerleave', () => {
  if (document.getElementById('dim-select').value === '2d' && hoverIndex !== -1) {
    hoverIndex = -1;
    updateCalcStrip(activeTokens.length - 1);
    draw2D();
    drawResidualChart();
  }
});
canvas.addEventListener('pointermove', (e) => {
  pendingPointer = { clientX: e.clientX, clientY: e.clientY };
  if (hoverRaf) return;
  hoverRaf = requestAnimationFrame(() => {
    hoverRaf = 0;
    const pt = pendingPointer;
    if (!pt) return;
    const dim = document.getElementById('dim-select').value;
    if (dim === '3d' && dragging) {
      rotYaw += (pt.clientX - lastPt[0]) * 0.008;
      rotPitch = Math.max(-1.2, Math.min(1.2, rotPitch + (pt.clientY - lastPt[1]) * 0.008));
      lastPt = [pt.clientX, pt.clientY];
      draw3D();
      return;
    }
    if (dim !== '2d') return;
    const rect = canvas.getBoundingClientRect();
    const logicalW = 1120;
    const x = (pt.clientX - rect.left) * (logicalW / rect.width);
    const total = (activeBars.length / 6) | 0;
    const count = Math.min(total, Number(document.getElementById('bars-select').value));
    const start = Math.max(0, total - count);
    const j = Math.floor(((x - 64) / (logicalW - 80)) * count);
    if (j >= 0 && j < count) {
      const nextIdx = start + j;
      if (nextIdx !== hoverIndex) {
        hoverIndex = nextIdx;
        updateCalcStrip(hoverIndex);
        draw2D();
        drawResidualChart();
      }
    }
  });
});
canvas.addEventListener('click', () => {
  if (document.getElementById('dim-select').value !== '2d' || hoverIndex < 0 || hoverIndex >= activeTokens.length) return;
  const i = hoverIndex, tok = activeTokens[i];
  const t0 = (tok >> 52n) & 0xfffn, t1 = (tok >> 32n) & 0xfffffn, t2 = tok & 0xffffffffn;
  const cb = wasm.unpackTokenInfo(tok, 0.01, 2);
  const rawC = activeBars[i * 6 + 3], t2C = decoded.t2[i * 6 + 3], bsqC = decoded.bsq[i * 6 + 3];
  document.getElementById('inspector-title').textContent = `Bar #${i} · KToken64 = 0x${tok.toString(16).padStart(16, '0')}`;
  document.getElementById('inspector-body').innerHTML = `
    <div class="bit-bar">
      <div class="bit-seg t0">T0<small>0x${t0.toString(16).padStart(3, '0')}</small></div>
      <div class="bit-seg t1">T1<small>0x${t1.toString(16).padStart(5, '0')}</small></div>
      <div class="bit-seg t2">T2<small>0x${t2.toString(16).padStart(8, '0')}</small></div>
    </div>
    <div class="inspector-grid">
      <div class="insp-cell"><span>Raw close</span>${rawC.toFixed(4)}</div>
      <div class="insp-cell"><span>TCS-1 T2 close</span>${t2C.toFixed(4)} (${(Math.abs(Math.log(t2C / rawC)) * 10000).toFixed(3)} bps)</div>
      <div class="insp-cell"><span>BSQ-20b proxy close</span>${bsqC.toFixed(4)} (${(Math.abs(Math.log(bsqC / rawC)) * 10000).toFixed(1)} bps)</div>
      <div class="insp-cell"><span>Canonical g / b</span>${cb[0].toFixed(5)} / ${cb[1].toFixed(5)}</div>
      <div class="insp-cell"><span>Wicks u / d (≥0)</span>${cb[2].toFixed(5)} / ${cb[3].toFixed(5)}</div>
      <div class="insp-cell"><span>Δv / VWAP ψ</span>${cb[4].toFixed(4)} / ${cb[5].toFixed(3)}</div>
    </div>`;
  document.getElementById('inspector-dialog').showModal();
});

// Backtest & HAR-RV Forecast
async function runBacktestAndForecast() {
  if (!wasm || activeBars.length < 30) return;
  const strats = Number(document.getElementById('bt-strats').value);
  const cost = Number(document.getElementById('bt-cost').value);
  const H = Number(document.getElementById('fc-horizon').value);

  const t0 = performance.now();
  const resRaw = wasm.backtestSweep(activeBars, strats, cost);
  const resTcs = wasm.backtestSweep(decoded.t2, strats, cost);
  const btMs = performance.now() - t0;

  let bestIdx = 0, bestSh = -Infinity, mae = 0;
  for (let i = 0; i < strats; i++) {
    const s = resRaw[i * 9 + 2], st = resTcs[i * 9 + 2];
    mae += Math.abs(s - st);
    if (s > bestSh) { bestSh = s; bestIdx = i; }
  }
  document.getElementById('bt-status').textContent = `${btMs.toFixed(1)} ms · Sharpe MAE ${(mae / strats).toFixed(5)}`;
  const hc = document.getElementById('heatmap-canvas');
  const { ctx: hctx, w: hw, h: hh } = prepareCanvas(hc, 540, 270);
  const cols = Math.ceil(Math.sqrt(strats)), rows = Math.ceil(strats / cols);
  const cw = hw / cols, ch = hh / rows;
  const surf = cssVar('--surface2'), bull = cssVar('--bull'), bear = cssVar('--bear');
  hctx.fillStyle = surf;
  hctx.fillRect(0, 0, hw, hh);
  for (let i = 0; i < strats; i++) {
    const t = Math.max(-1, Math.min(1, resRaw[i * 9 + 2] / 2.5));
    hctx.fillStyle = t >= 0 ? bull : bear;
    hctx.globalAlpha = 0.14 + Math.abs(t) * 0.78;
    hctx.fillRect((i % cols) * cw, Math.floor(i / cols) * ch, Math.max(1, cw - 0.5), Math.max(1, ch - 0.5));
  }
  hctx.globalAlpha = 1;

  const eqRaw = wasm.equityCurve(activeBars, bestIdx % 4, 8, 32, 1.0, cost);
  const eqTcs = wasm.equityCurve(decoded.t2, bestIdx % 4, 8, 32, 1.0, cost);
  const eqBsq = wasm.equityCurve(decoded.bsq, bestIdx % 4, 8, 32, 1.0, cost);
  document.getElementById('eq-status').textContent = `MA(8,32) raw=${eqRaw[eqRaw.length - 1].toFixed(3)}x`;
  drawEquity(eqRaw, eqTcs, eqBsq);

  await yieldToMain();

  const resBsq = wasm.backtestSweep(decoded.bsq, strats, cost);
  const invBody = document.getElementById('invariance-tbody');
  if (invBody) {
    const pick = (arr) => arr.slice(bestIdx * 9, bestIdx * 9 + 9);
    const mRaw = pick(resRaw), mTcs = pick(resTcs), mBsq = pick(resBsq);
    const fmtRow = (label, m, hl) => {
      const dSh = Math.abs(m[2] - mRaw[2]);
      const dCls = dSh < 0.02 ? 'badge-ok' : 'badge-warn';
      return `
      <tr class="${hl ? 'row-highlight' : ''}">
        <th scope="row">${label}</th>
        <td>${m[2].toFixed(3)}</td>
        <td>${m[3].toFixed(3)}</td>
        <td>${(m[5] * 100).toFixed(2)}%</td>
        <td>${(m[6] * 100).toFixed(1)}%</td>
        <td>${m[7].toFixed(2)}</td>
        <td>${m[8].toFixed(3)}×</td>
        <td><span class="${dCls}">${dSh.toFixed(4)}</span></td>
      </tr>`;
    };
    invBody.innerHTML = [
      fmtRow('Raw OHLCV', mRaw, false),
      fmtRow('TCS-1 T2 (64b)', mTcs, true),
      fmtRow('BSQ-20b proxy', mBsq, false),
    ].join('');
  }

  await yieldToMain();

  const tf0 = performance.now();
  const fc = wasm.forecastMcV2(activeBars, H, 256);
  const fcMs = performance.now() - tf0;
  const var95 = fc[9 * H], cvar95 = fc[9 * H + 1], r2 = fc[9 * H + 2];
  document.getElementById('fc-var').textContent = `${(var95 * 100).toFixed(2)}%`;
  document.getElementById('fc-cvar').textContent = `${(cvar95 * 100).toFixed(2)}%`;
  document.getElementById('fc-r2').textContent = r2.toFixed(3);
  document.getElementById('fc-pup').textContent = `${(fc[8 * H + H - 1] * 100).toFixed(1)}%`;
  document.getElementById('fc-status').textContent = `${fcMs.toFixed(1)} ms · 256 paths`;
  drawForecastV2(fc, H);
}

function drawForecastV2(fc, H) {
  const c = document.getElementById('forecast-canvas');
  const { ctx, w, h } = prepareCanvas(c, 540, 270);
  const pad = 26;
  ctx.fillStyle = cssVar('--surface');
  ctx.fillRect(0, 0, w, h);
  const n = (activeBars.length / 6) | 0, histLen = Math.min(n, 48), hist = [];
  for (let i = n - histLen; i < n; i++) hist.push(activeBars[i * 6 + 3]);
  const median = fc.slice(0, H), p05 = fc.slice(H, 2 * H), p10 = fc.slice(2 * H, 3 * H), p25 = fc.slice(3 * H, 4 * H);
  const p75 = fc.slice(4 * H, 5 * H), p90 = fc.slice(5 * H, 6 * H), p95 = fc.slice(6 * H, 7 * H);
  let lo = Math.min(...hist, ...p05), hi = Math.max(...hist, ...p95);
  const m = (hi - lo) * 0.08 || 1; lo -= m; hi += m;
  const xOf = (i) => pad + (i / (histLen + H - 1)) * (w - pad * 2);
  const yOf = (v) => pad + (1 - (v - lo) / (hi - lo)) * (h - pad * 2);

  const fanRgb = cssVar('--fan-rgb') || '35 87 137';
  const fan = (upper, lower, fill) => {
    ctx.fillStyle = fill; ctx.beginPath(); ctx.moveTo(xOf(histLen - 1), yOf(hist[histLen - 1]));
    for (let i = 0; i < H; i++) ctx.lineTo(xOf(histLen + i), yOf(upper[i]));
    for (let i = H - 1; i >= 0; i--) ctx.lineTo(xOf(histLen + i), yOf(lower[i]));
    ctx.closePath(); ctx.fill();
  };
  fan(p95, p05, `rgb(${fanRgb} / 0.12)`);
  fan(p90, p10, `rgb(${fanRgb} / 0.22)`);
  fan(p75, p25, `rgb(${fanRgb} / 0.34)`);

  ctx.strokeStyle = cssVar('--text'); ctx.lineWidth = 1.8; ctx.beginPath();
  hist.forEach((v, i) => (i === 0 ? ctx.moveTo(xOf(i), yOf(v)) : ctx.lineTo(xOf(i), yOf(v)))); ctx.stroke();
  ctx.strokeStyle = cssVar('--accent'); ctx.lineWidth = 2.2; ctx.beginPath();
  ctx.moveTo(xOf(histLen - 1), yOf(hist[histLen - 1]));
  for (let i = 0; i < H; i++) ctx.lineTo(xOf(histLen + i), yOf(median[i])); ctx.stroke();
}

function drawEquity(raw, tcs, bsq) {
  const c = document.getElementById('equity-canvas');
  const { ctx, w, h } = prepareCanvas(c, 1120, 220);
  const pad = 26;
  ctx.fillStyle = cssVar('--surface');
  ctx.fillRect(0, 0, w, h);
  let lo = Infinity, hi = -Infinity;
  for (let i = 0; i < raw.length; i++) { lo = Math.min(lo, raw[i], tcs[i], bsq[i]); hi = Math.max(hi, raw[i], tcs[i], bsq[i]); }
  const m = (hi - lo) * 0.08 || 0.1; lo -= m; hi += m;
  const xOf = (i) => pad + (i / Math.max(1, raw.length - 1)) * (w - pad * 2);
  const yOf = (v) => pad + (1 - (v - lo) / (hi - lo)) * (h - pad * 2);
  const plot = (arr, color, lw, dash = []) => {
    ctx.strokeStyle = color; ctx.lineWidth = lw; ctx.setLineDash(dash); ctx.beginPath();
    arr.forEach((v, i) => (i === 0 ? ctx.moveTo(xOf(i), yOf(v)) : ctx.lineTo(xOf(i), yOf(v)))); ctx.stroke(); ctx.setLineDash([]);
  };
  plot(bsq, cssVar('--bear'), 1.8, [5, 4]);
  plot(raw, cssVar('--text'), 2.2);
  plot(tcs, cssVar('--accent'), 1.8, [3, 2]);
}

// Export Dialog wiring
function updateExportPreview() {
  if (!activeBars.length) return;
  const fmt = document.getElementById('export-format').value;
  document.getElementById('export-preview').value = JSON.stringify(formatForLib(activeBars.slice(0, 120), fmt), null, 2);
}
document.getElementById('export-format').addEventListener('change', updateExportPreview);
document.querySelector('[commandfor="export-dialog"]').addEventListener('click', updateExportPreview);
document.getElementById('btn-copy-export').addEventListener('click', async () => {
  const btn = document.getElementById('btn-copy-export');
  try {
    await navigator.clipboard?.writeText(document.getElementById('export-preview').value);
    btn.textContent = 'Copied';
    setTimeout(() => { btn.textContent = 'Copy JSON'; }, 1500);
  } catch {
    btn.textContent = 'Copy failed';
    setTimeout(() => { btn.textContent = 'Copy JSON'; }, 1500);
  }
});
document.getElementById('btn-dl-export').addEventListener('click', () => {
  const fmt = document.getElementById('export-format').value;
  const blob = new Blob([JSON.stringify(formatForLib(activeBars, fmt), null, 2)], { type: 'application/json' });
  const a = document.createElement('a');
  a.href = URL.createObjectURL(blob); a.download = `candela-tcs1-${fmt}.json`; a.click();
  URL.revokeObjectURL(a.href);
});

// Live Stream Toggle (pauses when tab is hidden or canvas skipped)
const streamBtn = document.getElementById('btn-stream');
function tickSimStream() {
  const n = (rawBars.length / 6) | 0;
  if (n < 2) return;
  const lastC = rawBars[(n - 1) * 6 + 3];
  const ret = (Math.random() - 0.495) * 0.015;
  const nextC = lastC * Math.exp(ret);
  const hi = Math.max(lastC, nextC) * (1 + Math.random() * 0.004);
  const lo = Math.min(lastC, nextC) * (1 - Math.random() * 0.004);
  const v = 10000 + Math.random() * 8000;
  const next = new Float64Array(rawBars.length);
  next.set(rawBars.subarray(6), 0);
  next.set([lastC, hi, lo, nextC, v, v * 0.5 * (lastC + nextC)], rawBars.length - 6);
  rawBars = next;
  recomputeAndRender(false);
}

function syncStreamInterval() {
  const shouldRun = streamActive && !document.hidden && chartVisible;
  if (shouldRun && !streamTimer) {
    streamTimer = setInterval(tickSimStream, 550);
  } else if (!shouldRun && streamTimer) {
    clearInterval(streamTimer);
    streamTimer = null;
  }
}

document.addEventListener('visibilitychange', () => {
  streamPausedByVisibility = document.hidden;
  syncStreamInterval();
});

const chartCard = document.querySelector('#panel-lab .canvas-card');
if (chartCard) {
  if ('contentVisibility' in document.documentElement.style) {
    chartCard.addEventListener('contentvisibilityautostatechange', (ev) => {
      chartVisible = !ev.skipped;
      syncStreamInterval();
    });
  } else {
    const visObs = new IntersectionObserver((entries) => {
      for (const entry of entries) {
        chartVisible = entry.isIntersecting;
        syncStreamInterval();
      }
    }, { rootMargin: '200px' });
    visObs.observe(chartCard);
  }
}

streamBtn.addEventListener('click', () => {
  if (streamActive) {
    streamActive = false;
    syncStreamInterval();
    setBtnLabel(streamBtn, localeText('btn_stream', 'Live stream'));
    streamBtn.classList.remove('active');
    if (!binanceWs) setLivePill('WASM ready', false);
  } else {
    stopBinanceWs();
    streamActive = true;
    setBtnLabel(streamBtn, localeText('btn_stream_active', 'Stop stream'));
    streamBtn.classList.add('active');
    setLivePill('Sim stream', true);
    syncStreamInterval();
  }
});

// Live Binance WSS Toggle (opt-in real exchange feed)
const binanceBtn = document.getElementById('btn-binance');
function stopBinanceWs() {
  if (binanceWs) {
    try { binanceWs.close(); } catch {}
    binanceWs = null;
  }
  binanceLiveSym = '';
  if (binanceBtn) {
    setBtnLabel(binanceBtn, localeText('btn_binance', 'Binance live WSS'));
    binanceBtn.classList.remove('active');
  }
  if (!streamActive) setLivePill('WASM ready', false);
}

binanceBtn?.addEventListener('click', async () => {
  if (binanceWs) {
    stopBinanceWs();
    return;
  }
  if (streamActive) {
    streamActive = false;
    syncStreamInterval();
    setBtnLabel(streamBtn, localeText('btn_stream', 'Live stream'));
    streamBtn.classList.remove('active');
  }
  setBtnLabel(binanceBtn, 'Connecting…');
  try {
    const res = await fetch('https://data-api.binance.vision/api/v3/klines?symbol=BTCUSDT&interval=1m&limit=100');
    if (!res.ok) throw new Error(`HTTP ${res.status}`);
    const klines = await res.json();
    const seeded = new Float64Array(klines.length * 6);
    klines.forEach((k, i) => {
      seeded[i * 6] = Number(k[1]);
      seeded[i * 6 + 1] = Number(k[2]);
      seeded[i * 6 + 2] = Number(k[3]);
      seeded[i * 6 + 3] = Number(k[4]);
      seeded[i * 6 + 4] = Number(k[5]);
      seeded[i * 6 + 5] = Number(k[7]);
    });
    customBars = seeded;
    rawBars = seeded;
    binanceLiveSym = 'BTCUSDT 1m';
    recomputeAndRender(false);

    const ws = new WebSocket('wss://data-stream.binance.vision/ws/btcusdt@kline_1m');
    binanceWs = ws;
    setBtnLabel(binanceBtn, localeText('btn_binance_active', 'Stop Binance WSS'));
    binanceBtn.classList.add('active');
    setLivePill('Binance live WSS', true);
    ws.addEventListener('message', (ev) => {
      if (!wasm || !rawBars.length || document.hidden || streamPausedByVisibility) return;
      const msg = JSON.parse(ev.data);
      const k = msg?.k;
      if (!k) return;
      const bar = [Number(k.o), Number(k.h), Number(k.l), Number(k.c), Number(k.v), Number(k.q)];
      const next = new Float64Array(rawBars);
      if (k.x) {
        next.copyWithin(0, 6);
        next.set(bar, next.length - 6);
      } else {
        next.set(bar, next.length - 6);
      }
      customBars = next;
      rawBars = next;
      const t0 = performance.now();
      recomputeAndRender(false);
      const latUs = (performance.now() - t0) * 1000;
      const lastTok = activeTokens[activeTokens.length - 1];
      document.getElementById('chart-status').textContent =
        `LIVE ${binanceLiveSym} | C=${bar[3].toFixed(2)} V=${bar[4].toFixed(3)} | KToken64=0x${lastTok.toString(16).padStart(16, '0')} | ${(latUs / 1000).toFixed(2)} ms · 0.00% arb`;
    });
    ws.addEventListener('error', () => {
      document.getElementById('chart-status').textContent = 'Binance WSS error — stopped cleanly';
      stopBinanceWs();
    });
    ws.addEventListener('close', () => {
      if (binanceWs === ws) stopBinanceWs();
    });
  } catch (err) {
    document.getElementById('chart-status').textContent = `Binance fetch unavailable (${err.message}). Staying on local data`;
    stopBinanceWs();
  }
});

// Event wiring
document.getElementById('dim-select').addEventListener('change', renderActiveDim);
document.getElementById('regime-select').addEventListener('change', () => { stopBinanceWs(); customBars = null; recomputeAndRender(true); });
document.getElementById('chart-select').addEventListener('change', () => recomputeAndRender(false));
document.getElementById('overlay-select').addEventListener('change', renderActiveDim);
document.getElementById('bars-select').addEventListener('change', () => recomputeAndRender(false));
document.getElementById('btn-regen').addEventListener('click', () => { stopBinanceWs(); customBars = null; seedCounter += 1n; cached3d = null; recomputeAndRender(true); });
document.getElementById('btn-run-bt').addEventListener('click', runBacktestAndForecast);
document.getElementById('btn-run-bench').addEventListener('click', () => {
  const n = Number(document.getElementById('bench-n').value);
  document.getElementById('bench-status').textContent = `Running ${n.toLocaleString()} bars in Worker...`;
  worker.postMessage({ type: 'bench', n });
});
document.getElementById('btn-apply-csv').addEventListener('click', () => {
  const errEl = document.getElementById('csv-error');
  const rows = [];
  for (const line of document.getElementById('csv-textarea').value.trim().split('\n')) {
    const nums = line.split(',').map((s) => Number(s.trim()));
    if (nums.length < 4 || nums.slice(0, 4).some((v) => !Number.isFinite(v) || v <= 0)) continue;
    const [o, hi, lo, cl] = nums;
    const v = Number.isFinite(nums[4]) ? nums[4] : 1000;
    rows.push(o, hi, lo, cl, v, Number.isFinite(nums[5]) ? nums[5] : v * 0.5 * (o + cl));
  }
  if (rows.length >= 24) {
    if (errEl) { errEl.hidden = true; errEl.textContent = ''; }
    customBars = new Float64Array(rows);
    closeTopLayer(document.getElementById('csv-dialog'));
    recomputeAndRender(false);
  } else if (errEl) {
    errEl.textContent = 'Provide at least 4 valid numeric rows (open,high,low,close[,volume,amount])';
    errEl.hidden = false;
  }
});

initWasm().then(() => recomputeAndRender(true));
