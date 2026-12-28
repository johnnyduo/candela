# TCS-1 Formal Specification (RFC Style)

**Standard Identifier:** `TCS-1` (Tokenized Candle Standard, Version `1.1.0`)  
**Status:** Open Reference Standard  
**License:** Apache-2.0

## 1. Scope

TCS-1 specifies a deterministic, zero-weight binary encoding that maps financial chart bars across 12 representations—OHLCV, Heikin-Ashi, Renko, Range, Kagi, Point & Figure, Volume, Dollar, Tick, 3-Line Break, Imbalance, and Footprint Delta—into a single 64-bit unsigned integer (`KToken64: u64`). It covers 1D price series, 2D chart streams, 3D cross-sectional asset panels, and 4D multi-timeframe pyramids.

Given identical IEEE-754 `f64` inputs, compliant encoders and decoders MUST produce bit-identical `KToken64` sequences across languages and platforms.

## 2. Canonical Arbitrage-Free Manifold

For a bar $(O_t, H_t, L_t, C_t, V_t, A_t, \Delta\tau_t, \iota_t)$ given previous close $C_{t-1} > 0$, causal volume baseline $\tilde{V}_{t-1} \ge 0$, floor $\epsilon = 10^{-8}$, and reference duration $\Delta\tau_{\text{ref}} > 0$, the canonical transform writes:

| Channel | Definition | Domain |
| :--- | :--- | :--- |
| `g` (gap) | $\ln(O_t / C_{t-1})$ | $(-\infty, +\infty)$ |
| `b` (body) | $\ln(C_t / O_t)$ | $(-\infty, +\infty)$ |
| `u` (upper wick) | $\ln(H_t / \max(O_t, C_t))$ | $[0, +\infty)$ |
| `d` (lower wick) | $\ln(\min(O_t, C_t) / L_t)$ | $[0, +\infty)$ |
| `dv` (volume innovation) | $\ln((V_t + \epsilon) / (\tilde{V}_{t-1} + \epsilon))$ | $(-\infty, +\infty)$ |
| `psi` (VWAP locus) | $\text{clamp}(\ln(\text{VWAP}_t / L_t) / \ln(H_t / L_t), 0, 1)$ | $[0, 1]$ |
| `dt_log` (log duration) | $\ln(\Delta\tau_t / \Delta\tau_{\text{ref}})$ | $(-\infty, +\infty)$ |
| `ofi` (order-flow imbalance) | $\text{clamp}(\iota_t, -1, 1)$ | $[-1, 1]$ |

The inverse reconstruction enforces non-negative wicks and bounded log-price magnitudes (`[-600, 600]` in log-space decoding) before exponentiation:
```text
O = C_prev * exp(g)
C = O * exp(b)
H = max(max(O, C) * exp(max(u, 0)), max(O, C))
L = min(min(O, C) * exp(-max(d, 0)), min(O, C))
```
Implementations MUST sanitize non-finite or non-positive raw inputs before encoding so that `0 < L <= min(O, C) <= max(O, C) <= H` holds for every emitted bar.

## 3. Constants and Companding

| Constant | Value | Role |
| :--- | :--- | :--- |
| `SIGMA_INIT` | `0.01` | Initial causal volatility scale |
| `SIGMA_MIN` / `SIGMA_MAX` | `1e-5` / `10.0` | Volatility clamp range |
| `VAR_FLOOR` | `1e-10` | Minimum bar variance proxy |
| `LAMBDA_SIGMA` / `LAMBDA_VOL` | `0.94` / `0.94` | Causal EWMA decay factors |
| `ALPHA_PRICE` / `MAX_SIGMA_PRICE` | `1.5` / `60.0` | Price and wick `asinh` compander |
| `ALPHA_VOL` / `MAX_VOL_RATIO` | `0.75` / `12.0` | Volume and duration `asinh` compander |
| `VOLUME_EPS` | `1e-8` | Floor preventing $\ln(0)$ |

Forward signed companding maps $z = \mathrm{asinh}(\alpha y) / \mathrm{asinh}(\alpha M)$, clamped to $[-1, 1]$.  
Signed quantization ($B$ bits) uses even levels $L = 2^B - 2$ and $q = \text{round}((z + 1) \cdot 0.5 \cdot L)$, keeping $q = L / 2$ mapped to exact zero.  
Unsigned quantization ($B$ bits) uses $L = 2^B - 1$ and $q = \text{round}(z \cdot L)$, keeping $q = 0$ mapped to exact zero.  
Binary-reflected Gray encoding applies $G(q) = q \oplus (q \gg 1)$.

## 4. `KToken64` Bit-Plane Layout (MSB 63 to LSB 0)

| Tier | Bits | Field Slices (MSB to LSB) |
| :--- | :--- | :--- |
| **`T0`** (coarse, 12b) | `63..52` | `b[11:8]`(4), `g[9:8]`(2), `u[9:8]`(2), `d[9:8]`(2), `dv[7:6]`(2) |
| **`T1`** (medium, 20b) | `51..32` | `b[7:4]`(4), `g[7:4]`(4), `u[7:4]`(4), `d[7:4]`(4), `dv[5:4]`(2), `psi[5:4]`(2) |
| **`T2`** (fine, 32b) | `31..0` | `b[3:0]`(4), `g[3:0]`(4), `u[3:0]`(4), `d[3:0]`(4), `dv[3:0]`(4), `psi[3:0]`(4), `dt[3:0]`(4), `ofi[3:0]`(4) |

## 5. Closed-Loop Zero-Drift State Update

Both encoder and decoder MUST update causal state exclusively from the reconstructed `T2` canonical coordinates $(\hat{g}, \hat{b}, \hat{u}, \hat{d}, \widehat{\Delta v})$:
```text
log_close += g_hat + b_hat
rs_var     = u_hat * (u_hat + |b_hat|) + d_hat * (d_hat + |b_hat|)
v_bar      = max(rs_var + g_hat^2 + 0.5 * b_hat^2, 1e-10)
sigma      = clamp(sqrt(0.94 * sigma^2 + 0.06 * v_bar), 1e-5, 10.0)
log_vol    = clamp(log_vol + 0.06 * dv_hat, -40.0, 40.0)
```
When decoding `T0` or `T1` previews from a full 64-bit token stream, the decoder SHOULD still advance state using the `T2` slice so the preview remains globally anchored.

## 6. `.kbin` Binary Wire Format (Little-Endian)

Fixed 56-byte header:
- `0..4`: ASCII magic `"TCS1"`
- `4`: version (`u8`, `1`)
- `5`: `chart_type` (`u8`, `0..=11`)
- `6..8`: `flags` (`u16`, bit 0 = lossless sidecar, bit 1 = checkpoint table)
- `8..12`: `count` (`u32`)
- `12..16`: `checkpoint_interval` (`u32`)
- `16..24`: `anchor_close` (`f64`, finite, `> 0`)
- `24..32`: `anchor_sigma` (`f64`, finite, `> 0`)
- `32..40`: `anchor_volume` (`f64`, finite, `>= 0`)
- `40..48`: `dt_ref` (`f64`, finite, `>= 0`)
- `48..52`: `num_checkpoints` (`u32`)
- `52..56`: reserved (`u32`, `0`)

Decoders MUST validate anchor metadata and use checked arithmetic on `num_checkpoints` and `count` before allocating payload buffers. Payloads follow in order: `num_checkpoints × 32` bytes (`bar_index: u32, pad: u32, log_close: f64, sigma: f64, log_vol: f64`), `count × 8` bytes (`KToken64` words), and optional `count × 64` bytes (IEEE-754 XOR residuals for bit-exact archival recovery).

## 7. Chart Type Identifiers (`0..=11`)

`0` OHLCV, `1` Heikin-Ashi, `2` Renko, `3` Range Bars, `4` Kagi, `5` Point & Figure, `6` Volume Bars, `7` Dollar Bars, `8` Tick Bars, `9` 3-Line Break, `10` Imbalance Bars, `11` Footprint Delta.

## 8. Exact Multi-Timeframe Aggregation Monoid

Two consecutive canonical bars $c_1, c_2$ compose associatively in log-price space relative to $\ln O_1 = 0$:
```text
g   = c1.g
b   = c1.b + c2.g + c2.b
h1  = max(c1.b, 0) + max(c1.u, 0),    l1 = min(c1.b, 0) - max(c1.d, 0)
o2  = c1.b + c2.g,                    c2_rel = o2 + c2.b
h2  = max(o2, c2_rel) + max(c2.u, 0), l2 = min(o2, c2_rel) - max(c2.d, 0)
u   = max(max(h1, h2) - max(b, 0), 0)
d   = max(min(b, 0) - min(l1, l2), 0)
```
Under $\exp(\cdot)$, this reproduces exact raw OHLC aggregation across arbitrary chunk factors and supports $O(\log N)$ range queries via a segment tree.

## 9. Tensor Layouts, Streaming Framing, and MCP

- **1D:** scalar series `[T]` encoded as zero-wick bars (`O = C_{t-1}, C = C_t`).
- **2D:** single-asset bar sequence `[T × C]`.
- **3D:** multi-asset panel `[A × T × C]` paired with Ledoit–Wolf scaled-identity shrinkage covariance ($\Sigma^* = \delta \mu I + (1 - \delta) S$) and lower Cholesky factorization.
- **4D:** multi-asset, multi-timeframe pyramid `[A × F × T_f × C]` built via Section 8.
- **Streaming CLI framing:** `stream-encode` emits a header line `#TCS1_ANCHOR,<close>,<sigma>,<volume>` followed by one 16-hex-digit `KToken64` per line, consuming $O(1)$ memory.
- **MCP interface:** `mcp/server.mjs` speaks JSON-RPC 2.0 over `stdio`, exposing 8 tools (`tcs_encode_candles`, `tcs_decode_tokens`, `tcs_convert_chart`, `tcs_aggregate_timeframe`, `tcs_forecast_probabilistic`, `tcs_backtest_matrix`, `tcs_inspect_token`, `tcs_benchmark_competitors`), 2 resources (`tcs://spec/tcs1`, `tcs://benchmarks/results`), and 2 analysis prompts.
