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
  <a href="https://doi.org/10.5281/zenodo.25840264"><img alt="DOI: 10.5281/zenodo.25840264" src="https://zenodo.org/badge/DOI/10.5281/zenodo.25840264.svg" /></a>
  <a href="LICENSE"><img alt="License: Apache-2.0" src="https://img.shields.io/badge/license-Apache--2.0-111214.svg" /></a>
  <img alt="Neural Weights: 0 Bytes" src="https://img.shields.io/badge/weights-0%20B-C83E2B.svg" />
  <img alt="Arbitrage Violations: 0.00%" src="https://img.shields.io/badge/arb.%20violations-0.00%25-111214.svg" />
  <img alt="Rust Zero Deps" src="https://img.shields.io/badge/rust%20deps-0-5A5E66.svg" />
  <img alt="WASM Binary" src="https://img.shields.io/badge/wasm-174.4%20KiB-111214.svg" />
  <img alt="Chart Types" src="https://img.shields.io/badge/charts-12%20types-5A5E66.svg" />
  <img alt="Agent Skill &amp; MCP" src="https://img.shields.io/badge/agent%20skill%20%2B%20MCP-8%20tools-C83E2B.svg" />
</p>

**Languages:** **English** · [中文](docs/README.zh-CN.md) · [日本語](docs/README.ja.md) · [Español](docs/README.es.md) · [ภาษาไทย](docs/README.th.md)

[Live Demo](https://johnnyduo.github.io/candela/) · [Preprint (DOI)](https://doi.org/10.5281/zenodo.25840264) · [AI Agent Skill &amp; MCP](#install-as-an-ai-agent-skill) · [Quick Start](#quick-start) · [Binance Results](#real-binance-exchange--live-websocket-benchmark) · [12 Charts](#12-chart-types-on-real-binance-btcusdt-1m) · [Synthetic Benchmarks](#controlled-synthetic-shock-regimes--throughput) · [Math Core](#mathematical-core) · [Spec](docs/SPEC-TCS1.md) · [Citation](#citation)

</div>

---

## Install as an AI Agent Skill

Install `candela` in one command across **Claude Code**, **Gemini CLI**, **OpenAI Codex**, **Cursor**, **Windsurf**, **GitHub Copilot**, **Cline**, **Goose**, **OpenCode**, and **Antigravity**:

```sh
npx skills add johnnyduo/candela
```

To inspect available skills or target one explicitly:

```sh
npx skills add johnnyduo/candela --list
npx skills add johnnyduo/candela --skill candela
```

See the skill definition at [skills/candela/SKILL.md](skills/candela/SKILL.md) and the wire reference at [skills/candela/references/api-and-wire.md](skills/candela/references/api-and-wire.md).

For runtime tool execution (zero-dependency JSON-RPC 2.0 over `stdio`, backed by `tokcandle.wasm`), register the bundled MCP server:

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

The MCP server exposes 8 tools (`tcs_encode_candles`, `tcs_decode_tokens`, `tcs_convert_chart`, `tcs_aggregate_timeframe`, `tcs_forecast_probabilistic`, `tcs_backtest_matrix`, `tcs_inspect_token`, `tcs_benchmark_competitors`), 2 resources (`tcs://spec/tcs1`, `tcs://benchmarks/results`), and 2 prompt templates. Copy-ready template: [mcp/mcp-config.example.json](mcp/mcp-config.example.json).

---

## Why Candela (TCS-1)?

Learned vector-quantized tokenizers and general time-series foundation models treat OHLCV bars as unconstrained real vectors. When quantization flips a wick inside a body (`high < max(open, close)` or `low > min(open, close)`), backtests record phantom fills, range-volatility estimators fail, and flash-crash tails get clipped at `±5σ`. Any change to a neural tokenizer's checkpoint also breaks compatibility with previously archived token IDs.

**Candela (TCS-1)** handles discretization at the representation layer with zero neural weights (`0 B`). Every bar across 12 chart types and 1D–4D tensors maps deterministically onto a single Gray-coded 64-bit integer (`KToken64: u64`):

- **Arbitrage-free (`0.00%`)** at every bit prefix (`T0` 12b anchored prefix, `T0+T1` 32b anchored prefix, `T0+T1+T2` 64b full stream) and across all 12 chart constructions.
- **Smooth heavy-tail retention (`±60σ`)** via inverse hyperbolic sine (`asinh`) companding, avoiding hard clipping on flash crashes and earnings gaps.
- **Exact multi-timeframe monoid** (Theorem 6): composing 1m candles reproduces official Binance 5m/15m klines to `0.000000 bps` raw (`0.0209–0.0210 bps` after `T2` quantization).
- **Cross-language bit identity** across Rust, C11, C++20, Go, Python, TypeScript/JS (WASM), and Julia, with an optional IEEE-754 XOR sidecar for `0.0000 bps` archival replay.
- **Bundled tooling:** 5 open-source charting library adapters, a zero-weight HAR-RV + CTW-inspired volatility forecaster, a multi-threaded matrix backtester, an interactive 1D–4D Web Studio with opt-in Binance Live WSS, an `npx` Agent Skill, and a zero-dependency MCP JSON-RPC 2.0 server.

---

## Verified Benchmark Summary

| Benchmark | Measured Result | Comparison (Closed-Form Proxies) |
| :--- | :--- | :--- |
| **Real Binance `BTCUSDT 1m`** (4,995 bars + OFI) | **`0.020 bps` RMSE · `50.64 dB` SQNR · `0.00%` arb** | vs. Linear-64b `0.754 bps` (`14.52 dB`) · BSQ Proxy `6.25 bps` (`65.23%` arb) |
| **Real Binance `BTCUSDT 1d`** (1,000 bars, 2024–2026) | **`0.716 bps` RMSE · `3.77 bps` max · `ρ = 0.9997`** | vs. BSQ Proxy `269.07 bps` (`54.70%` arb) · FSQ Proxy `346.34 bps` (`59.80%` arb) |
| **Official Binance `5m`/`15m` Rollup** (Theorem 6) | **`0.000000 bps` raw · `0.0209 / 0.0210 bps` `T2`** | Exact bar-for-bar match across 999 `5m` and 333 `15m` klines |
| **12s Live Binance WSS Smoke Test** (`BTC/ETH/SOL/BNB`) | **`p50 = 42.63 µs` · `0.0715 bps` · `0` arb viol.** | Bit-exact `tokcandle.wasm` ↔ native Rust streaming CLI parity (20 frames) |
| **3D Correlation Panel** (`BTC/ETH/SOL/BNB`, 2k bars) | **`0.000214` Frobenius err.** (δ_LW = `0.0184`) | **175×** tighter than Linear-64b (`0.0374`) · **5,621×** vs. BSQ Proxy (`1.2030`) |
| **Parallel Matrix Backtest** (`50k × 1k` = 50M cells) | **`64.6 ms` (773.5M strat-bars/s, 4 threads)** | **`3.74×`** vs. 1-thread `241.7 ms` · Sharpe MAE **`0.00096`** vs. BSQ Proxy **`0.3148`** (**327×** tighter) |

---

## Architecture & Empirical Visuals

<p align="center">
  <img src="docs/assets/bit-layout.svg" alt="KToken64 Hierarchical Bit-Plane Layout" width="96%" />
</p>

<p align="center">
  <img src="docs/assets/binance-empirical.svg" alt="Real Binance BTCUSDT 1d Apples-to-Apples Benchmark" width="96%" />
</p>

<details>
<summary><strong>Additional benchmark figures (Synthetic Flash Crash, Rust Throughput Scaling, Prefix Resolution)</strong></summary>
<br />
<p align="center">
  <img src="docs/assets/competitor-comparison.svg" alt="Closed-Form Proxy Comparison on Crypto Flash Crash" width="92%" />
  <br /><br />
  <img src="docs/assets/throughput-scaling.svg" alt="Single-Thread Rust Throughput Scaling" width="92%" />
  <br /><br />
  <img src="docs/assets/rate-distortion.svg" alt="Prefix Resolution vs Distortion on Heston-Merton Equities" width="92%" />
</p>
</details>

---

## Real Binance Exchange & Live WebSocket Benchmark

Apples-to-apples evaluation against SHA-256-locked public spot klines from `data-api.binance.vision` ([manifest.json](benchmarks/data/binance/manifest.json)). Every row preserves exchange quote volume and real taker-buy order-flow imbalance (`ofi = clamp(2 * taker_buy_vol / total_vol - 1, -1, 1)`). Backtest metrics evaluate 500 net-of-cost (`2 bps`) strategies using a uniform `252`-bar annualization scale.

*Note: Competing rows test deterministic closed-form discretization proxies (not pretrained neural checkpoints) to isolate quantization fidelity, tail retention, arbitrage safety, and backtest invariance. `T0` (12b) and `T0+T1` (32b) are anchored single-bar prefixes whose causal state advances via full 64-bit `T2` (`8.03 B/bar` wire rate).*

### 1. Multi-Year Daily (`BTCUSDT 1d`, 1,000 real bars, Apr 2024 – Dec 2026)

| Method (Closed-Form Proxies vs. TCS-1) | Bits | RMSE (bps) | Max (bps) | SQNR (dB) | RS Vol Err. | Arb. Viol. | Sharpe MAE | Rank ρ |
| :--- | :---: | :---: | :---: | :---: | :---: | :---: | :---: | :---: |
| FSQ `[8,5,5,5]` Proxy | 10 | 346.34 | 2,729.17 | -3.39 | 52.75% | 59.80% | 0.64532 | -0.3547 |
| BSQ-20b Proxy (Kronos-style) | 20 | 269.07 | 3,379.34 | 0.26 | 59.69% | 54.70% | 0.30137 | 0.4752 |
| BSQ-20b Proxy + Post-hoc Repair | 20 | 232.82 | 2,640.25 | 0.26 | 79.64% | 0.00% | 0.30137 | 0.4752 |
| Mean-Scaled Bin Proxy (4096) | 48 | 21.64 | 52.03 | 18.39 | 1.25% | 0.00% | 0.04026 | 0.9877 |
| 5D Log-Ratio Proxy (8b/ch) | 40 | 5.21 | 119.80 | 30.22 | 0.053% | 0.00% | 0.01295 | 0.9969 |
| RevIN-8b Patch Proxy | 32 | 3.00 | 12.59 | 35.74 | 0.082% | 1.50% | 0.01015 | 0.9989 |
| Linear Canon. `±5σ` (ablation) | 64 | 2.89 | 119.80 | 36.03 | 0.071% | 0.00% | 0.00295 | 0.9996 |
| TCS-1 `T0` Prefix (anchored) | 12† | 360.40 | 1,198.93 | -0.26 | 32.74% | 0.00% | 0.64867 | -0.5271 |
| **TCS-1 `T0+T1` Prefix (anchored)** | **32†** | **15.66** | **59.24** | **26.54** | **0.386%** | **0.00%** | **0.02196** | **0.9957** |
| **TCS-1 `T0+T1+T2` (`asinh` ±60σ)** | **64** | **0.716** | **3.77** | **50.57** | **0.002%** | **0.00%** | **0.00273** | **0.9997** |

### 2. High-Frequency Intraday (`BTCUSDT 1m`, 4,995 real bars + live taker-buy OFI)

| Method (Closed-Form Proxies vs. TCS-1) | Bits | RMSE (bps) | Max (bps) | SQNR (dB) | RS Vol Err. | Arb. Viol. | Sharpe MAE | Rank ρ |
| :--- | :---: | :---: | :---: | :---: | :---: | :---: | :---: | :---: |
| FSQ `[8,5,5,5]` Proxy | 10 | 7.61 | 88.85 | -2.02 | 49.59% | 62.42% | 0.50304 | 0.2766 |
| BSQ-20b Proxy (Kronos-style) | 20 | 6.25 | 65.25 | 0.92 | 68.63% | 65.23% | 0.30800 | 0.6136 |
| BSQ-20b Proxy + Post-hoc Repair | 20 | 5.65 | 52.75 | 0.92 | 83.74% | 0.00% | 0.30800 | 0.6136 |
| Mean-Scaled Bin Proxy (4096) | 48 | 17.15 | 37.04 | -6.43 | 125.82% | 0.00% | 0.63311 | 0.2012 |
| 5D Log-Ratio Proxy (8b/ch) | 40 | 0.766 | 54.54 | 14.38 | 2.861% | 0.00% | 0.02373 | 0.9958 |
| RevIN-8b Patch Proxy | 32 | 0.079 | 0.65 | 35.38 | 0.257% | 35.08% | 0.00672 | 0.9988 |
| Linear Canon. `±5σ` (ablation) | 64 | 0.754 | 54.54 | 14.52 | 2.872% | 0.00% | 0.02257 | 0.9959 |
| **TCS-1 `T0+T1` Prefix (anchored)** | **32†** | **0.474** | **7.90** | **25.20** | **1.449%** | **0.00%** | **0.01361** | **0.9974** |
| **TCS-1 `T0+T1+T2` (`asinh` ±60σ)** | **64** | **0.020** | **0.30** | **50.64** | **0.007%** | **0.00%** | **0.00254** | **0.9995** |
| **TCS-1 Lossless XOR Sidecar** | **576** | **0.000** | **0.00** | **120.00** | **0.000%** | **0.00%** | **0.00000** | **1.0000** |

> **Controlled ablation:** Swapping `asinh` companding for linear `±5σ` clipping at the identical 64-bit layout degrades real `BTCUSDT 1m` RMSE **38.1×** (`0.020 → 0.754 bps`), max tail error **182.5×** (`0.30 → 54.54 bps`), and SQNR by **36.1 dB** (on `ETHUSDT 1m`, max tail jumps from `0.24 bps` to `100.52 bps`, **427×**). Post-hoc OHLC clamping clears the BSQ proxy's violation count but increases Rogers–Satchell volatility error (`68.63% → 83.74%`) without improving SQNR or Sharpe rank correlation.

### 3. Live 4-Symbol WSS Smoke Test, Exchange Rollup & Real HAR-RV+CTW Forecasts

| Real-Market Validation Metric | Measured Result |
| :--- | :--- |
| 12s live WSS smoke test (`btcusdt`, `ethusdt`, `solusdt`, `bnbusdt`) | **20 frames · `0` arb viol. (`0.00%`) · `0.0715 bps` mean RMSE** |
| Live WSS `tokcandle.wasm` encode+decode latency | **`p50 = 42.63 µs` · `p95 = 87.42 µs` · `p99 = 680.92 µs`** |
| Live WSS ↔ native Rust CLI streaming token parity | **Exact (`true`)** |
| Official Binance `5m` (999 bars) / `15m` (333 bars) rollup | Raw monoid: **`0.000000 bps`** · `T2`: **`0.0209 / 0.0210 bps`** (`0.00%` arb) |
| 4-Asset 3D correlation Frobenius err. (`BTC/ETH/SOL/BNB`, 2k bars) | `T2`: **`0.000214`** · Linear-64b: `0.0374` · BSQ Proxy: `1.2030` |
| HAR-RV + CTW `BTCUSDT 1h` (31 win., H = 12, 256 paths) | **In-sample R² = `0.421`** · Vol MAE `22.54 bps` · 90% PI `90.3%` · `0.311 ms/win` |
| HAR-RV + CTW `BTCUSDT 1m` / `1d` (31 win., H = 12) | `1m`: in-sample R² = `0.220` (90% PI `87.1%`) · `1d`: in-sample R² = `0.179` (90% PI `83.9%`) |

---

## 12 Chart Types on Real Binance `BTCUSDT 1m`

| Chart Type | Out Bars | TCS-1 `T2` RMSE (SQNR) | TCS-1 Arb | BSQ Proxy (Arb) | 5D LR Proxy | RevIN Proxy (Arb) |
| :--- | :---: | :---: | :---: | :---: | :---: | :---: |
| OHLCV | 4,995 | **0.020 bps** (50.6 dB) | **0.0%** | 6.25 (65.2%) | 0.77 | 0.079 (35.1%) |
| Heikin-Ashi | 4,995 | **0.026 bps** (42.6 dB) | **0.0%** | 6.16 (55.5%) | 0.59 | 0.074 (28.4%) |
| Renko | 3,191 | **0.016 bps** (49.0 dB) | **0.0%** | 7.43 (74.4%) | 0.10 | 0.089 (80.5%) |
| Range Bars | 2,474 | **0.027 bps** (50.5 dB) | **0.0%** | 8.87 (62.8%) | 0.56 | 0.114 (22.8%) |
| Kagi | 8 | **0.353 bps** (52.7 dB) | **0.0%** | 40.05 (87.5%) | 1.70 | 1.137 (100.0%) |
| Point & Figure | 259 | **0.082 bps** (52.4 dB) | **0.0%** | 25.03 (75.7%) | 1.00 | 0.323 (78.8%) |
| Volume Bars | 905 | **0.045 bps** (50.4 dB) | **0.0%** | 14.46 (58.9%) | 0.33 | 0.178 (11.9%) |
| Dollar Bars | 903 | **0.044 bps** (50.9 dB) | **0.0%** | 14.49 (60.1%) | 0.34 | 0.178 (11.1%) |
| Tick Bars | 999 | **0.039 bps** (51.7 dB) | **0.0%** | 13.86 (62.4%) | 0.32 | 0.179 (15.3%) |
| 3-Line Break | 1,216 | **0.037 bps** (49.5 dB) | **0.0%** | 11.85 (75.6%) | 1.27 | 0.144 (74.7%) |
| Imbalance Bars | 486 | **0.066 bps** (50.7 dB) | **0.0%** | 20.30 (59.7%) | 0.42 | 0.232 (11.3%) |
| Footprint Delta | 4,995 | **0.020 bps** (50.6 dB) | **0.0%** | 6.25 (65.2%) | 0.77 | 0.079 (35.1%) |

**Open-source charting library exporters (built-in JSON adapters):** TradingView Lightweight Charts · Apache ECharts (`[t, O, C, L, H, V]`) · Plotly.js · uPlot · Highcharts Stock.

---

## Controlled Synthetic Shock Regimes & Throughput

Measured via `python3 benchmarks/run_benchmarks.py` ([results.json](benchmarks/results.json), Apple Silicon `arm64`, `rustc 1.86.0`, `node v26.15.1`, `python 3.15.3`).

| Regime (N = 10,000) | TCS-1 `T2` (64b) | TCS-1 `T0+T1` (32b†) | BSQ-20b Proxy | FSQ Proxy (10b) | Bin Proxy (48b) |
| :--- | :---: | :---: | :---: | :---: | :---: |
| **Crypto Flash Crash** (`-35%/+28%/+45%`) | **0.464 bps** (`0.00%`) | 7.54 bps (`0.00%`) | 151.59 bps (`57.48%`) | 178.98 bps (`59.64%`) | 21.13 bps (`0.00%`) |
| **Heston–Merton Equities** | **0.299 bps** (`0.00%`) | 4.74 bps (`0.00%`) | 104.60 bps (`64.71%`) | 124.47 bps (`63.26%`) | 21.12 bps (`0.00%`) |
| **Gap-Heavy Earnings** | **0.625 bps** (`0.00%`) | 10.05 bps (`0.00%`) | 193.25 bps (`65.38%`) | 227.59 bps (`68.08%`) | 21.33 bps (`0.00%`) |

- **Native Rust throughput (`100k` / `1M` bars):** `3.69M / 4.59M` (`100k`) and `3.54M / 6.02M` enc/dec bars/s (`1M`) · **`7,843.1 KiB` (`8.03 B/bar`) `.kbin`** (`5.98×` smaller than raw `f64` arrays).
- **Node.js WASM (100k bars):** `1.70M enc/s` · `2.92M dec/s` · **`178,566 B` (`174.4 KiB`) `.wasm`**.
- **Python `ctypes` (100k bars):** `1.18M enc/s` · `2.30M dec/s` (plus pure-Python bit-exact fallback).
- **4-Thread matrix backtester (`50k × 1k` = 50M strat-bars):** `64.6 ms` (`773.5M strat-bars/s`, **`3.74×`** vs. single-threaded `241.7 ms`), bit-identical net-of-cost Sharpe values.
- **HAR-RV + CTW synthetic latency (`256 paths, H = 12`):** `0.480 ms/window` (`RankIC = 0.059`, dir. acc. `58.1%`, 80%/90% PI `83.9% / 87.1%`, mean in-sample R² = `0.197`).

---

## Mathematical Core

Every equation below executes inside `crates/tokcandle-core/src/` with zero neural weights and zero post-hoc OHLC repair.

### 1. Arbitrage-Free Global Homeomorphism & Scale Invariance (Theorem 1, [`canonical.rs`](crates/tokcandle-core/src/canonical.rs))

```math
\Phi_{\mathrm{canon}}(x_t) = \left( \underbrace{\ln O_t - \ln C_{t-1}}_{g_t},\; \underbrace{\ln C_t - \ln O_t}_{b_t},\; \underbrace{\ln H_t - \ln\max(O_t,C_t)}_{u_t \ge 0},\; \underbrace{\ln\min(O_t,C_t) - \ln L_t}_{d_t \ge 0},\; \underbrace{\ln(V_t+\epsilon) - \ln(\tilde{V}_{t-1}+\epsilon)}_{\Delta v_t},\; \underbrace{\psi_t}_{[0,1]},\; \underbrace{\ln\Delta\tau_t - \ln\Delta\tau_{\mathrm{ref}}}_{\Delta\tau_{\log,t}},\; \underbrace{\iota_t}_{[-1,1]} \right)
```

```math
\Phi_{\mathrm{canon}}^{-1}:\quad O_t = C_{t-1}e^{g_t},\quad C_t = O_t e^{b_t},\quad H_t = \max(O_t,C_t)e^{u_t},\quad L_t = \min(O_t,C_t)e^{-d_t}
```

Because `u_t, d_t >= 0` and `exp(·) > 0`, this defines a global homeomorphism (piecewise-smooth diffeomorphism away from the doji hyperplane `b_t = 0`) where every token in `[0, 2^64 - 1]` satisfies `0 < L_t <= min(O_t, C_t) <= max(O_t, C_t) <= H_t` and `Φ_canon(κ x_t) = Φ_canon(x_t)` for all `κ > 0`. This eliminates phantom backtest fills (`0.00%` arbitrage violations vs. `54.7%–65.2%` for BSQ/FSQ proxies on real Binance BTC).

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

with exact half-step `Δz = (2^B - 2)^(-1)` (signed, spanning `[-1, 1]` of width `2`) or `Δz = (2(2^B - 1))^(-1)` (unsigned, spanning `[0, 1]`). Unlike hard `±5σ` clipping (which saturates past the boundary), the inverse derivative grows linearly with `|y|`, holding relative error roughly constant up to `±60σ`. At `B = 12` (`b`, `L = 4094`), the full step is `2 * asinh(90) / 4094 ≈ 0.254%` and the half-step bound is `asinh(90) / 4094 ≈ 0.127%`. On real Binance data, this cuts max tail error `182.5×` on `BTCUSDT 1m` (`54.54 → 0.30 bps`) and `427×` on `ETHUSDT 1m` (`100.52 → 0.24 bps`) compared to linear `±5σ` at the same 64-bit budget.

### 4. Nested Gray-Code Prefix & Closed-Loop Zero-Drift Recursion (Theorems 3 & 5, [`lattice.rs`](crates/tokcandle-core/src/lattice.rs), [`stream.rs`](crates/tokcandle-core/src/stream.rs))

```math
G(q) = q \oplus (q \gg 1), \qquad b_{n-1} = g_{n-1}, \quad b_i = b_{i+1} \oplus g_i \;\;\Longrightarrow\;\; I_c(T_2) \subseteq I_c(T_1) \subseteq I_c(T_0)
```

(strict inclusion on `b, g, u, d, Δv` and on `ψ` across `T0 → T1 → T2`; equality where a channel carries zero bits in an earlier tier).

```math
p_t = \mathrm{clip}_{[-600,600]}\!\left(p_{t-1} + \hat{g}_t + \hat{b}_t\right), \qquad \hat{\sigma}_t = \mathrm{clip}_{[10^{-5},\,10]}\left(\sqrt{\lambda \hat{\sigma}_{t-1}^2 + (1-\lambda)\max\left(\hat{\sigma}_{\mathrm{RS}}^2(\hat{c}_t) + \hat{g}_t^2 + \frac{1}{2}\hat{b}_t^2,\, 10^{-10}\right)}\right), \qquad \lambda = 0.94
```

Bit dependencies flow strictly MSB→LSB, and both encoder and decoder update `(p_t, σ̂_t, ln Ṽ_t)` solely from the decoded `T2` bar. Streaming in `O(1)` RAM stays bit-identical across Rust CLI, WASM, Python, Go, C11, and C++20 at `p50 = 42.63 µs` on live Binance WebSocket frames, while periodic checkpoints (`K = 1,024`) support chunk-parallel decoding in `O(N/P + K)`.

### 5. Exact Log-Space Multi-Timeframe Aggregation Monoid (Theorem 6, [`monoid.rs`](crates/tokcandle-core/src/monoid.rs))

Relative to `ln O_1 = 0` with adjoined empty-bar identity `e = ∅`, consecutive canonical bars compose associatively with zero exponentiation:

```math
g = g_1, \qquad b = b_1 + g_2 + b_2, \qquad u = \max\left(\max(h_1, h_2) - \max(b,0),\, 0\right), \qquad d = \max\left(\min(b,0) - \min(l_1, l_2),\, 0\right)
```

```math
\Phi_{\mathrm{canon}}^{-1}(c_1 \oplus c_2) = \mathrm{OHLC}\left(\Phi_{\mathrm{canon}}^{-1}(c_1),\; \Phi_{\mathrm{canon}}^{-1}(c_2)\right)
```

where `h_1 = max(b_1, 0) + u_1`, `o_2 = b_1 + g_2`, `h_2 = max(o_2, o_2 + b_2) + u_2`, and symmetrically for `l_1, l_2`. This reproduces official Binance `5m` (`999` bars) and `15m` (`333` bars) exchange klines at `0.000000 bps` raw (`0.0209 / 0.0210 bps` at `T2`) and supports `O(log N)` segment-tree queries and parallel prefix scans.

### 6. 3D Ledoit–Wolf SPD Shrinkage & Zero-Weight HAR-RV + CTW Forecasting (Theorem 7, [`tensor.rs`](crates/tokcandle-core/src/tensor.rs), [`forecast.rs`](crates/tokcandle-core/src/forecast.rs))

```math
\hat{\Sigma}^* = \delta\mu I_A + (1-\delta)S + \epsilon_d I_A = L L^\top \succ 0, \qquad \mu = \frac{\mathrm{tr}(S)}{A}, \qquad \epsilon_d = 10^{-10}, \qquad \delta = \mathrm{clip}_{[0,1]}\left(\frac{\hat{b}^2}{\hat{d}^2}\right)
```

```math
(X^\top X + \Lambda)\hat{\beta} = X^\top y \quad\text{s.t.}\quad \sum_{j=1}^{3}|\hat{\beta}_j| \le 0.96, \qquad w_2 = \frac{n_2}{n_2+6}, \quad w_1 = \frac{n_1}{n_1+4}
```

where `Λ = diag(10^-4, 2+10^-4, 2+10^-4, 2+10^-4, 2+10^-4)` regularizes the `5×5` Cholesky HAR-RV+Leverage normal equations over `[1, lv_t^(1), lv_t^(5), lv_t^(22), I(b_t < 0)]`, blended 50/50 with causal EWMA variance and paired with CTW-inspired hierarchical Markov backoff across 28 directional-range archetypes. On real `BTC/ETH/SOL/BNB`, 3D correlation Frobenius error is `0.000214`, and real `BTCUSDT 1h` fits reach mean in-sample `HAR R² = 0.421` in `0.311 ms/window`.

| Result | Statement | Reference Module |
| :--- | :--- | :--- |
| **Theorem 1** | Global homeomorphism onto `0 < L <= min(O,C) <= max(O,C) <= H` (piecewise-smooth off `b_t=0`); positive scale invariance | [`canonical.rs`](crates/tokcandle-core/src/canonical.rs) |
| **Prop. 1** | Closed-form Parkinson, Garman–Klass, Rogers–Satchell (`>= 0`), and Yang–Zhang identities | [`volatility.rs`](crates/tokcandle-core/src/volatility.rs) |
| **Theorem 2** | Global MVT tail-error bound under `asinh` companding up to `±60σ` | [`compand.rs`](crates/tokcandle-core/src/compand.rs) |
| **Theorem 3** | Nested MSB-to-LSB Gray-prefix decoding: `I_c(T2) ⊆ I_c(T1) ⊆ I_c(T0)` with exact zero preservation | [`lattice.rs`](crates/tokcandle-core/src/lattice.rs) |
| **Theorem 4** | Arbitrage-free closure across 12 deterministic chart constructions | [`charts.rs`](crates/tokcandle-core/src/charts.rs) |
| **Theorem 5** | `O(1)`-RAM closed-loop zero-drift streaming with `O(N/P + K)` checkpoint-parallel decoding | [`stream.rs`](crates/tokcandle-core/src/stream.rs) |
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
  tokcandle-wasm/     WebAssembly target (174.4 KiB tokcandle.wasm)
  tokcandle-cli/      CLI (encode/decode/stream/convert/aggregate/export/forecast/backtest/eval-csv/eval-panel3d)
bindings/             C11, C++20, Go (cgo), Python (ctypes + pure), TypeScript/JS (WASM), Julia
skills/
  candela/            Universal Agent Skill (npx skills add johnnyduo/candela)
mcp/                  Zero-dep MCP JSON-RPC 2.0 server (8 tools, 2 resources, 2 prompts)
web/                  Interactive 1D–4D Web Studio (WebGPU/WASM, 5 locales, opt-in Binance Live WSS)
benchmarks/           Synthetic + real Binance REST/WSS scripts & SHA-256-locked CSV snapshots
docs/                 SPEC-TCS1.md, dual-theme hero PNGs, SVG charts, localized READMEs (zh-CN, ja, es, th)
```

## Citation

If you use **Candela (TCS-1)** in research, benchmarks, or production pipelines, please cite the Zenodo preprint:

```bibtex
@misc{poonchattakarn2026candela,
  author    = {Poonchattakarn, Chonlarnatt},
  title     = {Candela (TCS-1): A Weightless, Arbitrage-Free, Multi-Resolution Tokenization Standard for 1D--4D Financial Charts},
  year      = {2026},
  publisher = {Zenodo},
  version   = {1.1.0},
  doi       = {10.5281/zenodo.25840264},
  url       = {https://doi.org/10.5281/zenodo.25840264}
}
```

## License

Licensed under the **Apache License 2.0** ([LICENSE](LICENSE), [NOTICE](NOTICE)).
