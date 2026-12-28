//! Canonical arbitrage-free OHLCV+ manifold (Φ_canon).
//!
//! Maps any strictly positive bar `(O, H, L, C, V, A, dt, ofi)` with
//! `0 < L <= min(O, C) <= max(O, C) <= H` diffeomorphically onto
//! unconstrained gap/body returns `(g, b)`, non-negative wick log-excesses
//! `(u, d) >= 0`, log volume innovation `dv`, normalized VWAP locus
//! `psi in [0, 1]`, log duration ratio `dt_log`, and order-flow imbalance `ofi`.

/// Small positive floor for log-volume ratios to avoid log(0).
pub const VOLUME_EPS: f64 = 1e-8;

/// Raw financial chart bar (OHLCV + optional Amount/VWAP, Duration, OFI).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Candle {
    pub open: f64,
    pub high: f64,
    pub low: f64,
    pub close: f64,
    pub volume: f64,
    pub amount: f64,
    pub duration_secs: f64,
    pub ofi: f64,
}

impl Candle {
    #[inline]
    pub fn new(open: f64, high: f64, low: f64, close: f64, volume: f64) -> Self {
        let mid = 0.5 * (open + close);
        Self {
            open,
            high,
            low,
            close,
            volume,
            amount: volume * mid,
            duration_secs: 60.0,
            ofi: 0.0,
        }
    }

    #[inline]
    pub fn with_meta(
        open: f64,
        high: f64,
        low: f64,
        close: f64,
        volume: f64,
        amount: f64,
        duration_secs: f64,
        ofi: f64,
    ) -> Self {
        Self {
            open,
            high,
            low,
            close,
            volume,
            amount,
            duration_secs,
            ofi,
        }
    }

    /// Strict no-arbitrage bar geometry check:
    /// `0 < L <= min(O, C) <= max(O, C) <= H` and all OHLC finite.
    #[inline]
    pub fn is_arbitrage_free(&self) -> bool {
        if !(self.open.is_finite()
            && self.high.is_finite()
            && self.low.is_finite()
            && self.close.is_finite())
        {
            return false;
        }
        if self.low <= 0.0 || self.open <= 0.0 || self.close <= 0.0 || self.high <= 0.0 {
            return false;
        }
        let body_lo = self.open.min(self.close);
        let body_hi = self.open.max(self.close);
        // Allow tiny IEEE-754 rounding tolerance only when checking reconstructed outputs
        // strictly here we test exact inequality with 0 tolerance for Theorem 1.
        self.low <= body_lo && body_hi <= self.high
    }

    /// Sanitize an arbitrary raw input bar onto the valid arbitrage-free cone.
    #[inline]
    pub fn sanitize(self) -> Self {
        let eps = 1e-12;
        let open = if self.open.is_finite() && self.open > eps {
            self.open
        } else {
            1.0
        };
        let close = if self.close.is_finite() && self.close > eps {
            self.close
        } else {
            open
        };
        let body_lo = open.min(close);
        let body_hi = open.max(close);
        let high = if self.high.is_finite() {
            self.high.max(body_hi)
        } else {
            body_hi
        };
        let low = if self.low.is_finite() && self.low > eps {
            self.low.min(body_lo)
        } else {
            body_lo
        };
        let volume = if self.volume.is_finite() && self.volume >= 0.0 {
            self.volume
        } else {
            0.0
        };
        let amount = if self.amount.is_finite() && self.amount >= 0.0 {
            self.amount
        } else {
            volume * 0.5 * (open + close)
        };
        let duration_secs = if self.duration_secs.is_finite() && self.duration_secs > 0.0 {
            self.duration_secs
        } else {
            0.0
        };
        let ofi = if self.ofi.is_finite() {
            self.ofi.clamp(-1.0, 1.0)
        } else {
            0.0
        };
        Self {
            open,
            high,
            low,
            close,
            volume,
            amount,
            duration_secs,
            ofi,
        }
    }

    #[inline]
    pub fn vwap(&self) -> f64 {
        if self.volume > 0.0 && self.amount > 0.0 {
            self.amount / self.volume
        } else {
            0.5 * (self.open + self.close)
        }
    }
}

/// Canonical 8-channel coordinates of a single chart bar.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CanonicalBar {
    /// Gap log-return `ln(O_t / C_{t-1})`.
    pub g: f64,
    /// Body log-return `ln(C_t / O_t)`.
    pub b: f64,
    /// Upper wick log-excess `ln(H_t / max(O_t, C_t)) >= 0`.
    pub u: f64,
    /// Lower wick log-excess `ln(min(O_t, C_t) / L_t) >= 0`.
    pub d: f64,
    /// Volume log innovation `ln((V_t + eps) / (V_tilde_{t-1} + eps))`.
    pub dv: f64,
    /// Normalized log-VWAP position inside `[L_t, H_t]`, clamped to `[0, 1]`.
    pub psi: f64,
    /// Log duration ratio `ln(dt_t / dt_ref)` (0 for fixed-time bars).
    pub dt_log: f64,
    /// Order-flow imbalance in `[-1, 1]`.
    pub ofi: f64,
}

impl Default for CanonicalBar {
    fn default() -> Self {
        Self {
            g: 0.0,
            b: 0.0,
            u: 0.0,
            d: 0.0,
            dv: 0.0,
            psi: 0.5,
            dt_log: 0.0,
            ofi: 0.0,
        }
    }
}

/// Forward canonical map `Phi_canon`: raw bar -> canonical coordinates.
#[inline]
pub fn to_canonical(bar: &Candle, prev_close: f64, vol_baseline: f64, dt_ref: f64) -> CanonicalBar {
    let c = bar.sanitize();
    let pc = if prev_close.is_finite() && prev_close > 0.0 {
        prev_close
    } else {
        c.open
    };
    let vb = if vol_baseline.is_finite() && vol_baseline >= 0.0 {
        vol_baseline
    } else {
        0.0
    };

    let body_hi = c.open.max(c.close);
    let body_lo = c.open.min(c.close);

    let g = (c.open / pc).ln();
    let b = (c.close / c.open).ln();
    let u = (c.high / body_hi).ln().max(0.0);
    let d = (body_lo / c.low).ln().max(0.0);
    let dv = ((c.volume + VOLUME_EPS) / (vb + VOLUME_EPS)).ln();

    let log_range = (c.high / c.low).ln();
    let psi = if log_range > 1e-12 && c.volume > 0.0 && c.amount > 0.0 {
        let vwap = c.amount / c.volume;
        if vwap > 0.0 {
            ((vwap / c.low).ln() / log_range).clamp(0.0, 1.0)
        } else {
            0.5
        }
    } else {
        0.5
    };

    let dt_log = if c.duration_secs > 0.0 && dt_ref > 0.0 {
        (c.duration_secs / dt_ref).ln()
    } else {
        0.0
    };

    CanonicalBar {
        g,
        b,
        u,
        d,
        dv,
        psi,
        dt_log,
        ofi: c.ofi.clamp(-1.0, 1.0),
    }
}

/// Exact arbitrage-free inverse map `Phi_canon^{-1}`:
/// canonical coordinates -> strictly valid `Candle`.
///
/// Guarantees `0 < L <= min(O, C) <= max(O, C) <= H` for all finite inputs
/// regardless of quantization level.
#[inline]
pub fn from_canonical(
    cb: &CanonicalBar,
    prev_close: f64,
    vol_baseline: f64,
    dt_ref: f64,
) -> Candle {
    let pc = prev_close.max(1e-30);
    let open = (pc * cb.g.clamp(-30.0, 30.0).exp()).max(1e-30);
    let close = (open * cb.b.clamp(-30.0, 30.0).exp()).max(1e-30);

    let body_hi = open.max(close);
    let body_lo = open.min(close);

    let u = cb.u.max(0.0).min(30.0);
    let d = cb.d.max(0.0).min(30.0);

    // Explicitly enforce non-strict order even under IEEE-754 rounding
    let high = (body_hi * u.exp()).max(body_hi);
    let low = (body_lo * (-d).exp()).min(body_lo).max(1e-30);

    let volume = (((vol_baseline.max(0.0) + VOLUME_EPS) * cb.dv.clamp(-30.0, 30.0).exp())
        - VOLUME_EPS)
        .max(0.0);

    let log_range = (high / low).ln().max(0.0);
    let psi = cb.psi.clamp(0.0, 1.0);
    let vwap = low * (psi * log_range).exp();
    let amount = volume * vwap;

    let duration_secs = if dt_ref > 0.0 {
        dt_ref * cb.dt_log.clamp(-20.0, 20.0).exp()
    } else {
        0.0
    };

    Candle {
        open,
        high,
        low,
        close,
        volume,
        amount,
        duration_secs,
        ofi: cb.ofi.clamp(-1.0, 1.0),
    }
}

/// Exact inverse operating directly in log-price space `p = ln(C)` to prevent
/// underflow/overflow across extreme horizons.
#[inline]
pub fn from_canonical_log(
    cb: &CanonicalBar,
    prev_log_close: f64,
    prev_log_vol: f64,
    dt_ref: f64,
) -> (Candle, f64, f64) {
    let base_log_close = if prev_log_close.is_finite() {
        prev_log_close.clamp(-600.0, 600.0)
    } else {
        0.0
    };
    let g = if cb.g.is_finite() { cb.g.clamp(-30.0, 30.0) } else { 0.0 };
    let b = if cb.b.is_finite() { cb.b.clamp(-30.0, 30.0) } else { 0.0 };
    let u = if cb.u.is_finite() { cb.u.max(0.0).min(30.0) } else { 0.0 };
    let d = if cb.d.is_finite() { cb.d.max(0.0).min(30.0) } else { 0.0 };

    let log_open = (base_log_close + g).clamp(-600.0, 600.0);
    let log_close = (log_open + b).clamp(-600.0, 600.0);
    let log_body_hi = log_open.max(log_close);
    let log_body_lo = log_open.min(log_close);
    let log_high = (log_body_hi + u).clamp(-600.0, 600.0);
    let log_low = (log_body_lo - d).clamp(-600.0, 600.0);

    let open = log_open.exp();
    let close = log_close.exp();
    let body_hi = open.max(close);
    let body_lo = open.min(close);
    let high = log_high.exp().max(body_hi);
    let low = log_low.exp().min(body_lo);

    let base_log_vol = if prev_log_vol.is_finite() { prev_log_vol } else { 0.0 };
    let dv = if cb.dv.is_finite() { cb.dv } else { 0.0 };
    let new_log_vol = (base_log_vol + dv).clamp(-40.0, 40.0);
    let volume = (new_log_vol.exp() - VOLUME_EPS).max(0.0);

    let log_range = (log_high - log_low).max(0.0);
    let psi = if cb.psi.is_finite() { cb.psi.clamp(0.0, 1.0) } else { 0.5 };
    let vwap = (log_low + psi * log_range).exp();
    let amount = volume * vwap;
    let duration_secs = if dt_ref.is_finite() && dt_ref > 0.0 {
        let dt_log = if cb.dt_log.is_finite() { cb.dt_log.clamp(-20.0, 20.0) } else { 0.0 };
        dt_ref * dt_log.exp()
    } else {
        0.0
    };
    let ofi = if cb.ofi.is_finite() { cb.ofi.clamp(-1.0, 1.0) } else { 0.0 };

    let candle = Candle {
        open,
        high,
        low,
        close,
        volume,
        amount,
        duration_secs,
        ofi,
    };
    (candle, log_close, new_log_vol)
}

/// Exact total log-range `r_t = ln(H_t / L_t) = |b_t| + u_t + d_t`.
#[inline]
pub fn canonical_range(cb: &CanonicalBar) -> f64 {
    cb.b.abs() + cb.u.max(0.0) + cb.d.max(0.0)
}
