---
name: candela
description: |
  Use Candela (TCS-1 v1.1.0), a zero-weight, arbitrage-free 64-bit financial chart tokenization standard (KToken64: u64).
  Trigger when encoding/decoding OHLCV+ candles, converting among 12 chart types (OHLCV, Heikin-Ashi, Renko, Range, Kagi, Point & Figure, Volume, Dollar, Tick, 3-Line Break, Imbalance, Footprint Delta), aggregating multi-timeframe bars via the exact log-space monoid, exporting JSON for TradingView Lightweight Charts/ECharts/Plotly/uPlot/Highcharts, running HAR-RV+CTW probabilistic forecasts or matrix backtests, inspecting .kbin streams, or configuring the TCS-1 MCP server across Claude, Gemini, OpenAI Codex, Cursor, and other AI agents.
license: Apache-2.0
metadata:
  version: "1.1.0"
  protocol: "TCS-1"
  homepage: "https://github.com/johnnyduo/candela"
---

# Candela (TCS-1 v1.1.0)

Candela (TCS-1) is a discrete financial chart tokenization standard sitting one layer below forecasting models. It encodes each bar into a Gray-coded 64-bit unsigned integer (`KToken64: u64`) with zero neural weights (`0 B`) and guaranteed no-arbitrage geometry (`0 < L <= min(O, C) <= max(O, C) <= H`) at every prefix tier (`T0` 12b anchored prefix, `T0+T1` 32b anchored prefix, `T0+T1+T2` 64b full stream). An optional IEEE-754 XOR residual sidecar restores exact `f64` values (`0.0000 bps`) for archival replay.

## When to use this skill

- Compressing or streaming OHLCV+ histories (`1D–4D` tensors) into compact `.kbin` files (`8.03 B/bar` with checkpoints) or hex streams in `O(1)` RAM.
- Preventing wick/body inversions (`high < low`) and `±5σ` tail clipping in backtests, volatility estimation, or ML feature pipelines.
- Converting raw bars into 12 chart types or exporting directly to open-source charting libraries.
- Running exact associative multi-timeframe rollups (`1m` to `5m`/`15m`/`1h`) without floating-point drift.
- Wiring the zero-dependency TCS-1 MCP server (`mcp/server.mjs`) into Claude Desktop, Claude Code, Gemini CLI, OpenAI Codex, Cursor, or Antigravity.

## Quick start

### 1. Build binaries and WASM (zero external Rust dependencies)

```sh
cargo test --workspace && cargo build --release --workspace
cargo build --release --target wasm32-unknown-unknown -p tokcandle-wasm
```

### 2. Streaming CLI (`tokcandle`)

Available subcommands: `version`, `encode`, `decode`, `stream-encode`, `stream-decode`, `convert`, `aggregate`, `export`, `forecast`, `backtest`, `bench`, `eval-csv`, `eval-panel3d`.

```sh
# O(1)-RAM pipe: CSV -> KToken64 hex stream -> arbitrage-free OHLCV
./target/release/tokcandle stream-encode < bars.csv | ./target/release/tokcandle stream-decode --tier 2

# Batch encode/decode .kbin binary format
./target/release/tokcandle encode bars.csv bars.kbin
./target/release/tokcandle decode bars.kbin out.csv --tier 2

# Export directly to open-source charting libraries
./target/release/tokcandle export bars.csv --format echarts   # lightweight|echarts|plotly|uplot|highcharts

# Convert chart type, aggregate exact monoid rollup, forecast, or backtest
./target/release/tokcandle convert bars.csv out.csv --chart renko
./target/release/tokcandle aggregate bars.csv out.csv --factor 5
./target/release/tokcandle forecast --bars 2048 --horizon 12 --paths 256
./target/release/tokcandle backtest --bars 50000 --strats 1000
```

### 3. Polyglot usage

**Python (`ctypes` + bit-exact pure-Python fallback):**

```python
from tokcandle import ChartType, Tier, encode, decode, aggregate_monoid, export_chart_data, forecast_mc_v2

tokens, anchor = encode(bars)
reconstructed = decode(tokens, anchor, tier=Tier.T2)
htf_bars = aggregate_monoid(bars, factor=5)
echarts_rows = export_chart_data(reconstructed, "echarts")   # [t, O, C, L, H, V]
fc = forecast_mc_v2(bars, horizon=12, num_paths=256)
```

**TypeScript / JavaScript (174 KiB WebAssembly):**

```js
import { Tier, ChartType, exportChartData, loadTcsWasm } from './bindings/ts/src/index.mjs';

const engine = await loadTcsWasm();
const { tokens, anchor } = engine.encode(ohlcv, 0.01, 60.0);
const decoded = engine.decode(tokens, anchor, Tier.T2, 60.0);
const renko = engine.convertChart(ohlcv, ChartType.Renko);
const tvSeries = exportChartData(decoded, 'lightweight-charts');
```

Additional bindings live under `bindings/` for **C11**, **C++20**, **Go (`cgo`)**, **Rust** (`crates/tokcandle-core`), and **Julia**.

## MCP server setup (Claude, Gemini, OpenAI Codex, Cursor, Antigravity)

`mcp/server.mjs` is a zero-dependency JSON-RPC 2.0 server over `stdio` backed by `tokcandle.wasm`. Verify it with `node mcp/test_mcp.mjs`.

```json
{
  "mcpServers": {
    "candela": {
      "command": "node",
      "args": ["/absolute/path/to/candela/mcp/server.mjs"]
    }
  }
}
```

It exposes 8 tools (`tcs_encode_candles`, `tcs_decode_tokens`, `tcs_convert_chart`, `tcs_aggregate_timeframe`, `tcs_forecast_probabilistic`, `tcs_backtest_matrix`, `tcs_inspect_token`, `tcs_benchmark_competitors`), 2 resources (`tcs://spec/tcs1`, `tcs://benchmarks/results`), and 2 prompts (`analyze-market-tokens`, `design-quant-backtest`).

## Reference details

Read `references/api-and-wire.md` for:
- Complete `KToken64` MSB-to-LSB bit-plane layout (`T0 | T1 | T2`) and companding constants.
- Little-endian `.kbin` 56-byte wire header and payload layout.
- Chart type IDs (`0..=11`) and exact charting library exporter schemas.
- Detailed MCP tool inputs, resource URIs, and streaming wire format.
- Full formal RFC specification: `docs/SPEC-TCS1.md` (in the repository).

## Invariants to preserve

- Never clamp price channels linearly at `±5σ` when implementing TCS-1; use signed/unsigned `asinh` companding (`ALPHA_PRICE = 1.5`, `MAX_SIGMA_PRICE = 60.0`).
- Always update causal EWMA state (`lambda = 0.94`) from the **reconstructed `T2` bar**, not raw inputs, so encoder and decoder stay zero-drift.
- Use `roundTiesToAway` (matching Rust `f64::round()`) in any independent implementation so midpoint quantization ties match bit-for-bit.
- Use checked arithmetic and validate finite positive anchor values when reading `.kbin` headers.
- Run `cargo test --workspace` and `node mcp/test_mcp.mjs` after any core or binding edit.
