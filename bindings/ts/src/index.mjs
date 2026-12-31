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
  KronosBsq20Repaired: 4,
  KitLogRatio40: 5,
  LinearCanonical64: 6,
});

function asF64(arr, label) {
  if (arr instanceof Float64Array) return arr;
  if (ArrayBuffer.isView(arr) || Array.isArray(arr)) return Float64Array.from(arr);
  throw new TypeError(`${label} must be a Float64Array or numeric array`);
}

function asU64(arr, label) {
  if (arr instanceof BigUint64Array) return arr;
  if (Array.isArray(arr)) return BigUint64Array.from(arr, (x) => BigInt(x));
  throw new TypeError(`${label} must be a BigUint64Array or array of bigint`);
}

function assertOhlcv(arr, label = 'ohlcv') {
  const f64 = asF64(arr, label);
  if (f64.length % 6 !== 0) {
    throw new RangeError(`${label} length must be a multiple of 6 (got ${f64.length})`);
  }
  return f64;
}

/**
 * Convert interleaved OHLCVA Float64Array into schema-exact data for
 * TradingView Lightweight Charts, Apache ECharts, Plotly.js, uPlot, or Highcharts Stock.
 */
export function exportChartData(ohlcv, format = 'lightweight-charts', startTs = 1700000000, stepSecs = 60) {
  const arr = assertOhlcv(ohlcv, 'ohlcv');
  const n = arr.length / 6;
  const key = String(format).toLowerCase().replaceAll('-', '').replaceAll('_', '');
  if (key === 'lightweight' || key === 'lightweightcharts' || key === 'tradingview' || key === 'tv') {
    const out = new Array(n);
    for (let i = 0; i < n; i++) {
      const b = i * 6;
      out[i] = { time: startTs + i * stepSecs, open: arr[b], high: arr[b + 1], low: arr[b + 2], close: arr[b + 3], volume: arr[b + 4] };
    }
    return out;
  }
  if (key === 'echarts' || key === 'apacheecharts') {
    const out = new Array(n);
    for (let i = 0; i < n; i++) {
      const b = i * 6;
      // ECharts ordering: [time, open, close, low, high, volume]
      out[i] = [startTs + i * stepSecs, arr[b], arr[b + 3], arr[b + 2], arr[b + 1], arr[b + 4]];
    }
    return out;
  }
  if (key === 'plotly' || key === 'plotlyjs') {
    const x = new Array(n), open = new Array(n), high = new Array(n), low = new Array(n), close = new Array(n), volume = new Array(n);
    for (let i = 0; i < n; i++) {
      const b = i * 6;
      x[i] = startTs + i * stepSecs;
      open[i] = arr[b]; high[i] = arr[b + 1]; low[i] = arr[b + 2]; close[i] = arr[b + 3]; volume[i] = arr[b + 4];
    }
    return { type: 'candlestick', x, open, high, low, close, volume };
  }
  if (key === 'uplot') {
    const x = new Array(n), open = new Array(n), high = new Array(n), low = new Array(n), close = new Array(n), volume = new Array(n);
    for (let i = 0; i < n; i++) {
      const b = i * 6;
      x[i] = startTs + i * stepSecs;
      open[i] = arr[b]; high[i] = arr[b + 1]; low[i] = arr[b + 2]; close[i] = arr[b + 3]; volume[i] = arr[b + 4];
    }
    return [x, open, high, low, close, volume];
  }
  if (key === 'highcharts' || key === 'highstock' || key === 'highchartsstock') {
    const out = new Array(n);
    for (let i = 0; i < n; i++) {
      const b = i * 6;
      out[i] = [(startTs + i * stepSecs) * 1000, arr[b], arr[b + 1], arr[b + 2], arr[b + 3], arr[b + 4]];
    }
    return out;
  }
  throw new Error(`Unsupported chart format: ${format}`);
}

export async function loadTcsWasm(source) {
  let bytes;
  const isHttpUrl =
    (typeof source === 'string' && /^https?:\/\//i.test(source)) ||
    (source instanceof URL && /^https?:$/i.test(source.protocol));

  if (source instanceof Uint8Array) {
    bytes = source;
  } else if (source instanceof ArrayBuffer) {
    bytes = new Uint8Array(source);
  } else if (
    !isHttpUrl &&
    typeof process !== 'undefined' &&
    process.versions?.node &&
    (!source || typeof source === 'string' || source instanceof URL)
  ) {
    const fs = await import('node:fs/promises');
    const path = await import('node:path');
    if (!source) {
      bytes = new Uint8Array(await fs.readFile(new URL('../tokcandle.wasm', import.meta.url)));
    } else if (source instanceof URL) {
      bytes = new Uint8Array(await fs.readFile(source));
    } else if (path.isAbsolute(source) || source.startsWith('file://')) {
      bytes = new Uint8Array(await fs.readFile(source.startsWith('file://') ? new URL(source) : source));
    } else {
      bytes = new Uint8Array(await fs.readFile(new URL(source, import.meta.url)));
    }
  } else {
    const res = await fetch(source ?? './tokcandle.wasm');
    if (!res.ok) throw new Error(`Failed to fetch tokcandle.wasm: HTTP ${res.status}`);
    bytes = new Uint8Array(await res.arrayBuffer());
  }

  const { instance } = await WebAssembly.instantiate(bytes, {});
  const ex = instance.exports;

  const alloc = (len, align = 8) => {
    if (!Number.isInteger(len) || len <= 0) {
      throw new RangeError(`Invalid WASM allocation size: ${len}`);
    }
    const ptr = ex.wasm_alloc(len, align);
    if (ptr === 0) {
      throw new RangeError(`WASM allocation failed for ${len} bytes`);
    }
    return ptr;
  };
  const free = (ptr, len, align = 8) => {
    if (ptr !== 0 && len > 0) ex.wasm_free(ptr, len, align);
  };
  const withF64 = (arr, fn) => {
    const ptr = alloc(arr.byteLength, 8);
    try {
      new Float64Array(ex.memory.buffer, ptr, arr.length).set(arr);
      return fn(ptr);
    } finally {
      free(ptr, arr.byteLength, 8);
    }
  };

  return {
    rawExports: ex,
    versionCode: () => ex.wasm_version_code(),

    generateRegime(n, regime = 0, startPrice = 100.0, seed = 2026n) {
      if (!Number.isInteger(n) || n <= 0) {
        throw new RangeError(`n must be a positive integer (got ${n})`);
      }
      const len = n * 6 * 8;
      const ptr = alloc(len, 8);
      try {
        const s = BigInt(seed);
        const produced = ex.wasm_generate_regime(n, regime, startPrice, Number(s & 0xffffffffn), Number((s >> 32n) & 0xffffffffn), ptr);
        if (produced !== n) throw new Error(`wasm_generate_regime failed (produced ${produced}, expected ${n})`);
        return new Float64Array(ex.memory.buffer, ptr, n * 6).slice();
      } finally {
        free(ptr, len, 8);
      }
    },

    encode(ohlcv, anchorSigma = 0.01, dtRef = 60.0) {
      const arr = assertOhlcv(ohlcv, 'ohlcv');
      const n = arr.length / 6;
      const sigma = Number.isFinite(anchorSigma) && anchorSigma > 0 ? anchorSigma : 0.01;
      if (n === 0) return { tokens: new BigUint64Array(0), anchor: new Float64Array([1.0, sigma, 1.0]) };
      const tp = alloc(n * 8, 8);
      try {
        const ap = alloc(24, 8);
        try {
          const rc = withF64(arr, (ip) => ex.wasm_encode_batch(n, ip, sigma, dtRef, tp, ap));
          if (rc !== n) throw new Error(`wasm_encode_batch failed (${rc})`);
          return {
            tokens: new BigUint64Array(ex.memory.buffer, tp, n).slice(),
            anchor: new Float64Array(ex.memory.buffer, ap, 3).slice(),
          };
        } finally {
          free(ap, 24, 8);
        }
      } finally {
        free(tp, n * 8, 8);
      }
    },

    decode(tokens, anchor, tier = Tier.T2, dtRef = 60.0) {
      const toks = asU64(tokens, 'tokens');
      const anc = asF64(anchor, 'anchor');
      if (anc.length < 3 || !Number.isFinite(anc[0]) || anc[0] <= 0 || !Number.isFinite(anc[1]) || anc[1] <= 0 || !Number.isFinite(anc[2]) || anc[2] < 0) {
        throw new RangeError('anchor must be [close > 0, sigma > 0, volume >= 0]');
      }
      const n = toks.length;
      if (n === 0) return new Float64Array(0);
      const tp = alloc(n * 8, 8);
      try {
        const op = alloc(n * 6 * 8, 8);
        try {
          new BigUint64Array(ex.memory.buffer, tp, n).set(toks);
          const rc = withF64(anc.subarray(0, 3), (ap) => ex.wasm_decode_batch(n, tp, ap, dtRef, tier, op));
          if (rc !== n) throw new Error(`wasm_decode_batch failed (${rc})`);
          return new Float64Array(ex.memory.buffer, op, n * 6).slice();
        } finally {
          free(op, n * 6 * 8, 8);
        }
      } finally {
        free(tp, n * 8, 8);
      }
    },

    bsqRoundtrip(ohlcv, window = 64) {
      return this.competitorRoundtrip(ohlcv, CompetitorKind.KronosBsq20, window);
    },

    competitorRoundtrip(ohlcv, kind = CompetitorKind.KronosBsq20, window = 64) {
      const arr = assertOhlcv(ohlcv, 'ohlcv');
      if (!Number.isInteger(window) || window <= 0) {
        throw new RangeError(`window must be a positive integer (got ${window})`);
      }
      const n = arr.length / 6;
      if (n === 0) return new Float64Array(0);
      const op = alloc(n * 6 * 8, 8);
      try {
        const rc = withF64(arr, (ip) => ex.wasm_competitor_roundtrip(n, ip, kind, window, op));
        if (rc !== n) throw new Error(`wasm_competitor_roundtrip failed (${rc})`);
        return new Float64Array(ex.memory.buffer, op, n * 6).slice();
      } finally {
        free(op, n * 6 * 8, 8);
      }
    },

    convertChart(ohlcv, chartType, param = 0.0) {
      const arr = assertOhlcv(ohlcv, 'ohlcv');
      const n = arr.length / 6;
      if (n === 0) return new Float64Array(0);
      let cap = Math.max(n * 4, 64);
      let op = alloc(cap * 6 * 8, 8);
      try {
        let produced = withF64(arr, (ip) => ex.wasm_convert_chart(n, ip, chartType, param, op, cap));
        if (produced > cap) {
          free(op, cap * 6 * 8, 8);
          cap = produced;
          op = alloc(cap * 6 * 8, 8);
          produced = withF64(arr, (ip) => ex.wasm_convert_chart(n, ip, chartType, param, op, cap));
        }
        return new Float64Array(ex.memory.buffer, op, Math.min(produced, cap) * 6).slice();
      } finally {
        free(op, cap * 6 * 8, 8);
      }
    },

    aggregateMonoid(ohlcv, factor = 5) {
      const arr = assertOhlcv(ohlcv, 'ohlcv');
      if (!Number.isInteger(factor) || factor <= 0) {
        throw new RangeError(`factor must be a positive integer (got ${factor})`);
      }
      const n = arr.length / 6;
      if (n === 0) return new Float64Array(0);
      const cap = Math.ceil(n / factor);
      const op = alloc(cap * 6 * 8, 8);
      try {
        const produced = withF64(arr, (ip) => ex.wasm_aggregate_monoid(n, ip, factor, op, cap));
        return new Float64Array(ex.memory.buffer, op, Math.min(produced, cap) * 6).slice();
      } finally {
        free(op, cap * 6 * 8, 8);
      }
    },

    backtestSweep(ohlcv, numStrats = 256, costBps = 2.0, barsPerYear = 252.0) {
      const arr = assertOhlcv(ohlcv, 'ohlcv');
      const n = arr.length / 6;
      if (n < 2) throw new RangeError('backtestSweep requires at least 2 bars');
      if (!Number.isInteger(numStrats) || numStrats <= 0) {
        throw new RangeError(`numStrats must be a positive integer (got ${numStrats})`);
      }
      const op = alloc(numStrats * 9 * 8, 8);
      try {
        const rc = withF64(arr, (ip) => ex.wasm_backtest_sweep(n, ip, numStrats, costBps, barsPerYear, op));
        if (rc !== numStrats) throw new Error(`wasm_backtest_sweep failed (${rc})`);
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
      } finally {
        free(op, numStrats * 9 * 8, 8);
      }
    },

    forecastMc(ohlcv, horizon = 24, numPaths = 256, dtRef = 60.0, seed = 42n) {
      return this.forecastMcV2(ohlcv, horizon, numPaths, dtRef, seed);
    },

    forecastMcV2(ohlcv, horizon = 24, numPaths = 256, dtRef = 60.0, seed = 42n) {
      const arr = assertOhlcv(ohlcv, 'ohlcv');
      const n = arr.length / 6;
      if (n === 0 || !Number.isInteger(horizon) || horizon <= 0 || !Number.isInteger(numPaths) || numPaths <= 0) {
        throw new RangeError('ohlcv must be non-empty and horizon, numPaths must be positive integers');
      }
      const op = alloc((horizon * 9 + 3) * 8, 8);
      try {
        const s = BigInt(seed);
        const rc = withF64(arr, (ip) =>
          ex.wasm_forecast_mc_v2(n, ip, horizon, numPaths, dtRef, Number(s & 0xffffffffn), Number((s >> 32n) & 0xffffffffn), op)
        );
        if (rc !== horizon) throw new Error(`wasm_forecast_mc_v2 failed (${rc})`);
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
      } finally {
        free(op, (horizon * 9 + 3) * 8, 8);
      }
    },

    panel3dCov(panelOhlcv, numAssets, numBars) {
      const arr = asF64(panelOhlcv, 'panelOhlcv');
      if (!Number.isInteger(numAssets) || numAssets <= 0 || !Number.isInteger(numBars) || numBars <= 0) {
        throw new RangeError('numAssets and numBars must be positive integers');
      }
      if (arr.length < numAssets * numBars * 6) {
        throw new RangeError(`panelOhlcv length (${arr.length}) < numAssets * numBars * 6`);
      }
      const cp = alloc(numAssets * numAssets * 8, 8);
      try {
        const vp = alloc(numAssets * 8, 8);
        try {
          const delta = withF64(arr.subarray(0, numAssets * numBars * 6), (pp) =>
            ex.wasm_panel3d_cov(pp, numAssets, numBars, cp, vp)
          );
          if (delta < 0) throw new Error('wasm_panel3d_cov failed');
          return {
            shrinkageIntensity: delta,
            corr: new Float64Array(ex.memory.buffer, cp, numAssets * numAssets).slice(),
            vols: new Float64Array(ex.memory.buffer, vp, numAssets).slice(),
          };
        } finally {
          free(vp, numAssets * 8, 8);
        }
      } finally {
        free(cp, numAssets * numAssets * 8, 8);
      }
    },

    evaluateFidelity(refOhlcv, recOhlcv) {
      const refArr = assertOhlcv(refOhlcv, 'refOhlcv');
      const recArr = assertOhlcv(recOhlcv, 'recOhlcv');
      const n = Math.min(refArr.length / 6, recArr.length / 6);
      if (n === 0) throw new RangeError('evaluateFidelity requires at least 1 bar');
      const op = alloc(64, 8);
      try {
        const ok = withF64(refArr.subarray(0, n * 6), (rp) =>
          withF64(recArr.subarray(0, n * 6), (hp) => ex.wasm_evaluate_fidelity(n, rp, hp, op))
        );
        if (ok !== 1) throw new Error('wasm_evaluate_fidelity failed');
        const r = new Float64Array(ex.memory.buffer, op, 8).slice();
        return {
          rmseBps: r[0], maeBps: r[1], mseBps2: r[2], p999ErrBps: r[3],
          maxErrBps: r[4], gkVolErrPct: r[5], rsVolErrPct: r[6], arbitrageViolationRate: r[7],
        };
      } finally {
        free(op, 64, 8);
      }
    },

    unpackTokenInfo(token, sigma, tier = Tier.T2) {
      const ptr = alloc(64, 8);
      try {
        const t = BigInt(token);
        ex.wasm_unpack_token_info(Number(t & 0xffffffffn), Number((t >> 32n) & 0xffffffffn), sigma, tier, ptr);
        return new Float64Array(ex.memory.buffer, ptr, 8).slice();
      } finally {
        free(ptr, 64, 8);
      }
    },
  };
}
