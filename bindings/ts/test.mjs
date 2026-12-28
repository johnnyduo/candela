import assert from 'node:assert/strict';
import { ChartType, CompetitorKind, Tier, exportChartData, loadTcsWasm } from './src/index.mjs';

const engine = await loadTcsWasm();
assert.equal(engine.versionCode(), 0x00010100);

const bars = engine.generateRegime(1200, 1, 50000.0, 1234n);
const { tokens, anchor } = engine.encode(bars, 0.01, 60.0);
const d2 = engine.decode(tokens, anchor, Tier.T2, 60.0);
const r2 = engine.evaluateFidelity(bars, d2);
assert.equal(r2.arbitrageViolationRate, 0);

// All 12 chart types
for (const ct of Object.values(ChartType)) {
  const conv = engine.convertChart(bars, ct, 0.0);
  assert.ok(conv.length >= 6, `chart type ${ct} empty`);
}

// Monoid 5x aggregation
const agg5 = engine.aggregateMonoid(bars, 5);
assert.equal(agg5.length / 6, 240);

// All 4 competitor baselines
for (const ck of Object.values(CompetitorKind)) {
  const rec = engine.competitorRoundtrip(bars, ck, 64);
  assert.equal(rec.length, bars.length);
}

// All 5 charting library exporters
for (const fmt of ['lightweight-charts', 'echarts', 'plotly', 'uplot', 'highcharts']) {
  const out = exportChartData(bars.slice(0, 60), fmt, 1700000000, 60);
  assert.ok(out);
}

// HAR-RV + CTW v2 forecast with VaR/CVaR
const fc = engine.forecastMcV2(bars, 16, 256, 60.0, 42n);
assert.ok(fc.p05[0] <= fc.median[0] && fc.median[0] <= fc.p95[0]);
assert.ok(fc.cvar95Pct >= fc.var95Pct);

// 3D Ledoit-Wolf covariance
const panel = new Float64Array(3 * 200 * 6);
panel.set(engine.generateRegime(200, 0, 100, 1n), 0);
panel.set(engine.generateRegime(200, 0, 200, 2n), 200 * 6);
panel.set(engine.generateRegime(200, 0, 300, 3n), 400 * 6);
const cov = engine.panel3dCov(panel, 3, 200);
assert.equal(cov.corr.length, 9);
assert.ok(Math.abs(cov.corr[0] - 1.0) < 1e-12);

console.log(`TS/WASM v1.1.0 tests OK | 12 charts · 5 adapters · 4 competitors · Monoid · 3D Cov · HAR-RV VaR95=${(fc.var95Pct * 100).toFixed(2)}% CVaR95=${(fc.cvar95Pct * 100).toFixed(2)}%`);
