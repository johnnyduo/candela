<div align="center">

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/assets/hero-dark.png" />
  <source media="(prefers-color-scheme: light)" srcset="docs/assets/hero-light.png" />
  <img src="docs/assets/hero-light.png" alt="Candela (TCS-1 v1.1.0): Arbitrage-Free Financial Chart Tokenization Standard" width="100%" />
</picture>

<br />

# Candela · TCS-1 `v1.1.0`

**Weightless, arbitrage-free 64-bit tokenization for 1D–4D financial charts, vectorized backtesting, and AI agent tooling.**

<sub>Protocol &amp; wire identifier: <strong>TCS-1 v1.1.0</strong> · Reference implementation: <strong>Candela</strong></sub>

<p>
  <a href="https://johnnyduo.github.io/candela/"><img alt="Live Demo: Candela Studio" src="https://img.shields.io/badge/demo-Web%20Studio-C83E2B.svg" /></a>
  <a href="LICENSE"><img alt="License: Apache-2.0" src="https://img.shields.io/badge/license-Apache--2.0-111214.svg" /></a>
  <img alt="Neural Weights: 0 Bytes" src="https://img.shields.io/badge/weights-0%20B-C83E2B.svg" />
  <img alt="Arbitrage Violations: 0.00%" src="https://img.shields.io/badge/arb.%20violations-0.00%25-111214.svg" />
  <img alt="Rust Zero Deps" src="https://img.shields.io/badge/rust%20deps-0-5A5E66.svg" />
  <img alt="WASM Binary" src="https://img.shields.io/badge/wasm-167.0%20KB-111214.svg" />
  <img alt="Chart Types" src="https://img.shields.io/badge/charts-12%20types-5A5E66.svg" />
  <img alt="Agent Skill &amp; MCP" src="https://img.shields.io/badge/agent%20skill%20%2B%20MCP-8%20tools-C83E2B.svg" />
</p>

**Languages:** **English** · [中文](docs/README.zh-CN.md) · [日本語](docs/README.ja.md) · [Español](docs/README.es.md) · [ภาษาไทย](docs/README.th.md)

[Live Demo](https://johnnyduo.github.io/candela/) · [AI Agent Skill &amp; MCP](#install-as-an-ai-agent-skill) · [Quick Start](#quick-start) · [Binance Results](#real-binance-exchange--live-websocket-benchmark) · [12 Charts](#12-chart-types-on-real-binance-btcusdt-1m) · [Synthetic Benchmarks](#controlled-synthetic-shock-regimes--throughput) · [Math Core](#mathematical-core) · [Spec](docs/SPEC-TCS1.md)

</div>

---

## Install as an AI Agent Skill

Install `candela` in one command across **Claude Code**, **Gemini CLI**, **OpenAI Codex**, **Cursor**, **Windsurf**, **GitHub Copilot**, **Cline**, **Goose**, **OpenCode**, and **Antigravity**:

```sh
npx skills add johnnyduo/candela
```

To target a specific skill name or inspect available skills first:

```sh
npx skills add johnnyduo/candela --list
npx skills add johnnyduo/candela --skill candela
```

See the skill source at [skills/candela/SKILL.md](skills/candela/SKILL.md) and wire reference at [skills/candela/references/api-and-wire.md](skills/candela/references/api-and-wire.md).

For direct runtime tool execution (zero-dependency JSON-RPC 2.0 over `stdio`, backed by `tokcandle.wasm`), register the bundled MCP server:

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

The MCP server provides 8 tools (`tcs_encode_candles`, `tcs_decode_tokens`, `tcs_convert_chart`, `tcs_aggregate_timeframe`, `tcs_forecast_probabilistic`, `tcs_backtest_matrix`, `tcs_inspect_token`, `tcs_benchmark_competitors`), 2 resources (`tcs://spec/tcs1`, `tcs://benchmarks/results`), and 2 prompt templates. Copy-ready template: [mcp/mcp-config.example.json](mcp/mcp-config.example.json).

---

## Why Candela (TCS-1)?

Learned vector-quantized tokenizers and general time-series foundation models treat OHLCV bars as unconstrained numbers. When rounding error flips a wick inside a body (`high < max(open, close)` or `low > min(open, close)`), backtests trigger phantom fills, range-volatility estimators break, and flash-crash tails vanish behind hard `±5σ` clipping. Worse, changing a neural checkpoint invalidates every archived token ID.

**Candela (TCS-1)** fixes this at the representation layer with zero neural weights (`0 B`). Every financial bar across 12 chart constructions and 1D–4D tensors maps deterministically onto a single Gray-coded 64-bit integer (`KToken64: u64`):

- **Arbitrage-free (`0.00%`)** at every bit prefix (`T0` 12b, `T0+T1` 32b, `T0+T1+T2` 64b) and every chart type.
- **Smooth heavy-tail retention (`±60σ`)** via inverse hyperbolic sine (`asinh`) companding, avoiding clipping on flash crashes or earnings gaps.
- **Exact multi-timeframe monoid** (Theorem 6): composing 1m tokens reproduces official exchange 5m/15m klines to `0.000000 bps` raw (`0.0209–0.0210 bps` after `T2` quantization).
- **Cross-language reproducibility** across Rust, C11, C++20, Go, Python, TypeScript/JS (WASM), and Julia, plus an optional IEEE-754 XOR sidecar for `0.0000 bps` archival replay.
- **Built-in tooling:** 5 open-source charting library adapters, a zero-weight HAR-RV + Context-Tree Weighting (CTW) forecaster, a multi-threaded matrix backtester, an interactive 1D–4D Web Studio with opt-in Binance Live WSS, an `npx` Agent Skill, and a zero-dependency MCP JSON-RPC 2.0 server.

> **Scope note (vs. Google TimesFM, Moirai, Chronos, FinCast):** Candela (**TCS-1**) is a weightless discrete tokenization standard. TimesFM and Moirai are 14M–500M-parameter continuous-patch Transformers trained to forecast future values; we do not evaluate their checkpoints or claim to beat trained neural models at price forecasting. All competing rows below test closed-form discretization proxies on representation fidelity, tail retention, arbitrage safety, and backtest invariance, one layer below any forecaster.

---

## At-a-Glance Verified Results

| Benchmark | Key Measured Metric | Comparison (Closed-Form Proxies) |
| :--- | :--- | :--- |
| **Real Binance `BTCUSDT 1m`** (4,995 bars + OFI) | **`0.020 bps` RMSE · `50.64 dB` SQNR · `0.00%` arb** | vs. Linear-64b `0.754 bps` (`14.52 dB`) · BSQ Proxy `7.08 bps` (`59.86%` arb) |
| **Real Binance `BTCUSDT 1d`** (1,000 bars, 2024–2026) | **`0.716 bps` RMSE · `3.77 bps` max · `ρ = 0.9998`** | vs. BSQ Proxy `313.56 bps` (`49.70%` arb) · FSQ Proxy `32,899.2 bps` (`63.20%` arb) |
| **Official Binance `5m`/`15m` Rollup** (Theorem 6) | **`0.000000 bps` raw · `0.0209 / 0.0210 bps` `T2`** | Exact bar-for-bar agreement across 999 `5m` and 333 `15m` klines |
| **Live 4-Symbol Binance WSS** (`BTC/ETH/SOL/BNB`) | **`p50 = 42.63 µs` · `0.0715 bps` · `0` arb viol.** | Bit-exact `tokcandle.wasm` ↔ native Rust streaming CLI parity |
| **3D Correlation Panel** (`BTC/ETH/SOL/BNB`, 2k bars) | **`0.000214` Frobenius err.** (δ_LW = `0.0184`) | **174×** tighter than Linear-64b (`0.0373`) · **5,584×** vs. BSQ Proxy (`1.1949`) |
| **Parallel Matrix Backtest** (`50k × 1k` = 50M cells) | **`61.3 ms` (815.9M strat-bars/s, 4 threads)** | **`3.63×`** vs. 1-thread `222.7 ms` · Sharpe MAE **`0.00096`** vs. BSQ Proxy **`0.2383`** (**248×** tighter) |

---

## Architecture & Empirical Visuals

<p align="center">
  <img src="docs/assets/bit-layout.svg" alt="KToken64 Hierarchical Bit-Plane Layout" width="96%" />
</p>

<p align="center">
  <img src="docs/assets/binance-empirical.svg" alt="Real Binance BTCUSDT 1d Apples-to-Apples Benchmark" width="96%" />
</p>

<details>
<summary><strong>View additional benchmark figures (Synthetic Flash Crash &amp; Rust Throughput Scaling)</strong></summary>
<br />
<p align="center">
  <img src="docs/assets/competitor-comparison.svg" alt="Closed-Form Proxy Comparison on Crypto Flash Crash" width="92%" />
  <br /><br />
  <img src="docs/assets/throughput-scaling.svg" alt="Single-Thread Rust Throughput Scaling" width="92%" />
  <br /><br />
  <img src="docs/assets/rate-distortion.svg" alt="Rate-Distortion Curve on Heston-Merton Equities" width="92%" />
</p>
</details>

---

## Real Binance Exchange & Live WebSocket Benchmark

Apples-to-apples evaluation against SHA-256-locked public spot klines from `data-api.binance.vision` ([manifest.json](benchmarks/data/binance/manifest.json)). Every row preserves exchange quote volume and real taker-buy order-flow imbalance (`ofi = clamp(2 * taker_buy_vol / total_vol - 1, -1, 1)`). Backtest metrics evaluate 500 strategies at `2 bps` cost.

### 1. Multi-Year Daily (`BTCUSDT 1d`, 1,000 real bars, Apr 2024 – Dec 2026)

| Method (Closed-Form Proxies vs. TCS-1) | Bits | RMSE (bps) | Max (bps) | SQNR (dB) | RS Vol Err. | Arb. Viol. | Sharpe MAE | Rank ρ |
| :--- | :---: | :---: | :---: | :---: | :---: | :---: | :---: | :---: |
| FSQ `[8,5,5,5]` Proxy | 10 | 32,899.17 | 387,482.34 | -39.79 | 495.88% | 63.20% | 1.11699 | -0.7353 |
| BSQ-20b Proxy (Kronos-style) | 20 | 313.56 | 3,703.99 | 1.40 | 45.98% | 49.70% | 0.26615 | 0.5549 |
| BSQ-20b Proxy + Post-hoc Repair | 20 | 279.88 | 2,526.04 | 1.40 | 58.91% | 0.00% | 0.26615 | 0.5549 |
| Mean-Scaled Bin Proxy (4096) | 48 | 21.62 | 52.03 | 18.39 | 1.30% | 0.00% | 0.04019 | 0.9879 |
| 5D Log-Ratio Proxy (8b/ch) | 40 | 5.21 | 119.80 | 30.22 | 0.053% | 0.00% | 0.01293 | 0.9970 |
| RevIN-8b Patch Proxy | 32 | 3.00 | 12.59 | 35.74 | 0.082% | 1.50% | 0.01012 | 0.9988 |
| Linear Canon. `±5σ` (ablation) | 64 | 2.89 | 119.80 | 36.03 | 0.071% | 0.00% | 0.00292 | 0.9997 |
| TCS-1 `T0` (coarse) | 12 | 360.40 | 1,198.93 | -0.26 | 32.74% | 0.00% | 0.64910 | -0.5253 |
| **TCS-1 `T0+T1` (causal)** | **32** | **15.66** | **59.24** | **26.54** | **0.386%** | **0.00%** | **0.02191** | **0.9961** |
| **TCS-1 `T0+T1+T2` (`asinh` ±60σ)** | **64** | **0.716** | **3.77** | **50.57** | **0.002%** | **0.00%** | **0.00271** | **0.9998** |

### 2. High-Frequency Intraday (`BTCUSDT 1m`, 4,995 real bars + live taker-buy OFI)

| Method (Closed-Form Proxies vs. TCS-1) | Bits | RMSE (bps) | Max (bps) | SQNR (dB) | RS Vol Err. | Arb. Viol. | Sharpe MAE | Rank ρ |
| :--- | :---: | :---: | :---: | :---: | :---: | :---: | :---: | :---: |
| FSQ `[8,5,5,5]` Proxy | 10 | 46.24 | 494.75 | -15.83 | 387.73% | 57.04% | 0.64074 | 0.1665 |
| BSQ-20b Proxy (Kronos-style) | 20 | 7.08 | 72.52 | 2.01 | 53.64% | 59.86% | 0.28126 | 0.4514 |
| BSQ-20b Proxy + Post-hoc Repair | 20 | 6.25 | 61.23 | 2.01 | 64.01% | 0.00% | 0.28126 | 0.4514 |
| Mean-Scaled Bin Proxy (4096) | 48 | 17.15 | 37.04 | -6.43 | 125.82% | 0.00% | 0.57153 | 0.2010 |
| 5D Log-Ratio Proxy (8b/ch) | 40 | 0.766 | 54.54 | 14.38 | 2.861% | 0.00% | 0.01443 | 0.9953 |
| RevIN-8b Patch Proxy | 32 | 0.079 | 0.65 | 35.38 | 0.257% | 35.08% | 0.00600 | 0.9982 |
| Linear Canon. `±5σ` (ablation) | 64 | 0.754 | 54.53 | 14.52 | 2.872% | 0.00% | 0.01307 | 0.9952 |
| **TCS-1 `T0+T1` (causal)** | **32** | **0.474** | **7.90** | **25.20** | **1.449%** | **0.00%** | **0.01300** | **0.9953** |
| **TCS-1 `T0+T1+T2` (`asinh` ±60σ)** | **64** | **0.020** | **0.30** | **50.64** | **0.007%** | **0.00%** | **0.00244** | **0.9995** |
| **TCS-1 Lossless XOR Sidecar** | **576** | **0.000** | **0.00** | **120.00** | **0.000%** | **0.00%** | **0.00000** | **1.0000** |

> **Controlled ablation insight:** Swapping `asinh` companding for linear `±5σ` clipping at the exact same 64-bit budget degrades real `BTCUSDT 1m` RMSE **38.1×** (`0.020 → 0.754 bps`), max tail error **182.5×** (`0.30 → 54.53 bps`), and SQNR by **36.1 dB** (on `ETHUSDT 1m`, max tail jumps from `0.24 bps` to `100.52 bps`, **427×**). Post-hoc OHLC repair clears the BSQ proxy's violation count but worsens Rogers–Satchell volatility error (`53.64% → 64.01%`) without improving SQNR or Sharpe rank correlation.

### 3. Live 4-Symbol WSS, Official Exchange Rollup & Real HAR-RV+CTW Forecasts

| Real-Market Proof | Measured Result |
| :--- | :--- |
| Live WSS 4-symbol stream (`btcusdt`, `ethusdt`, `solusdt`, `bnbusdt`, 12s) | **20 frames · `0` arb viol. (`0.00%`) · `0.0715 bps` mean RMSE** |
| Live WSS `tokcandle.wasm` encode+decode latency | **`p50 = 42.63 µs` · `p95 = 87.42 µs` · `p99 = 680.92 µs`** |
| Live WSS ↔ native Rust CLI streaming token parity | **Exact (`true`)** |
| Official Binance `5m` (999 bars) / `15m` (333 bars) rollup | Raw monoid: **`0.000000 bps`** · `T2`: **`0.0209 / 0.0210 bps`** (`0.00%` arb) |
| 4-Asset 3D correlation Frobenius err. (`BTC/ETH/SOL/BNB`, 2k bars) | `T2`: **`0.000214`** · Linear-64b: `0.0373` · BSQ Proxy: `1.1949` |
| HAR-RV + CTW `BTCUSDT 1h` (31 win., H = 12, 256 paths) | **R² = `0.4205`** · Vol MAE `20.04 bps` · 90% PI `87.1%` · `0.326 ms/win` |
| HAR-RV + CTW `BTCUSDT 1m` / `1d` (31 win., H = 12) | `1m`: R² = `0.2199` (90% PI `87.1%`) · `1d`: R² = `0.1785` (90% PI `83.9%`) |

---

## 12 Chart Types on Real Binance `BTCUSDT 1m`

| Chart Type | Out Bars | TCS-1 `T2` RMSE (SQNR) | TCS-1 Arb | BSQ Proxy (Arb) | 5D LR Proxy | RevIN Proxy (Arb) |
| :--- | :---: | :---: | :---: | :---: | :---: | :---: |
| OHLCV | 4,995 | **0.020 bps** (50.6 dB) | **0.0%** | 7.08 (59.9%) | 0.77 | 0.079 (35.1%) |
| Heikin-Ashi | 4,995 | **0.026 bps** (42.6 dB) | **0.0%** | 6.99 (49.0%) | 0.59 | 0.074 (28.4%) |
| Renko | 3,191 | **0.015 bps** (49.0 dB) | **0.0%** | 8.43 (72.1%) | 0.10 | 0.089 (80.5%) |
| Range Bars | 2,474 | **0.027 bps** (50.5 dB) | **0.0%** | 9.97 (57.6%) | 0.56 | 0.114 (22.8%) |
| Kagi | 8 | **0.353 bps** (52.7 dB) | **0.0%** | 41.07 (100.0%) | 1.70 | 1.137 (100.0%) |
| Point & Figure | 259 | **0.082 bps** (52.4 dB) | **0.0%** | 27.19 (73.0%) | 1.00 | 0.323 (78.8%) |
| Volume Bars | 905 | **0.045 bps** (50.4 dB) | **0.0%** | 16.44 (52.6%) | 0.33 | 0.178 (11.9%) |
| Dollar Bars | 903 | **0.044 bps** (50.9 dB) | **0.0%** | 16.42 (53.9%) | 0.34 | 0.178 (11.1%) |
| Tick Bars | 999 | **0.039 bps** (51.7 dB) | **0.0%** | 15.94 (57.3%) | 0.32 | 0.179 (15.3%) |
| 3-Line Break | 1,216 | **0.037 bps** (49.5 dB) | **0.0%** | 13.52 (73.4%) | 1.27 | 0.144 (74.7%) |
| Imbalance Bars | 4 | **0.265 bps** (58.1 dB) | **0.0%** | 36.22 (25.0%) | 1.67 | 0.943 (0.0%) |
| Footprint Delta | 4,995 | **0.020 bps** (50.6 dB) | **0.0%** | 7.08 (59.9%) | 0.77 | 0.079 (35.1%) |

**Open-source charting library exporters (built-in JSON adapters):** TradingView Lightweight Charts · Apache ECharts (`[t, O, C, L, H, V]`) · Plotly.js · uPlot · Highcharts Stock.

---

## Controlled Synthetic Shock Regimes & Throughput

Measured via `python3 benchmarks/run_benchmarks.py` ([results.json](benchmarks/results.json), Apple Silicon `arm64`, `rustc 1.86.0`, `node v26.15.1`, `python 3.15.3`).

| Regime (N = 10,000) | TCS-1 `T2` (64b) | TCS-1 `T0+T1` (32b) | BSQ-20b Proxy | FSQ Proxy (10b) | Bin Proxy (48b) |
| :--- | :---: | :---: | :---: | :---: | :---: |
| **Crypto Flash Crash** (`-35%/+28%/+45%`) | **0.464 bps** (`0.00%`) | 7.54 bps (`0.00%`) | 173.96 bps (`52.11%`) | 6,424.77 bps (`53.41%`) | 21.13 bps (`0.00%`) |
| **Heston–Merton Equities** | **0.299 bps** (`0.00%`) | 4.74 bps (`0.00%`) | 119.96 bps (`60.66%`) | 903.39 bps (`59.67%`) | 21.12 bps (`0.00%`) |
| **Gap-Heavy Earnings** | **0.625 bps** (`0.00%`) | 10.05 bps (`0.00%`) | 222.16 bps (`62.50%`) | 7,540.67 bps (`73.68%`) | 21.33 bps (`0.00%`) |

- **Native Rust throughput (`100k` / `1M` bars):** `4.01M / 6.45M` (`100k`) and `3.92M / 6.25M` enc/dec bars/s (`1M`) · **`7,843.1 KB` (`8.03 MB` decimal) `.kbin`** (`8.47×` smaller than CSV).
- **Node.js WASM (100k bars):** `1.65M enc/s` · `2.92M dec/s` · **`170,960 B` (`167.0 KB`) `.wasm`**.
- **Python `ctypes` (100k bars):** `0.87M enc/s` · `2.19M dec/s` (plus pure-Python bit-exact fallback).
- **4-Thread matrix backtester (`50k × 1k` = 50M strat-bars):** `61.3 ms` (`815.9M strat-bars/s`, **`3.63×`** vs. single-threaded `222.7 ms`), bit-identical Sharpe values.
- **HAR-RV + CTW synthetic latency (`256 paths, H = 12`):** `0.459 ms/window` (`RankIC = 0.036`, dir. acc. `61.3%`, 80%/90% PI `83.9% / 87.1%`, mean R² = `0.196`).

---

## Mathematical Core

Every equation below executes identically inside `crates/tokcandle-core/src/` with zero neural weights and zero post-hoc clamping.

### 1. Arbitrage-Free Global Homeomorphism & Scale Invariance (Theorem 1, [`canonical.rs`](crates/tokcandle-core/src/canonical.rs))

```math
\Phi_{\mathrm{canon}}(x_t) = \left( \underbrace{\ln\frac{O_t}{C_{t-1}}}_{g_t},\; \underbrace{\ln\frac{C_t}{O_t}}_{b_t},\; \underbrace{\ln\frac{H_t}{\max(O_t,C_t)}}_{u_t \ge 0},\; \underbrace{\ln\frac{\min(O_t,C_t)}{L_t}}_{d_t \ge 0},\; \underbrace{\ln\frac{V_t+\epsilon}{\tilde{V}_{t-1}+\epsilon}}_{\Delta v_t},\; \underbrace{\psi_t}_{[0,1]},\; \underbrace{\ln\frac{\Delta\tau_t}{\Delta\tau_{\mathrm{ref}}}}_{\Delta\tau_{\log,t}},\; \underbrace{\iota_t}_{[-1,1]} \right)
```

```math
\Phi_{\mathrm{canon}}^{-1}:\quad O_t = C_{t-1}e^{g_t},\quad C_t = O_t e^{b_t},\quad H_t = \max(O_t,C_t)e^{u_t},\quad L_t = \min(O_t,C_t)e^{-d_t}
```

Because `u_t, d_t >= 0` and `exp(·) > 0`, this defines a global homeomorphism (piecewise-smooth diffeomorphism away from the doji hyperplane `b_t = 0`) where every token in `[0, 2^64 - 1]` satisfies `0 < L_t <= min(O_t, C_t) <= max(O_t, C_t) <= H_t` and `Φ_canon(κ x_t) = Φ_canon(x_t)` for all `κ > 0`. This eliminates phantom backtest fills (`0.00%` arbitrage violations vs. `49.7%–63.2%` for BSQ/FSQ proxies on real Binance BTC).

### 2. Closed-Form Range Volatility Identities (Proposition 1, [`volatility.rs`](crates/tokcandle-core/src/volatility.rs))

Setting total log-range `r_t = |b_t| + u_t + d_t`:

```math
\hat{\sigma}_{\mathrm{P},t}^2 = \frac{r_t^2}{4\ln 2}, \qquad \hat{\sigma}_{\mathrm{GK},t}^2 = \frac{1}{2}r_t^2 - (2\ln 2 - 1)b_t^2, \qquad \hat{\sigma}_{\mathrm{RS},t}^2 = u_t(u_t + |b_t|) + d_t(d_t + |b_t|) \ge 0
```

```math
\hat{\sigma}_{\mathrm{YZ}}^2 = \hat{\sigma}_{o}^2 + k\,\hat{\sigma}_{c}^2 + (1-k)\,\bar{\sigma}_{\mathrm{RS}}^2, \qquad k = \frac{0.34}{1.34 + \frac{N+1}{N-1}}
```

Drift-independent Rogers–Satchell variance stays non-negative directly inside token space, giving `0.002%–0.007%` error on real Binance `BTCUSDT` `1d`/`1m` bars.

### 3. Heavy-Tail asinh Companding & Global MVT Tail Bound (Theorem 2, [`compand.rs`](crates/tokcandle-core/src/compand.rs))

```math
c_{\alpha,M}(y) = \frac{\mathrm{asinh}(\alpha y)}{\mathrm{asinh}(\alpha M)} \in [-1,1], \qquad c_{\alpha,M}^{-1}(z) = \frac{1}{\alpha}\sinh\left(z\,\mathrm{asinh}(\alpha M)\right) \qquad (\alpha=1.5,\; M=60)
```

```math
|\hat{y} - y| \le \Delta z\,\mathrm{asinh}(\alpha M)\,\sqrt{y_{\max}^2 + \alpha^{-2}}, \qquad y_{\max} = \max(|y|,|\hat{y}|)
```

with exact half-step `Δz = (2^B - 2)^(-1)` (signed) or `Δz = (2(2^B - 1))^(-1)` (unsigned). Unlike hard `±5σ` clipping (which saturates past the boundary), the derivative grows linearly with `|y|`, locking relative error roughly constant up to `±60σ`. At `B = 12` (`b`), the full step is `asinh(90) / 4094 ≈ 0.127%` (half-step `<= 0.063%`). On real Binance data, this cuts max tail error `182.5×` on `BTCUSDT 1m` (`54.53 → 0.30 bps`) and `427×` on `ETHUSDT 1m` (`100.52 → 0.24 bps`) compared to linear `±5σ` at the same 64-bit budget.

### 4. Nested Gray-Code Prefix & Closed-Loop Zero-Drift Recursion (Theorems 3 & 5, [`lattice.rs`](crates/tokcandle-core/src/lattice.rs), [`stream.rs`](crates/tokcandle-core/src/stream.rs))

```math
G(q) = q \oplus (q \gg 1), \qquad b_{n-1} = g_{n-1}, \quad b_i = b_{i+1} \oplus g_i \;\;\Longrightarrow\;\; I_c(T_2) \subseteq I_c(T_1) \subseteq I_c(T_0)
```

(strict inclusion on `b, g, u, d, Δv` and on `ψ` across `T0 → T1 → T2`; equality where a channel has zero bits in an earlier tier or clamps at `2^B - 2`).

```math
p_t = p_{t-1} + \hat{g}_t + \hat{b}_t, \qquad \hat{\sigma}_t = \mathrm{clip}_{[10^{-5},\,10]}\left(\sqrt{\lambda \hat{\sigma}_{t-1}^2 + (1-\lambda)\max\left(\hat{\sigma}_{\mathrm{RS}}^2(\hat{c}_t) + \hat{g}_t^2 + \frac{1}{2}\hat{b}_t^2,\, 10^{-10}\right)}\right), \qquad \lambda = 0.94
```

Because bit dependencies flow strictly MSB→LSB and both encoder and decoder update `(p_t, σ̂_t, ln Ṽ_t)` solely from the decoded `T2` bar, even truncated previews stay nested and zero-drift. Streaming in `O(1)` RAM stays bit-identical across Rust CLI, WASM, Python, Go, C11, and C++20 at `p50 = 42.63 µs` on live Binance WebSocket frames.

### 5. Exact Log-Space Multi-Timeframe Aggregation Monoid (Theorem 6, [`monoid.rs`](crates/tokcandle-core/src/monoid.rs))

Relative to `ln O_1 = 0`, consecutive canonical bars compose associatively with zero exponentiation:

```math
g = g_1, \qquad b = b_1 + g_2 + b_2, \qquad u = \max\left(\max(h_1, h_2) - \max(b,0),\, 0\right), \qquad d = \max\left(\min(b,0) - \min(l_1, l_2),\, 0\right)
```

```math
\Phi_{\mathrm{canon}}^{-1}(c_1 \oplus c_2) = \mathrm{OHLC}\left(\Phi_{\mathrm{canon}}^{-1}(c_1),\; \Phi_{\mathrm{canon}}^{-1}(c_2)\right)
```

where `h_1 = max(b_1, 0) + u_1`, `o_2 = b_1 + g_2`, `h_2 = max(o_2, o_2 + b_2) + u_2`, and symmetrically for `l_1, l_2`. That reproduces official Binance `5m` (`999` bars) and `15m` (`333` bars) exchange klines at `0.000000 bps` raw (`0.0209 / 0.0210 bps` at `T2`) and supports `O(log N)` segment-tree rollups.

### 6. 3D Ledoit–Wolf SPD Shrinkage & Zero-Weight HAR-RV + CTW Forecasting (Theorem 7, [`tensor.rs`](crates/tokcandle-core/src/tensor.rs), [`forecast.rs`](crates/tokcandle-core/src/forecast.rs))

```math
\hat{\Sigma}^* = \delta\mu I_A + (1-\delta)S = L L^\top \succ 0, \qquad \mu = \frac{\mathrm{tr}(S)}{A}, \qquad \delta = \mathrm{clip}_{[0,1]}\left(\frac{\hat{b}^2}{\hat{d}^2}\right)
```

```math
(X^\top X + \Lambda)\hat{\beta} = X^\top y \quad\text{s.t.}\quad \sum_{j=1}^{3}\max(\hat{\beta}_j,0) \le 0.96, \qquad w_2 = \frac{n_2}{n_2+6}, \quad w_1 = \frac{n_1}{n_1+4}
```

where `Λ = diag(10^-4, 2+10^-4, 2+10^-4, 2+10^-4, 2+10^-4)` regularizes the `5×5` Cholesky HAR-RV+Leverage normal equations over `[1, lv_t^(1), lv_t^(5), lv_t^(22), I(b_t < 0)]`, blended with hierarchical Context-Tree Weighting across 28 directional-range archetypes. On real `BTC/ETH/SOL/BNB`, 3D correlation Frobenius error is `0.000214`, and real `BTCUSDT 1h` forecasting reaches `HAR R² = 0.4205` in `0.326 ms/window`.

| Result | Statement | Reference Module |
| :--- | :--- | :--- |
| **Theorem 1** | Global homeomorphism onto `0 < L <= min(O,C) <= max(O,C) <= H` (piecewise-smooth off `b_t=0`); positive scale invariance | [`canonical.rs`](crates/tokcandle-core/src/canonical.rs) |
| **Prop. 1** | Closed-form Parkinson, Garman–Klass, Rogers–Satchell (`>= 0`), and Yang–Zhang identities | [`volatility.rs`](crates/tokcandle-core/src/volatility.rs) |
| **Theorem 2** | Global MVT tail-error bound under `asinh` companding up to `±60σ` | [`compand.rs`](crates/tokcandle-core/src/compand.rs) |
| **Theorem 3** | Nested MSB-to-LSB Gray-prefix decoding: `I_c(T2) ⊆ I_c(T1) ⊆ I_c(T0)` with exact zero preservation | [`lattice.rs`](crates/tokcandle-core/src/lattice.rs) |
| **Theorem 4** | 12 deterministic chart functors preserving the arbitrage-free cone | [`charts.rs`](crates/tokcandle-core/src/charts.rs) |
| **Theorem 5** | `O(1)`-RAM closed-loop zero-drift streaming | [`stream.rs`](crates/tokcandle-core/src/stream.rs) |
| **Theorem 6** | Associative log-space monoid for exact multi-timeframe rollups and `O(log N)` segment trees | [`monoid.rs`](crates/tokcandle-core/src/monoid.rs) |
| **Theorem 7** | Strict SPD Ledoit–Wolf shrinkage covariance (3D) and monoid-consistent 4D pyramids | [`tensor.rs`](crates/tokcandle-core/src/tensor.rs) |

---

## Quick Start

```sh
# 1. Install the universal AI agent skill (Claude, Gemini, OpenAI Codex, Cursor, etc.)
npx skills add johnnyduo/candela

# 2. Build, test, and compile WASM (zero external Rust dependencies)
cargo test --workspace && cargo build --release --workspace
cargo build --release --target wasm32-unknown-unknown -p tokcandle-wasm

# 3. Open the hosted Web Studio (https://johnnyduo.github.io/candela/) or run locally
node web/server.mjs   # http://127.0.0.1:8787/

# 4. Streaming O(1)-RAM CLI pipeline
./target/release/tokcandle stream-encode < bars.csv | ./target/release/tokcandle stream-decode --tier 2

# 5. Export directly to open-source charting libraries
./target/release/tokcandle export bars.csv --format echarts   # lightweight|echarts|plotly|uplot|highcharts

# 6. Verify the zero-dependency MCP JSON-RPC 2.0 server (8 tools, 2 resources, 2 prompts)
node mcp/test_mcp.mjs   # config template: mcp/mcp-config.example.json

# 7. Reproduce every synthetic and real Binance benchmark
python3 benchmarks/run_benchmarks.py
node benchmarks/binance_empirical.mjs --offline   # or --fetch for a fresh exchange snapshot
node benchmarks/binance_live_wss.mjs --seconds 12
```

### Polyglot Examples

<details>
<summary><strong>Python (<code>ctypes</code> + pure-Python fallback) · TypeScript / WASM</strong></summary>

```python
from tokcandle import ChartType, Tier, encode, decode, aggregate_monoid, export_chart_data, forecast_mc_v2

tokens, anchor = encode(bars)                      # bit-exact across Rust, WASM, Python, Go, C/C++
rec = decode(tokens, anchor, tier=Tier.T2)         # guaranteed 0.00% arbitrage violations
htf = aggregate_monoid(bars, factor=5)             # exact Theorem 6 log-space rollup
echarts_rows = export_chart_data(rec, "echarts")   # [t, O, C, L, H, V]
fc = forecast_mc_v2(bars, horizon=12, num_paths=256)
```

```js
import { Tier, ChartType, exportChartData, loadTcsWasm } from './bindings/ts/src/index.mjs';

const engine = await loadTcsWasm();
const { tokens, anchor } = engine.encode(ohlcv, 0.01, 60.0);
const decoded = engine.decode(tokens, anchor, Tier.T2, 60.0);
const renko = engine.convertChart(ohlcv, ChartType.Renko);
const tvSeries = exportChartData(decoded, 'lightweight-charts');
```

</details>

---

## Repository Layout

```text
crates/
  tokcandle-core/     Zero-dep Rust core (Theorems 1–7, 12 charts, 7 proxies, HAR-RV+CTW, matrix backtest)
  tokcandle-ffi/      C11 ABI shared library (libtokcandle_ffi)
  tokcandle-wasm/     WebAssembly target (167.0 KB tokcandle.wasm)
  tokcandle-cli/      CLI (encode/decode/stream/convert/aggregate/export/forecast/backtest/eval-csv/eval-panel3d)
bindings/             C11, C++20, Go (cgo), Python (ctypes + pure), TypeScript/JS (WASM), Julia
skills/
  candela/            Universal Agent Skill (npx skills add johnnyduo/candela)
mcp/                  Zero-dep MCP JSON-RPC 2.0 server (8 tools, 2 resources, 2 prompts)
web/                  Interactive 1D–4D Web Studio (WebGPU/WASM, 5 locales, opt-in Binance Live WSS)
benchmarks/           Synthetic + real Binance REST/WSS scripts & SHA-256-locked CSV snapshots
docs/                 SPEC-TCS1.md, dual-theme hero PNGs, SVG charts, localized READMEs (zh-CN, ja, es, th)
```

## License

Licensed under the **Apache License 2.0** ([LICENSE](LICENSE), [NOTICE](NOTICE)).
