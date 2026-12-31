//! C ABI exports for `tokcandle-core` (TCS-1 v1.1.0).
//! Used by C11, C++20, Python (ctypes), Go (cgo), and Julia (ccall).

use core::mem::{align_of, size_of};
use core::slice;
use tokcandle_core::{
    aggregate_candles_monoid, bsq_roundtrip, competitor_roundtrip, convert_chart, decode_stream,
    default_strategy_grid, encode_stream, evaluate_fidelity, forecast_mc, ledoit_wolf_cov,
    run_backtest_sweep, run_backtest_sweep_parallel, Candle, ChartType, CompetitorKind, KToken64,
    Tier, SIGMA_INIT,
};

#[inline]
fn ptr_valid_const<T>(ptr: *const T) -> bool {
    !ptr.is_null() && (ptr as usize) % align_of::<T>() == 0
}

#[inline]
fn ptr_valid_mut<T>(ptr: *mut T) -> bool {
    !ptr.is_null() && (ptr as usize) % align_of::<T>() == 0
}

#[inline]
fn checked_elem_count<T>(n: usize, mul: usize) -> Option<usize> {
    let total = n.checked_mul(mul)?;
    let bytes = total.checked_mul(size_of::<T>())?;
    if bytes <= isize::MAX as usize {
        Some(total)
    } else {
        None
    }
}

#[inline]
fn valid_dt(dt_ref: f64) -> f64 {
    if dt_ref.is_finite() && dt_ref > 0.0 {
        dt_ref
    } else {
        60.0
    }
}

#[inline]
fn valid_anchor(close: f64, sigma: f64, volume: f64) -> bool {
    close.is_finite()
        && close > 0.0
        && sigma.is_finite()
        && sigma > 0.0
        && volume.is_finite()
        && volume >= 0.0
}

#[inline]
unsafe fn read_ohlcv6(ptr: *const f64, n: usize, dt_secs: f64) -> Option<Vec<Candle>> {
    if !ptr_valid_const(ptr) {
        return None;
    }
    let total = checked_elem_count::<f64>(n, 6)?;
    let raw = slice::from_raw_parts(ptr, total);
    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        let base = i * 6;
        out.push(Candle::with_meta(
            raw[base],
            raw[base + 1],
            raw[base + 2],
            raw[base + 3],
            raw[base + 4],
            raw[base + 5],
            dt_secs,
            0.0,
        ));
    }
    Some(out)
}

#[inline]
unsafe fn write_ohlcv6(candles: &[Candle], out_ptr: *mut f64) -> bool {
    if candles.is_empty() {
        return true;
    }
    if !ptr_valid_mut(out_ptr) {
        return false;
    }
    let Some(total) = checked_elem_count::<f64>(candles.len(), 6) else {
        return false;
    };
    let out = slice::from_raw_parts_mut(out_ptr, total);
    for (i, c) in candles.iter().enumerate() {
        let base = i * 6;
        out[base] = c.open;
        out[base + 1] = c.high;
        out[base + 2] = c.low;
        out[base + 3] = c.close;
        out[base + 4] = c.volume;
        out[base + 5] = c.amount;
    }
    true
}

#[no_mangle]
pub extern "C" fn tcs_version() -> *const u8 {
    concat!("1.1.0\0").as_ptr()
}

#[no_mangle]
pub extern "C" fn tcs_version_code() -> u32 {
    (1u32 << 16) | (1u32 << 8)
}

#[no_mangle]
pub unsafe extern "C" fn tcs_encode_ohlcv(
    in_ohlcv: *const f64,
    n: usize,
    anchor_sigma: f64,
    dt_ref: f64,
    out_tokens: *mut u64,
    out_anchor: *mut f64,
) -> i32 {
    let sigma = if anchor_sigma.is_finite() && anchor_sigma > 0.0 {
        anchor_sigma
    } else {
        SIGMA_INIT
    };
    if n == 0 {
        if !out_anchor.is_null() {
            if !ptr_valid_mut(out_anchor) {
                return -1;
            }
            let a = slice::from_raw_parts_mut(out_anchor, 3);
            a[0] = 1.0;
            a[1] = sigma;
            a[2] = 1.0;
        }
        return 0;
    }
    if n > i32::MAX as usize
        || !ptr_valid_mut(out_tokens)
        || checked_elem_count::<u64>(n, 1).is_none()
        || (!out_anchor.is_null() && !ptr_valid_mut(out_anchor))
    {
        return -1;
    }
    let dt = valid_dt(dt_ref);
    let Some(candles) = read_ohlcv6(in_ohlcv, n, dt) else {
        return -1;
    };
    let enc = encode_stream(&candles, sigma, dt, 0, false);
    let dst = slice::from_raw_parts_mut(out_tokens, n);
    for (i, t) in enc.tokens.iter().enumerate() {
        dst[i] = t.0;
    }
    if !out_anchor.is_null() {
        let a = slice::from_raw_parts_mut(out_anchor, 3);
        a[0] = enc.anchor_close;
        a[1] = enc.anchor_sigma;
        a[2] = enc.anchor_volume;
    }
    n as i32
}

#[no_mangle]
pub unsafe extern "C" fn tcs_decode_ohlcv(
    in_tokens: *const u64,
    n: usize,
    anchor_close: f64,
    anchor_sigma: f64,
    anchor_volume: f64,
    dt_ref: f64,
    tier: u8,
    out_ohlcv: *mut f64,
) -> i32 {
    if n == 0 {
        return 0;
    }
    if n > i32::MAX as usize
        || !valid_anchor(anchor_close, anchor_sigma, anchor_volume)
        || !ptr_valid_const(in_tokens)
        || !ptr_valid_mut(out_ohlcv)
        || checked_elem_count::<u64>(n, 1).is_none()
        || checked_elem_count::<f64>(n, 6).is_none()
    {
        return -1;
    }
    let dt = valid_dt(dt_ref);
    let raw = slice::from_raw_parts(in_tokens, n);
    let tokens: Vec<KToken64> = raw.iter().map(|&v| KToken64(v)).collect();
    let candles = decode_stream(
        &tokens,
        anchor_close,
        anchor_sigma,
        anchor_volume,
        dt,
        Tier::from_u8(tier),
        &[],
    );
    if !write_ohlcv6(&candles, out_ohlcv) {
        return -1;
    }
    n as i32
}

#[no_mangle]
pub unsafe extern "C" fn tcs_extract_tiers(
    in_tokens: *const u64,
    n: usize,
    out_t0: *mut u16,
    out_t1: *mut u32,
    out_t2: *mut u32,
) -> i32 {
    if n == 0 {
        return 0;
    }
    if n > i32::MAX as usize
        || !ptr_valid_const(in_tokens)
        || checked_elem_count::<u64>(n, 1).is_none()
        || (!out_t0.is_null() && (!ptr_valid_mut(out_t0) || checked_elem_count::<u16>(n, 1).is_none()))
        || (!out_t1.is_null() && (!ptr_valid_mut(out_t1) || checked_elem_count::<u32>(n, 1).is_none()))
        || (!out_t2.is_null() && (!ptr_valid_mut(out_t2) || checked_elem_count::<u32>(n, 1).is_none()))
    {
        return -1;
    }
    let raw = slice::from_raw_parts(in_tokens, n);
    for (i, &v) in raw.iter().enumerate() {
        let tok = KToken64(v);
        if !out_t0.is_null() {
            *out_t0.add(i) = tok.t0();
        }
        if !out_t1.is_null() {
            *out_t1.add(i) = tok.t1();
        }
        if !out_t2.is_null() {
            *out_t2.add(i) = tok.t2();
        }
    }
    n as i32
}

#[no_mangle]
pub unsafe extern "C" fn tcs_convert_chart(
    in_ohlcv: *const f64,
    n: usize,
    chart_type: u8,
    param: f64,
    out_ohlcv: *mut f64,
    out_cap: usize,
) -> i32 {
    if n == 0 || (out_cap > 0 && (!ptr_valid_mut(out_ohlcv) || checked_elem_count::<f64>(out_cap, 6).is_none())) {
        return -1;
    }
    let Some(candles) = read_ohlcv6(in_ohlcv, n, 60.0) else {
        return -1;
    };
    let p = if param.is_finite() { param } else { 0.0 };
    let converted = convert_chart(&candles, ChartType::from_u8(chart_type), p);
    if converted.len() > i32::MAX as usize {
        return -1;
    }
    let copy_n = converted.len().min(out_cap);
    if copy_n > 0 && !write_ohlcv6(&converted[..copy_n], out_ohlcv) {
        return -1;
    }
    converted.len() as i32
}

#[no_mangle]
pub unsafe extern "C" fn tcs_aggregate_monoid(
    in_ohlcv: *const f64,
    n: usize,
    factor: usize,
    out_ohlcv: *mut f64,
    out_cap: usize,
) -> i32 {
    if n == 0
        || factor == 0
        || (out_cap > 0 && (!ptr_valid_mut(out_ohlcv) || checked_elem_count::<f64>(out_cap, 6).is_none()))
    {
        return -1;
    }
    let Some(candles) = read_ohlcv6(in_ohlcv, n, 60.0) else {
        return -1;
    };
    let agg = aggregate_candles_monoid(&candles, factor);
    if agg.len() > i32::MAX as usize {
        return -1;
    }
    let copy_n = agg.len().min(out_cap);
    if copy_n > 0 && !write_ohlcv6(&agg[..copy_n], out_ohlcv) {
        return -1;
    }
    agg.len() as i32
}

#[no_mangle]
pub unsafe extern "C" fn tcs_backtest_sweep(
    in_ohlcv: *const f64,
    n: usize,
    num_strats: usize,
    cost_bps: f64,
    bars_per_year: f64,
    out_metrics: *mut f64,
) -> i32 {
    if n < 2
        || num_strats == 0
        || num_strats > i32::MAX as usize
        || !ptr_valid_mut(out_metrics)
        || !cost_bps.is_finite()
        || !bars_per_year.is_finite()
        || bars_per_year <= 0.0
    {
        return -1;
    }
    let Some(out_len) = checked_elem_count::<f64>(num_strats, 9) else {
        return -1;
    };
    let Some(candles) = read_ohlcv6(in_ohlcv, n, 60.0) else {
        return -1;
    };
    let grid = default_strategy_grid(num_strats, cost_bps);
    let res = run_backtest_sweep(&candles, &grid, bars_per_year);
    let out = slice::from_raw_parts_mut(out_metrics, out_len);
    for (i, m) in res.iter().enumerate() {
        let b = i * 9;
        out[b] = m.total_return;
        out[b + 1] = m.cagr;
        out[b + 2] = m.sharpe;
        out[b + 3] = m.sortino;
        out[b + 4] = m.calmar;
        out[b + 5] = m.max_drawdown;
        out[b + 6] = m.win_rate;
        out[b + 7] = m.turnover;
        out[b + 8] = m.final_equity;
    }
    num_strats as i32
}

#[no_mangle]
pub unsafe extern "C" fn tcs_backtest_sweep_parallel(
    in_ohlcv: *const f64,
    n: usize,
    num_strats: usize,
    cost_bps: f64,
    bars_per_year: f64,
    num_threads: usize,
    out_metrics: *mut f64,
) -> i32 {
    if n < 2
        || num_strats == 0
        || num_strats > i32::MAX as usize
        || !ptr_valid_mut(out_metrics)
        || !cost_bps.is_finite()
        || !bars_per_year.is_finite()
        || bars_per_year <= 0.0
    {
        return -1;
    }
    let Some(out_len) = checked_elem_count::<f64>(num_strats, 9) else {
        return -1;
    };
    let Some(candles) = read_ohlcv6(in_ohlcv, n, 60.0) else {
        return -1;
    };
    let threads = num_threads.clamp(1, 64);
    let grid = default_strategy_grid(num_strats, cost_bps);
    let res = run_backtest_sweep_parallel(&candles, &grid, bars_per_year, threads);
    let out = slice::from_raw_parts_mut(out_metrics, out_len);
    for (i, m) in res.iter().enumerate() {
        let b = i * 9;
        out[b] = m.total_return;
        out[b + 1] = m.cagr;
        out[b + 2] = m.sharpe;
        out[b + 3] = m.sortino;
        out[b + 4] = m.calmar;
        out[b + 5] = m.max_drawdown;
        out[b + 6] = m.win_rate;
        out[b + 7] = m.turnover;
        out[b + 8] = m.final_equity;
    }
    num_strats as i32
}

#[no_mangle]
pub unsafe extern "C" fn tcs_forecast_mc(
    in_ohlcv: *const f64,
    n: usize,
    horizon: usize,
    num_paths: usize,
    dt_ref: f64,
    seed: u64,
    out_fc: *mut f64,
) -> i32 {
    if n == 0 || horizon == 0 || horizon > i32::MAX as usize || num_paths == 0 || !ptr_valid_mut(out_fc) {
        return -1;
    }
    let Some(out_len) = checked_elem_count::<f64>(horizon, 7) else {
        return -1;
    };
    let dt = valid_dt(dt_ref);
    let Some(candles) = read_ohlcv6(in_ohlcv, n, dt) else {
        return -1;
    };
    let fc = forecast_mc(&candles, horizon, num_paths, dt, seed);
    let out = slice::from_raw_parts_mut(out_fc, out_len);
    out[0..horizon].copy_from_slice(&fc.median);
    out[horizon..2 * horizon].copy_from_slice(&fc.p10);
    out[2 * horizon..3 * horizon].copy_from_slice(&fc.p25);
    out[3 * horizon..4 * horizon].copy_from_slice(&fc.p75);
    out[4 * horizon..5 * horizon].copy_from_slice(&fc.p90);
    out[5 * horizon..6 * horizon].copy_from_slice(&fc.pred_volatility);
    out[6 * horizon..7 * horizon].copy_from_slice(&fc.prob_up);
    horizon as i32
}

/// Extended HAR-RV + CTW forecast writing `9 * horizon + 3` f64:
/// `[median, p05, p10, p25, p75, p90, p95, pred_vol, prob_up, var95_pct, cvar95_pct, har_r2]`.
#[no_mangle]
pub unsafe extern "C" fn tcs_forecast_mc_v2(
    in_ohlcv: *const f64,
    n: usize,
    horizon: usize,
    num_paths: usize,
    dt_ref: f64,
    seed: u64,
    out_fc: *mut f64,
) -> i32 {
    if n == 0 || horizon == 0 || horizon > i32::MAX as usize || num_paths == 0 || !ptr_valid_mut(out_fc) {
        return -1;
    }
    let Some(base_len) = horizon.checked_mul(9).and_then(|x| x.checked_add(3)) else {
        return -1;
    };
    let Some(out_len) = checked_elem_count::<f64>(base_len, 1) else {
        return -1;
    };
    let dt = valid_dt(dt_ref);
    let Some(candles) = read_ohlcv6(in_ohlcv, n, dt) else {
        return -1;
    };
    let fc = forecast_mc(&candles, horizon, num_paths, dt, seed);
    let out = slice::from_raw_parts_mut(out_fc, out_len);
    out[0..horizon].copy_from_slice(&fc.median);
    out[horizon..2 * horizon].copy_from_slice(&fc.p05);
    out[2 * horizon..3 * horizon].copy_from_slice(&fc.p10);
    out[3 * horizon..4 * horizon].copy_from_slice(&fc.p25);
    out[4 * horizon..5 * horizon].copy_from_slice(&fc.p75);
    out[5 * horizon..6 * horizon].copy_from_slice(&fc.p90);
    out[6 * horizon..7 * horizon].copy_from_slice(&fc.p95);
    out[7 * horizon..8 * horizon].copy_from_slice(&fc.pred_volatility);
    out[8 * horizon..9 * horizon].copy_from_slice(&fc.prob_up);
    out[9 * horizon] = fc.var95_pct;
    out[9 * horizon + 1] = fc.cvar95_pct;
    out[9 * horizon + 2] = fc.har_r2;
    horizon as i32
}

#[no_mangle]
pub unsafe extern "C" fn tcs_evaluate_fidelity(
    ref_ohlcv: *const f64,
    rec_ohlcv: *const f64,
    n: usize,
    out_report: *mut f64,
) -> i32 {
    if n == 0 || !ptr_valid_mut(out_report) {
        return -1;
    }
    let Some(r) = read_ohlcv6(ref_ohlcv, n, 60.0) else {
        return -1;
    };
    let Some(h) = read_ohlcv6(rec_ohlcv, n, 60.0) else {
        return -1;
    };
    let rep = evaluate_fidelity(&r, &h);
    let out = slice::from_raw_parts_mut(out_report, 8);
    out[0] = rep.rmse_bps;
    out[1] = rep.mae_bps;
    out[2] = rep.mse_bps2;
    out[3] = rep.p999_err_bps;
    out[4] = rep.max_err_bps;
    out[5] = rep.gk_vol_err_pct;
    out[6] = rep.rs_vol_err_pct;
    out[7] = rep.arbitrage_violation_rate;
    0
}

#[no_mangle]
pub unsafe extern "C" fn tcs_bsq_roundtrip(
    in_ohlcv: *const f64,
    n: usize,
    window: usize,
    out_ohlcv: *mut f64,
) -> i32 {
    if n == 0 || n > i32::MAX as usize || window == 0 || !ptr_valid_mut(out_ohlcv) {
        return -1;
    }
    let Some(candles) = read_ohlcv6(in_ohlcv, n, 60.0) else {
        return -1;
    };
    let (rec, _) = bsq_roundtrip(&candles, window);
    if !write_ohlcv6(&rec, out_ohlcv) {
        return -1;
    }
    n as i32
}

/// Dispatch any competitor baseline (`0=BSQ20, 1=ChronosBin4096, 2=FSQ1000, 3=PatchRevIN8,
/// 4=BSQ20Repaired, 5=KitLogRatio40, 6=LinearCanonical64`).
#[no_mangle]
pub unsafe extern "C" fn tcs_competitor_roundtrip(
    in_ohlcv: *const f64,
    n: usize,
    kind: u8,
    window: usize,
    out_ohlcv: *mut f64,
) -> i32 {
    if n == 0 || n > i32::MAX as usize || window == 0 || !ptr_valid_mut(out_ohlcv) {
        return -1;
    }
    let Some(candles) = read_ohlcv6(in_ohlcv, n, 60.0) else {
        return -1;
    };
    let rec = competitor_roundtrip(&candles, CompetitorKind::from_u8(kind), window);
    if !write_ohlcv6(&rec, out_ohlcv) {
        return -1;
    }
    n as i32
}

/// Compute Ledoit–Wolf shrunk correlation matrix for `num_assets` × `num_bars` panel.
/// Input `panel_ohlcv` laid out as `[num_assets][num_bars][6]`.
/// Writes `num_assets * num_assets` correlations into `out_corr`, `num_assets` vols into `out_vols`.
#[no_mangle]
pub unsafe extern "C" fn tcs_panel3d_cov(
    panel_ohlcv: *const f64,
    num_assets: usize,
    num_bars: usize,
    out_corr: *mut f64,
    out_vols: *mut f64,
) -> f64 {
    if num_assets == 0
        || num_bars == 0
        || !ptr_valid_const(panel_ohlcv)
        || (!out_corr.is_null() && !ptr_valid_mut(out_corr))
        || (!out_vols.is_null() && !ptr_valid_mut(out_vols))
    {
        return -1.0;
    }
    let Some(stride) = num_bars.checked_mul(6) else {
        return -1.0;
    };
    if checked_elem_count::<f64>(num_assets, stride).is_none() {
        return -1.0;
    }
    let Some(corr_len) = checked_elem_count::<f64>(num_assets, num_assets) else {
        return -1.0;
    };
    if checked_elem_count::<f64>(num_assets, 1).is_none() {
        return -1.0;
    }
    let mut assets = Vec::with_capacity(num_assets);
    for a in 0..num_assets {
        let ptr = panel_ohlcv.add(a * stride);
        let Some(bars) = read_ohlcv6(ptr, num_bars, 60.0) else {
            return -1.0;
        };
        assets.push(bars);
    }
    let summary = ledoit_wolf_cov(&assets);
    if !out_corr.is_null() {
        slice::from_raw_parts_mut(out_corr, corr_len).copy_from_slice(&summary.corr);
    }
    if !out_vols.is_null() {
        slice::from_raw_parts_mut(out_vols, num_assets).copy_from_slice(&summary.vols);
    }
    summary.shrinkage_intensity
}
