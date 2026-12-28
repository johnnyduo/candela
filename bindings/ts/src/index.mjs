/**
 * Zero-dependency WASM loader & open-source charting library adapters for TCS-1 v1.1.0.
 * Works identically in Browsers, Web Workers, Node.js, Bun, and Deno.
 */

export const Tier = Object.freeze({ T0: 0, T1: 1, T2: 2 });

export const ChartType = Object.freeze({
  Ohlcv: 0,
  HeikinAshi: 1,
  Renko: 2,
  Range: 3,
  Kagi: 4,
  PointAndFigure: 5,
  VolumeBar: 6,
  DollarBar: 7,
  TickBar: 8,
  LineBreak: 9,
  ImbalanceBar: 10,
  Footprint: 11,
});

export const CompetitorKind = Object.freeze({
  KronosBsq20: 0,
  ChronosBin4096: 1,
  Fsq1000: 2,
  PatchRevIn8: 3,
});

/**
 * Convert interleaved OHLCVA Float64Array into schema-exact data for
 * TradingView Lightweight Charts, Apache ECharts, Plotly.js, uPlot, or Highcharts Stock.
 */
export function exportChartData(ohlcv, format = 'lightweight-charts', startTs = 1700000000, stepSecs = 60) {
  const n = (ohlcv.length / 6) | 0;
  const key = String(format).toLowerCase().replaceAll('-', '').replaceAll('_', '');
  if (key === 'lightweight' || key === 'lightweightcharts' || key === 'tradingview' || key === 'tv') {
    const out = new Array(n);
    for (let i = 0; i < n; i++) {
      const b = i * 6;
      out[i] = { time: startTs + i * stepSecs, open: ohlcv[b], high: ohlcv[b + 1], low: ohlcv[b + 2], close: ohlcv[b + 3], volume: ohlcv[b + 4] };
    }
    return out;
  }
  if (key === 'echarts' || key === 'apacheecharts') {
    const out = new Array(n);
    for (let i = 0; i < n; i++) {
      const b = i * 6;
      // ECharts ordering: [time, open, close, low, high, volume]
      out[i] = [startTs + i * stepSecs, ohlcv[b], ohlcv[b + 3], ohlcv[b + 2], ohlcv[b + 1], ohlcv[b + 4]];
    }
    return out;
  }
  if (key === 'plotly' || key === 'plotlyjs') {
    const x = new Array(n), open = new Array(n), high = new Array(n), low = new Array(n), close = new Array(n), volume = new Array(n);
    for (let i = 0; i < n; i++) {
      const b = i * 6;
      x[i] = startTs + i * stepSecs;
      open[i] = ohlcv[b]; high[i] = ohlcv[b + 1]; low[i] = ohlcv[b + 2]; close[i] = ohlcv[b + 3]; volume[i] = ohlcv[b + 4];
    }
    return { type: 'candlestick', x, open, high, low, close, volume };
  }
  if (key === 'uplot') {
    const x = new Array(n), open = new Array(n), high = new Array(n), low = new Array(n), close = new Array(n), volume = new Array(n);
    for (let i = 0; i < n; i++) {
      const b = i * 6;
      x[i] = startTs + i * stepSecs;
      open[i] = ohlcv[b]; high[i] = ohlcv[b + 1]; low[i] = ohlcv[b + 2]; close[i] = ohlcv[b + 3]; volume[i] = ohlcv[b + 4];
    }
    return [x, open, high, low, close, volume];
  }
  if (key === 'highcharts' || key === 'highstock' || key === 'highchartsstock') {
    const out = new Array(n);
    for (let i = 0; i < n; i++) {
      const b = i * 6;
      out[i] = [(startTs + i * stepSecs) * 1000, ohlcv[b], ohlcv[b + 1], ohlcv[b + 2], ohlcv[b + 3], ohlcv[b + 4]];
    }
    return out;
  }
  throw new Error(`Unsupported chart format: ${format}`);
}

export async function loadTcsWasm(source) {
  let bytes;
  if (source instanceof Uint8Array) {
    bytes = source;
  } else if (source instanceof ArrayBuffer) {
    bytes = new Uint8Array(source);
  } else if (typeof process !== 'undefined' && process.versions?.node && (!source || typeof source === 'string' || source instanceof URL)) {
    const fs = await import('node:fs/promises');
    const url = source ? (source instanceof URL ? source : new URL(source, import.meta.url)) : new URL('../tokcandle.wasm', import.meta.url);
    bytes = new Uint8Array(await fs.readFile(url));
  } else {
    const res = await fetch(source ?? './tokcandle.wasm');
    if (!res.ok) throw new Error(`Failed to fetch tokcandle.wasm: HTTP ${res.status}`);
    bytes = new Uint8Array(await res.arrayBuffer());
  }

  const { instance } = await WebAssembly.instantiate(bytes, {});
  const ex = instance.exports;
  const alloc = (len, align = 8) => ex.wasm_alloc(len, align);
  const free = (ptr, len, align = 8) => ex.wasm_free(ptr, len, align);
  const withF64 = (arr, fn) => {
    const ptr = alloc(arr.byteLength, 8);
    new Float64Array(ex.memory.buffer, ptr, arr.length).set(arr);
    try { return fn(ptr); } finally { free(ptr, arr.byteLength, 8); }
  };

  return {
    rawExports: ex,
    versionCode: () => ex.wasm_version_code(),

    generateRegime(n, regime = 0, startPrice = 100.0, seed = 2026n) {
      const len = n * 6 * 8;
      const ptr = alloc(len, 8);
      try {
        const s = BigInt(seed);
        ex.wasm_generate_regime(n, regime, startPrice, Number(s & 0xffffffffn), Number((s >> 32n) & 0xffffffffn), ptr);
        return new Float64Array(ex.memory.buffer, ptr, n * 6).slice();
      } finally { free(ptr, len, 8); }
    },

    encode(ohlcv, anchorSigma = 0.01, dtRef = 60.0) {
      const n = (ohlcv.length / 6) | 0;
      if (n === 0) return { tokens: new BigUint64Array(0), anchor: new Float64Array([1.0, anchorSigma, 1.0]) };
      const tp = alloc(n * 8, 8);
      const ap = alloc(24, 8);
      try {
        withF64(ohlcv, (ip) => ex.wasm_encode_batch(n, ip, anchorSigma, dtRef, tp, ap));
        return {
          tokens: new BigUint64Array(ex.memory.buffer, tp, n).slice(),
          anchor: new Float64Array(ex.memory.buffer, ap, 3).slice(),
        };
      } finally { free(tp, n * 8, 8); free(ap, 24, 8); }
    },

    decode(tokens, anchor, tier = Tier.T2, dtRef = 60.0) {
      const n = tokens.length;
      if (n === 0) return new Float64Array(0);
      const tp = alloc(n * 8, 8);
      const op = alloc(n * 6 * 8, 8);
      new BigUint64Array(ex.memory.buffer, tp, n).set(tokens);
      try {
        withF64(anchor, (ap) => ex.wasm_decode_batch(n, tp, ap, dtRef, tier, op));
        return new Float64Array(ex.memory.buffer, op, n * 6).slice();
      } finally { free(tp, n * 8, 8); free(op, n * 6 * 8, 8); }
    },

    bsqRoundtrip(ohlcv, window = 64) {
      return this.competitorRoundtrip(ohlcv, CompetitorKind.KronosBsq20, window);
    },

    competitorRoundtrip(ohlcv, kind = CompetitorKind.KronosBsq20, window = 64) {
      const n = (ohlcv.length / 6) | 0;
      if (n === 0) return new Float64Array(0);
      const op = alloc(n * 6 * 8, 8);
      try {
        withF64(ohlcv, (ip) => ex.wasm_competitor_roundtrip(n, ip, kind, window, op));
        return new Float64Array(ex.memory.buffer, op, n * 6).slice();
      } finally { free(op, n * 6 * 8, 8); }
    },

    convertChart(ohlcv, chartType, param = 0.0) {
      const n = (ohlcv.length / 6) | 0;
      if (n === 0) return new Float64Array(0);
      const cap = Math.max(n * 4, 64);
      const op = alloc(cap * 6 * 8, 8);
      try {
        const produced = withF64(ohlcv, (ip) => ex.wasm_convert_chart(n, ip, chartType, param, op, cap));
        return new Float64Array(ex.memory.buffer, op, Math.min(produced, cap) * 6).slice();
      } finally { free(op, cap * 6 * 8, 8); }
    },

    aggregateMonoid(ohlcv, factor = 5) {
      const n = (ohlcv.length / 6) | 0;
      if (n === 0) return new Float64Array(0);
      const cap = Math.ceil(n / Math.max(1, factor));
      const op = alloc(cap * 6 * 8, 8);
      try {
        const produced = withF64(ohlcv, (ip) => ex.wasm_aggregate_monoid(n, ip, factor, op, cap));
        return new Float64Array(ex.memory.buffer, op, Math.min(produced, cap) * 6).slice();
      } finally { free(op, cap * 6 * 8, 8); }
    },

    backtestSweep(ohlcv, numStrats = 256, costBps = 2.0, barsPerYear = 252.0) {
      const n = (ohlcv.length / 6) | 0;
      const op = alloc(numStrats * 9 * 8, 8);
      try {
        withF64(ohlcv, (ip) => ex.wasm_backtest_sweep(n, ip, numStrats, costBps, barsPerYear, op));
        const flat = new Float64Array(ex.memory.buffer, op, numStrats * 9).slice();
        const metrics = new Array(numStrats);
        for (let i = 0; i < numStrats; i++) {
          const b = i * 9;
          metrics[i] = {
            totalReturn: flat[b], cagr: flat[b + 1], sharpe: flat[b + 2],
            sortino: flat[b + 3], calmar: flat[b + 4], maxDrawdown: flat[b + 5],
            winRate: flat[b + 6], turnover: flat[b + 7], finalEquity: flat[b + 8],
          };
        }
        return metrics;
      } finally { free(op, numStrats * 9 * 8, 8); }
    },

    forecastMc(ohlcv, horizon = 24, numPaths = 256, dtRef = 60.0, seed = 42n) {
      return this.forecastMcV2(ohlcv, horizon, numPaths, dtRef, seed);
    },

    forecastMcV2(ohlcv, horizon = 24, numPaths = 256, dtRef = 60.0, seed = 42n) {
      const n = (ohlcv.length / 6) | 0;
      if (n === 0 || horizon <= 0) throw new Error('ohlcv must be non-empty and horizon > 0');
      const op = alloc((horizon * 9 + 3) * 8, 8);
      try {
        const s = BigInt(seed);
        withF64(ohlcv, (ip) =>
          ex.wasm_forecast_mc_v2(n, ip, horizon, numPaths, dtRef, Number(s & 0xffffffffn), Number((s >> 32n) & 0xffffffffn), op)
        );
        const flat = new Float64Array(ex.memory.buffer, op, horizon * 9 + 3).slice();
        return {
          median: flat.slice(0, horizon),
          p05: flat.slice(horizon, 2 * horizon),
          p10: flat.slice(2 * horizon, 3 * horizon),
          p25: flat.slice(3 * horizon, 4 * horizon),
          p75: flat.slice(4 * horizon, 5 * horizon),
          p90: flat.slice(5 * horizon, 6 * horizon),
          p95: flat.slice(6 * horizon, 7 * horizon),
          predVolatility: flat.slice(7 * horizon, 8 * horizon),
          probUp: flat.slice(8 * horizon, 9 * horizon),
          var95Pct: flat[9 * horizon],
          cvar95Pct: flat[9 * horizon + 1],
          harR2: flat[9 * horizon + 2],
        };
      } finally { free(op, (horizon * 9 + 3) * 8, 8); }
    },

    panel3dCov(panelOhlcv, numAssets, numBars) {
      const cp = alloc(numAssets * numAssets * 8, 8);
      const vp = alloc(numAssets * 8, 8);
      try {
        const delta = withF64(panelOhlcv, (pp) => ex.wasm_panel3d_cov(pp, numAssets, numBars, cp, vp));
        return {
          shrinkageIntensity: delta,
          corr: new Float64Array(ex.memory.buffer, cp, numAssets * numAssets).slice(),
          vols: new Float64Array(ex.memory.buffer, vp, numAssets).slice(),
        };
      } finally { free(cp, numAssets * numAssets * 8, 8); free(vp, numAssets * 8, 8); }
    },

    evaluateFidelity(refOhlcv, recOhlcv) {
      const n = Math.min((refOhlcv.length / 6) | 0, (recOhlcv.length / 6) | 0);
      const op = alloc(64, 8);
      try {
        withF64(refOhlcv, (rp) => withF64(recOhlcv, (hp) => ex.wasm_evaluate_fidelity(n, rp, hp, op)));
        const r = new Float64Array(ex.memory.buffer, op, 8).slice();
        return {
          rmseBps: r[0], maeBps: r[1], mseBps2: r[2], p999ErrBps: r[3],
          maxErrBps: r[4], gkVolErrPct: r[5], rsVolErrPct: r[6], arbitrageViolationRate: r[7],
        };
      } finally { free(op, 64, 8); }
    },

    unpackTokenInfo(token, sigma, tier = Tier.T2) {
      const ptr = alloc(64, 8);
      try {
        const t = BigInt(token);
        ex.wasm_unpack_token_info(Number(t & 0xffffffffn), Number((t >> 32n) & 0xffffffffn), sigma, tier, ptr);
        return new Float64Array(ex.memory.buffer, ptr, 8).slice();
      } finally { free(ptr, 64, 8); }
    },
  };
}
