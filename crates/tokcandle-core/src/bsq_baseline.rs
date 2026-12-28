//! Faithful Kronos-style 20-bit Binary Spherical Quantization (BSQ) baseline
//! for controlled empirical comparison.
//!
//! Mirrors the published pipeline of Shi et al. (arXiv:2508.02739):
//! - Per-window z-score normalization of raw 6D OHLCVA vectors,
//! - Hard clipping at `[-5, +5]` standard deviations,
//! - Orthonormal projection onto the 20D unit hypersphere `S^{19}`,
//! - Binary spherical quantization into two 10-bit subtokens (`s1`, `s2`, 20 bits total),
//! - Linear inverse projection & denormalization (no structural arbitrage constraint).

use crate::canonical::Candle;

pub const BSQ_DIM: usize = 20;
pub const BSQ_CLIP: f64 = 5.0;
pub const BSQ_FEAT: usize = 6;

/// Encoded Kronos-style 20-bit BSQ stream.
#[derive(Clone, Debug)]
pub struct BsqStream {
    pub s1: Vec<u16>, // 10-bit coarse subtoken
    pub s2: Vec<u16>, // 10-bit fine subtoken
    pub means: Vec<[f64; BSQ_FEAT]>,
    pub stds: Vec<[f64; BSQ_FEAT]>,
    pub scales: Vec<f64>,
    pub window: usize,
}

/// Deterministic orthonormalized 20x6 projection matrix (Gram-Schmidt columns).
fn build_projection_matrix() -> [[f64; BSQ_FEAT]; BSQ_DIM] {
    let mut raw = [[0.0f64; BSQ_FEAT]; BSQ_DIM];
    let mut seed = 0xB502_0020_2508_0273u64;
    for r in 0..BSQ_DIM {
        for c in 0..BSQ_FEAT {
            seed = seed.wrapping_add(0x9E37_79B9_7F4A_7C15);
            let mut z = seed;
            z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
            z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
            z ^= z >> 31;
            let u = ((z >> 11) as f64) * (1.0 / ((1u64 << 53) as f64));
            raw[r][c] = u * 2.0 - 1.0;
        }
    }
    // Modified Gram-Schmidt on the 6 columns so W^T W = I_6 exactly.
    for c in 0..BSQ_FEAT {
        for prev in 0..c {
            let mut dot = 0.0;
            for r in 0..BSQ_DIM {
                dot += raw[r][c] * raw[r][prev];
            }
            for r in 0..BSQ_DIM {
                raw[r][c] -= dot * raw[r][prev];
            }
        }
        let mut norm2 = 0.0;
        for r in 0..BSQ_DIM {
            norm2 += raw[r][c] * raw[r][c];
        }
        let norm = norm2.sqrt().max(1e-12);
        for r in 0..BSQ_DIM {
            raw[r][c] /= norm;
        }
    }
    raw
}

/// Encode and decode candles through the 20-bit BSQ pipeline.
/// Note: intentionally preserves raw BSQ output *without* post-hoc OHLC repair so
/// arbitrage violation rate is measured faithfully.
pub fn bsq_roundtrip(candles: &[Candle], window: usize) -> (Vec<Candle>, BsqStream) {
    let n = candles.len();
    let w = window.max(8);
    let proj = build_projection_matrix();

    let mut s1_vec = Vec::with_capacity(n);
    let mut s2_vec = Vec::with_capacity(n);
    let mut means = Vec::with_capacity(n);
    let mut stds = Vec::with_capacity(n);
    let mut scales = Vec::with_capacity(n);
    let mut recon = Vec::with_capacity(n);

    // Build raw 6D feature matrix: [O, H, L, C, ln(1+V), ln(1+A)]
    let mut feats: Vec<[f64; BSQ_FEAT]> = Vec::with_capacity(n);
    for c in candles {
        let s = c.sanitize();
        feats.push([
            s.open,
            s.high,
            s.low,
            s.close,
            (1.0 + s.volume.max(0.0)).ln(),
            (1.0 + s.amount.max(0.0)).ln(),
        ]);
    }

    let inv_sqrt_dim = 1.0 / (BSQ_DIM as f64).sqrt();

    for i in 0..n {
        // Window statistics (causal rolling window up to i; first few bars use initial block)
        let start = i.saturating_sub(w - 1);
        let end = i + 1;
        let cnt = (end - start).max(1) as f64;

        let mut mean = [0.0f64; BSQ_FEAT];
        if end - start < 4 && n >= 4 {
            // Mirror Kronos's short-prefix window normalization
            let init_end = w.min(n);
            let icnt = init_end as f64;
            for f in &feats[0..init_end] {
                for c in 0..BSQ_FEAT {
                    mean[c] += f[c];
                }
            }
            for c in 0..BSQ_FEAT {
                mean[c] /= icnt;
            }
            let mut std = [0.0f64; BSQ_FEAT];
            for f in &feats[0..init_end] {
                for c in 0..BSQ_FEAT {
                    let d = f[c] - mean[c];
                    std[c] += d * d;
                }
            }
            for c in 0..BSQ_FEAT {
                std[c] = (std[c] / icnt).sqrt().max(1e-6);
            }
            let (s1, s2, scale, rec) = quantize_one(&feats[i], &mean, &std, &proj, inv_sqrt_dim);
            s1_vec.push(s1);
            s2_vec.push(s2);
            means.push(mean);
            stds.push(std);
            scales.push(scale);
            recon.push(rec);
        } else {
            for f in &feats[start..end] {
                for c in 0..BSQ_FEAT {
                    mean[c] += f[c];
                }
            }
            for c in 0..BSQ_FEAT {
                mean[c] /= cnt;
            }
            let mut std = [0.0f64; BSQ_FEAT];
            for f in &feats[start..end] {
                for c in 0..BSQ_FEAT {
                    let d = f[c] - mean[c];
                    std[c] += d * d;
                }
            }
            for c in 0..BSQ_FEAT {
                std[c] = (std[c] / cnt).sqrt().max(1e-6);
            }
            let (s1, s2, scale, rec) = quantize_one(&feats[i], &mean, &std, &proj, inv_sqrt_dim);
            s1_vec.push(s1);
            s2_vec.push(s2);
            means.push(mean);
            stds.push(std);
            scales.push(scale);
            recon.push(rec);
        }
    }

    (
        recon,
        BsqStream {
            s1: s1_vec,
            s2: s2_vec,
            means,
            stds,
            scales,
            window: w,
        },
    )
}

#[inline]
fn quantize_one(
    x: &[f64; BSQ_FEAT],
    mean: &[f64; BSQ_FEAT],
    std: &[f64; BSQ_FEAT],
    proj: &[[f64; BSQ_FEAT]; BSQ_DIM],
    inv_sqrt_dim: f64,
) -> (u16, u16, f64, Candle) {
    // 1. Z-score normalize and clip to [-5, +5] (exact Kronos preprocessing)
    let mut z = [0.0f64; BSQ_FEAT];
    let mut norm2 = 0.0;
    for c in 0..BSQ_FEAT {
        let v = ((x[c] - mean[c]) / std[c]).clamp(-BSQ_CLIP, BSQ_CLIP);
        z[c] = v;
        norm2 += v * v;
    }
    let scale = norm2.sqrt().max(1e-9);

    // 2. Project onto S^{19} and binarize into { -1/sqrt(d), +1/sqrt(d) }^20
    let mut bq = [0.0f64; BSQ_DIM];
    let mut s1 = 0u16;
    let mut s2 = 0u16;
    for r in 0..BSQ_DIM {
        let mut dot = 0.0;
        for c in 0..BSQ_FEAT {
            dot += proj[r][c] * z[c];
        }
        let bit = dot >= 0.0;
        bq[r] = if bit { inv_sqrt_dim } else { -inv_sqrt_dim };
        if r < 10 {
            if bit {
                s1 |= 1u16 << r;
            }
        } else if bit {
            s2 |= 1u16 << (r - 10);
        }
    }

    // 3. Reconstruct via W^T * (scale * bq) and denormalize
    let mut z_hat = [0.0f64; BSQ_FEAT];
    for c in 0..BSQ_FEAT {
        let mut dot = 0.0;
        for r in 0..BSQ_DIM {
            dot += proj[r][c] * bq[r];
        }
        z_hat[c] = dot * scale;
    }

    let open = (z_hat[0] * std[0] + mean[0]).max(1e-12);
    let high = (z_hat[1] * std[1] + mean[1]).max(1e-12);
    let low = (z_hat[2] * std[2] + mean[2]).max(1e-12);
    let close = (z_hat[3] * std[3] + mean[3]).max(1e-12);
    let volume = (z_hat[4] * std[4] + mean[4]).exp().saturating_sub_f64_1();
    let amount = (z_hat[5] * std[5] + mean[5]).exp().saturating_sub_f64_1();

    let rec = Candle::with_meta(open, high, low, close, volume, amount, 60.0, 0.0);
    (s1, s2, scale, rec)
}

trait SatSub {
    fn saturating_sub_f64_1(self) -> f64;
}
impl SatSub for f64 {
    #[inline]
    fn saturating_sub_f64_1(self) -> f64 {
        (self - 1.0).max(0.0)
    }
}
