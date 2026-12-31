# TCS-1 v1.1.0 API, Wire Format, and MCP Reference

## 1. `KToken64` Bit-Plane Layout (MSB 63 to LSB 0)

| Tier | Bits | Width | Field Slices (MSB → LSB) |
| :--- | :--- | :---: | :--- |
| `T0` (coarse prefix) | `63..52` | 12b | `b[11:8]`(4), `g[9:8]`(2), `u[9:8]`(2), `d[9:8]`(2), `dv[7:6]`(2) |
| `T1` (medium prefix) | `51..32` | 20b | `b[7:4]`(4), `g[7:4]`(4), `u[7:4]`(4), `d[7:4]`(4), `dv[5:4]`(2), `psi[5:4]`(2) |
| `T2` (fine full word) | `31..0` | 32b | `b[3:0]`(4), `g[3:0]`(4), `u[3:0]`(4), `d[3:0]`(4), `dv[3:0]`(4), `psi[3:0]`(4), `dt[3:0]`(4), `ofi[3:0]`(4) |

Channel totals: `b:12` (signed), `g:10` (signed), `u:10` (unsigned), `d:10` (unsigned), `dv:8` (signed), `psi:6` (unsigned), `dt_log:4` (signed), `ofi:4` (signed).

Signed channels use even levels `L = 2^B - 2` (exact zero preserved at `q = L / 2`); unsigned channels use `L = 2^B - 1` (exact zero at `q = 0`). Rounding follows IEEE-754 `roundTiesToAway` (Rust `f64::round()`). Values are binary-reflected Gray-coded via `G(q) = q ^ (q >> 1)`.

## 2. Companding & Causal Constants

| Constant | Value | Purpose |
| :--- | :--- | :--- |
| `SIGMA_INIT` | `0.01` | Initial causal volatility scale |
| `SIGMA_MIN` / `SIGMA_MAX` | `1e-5` / `10.0` | Volatility clamp bounds |
| `VAR_FLOOR` | `1e-10` | Minimum bar variance proxy |
| `LAMBDA_SIGMA` / `LAMBDA_VOL` | `0.94` / `0.94` | EWMA decay factors |
| `ALPHA_PRICE` / `MAX_SIGMA_PRICE` | `1.5` / `60.0` | Signed/unsigned price & wick `asinh` compander |
| `ALPHA_VOL` / `MAX_VOL_RATIO` | `0.75` / `12.0` | Volume and log-duration `asinh` compander |
| `VOLUME_EPS` | `1e-8` | Floor preventing `ln(0)` |
| `LOG_VOL_MIN` / `LOG_VOL_MAX` | `ln(1e-8)` / `40.0` | Log-volume state bounds (`-18.420680743952367..40.0`) |

Closed-loop state update (executed identically on encoder and decoder from reconstructed `T2` coordinates, with per-step `g, b` clamped to `[-30, 30]` and `log_close` clamped to `[-600, 600]`):

```text
log_close  = clamp(log_close + clamp(g_hat, -30, 30) + clamp(b_hat, -30, 30), -600, 600)
rs_var     = u_hat * (u_hat + |b_hat|) + d_hat * (d_hat + |b_hat|)
v_bar      = max(rs_var + g_hat^2 + 0.5 * b_hat^2, 1e-10)
sigma      = clamp(sqrt(0.94 * sigma^2 + 0.06 * v_bar), 1e-5, 10.0)
log_vol    = clamp(log_vol + 0.06 * dv_hat, ln(1e-8), 40.0)
```

## 3A. Chart Type IDs (`0..=11`)

| ID | Chart Type | ID | Chart Type |
| :---: | :--- | :---: | :--- |
| `0` | OHLCV | `6` | Volume Bars |
| `1` | Heikin-Ashi | `7` | Dollar Bars |
| `2` | Renko | `8` | Tick Bars |
| `3` | Range Bars | `9` | 3-Line Break |
| `4` | Kagi | `10` | Imbalance Bars |
| `5` | Point & Figure | `11` | Footprint Delta |

## 3B. Open-Source Charting Library Exporters

| Exporter Name | Output Schema |
| :--- | :--- |
| `lightweight` / `lightweight-charts` | `{ time, open, high, low, close, volume }` |
| `echarts` | `[time, open, close, low, high, volume]` |
| `plotly` | `{ type: "candlestick", x, open, high, low, close, volume }` |
| `uplot` | columnar arrays `[time[], open[], high[], low[], close[], volume[]]` |
| `highcharts` | `[ms_timestamp, open, high, low, close, volume]` |

## 4. `.kbin` Little-Endian Wire Format

Fixed 56-byte header:

| Offset | Size | Type | Field |
| :--- | :---: | :--- | :--- |
| `0` | 4 | ASCII | Magic `"TCS1"` |
| `4` | 1 | `u8` | Version (`1`) |
| `5` | 1 | `u8` | `chart_type` (`0..=11`) |
| `6` | 2 | `u16` | `flags` (bit 0: lossless sidecar, bit 1: checkpoint table) |
| `8` | 4 | `u32` | `count` |
| `12` | 4 | `u32` | `checkpoint_interval` |
| `16` | 8 | `f64` | `anchor_close` (finite, `> 0`) |
| `24` | 8 | `f64` | `anchor_sigma` (finite, `> 0`) |
| `32` | 8 | `f64` | `anchor_volume` (finite, `>= 0`) |
| `40` | 8 | `f64` | `dt_ref` (finite, `>= 0`) |
| `48` | 4 | `u32` | `num_checkpoints` |
| `52` | 4 | `u32` | `reserved` (`0`) |

Payload order:
1. Checkpoints: `num_checkpoints × 32` bytes (`bar_index: u32, pad: u32, log_close: f64, sigma: f64, log_vol: f64`).
2. Tokens: `count × 8` bytes (`KToken64` words).
3. Optional lossless sidecar: `count × 64` bytes (IEEE-754 XOR residuals).

Streaming text framing emitted by `tokcandle stream-encode`:

```text
#TCS1_ANCHOR,<anchor_close>,<anchor_sigma>,<anchor_volume>
44110001b0e20244
...
```

## 5. MCP Server (`mcp/server.mjs`)

Transport: JSON-RPC 2.0 over `stdio` (zero external dependencies). Server info: `tcs1-mcp` v`1.1.0`.

Tools (8):
- `tcs_encode_candles`: Encode OHLCV+ arrays into `KToken64` tokens and anchor metadata.
- `tcs_decode_tokens`: Decode token arrays at tier `0` (`T0`), `1` (`T1`), or `2` (`T2`).
- `tcs_convert_chart`: Convert OHLCV bars into any of the 12 chart types (`0..=11`) with optional library exporter formatting.
- `tcs_aggregate_timeframe`: Exact log-space monoid rollup by integer factor.
- `tcs_forecast_probabilistic`: Zero-weight HAR-RV + CTW Monte Carlo forecast (`median`, `P05`–`P95`, `pred_volatility`, `prob_up`, `VaR95`, `CVaR95`, `har_r2`).
- `tcs_backtest_matrix`: Multi-strategy matrix backtest returning best strategy metrics and median Sharpe.
- `tcs_inspect_token`: Unpack `T0 | T1 | T2` bit planes and canonical coordinates of one `KToken64`.
- `tcs_benchmark_competitors`: Compare TCS-1 tiers against closed-form discretization proxies on a synthetic benchmark regime (`0` Heston-Merton, `1` Flash Crash, `2` Gap-Heavy Earnings).

Resources (2):
- `tcs://spec/tcs1` (`text/markdown`)
- `tcs://benchmarks/results` (`application/json`)

Prompts (2):
- `analyze-market-tokens` (required arg: `asset`)
- `design-quant-backtest` (optional arg: `horizon`)

Example client configs:
- **Claude Code / Desktop / Cursor / Windsurf / Antigravity:** place under `mcpServers` in your MCP JSON config pointing `command: "node"`, `args: ["/abs/path/to/candela/mcp/server.mjs"]`.
- **Gemini CLI:** add the same entry under `mcpServers` in `~/.gemini/settings.json`.
- **OpenAI Codex CLI:** configure `[mcp_servers.candela]` with `command = "node"` and `args = ["/abs/path/to/candela/mcp/server.mjs"]` in `~/.codex/config.toml`.
