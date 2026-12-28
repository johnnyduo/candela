#!/usr/bin/env node
/**
 * Real Binance Exchange Empirical Research Benchmark (zero external dependencies).
 *
 * Fetches (or replays offline from benchmarks/data/binance/) aligned real OHLCV +
 * quote-asset volume (amount) + taker-buy order-flow imbalance (OFI) across:
 *   - BTCUSDT 1m  (5,000 bars ending on a 15-minute boundary)
 *   - BTCUSDT 5m  (1,000 aligned official exchange bars)
 *   - BTCUSDT 15m (  333 aligned official exchange bars)
 *   - BTCUSDT 1h  (1,000 bars ≈ 42 days)
 *   - BTCUSDT 1d  (1,000 bars ≈ 2.74 years)
 *   - ETHUSDT, SOLUSDT, BNBUSDT 1m (2,000 aligned bars matching tail of BTCUSDT 1m)
 *
 * Usage:
 *   node benchmarks/binance_empirical.mjs --fetch     # pull fresh snapshot & evaluate
 *   node benchmarks/binance_empirical.mjs --offline   # reproduce from committed CSVs
 */

import crypto from 'node:crypto';
import fs from 'node:fs/promises';
import path from 'node:path';
import { execFileSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';

const ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const DATA_DIR = path.join(ROOT, 'benchmarks', 'data', 'binance');
const CLI = path.join(ROOT, 'target', 'release', 'tokcandle');
const OUT_JSON = path.join(ROOT, 'benchmarks', 'binance_results.json');
const REST_BASE = 'https://data-api.binance.vision';

const INTERVAL_MS = {
  '1m': 60_000,
  '5m': 300_000,
  '15m': 900_000,
  '1h': 3_600_000,
  '1d': 86_400_000,
};

const CSV_HEADER = 'timestamp_ms,open,high,low,close,volume,amount,duration_secs,ofi\n';

async function fetchJsonWithRetry(url, retries = 3) {
  let lastErr;
  for (let i = 0; i < retries; i++) {
    try {
      const res = await fetch(url);
      if (!res.ok) throw new Error(`HTTP ${res.status} for ${url}`);
      return await res.json();
    } catch (err) {
      lastErr = err;
      await new Promise((r) => setTimeout(r, 400 * (i + 1)));
    }
  }
  throw lastErr;
}

async function fetchKlinesRange(symbol, interval, totalBars, endTimeMs = null) {
  const stepMs = INTERVAL_MS[interval];
  const collected = [];
  let cursorEnd = endTimeMs;
  while (collected.length < totalBars) {
    const need = Math.min(1000, totalBars - collected.length);
    const qs = new URLSearchParams({ symbol, interval, limit: String(need) });
    if (cursorEnd !== null) qs.set('endTime', String(cursorEnd));
    const batch = await fetchJsonWithRetry(`${REST_BASE}/api/v3/klines?${qs}`);
    if (!Array.isArray(batch) || batch.length === 0) break;
    collected.unshift(...batch);
    cursorEnd = batch[0][0] - 1;
    if (batch.length < need) break;
  }
  // Keep exact requested tail and deduplicate by open_time
  const map = new Map();
  for (const row of collected) map.set(row[0], row);
  const sorted = [...map.values()].sort((a, b) => a[0] - b[0]);
  return sorted.slice(-totalBars).map((k) => {
    const ts = Number(k[0]);
    const o = Number(k[1]);
    const h = Number(k[2]);
    const l = Number(k[3]);
    const c = Number(k[4]);
    const v = Number(k[5]);
    const qv = Number(k[7]);
    const takerBuyV = Number(k[9]);
    const ofi = v > 0 ? Math.max(-1, Math.min(1, (2 * takerBuyV) / v - 1)) : 0;
    return [ts, o, h, l, c, v, qv, stepMs / 1000, ofi];
  });
}

async function fetchKlinesFromStart(symbol, interval, startTimeMs, maxBars) {
  const stepMs = INTERVAL_MS[interval];
  const collected = [];
  let cursorStart = startTimeMs;
  while (collected.length < maxBars) {
    const need = Math.min(1000, maxBars - collected.length);
    const qs = new URLSearchParams({ symbol, interval, startTime: String(cursorStart), limit: String(need) });
    const batch = await fetchJsonWithRetry(`${REST_BASE}/api/v3/klines?${qs}`);
    if (!Array.isArray(batch) || batch.length === 0) break;
    collected.push(...batch);
    cursorStart = batch[batch.length - 1][0] + stepMs;
    if (batch.length < need) break;
  }
  return collected.slice(0, maxBars).map((k) => {
    const ts = Number(k[0]);
    const o = Number(k[1]);
    const h = Number(k[2]);
    const l = Number(k[3]);
    const c = Number(k[4]);
    const v = Number(k[5]);
    const qv = Number(k[7]);
    const takerBuyV = Number(k[9]);
    const ofi = v > 0 ? Math.max(-1, Math.min(1, (2 * takerBuyV) / v - 1)) : 0;
    return [ts, o, h, l, c, v, qv, stepMs / 1000, ofi];
  });
}

function rowsToCsv(rows) {
  let s = CSV_HEADER;
  for (const r of rows) {
    s += `${r[0]},${r[1]},${r[2]},${r[3]},${r[4]},${r[5]},${r[6]},${r[7]},${r[8].toFixed(6)}\n`;
  }
  return s;
}

function sha256(text) {
  return crypto.createHash('sha256').update(text).digest('hex');
}

async function saveDataset(name, rows) {
  const csv = rowsToCsv(rows);
  const filePath = path.join(DATA_DIR, name);
  await fs.writeFile(filePath, csv);
  return {
    file: name,
    bars: rows.length,
    start_utc: new Date(rows[0][0]).toISOString(),
    end_utc: new Date(rows[rows.length - 1][0]).toISOString(),
    sha256: sha256(csv),
  };
}

async function fetchSnapshot() {
  await fs.mkdir(DATA_DIR, { recursive: true });
  // Align end boundary to last closed 15-minute UTC boundary (minus 1 minute buffer)
  const now = Date.now();
  const boundary15m = Math.floor((now - 120_000) / INTERVAL_MS['15m']) * INTERVAL_MS['15m'];
  const end1m = boundary15m - INTERVAL_MS['1m']; // last bar opens at boundary15m - 1m, closes at boundary15m
  const start5000 = boundary15m - 5000 * INTERVAL_MS['1m'];
  // Align 5000 bars so 15m chunks start cleanly on a 15-min boundary
  const alignedStart = Math.ceil(start5000 / INTERVAL_MS['15m']) * INTERVAL_MS['15m'];
  const n1m = (boundary15m - alignedStart) / INTERVAL_MS['1m'];
  const n5m = Math.floor(n1m / 5);
  const n15m = Math.floor(n1m / 15);
  const panelStart = boundary15m - 2000 * INTERVAL_MS['1m'];

  console.log(`Fetching real Binance data ending ${new Date(boundary15m).toISOString()} (${n1m} 1m bars)...`);
  const btc1m = await fetchKlinesFromStart('BTCUSDT', '1m', alignedStart, n1m);
  const btc5m = await fetchKlinesFromStart('BTCUSDT', '5m', alignedStart, n5m);
  const btc15m = await fetchKlinesFromStart('BTCUSDT', '15m', alignedStart, n15m);
  const btc1h = await fetchKlinesRange('BTCUSDT', '1h', 1000, boundary15m - INTERVAL_MS['1h']);
  const btc1d = await fetchKlinesRange('BTCUSDT', '1d', 1000, Math.floor(now / INTERVAL_MS['1d']) * INTERVAL_MS['1d'] - INTERVAL_MS['1d']);
  const eth1m = await fetchKlinesFromStart('ETHUSDT', '1m', panelStart, 2000);
  const sol1m = await fetchKlinesFromStart('SOLUSDT', '1m', panelStart, 2000);
  const bnb1m = await fetchKlinesFromStart('BNBUSDT', '1m', panelStart, 2000);

  const manifest = {
    source: `${REST_BASE}/api/v3/klines`,
    fetched_at_utc: new Date().toISOString(),
    aligned_1m_start_utc: new Date(alignedStart).toISOString(),
    aligned_1m_end_utc: new Date(boundary15m).toISOString(),
    datasets: {
      btcusdt_1m: await saveDataset('btcusdt_1m.csv', btc1m),
      btcusdt_5m: await saveDataset('btcusdt_5m.csv', btc5m),
      btcusdt_15m: await saveDataset('btcusdt_15m.csv', btc15m),
      btcusdt_1h: await saveDataset('btcusdt_1h.csv', btc1h),
      btcusdt_1d: await saveDataset('btcusdt_1d.csv', btc1d),
      ethusdt_1m: await saveDataset('ethusdt_1m.csv', eth1m),
      solusdt_1m: await saveDataset('solusdt_1m.csv', sol1m),
      bnbusdt_1m: await saveDataset('bnbusdt_1m.csv', bnb1m),
    },
  };
  await fs.writeFile(path.join(DATA_DIR, 'manifest.json'), JSON.stringify(manifest, null, 2) + '\n');
  console.log(`Saved 8 real Binance CSV snapshots to ${DATA_DIR}`);
  return manifest;
}

function runEvalCsv(file, extraFlags = []) {
  const fullPath = path.join(DATA_DIR, file);
  const out = execFileSync(CLI, ['eval-csv', fullPath, '--json', ...extraFlags], {
    maxBuffer: 20 * 1024 * 1024,
    encoding: 'utf8',
  });
  const parsed = JSON.parse(out);
  parsed.file = path.relative(ROOT, fullPath).replace(/\\/g, '/');
  return parsed;
}

function runEvalPanel3d() {
  const out = execFileSync(
    CLI,
    [
      'eval-panel3d',
      path.join(DATA_DIR, 'btcusdt_1m.csv'),
      path.join(DATA_DIR, 'ethusdt_1m.csv'),
      path.join(DATA_DIR, 'solusdt_1m.csv'),
      path.join(DATA_DIR, 'bnbusdt_1m.csv'),
      '--btc5m', path.join(DATA_DIR, 'btcusdt_5m.csv'),
      '--btc15m', path.join(DATA_DIR, 'btcusdt_15m.csv'),
      '--json',
    ],
    { maxBuffer: 10 * 1024 * 1024, encoding: 'utf8' }
  );
  return JSON.parse(out);
}

async function main() {
  const forceFetch = process.argv.includes('--fetch');
  const manifestPath = path.join(DATA_DIR, 'manifest.json');
  let manifest;
  if (forceFetch) {
    manifest = await fetchSnapshot();
  } else {
    try {
      manifest = JSON.parse(await fs.readFile(manifestPath, 'utf8'));
      // Verify SHA-256 checksums for offline reproducibility
      for (const meta of Object.values(manifest.datasets)) {
        const text = await fs.readFile(path.join(DATA_DIR, meta.file), 'utf8');
        if (sha256(text) !== meta.sha256) {
          throw new Error(`SHA-256 mismatch for ${meta.file}`);
        }
      }
      console.log(`Offline snapshot verified (8/8 SHA-256 matches, fetched ${manifest.fetched_at_utc})`);
    } catch (err) {
      if (process.argv.includes('--offline')) throw err;
      manifest = await fetchSnapshot();
    }
  }

  console.log('Running apples-to-apples native evaluations on real Binance data...');
  const results = {
    source: manifest.source,
    fetched_at_utc: manifest.fetched_at_utc,
    manifest: manifest.datasets,
    evaluations: {
      btcusdt_1m: runEvalCsv('btcusdt_1m.csv', ['--charts', '--forecast', '--backtest-strats', '500']),
      btcusdt_1h: runEvalCsv('btcusdt_1h.csv', ['--forecast', '--backtest-strats', '500']),
      btcusdt_1d: runEvalCsv('btcusdt_1d.csv', ['--forecast', '--backtest-strats', '500']),
      ethusdt_1m: runEvalCsv('ethusdt_1m.csv', ['--backtest-strats', '500']),
      solusdt_1m: runEvalCsv('solusdt_1m.csv', ['--backtest-strats', '500']),
      bnbusdt_1m: runEvalCsv('bnbusdt_1m.csv', ['--backtest-strats', '500']),
    },
    panel3d_and_exchange_rollup: runEvalPanel3d(),
  };

  await fs.writeFile(OUT_JSON, JSON.stringify(results, null, 2) + '\n');
  console.log(`Wrote ${OUT_JSON}`);

  // Concise console summary
  for (const key of ['btcusdt_1m', 'btcusdt_1d']) {
    const ev = results.evaluations[key];
    console.log(`\n=== ${key} (${ev.bars} bars) ===`);
    for (const m of ev.methods) {
      console.log(
        `  ${m.method.padEnd(24)} ${String(m.bits).padStart(3)}b | RMSE=${String(m.rmse_bps).padStart(8)} bps | Max=${String(m.max_err_bps).padStart(8)} | SQNR=${String(m.sqnr_db).padStart(6)} dB | RS=${String(m.rs_vol_err_pct).padStart(7)}% | Arb=${String(m.arb_viol_pct).padStart(5)}% | ShMAE=${m.bt_sharpe_mae.toFixed(5)} | ρ=${m.bt_sharpe_rank_rho.toFixed(4)}`
      );
    }
  }
  console.log('\n=== 3D Panel & Official Exchange Rollup ===');
  console.log(JSON.stringify(results.panel3d_and_exchange_rollup, null, 2));
}

main().catch((err) => {
  console.error(err);
  process.exit(1);
});
