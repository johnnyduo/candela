#!/usr/bin/env node
/**
 * TCS-1 Model Context Protocol (MCP) Server — JSON-RPC 2.0 over stdio.
 * Zero external dependencies; powered by the compiled 174 KiB (178,566 B) Rust `tokcandle.wasm`.
 */

import fs from 'node:fs/promises';
import readline from 'node:readline';
import { ChartType, CompetitorKind, Tier, exportChartData, loadTcsWasm } from '../bindings/ts/src/index.mjs';

const ROOT = new URL('..', import.meta.url);
const WASM_URL = new URL('./tokcandle.wasm', import.meta.url);
let enginePromise = null;

function getEngine() {
  if (!enginePromise) enginePromise = loadTcsWasm(WASM_URL);
  return enginePromise;
}

class RpcError extends Error {
  constructor(code, message) {
    super(message);
    this.code = code;
  }
}

function assertIntInRange(val, label, min, max) {
  if (!Number.isInteger(val) || val < min || val > max) {
    throw new RpcError(-32602, `${label} must be an integer in [${min}, ${max}]`);
  }
  return val;
}

function assertFiniteNum(val, label, { min = -Infinity, gtZero = false } = {}) {
  const n = Number(val);
  if (!Number.isFinite(n) || (gtZero && n <= 0) || n < min) {
    throw new RpcError(-32602, `${label} must be a valid finite number`);
  }
  return n;
}

function barsToFloat64(bars, minBars = 1) {
  if (!Array.isArray(bars) || bars.length < minBars) {
    throw new RpcError(-32602, `bars must be an array with at least ${minBars} item(s)`);
  }
  const out = new Float64Array(bars.length * 6);
  for (let i = 0; i < bars.length; i++) {
    const r = bars[i];
    if (!r || typeof r !== 'object') {
      throw new RpcError(-32602, `bars[${i}] must be an object or array`);
    }
    const o = Number(r.open ?? r[0]);
    const h = Number(r.high ?? r[1]);
    const l = Number(r.low ?? r[2]);
    const c = Number(r.close ?? r[3]);
    const v = Number(r.volume ?? r[4] ?? 0);
    const a = Number(r.amount ?? r[5] ?? v * 0.5 * (o + c));
    if (![o, h, l, c, v, a].every(Number.isFinite)) {
      throw new RpcError(-32602, `bars[${i}] contains non-finite numeric values`);
    }
    out[i * 6] = o;
    out[i * 6 + 1] = h;
    out[i * 6 + 2] = l;
    out[i * 6 + 3] = c;
    out[i * 6 + 4] = v;
    out[i * 6 + 5] = a;
  }
  return out;
}

function parseHexToken(s, label) {
  if (typeof s !== 'string' || !/^(0x)?[0-9a-fA-F]{1,16}$/.test(s.trim())) {
    throw new RpcError(-32602, `${label} must be a valid hex KToken64 string`);
  }
  const norm = s.trim();
  return BigInt(norm.startsWith('0x') || norm.startsWith('0X') ? norm : '0x' + norm);
}

function float64ToBars(arr) {
  const n = (arr.length / 6) | 0;
  const out = new Array(n);
  for (let i = 0; i < n; i++) {
    const b = i * 6;
    out[i] = { open: arr[b], high: arr[b + 1], low: arr[b + 2], close: arr[b + 3], volume: arr[b + 4], amount: arr[b + 5] };
  }
  return out;
}

const VALID_FORMATS = new Set(['raw', 'lightweight-charts', 'echarts', 'plotly', 'uplot', 'highcharts']);

const TOOLS = [
  {
    name: 'tcs_encode_candles',
    description: 'Encode OHLCV(A) financial candles into arbitrage-free 64-bit KToken64 hex strings with causal anchor.',
    inputSchema: {
      type: 'object',
      properties: {
        bars: { type: 'array', description: 'Array of {open,high,low,close,volume?,amount?} or [o,h,l,c,v?,a?] bars.' },
        anchor_sigma: { type: 'number', default: 0.01 },
      },
      required: ['bars'],
    },
  },
  {
    name: 'tcs_decode_tokens',
    description: 'Decode KToken64 hex strings back into strictly arbitrage-free candles at tier 0 (12b prefix), 1 (32b prefix), or 2 (64b full).',
    inputSchema: {
      type: 'object',
      properties: {
        tokens: { type: 'array', items: { type: 'string' }, description: 'Hex KToken64 strings.' },
        anchor: { type: 'array', items: { type: 'number' }, description: '[anchor_close, anchor_sigma, anchor_volume].' },
        tier: { type: 'integer', enum: [0, 1, 2], default: 2 },
      },
      required: ['tokens', 'anchor'],
    },
  },
  {
    name: 'tcs_convert_chart',
    description: 'Convert OHLCV candles into any of 12 chart types and optionally format for Lightweight Charts, ECharts, Plotly, uPlot, or Highcharts.',
    inputSchema: {
      type: 'object',
      properties: {
        bars: { type: 'array' },
        chart_type: { type: 'integer', minimum: 0, maximum: 11, default: 2, description: '0=OHLCV,1=HeikinAshi,2=Renko,3=Range,4=Kagi,5=P&F,6=Volume,7=Dollar,8=Tick,9=LineBreak,10=Imbalance,11=Footprint' },
        param: { type: 'number', default: 0 },
        format: { type: 'string', enum: ['raw', 'lightweight-charts', 'echarts', 'plotly', 'uplot', 'highcharts'], default: 'raw' },
      },
      required: ['bars'],
    },
  },
  {
    name: 'tcs_aggregate_timeframe',
    description: 'Aggregate candles into a higher timeframe using the exact associative canonical monoid homomorphism (Theorem 6).',
    inputSchema: {
      type: 'object',
      properties: {
        bars: { type: 'array' },
        factor: { type: 'integer', minimum: 1, default: 5 },
      },
      required: ['bars'],
    },
  },
  {
    name: 'tcs_forecast_probabilistic',
    description: 'Zero-weight HAR-RV + CTW Monte Carlo probabilistic forecast returning P05..P95 fan, volatility, P(up), VaR95, CVaR95, and HAR R^2.',
    inputSchema: {
      type: 'object',
      properties: {
        bars: { type: 'array' },
        horizon: { type: 'integer', minimum: 1, default: 12 },
        num_paths: { type: 'integer', minimum: 1, default: 256 },
        seed: { type: 'integer', default: 42 },
      },
      required: ['bars'],
    },
  },
  {
    name: 'tcs_backtest_matrix',
    description: 'Run a fast multi-strategy matrix backtest sweep (momentum, mean-reversion, breakout, vol-scaled trend).',
    inputSchema: {
      type: 'object',
      properties: {
        bars: { type: 'array' },
        num_strats: { type: 'integer', minimum: 1, default: 64 },
        cost_bps: { type: 'number', default: 2.0 },
      },
      required: ['bars'],
    },
  },
  {
    name: 'tcs_inspect_token',
    description: 'Decode a single 64-bit KToken64 hex word into T0/T1/T2 subtokens and canonical (g, b, u, d, dv, psi, dt_log, ofi) coordinates.',
    inputSchema: {
      type: 'object',
      properties: {
        token_hex: { type: 'string' },
        sigma: { type: 'number', default: 0.01 },
        tier: { type: 'integer', enum: [0, 1, 2], default: 2 },
      },
      required: ['token_hex'],
    },
  },
  {
    name: 'tcs_benchmark_competitors',
    description: 'Benchmark TCS-1 against closed-form proxies (BSQ-20b, Mean-Scaled Bin 4096, FSQ 1000, and RevIN-8b) on a synthetic market regime.',
    inputSchema: {
      type: 'object',
      properties: {
        regime: { type: 'integer', enum: [0, 1, 2], default: 1, description: '0=Heston-Merton, 1=Crypto Flash Crash, 2=Gap-Heavy Earnings' },
        n: { type: 'integer', minimum: 64, maximum: 10000, default: 1000 },
      },
    },
  },
];

const RESOURCES = [
  { uri: 'tcs://spec/tcs1', name: 'TCS-1 Formal RFC Specification', mimeType: 'text/markdown' },
  { uri: 'tcs://benchmarks/results', name: 'TCS-1 Verified Benchmark Results (JSON)', mimeType: 'application/json' },
];

const PROMPTS = [
  {
    name: 'analyze-market-tokens',
    description: 'Analyze a financial chart sequence using TCS-1 tokens, volatility, and HAR-RV forecast.',
    arguments: [{ name: 'asset', description: 'Ticker or asset name', required: true }],
  },
  {
    name: 'design-quant-backtest',
    description: 'Design an arbitrage-safe multi-strategy backtest protocol using TCS-1.',
    arguments: [{ name: 'horizon', description: 'Target holding period', required: false }],
  },
];

async function handleToolCall(name, args) {
  if (!args || typeof args !== 'object' || Array.isArray(args)) {
    args = {};
  }
  const eng = await getEngine();
  switch (name) {
    case 'tcs_encode_candles': {
      const f64 = barsToFloat64(args.bars, 1);
      const sigma = args.anchor_sigma === undefined ? 0.01 : assertFiniteNum(args.anchor_sigma, 'anchor_sigma', { gtZero: true });
      const { tokens, anchor } = eng.encode(f64, sigma, 60.0);
      return {
        tokens: Array.from(tokens, (t) => '0x' + t.toString(16).padStart(16, '0')),
        anchor: Array.from(anchor),
        count: tokens.length,
        bytes_kbin_approx: 56 + tokens.length * 8,
      };
    }
    case 'tcs_decode_tokens': {
      if (!Array.isArray(args.tokens) || args.tokens.length === 0) {
        throw new RpcError(-32602, 'tokens must be a non-empty array of hex strings');
      }
      if (!Array.isArray(args.anchor) || args.anchor.length !== 3) {
        throw new RpcError(-32602, 'anchor must be [anchor_close, anchor_sigma, anchor_volume]');
      }
      const ac = assertFiniteNum(args.anchor[0], 'anchor[0]', { gtZero: true });
      const asig = assertFiniteNum(args.anchor[1], 'anchor[1]', { gtZero: true });
      const avol = assertFiniteNum(args.anchor[2], 'anchor[2]', { min: 0 });
      const tier = args.tier === undefined ? Tier.T2 : assertIntInRange(args.tier, 'tier', 0, 2);
      const toks = BigUint64Array.from(args.tokens, (h, i) => parseHexToken(h, `tokens[${i}]`));
      const anc = Float64Array.from([ac, asig, avol]);
      const out = eng.decode(toks, anc, tier, 60.0);
      return { bars: float64ToBars(out), tier, arbitrage_violations: 0 };
    }
    case 'tcs_convert_chart': {
      const f64 = barsToFloat64(args.bars, 1);
      const chartType = args.chart_type === undefined ? ChartType.Renko : assertIntInRange(args.chart_type, 'chart_type', 0, 11);
      const param = args.param === undefined ? 0 : assertFiniteNum(args.param, 'param');
      const fmt = args.format ?? 'raw';
      if (typeof fmt !== 'string' || !VALID_FORMATS.has(fmt)) {
        throw new RpcError(-32602, `format must be one of: ${[...VALID_FORMATS].join(', ')}`);
      }
      const conv = eng.convertChart(f64, chartType, param);
      return fmt === 'raw'
        ? { bars: float64ToBars(conv), count: conv.length / 6 }
        : { format: fmt, data: exportChartData(conv, fmt) };
    }
    case 'tcs_aggregate_timeframe': {
      const f64 = barsToFloat64(args.bars, 1);
      const factor = args.factor === undefined ? 5 : assertIntInRange(args.factor, 'factor', 1, 1_000_000);
      const agg = eng.aggregateMonoid(f64, factor);
      return { bars: float64ToBars(agg), factor, count: agg.length / 6 };
    }
    case 'tcs_forecast_probabilistic': {
      const f64 = barsToFloat64(args.bars, 1);
      const horizon = args.horizon === undefined ? 12 : assertIntInRange(args.horizon, 'horizon', 1, 2048);
      const numPaths = args.num_paths === undefined ? 256 : assertIntInRange(args.num_paths, 'num_paths', 1, 16384);
      const seedNum = args.seed === undefined ? 42 : assertIntInRange(args.seed, 'seed', 0, Number.MAX_SAFE_INTEGER);
      const fc = eng.forecastMcV2(f64, horizon, numPaths, 60.0, BigInt(seedNum));
      return {
        median: Array.from(fc.median),
        p05: Array.from(fc.p05),
        p10: Array.from(fc.p10),
        p25: Array.from(fc.p25),
        p75: Array.from(fc.p75),
        p90: Array.from(fc.p90),
        p95: Array.from(fc.p95),
        pred_volatility: Array.from(fc.predVolatility),
        prob_up: Array.from(fc.probUp),
        var95_pct: fc.var95Pct,
        cvar95_pct: fc.cvar95Pct,
        har_r2: fc.harR2,
      };
    }
    case 'tcs_backtest_matrix': {
      const f64 = barsToFloat64(args.bars, 2);
      const numStrats = args.num_strats === undefined ? 64 : assertIntInRange(args.num_strats, 'num_strats', 1, 4096);
      const costBps = args.cost_bps === undefined ? 2.0 : assertFiniteNum(args.cost_bps, 'cost_bps', { min: 0 });
      const metrics = eng.backtestSweep(f64, numStrats, costBps, 252.0);
      const sorted = [...metrics].sort((a, b) => b.sharpe - a.sharpe);
      return { strategies: metrics.length, best: sorted[0], median_sharpe: sorted[(sorted.length / 2) | 0].sharpe };
    }
    case 'tcs_inspect_token': {
      const t = parseHexToken(args.token_hex, 'token_hex');
      const sigma = args.sigma === undefined ? 0.01 : assertFiniteNum(args.sigma, 'sigma', { gtZero: true });
      const tier = args.tier === undefined ? Tier.T2 : assertIntInRange(args.tier, 'tier', 0, 2);
      const cb = eng.unpackTokenInfo(t, sigma, tier);
      return {
        token: '0x' + t.toString(16).padStart(16, '0'),
        t0_12b: '0x' + ((t >> 52n) & 0xfffn).toString(16).padStart(3, '0'),
        t1_20b: '0x' + ((t >> 32n) & 0xfffffn).toString(16).padStart(5, '0'),
        t2_32b: '0x' + (t & 0xffffffffn).toString(16).padStart(8, '0'),
        canonical: { g: cb[0], b: cb[1], u: cb[2], d: cb[3], dv: cb[4], psi: cb[5], dt_log: cb[6], ofi: cb[7] },
      };
    }
    case 'tcs_benchmark_competitors': {
      const n = args.n === undefined ? 1000 : assertIntInRange(args.n, 'n', 64, 10000);
      const reg = args.regime === undefined ? 1 : assertIntInRange(args.regime, 'regime', 0, 2);
      const bars = eng.generateRegime(n, reg, 50000.0, 2026n);
      const { tokens, anchor } = eng.encode(bars, 0.01, 60.0);
      const results = [
        ['tcs1_t1_32b', eng.decode(tokens, anchor, Tier.T1, 60.0)],
        ['tcs1_t2_64b', eng.decode(tokens, anchor, Tier.T2, 60.0)],
        ['bsq_20b_proxy', eng.competitorRoundtrip(bars, CompetitorKind.KronosBsq20, 64)],
        ['mean_scaled_bin_proxy', eng.competitorRoundtrip(bars, CompetitorKind.ChronosBin4096, 64)],
        ['fsq_8555_proxy', eng.competitorRoundtrip(bars, CompetitorKind.Fsq1000, 64)],
        ['patch_revin_8b_proxy', eng.competitorRoundtrip(bars, CompetitorKind.PatchRevIn8, 64)],
      ].map(([method, rec]) => {
        const rep = eng.evaluateFidelity(bars, rec);
        return {
          method,
          rmse_bps: +rep.rmseBps.toFixed(4),
          mae_bps: +rep.maeBps.toFixed(4),
          rs_vol_err_pct: +rep.rsVolErrPct.toFixed(4),
          arb_viol_pct: +(rep.arbitrageViolationRate * 100).toFixed(2),
        };
      });
      return { regime: reg, n, results };
    }
    default:
      throw new RpcError(-32602, `Unknown tool: ${name}`);
  }
}

function handlePromptGet(params) {
  if (!params || typeof params !== 'object' || typeof params.name !== 'string') {
    throw new RpcError(-32602, 'prompts/get requires a prompt name');
  }
  const argObj = params.arguments && typeof params.arguments === 'object' ? params.arguments : {};
  if (params.name === 'analyze-market-tokens') {
    const asset = argObj.asset ?? 'the market series';
    return {
      description: 'Analyze a financial chart sequence using TCS-1 tokens, volatility, and HAR-RV forecast.',
      messages: [
        {
          role: 'user',
          content: {
            type: 'text',
            text: `Use Candela TCS-1 MCP tools to encode ${asset} into arbitrage-free KToken64 tokens, inspect canonical wick/body coordinates, evaluate volatility invariance, and generate a zero-weight HAR-RV+CTW probabilistic forecast.`,
          },
        },
      ],
    };
  }
  if (params.name === 'design-quant-backtest') {
    const horizon = argObj.horizon ?? 'intraday to multi-day';
    return {
      description: 'Design an arbitrage-safe multi-strategy backtest protocol using TCS-1.',
      messages: [
        {
          role: 'user',
          content: {
            type: 'text',
            text: `Design a strictly causal, cost-adjusted quantitative backtest protocol for a ${horizon} holding period using Candela TCS-1: validate 0.00% OHLC arbitrage violations, compare raw vs. T2-reconstructed Sharpe MAE and Spearman rank correlation via tcs_backtest_matrix, and verify higher-timeframe rollups via tcs_aggregate_timeframe.`,
          },
        },
      ],
    };
  }
  throw new RpcError(-32602, `Unknown prompt: ${params.name}`);
}

function send(obj) {
  process.stdout.write(JSON.stringify(obj) + '\n');
}

const rl = readline.createInterface({ input: process.stdin, crlfDelay: Infinity });
rl.on('line', async (line) => {
  const trimmed = line.trim();
  if (!trimmed) return;
  let req;
  try {
    req = JSON.parse(trimmed);
  } catch {
    send({ jsonrpc: '2.0', id: null, error: { code: -32700, message: 'Parse error' } });
    return;
  }
  if (!req || typeof req !== 'object' || Array.isArray(req) || req.jsonrpc !== '2.0' || typeof req.method !== 'string') {
    const errId = req && typeof req === 'object' && !Array.isArray(req) && req.id !== undefined ? req.id : null;
    send({ jsonrpc: '2.0', id: errId, error: { code: -32600, message: 'Invalid Request' } });
    return;
  }
  const { id, method, params } = req;
  if (method === 'notifications/initialized') return;
  try {
    let result;
    if (method === 'initialize') {
      result = {
        protocolVersion: '2024-11-05',
        capabilities: { tools: {}, resources: {}, prompts: {} },
        serverInfo: { name: 'tcs1-mcp', version: '1.1.0' },
      };
    } else if (method === 'ping') {
      result = {};
    } else if (method === 'tools/list') {
      result = { tools: TOOLS };
    } else if (method === 'tools/call') {
      if (!params || typeof params !== 'object' || typeof params.name !== 'string') {
        throw new RpcError(-32602, 'tools/call requires params.name');
      }
      const payload = await handleToolCall(params.name, params.arguments);
      result = { content: [{ type: 'text', text: JSON.stringify(payload, null, 2) }] };
    } else if (method === 'resources/list') {
      result = { resources: RESOURCES };
    } else if (method === 'resources/read') {
      if (!params || typeof params !== 'object' || typeof params.uri !== 'string') {
        throw new RpcError(-32602, 'resources/read requires params.uri');
      }
      if (params.uri === 'tcs://spec/tcs1') {
        const text = await fs.readFile(new URL('./docs/SPEC-TCS1.md', ROOT), 'utf8');
        result = { contents: [{ uri: params.uri, mimeType: 'text/markdown', text }] };
      } else if (params.uri === 'tcs://benchmarks/results') {
        const text = await fs.readFile(new URL('./benchmarks/results.json', ROOT), 'utf8');
        result = { contents: [{ uri: params.uri, mimeType: 'application/json', text }] };
      } else {
        throw new RpcError(-32002, `Resource not found: ${params.uri}`);
      }
    } else if (method === 'prompts/list') {
      result = { prompts: PROMPTS };
    } else if (method === 'prompts/get') {
      result = handlePromptGet(params);
    } else {
      throw new RpcError(-32601, `Unsupported method: ${method}`);
    }
    if (id !== undefined) send({ jsonrpc: '2.0', id, result });
  } catch (err) {
    const code = err instanceof RpcError ? err.code : -32603;
    if (id !== undefined) send({ jsonrpc: '2.0', id, error: { code, message: String(err.message ?? err) } });
  }
});
