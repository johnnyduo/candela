//! Worldwide competitor tokenizer baselines for controlled empirical comparison:
//!
//! 0. `Kronos-style 20-bit BSQ` (Shi et al., arXiv:2508.02739; Zhao et al., ICLR 2025)
//! 1. `Chronos-style Mean-Scaled Uniform Binning` (Ansari et al., TMLR 2024; 4096 bins/channel)
//! 2. `FSQ (Finite Scalar Quantization)` (Mentzer et al., ICLR 2024; [8, 5, 5, 5] = 1,000 levels)
//! 3. `RevIN + 8-bit Linear Patch Quantization` (TimesFM/Moirai/PatchTST-style patch baseline)
//! 4. `Kronos-style 20-bit BSQ + Post-hoc OHLC Repair` (clamped high/low ordering)
//! 5. `KiT-style 5D Log-Ratio Anatomy` (Zhang & Li, arXiv:2609.34507; 8b/channel = 40b, ±5σ linear)
//! 6. `Linear Canonical 64-bit Ablation` (same 64b layout & closed-loop state as TCS-1 T2, ±5σ linear)

use crate::bsq_baseline::bsq_roundtrip;
use crate::canonical::{from_canonical_log, to_canonical, Candle, CanonicalBar};
use crate::compand::{dequantize_signed, dequantize_unsigned, quantize_signed, quantize_unsigned};
use crate::lattice::{BITS_B, BITS_D, BITS_DT, BITS_DV, BITS_G, BITS_OFI, BITS_PSI, BITS_U};
use crate::volatility::{CausalState, SIGMA_INIT};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum CompetitorKind {
    KronosBsq20 = 0,
    ChronosBin4096 = 1,
    Fsq1000 = 2,
    PatchRevIn8 = 3,
    KronosBsq20Repaired = 4,
    KitLogRatioInt8 = 5,
    LinearCanonical64 = 6,
}

impl CompetitorKind {
    pub fn from_u8(v: u8) -> Self {
        match v {
            0 => Self::KronosBsq20,
            1 => Self::ChronosBin4096,
            2 => Self::Fsq1000,
            3 => Self::PatchRevIn8,
            4 => Self::KronosBsq20Repaired,
            5 => Self::KitLogRatioInt8,
            6 => Self::LinearCanonical64,
            _ => Self::PatchRevIn8,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::KronosBsq20 => "kronos_bsq_20b",
            Self::ChronosBin4096 => "chronos_bin_4096",
            Self::Fsq1000 => "fsq_8555",
            Self::PatchRevIn8 => "patch_revin_8b",
            Self::KronosBsq20Repaired => "kronos_bsq_20b_repaired",
            Self::KitLogRatioInt8 => "kit_logratio_40b",
            Self::LinearCanonical64 => "linear_canon_64b",
        }
    }

    pub fn bits_per_bar(self) -> u32 {
        match self {
            Self::KronosBsq20 => 20,
            Self::ChronosBin4096 => 48, // 4 OHLC channels * 12 bits (4096 bins each)
            Self::Fsq1000 => 10,        // ~log2(8*5*5*5) = 9.97 bits/bar
            Self::PatchRevIn8 => 32,    // 4 OHLC channels * 8 bits per RevIN patch coeff
            Self::KronosBsq20Repaired => 20,
            Self::KitLogRatioInt8 => 40, // 5 anatomy channels (g,b,u,d,dv) * 8 bits
            Self::LinearCanonical64 => 64,
        }
    }
}

/// Dispatch any competitor tokenizer baseline round-trip.
pub fn competitor_roundtrip(candles: &[Candle], kind: CompetitorKind, window: usize) -> Vec<Candle> {
    match kind {
        CompetitorKind::KronosBsq20 => bsq_roundtrip(candles, window).0,
        CompetitorKind::ChronosBin4096 => chronos_bin_roundtrip(candles, 4096, 15.0, window),
        CompetitorKind::Fsq1000 => fsq_roundtrip(candles, window),
        CompetitorKind::PatchRevIn8 => patch_revin_roundtrip(candles, 16, window),
        CompetitorKind::KronosBsq20Repaired => bsq_repaired_roundtrip(candles, window),
        CompetitorKind::KitLogRatioInt8 => kit_logratio_roundtrip(candles, SIGMA_INIT, 60.0),
        CompetitorKind::LinearCanonical64 => linear_canonical_64_roundtrip(candles, SIGMA_INIT, 60.0),
    }
}

/// Mean-absolute scaling + independent uniform scalar binning (Chronos-style proxy).
/// Scaling by mean(|x|) (non-centered) yields coarse bins on high-price-level assets;
/// sharing one `scale_p` across O/H/L/C keeps quantization monotone (0% arbitrage violations).
pub fn chronos_bin_roundtrip(candles: &[Candle], num_bins: usize, bound: f64, window: usize) -> Vec<Candle> {
    let n = candles.len();
    if n == 0 {
        return Vec::new();
    }
    let w = window.max(8);
    let bins = num_bins.max(4) as f64;
    let step = (2.0 * bound) / (bins - 1.0);
    let mut out = Vec::with_capacity(n);

    for i in 0..n {
        let start = i.saturating_sub(w - 1);
        let end = i + 1;
        let cnt = (end - start).max(1) as f64;

        let mut mean_abs_p = 0.0;
        let mut mean_abs_v = 0.0;
        for c in &candles[start..end] {
            let s = c.sanitize();
            mean_abs_p += 0.25 * (s.open.abs() + s.high.abs() + s.low.abs() + s.close.abs());
            mean_abs_v += s.volume.abs();
        }
        // Standard Chronos scales by mean(|x|); here scaled to 15-unit window
        let scale_p = (mean_abs_p / cnt).max(1e-6);
        let scale_v = (mean_abs_v / cnt).max(1e-6);

        let cur = candles[i].sanitize();
        let quant = |val: f64, sc: f64| -> f64 {
            let z = (val / sc).clamp(-bound, bound);
            let q = ((z + bound) / step).round().clamp(0.0, bins - 1.0);
            let z_hat = q * step - bound;
            (z_hat * sc).max(1e-12)
        };

        let open = quant(cur.open, scale_p);
        let high = quant(cur.high, scale_p);
        let low = quant(cur.low, scale_p);
        let close = quant(cur.close, scale_p);
        let volume = quant(cur.volume, scale_v).max(0.0);
        let amount = volume * 0.5 * (open + close);
        out.push(Candle::with_meta(open, high, low, close, volume, amount, cur.duration_secs, cur.ofi));
    }
    out
}

/// Finite Scalar Quantization proxy (Mentzer et al., ICLR 2024):
/// strictly causal rolling z-score -> `tanh` bounding onto uniform cell centers
/// with levels `[8, 5, 5, 5]` (1,000 discrete states, singularity-free inverse).
pub fn fsq_roundtrip(candles: &[Candle], window: usize) -> Vec<Candle> {
    let n = candles.len();
    if n == 0 {
        return Vec::new();
    }
    let w = window.max(8);
    let levels = [8.0f64, 5.0, 5.0, 5.0];
    let mut out = Vec::with_capacity(n);

    for i in 0..n {
        let start = i.saturating_sub(w - 1);
        let end = i + 1;
        let cnt = (end - start).max(1) as f64;
        let mut mean = [0.0f64; 4];
        for c in &candles[start..end] {
            let s = c.sanitize();
            mean[0] += s.open;
            mean[1] += s.high;
            mean[2] += s.low;
            mean[3] += s.close;
        }
        for m in &mut mean {
            *m /= cnt;
        }
        let mut std = [0.0f64; 4];
        for c in &candles[start..end] {
            let s = c.sanitize();
            let vals = [s.open, s.high, s.low, s.close];
            for k in 0..4 {
                let d = vals[k] - mean[k];
                std[k] += d * d;
            }
        }
        for k in 0..4 {
            std[k] = (std[k] / cnt).sqrt().max(1e-6);
        }

        let cur = candles[i].sanitize();
        let vals = [cur.open, cur.high, cur.low, cur.close];
        let mut rec = [0.0f64; 4];
        for k in 0..4 {
            let z = ((vals[k] - mean[k]) / std[k]).clamp(-6.0, 6.0);
            let l = levels[k];
            // Map tanh(z / 2) in (-1, 1) onto L uniform cell centers (all 8/5/5/5 levels reachable, no boundary singularity)
            let t = (z * 0.5).tanh();
            let idx = ((t + 1.0) * 0.5 * l).floor().clamp(0.0, l - 1.0);
            let t_hat = (2.0 * idx + 1.0 - l) / l;
            let z_hat = 2.0 * t_hat.atanh();
            rec[k] = (z_hat * std[k] + mean[k]).max(1e-12);
        }
        out.push(Candle::with_meta(rec[0], rec[1], rec[2], rec[3], cur.volume, cur.amount, cur.duration_secs, cur.ofi));
    }
    out
}

/// RevIN instance normalization + 8-bit uniform scalar quantization per 16-bar chunk
/// (non-causal within each chunk; volume/amount passed through unquantized).
pub fn patch_revin_roundtrip(candles: &[Candle], patch_len: usize, window: usize) -> Vec<Candle> {
    let n = candles.len();
    if n == 0 {
        return Vec::new();
    }
    let _ = window;
    let plen = patch_len.max(4);
    let mut out = Vec::with_capacity(n);

    for chunk in candles.chunks(plen) {
        let m = chunk.len() as f64;
        let mut mean = [0.0f64; 4];
        for c in chunk {
            let s = c.sanitize();
            mean[0] += s.open;
            mean[1] += s.high;
            mean[2] += s.low;
            mean[3] += s.close;
        }
        for v in &mut mean {
            *v /= m;
        }
        let mut std = [0.0f64; 4];
        for c in chunk {
            let s = c.sanitize();
            let vals = [s.open, s.high, s.low, s.close];
            for k in 0..4 {
                let d = vals[k] - mean[k];
                std[k] += d * d;
            }
        }
        for k in 0..4 {
            std[k] = (std[k] / m).sqrt().max(1e-6);
        }

        // Quantize each normalized point to 8-bit clipped [-3.5, +3.5] (RevIN patch token)
        let clip = 3.5;
        let levels = 255.0;
        let step = (2.0 * clip) / levels;
        for c in chunk {
            let s = c.sanitize();
            let vals = [s.open, s.high, s.low, s.close];
            let mut rec = [0.0f64; 4];
            for k in 0..4 {
                let z = ((vals[k] - mean[k]) / std[k]).clamp(-clip, clip);
                let q = ((z + clip) / step).round().clamp(0.0, levels);
                let z_hat = q * step - clip;
                rec[k] = (z_hat * std[k] + mean[k]).max(1e-12);
            }
            out.push(Candle::with_meta(rec[0], rec[1], rec[2], rec[3], s.volume, s.amount, s.duration_secs, s.ofi));
        }
    }
    out
}

/// Kronos-style 20-bit BSQ followed by post-hoc OHLC ordering repair (`high = max`, `low = min`).
/// Isolates how much geometric error persists even after clamping inverted wicks.
pub fn bsq_repaired_roundtrip(candles: &[Candle], window: usize) -> Vec<Candle> {
    let (mut rec, _) = bsq_roundtrip(candles, window);
    for c in &mut rec {
        let o = if c.open.is_finite() && c.open > 1e-12 { c.open } else { 1.0 };
        let cl = if c.close.is_finite() && c.close > 1e-12 { c.close } else { o };
        let hi_raw = if c.high.is_finite() && c.high > 1e-12 { c.high } else { o.max(cl) };
        let lo_raw = if c.low.is_finite() && c.low > 1e-12 { c.low } else { o.min(cl) };
        c.open = o;
        c.close = cl;
        c.high = o.max(cl).max(hi_raw).max(lo_raw);
        c.low = o.min(cl).min(hi_raw).min(lo_raw).max(1e-12);
    }
    rec
}

/// KiT-style 5D log-ratio anatomy `(g, b, u, d, dv)` normalized by trailing volatility
/// with uniform 8-bit linear quantization clipped at `±5σ` (`40 bits/bar`).
pub fn kit_logratio_roundtrip(candles: &[Candle], anchor_sigma: f64, dt_ref: f64) -> Vec<Candle> {
    if candles.is_empty() {
        return Vec::new();
    }
    let first = candles[0].sanitize();
    let mut state = CausalState::new(first.open, anchor_sigma, first.volume.max(1.0));
    let mut out = Vec::with_capacity(candles.len());
    let clip_p = 5.0;
    let clip_v = 5.0;
    for raw in candles {
        let cb = to_canonical(raw, state.prev_close(), state.vol_baseline(), dt_ref);
        let s = state.sigma.max(1e-12);
        let qg = quantize_signed((cb.g / s / clip_p).clamp(-1.0, 1.0), 8);
        let qb = quantize_signed((cb.b / s / clip_p).clamp(-1.0, 1.0), 8);
        let qu = quantize_unsigned((cb.u / s / clip_p).clamp(0.0, 1.0), 8);
        let qd = quantize_unsigned((cb.d / s / clip_p).clamp(0.0, 1.0), 8);
        let qdv = quantize_signed((cb.dv / clip_v).clamp(-1.0, 1.0), 8);
        let cb_hat = CanonicalBar {
            g: dequantize_signed(qg, 8) * clip_p * s,
            b: dequantize_signed(qb, 8) * clip_p * s,
            u: dequantize_unsigned(qu, 8) * clip_p * s,
            d: dequantize_unsigned(qd, 8) * clip_p * s,
            dv: dequantize_signed(qdv, 8) * clip_v,
            psi: 0.5,
            dt_log: 0.0,
            ofi: 0.0,
        };
        let (rec, _, _) = from_canonical_log(&cb_hat, state.log_close, state.log_vol, dt_ref);
        out.push(rec);
        state.update(&cb_hat);
    }
    out
}

/// Controlled 64-bit ablation: identical channel bit allocation and closed-loop causal state
/// as TCS-1 `T2`, replacing `asinh` (`±60σ`) companding with linear `±5σ` clipping.
pub fn linear_canonical_64_roundtrip(candles: &[Candle], anchor_sigma: f64, dt_ref: f64) -> Vec<Candle> {
    if candles.is_empty() {
        return Vec::new();
    }
    let first = candles[0].sanitize();
    let mut state = CausalState::new(first.open, anchor_sigma, first.volume.max(1.0));
    let mut out = Vec::with_capacity(candles.len());
    let clip_p = 5.0;
    let clip_v = 5.0;
    for raw in candles {
        let cb = to_canonical(raw, state.prev_close(), state.vol_baseline(), dt_ref);
        let s = state.sigma.max(1e-12);
        let qb = quantize_signed((cb.b / s / clip_p).clamp(-1.0, 1.0), BITS_B);
        let qg = quantize_signed((cb.g / s / clip_p).clamp(-1.0, 1.0), BITS_G);
        let qu = quantize_unsigned((cb.u / s / clip_p).clamp(0.0, 1.0), BITS_U);
        let qd = quantize_unsigned((cb.d / s / clip_p).clamp(0.0, 1.0), BITS_D);
        let qdv = quantize_signed((cb.dv / clip_v).clamp(-1.0, 1.0), BITS_DV);
        let qpsi = quantize_unsigned(cb.psi.clamp(0.0, 1.0), BITS_PSI);
        let qdt = quantize_signed((cb.dt_log / clip_v).clamp(-1.0, 1.0), BITS_DT);
        let qofi = quantize_signed(cb.ofi.clamp(-1.0, 1.0), BITS_OFI);
        let cb_hat = CanonicalBar {
            g: dequantize_signed(qg, BITS_G) * clip_p * s,
            b: dequantize_signed(qb, BITS_B) * clip_p * s,
            u: dequantize_unsigned(qu, BITS_U) * clip_p * s,
            d: dequantize_unsigned(qd, BITS_D) * clip_p * s,
            dv: dequantize_signed(qdv, BITS_DV) * clip_v,
            psi: dequantize_unsigned(qpsi, BITS_PSI),
            dt_log: dequantize_signed(qdt, BITS_DT) * clip_v,
            ofi: dequantize_signed(qofi, BITS_OFI),
        };
        let (rec, _, _) = from_canonical_log(&cb_hat, state.log_close, state.log_vol, dt_ref);
        out.push(rec);
        state.update(&cb_hat);
    }
    out
}
