//! Unified 1D / 2D / 3D / 4D financial chart tensor algebra.
//!
//! - **1D**: Univariate price series `[T]` -> zero-wick `KToken64` stream.
//! - **2D**: Single-asset chart stream `[T × C]`.
//! - **3D**: Multi-asset cross-sectional panel `[A × T × C]` with Ledoit–Wolf (2004)
//!   shrinkage covariance estimation, Cholesky factorization, and correlated MC rollouts.
//! - **4D**: Multi-asset × multi-timeframe pyramid `[A × F × T × C]` constructed via
//!   the exact canonical aggregation monoid homomorphism (Theorem 6 & 7).

use crate::canonical::Candle;
use crate::lattice::{decode_stream, encode_stream, EncodedStream, Tier};
use crate::monoid::aggregate_candles_monoid;
use crate::volatility::SIGMA_INIT;

/// Encode a 1D univariate positive series `[T]` into a zero-wick `KToken64` stream.
pub fn encode_1d(prices: &[f64], anchor_sigma: f64) -> EncodedStream {
    if prices.is_empty() {
        return encode_stream(&[], anchor_sigma, 60.0, 0, false);
    }
    let mut candles = Vec::with_capacity(prices.len());
    let mut prev = prices[0].max(1e-12);
    for &p_raw in prices {
        let p = p_raw.max(1e-12);
        let hi = prev.max(p);
        let lo = prev.min(p);
        candles.push(Candle::new(prev, hi, lo, p, 1.0));
        prev = p;
    }
    encode_stream(&candles, anchor_sigma, 60.0, 1024, false)
}

/// Decode a 1D univariate `KToken64` stream back to positive scalar prices.
pub fn decode_1d(stream: &EncodedStream, tier: Tier) -> Vec<f64> {
    decode_stream(
        &stream.tokens,
        stream.anchor_close,
        stream.anchor_sigma,
        stream.anchor_volume,
        stream.dt_ref,
        tier,
        &stream.checkpoints,
    )
    .into_iter()
    .map(|c| c.close)
    .collect()
}

/// 3D Multi-Asset Cross-Sectional Panel `[A × T × C]`.
#[derive(Clone, Debug)]
pub struct Panel3D {
    pub num_assets: usize,
    pub num_bars: usize,
    pub streams: Vec<EncodedStream>,
}

impl Panel3D {
    pub fn encode(assets: &[Vec<Candle>], anchor_sigma: f64, dt_ref: f64) -> Self {
        let num_assets = assets.len();
        let num_bars = assets.first().map(|a| a.len()).unwrap_or(0);
        let streams = assets
            .iter()
            .map(|bars| encode_stream(bars, anchor_sigma, dt_ref, 1024, false))
            .collect();
        Self {
            num_assets,
            num_bars,
            streams,
        }
    }

    pub fn decode(&self, tier: Tier) -> Vec<Vec<Candle>> {
        self.streams
            .iter()
            .map(|s| {
                decode_stream(
                    &s.tokens,
                    s.anchor_close,
                    s.anchor_sigma,
                    s.anchor_volume,
                    s.dt_ref,
                    tier,
                    &s.checkpoints,
                )
            })
            .collect()
    }
}

/// Analytical Ledoit–Wolf (2004) shrinkage covariance matrix & correlation matrix
/// for a 3D multi-asset panel. Always symmetric positive definite (SPD).
#[derive(Clone, Debug)]
pub struct CovarianceSummary {
    pub num_assets: usize,
    pub shrinkage_intensity: f64,
    /// Row-major `A × A` shrunk covariance matrix.
    pub cov: Vec<f64>,
    /// Row-major `A × A` correlation matrix derived from `cov`.
    pub corr: Vec<f64>,
    /// Row-major `A × A` lower-triangular Cholesky factor `L` such that `L L^T = cov`.
    pub cholesky: Vec<f64>,
    /// Per-asset annualized volatility (assuming 252 bars/year if unscaled).
    pub vols: Vec<f64>,
}

pub fn ledoit_wolf_cov(assets: &[Vec<Candle>]) -> CovarianceSummary {
    let a = assets.len();
    if a == 0 {
        return CovarianceSummary {
            num_assets: 0,
            shrinkage_intensity: 0.0,
            cov: Vec::new(),
            corr: Vec::new(),
            cholesky: Vec::new(),
            vols: Vec::new(),
        };
    }
    let min_n = assets.iter().map(|v| v.len()).min().unwrap_or(0);
    if min_n < 3 {
        let mut eye = vec![0.0; a * a];
        for i in 0..a {
            eye[i * a + i] = 1e-4;
        }
        let mut corr = vec![0.0; a * a];
        for i in 0..a {
            corr[i * a + i] = 1.0;
        }
        let chol = cholesky_lower(&eye, a);
        return CovarianceSummary {
            num_assets: a,
            shrinkage_intensity: 1.0,
            cov: eye,
            corr,
            cholesky: chol,
            vols: vec![0.01; a],
        };
    }

    let t = min_n - 1;
    let tf = t as f64;
    let mut rets = vec![0.0f64; a * t];
    let mut means = vec![0.0f64; a];

    for i in 0..a {
        let mut sum = 0.0;
        let mut prev = assets[i][0].sanitize().close.max(1e-30);
        for j in 0..t {
            let cur = assets[i][j + 1].sanitize().close.max(1e-30);
            let r = cur.ln() - prev.ln();
            rets[i * t + j] = r;
            sum += r;
            prev = cur;
        }
        means[i] = sum / tf;
    }

    // Demean returns
    for i in 0..a {
        let m = means[i];
        for j in 0..t {
            rets[i * t + j] -= m;
        }
    }

    // Sample covariance S = (1/T) R R^T
    let mut s = vec![0.0f64; a * a];
    for i in 0..a {
        for j in i..a {
            let mut acc = 0.0;
            for k in 0..t {
                acc += rets[i * t + k] * rets[j * t + k];
            }
            let val = acc / tf;
            s[i * a + j] = val;
            s[j * a + i] = val;
        }
    }

    // Target F = mu * I (Ledoit-Wolf constant-variance scaled identity target)
    let trace: f64 = (0..a).map(|i| s[i * a + i]).sum();
    let mu = (trace / a as f64).max(1e-12);

    // Distance d^2 = ||S - mu*I||_F^2 / A
    let mut d2 = 0.0;
    for i in 0..a {
        for j in 0..a {
            let target = if i == j { mu } else { 0.0 };
            let diff = s[i * a + j] - target;
            d2 += diff * diff;
        }
    }
    d2 /= a as f64;

    // Estimated estimation variance b^2 = (1 / (A * T^2)) * sum_k ||r_k r_k^T - S||_F^2
    let mut b2_acc = 0.0;
    for k in 0..t {
        for i in 0..a {
            let ri = rets[i * t + k];
            for j in 0..a {
                let rj = rets[j * t + k];
                let diff = ri * rj - s[i * a + j];
                b2_acc += diff * diff;
            }
        }
    }
    let b2_raw = b2_acc / (a as f64 * tf * tf);
    let b2 = b2_raw.min(d2);
    let d2_thresh = (1e-18 * mu * mu).max(1e-30);
    let delta = if d2 > d2_thresh {
        (b2 / d2).clamp(0.0, 1.0)
    } else {
        1.0
    };

    // Shrunk covariance with additive diagonal ridge:
    // Sigma* = delta * mu * I + (1 - delta) * S + eps_d * I (strictly SPD: lambda_min >= delta*mu + eps_d > 0)
    const EPS_RIDGE: f64 = 1e-10;
    let mut cov = vec![0.0f64; a * a];
    for i in 0..a {
        for j in 0..a {
            let target = if i == j { mu } else { 0.0 };
            cov[i * a + j] = delta * target + (1.0 - delta) * s[i * a + j];
        }
        cov[i * a + i] += EPS_RIDGE;
    }

    let mut vols = vec![0.0f64; a];
    for i in 0..a {
        vols[i] = cov[i * a + i].sqrt();
    }
    let mut corr = vec![0.0f64; a * a];
    for i in 0..a {
        for j in 0..a {
            let denom = (vols[i] * vols[j]).max(1e-18);
            corr[i * a + j] = (cov[i * a + j] / denom).clamp(-1.0, 1.0);
        }
        corr[i * a + i] = 1.0;
    }

    let cholesky = cholesky_lower(&cov, a);
    CovarianceSummary {
        num_assets: a,
        shrinkage_intensity: delta,
        cov,
        corr,
        cholesky,
        vols,
    }
}

/// Lower-triangular Cholesky decomposition `L` such that `L L^T = A` (with diagonal safety).
pub fn cholesky_lower(mat: &[f64], n: usize) -> Vec<f64> {
    let mut l = vec![0.0f64; n * n];
    for i in 0..n {
        for j in 0..=i {
            let mut sum = mat[i * n + j];
            for k in 0..j {
                sum -= l[i * n + k] * l[j * n + k];
            }
            if i == j {
                l[i * n + j] = sum.max(1e-12).sqrt();
            } else {
                l[i * n + j] = sum / l[j * n + j].max(1e-12);
            }
        }
    }
    l
}

/// 4D Multi-Asset × Multi-Timeframe Pyramid `[A × F × T_f × C]`.
#[derive(Clone, Debug)]
pub struct Tensor4D {
    pub num_assets: usize,
    pub timeframes: Vec<usize>,
    /// Indexed as `[asset_idx][tf_idx]`.
    pub encoded: Vec<Vec<EncodedStream>>,
}

impl Tensor4D {
    /// Build a 4D monoid-consistent tokenized pyramid across `timeframes` (e.g. `[1, 5, 15, 60]`).
    pub fn build(assets: &[Vec<Candle>], timeframes: &[usize], anchor_sigma: f64) -> Self {
        let mut encoded = Vec::with_capacity(assets.len());
        for asset_bars in assets {
            let mut per_tf = Vec::with_capacity(timeframes.len());
            for &tf in timeframes {
                let agg = aggregate_candles_monoid(asset_bars, tf);
                let dt_ref = 60.0 * (tf.max(1) as f64);
                let s = if anchor_sigma > 0.0 { anchor_sigma } else { SIGMA_INIT };
                per_tf.push(encode_stream(&agg, s, dt_ref, 512, false));
            }
            encoded.push(per_tf);
        }
        Self {
            num_assets: assets.len(),
            timeframes: timeframes.to_vec(),
            encoded,
        }
    }

    /// Verify cross-timeframe OHLC consistency (returns max log-price discrepancy in bps across O, H, L, C).
    pub fn verify_consistency(&self, tier: Tier) -> f64 {
        let mut max_bps = 0.0f64;
        let base_tf = self.timeframes.first().copied().unwrap_or(1).max(1);
        for per_tf in &self.encoded {
            if per_tf.len() < 2 {
                continue;
            }
            let base = decode_stream(
                &per_tf[0].tokens,
                per_tf[0].anchor_close,
                per_tf[0].anchor_sigma,
                per_tf[0].anchor_volume,
                per_tf[0].dt_ref,
                tier,
                &per_tf[0].checkpoints,
            );
            for (fi, &tf) in self.timeframes.iter().enumerate().skip(1) {
                if tf < base_tf || tf % base_tf != 0 {
                    continue;
                }
                let factor = tf / base_tf;
                let coarse = decode_stream(
                    &per_tf[fi].tokens,
                    per_tf[fi].anchor_close,
                    per_tf[fi].anchor_sigma,
                    per_tf[fi].anchor_volume,
                    per_tf[fi].dt_ref,
                    tier,
                    &per_tf[fi].checkpoints,
                );
                let reagg = aggregate_candles_monoid(&base, factor);
                for (a, b) in reagg.iter().zip(coarse.iter()) {
                    for (pa, pb) in [
                        (a.open, b.open),
                        (a.high, b.high),
                        (a.low, b.low),
                        (a.close, b.close),
                    ] {
                        let e = (pa.max(1e-30).ln() - pb.max(1e-30).ln()).abs() * 10_000.0;
                        if e > max_bps {
                            max_bps = e;
                        }
                    }
                }
            }
        }
        max_bps
    }
}
