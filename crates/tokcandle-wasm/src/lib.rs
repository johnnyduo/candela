//! Zero-dependency WebAssembly exports for `tokcandle-core` (TCS-1 v1.1.0).

use core::mem::{align_of, size_of};
use core::slice;
use std::alloc::{alloc, dealloc, Layout};
use tokcandle_core::{
    aggregate_candles_monoid, bsq_roundtrip, competitor_roundtrip, convert_chart, decode_stream,
    default_strategy_grid, encode_stream, evaluate_fidelity, forecast_mc, generate_regime,
    ledoit_wolf_cov, run_backtest_sweep, strategy_equity_curve, Candle, ChartType, CompetitorKind,
    KToken64, MarketRegime, StrategyKind, StrategySpec, Tier, SIGMA_INIT,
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
unsafe fn read_ohlcv6(ptr: *const f64, n: usize, dt_secs: f64) -> Option<Vec<Candle>> {
    if !ptr_valid_const(ptr) {
        return None;
    }
    let total = checked_elem_count::<f64>(n, 6)?;
    let raw = slice::from_raw_parts(ptr, total);
    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        let b = i * 6;
        out.push(Candle::with_meta(
            raw[b],
            raw[b + 1],
            raw[b + 2],
            raw[b + 3],
            raw[b + 4],
            raw[b + 5],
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
        let b = i * 6;
        out[b] = c.open;
        out[b + 1] = c.high;
        out[b + 2] = c.low;
        out[b + 3] = c.close;
        out[b + 4] = c.volume;
        out[b + 5] = c.amount;
    }
    true
}

#[no_mangle]
pub unsafe extern "C" fn wasm_alloc(size: usize, align: usize) -> *mut u8 {
    if size == 0 {
        return core::ptr::null_mut();
    }
    let Some(a) = align.max(8).checked_next_power_of_two() else {
        return core::ptr::null_mut();
    };
    match Layout::from_size_align(size, a) {
        Ok(l) => alloc(l),
        Err(_) => core::ptr::null_mut(),
    }
}

#[no_mangle]
pub unsafe extern "C" fn wasm_free(ptr: *mut u8, size: usize, align: usize) {
    if ptr.is_null() || size == 0 {
        return;
    }
    let Some(a) = align.max(8).checked_next_power_of_two() else {
        return;
    };
    if let Ok(layout) = Layout::from_size_align(size, a) {
        dealloc(ptr, layout);
    }
}

#[no_mangle]
pub extern "C" fn wasm_version_code() -> u32 {
    (1u32 << 16) | (1u32 << 8)
}

#[no_mangle]
pub unsafe extern "C" fn wasm_generate_regime(
    n: usize,
    regime: u8,
    start_price: f64,
    seed_lo: u32,
    seed_hi: u32,
    out_ohlcv_ptr: *mut f64,
) -> usize {
    if n == 0 || !ptr_valid_mut(out_ohlcv_ptr) || checked_elem_count::<f64>(n, 6).is_none() {
        return 0;
    }
    let seed = (seed_lo as u64) | ((seed_hi as u64) << 32);
    let sp = if start_price.is_finite() && start_price > 0.0 {
        start_price
    } else {
        100.0
    };
    let bars = generate_regime(n, MarketRegime::from_u8(regime), sp, seed);
    if !write_ohlcv6(&bars, out_ohlcv_ptr) {
        return 0;
    }
    bars.len()
}

#[no_mangle]
pub unsafe extern "C" fn wasm_encode_batch(
    n: usize,
    in_ohlcv_ptr: *const f64,
    anchor_sigma: f64,
    dt_ref: f64,
    out_tokens_ptr: *mut u64,
    out_anchor_ptr: *mut f64,
) -> usize {
    if n == 0
        || !ptr_valid_mut(out_tokens_ptr)
        || checked_elem_count::<u64>(n, 1).is_none()
        || (!out_anchor_ptr.is_null() && !ptr_valid_mut(out_anchor_ptr))
    {
        return 0;
    }
    let sigma = if anchor_sigma.is_finite() && anchor_sigma > 0.0 {
        anchor_sigma
    } else {
        SIGMA_INIT
    };
    let dt = valid_dt(dt_ref);
    let Some(candles) = read_ohlcv6(in_ohlcv_ptr, n, dt) else {
        return 0;
    };
    let enc = encode_stream(&candles, sigma, dt, 0, false);
    let dst = slice::from_raw_parts_mut(out_tokens_ptr, n);
    for (i, tok) in enc.tokens.iter().enumerate() {
        dst[i] = tok.0;
    }
    if !out_anchor_ptr.is_null() {
        let a = slice::from_raw_parts_mut(out_anchor_ptr, 3);
        a[0] = enc.anchor_close;
        a[1] = enc.anchor_sigma;
        a[2] = enc.anchor_volume;
    }
    n
}

#[no_mangle]
pub unsafe extern "C" fn wasm_decode_batch(
    n: usize,
    tokens_ptr: *const u64,
    anchor_ptr: *const f64,
    dt_ref: f64,
    tier: u8,
    out_ohlcv_ptr: *mut f64,
) -> usize {
    if n == 0
        || !ptr_valid_const(tokens_ptr)
        || !ptr_valid_const(anchor_ptr)
        || !ptr_valid_mut(out_ohlcv_ptr)
        || checked_elem_count::<u64>(n, 1).is_none()
        || checked_elem_count::<f64>(n, 6).is_none()
    {
        return 0;
    }
    let anchor = slice::from_raw_parts(anchor_ptr, 3);
    if !anchor[0].is_finite()
        || anchor[0] <= 0.0
        || !anchor[1].is_finite()
        || anchor[1] <= 0.0
        || !anchor[2].is_finite()
        || anchor[2] < 0.0
    {
        return 0;
    }
    let dt = valid_dt(dt_ref);
    let raw = slice::from_raw_parts(tokens_ptr, n);
    let tokens: Vec<KToken64> = raw.iter().map(|&v| KToken64(v)).collect();
    let candles = decode_stream(
        &tokens,
        anchor[0],
        anchor[1],
        anchor[2],
        dt,
        Tier::from_u8(tier),
        &[],
    );
    if !write_ohlcv6(&candles, out_ohlcv_ptr) {
        return 0;
    }
    n
}

#[no_mangle]
pub unsafe extern "C" fn wasm_bsq_roundtrip(
    n: usize,
    in_ohlcv_ptr: *const f64,
    window: usize,
    out_ohlcv_ptr: *mut f64,
) -> usize {
    if n == 0 || window == 0 || !ptr_valid_mut(out_ohlcv_ptr) {
        return 0;
    }
    let Some(candles) = read_ohlcv6(in_ohlcv_ptr, n, 60.0) else {
        return 0;
    };
    let (rec, _) = bsq_roundtrip(&candles, window);
    if !write_ohlcv6(&rec, out_ohlcv_ptr) {
        return 0;
    }
    n
}

#[no_mangle]
pub unsafe extern "C" fn wasm_competitor_roundtrip(
    n: usize,
    in_ohlcv_ptr: *const f64,
    kind: u8,
    window: usize,
    out_ohlcv_ptr: *mut f64,
) -> usize {
    if n == 0 || window == 0 || !ptr_valid_mut(out_ohlcv_ptr) {
        return 0;
    }
    let Some(candles) = read_ohlcv6(in_ohlcv_ptr, n, 60.0) else {
        return 0;
    };
    let rec = competitor_roundtrip(&candles, CompetitorKind::from_u8(kind), window);
    if !write_ohlcv6(&rec, out_ohlcv_ptr) {
        return 0;
    }
    n
}

#[no_mangle]
pub unsafe extern "C" fn wasm_convert_chart(
    n: usize,
    in_ohlcv_ptr: *const f64,
    chart_type: u8,
    param: f64,
    out_ohlcv_ptr: *mut f64,
    out_cap: usize,
) -> usize {
    if n == 0 || (out_cap > 0 && (!ptr_valid_mut(out_ohlcv_ptr) || checked_elem_count::<f64>(out_cap, 6).is_none())) {
        return 0;
    }
    let Some(candles) = read_ohlcv6(in_ohlcv_ptr, n, 60.0) else {
        return 0;
    };
    let p = if param.is_finite() { param } else { 0.0 };
    let converted = convert_chart(&candles, ChartType::from_u8(chart_type), p);
    let copy_n = converted.len().min(out_cap);
    if copy_n > 0 && !write_ohlcv6(&converted[..copy_n], out_ohlcv_ptr) {
        return 0;
    }
    converted.len()
}

#[no_mangle]
pub unsafe extern "C" fn wasm_aggregate_monoid(
    n: usize,
    in_ohlcv_ptr: *const f64,
    factor: usize,
    out_ohlcv_ptr: *mut f64,
    out_cap: usize,
) -> usize {
    if n == 0
        || factor == 0
        || (out_cap > 0 && (!ptr_valid_mut(out_ohlcv_ptr) || checked_elem_count::<f64>(out_cap, 6).is_none()))
    {
        return 0;
    }
    let Some(candles) = read_ohlcv6(in_ohlcv_ptr, n, 60.0) else {
        return 0;
    };
    let agg = aggregate_candles_monoid(&candles, factor);
    let copy_n = agg.len().min(out_cap);
    if copy_n > 0 && !write_ohlcv6(&agg[..copy_n], out_ohlcv_ptr) {
        return 0;
    }
    agg.len()
}

#[no_mangle]
pub unsafe extern "C" fn wasm_backtest_sweep(
    n: usize,
    in_ohlcv_ptr: *const f64,
    num_strats: usize,
    cost_bps: f64,
    bars_per_year: f64,
    out_metrics_ptr: *mut f64,
) -> usize {
    if n < 2
        || num_strats == 0
        || !ptr_valid_mut(out_metrics_ptr)
        || !cost_bps.is_finite()
        || !bars_per_year.is_finite()
        || bars_per_year <= 0.0
    {
        return 0;
    }
    let Some(out_len) = checked_elem_count::<f64>(num_strats, 9) else {
        return 0;
    };
    let Some(candles) = read_ohlcv6(in_ohlcv_ptr, n, 60.0) else {
        return 0;
    };
    let grid = default_strategy_grid(num_strats, cost_bps);
    let res = run_backtest_sweep(&candles, &grid, bars_per_year);
    let out = slice::from_raw_parts_mut(out_metrics_ptr, out_len);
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
    num_strats
}

#[no_mangle]
pub unsafe extern "C" fn wasm_equity_curve(
    n: usize,
    in_ohlcv_ptr: *const f64,
    kind: u8,
    fast_w: usize,
    slow_w: usize,
    threshold: f64,
    cost_bps: f64,
    out_curve_ptr: *mut f64,
) -> usize {
    if n == 0 || !ptr_valid_mut(out_curve_ptr) || checked_elem_count::<f64>(n, 1).is_none() {
        return 0;
    }
    let Some(candles) = read_ohlcv6(in_ohlcv_ptr, n, 60.0) else {
        return 0;
    };
    let k = match kind {
        0 => StrategyKind::MomentumMa,
        1 => StrategyKind::MeanReversion,
        2 => StrategyKind::Breakout,
        _ => StrategyKind::VolScaledTrend,
    };
    let spec = StrategySpec {
        kind: k,
        fast_window: fast_w.max(1),
        slow_window: slow_w.max(2),
        threshold: if threshold.is_finite() { threshold } else { 0.0 },
        cost_bps: if cost_bps.is_finite() { cost_bps } else { 0.0 },
    };
    let curve = strategy_equity_curve(&candles, spec);
    slice::from_raw_parts_mut(out_curve_ptr, n).copy_from_slice(&curve);
    n
}

#[no_mangle]
pub unsafe extern "C" fn wasm_forecast_mc(
    n: usize,
    in_ohlcv_ptr: *const f64,
    horizon: usize,
    num_paths: usize,
    dt_ref: f64,
    seed_lo: u32,
    seed_hi: u32,
    out_fc_ptr: *mut f64,
) -> usize {
    if n == 0 || horizon == 0 || num_paths == 0 || !ptr_valid_mut(out_fc_ptr) {
        return 0;
    }
    let Some(out_len) = checked_elem_count::<f64>(horizon, 7) else {
        return 0;
    };
    let seed = (seed_lo as u64) | ((seed_hi as u64) << 32);
    let dt = valid_dt(dt_ref);
    let Some(candles) = read_ohlcv6(in_ohlcv_ptr, n, dt) else {
        return 0;
    };
    let fc = forecast_mc(&candles, horizon, num_paths, dt, seed);
    let out = slice::from_raw_parts_mut(out_fc_ptr, out_len);
    out[0..horizon].copy_from_slice(&fc.median);
    out[horizon..2 * horizon].copy_from_slice(&fc.p10);
    out[2 * horizon..3 * horizon].copy_from_slice(&fc.p25);
    out[3 * horizon..4 * horizon].copy_from_slice(&fc.p75);
    out[4 * horizon..5 * horizon].copy_from_slice(&fc.p90);
    out[5 * horizon..6 * horizon].copy_from_slice(&fc.pred_volatility);
    out[6 * horizon..7 * horizon].copy_from_slice(&fc.prob_up);
    horizon
}

/// Extended HAR-RV + CTW forecast writing `9 * horizon + 3` f64.
#[no_mangle]
pub unsafe extern "C" fn wasm_forecast_mc_v2(
    n: usize,
    in_ohlcv_ptr: *const f64,
    horizon: usize,
    num_paths: usize,
    dt_ref: f64,
    seed_lo: u32,
    seed_hi: u32,
    out_fc_ptr: *mut f64,
) -> usize {
    if n == 0 || horizon == 0 || num_paths == 0 || !ptr_valid_mut(out_fc_ptr) {
        return 0;
    }
    let Some(base_len) = horizon.checked_mul(9).and_then(|x| x.checked_add(3)) else {
        return 0;
    };
    let Some(out_len) = checked_elem_count::<f64>(base_len, 1) else {
        return 0;
    };
    let seed = (seed_lo as u64) | ((seed_hi as u64) << 32);
    let dt = valid_dt(dt_ref);
    let Some(candles) = read_ohlcv6(in_ohlcv_ptr, n, dt) else {
        return 0;
    };
    let fc = forecast_mc(&candles, horizon, num_paths, dt, seed);
    let out = slice::from_raw_parts_mut(out_fc_ptr, out_len);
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
    horizon
}

#[no_mangle]
pub unsafe extern "C" fn wasm_panel3d_cov(
    panel_ohlcv_ptr: *const f64,
    num_assets: usize,
    num_bars: usize,
    out_corr_ptr: *mut f64,
    out_vols_ptr: *mut f64,
) -> f64 {
    if num_assets == 0
        || num_bars == 0
        || !ptr_valid_const(panel_ohlcv_ptr)
        || (!out_corr_ptr.is_null() && !ptr_valid_mut(out_corr_ptr))
        || (!out_vols_ptr.is_null() && !ptr_valid_mut(out_vols_ptr))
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
        let Some(bars) = read_ohlcv6(panel_ohlcv_ptr.add(a * stride), num_bars, 60.0) else {
            return -1.0;
        };
        assets.push(bars);
    }
    let s = ledoit_wolf_cov(&assets);
    if !out_corr_ptr.is_null() {
        slice::from_raw_parts_mut(out_corr_ptr, corr_len).copy_from_slice(&s.corr);
    }
    if !out_vols_ptr.is_null() {
        slice::from_raw_parts_mut(out_vols_ptr, num_assets).copy_from_slice(&s.vols);
    }
    s.shrinkage_intensity
}

#[no_mangle]
pub unsafe extern "C" fn wasm_unpack_token_info(
    token_lo: u32,
    token_hi: u32,
    sigma: f64,
    tier: u8,
    out_cb_ptr: *mut f64,
) {
    if !ptr_valid_mut(out_cb_ptr) {
        return;
    }
    let s = if sigma.is_finite() && sigma > 0.0 {
        sigma
    } else {
        SIGMA_INIT
    };
    let tok = KToken64((token_lo as u64) | ((token_hi as u64) << 32));
    let cb = tok.unpack_prefix(s, Tier::from_u8(tier));
    let out = slice::from_raw_parts_mut(out_cb_ptr, 8);
    out[0] = cb.g;
    out[1] = cb.b;
    out[2] = cb.u;
    out[3] = cb.d;
    out[4] = cb.dv;
    out[5] = cb.psi;
    out[6] = cb.dt_log;
    out[7] = cb.ofi;
}

/// Evaluates reconstruction fidelity and writes 8 metrics. Returns `1` on success, `0` on error.
#[no_mangle]
pub unsafe extern "C" fn wasm_evaluate_fidelity(
    n: usize,
    ref_ohlcv_ptr: *const f64,
    rec_ohlcv_ptr: *const f64,
    out_report_ptr: *mut f64,
) -> usize {
    if n == 0 || !ptr_valid_mut(out_report_ptr) {
        return 0;
    }
    let Some(r) = read_ohlcv6(ref_ohlcv_ptr, n, 60.0) else {
        return 0;
    };
    let Some(h) = read_ohlcv6(rec_ohlcv_ptr, n, 60.0) else {
        return 0;
    };
    let rep = evaluate_fidelity(&r, &h);
    let out = slice::from_raw_parts_mut(out_report_ptr, 8);
    out[0] = rep.rmse_bps;
    out[1] = rep.mae_bps;
    out[2] = rep.mse_bps2;
    out[3] = rep.p999_err_bps;
    out[4] = rep.max_err_bps;
    out[5] = rep.gk_vol_err_pct;
    out[6] = rep.rs_vol_err_pct;
    out[7] = rep.arbitrage_violation_rate;
    1
}
