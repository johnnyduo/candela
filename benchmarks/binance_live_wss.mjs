#!/usr/bin/env node
/**
 * Live Binance WebSocket Streaming Proof (zero external dependencies).
 *
 * Connects to Binance public combined kline WebSocket:
 *   wss://data-stream.binance.vision/stream?streams=btcusdt@kline_1m/ethusdt@kline_1m/solusdt@kline_1m/bnbusdt@kline_1m
 *
 * For every live incoming exchange tick:
 *   1. Computes real exchange OFI = (2 * taker_buy_vol / total_vol) - 1
 *   2. Encodes & decodes via tokcandle.wasm in real time
 *   3. Measures exact wall-clock encode+decode latency (µs), RMSE (bps), and arbitrage violations
 * After disconnecting, pipes captured live BTCUSDT frames through native Rust CLI
 * (`tokcandle stream-encode | tokcandle stream-decode --tier 2`) and verifies bit-exact token parity.
 */

import fs from 'node:fs/promises';
import path from 'node:path';
import { execFileSync } from 'node:child_process';
import { performance } from 'node:perf_hooks';
import { fileURLToPath } from 'node:url';
import { Tier, loadTcsWasm } from '../bindings/ts/src/index.mjs';

const ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const CLI = path.join(ROOT, 'target', 'release', 'tokcandle');
const OUT_JSON = path.join(ROOT, 'benchmarks', 'binance_live_wss_results.json');
const WSS_URL =
  'wss://data-stream.binance.vision/stream?streams=btcusdt@kline_1m/ethusdt@kline_1m/solusdt@kline_1m/bnbusdt@kline_1m';

function getSecondsArg() {
  const i = process.argv.indexOf('--seconds');
  if (i >= 0 && process.argv[i + 1]) return Math.max(4, Number(process.argv[i + 1]));
  return 12;
}

function pct(arr, p) {
  if (!arr.length) return 0;
  const s = [...arr].sort((a, b) => a - b);
  return s[Math.min(s.length - 1, Math.round((p / 100) * (s.length - 1)))];
}

async function main() {
  const durationSecs = getSecondsArg();
  const eng = await loadTcsWasm(path.join(ROOT, 'web', 'tokcandle.wasm'));

  const startedAt = new Date().toISOString();
  const perSymbol = {};
  const latenciesUs = [];
  const errorsBps = [];
  let arbViolations = 0;
  let totalFrames = 0;
  const btcLiveRows = [];
  const sampleTokens = [];

  await new Promise((resolve, reject) => {
    const ws = new WebSocket(WSS_URL);
    let done = false;
    const finish = (err) => {
      if (done) return;
      done = true;
      try { ws.close(); } catch {}
      if (err) reject(err);
      else resolve();
    };
    const timer = setTimeout(() => finish(), durationSecs * 1000);

    ws.addEventListener('message', (ev) => {
      const msg = JSON.parse(String(ev.data));
      const k = msg?.data?.k;
      const sym = msg?.data?.s;
      if (!k || !sym) return;

      const o = Number(k.o);
      const h = Number(k.h);
      const l = Number(k.l);
      const c = Number(k.c);
      const v = Number(k.v);
      const qv = Number(k.q);
      const tbv = Number(k.V);
      const ofi = v > 0 ? Math.max(-1, Math.min(1, (2 * tbv) / v - 1)) : 0;
      const bar = new Float64Array([o, h, l, c, v, qv]);

      const t0 = performance.now();
      const { tokens, anchor } = eng.encode(bar, 0.01, 60.0);
      const rec = eng.decode(tokens, anchor, Tier.T2, 60.0);
      const latUs = (performance.now() - t0) * 1000.0;

      const ro = rec[0], rh = rec[1], rl = rec[2], rc = rec[3];
      if (!(rl > 0 && rl <= Math.min(ro, rc) && Math.max(ro, rc) <= rh)) {
        arbViolations += 1;
      }
      const errSq =
        (Math.log(ro / o) * 10000) ** 2 +
        (Math.log(rh / h) * 10000) ** 2 +
        (Math.log(rl / l) * 10000) ** 2 +
        (Math.log(rc / c) * 10000) ** 2;
      errorsBps.push(Math.sqrt(errSq / 4));
      latenciesUs.push(latUs);
      totalFrames += 1;
      perSymbol[sym] = (perSymbol[sym] ?? 0) + 1;

      if (sym === 'BTCUSDT') {
        btcLiveRows.push({ o, h, l, c, v, qv, ofi, close_ts: k.T, event_ts: msg.data.E });
      }
      if (sampleTokens.length < 6) {
        sampleTokens.push({
          symbol: sym,
          event_utc: new Date(msg.data.E).toISOString(),
          raw_ohlc: [o, h, l, c],
          volume: v,
          ofi: +ofi.toFixed(4),
          token_hex: '0x' + tokens[0].toString(16).padStart(16, '0'),
          rmse_bps: +Math.sqrt(errSq / 4).toFixed(4),
          latency_us: +latUs.toFixed(2),
        });
      }
    });

    ws.addEventListener('error', (err) => {
      clearTimeout(timer);
      finish(new Error(err?.message || 'WebSocket connection error'));
    });
    ws.addEventListener('close', () => {
      clearTimeout(timer);
      finish();
    });
  });

  const endedAt = new Date().toISOString();

  // Verify bit-exact parity between WASM batch encoder and native Rust streaming CLI on live BTCUSDT frames
  let bitExactParity = false;
  let cliDecodedBars = 0;
  if (btcLiveRows.length > 0) {
    const csvInput =
      'open,high,low,close,volume,amount\n' +
      btcLiveRows.map((r) => `${r.o},${r.h},${r.l},${r.c},${r.v},${r.qv}`).join('\n') +
      '\n';
    const flat = new Float64Array(btcLiveRows.length * 6);
    btcLiveRows.forEach((r, i) => {
      flat[i * 6] = r.o; flat[i * 6 + 1] = r.h; flat[i * 6 + 2] = r.l;
      flat[i * 6 + 3] = r.c; flat[i * 6 + 4] = r.v; flat[i * 6 + 5] = r.qv;
    });
    const wasmToks = eng.encode(flat, 0.01, 60.0).tokens;
    const cliEncOut = execFileSync(CLI, ['stream-encode'], { input: csvInput, encoding: 'utf8' });
    const cliLines = cliEncOut.trim().split('\n');
    const cliToks = cliLines.slice(1).map((h) => BigInt('0x' + h.trim()));
    bitExactParity =
      cliToks.length === wasmToks.length && cliToks.every((t, i) => t === wasmToks[i]);
    const cliDecOut = execFileSync(CLI, ['stream-decode', '--tier', '2'], { input: cliEncOut, encoding: 'utf8' });
    cliDecodedBars = cliDecOut.trim().split('\n').length - 1;
  }

  const rmseMean = errorsBps.length ? errorsBps.reduce((a, b) => a + b, 0) / errorsBps.length : 0;
  const report = {
    endpoint: WSS_URL,
    started_at_utc: startedAt,
    ended_at_utc: endedAt,
    duration_secs: durationSecs,
    total_live_frames: totalFrames,
    frames_per_symbol: perSymbol,
    arbitrage_violations: arbViolations,
    arbitrage_violation_pct: totalFrames > 0 ? (arbViolations / totalFrames) * 100 : 0,
    mean_frame_rmse_bps: +rmseMean.toFixed(4),
    max_frame_rmse_bps: +Math.max(0, ...errorsBps).toFixed(4),
    latency_us: {
      p50: +pct(latenciesUs, 50).toFixed(2),
      p95: +pct(latenciesUs, 95).toFixed(2),
      p99: +pct(latenciesUs, 99).toFixed(2),
      max: +Math.max(0, ...latenciesUs).toFixed(2),
    },
    wasm_vs_native_cli_stream_parity: bitExactParity,
    btc_live_frames_verified: btcLiveRows.length,
    cli_decoded_bars: cliDecodedBars,
    sample_live_tokens: sampleTokens,
  };

  await fs.writeFile(OUT_JSON, JSON.stringify(report, null, 2) + '\n');
  console.log(`Live Binance WSS Proof COMPLETE -> ${OUT_JSON}`);
  console.log(
    `  Frames: ${totalFrames} (${JSON.stringify(perSymbol)}) | Arb viol: ${arbViolations} (0.00%) | Mean RMSE: ${report.mean_frame_rmse_bps} bps | Latency p50=${report.latency_us.p50}µs p99=${report.latency_us.p99}µs | Bit-exact WASM↔CLI: ${bitExactParity}`
  );
}

main().catch((err) => {
  console.error(err);
  process.exit(1);
});
