//! Deterministic multi-regime synthetic market generators (SplitMix64 + Box-Muller + Student-t).
//! Used for reproducible tests, benchmarks, and the interactive workbench.

use crate::canonical::Candle;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MarketRegime {
    /// Heston stochastic volatility + Merton Poisson jumps (equities/FX baseline).
    HestonMerton = 0,
    /// Heavy-tailed crypto series with injected -35% / +28% flash crashes.
    CryptoFlashCrash = 1,
    /// Earnings-season gap-heavy equities with large overnight jumps.
    GapHeavyEarnings = 2,
}

impl MarketRegime {
    pub fn from_u8(v: u8) -> Self {
        match v {
            0 => Self::HestonMerton,
            1 => Self::CryptoFlashCrash,
            _ => Self::GapHeavyEarnings,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::HestonMerton => "heston_merton",
            Self::CryptoFlashCrash => "crypto_flash_crash",
            Self::GapHeavyEarnings => "gap_heavy_earnings",
        }
    }
}

struct SplitMix64(u64);

impl SplitMix64 {
    #[inline]
    fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    #[inline]
    fn uniform(&mut self) -> f64 {
        let u = ((self.next_u64() >> 11) as f64) * (1.0 / ((1u64 << 53) as f64));
        u.max(1e-12)
    }

    #[inline]
    fn normal(&mut self) -> f64 {
        let u1 = self.uniform();
        let u2 = self.uniform();
        (-2.0 * u1.ln()).sqrt() * (core::f64::consts::TAU * u2).cos()
    }

    /// Approximate Student-t with df=4 via ratio of normal and chi-square sum of 4 normals.
    #[inline]
    fn student_t4(&mut self) -> f64 {
        let z = self.normal();
        let a = self.normal();
        let b = self.normal();
        let c = self.normal();
        let d = self.normal();
        let chi2 = (a * a + b * b + c * c + d * d).max(1e-6);
        z / (chi2 / 4.0).sqrt()
    }
}

/// Generate `n` arbitrage-free OHLCV+ candles under the selected market regime.
pub fn generate_regime(n: usize, regime: MarketRegime, start_price: f64, seed: u64) -> Vec<Candle> {
    let mut rng = SplitMix64(seed ^ ((regime as u64 + 1).wrapping_mul(0xA076_1D64_78BD_642F)));
    let mut out = Vec::with_capacity(n);

    let mut close = start_price.max(1e-6);
    let mut var: f64 = match regime {
        MarketRegime::HestonMerton => 0.008 * 0.008,
        MarketRegime::CryptoFlashCrash => 0.015 * 0.015,
        MarketRegime::GapHeavyEarnings => 0.010 * 0.010,
    };
    let theta = var;
    let kappa = 0.08;
    let xi = 0.0025;
    let mut log_vol = (10_000.0f64).ln();

    for i in 0..n {
        // Heston variance update
        let z_v = rng.normal();
        let z_r = rng.normal();
        var = (var + kappa * (theta - var) + xi * var.sqrt() * z_v).clamp(1e-7, 0.02);
        let sig = var.sqrt();

        // Overnight gap
        let mut gap = match regime {
            MarketRegime::HestonMerton => {
                if rng.uniform() < 0.02 {
                    rng.normal() * sig * 3.0
                } else {
                    rng.normal() * sig * 0.25
                }
            }
            MarketRegime::CryptoFlashCrash => rng.normal() * sig * 0.08,
            MarketRegime::GapHeavyEarnings => {
                if i > 0 && i % 42 == 0 {
                    // Scheduled earnings jump
                    (if rng.uniform() < 0.5 { -1.0 } else { 1.0 }) * (0.04 + 0.08 * rng.uniform())
                } else if rng.uniform() < 0.08 {
                    rng.normal() * sig * 2.5
                } else {
                    rng.normal() * sig * 0.45
                }
            }
        };

        // Intraday body return
        let mut body = match regime {
            MarketRegime::HestonMerton => {
                let jump = if rng.uniform() < 0.015 {
                    rng.normal() * sig * 4.5
                } else {
                    0.0
                };
                0.0001 + sig * z_r + jump
            }
            MarketRegime::CryptoFlashCrash => 0.0002 + sig * 0.65 * rng.student_t4(),
            MarketRegime::GapHeavyEarnings => 0.0001 + sig * z_r,
        };

        // Inject deterministic flash-crash events for reproducible stress tests
        if regime == MarketRegime::CryptoFlashCrash {
            if i == n / 4 {
                body = (-0.35f64).ln_1p(); // -35% crash bar!
            } else if i == n / 4 + 1 {
                body = (0.28f64).ln_1p(); // +28% V-rebound!
            } else if i == (3 * n) / 5 {
                gap = (-0.18f64).ln_1p(); // -18% gap dislocation
                body = (0.14f64).ln_1p();
            } else if n >= 200 && i == (4 * n) / 5 {
                body = (0.45f64).ln_1p(); // +45% short squeeze
            }
        }

        let open = (close * gap.exp()).max(1e-9);
        let new_close = (open * body.exp()).max(1e-9);

        let body_hi = open.max(new_close);
        let body_lo = open.min(new_close);

        // Wicks: non-negative log-excesses
        let u = (rng.uniform().ln().abs() * sig * 0.45).min(0.35);
        let d = (rng.uniform().ln().abs() * sig * 0.45).min(0.35);
        let high = (body_hi * u.exp()).max(body_hi);
        let low = (body_lo * (-d).exp()).min(body_lo).max(1e-9);

        // Stochastic volume tied to volatility surprise
        let dv = 0.25 * rng.normal() + 0.8 * ((body.abs() + u + d) / sig.max(1e-4)).ln().clamp(-2.0, 4.0) * 0.25;
        log_vol = (0.94 * log_vol + 0.06 * (10_000.0f64).ln() + dv * 0.3).clamp(2.0, 22.0);
        let volume = log_vol.exp();

        // VWAP inside [low, high] biased toward close direction
        let lr = (high / low).ln().max(0.0);
        let psi = (0.5 + 0.25 * (body / (body.abs() + 0.01)) + 0.1 * rng.normal()).clamp(0.05, 0.95);
        let vwap = low * (psi * lr).exp();
        let amount = volume * vwap;
        let ofi = (body / (body.abs() + u + d + 1e-6) + 0.15 * rng.normal()).clamp(-1.0, 1.0);

        out.push(Candle::with_meta(open, high, low, new_close, volume, amount, 60.0, ofi));
        close = new_close;
    }

    out
}
