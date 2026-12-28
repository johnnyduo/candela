//! SoA memory layout, token Markov transition matrix, and ultra-fast vectorized
//! multi-strategy matrix backtester.

use crate::canonical::Candle;
use crate::lattice::KToken64;

/// Structure-of-Arrays layout for cache-friendly matrix and SIMD calculations.
#[derive(Clone, Debug, Default)]
pub struct CandleColumns {
    pub open: Vec<f64>,
    pub high: Vec<f64>,
    pub low: Vec<f64>,
    pub close: Vec<f64>,
    pub volume: Vec<f64>,
    pub amount: Vec<f64>,
    pub duration_secs: Vec<f64>,
    pub ofi: Vec<f64>,
}

impl CandleColumns {
    pub fn from_candles(candles: &[Candle]) -> Self {
        let n = candles.len();
        let mut open = Vec::with_capacity(n);
        let mut high = Vec::with_capacity(n);
        let mut low = Vec::with_capacity(n);
        let mut close = Vec::with_capacity(n);
        let mut volume = Vec::with_capacity(n);
        let mut amount = Vec::with_capacity(n);
        let mut duration_secs = Vec::with_capacity(n);
        let mut ofi = Vec::with_capacity(n);
        for c in candles {
            open.push(c.open);
            high.push(c.high);
            low.push(c.low);
            close.push(c.close);
            volume.push(c.volume);
            amount.push(c.amount);
            duration_secs.push(c.duration_secs);
            ofi.push(c.ofi);
        }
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
    pub fn len(&self) -> usize {
        self.close.len()
    }

    #[inline]
    pub fn is_empty(&self) -> bool {
        self.close.is_empty()
    }
}

/// Sparse/compact Markov transition matrix over coarse `T0` token IDs (or masked buckets).
#[derive(Clone, Debug)]
pub struct TokenTransitionMatrix {
    pub num_states: usize,
    /// Flat row-major counts `[from * num_states + to]`.
    pub counts: Vec<u32>,
    pub row_sums: Vec<u32>,
}

impl TokenTransitionMatrix {
    /// Build a transition matrix on the top `bucket_bits` of `T0` (default e.g. 6 -> 64 states,
    /// or 4 -> 16 body-archetype states, or 8 -> 256 states).
    pub fn from_tokens(tokens: &[KToken64], bucket_bits: u32) -> Self {
        let bits = bucket_bits.clamp(2, 10);
        let shift = 12 - bits;
        let num_states = 1usize << bits;
        let mut counts = vec![0u32; num_states * num_states];
        let mut row_sums = vec![0u32; num_states];
        if tokens.len() >= 2 {
            let mut prev = (tokens[0].t0() >> shift) as usize;
            for tok in &tokens[1..] {
                let curr = (tok.t0() >> shift) as usize;
                counts[prev * num_states + curr] += 1;
                row_sums[prev] += 1;
                prev = curr;
            }
        }
        Self {
            num_states,
            counts,
            row_sums,
        }
    }

    /// Smoothed conditional probability `P(to | from)`.
    #[inline]
    pub fn prob(&self, from: usize, to: usize, alpha: f64) -> f64 {
        let rs = self.row_sums[from] as f64;
        let c = self.counts[from * self.num_states + to] as f64;
        (c + alpha) / (rs + alpha * self.num_states as f64)
    }

    /// Empirical conditional Shannon entropy rate in bits per bar.
    pub fn entropy_rate_bits(&self) -> f64 {
        let total: f64 = self.row_sums.iter().map(|&v| v as f64).sum();
        if total <= 0.0 {
            return 0.0;
        }
        let mut h = 0.0;
        for i in 0..self.num_states {
            let rs = self.row_sums[i] as f64;
            if rs <= 0.0 {
                continue;
            }
            let mut hi = 0.0;
            let row = &self.counts[i * self.num_states..(i + 1) * self.num_states];
            for &c in row {
                if c > 0 {
                    let p = c as f64 / rs;
                    hi -= p * p.log2();
                }
            }
            h += (rs / total) * hi;
        }
        h
    }

    /// Power-iteration stationary distribution estimate.
    pub fn stationary_distribution(&self, iters: usize) -> Vec<f64> {
        let n = self.num_states;
        let mut pi = vec![1.0 / n as f64; n];
        let mut next = vec![0.0; n];
        for _ in 0..iters {
            next.fill(0.0);
            for i in 0..n {
                let rs = self.row_sums[i] as f64;
                if rs <= 0.0 {
                    continue;
                }
                let w = pi[i] / rs;
                let row = &self.counts[i * n..(i + 1) * n];
                for (j, &c) in row.iter().enumerate() {
                    if c > 0 {
                        next[j] += w * c as f64;
                    }
                }
            }
            let s: f64 = next.iter().sum();
            if s > 0.0 {
                for v in &mut next {
                    *v /= s;
                }
                core::mem::swap(&mut pi, &mut next);
            } else {
                break;
            }
        }
        pi
    }
}

/// Strategy archetype evaluated in the matrix backtester.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum StrategyKind {
    /// Moving-average crossover (fast < slow => trend follow).
    MomentumMa = 0,
    /// Mean-reversion Z-score band.
    MeanReversion = 1,
    /// Donchian/range breakout.
    Breakout = 2,
    /// Volatility-scaled trend.
    VolScaledTrend = 3,
}

/// Parameter specification for one row in a strategy sweep matrix.
#[derive(Clone, Copy, Debug)]
pub struct StrategySpec {
    pub kind: StrategyKind,
    pub fast_window: usize,
    pub slow_window: usize,
    /// Signal threshold (e.g., z-score or breakout sensitivity).
    pub threshold: f64,
    /// One-way transaction cost + slippage in basis points.
    pub cost_bps: f64,
}

/// Summary metrics for one strategy row.
#[derive(Clone, Copy, Debug, Default)]
pub struct BacktestMetrics {
    pub total_return: f64,
    pub cagr: f64,
    pub sharpe: f64,
    pub sortino: f64,
    pub calmar: f64,
    pub max_drawdown: f64,
    pub win_rate: f64,
    pub turnover: f64,
    pub final_equity: f64,
}

/// Generate a balanced default sweep grid of `count` strategies across all 4 archetypes.
pub fn default_strategy_grid(count: usize, cost_bps: f64) -> Vec<StrategySpec> {
    let mut specs = Vec::with_capacity(count);
    let fasts = [3, 5, 8, 12, 16, 20, 24, 32, 40, 48];
    let slows = [15, 25, 40, 60, 80, 100, 140, 180, 240, 300];
    let thresholds = [0.25, 0.5, 0.75, 1.0, 1.25, 1.5, 1.75, 2.0, 2.5, 3.0];

    let mut idx = 0usize;
    while specs.len() < count {
        let kind = match idx % 4 {
            0 => StrategyKind::MomentumMa,
            1 => StrategyKind::MeanReversion,
            2 => StrategyKind::Breakout,
            _ => StrategyKind::VolScaledTrend,
        };
        let f = fasts[(idx / 4) % fasts.len()];
        let mut s = slows[(idx / 40) % slows.len()];
        if s <= f {
            s = f + 12;
        }
        let th = thresholds[(idx / 400) % thresholds.len()];
        specs.push(StrategySpec {
            kind,
            fast_window: f,
            slow_window: s,
            threshold: th,
            cost_bps,
        });
        idx += 1;
    }
    specs
}

/// Vectorized matrix backtester using O(1) prefix sums for moving averages & variance.
pub fn run_backtest_sweep(
    candles: &[Candle],
    specs: &[StrategySpec],
    bars_per_year: f64,
) -> Vec<BacktestMetrics> {
    let n = candles.len();
    if n < 2 || specs.is_empty() {
        return vec![BacktestMetrics::default(); specs.len()];
    }

    // Precompute close returns and prefix sums of log-close and squared returns.
    let mut rets = vec![0.0f64; n];
    let mut p_prefix = vec![0.0f64; n + 1];
    let mut p2_prefix = vec![0.0f64; n + 1];
    let mut r2_prefix = vec![0.0f64; n + 1];

    for i in 0..n {
        let c = candles[i].close.max(1e-30);
        let lp = c.ln();
        p_prefix[i + 1] = p_prefix[i] + lp;
        p2_prefix[i + 1] = p2_prefix[i] + lp * lp;
        if i > 0 {
            let prev = candles[i - 1].close.max(1e-30);
            let r = (c - prev) / prev;
            rets[i] = r;
            r2_prefix[i + 1] = r2_prefix[i] + r * r;
        } else {
            r2_prefix[1] = 0.0;
        }
    }

    let ann_factor = bars_per_year.max(1.0);
    let sqrt_ann = ann_factor.sqrt();
    let years = (n as f64) / ann_factor;

    let mut results = Vec::with_capacity(specs.len());

    for spec in specs {
        let fw = spec.fast_window.clamp(1, n - 1);
        let sw = spec.slow_window.clamp(fw + 1, n);
        let cost = spec.cost_bps * 1e-4;

        let mut pos = 0.0f64;
        let mut equity = 1.0f64;
        let mut peak = 1.0f64;
        let mut max_dd = 0.0f64;

        let mut sum_r = 0.0f64;
        let mut sum_r2 = 0.0f64;
        let mut sum_neg2 = 0.0f64;
        let mut wins = 0u64;
        let mut active_bars = 0u64;
        let mut turnover = 0.0f64;

        for t in 1..n {
            // Strictly causal: signal formed using information up to bar t-1 applies to return at bar t
            let r = rets[t];
            let strat_ret = pos * r;
            let bar_pnl = strat_ret;

            sum_r += bar_pnl;
            sum_r2 += bar_pnl * bar_pnl;
            if bar_pnl < 0.0 {
                sum_neg2 += bar_pnl * bar_pnl;
            }
            if pos != 0.0 {
                active_bars += 1;
                if bar_pnl > 0.0 {
                    wins += 1;
                }
            }

            equity *= (1.0 + bar_pnl).max(1e-12);
            if equity > peak {
                peak = equity;
            }
            let dd = (peak - equity) / peak;
            if dd > max_dd {
                max_dd = dd;
            }

            // Compute next target position at close of bar t (for bar t+1)
            if t >= sw {
                let f_mean = (p_prefix[t + 1] - p_prefix[t + 1 - fw]) / (fw as f64);
                let s_mean = (p_prefix[t + 1] - p_prefix[t + 1 - sw]) / (sw as f64);
                let diff = f_mean - s_mean;
                let s_var = ((p2_prefix[t + 1] - p2_prefix[t + 1 - sw]) / (sw as f64)
                    - s_mean * s_mean)
                    .max(1e-12);
                let s_std = s_var.sqrt();

                let target = match spec.kind {
                    StrategyKind::MomentumMa => {
                        if diff > 0.0 {
                            1.0
                        } else if diff < 0.0 {
                            -1.0
                        } else {
                            0.0
                        }
                    }
                    StrategyKind::MeanReversion => {
                        let lp = p_prefix[t + 1] - p_prefix[t];
                        let z = (lp - s_mean) / s_std;
                        if z < -spec.threshold * 0.5 {
                            1.0
                        } else if z > spec.threshold * 0.5 {
                            -1.0
                        } else {
                            0.0
                        }
                    }
                    StrategyKind::Breakout => {
                        let lp = p_prefix[t + 1] - p_prefix[t];
                        if lp > s_mean + spec.threshold * 0.35 * s_std {
                            1.0
                        } else if lp < s_mean - spec.threshold * 0.35 * s_std {
                            -1.0
                        } else {
                            pos
                        }
                    }
                    StrategyKind::VolScaledTrend => {
                        let rvar = ((r2_prefix[t + 1] - r2_prefix[t + 1 - sw]) / (sw as f64))
                            .max(1e-10);
                        let vol = rvar.sqrt();
                        let scale = (0.01 / vol).clamp(0.25, 2.0);
                        if diff > 0.0 {
                            scale
                        } else {
                            -scale
                        }
                    }
                };

                let trade = (target - pos).abs();
                if trade > 0.0 {
                    equity *= (1.0 - trade * cost).max(1e-12);
                    turnover += trade;
                    pos = target;
                }
            }
        }

        let nf = (n - 1) as f64;
        let mean_r = sum_r / nf;
        let var_r = (sum_r2 / nf - mean_r * mean_r).max(1e-18);
        let std_r = var_r.sqrt();
        let downside = (sum_neg2 / nf).max(1e-18).sqrt();

        let sharpe = (mean_r / std_r) * sqrt_ann;
        let sortino = (mean_r / downside) * sqrt_ann;
        let total_return = equity - 1.0;
        let cagr = if years > 0.0 {
            equity.max(1e-12).powf(1.0 / years) - 1.0
        } else {
            0.0
        };
        let calmar = if max_dd > 1e-6 { cagr / max_dd } else { 0.0 };
        let win_rate = if active_bars > 0 {
            wins as f64 / active_bars as f64
        } else {
            0.0
        };

        results.push(BacktestMetrics {
            total_return,
            cagr,
            sharpe,
            sortino,
            calmar,
            max_drawdown: max_dd,
            win_rate,
            turnover: turnover / nf,
            final_equity: equity,
        });
    }

    results
}

/// Compute the equity curve of a single strategy spec (used for interactive web charts).
pub fn strategy_equity_curve(candles: &[Candle], spec: StrategySpec) -> Vec<f64> {
    let n = candles.len();
    let mut curve = vec![1.0; n];
    if n < 2 {
        return curve;
    }
    let fw = spec.fast_window.clamp(1, n - 1);
    let sw = spec.slow_window.clamp(fw + 1, n);
    let cost = spec.cost_bps * 1e-4;
    let mut p_prefix = vec![0.0f64; n + 1];
    let mut p2_prefix = vec![0.0f64; n + 1];
    for i in 0..n {
        let lp = candles[i].close.max(1e-30).ln();
        p_prefix[i + 1] = p_prefix[i] + lp;
        p2_prefix[i + 1] = p2_prefix[i] + lp * lp;
    }

    let mut pos = 0.0f64;
    let mut equity = 1.0f64;
    for t in 1..n {
        let prev = candles[t - 1].close.max(1e-30);
        let r = (candles[t].close.max(1e-30) - prev) / prev;
        equity *= (1.0 + pos * r).max(1e-12);
        if t >= sw {
            let f_mean = (p_prefix[t + 1] - p_prefix[t + 1 - fw]) / (fw as f64);
            let s_mean = (p_prefix[t + 1] - p_prefix[t + 1 - sw]) / (sw as f64);
            let s_std = ((p2_prefix[t + 1] - p2_prefix[t + 1 - sw]) / (sw as f64)
                - s_mean * s_mean)
                .max(1e-12)
                .sqrt();
            let lp = p_prefix[t + 1] - p_prefix[t];
            let target = match spec.kind {
                StrategyKind::MomentumMa | StrategyKind::VolScaledTrend => {
                    if f_mean > s_mean { 1.0 } else { -1.0 }
                }
                StrategyKind::MeanReversion => {
                    let z = (lp - s_mean) / s_std;
                    if z < -spec.threshold * 0.5 { 1.0 } else if z > spec.threshold * 0.5 { -1.0 } else { 0.0 }
                }
                StrategyKind::Breakout => {
                    if lp > s_mean + spec.threshold * 0.35 * s_std { 1.0 }
                    else if lp < s_mean - spec.threshold * 0.35 * s_std { -1.0 }
                    else { pos }
                }
            };
            let trade = (target - pos).abs();
            if trade > 0.0 {
                equity *= (1.0 - trade * cost).max(1e-12);
                pos = target;
            }
        }
        curve[t] = equity;
    }
    curve
}

/// Multi-core parallel matrix backtester using zero-dependency `std::thread::scope`.
/// Produces bit-identical results to `run_backtest_sweep`.
pub fn run_backtest_sweep_parallel(
    candles: &[Candle],
    specs: &[StrategySpec],
    bars_per_year: f64,
    num_threads: usize,
) -> Vec<BacktestMetrics> {
    let t = num_threads.max(1);
    if t == 1 || specs.len() < 16 {
        return run_backtest_sweep(candles, specs, bars_per_year);
    }
    let chunk_size = (specs.len() + t - 1) / t;
    let mut results = vec![BacktestMetrics::default(); specs.len()];
    std::thread::scope(|s| {
        let mut handles = Vec::new();
        for (spec_chunk, out_chunk) in specs.chunks(chunk_size).zip(results.chunks_mut(chunk_size)) {
            handles.push(s.spawn(move || {
                let r = run_backtest_sweep(candles, spec_chunk, bars_per_year);
                out_chunk.copy_from_slice(&r);
            }));
        }
        for h in handles {
            let _ = h.join();
        }
    });
    results
}
