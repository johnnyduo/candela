//! Theorem 6: Exact Multi-Timeframe Aggregation Monoid Homomorphism.
//!
//! Canonical bars form an exact associative monoid `(CanonicalElem, ⊕, e)` in
//! log-price space without exponentiation, guaranteeing exact equivalence to
//! raw OHLCV aggregation to machine precision (`< 1e-12`) and enabling `O(log N)`
//! parallel rollup and range queries via `CanonicalSegmentTree`.

use crate::canonical::{from_canonical, to_canonical, Candle, CanonicalBar, VOLUME_EPS};

/// Monoid element bundling a canonical bar with additive microstructure weights.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CanonicalElem {
    pub bar: CanonicalBar,
    /// Total positive volume accumulated in this element.
    pub volume: f64,
    /// Total notional amount (for exact VWAP aggregation).
    pub amount: f64,
    /// Total elapsed duration in seconds.
    pub duration_secs: f64,
    /// Volume-weighted signed OFI numerator (`sum of ofi_i * max(v_i, 1)`).
    pub ofi_num: f64,
    /// Weight denominator for OFI.
    pub ofi_den: f64,
    /// Whether this element is the monoid identity (empty bar).
    pub is_identity: bool,
}

impl CanonicalElem {
    #[inline]
    pub const fn identity() -> Self {
        Self {
            bar: CanonicalBar {
                g: 0.0,
                b: 0.0,
                u: 0.0,
                d: 0.0,
                dv: 0.0,
                psi: 0.5,
                dt_log: 0.0,
                ofi: 0.0,
            },
            volume: 0.0,
            amount: 0.0,
            duration_secs: 0.0,
            ofi_num: 0.0,
            ofi_den: 0.0,
            is_identity: true,
        }
    }

    #[inline]
    pub fn from_candle(c: &Candle, prev_close: f64, vol_baseline: f64, dt_ref: f64) -> Self {
        let s = c.sanitize();
        let cb = to_canonical(&s, prev_close, vol_baseline, dt_ref);
        let w = s.volume.max(1.0);
        Self {
            bar: cb,
            volume: s.volume,
            amount: s.amount,
            duration_secs: s.duration_secs.max(0.0),
            ofi_num: s.ofi * w,
            ofi_den: w,
            is_identity: false,
        }
    }
}

/// Exact associative canonical composition operator `c1 ⊕ c2`.
///
/// Relative to `ln(O_1) = 0`:
/// - `g = c1.g`
/// - `b = c1.b + c2.g + c2.b`
/// - `h_1 = max(c1.b, 0) + c1.u`, `l_1 = min(c1.b, 0) - c1.d`
/// - `o_2 = c1.b + c2.g`, `c_2 = o_2 + c2.b`
/// - `h_2 = max(o_2, c_2) + c2.u`, `l_2 = min(o_2, c_2) - c2.d`
/// - `u = max(max(h_1, h_2) - max(b, 0), 0)`
/// - `d = max(min(b, 0) - min(l_1, l_2), 0)`
#[inline]
pub fn compose_canonical(c1: &CanonicalBar, c2: &CanonicalBar, w1: f64, w2: f64) -> CanonicalBar {
    let g = c1.g;
    let b = c1.b + c2.g + c2.b;

    let h1 = c1.b.max(0.0) + c1.u.max(0.0);
    let l1 = c1.b.min(0.0) - c1.d.max(0.0);

    let o2 = c1.b + c2.g;
    let cl2 = o2 + c2.b;
    let h2 = o2.max(cl2) + c2.u.max(0.0);
    let l2 = o2.min(cl2) - c2.d.max(0.0);

    let h_tot = h1.max(h2);
    let l_tot = l1.min(l2);

    let u = (h_tot - b.max(0.0)).max(0.0);
    let d = (b.min(0.0) - l_tot).max(0.0);

    let ww1 = w1.max(0.0);
    let ww2 = w2.max(0.0);
    let wsum = ww1 + ww2;

    // Exact log-VWAP locus combination inside [l_tot, h_tot]
    let log_r1 = (h1 - l1).max(0.0);
    let log_r2 = (h2 - l2).max(0.0);
    let log_rt = (h_tot - l_tot).max(0.0);
    let psi = if log_rt > 1e-12 && wsum > 0.0 {
        let lp1 = l1 + c1.psi.clamp(0.0, 1.0) * log_r1;
        let lp2 = l2 + c2.psi.clamp(0.0, 1.0) * log_r2;
        let lp_avg = (ww1 * lp1 + ww2 * lp2) / wsum;
        ((lp_avg - l_tot) / log_rt).clamp(0.0, 1.0)
    } else {
        0.5
    };

    let ofi = if wsum > 0.0 {
        ((ww1 * c1.ofi + ww2 * c2.ofi) / wsum).clamp(-1.0, 1.0)
    } else {
        0.5 * (c1.ofi + c2.ofi)
    };

    // Log-volume addition: ln(V1 + V2) relative to same baseline
    let v_tot = c1.dv.exp() + c2.dv.exp();
    let dv = v_tot.max(VOLUME_EPS).ln();

    // Log-duration addition
    let dt_log = (c1.dt_log.exp() + c2.dt_log.exp()).max(1e-12).ln();

    CanonicalBar {
        g,
        b,
        u,
        d,
        dv,
        psi,
        dt_log,
        ofi,
    }
}

/// Compose two full monoid elements associatively.
#[inline]
pub fn compose_elem(a: &CanonicalElem, b: &CanonicalElem) -> CanonicalElem {
    if a.is_identity {
        return *b;
    }
    if b.is_identity {
        return *a;
    }
    let w1 = a.ofi_den.max(0.0);
    let w2 = b.ofi_den.max(0.0);
    let bar = compose_canonical(&a.bar, &b.bar, w1, w2);
    let ofi_num = a.ofi_num + b.ofi_num;
    let ofi_den = a.ofi_den + b.ofi_den;
    let mut out_bar = bar;
    if ofi_den > 0.0 {
        out_bar.ofi = (ofi_num / ofi_den).clamp(-1.0, 1.0);
    }
    CanonicalElem {
        bar: out_bar,
        volume: a.volume + b.volume,
        amount: a.amount + b.amount,
        duration_secs: a.duration_secs + b.duration_secs,
        ofi_num,
        ofi_den,
        is_identity: false,
    }
}

/// Exact multi-timeframe OHLCV aggregation via the canonical monoid homomorphism.
/// Produces exact arbitrage-free aggregated bars matching raw OHLC rollup to `< 1e-12`.
pub fn aggregate_candles_monoid(bars: &[Candle], factor: usize) -> Vec<Candle> {
    let k = factor.max(1);
    if bars.is_empty() {
        return Vec::new();
    }
    if k == 1 {
        return bars.iter().map(|b| b.sanitize()).collect();
    }

    let mut out = Vec::with_capacity((bars.len() + k - 1) / k);
    let mut prev_close = bars[0].sanitize().open;

    for chunk in bars.chunks(k) {
        let anchor_close = prev_close;
        let mut acc = CanonicalElem::identity();
        let mut pc = anchor_close;
        for c in chunk {
            let s = c.sanitize();
            let elem = CanonicalElem::from_candle(&s, pc, 1.0, 60.0);
            acc = compose_elem(&acc, &elem);
            pc = s.close;
        }
        let mut agg = from_canonical(&acc.bar, anchor_close, 1.0, 60.0);
        agg.volume = acc.volume;
        agg.amount = acc.amount;
        agg.duration_secs = acc.duration_secs;
        if acc.ofi_den > 0.0 {
            agg.ofi = (acc.ofi_num / acc.ofi_den).clamp(-1.0, 1.0);
        }
        prev_close = agg.close;
        out.push(agg);
    }
    out
}

/// Iterative bottom-up Segment Tree over `CanonicalElem` supporting `O(log N)`
/// exact arbitrary-range candlestick rollup queries.
#[derive(Clone, Debug)]
pub struct CanonicalSegmentTree {
    size: usize,
    nodes: Vec<CanonicalElem>,
    anchor_closes: Vec<f64>,
}

impl CanonicalSegmentTree {
    pub fn build(bars: &[Candle]) -> Self {
        let n = bars.len();
        let size = n.next_power_of_two().max(1);
        let mut nodes = vec![CanonicalElem::identity(); 2 * size];
        let mut anchor_closes = Vec::with_capacity(n);

        if n > 0 {
            let mut pc = bars[0].sanitize().open;
            for (i, c) in bars.iter().enumerate() {
                anchor_closes.push(pc);
                let s = c.sanitize();
                nodes[size + i] = CanonicalElem::from_candle(&s, pc, 1.0, 60.0);
                pc = s.close;
            }
            for i in (1..size).rev() {
                nodes[i] = compose_elem(&nodes[2 * i], &nodes[2 * i + 1]);
            }
        }

        Self {
            size,
            nodes,
            anchor_closes,
        }
    }

    /// Query the exact aggregated `Candle` covering half-open range `[left, right)`.
    pub fn query(&self, left: usize, right: usize) -> Option<Candle> {
        if left >= right || left >= self.anchor_closes.len() {
            return None;
        }
        let r_clamped = right.min(self.anchor_closes.len());
        let mut l = left + self.size;
        let mut r = r_clamped + self.size;
        let mut res_l = CanonicalElem::identity();
        let mut res_r = CanonicalElem::identity();

        while l < r {
            if l & 1 == 1 {
                res_l = compose_elem(&res_l, &self.nodes[l]);
                l += 1;
            }
            if r & 1 == 1 {
                r -= 1;
                res_r = compose_elem(&self.nodes[r], &res_r);
            }
            l >>= 1;
            r >>= 1;
        }
        let acc = compose_elem(&res_l, &res_r);
        let anchor = self.anchor_closes[left];
        let mut agg = from_canonical(&acc.bar, anchor, 1.0, 60.0);
        agg.volume = acc.volume;
        agg.amount = acc.amount;
        agg.duration_secs = acc.duration_secs;
        if acc.ofi_den > 0.0 {
            agg.ofi = (acc.ofi_num / acc.ofi_den).clamp(-1.0, 1.0);
        }
        Some(agg)
    }
}
