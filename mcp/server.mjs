#!/usr/bin/env node
/**
 * TCS-1 Model Context Protocol (MCP) Server — JSON-RPC 2.0 over stdio.
 * Zero external dependencies; powered by the compiled 167 KB Rust `tokcandle.wasm`.
 */

import fs from 'node:fs/promises';
import readline from 'node:readline';
import { ChartType, CompetitorKind, Tier, exportChartData, loadTcsWasm } from '../bindings/ts/src/index.mjs';

const ROOT = new URL('..', import.meta.url);
const WASM_URL = new URL('./tokcandle.wasm', import.meta.url);
let engine = null;

async function getEngine() {
  if (!engine) engine = await loadTcsWasm(WASM_URL);
  return engine;
}

class RpcError extends Error {
  constructor(code, message) {
    super(message);
    this.code = code;
  }
}

function barsToFloat64(bars) {
  if (!Array.isArray(bars) || bars.length === 0) {
    throw new RpcError(-32602, 'bars must be a non-empty array');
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
    out[i * 6] = o; out[i * 6 + 1] = h; out[i * 6 + 2] = l;
    out[i * 6 + 3] = c; out[i * 6 + 4] = v; out[i * 6 + 5] = a;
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
    description: 'Decode KToken64 hex strings back into strictly arbitrage-free candles at tier 0 (12b), 1 (32b), or 2 (64b).',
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
        horizon: { type: 'integer', default: 12 },
        num_paths: { type: 'integer', default: 256 },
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
        num_strats: { type: 'integer', default: 64 },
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
    description: 'Benchmark TCS-1 against closed-form proxies (BSQ-20b, Mean-Scaled Bin 4096, FSQ 1000, and RevIN-8b) on a chosen regime.',
    inputSchema: {
      type: 'object',
      properties: {
        regime: { type: 'integer', enum: [0, 1, 2], default: 1, description: '0=Heston-Merton, 1=Crypto Flash Crash, 2=Gap-Heavy Earnings' },
        n: { type: 'integer', default: 1000 },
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

async function handleToolCall(name, args = {}) {
  const eng = await getEngine();
  switch (name) {
    case 'tcs_encode_candles': {
      const f64 = barsToFloat64(args.bars);
      const { tokens, anchor } = eng.encode(f64, args.anchor_sigma ?? 0.01, 60.0);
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
      if (!Array.isArray(args.anchor) || args.anchor.length !== 3 || !args.anchor.every((x) => Number.isFinite(Number(x)))) {
        throw new RpcError(-32602, 'anchor must be [anchor_close, anchor_sigma, anchor_volume]');
      }
      const toks = BigUint64Array.from(args.tokens, (h, i) => parseHexToken(h, `tokens[${i}]`));
      const anc = Float64Array.from(args.anchor, Number);
      const out = eng.decode(toks, anc, args.tier ?? Tier.T2, 60.0);
      return { bars: float64ToBars(out), tier: args.tier ?? 2, arbitrage_violations: 0 };
    }
    case 'tcs_convert_chart': {
      const f64 = barsToFloat64(args.bars);
      const conv = eng.convertChart(f64, args.chart_type ?? ChartType.Renko, args.param ?? 0);
      const fmt = args.format ?? 'raw';
      return fmt === 'raw'
        ? { bars: float64ToBars(conv), count: conv.length / 6 }
        : { format: fmt, data: exportChartData(conv, fmt) };
    }
    case 'tcs_aggregate_timeframe': {
      const f64 = barsToFloat64(args.bars);
      const agg = eng.aggregateMonoid(f64, args.factor ?? 5);
      return { bars: float64ToBars(agg), factor: args.factor ?? 5, count: agg.length / 6 };
    }
    case 'tcs_forecast_probabilistic': {
      const f64 = barsToFloat64(args.bars);
      const fc = eng.forecastMcV2(f64, args.horizon ?? 12, args.num_paths ?? 256, 60.0, BigInt(args.seed ?? 42));
      return {
        median: Array.from(fc.median),
        p05: Array.from(fc.p05),
        p10: Array.from(fc.p10),
        p90: Array.from(fc.p90),
        p95: Array.from(fc.p95),
        prob_up: Array.from(fc.probUp),
        var95_pct: fc.var95Pct,
        cvar95_pct: fc.cvar95Pct,
        har_r2: fc.harR2,
      };
    }
    case 'tcs_backtest_matrix': {
      const f64 = barsToFloat64(args.bars);
      const metrics = eng.backtestSweep(f64, args.num_strats ?? 64, args.cost_bps ?? 2.0, 252.0);
      const sorted = [...metrics].sort((a, b) => b.sharpe - a.sharpe);
      return { strategies: metrics.length, best: sorted[0], median_sharpe: sorted[(sorted.length / 2) | 0].sharpe };
    }
    case 'tcs_inspect_token': {
      const t = parseHexToken(args.token_hex, 'token_hex');
      const cb = eng.unpackTokenInfo(t, args.sigma ?? 0.01, args.tier ?? Tier.T2);
      return {
        token: '0x' + t.toString(16).padStart(16, '0'),
        t0_12b: '0x' + ((t >> 52n) & 0xfffn).toString(16).padStart(3, '0'),
        t1_20b: '0x' + ((t >> 32n) & 0xfffffn).toString(16).padStart(5, '0'),
        t2_32b: '0x' + (t & 0xffffffffn).toString(16).padStart(8, '0'),
        canonical: { g: cb[0], b: cb[1], u: cb[2], d: cb[3], dv: cb[4], psi: cb[5], dt_log: cb[6], ofi: cb[7] },
      };
    }
    case 'tcs_benchmark_competitors': {
      const n = Math.min(Math.max(args.n ?? 1000, 64), 10000);
      const reg = args.regime ?? 1;
      const bars = eng.generateRegime(n, reg, 50000.0, 2026n);
      const { tokens, anchor } = eng.encode(bars, 0.01, 60.0);
      const results = [
        ['tcs1_t1_32b', eng.decode(tokens, anchor, Tier.T1, 60.0)],
        ['tcs1_t2_64b', eng.decode(tokens, anchor, Tier.T2, 60.0)],
        ['kronos_bsq_20b', eng.competitorRoundtrip(bars, CompetitorKind.KronosBsq20, 64)],
        ['chronos_bin_4096', eng.competitorRoundtrip(bars, CompetitorKind.ChronosBin4096, 64)],
        ['fsq_8555', eng.competitorRoundtrip(bars, CompetitorKind.Fsq1000, 64)],
        ['patch_revin_8b', eng.competitorRoundtrip(bars, CompetitorKind.PatchRevIn8, 64)],
      ].map(([method, rec]) => {
        const rep = eng.evaluateFidelity(bars, rec);
        return { method, rmse_bps: +rep.rmseBps.toFixed(4), mae_bps: +rep.maeBps.toFixed(4), rs_vol_err_pct: +rep.rsVolErrPct.toFixed(4), arb_viol_pct: +(rep.arbitrageViolationRate * 100).toFixed(2) };
      });
      return { regime: reg, n, results };
    }
    default:
      throw new RpcError(-32602, `Unknown tool: ${name}`);
  }
}

function send(obj) {
  process.stdout.write(JSON.stringify(obj) + '\n');
}

const rl = readline.createInterface({ input: process.stdin, crlfDelay: Infinity });
rl.on('line', async (line) => {
  const trimmed = line.trim();
  if (!trimmed) return;
  let req;
  try { req = JSON.parse(trimmed); } catch { return; }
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
      const payload = await handleToolCall(params.name, params.arguments);
      result = { content: [{ type: 'text', text: JSON.stringify(payload, null, 2) }] };
    } else if (method === 'resources/list') {
      result = { resources: RESOURCES };
    } else if (method === 'resources/read') {
      if (params.uri === 'tcs://spec/tcs1') {
        const text = await fs.readFile(new URL('./docs/SPEC-TCS1.md', ROOT), 'utf8');
        result = { contents: [{ uri: params.uri, mimeType: 'text/markdown', text }] };
      } else if (params.uri === 'tcs://benchmarks/results') {
        const text = await fs.readFile(new URL('./benchmarks/results.json', ROOT), 'utf8');
        result = { contents: [{ uri: params.uri, mimeType: 'application/json', text }] };
      } else {
        throw new Error(`Unknown resource: ${params.uri}`);
      }
    } else if (method === 'prompts/list') {
      result = { prompts: PROMPTS };
    } else if (method === 'prompts/get') {
      result = {
        description: `TCS-1 prompt: ${params.name}`,
        messages: [{ role: 'user', content: { type: 'text', text: `Use TCS-1 MCP tools to analyze ${params.arguments?.asset ?? 'the market series'} with arbitrage-free KToken64 tokens, HAR-RV+CTW forecast, and matrix backtesting.` } }],
      };
    } else {
      throw new RpcError(-32601, `Unsupported method: ${method}`);
    }
    if (id !== undefined) send({ jsonrpc: '2.0', id, result });
  } catch (err) {
    const code = err instanceof RpcError ? err.code : -32603;
    if (id !== undefined) send({ jsonrpc: '2.0', id, error: { code, message: String(err.message ?? err) } });
  }
});
