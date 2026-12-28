//! Exact closed-form range-based volatility identities on Φ_canon and
//! closed-loop causal volatility / volume state tracking.

use crate::canonical::{canonical_range, CanonicalBar, VOLUME_EPS};

pub const LN2: f64 = core::f64::consts::LN_2;
pub const DEFAULT_LAMBDA_SIGMA: f64 = 0.94;
pub const DEFAULT_LAMBDA_VOL: f64 = 0.94;
pub const SIGMA_MIN: f64 = 1e-5;
pub const SIGMA_MAX: f64 = 10.0;
pub const SIGMA_INIT: f64 = 0.01;
pub const VAR_FLOOR: f64 = 1e-10;
pub const LOG_VOL_MIN: f64 = -40.0;
pub const LOG_VOL_MAX: f64 = 40.0;

/// Single-bar Parkinson variance estimator: `r^2 / (4 ln 2)`.
#[inline]
pub fn parkinson_var(cb: &CanonicalBar) -> f64 {
    let r = canonical_range(cb);
    (r * r) / (4.0 * LN2)
}

/// Single-bar Garman-Klass variance estimator:
/// `0.5 * r^2 - (2 ln 2 - 1) * b^2`.
#[inline]
pub fn garman_klass_var(cb: &CanonicalBar) -> f64 {
    let r = canonical_range(cb);
    0.5 * r * r - (2.0 * LN2 - 1.0) * cb.b * cb.b
}

/// Single-bar Rogers-Satchell drift-independent variance estimator:
/// `u * (u + |b|) + d * (d + |b|)`.
///
/// Exact identity with the OHLC definition
/// `ln(H/O) ln(H/C) + ln(L/O) ln(L/C)` and manifestly non-negative.
#[inline]
pub fn rogers_satchell_var(cb: &CanonicalBar) -> f64 {
    let abs_b = cb.b.abs();
    let u = cb.u.max(0.0);
    let d = cb.d.max(0.0);
    u * (u + abs_b) + d * (d + abs_b)
}

/// Single-bar Yang-Zhang-inspired variance proxy used for causal EWMA updates.
#[inline]
pub fn bar_variance_proxy(cb: &CanonicalBar) -> f64 {
    let rs = rogers_satchell_var(cb);
    (rs + cb.g * cb.g + 0.5 * cb.b * cb.b).max(VAR_FLOOR)
}

/// Sample Yang-Zhang variance across a window of canonical bars.
pub fn yang_zhang_var(bars: &[CanonicalBar]) -> f64 {
    let n = bars.len();
    if n == 0 {
        return 0.0;
    }
    if n == 1 {
        return bar_variance_proxy(&bars[0]);
    }
    let nf = n as f64;
    let mean_g: f64 = bars.iter().map(|c| c.g).sum::<f64>() / nf;
    let mean_b: f64 = bars.iter().map(|c| c.b).sum::<f64>() / nf;

    let var_o: f64 = bars
        .iter()
        .map(|c| {
            let d = c.g - mean_g;
            d * d
        })
        .sum::<f64>()
        / (nf - 1.0);
    let var_c: f64 = bars
        .iter()
        .map(|c| {
            let d = c.b - mean_b;
            d * d
        })
        .sum::<f64>()
        / (nf - 1.0);
    let var_rs: f64 = bars.iter().map(rogers_satchell_var).sum::<f64>() / nf;

    let k = 0.34 / (1.34 + (nf + 1.0) / (nf - 1.0));
    (var_o + k * var_c + (1.0 - k) * var_rs).max(0.0)
}

/// Rolling Rogers-Satchell volatility (standard deviation) over a window.
pub fn rolling_rogers_satchell_vol(bars: &[CanonicalBar], window: usize) -> Vec<f64> {
    let n = bars.len();
    let w = window.max(1);
    let mut out = vec![0.0; n];
    if n == 0 {
        return out;
    }
    let mut sum = 0.0;
    for i in 0..n {
        let v = rogers_satchell_var(&bars[i]);
        sum += v;
        if i >= w {
            sum -= rogers_satchell_var(&bars[i - w]);
        }
        let denom = (i + 1).min(w) as f64;
        out[i] = (sum / denom).max(0.0).sqrt();
    }
    out
}

/// Strictly causal state shared identically between encoder and decoder.
///
/// **Zero-Drift Invariant:** Both encoder and decoder update this state
/// exclusively from the *quantized/reconstructed* canonical bar `cb_hat`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CausalState {
    /// Current anchor log-close `p_{t-1} = ln(C_{t-1})`.
    pub log_close: f64,
    /// Current causal volatility scale `sigma_{t-1}`.
    pub sigma: f64,
    /// Current causal log volume baseline `ln(V_tilde_{t-1} + eps)`.
    pub log_vol: f64,
    /// EWMA decay factor for variance.
    pub lambda_sigma: f64,
    /// EWMA decay factor for log volume.
    pub lambda_vol: f64,
}

impl CausalState {
    #[inline]
    pub fn new(anchor_close: f64, anchor_sigma: f64, anchor_volume: f64) -> Self {
        let c = anchor_close.max(1e-30);
        let s = anchor_sigma.clamp(SIGMA_MIN, SIGMA_MAX);
        let v = (anchor_volume.max(0.0) + VOLUME_EPS).ln().clamp(LOG_VOL_MIN, LOG_VOL_MAX);
        Self {
            log_close: c.ln(),
            sigma: s,
            log_vol: v,
            lambda_sigma: DEFAULT_LAMBDA_SIGMA,
            lambda_vol: DEFAULT_LAMBDA_VOL,
        }
    }

    #[inline]
    pub fn from_log(log_close: f64, sigma: f64, log_vol: f64) -> Self {
        Self {
            log_close,
            sigma: sigma.clamp(SIGMA_MIN, SIGMA_MAX),
            log_vol: log_vol.clamp(LOG_VOL_MIN, LOG_VOL_MAX),
            lambda_sigma: DEFAULT_LAMBDA_SIGMA,
            lambda_vol: DEFAULT_LAMBDA_VOL,
        }
    }

    #[inline]
    pub fn prev_close(&self) -> f64 {
        self.log_close.exp()
    }

    #[inline]
    pub fn vol_baseline(&self) -> f64 {
        (self.log_vol.exp() - VOLUME_EPS).max(0.0)
    }

    /// Update state strictly from a quantized/reconstructed canonical bar.
    #[inline]
    pub fn update(&mut self, cb_hat: &CanonicalBar) {
        self.log_close += cb_hat.g + cb_hat.b;
        let v_bar = bar_variance_proxy(cb_hat);
        let next_var = self.lambda_sigma * self.sigma * self.sigma + (1.0 - self.lambda_sigma) * v_bar;
        self.sigma = next_var.sqrt().clamp(SIGMA_MIN, SIGMA_MAX);
        self.log_vol = (self.log_vol + (1.0 - self.lambda_vol) * cb_hat.dv)
            .clamp(LOG_VOL_MIN, LOG_VOL_MAX);
    }

    /// Combine two causal update operators associatively for parallel prefix scans
    /// (volatility/volume scale follows sequential closed-loop; log-price sum is exact associative).
    #[inline]
    pub fn reset_anchor(&mut self, log_close: f64, sigma: f64, log_vol: f64) {
        self.log_close = log_close;
        self.sigma = sigma.clamp(SIGMA_MIN, SIGMA_MAX);
        self.log_vol = log_vol.clamp(LOG_VOL_MIN, LOG_VOL_MAX);
    }
}
