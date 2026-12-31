//! `tokcandle-core` — TCS-1 Canonical Arbitrage-Free Multi-Resolution Financial
//! Chart Tokenization Standard (1D / 2D / 3D / 4D, 12 Chart Types, Zero Dependencies).

pub mod adapters;
pub mod baselines;
pub mod bsq_baseline;
pub mod canonical;
pub mod charts;
pub mod compand;
pub mod forecast;
pub mod kbin;
pub mod lattice;
pub mod matrix;
pub mod monoid;
pub mod stream;
pub mod synth;
pub mod tensor;
pub mod volatility;

pub use adapters::{export_chart_json, ChartLibFormat};
pub use baselines::{
    bsq_repaired_roundtrip, chronos_bin_roundtrip, competitor_roundtrip, fsq_roundtrip,
    kit_logratio_roundtrip, linear_canonical_64_roundtrip, patch_revin_roundtrip, CompetitorKind,
};
pub use bsq_baseline::{bsq_roundtrip, BsqStream};
pub use canonical::{
    canonical_range, from_canonical, from_canonical_log, to_canonical, CanonicalBar, Candle,
    VOLUME_EPS,
};
pub use charts::{
    convert_chart, to_footprint_bars, to_imbalance_bars, to_line_break, ChartType,
};
pub use compand::{
    asinh_compand_signed, asinh_compand_unsigned, asinh_inv_signed, asinh_inv_unsigned,
    gray_decode, gray_encode, gray_prefix_midpoint,
};
pub use forecast::{forecast_mc, ForecastResult};
pub use kbin::{
    decode_kbin, deserialize_kbin, encode_kbin, serialize_kbin, KBIN_HEADER_LEN, KBIN_MAGIC,
};
pub use lattice::{
    decode_prefix_standalone, decode_stream, encode_stream, AnchorCheckpoint, EncodedStream,
    KToken64, LosslessResidual, Tier,
};
pub use matrix::{
    default_strategy_grid, run_backtest_sweep, run_backtest_sweep_parallel, strategy_equity_curve,
    BacktestMetrics, CandleColumns, StrategyKind, StrategySpec, TokenTransitionMatrix,
};
pub use monoid::{
    aggregate_candles_monoid, compose_canonical, compose_elem, CanonicalElem, CanonicalSegmentTree,
};
pub use stream::{StreamingDecoder, StreamingEncoder};
pub use synth::{generate_regime, MarketRegime};
pub use tensor::{cholesky_lower, decode_1d, encode_1d, ledoit_wolf_cov, CovarianceSummary, Panel3D, Tensor4D};
pub use volatility::{
    bar_variance_proxy, garman_klass_var, parkinson_var, rogers_satchell_var,
    rolling_rogers_satchell_vol, yang_zhang_var, CausalState, SIGMA_INIT,
};

pub const TCS_VERSION: &str = "1.1.0";

/// Error summary statistics comparing reconstructed vs reference candles.
#[derive(Clone, Copy, Debug, Default)]
pub struct FidelityReport {
    pub rmse_bps: f64,
    pub mae_bps: f64,
    pub mse_bps2: f64,
    pub p999_err_bps: f64,
    pub max_err_bps: f64,
    pub gk_vol_err_pct: f64,
    pub rs_vol_err_pct: f64,
    pub arbitrage_violation_rate: f64,
}

/// Evaluate reconstruction fidelity, volatility estimator error, and arbitrage violations.
pub fn evaluate_fidelity(reference: &[Candle], recon: &[Candle]) -> FidelityReport {
    let n = reference.len().min(recon.len());
    if n == 0 {
        return FidelityReport::default();
    }

    let mut errs = Vec::with_capacity(n * 4);
    let mut sum_sq = 0.0;
    let mut sum_abs = 0.0;
    let mut arb_viols = 0usize;

    let mut gk_ref_sum = 0.0;
    let mut gk_rec_sum = 0.0;
    let mut rs_ref_sum = 0.0;
    let mut rs_rec_sum = 0.0;

    for i in 0..n {
        let r = &reference[i];
        let h = &recon[i];
        if !h.is_arbitrage_free() {
            arb_viols += 1;
        }
        let pc = if i > 0 { reference[i - 1].close } else { r.open };
        let cb_r = to_canonical(r, pc, r.volume.max(1.0), 60.0);
        let cb_h = to_canonical(&h.sanitize(), pc, r.volume.max(1.0), 60.0);

        gk_ref_sum += garman_klass_var(&cb_r).max(0.0);
        gk_rec_sum += garman_klass_var(&cb_h).max(0.0);
        rs_ref_sum += rogers_satchell_var(&cb_r).max(0.0);
        rs_rec_sum += rogers_satchell_var(&cb_h).max(0.0);

        for (rv, hv) in [(r.open, h.open), (r.high, h.high), (r.low, h.low), (r.close, h.close)] {
            let e_bps = ((hv.max(1e-30) / rv.max(1e-30)).ln().abs()) * 10_000.0;
            errs.push(e_bps);
            sum_abs += e_bps;
            sum_sq += e_bps * e_bps;
        }
    }

    errs.sort_by(|a, b| a.partial_cmp(b).unwrap_or(core::cmp::Ordering::Equal));
    let m = errs.len() as f64;
    let mse = sum_sq / m;
    let rmse = mse.sqrt();
    let mae = sum_abs / m;
    let p999 = errs[((errs.len() - 1) as f64 * 0.999).round() as usize];
    let max_e = *errs.last().unwrap_or(&0.0);

    let gk_r_vol = (gk_ref_sum / n as f64).sqrt();
    let gk_h_vol = (gk_rec_sum / n as f64).sqrt();
    let rs_r_vol = (rs_ref_sum / n as f64).sqrt();
    let rs_h_vol = (rs_rec_sum / n as f64).sqrt();

    let gk_vol_err_pct = if gk_r_vol > 1e-12 {
        ((gk_h_vol - gk_r_vol).abs() / gk_r_vol) * 100.0
    } else {
        0.0
    };
    let rs_vol_err_pct = if rs_r_vol > 1e-12 {
        ((rs_h_vol - rs_r_vol).abs() / rs_r_vol) * 100.0
    } else {
        0.0
    };

    FidelityReport {
        rmse_bps: rmse,
        mae_bps: mae,
        mse_bps2: mse,
        p999_err_bps: p999,
        max_err_bps: max_e,
        gk_vol_err_pct,
        rs_vol_err_pct,
        arbitrage_violation_rate: arb_viols as f64 / n as f64,
    }
}

/// Comprehensive quantitative-finance evaluation metrics for apples-to-apples
/// comparison across candlestick and time-series tokenizers.
#[derive(Clone, Copy, Debug, Default)]
pub struct ExpertMetrics {
    pub rmse_bps: f64,
    pub mae_bps: f64,
    pub p99_err_bps: f64,
    pub p999_err_bps: f64,
    pub max_err_bps: f64,
    /// Pearson correlation of close-to-close log returns (`r_t` vs `r_hat_t`).
    pub log_ret_corr: f64,
    /// Signal-to-Quantization-Noise Ratio in dB on close-to-close log returns (capped at 120 dB).
    pub sqnr_db: f64,
    pub parkinson_vol_err_pct: f64,
    pub gk_vol_err_pct: f64,
    pub rs_vol_err_pct: f64,
    pub yz_vol_err_pct: f64,
    /// RMSE of `ln(1 + V_t)`.
    pub vol_log_rmse: f64,
    /// Mean absolute log-error of bar VWAP (`amount / volume`) in bps.
    pub vwap_err_bps: f64,
    pub arbitrage_violation_rate: f64,
}

/// Compute all expert financial & signal-processing metrics comparing `recon` to `reference`.
pub fn evaluate_expert_metrics(reference: &[Candle], recon: &[Candle]) -> ExpertMetrics {
    let n = reference.len().min(recon.len());
    if n == 0 {
        return ExpertMetrics::default();
    }

    let mut errs = Vec::with_capacity(n * 4);
    let mut sum_sq = 0.0;
    let mut sum_abs = 0.0;
    let mut arb_viols = 0usize;

    let mut p_ref = 0.0;
    let mut p_rec = 0.0;
    let mut gk_ref = 0.0;
    let mut gk_rec = 0.0;
    let mut rs_ref = 0.0;
    let mut rs_rec = 0.0;
    let mut cb_refs = Vec::with_capacity(n);
    let mut cb_recs = Vec::with_capacity(n);

    let mut vol_sq = 0.0;
    let mut vwap_abs = 0.0;
    let mut vwap_cnt = 0usize;

    for i in 0..n {
        let r = &reference[i];
        let h = &recon[i];
        if !h.is_arbitrage_free() {
            arb_viols += 1;
        }
        let pc_r = if i > 0 { reference[i - 1].close } else { r.open };
        let pc_h = if i > 0 { recon[i - 1].close } else { h.open };
        let cb_r = to_canonical(r, pc_r, r.volume.max(1.0), 60.0);
        let cb_h = to_canonical(&h.sanitize(), pc_h.max(1e-30), r.volume.max(1.0), 60.0);

        let pv_r = parkinson_var(&cb_r).max(0.0);
        let pv_h = parkinson_var(&cb_h).max(0.0);
        let gv_r = garman_klass_var(&cb_r).max(0.0);
        let gv_h = garman_klass_var(&cb_h).max(0.0);
        let rv_r = rogers_satchell_var(&cb_r).max(0.0);
        let rv_h = rogers_satchell_var(&cb_h).max(0.0);
        p_ref += pv_r;
        p_rec += pv_h;
        gk_ref += gv_r;
        gk_rec += gv_h;
        rs_ref += rv_r;
        rs_rec += rv_h;

        cb_refs.push(cb_r);
        cb_recs.push(cb_h);

        let dv_err = (1.0 + r.volume.max(0.0)).ln() - (1.0 + h.volume.max(0.0)).ln();
        vol_sq += dv_err * dv_err;

        if r.volume > 0.0 && r.amount > 0.0 && h.volume > 0.0 && h.amount > 0.0 {
            let vw_r = (r.amount / r.volume).max(1e-30);
            let vw_h = (h.amount / h.volume).max(1e-30);
            vwap_abs += (vw_h / vw_r).ln().abs() * 10_000.0;
            vwap_cnt += 1;
        }

        for (rv, hv) in [(r.open, h.open), (r.high, h.high), (r.low, h.low), (r.close, h.close)] {
            let e_bps = ((hv.max(1e-30) / rv.max(1e-30)).ln().abs()) * 10_000.0;
            errs.push(e_bps);
            sum_abs += e_bps;
            sum_sq += e_bps * e_bps;
        }
    }

    errs.sort_by(|a, b| a.partial_cmp(b).unwrap_or(core::cmp::Ordering::Equal));
    let m = errs.len() as f64;
    let mse = sum_sq / m;
    let rmse_bps = mse.sqrt();
    let mae_bps = sum_abs / m;
    let p99_err_bps = errs[((errs.len() - 1) as f64 * 0.99).round() as usize];
    let p999_err_bps = errs[((errs.len() - 1) as f64 * 0.999).round() as usize];
    let max_err_bps = *errs.last().unwrap_or(&0.0);

    // Close-to-close log return correlation & SQNR (dB)
    let mut r_sig = Vec::with_capacity(n.saturating_sub(1));
    let mut r_rec = Vec::with_capacity(n.saturating_sub(1));
    let mut sig_pow = 0.0;
    let mut noise_pow = 0.0;
    for i in 1..n {
        let rr = (reference[i].close.max(1e-30) / reference[i - 1].close.max(1e-30)).ln();
        let rh = (recon[i].close.max(1e-30) / recon[i - 1].close.max(1e-30)).ln();
        let e = rr - rh;
        sig_pow += rr * rr;
        noise_pow += e * e;
        r_sig.push(rr);
        r_rec.push(rh);
    }
    let sqnr_db = if noise_pow <= 1e-24 {
        120.0
    } else if sig_pow <= 1e-24 {
        0.0
    } else {
        (10.0 * (sig_pow / noise_pow).log10()).clamp(-60.0, 120.0)
    };
    let log_ret_corr = if r_sig.len() >= 2 {
        let nf = r_sig.len() as f64;
        let mr = r_sig.iter().sum::<f64>() / nf;
        let mh = r_rec.iter().sum::<f64>() / nf;
        let (mut num, mut dr, mut dh) = (0.0, 0.0, 0.0);
        for (&a, &b) in r_sig.iter().zip(r_rec.iter()) {
            let da = a - mr;
            let db = b - mh;
            num += da * db;
            dr += da * da;
            dh += db * db;
        }
        let den = (dr * dh).sqrt();
        if den > 1e-24 { (num / den).clamp(-1.0, 1.0) } else { 0.0 }
    } else {
        0.0
    };

    let rel_vol_err = |v_ref: f64, v_rec: f64| -> f64 {
        let sr = (v_ref / n as f64).sqrt();
        let sh = (v_rec / n as f64).sqrt();
        if sr > 1e-12 { ((sh - sr).abs() / sr) * 100.0 } else { 0.0 }
    };
    let yz_ref = yang_zhang_var(&cb_refs).max(0.0).sqrt();
    let yz_rec = yang_zhang_var(&cb_recs).max(0.0).sqrt();
    let yz_vol_err_pct = if yz_ref > 1e-12 {
        ((yz_rec - yz_ref).abs() / yz_ref) * 100.0
    } else {
        0.0
    };

    ExpertMetrics {
        rmse_bps,
        mae_bps,
        p99_err_bps,
        p999_err_bps,
        max_err_bps,
        log_ret_corr,
        sqnr_db,
        parkinson_vol_err_pct: rel_vol_err(p_ref, p_rec),
        gk_vol_err_pct: rel_vol_err(gk_ref, gk_rec),
        rs_vol_err_pct: rel_vol_err(rs_ref, rs_rec),
        yz_vol_err_pct,
        vol_log_rmse: (vol_sq / n as f64).sqrt(),
        vwap_err_bps: if vwap_cnt > 0 { vwap_abs / vwap_cnt as f64 } else { 0.0 },
        arbitrage_violation_rate: arb_viols as f64 / n as f64,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn theorem1_zero_arbitrage_and_scale_invariance() {
        let mut x = 0x1234_5678_9ABC_DEF0u64;
        for _ in 0..100_000 {
            x = x.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            let tok = KToken64(x);
            let sigma = 0.0001 + ((x & 0xFFFF) as f64 / 65535.0) * 0.5;
            for tier in [Tier::T0, Tier::T1, Tier::T2] {
                let cb = tok.unpack_prefix(sigma, tier);
                let c = from_canonical(&cb, 100.0, 1000.0, 60.0);
                assert!(c.is_arbitrage_free());
            }
        }
        let base = generate_regime(200, MarketRegime::HestonMerton, 1.0, 42);
        let base_toks = encode_stream(&base, SIGMA_INIT, 60.0, 0, false).tokens;
        for scale in [1e-6_f64, 1e-3, 1.0, 1e3, 1e7] {
            let scaled: Vec<Candle> = base
                .iter()
                .map(|c| Candle::with_meta(c.open * scale, c.high * scale, c.low * scale, c.close * scale, c.volume, c.amount * scale, c.duration_secs, c.ofi))
                .collect();
            let toks = encode_stream(&scaled, SIGMA_INIT, 60.0, 0, false).tokens;
            assert_eq!(base_toks, toks);
        }
    }

    #[test]
    fn proposition1_exact_volatility_identities() {
        let bars = generate_regime(500, MarketRegime::HestonMerton, 250.0, 7);
        for i in 1..bars.len() {
            let b = &bars[i];
            let pc = bars[i - 1].close;
            let cb = to_canonical(b, pc, b.volume, 60.0);
            let rs_ohlc = (b.high / b.open).ln() * (b.high / b.close).ln()
                + (b.low / b.open).ln() * (b.low / b.close).ln();
            assert!((rs_ohlc - rogers_satchell_var(&cb)).abs() < 1e-12);
            let hl = (b.high / b.low).ln();
            let co = (b.close / b.open).ln();
            let gk_ohlc = 0.5 * hl * hl - (2.0 * core::f64::consts::LN_2 - 1.0) * co * co;
            assert!((gk_ohlc - garman_klass_var(&cb)).abs() < 1e-12);
        }
    }

    #[test]
    fn theorem2_flash_crash_preservation() {
        let bars = generate_regime(2000, MarketRegime::CryptoFlashCrash, 50_000.0, 123);
        let enc = encode_stream(&bars, SIGMA_INIT, 60.0, 0, false);
        let dec = decode_stream(&enc.tokens, enc.anchor_close, enc.anchor_sigma, enc.anchor_volume, 60.0, Tier::T2, &[]);
        let (bsq_dec, _) = bsq_roundtrip(&bars, 64);
        let tcs_rep = evaluate_fidelity(&bars, &dec);
        let bsq_rep = evaluate_fidelity(&bars, &bsq_dec);
        assert_eq!(tcs_rep.arbitrage_violation_rate, 0.0);
        assert!(tcs_rep.rmse_bps < bsq_rep.rmse_bps * 0.2);
    }

    #[test]
    fn theorem3_monotonic_tier_decay_and_lossless() {
        let bars = generate_regime(1000, MarketRegime::HestonMerton, 150.0, 99);
        let kbin = encode_kbin(&bars, ChartType::Ohlcv, SIGMA_INIT, 60.0, 256, true);
        let (_, d0) = decode_kbin(&kbin, Tier::T0, false).unwrap();
        let (_, d1) = decode_kbin(&kbin, Tier::T1, false).unwrap();
        let (_, d2) = decode_kbin(&kbin, Tier::T2, false).unwrap();
        let (_, dl) = decode_kbin(&kbin, Tier::T2, true).unwrap();
        let r0 = evaluate_fidelity(&bars, &d0);
        let r1 = evaluate_fidelity(&bars, &d1);
        let r2 = evaluate_fidelity(&bars, &d2);
        assert!(r0.rmse_bps > r1.rmse_bps && r1.rmse_bps > r2.rmse_bps);
        for (a, b) in bars.iter().zip(dl.iter()) {
            assert_eq!(a.open.to_bits(), b.open.to_bits());
            assert_eq!(a.close.to_bits(), b.close.to_bits());
        }
    }

    #[test]
    fn theorem4_all_12_charts_and_5_adapters() {
        let bars = generate_regime(600, MarketRegime::HestonMerton, 100.0, 17);
        for ct_id in 0u8..=11u8 {
            let ct = ChartType::from_u8(ct_id);
            let conv = convert_chart(&bars, ct, 0.0);
            assert!(!conv.is_empty(), "chart {ct:?} empty");
            let enc = encode_stream(&conv, SIGMA_INIT, 60.0, 128, false);
            let dec = decode_stream(&enc.tokens, enc.anchor_close, enc.anchor_sigma, enc.anchor_volume, 60.0, Tier::T2, &enc.checkpoints);
            assert_eq!(evaluate_fidelity(&conv, &dec).arbitrage_violation_rate, 0.0, "chart {ct:?}");
        }
        // Verify all 5 charting library JSON exporters
        for fmt in [
            ChartLibFormat::LightweightCharts,
            ChartLibFormat::ECharts,
            ChartLibFormat::Plotly,
            ChartLibFormat::UPlot,
            ChartLibFormat::Highcharts,
        ] {
            let j = export_chart_json(&bars[..5], fmt, 1700000000, 60);
            assert!(j.starts_with('[') || j.starts_with('{'));
            assert!(j.len() > 20);
        }
    }

    #[test]
    fn theorem5_long_horizon_sync_backtest_forecast() {
        let bars = generate_regime(5_000, MarketRegime::HestonMerton, 420.0, 2026);
        let enc = encode_stream(&bars, SIGMA_INIT, 60.0, 1024, false);
        let dec = decode_stream(&enc.tokens, enc.anchor_close, enc.anchor_sigma, enc.anchor_volume, 60.0, Tier::T2, &enc.checkpoints);
        assert_eq!(evaluate_fidelity(&bars, &dec).arbitrage_violation_rate, 0.0);

        let grid = default_strategy_grid(64, 2.0);
        let res_seq = run_backtest_sweep(&bars, &grid, 252.0);
        let res_par = run_backtest_sweep_parallel(&bars, &grid, 252.0, 4);
        assert_eq!(res_seq.len(), res_par.len());
        for (a, b) in res_seq.iter().zip(res_par.iter()) {
            assert_eq!(a.sharpe.to_bits(), b.sharpe.to_bits(), "parallel backtest must be bit-exact");
        }
    }

    #[test]
    fn theorem6_monoid_associativity_and_exact_rollup() {
        let bars = generate_regime(300, MarketRegime::GapHeavyEarnings, 180.0, 55);
        // Associativity check: (a ⊕ b) ⊕ c == a ⊕ (b ⊕ c)
        let a = CanonicalElem::from_candle(&bars[0], bars[0].open, 1.0, 60.0);
        let b = CanonicalElem::from_candle(&bars[1], bars[0].close, 1.0, 60.0);
        let c = CanonicalElem::from_candle(&bars[2], bars[1].close, 1.0, 60.0);
        let lhs = compose_elem(&compose_elem(&a, &b), &c);
        let rhs = compose_elem(&a, &compose_elem(&b, &c));
        assert!((lhs.bar.g - rhs.bar.g).abs() < 1e-12);
        assert!((lhs.bar.b - rhs.bar.b).abs() < 1e-12);
        assert!((lhs.bar.u - rhs.bar.u).abs() < 1e-12);
        assert!((lhs.bar.d - rhs.bar.d).abs() < 1e-12);

        // Exact equivalence to raw OHLC aggregation
        let agg = aggregate_candles_monoid(&bars, 5);
        let seg = CanonicalSegmentTree::build(&bars);
        for (ci, chunk) in bars.chunks(5).enumerate() {
            let raw_o = chunk[0].open;
            let raw_c = chunk.last().unwrap().close;
            let raw_h = chunk.iter().map(|x| x.high).fold(f64::NEG_INFINITY, f64::max);
            let raw_l = chunk.iter().map(|x| x.low).fold(f64::INFINITY, f64::min);
            assert!(((agg[ci].open / raw_o).ln()).abs() < 1e-12);
            assert!(((agg[ci].high / raw_h).ln()).abs() < 1e-12);
            assert!(((agg[ci].low / raw_l).ln()).abs() < 1e-12);
            assert!(((agg[ci].close / raw_c).ln()).abs() < 1e-12);
            assert!(agg[ci].is_arbitrage_free());

            let q = seg.query(ci * 5, (ci + 1) * 5).unwrap();
            assert!(((q.close / raw_c).ln()).abs() < 1e-12);
        }
    }

    #[test]
    fn theorem7_streaming_bit_exact_and_1d_4d_tensors() {
        let bars = generate_regime(512, MarketRegime::HestonMerton, 100.0, 88);
        let batch_enc = encode_stream(&bars, SIGMA_INIT, 60.0, 0, false);
        let mut s_enc = StreamingEncoder::new(SIGMA_INIT, 60.0);
        let stream_toks: Vec<KToken64> = bars.iter().map(|b| s_enc.push(b)).collect();
        assert_eq!(batch_enc.tokens, stream_toks, "streaming encode must be bit-exact with batch");

        let batch_dec = decode_stream(&batch_enc.tokens, batch_enc.anchor_close, batch_enc.anchor_sigma, batch_enc.anchor_volume, 60.0, Tier::T2, &[]);
        let (ac, asig, avol) = s_enc.anchor();
        let mut s_dec = StreamingDecoder::new(ac, asig, avol, 60.0, Tier::T2);
        for (i, tok) in stream_toks.iter().enumerate() {
            let dc = s_dec.push(*tok);
            assert_eq!(dc.close.to_bits(), batch_dec[i].close.to_bits());
        }

        // 1D
        let prices: Vec<f64> = bars.iter().map(|b| b.close).collect();
        let s1d = encode_1d(&prices, SIGMA_INIT);
        let d1d = decode_1d(&s1d, Tier::T2);
        assert_eq!(d1d.len(), prices.len());

        // 3D Ledoit-Wolf PSD covariance
        let assets: Vec<Vec<Candle>> = (0..4)
            .map(|k| generate_regime(300, MarketRegime::HestonMerton, 100.0 + k as f64 * 25.0, 100 + k as u64))
            .collect();
        let panel = Panel3D::encode(&assets, SIGMA_INIT, 60.0);
        let dec_p = panel.decode(Tier::T2);
        assert_eq!(dec_p.len(), 4);
        let cov = ledoit_wolf_cov(&assets);
        assert_eq!(cov.corr.len(), 16);
        assert!(cov.shrinkage_intensity >= 0.0 && cov.shrinkage_intensity <= 1.0);
        for i in 0..4 {
            assert!((cov.corr[i * 4 + i] - 1.0).abs() < 1e-12);
            assert!(cov.cholesky[i * 4 + i] > 0.0);
        }

        // 4D pyramid consistency
        let t4 = Tensor4D::build(&assets, &[1, 5, 15], SIGMA_INIT);
        let max_err = t4.verify_consistency(Tier::T2);
        assert!(max_err < 10.0, "4D pyramid inconsistency too high: {max_err} bps");
    }

    #[test]
    fn competitor_baselines_and_har_rv_forecast() {
        let bars = generate_regime(600, MarketRegime::CryptoFlashCrash, 40_000.0, 321);
        for kind in [
            CompetitorKind::KronosBsq20,
            CompetitorKind::ChronosBin4096,
            CompetitorKind::Fsq1000,
            CompetitorKind::PatchRevIn8,
        ] {
            let rec = competitor_roundtrip(&bars, kind, 64);
            assert_eq!(rec.len(), bars.len());
            let rep = evaluate_fidelity(&bars, &rec);
            assert!(rep.rmse_bps.is_finite());
        }

        let fc = forecast_mc(&bars, 16, 256, 60.0, 9);
        assert!(fc.p05[0] <= fc.p10[0] && fc.p10[0] <= fc.p25[0] && fc.p25[0] <= fc.median[0]);
        assert!(fc.median[0] <= fc.p75[0] && fc.p75[0] <= fc.p90[0] && fc.p90[0] <= fc.p95[0]);
        assert!(fc.cvar95_pct >= fc.var95_pct);
    }

    #[test]
    fn exact_doji_and_zero_wick_preserved() {
        let doji = Candle::new(100.0, 100.0, 100.0, 100.0, 500.0);
        let cb = to_canonical(&doji, 100.0, 500.0, 60.0);
        let tok = KToken64::pack_canonical(&cb, 0.01);
        let back = tok.unpack_prefix(0.01, Tier::T2);
        assert_eq!(back.b, 0.0);
        assert_eq!(back.g, 0.0);
        assert_eq!(back.u, 0.0);
        assert_eq!(back.d, 0.0);
    }

    #[test]
    fn edge_cases_empty_single_dirty_and_corrupt_kbin() {
        // Empty slices
        let empty: &[Candle] = &[];
        let enc_e = encode_stream(empty, SIGMA_INIT, 60.0, 128, true);
        assert!(enc_e.tokens.is_empty());
        assert!(enc_e.residuals.as_ref().unwrap().is_empty());
        assert!(decode_stream(&[], 100.0, SIGMA_INIT, 1.0, 60.0, Tier::T2, &[]).is_empty());
        assert!(aggregate_candles_monoid(empty, 5).is_empty());
        assert!(CanonicalSegmentTree::build(empty).query(0, 1).is_none());
        assert!(encode_1d(&[], SIGMA_INIT).tokens.is_empty());
        assert_eq!(ledoit_wolf_cov(&[]).num_assets, 0);
        assert_eq!(forecast_mc(empty, 4, 16, 60.0, 1).median.len(), 4);
        for ct_id in 0u8..=11u8 {
            assert!(convert_chart(empty, ChartType::from_u8(ct_id), 0.0).is_empty());
        }
        for kind in [
            CompetitorKind::KronosBsq20,
            CompetitorKind::ChronosBin4096,
            CompetitorKind::Fsq1000,
            CompetitorKind::PatchRevIn8,
        ] {
            assert!(competitor_roundtrip(empty, kind, 64).is_empty());
        }
        let kbin_e = encode_kbin(empty, ChartType::Ohlcv, SIGMA_INIT, 60.0, 64, true);
        let (_, dec_e) = decode_kbin(&kbin_e, Tier::T2, true).unwrap();
        assert!(dec_e.is_empty());

        // Single bar
        let single = vec![Candle::new(100.0, 102.0, 99.0, 101.0, 0.0)];
        let enc_1 = encode_stream(&single, SIGMA_INIT, 60.0, 128, false);
        let dec_1 = decode_stream(&enc_1.tokens, enc_1.anchor_close, enc_1.anchor_sigma, enc_1.anchor_volume, 60.0, Tier::T2, &[]);
        assert_eq!(dec_1.len(), 1);
        assert!(dec_1[0].is_arbitrage_free());
        let mut s_enc = StreamingEncoder::new(SIGMA_INIT, 60.0);
        let st1 = s_enc.push(&single[0]);
        assert_eq!(st1, enc_1.tokens[0]);
        let (ac, asig, avol) = s_enc.anchor();
        let mut s_dec = StreamingDecoder::new(ac, asig, avol, 60.0, Tier::T2);
        assert_eq!(s_dec.push(st1).close.to_bits(), dec_1[0].close.to_bits());
        assert_eq!(aggregate_candles_monoid(&single, 5).len(), 1);
        assert!(CanonicalSegmentTree::build(&single).query(0, 1).unwrap().is_arbitrage_free());
        for ct_id in 0u8..=11u8 {
            let conv = convert_chart(&single, ChartType::from_u8(ct_id), 0.0);
            assert!(!conv.is_empty());
            assert!(conv.iter().all(|c| c.is_arbitrage_free()));
        }

        // Dirty / adversarial inputs (NaN, Inf, negative, inverted high/low, zero volume)
        let dirty = vec![
            Candle::with_meta(f64::NAN, f64::INFINITY, f64::NEG_INFINITY, -5.0, -10.0, f64::NAN, -1.0, 9.0),
            Candle::with_meta(100.0, 90.0, 110.0, 105.0, 0.0, 0.0, 0.0, f64::NAN),
            Candle::with_meta(1e-18, 1e-18, 0.0, 0.0, 0.0, -1.0, f64::INFINITY, -5.0),
        ];
        let enc_d = encode_stream(&dirty, SIGMA_INIT, 60.0, 1, false);
        let dec_d = decode_stream(&enc_d.tokens, enc_d.anchor_close, enc_d.anchor_sigma, enc_d.anchor_volume, 60.0, Tier::T2, &enc_d.checkpoints);
        assert_eq!(dec_d.len(), dirty.len());
        assert!(dec_d.iter().all(|c| c.is_arbitrage_free()));

        // Flat constant-price series exercises HAR-RV ridge singular-matrix stability
        let flat = vec![Candle::new(100.0, 100.0, 100.0, 100.0, 1000.0); 100];
        let fc_flat = forecast_mc(&flat, 8, 64, 60.0, 7);
        assert!(fc_flat.median.iter().all(|v| v.is_finite() && *v > 0.0));
        assert!(fc_flat.var95_pct.is_finite() && fc_flat.cvar95_pct.is_finite());
        assert!(fc_flat.cvar95_pct >= fc_flat.var95_pct);

        // Extreme log-price overflow clamping in from_canonical_log
        let cb_ext = CanonicalBar {
            g: 25.0,
            b: 25.0,
            u: 25.0,
            d: 25.0,
            dv: 50.0,
            psi: f64::NAN,
            dt_log: f64::INFINITY,
            ofi: f64::NEG_INFINITY,
        };
        let (c_ext, lc_ext, _) = from_canonical_log(&cb_ext, 700.0, 0.0, 60.0);
        assert!(lc_ext.is_finite());
        assert!(c_ext.is_arbitrage_free());

        // Corrupt .kbin rejection (must return Err without panic/OOM)
        assert!(decode_kbin(&[0u8; 10], Tier::T2, false).is_err());
        let mut bad_magic = vec![0u8; KBIN_HEADER_LEN];
        bad_magic[0..4].copy_from_slice(b"NOPE");
        assert!(deserialize_kbin(&bad_magic).is_err());

        let mut bad_ver = kbin_e.clone();
        bad_ver[4] = 99;
        assert!(deserialize_kbin(&bad_ver).is_err());

        let mut huge_cnt = kbin_e.clone();
        huge_cnt[8..12].copy_from_slice(&u32::MAX.to_le_bytes());
        assert!(deserialize_kbin(&huge_cnt).is_err());

        let mut huge_ncp = kbin_e.clone();
        huge_ncp[48..52].copy_from_slice(&u32::MAX.to_le_bytes());
        assert!(deserialize_kbin(&huge_ncp).is_err());

        let mut nan_anc = kbin_e.clone();
        nan_anc[16..24].copy_from_slice(&f64::NAN.to_le_bytes());
        assert!(deserialize_kbin(&nan_anc).is_err());

        let kbin_lossless = encode_kbin(&single, ChartType::Ohlcv, SIGMA_INIT, 60.0, 0, true);
        let trunc = &kbin_lossless[..kbin_lossless.len() - 4];
        assert!(deserialize_kbin(trunc).is_err());
    }

    #[test]
    fn apples_to_apples_baselines_and_expert_metrics() {
        let bars = generate_regime(600, MarketRegime::CryptoFlashCrash, 50_000.0, 777);
        for kind in [
            CompetitorKind::KronosBsq20,
            CompetitorKind::ChronosBin4096,
            CompetitorKind::Fsq1000,
            CompetitorKind::PatchRevIn8,
            CompetitorKind::KronosBsq20Repaired,
            CompetitorKind::KitLogRatioInt8,
            CompetitorKind::LinearCanonical64,
        ] {
            let rec = competitor_roundtrip(&bars, kind, 64);
            assert_eq!(rec.len(), bars.len());
            let em = evaluate_expert_metrics(&bars, &rec);
            assert!(em.rmse_bps.is_finite());
            assert!(em.sqnr_db.is_finite());
            assert!(em.yz_vol_err_pct.is_finite());
            if matches!(
                kind,
                CompetitorKind::KronosBsq20Repaired
                    | CompetitorKind::KitLogRatioInt8
                    | CompetitorKind::LinearCanonical64
            ) {
                assert_eq!(em.arbitrage_violation_rate, 0.0, "{kind:?} must be arbitrage-free");
            }
        }
        let enc = encode_stream(&bars, SIGMA_INIT, 60.0, 0, false);
        let t2 = decode_stream(&enc.tokens, enc.anchor_close, enc.anchor_sigma, enc.anchor_volume, 60.0, Tier::T2, &[]);
        let em_t2 = evaluate_expert_metrics(&bars, &t2);
        let em_lin = evaluate_expert_metrics(&bars, &competitor_roundtrip(&bars, CompetitorKind::LinearCanonical64, 64));
        assert!(em_t2.rmse_bps < em_lin.rmse_bps, "asinh companding must beat ±5σ linear clipping on flash crash");
        assert!(em_t2.sqnr_db > 40.0);
        assert!(em_t2.log_ret_corr > 0.9999);
    }

    #[test]
    fn blind_referee_adversarial_counterexamples() {
        // 1. Theorem 7 SPD counterexample: 2 identical alternating assets (delta = 0, S rank 1)
        let mut alt = Vec::with_capacity(100);
        let mut p = 100.0;
        for k in 0..100 {
            let next = if k % 2 == 0 { p * 1.1 } else { p / 1.1 };
            alt.push(Candle::new(p, p.max(next), p.min(next), next, 100.0));
            p = next;
        }
        let cov = ledoit_wolf_cov(&[alt.clone(), alt.clone()]);
        // Verify exact L L^T == cov and strict SPD (both diagonal Cholesky entries > 0)
        assert!(cov.cholesky[0] > 0.0 && cov.cholesky[3] > 0.0);
        for i in 0..2 {
            for j in 0..2 {
                let mut dot = 0.0;
                for k in 0..=i.min(j) {
                    dot += cov.cholesky[i * 2 + k] * cov.cholesky[j * 2 + k];
                }
                assert!((dot - cov.cov[i * 2 + j]).abs() < 1e-11, "Cholesky L L^T mismatch at ({i},{j})");
            }
        }

        // 2. Theorem 6 monoid associativity on ALL fields including psi when V < 1.0
        let mk_elem = |b_ret: f64, psi: f64, vol: f64| CanonicalElem {
            bar: CanonicalBar { g: 0.0, b: b_ret, u: 0.02, d: 0.02, dv: 0.0, psi, dt_log: 0.0, ofi: 0.25 },
            volume: vol,
            amount: vol * 100.0,
            duration_secs: 60.0,
            ofi_num: 0.25 * vol.max(1.0),
            ofi_den: vol.max(1.0),
            is_identity: false,
        };
        let ea = mk_elem(0.1, 0.0, 0.5);
        let eb = mk_elem(-0.1, 0.5, 0.5);
        let ec = mk_elem(0.1, 1.0, 1.0);
        let lhs = compose_elem(&compose_elem(&ea, &eb), &ec);
        let rhs = compose_elem(&ea, &compose_elem(&eb, &ec));
        assert!((lhs.bar.g - rhs.bar.g).abs() < 1e-12);
        assert!((lhs.bar.b - rhs.bar.b).abs() < 1e-12);
        assert!((lhs.bar.u - rhs.bar.u).abs() < 1e-12);
        assert!((lhs.bar.d - rhs.bar.d).abs() < 1e-12);
        assert!((lhs.bar.psi - rhs.bar.psi).abs() < 1e-12, "psi must be strictly associative for V<1");
        assert_eq!(compose_elem(&CanonicalElem::identity(), &ea), ea);
        assert_eq!(compose_elem(&ea, &CanonicalElem::identity()), ea);

        // 3. NaN poisoning guards in CausalState, quantize_signed, and kbin checkpoints
        let st_nan = CausalState::new(f64::NAN, f64::NAN, f64::NAN);
        assert!(st_nan.log_close.is_finite() && st_nan.sigma.is_finite() && st_nan.log_vol.is_finite());
        assert_eq!(compand::quantize_signed(f64::NAN, 12), ((1u32 << 12) - 2) / 2);
        assert_eq!(compand::quantize_unsigned(f64::NAN, 10), 0);
        let mut kb = encode_kbin(&alt, ChartType::Ohlcv, SIGMA_INIT, 60.0, 32, false);
        // Corrupt first checkpoint sigma (header=56, bar_index+pad=8, log_close=8 -> offset 72)
        kb[72..80].copy_from_slice(&f64::NAN.to_le_bytes());
        assert!(deserialize_kbin(&kb).is_err());

        // 4. Empty-slice safety on every public chart converter & tick_bars(0)
        assert!(charts::to_renko(&[], 1.0).is_empty());
        assert!(charts::to_range_bars(&[], 1.0).is_empty());
        assert!(charts::to_kagi(&[], 0.01).is_empty());
        assert!(charts::to_point_and_figure(&[], 1.0, 3).is_empty());
        assert!(to_line_break(&[], 3).is_empty());
        assert!(to_imbalance_bars(&[], 3.5).is_empty());
        assert!(charts::to_tick_bars(&[], 0).is_empty());
        assert!(!charts::to_tick_bars(&alt, 0).is_empty());

        // 5. Imbalance bars no longer suffer runaway threshold blowup
        let synth = generate_regime(2000, MarketRegime::HestonMerton, 150.0, 42);
        let imb = to_imbalance_bars(&synth, 3.5);
        assert!(imb.len() >= 20, "expected adaptive imbalance bars, got only {}", imb.len());
        assert!(imb.iter().all(|c| c.is_arbitrage_free()));

        // 6. FSQ proxy has no atanh(0.9999) price-collapse singularity on 2.5-sigma bars
        let fsq_rec = competitor_roundtrip(&synth, CompetitorKind::Fsq1000, 64);
        assert!(fsq_rec.iter().all(|c| c.low > 1.0 && c.close > 1.0), "FSQ must not collapse to 1e-12");

        // 7. Backtest sweep reflects transaction costs in Sharpe and matches strategy_equity_curve
        let spec_zero = StrategySpec { kind: StrategyKind::VolScaledTrend, fast_window: 5, slow_window: 25, threshold: 1.0, cost_bps: 0.0 };
        let spec_cost = StrategySpec { cost_bps: 25.0, ..spec_zero };
        let m0 = run_backtest_sweep(&synth, &[spec_zero], 252.0)[0];
        let m25 = run_backtest_sweep(&synth, &[spec_cost], 252.0)[0];
        assert!(m25.sharpe < m0.sharpe, "transaction costs must reduce net Sharpe");
        let curve = strategy_equity_curve(&synth, spec_cost);
        assert!((curve[curve.len() - 1] - m25.final_equity).abs() < 1e-12, "equity curve must match sweep final_equity");
    }
}
