//! Strong Zero-Weight Probabilistic Forecaster:
//! HAR-RV (Corsi 2009) + Leverage Term (5x5 Cholesky Ridge OLS)
//! + Context-Tree Weighting / Hierarchical Token Transitions (Willems 1995)
//! + Risk Metrics (`p05`, `p95`, `var95_pct`, `cvar95_pct` Expected Shortfall).

use crate::canonical::{from_canonical_log, to_canonical, Candle, CanonicalBar};
use crate::lattice::{KToken64, Tier};
use crate::volatility::{bar_variance_proxy, rogers_satchell_var, CausalState};

/// Deterministic SplitMix64 PRNG (zero dependencies, cross-platform reproducible).
#[derive(Clone, Debug)]
struct Rng(u64);

impl Rng {
    #[inline]
    fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    #[inline]
    fn next_f64(&mut self) -> f64 {
        ((self.next_u64() >> 11) as f64) * (1.0 / ((1u64 << 53) as f64))
    }

    #[inline]
    fn next_usize(&mut self, bound: usize) -> usize {
        if bound <= 1 {
            return 0;
        }
        (self.next_u64() as usize) % bound
    }
}

/// Output of a multi-path Monte Carlo rollout in TCS-1 token space.
#[derive(Clone, Debug)]
pub struct ForecastResult {
    pub horizon: usize,
    pub num_paths: usize,
    pub median: Vec<f64>,
    pub p05: Vec<f64>,
    pub p10: Vec<f64>,
    pub p25: Vec<f64>,
    pub p75: Vec<f64>,
    pub p90: Vec<f64>,
    pub p95: Vec<f64>,
    pub pred_volatility: Vec<f64>,
    pub prob_up: Vec<f64>,
    /// Horizon-end 95% Value at Risk as positive loss fraction (e.g., 0.04 = 4% loss).
    pub var95_pct: f64,
    /// Horizon-end 95% Conditional VaR / Expected Shortfall (always >= var95_pct).
    pub cvar95_pct: f64,
    /// In-sample R^2 of the causal HAR-RV variance regression.
    pub har_r2: f64,
    pub sample_ohlc: Vec<Candle>,
}

/// Fitted 5-parameter HAR-RV + Leverage model:
/// `log(v_{t+1}) = w + b_d * lv_d + b_w * lv_w + b_m * lv_m + gamma * I(b_t < 0)`
#[derive(Clone, Copy, Debug)]
struct HarRvModel {
    beta: [f64; 5],
    r2: f64,
}

impl Default for HarRvModel {
    fn default() -> Self {
        Self {
            beta: [-0.5, 0.35, 0.30, 0.25, 0.15],
            r2: 0.0,
        }
    }
}

/// Solve `A x = b` for symmetric positive definite 5x5 matrix `A` via Cholesky decomposition.
fn solve_spd_5x5(mut a: [[f64; 5]; 5], b: [f64; 5]) -> [f64; 5] {
    let mut l = [[0.0f64; 5]; 5];
    // Ensure strong ridge stability
    for i in 0..5 {
        a[i][i] += 1e-4;
    }
    for i in 0..5 {
        for j in 0..=i {
            let mut sum = a[i][j];
            for k in 0..j {
                sum -= l[i][k] * l[j][k];
            }
            if i == j {
                l[i][j] = sum.max(1e-8).sqrt();
            } else {
                l[i][j] = sum / l[j][j].max(1e-8);
            }
        }
    }
    let mut y = [0.0f64; 5];
    for i in 0..5 {
        let mut sum = b[i];
        for k in 0..i {
            sum -= l[i][k] * y[k];
        }
        y[i] = sum / l[i][i].max(1e-8);
    }
    let mut x = [0.0f64; 5];
    for i in (0..5).rev() {
        let mut sum = y[i];
        for k in (i + 1)..5 {
            sum -= l[k][i] * x[k];
        }
        x[i] = sum / l[i][i].max(1e-8);
    }
    x
}

fn fit_har_rv(vars: &[f64], bodies: &[f64]) -> HarRvModel {
    let n = vars.len();
    if n < 30 {
        return HarRvModel::default();
    }
    let mut log_v = vec![0.0f64; n];
    for i in 0..n {
        log_v[i] = vars[i].max(1e-10).ln();
    }

    let mut xtx = [[0.0f64; 5]; 5];
    let mut xty = [0.0f64; 5];
    let mut ys = Vec::with_capacity(n);
    let mut xs = Vec::with_capacity(n);

    for t in 21..(n - 1) {
        let lv_d = log_v[t];
        let lv_w = log_v[t - 4..=t].iter().sum::<f64>() / 5.0;
        let lv_m = log_v[t - 21..=t].iter().sum::<f64>() / 22.0;
        let lev = if bodies[t] < 0.0 { 1.0 } else { 0.0 };
        let x = [1.0, lv_d, lv_w, lv_m, lev];
        let y = log_v[t + 1];
        xs.push(x);
        ys.push(y);
        for i in 0..5 {
            xty[i] += x[i] * y;
            for j in 0..5 {
                xtx[i][j] += x[i] * x[j];
            }
        }
    }

    // Ridge penalty on slope terms to prevent overfitting on noisy bars
    for i in 1..5 {
        xtx[i][i] += 2.0;
    }
    let mut beta = solve_spd_5x5(xtx, xty);
    let nf = ys.len().max(1) as f64;
    let mean_y = ys.iter().sum::<f64>() / nf;

    // Bound L1 persistence sum so multi-step variance never explodes, and recalibrate intercept
    let psum = beta[1].abs() + beta[2].abs() + beta[3].abs();
    if psum > 0.96 {
        let scale = 0.96 / psum;
        beta[1] *= scale;
        beta[2] *= scale;
        beta[3] *= scale;
        let mut mean_x = [0.0f64; 5];
        for x in &xs {
            for k in 1..5 {
                mean_x[k] += x[k];
            }
        }
        for k in 1..5 {
            mean_x[k] /= nf;
        }
        beta[0] = mean_y - (1..5).map(|k| beta[k] * mean_x[k]).sum::<f64>();
    }
    let mut ss_res = 0.0;
    let mut ss_tot = 0.0;
    for (x, &y) in xs.iter().zip(ys.iter()) {
        let pred: f64 = (0..5).map(|k| beta[k] * x[k]).sum();
        ss_res += (y - pred) * (y - pred);
        ss_tot += (y - mean_y) * (y - mean_y);
    }
    let r2 = if ss_tot > 1e-12 {
        (1.0 - ss_res / ss_tot).clamp(0.0, 1.0)
    } else {
        0.0
    };
    HarRvModel { beta, r2 }
}

/// Bucket a canonical bar into 28 directional+range archetype states.
#[inline]
fn archetype_bucket(cb: &CanonicalBar, sigma: f64) -> usize {
    let s = sigma.max(1e-8);
    let zb = cb.b / s;
    let b_bin = if zb < -1.5 {
        0
    } else if zb < -0.6 {
        1
    } else if zb < -0.15 {
        2
    } else if zb <= 0.15 {
        3
    } else if zb <= 0.6 {
        4
    } else if zb <= 1.5 {
        5
    } else {
        6
    };
    let r = (cb.b.abs() + cb.u + cb.d) / s;
    let r_bin = if r < 0.8 {
        0
    } else if r < 1.6 {
        1
    } else if r < 2.8 {
        2
    } else {
        3
    };
    b_bin * 4 + r_bin
}

const NUM_STATES: usize = 28;

/// Run a strictly causal HAR-RV + Context-Tree Weighting Monte Carlo forecast.
pub fn forecast_mc(
    history: &[Candle],
    horizon: usize,
    num_paths: usize,
    dt_ref: f64,
    seed: u64,
) -> ForecastResult {
    let h = horizon.max(1);
    let np = num_paths.max(1);
    if history.is_empty() {
        return ForecastResult {
            horizon: h,
            num_paths: np,
            median: vec![1.0; h],
            p05: vec![1.0; h],
            p10: vec![1.0; h],
            p25: vec![1.0; h],
            p75: vec![1.0; h],
            p90: vec![1.0; h],
            p95: vec![1.0; h],
            pred_volatility: vec![0.0; h],
            prob_up: vec![0.5; h],
            var95_pct: 0.0,
            cvar95_pct: 0.0,
            har_r2: 0.0,
            sample_ohlc: vec![Candle::new(1.0, 1.0, 1.0, 1.0, 0.0); h],
        };
    }

    let mut state = CausalState::new(history[0].sanitize().open, 0.01, history[0].sanitize().volume.max(1.0));
    let mut tokens_state = Vec::with_capacity(history.len());
    let mut norm_bars: Vec<CanonicalBar> = Vec::with_capacity(history.len());
    let mut bucket_members: Vec<Vec<usize>> = vec![Vec::new(); NUM_STATES];
    let mut raw_vars = Vec::with_capacity(history.len());
    let mut raw_bodies = Vec::with_capacity(history.len());

    let mut trans1 = vec![0u32; NUM_STATES * NUM_STATES];
    let mut trans1_sum = vec![0u32; NUM_STATES];
    let mut prev_s: Option<usize> = None;
    let mut prev_prev_s: Option<usize> = None;
    let mut pair_history: Vec<(u16, u8)> = Vec::with_capacity(history.len());

    for (i, raw) in history.iter().enumerate() {
        let cb_raw = to_canonical(raw, state.prev_close(), state.vol_baseline(), dt_ref);
        let tok = KToken64::pack_canonical(&cb_raw, state.sigma);
        let cb_hat = tok.unpack_prefix(state.sigma, Tier::T2);
        let s = state.sigma.max(1e-8);
        let st = archetype_bucket(&cb_hat, s);

        let vbar = (rogers_satchell_var(&cb_hat) + 0.5 * cb_hat.b * cb_hat.b + cb_hat.g * cb_hat.g).max(1e-10);
        raw_vars.push(vbar);
        raw_bodies.push(cb_hat.b);

        norm_bars.push(CanonicalBar {
            g: cb_hat.g / s,
            b: cb_hat.b / s,
            u: cb_hat.u / s,
            d: cb_hat.d / s,
            dv: cb_hat.dv,
            psi: cb_hat.psi,
            dt_log: cb_hat.dt_log,
            ofi: cb_hat.ofi,
        });
        bucket_members[st].push(i);
        tokens_state.push(st);

        if let Some(ps) = prev_s {
            trans1[ps * NUM_STATES + st] += 1;
            trans1_sum[ps] += 1;
            if let Some(pps) = prev_prev_s {
                pair_history.push(((pps * NUM_STATES + ps) as u16, st as u8));
            }
        }
        prev_prev_s = prev_s;
        prev_s = Some(st);
        state.update(&cb_hat);
    }

    let har = fit_har_rv(&raw_vars, &raw_bodies);

    // Precompute deterministic HAR-RV variance multiplier curve relative to current state sigma
    let mut har_sigma_path = vec![state.sigma; h];
    let mut hist_lv: Vec<f64> = raw_vars
        .iter()
        .rev()
        .take(22)
        .map(|v| v.max(1e-10).ln())
        .collect();
    hist_lv.reverse();
    let last_neg = *raw_bodies.last().unwrap_or(&0.0) < 0.0;
    let p_neg = raw_bodies.iter().filter(|&&b| b < 0.0).count() as f64 / raw_bodies.len().max(1) as f64;
    for t in 0..h {
        let m = hist_lv.len();
        let lv_d = hist_lv[m - 1];
        let lv_w = hist_lv[m.saturating_sub(5)..].iter().sum::<f64>() / m.min(5) as f64;
        let lv_m = hist_lv[m.saturating_sub(22)..].iter().sum::<f64>() / m.min(22) as f64;
        let lev = if t == 0 { if last_neg { 1.0 } else { 0.0 } } else { p_neg };
        let pred_lv = (har.beta[0] + har.beta[1] * lv_d + har.beta[2] * lv_w + har.beta[3] * lv_m + har.beta[4] * lev)
            .clamp(-22.0, -1.4);
        har_sigma_path[t] = pred_lv.exp().sqrt().clamp(1e-5, 0.5);
        hist_lv.push(pred_lv);
        if hist_lv.len() > 22 {
            hist_lv.remove(0);
        }
    }

    let mut ctx2_next: Vec<Vec<u8>> = vec![Vec::new(); NUM_STATES * NUM_STATES];
    for &(ctx, nxt) in &pair_history {
        ctx2_next[ctx as usize].push(nxt);
    }

    let last_close = state.prev_close();
    let last_s = *tokens_state.last().unwrap_or(&12);
    let prev_s_init = if tokens_state.len() >= 2 {
        tokens_state[tokens_state.len() - 2]
    } else {
        last_s
    };
    let all_len = norm_bars.len();

    let mut rng = Rng(seed ^ 0x5443_5331_2026_u64);
    let mut step_prices = vec![0.0f64; h * np];
    let mut step_vars = vec![0.0f64; h * np];
    let mut sample_ohlc = Vec::with_capacity(h);

    for p in 0..np {
        let mut sim_state = state;
        let mut cur_s = last_s;
        let mut prv_s = prev_s_init;

        for t in 0..h {
            // CTW-style hierarchical context blend: Order-2 -> Order-1 -> global empirical
            let ctx2_idx = prv_s * NUM_STATES + cur_s;
            let n2 = ctx2_next[ctx2_idx].len();
            let w2 = (n2 as f64) / (n2 as f64 + 6.0);
            let rs = trans1_sum[cur_s];
            let w1 = (rs as f64) / (rs as f64 + 4.0);

            let nxt_s = if n2 > 0 && rng.next_f64() < w2 {
                let list = &ctx2_next[ctx2_idx];
                list[rng.next_usize(n2)] as usize
            } else if rs > 0 && rng.next_f64() < w1 {
                let target = rng.next_usize(rs as usize) as u32;
                let row = &trans1[cur_s * NUM_STATES..(cur_s + 1) * NUM_STATES];
                let mut acc = 0u32;
                let mut chosen = cur_s;
                for (j, &c) in row.iter().enumerate() {
                    acc += c;
                    if target < acc {
                        chosen = j;
                        break;
                    }
                }
                chosen
            } else {
                tokens_state[rng.next_usize(all_len)]
            };

            let members = &bucket_members[nxt_s];
            let bar_idx = if !members.is_empty() {
                members[rng.next_usize(members.len())]
            } else {
                rng.next_usize(all_len)
            };

            let nb = &norm_bars[bar_idx];
            // Blend causal EWMA sigma with HAR-RV predicted volatility scale
            let sc = 0.5 * sim_state.sigma + 0.5 * har_sigma_path[t];
            let cb = CanonicalBar {
                g: nb.g * sc,
                b: nb.b * sc,
                u: nb.u * sc,
                d: nb.d * sc,
                dv: nb.dv,
                psi: nb.psi,
                dt_log: nb.dt_log,
                ofi: nb.ofi,
            };

            let (candle, _, _) = from_canonical_log(&cb, sim_state.log_close, sim_state.log_vol, dt_ref);
            let bvar = bar_variance_proxy(&cb);
            sim_state.update(&cb);

            step_prices[t * np + p] = candle.close;
            step_vars[t * np + p] = bvar;
            if p == 0 {
                sample_ohlc.push(candle);
            }

            prv_s = cur_s;
            cur_s = nxt_s;
        }
    }

    let mut median = vec![0.0; h];
    let mut p05 = vec![0.0; h];
    let mut p10 = vec![0.0; h];
    let mut p25 = vec![0.0; h];
    let mut p75 = vec![0.0; h];
    let mut p90 = vec![0.0; h];
    let mut p95 = vec![0.0; h];
    let mut pred_volatility = vec![0.0; h];
    let mut prob_up = vec![0.0; h];

    let mut buf = vec![0.0; np];
    for t in 0..h {
        buf.copy_from_slice(&step_prices[t * np..(t + 1) * np]);
        buf.sort_by(|a, b| a.partial_cmp(b).unwrap_or(core::cmp::Ordering::Equal));
        let q = |prob: f64| -> f64 {
            let idx = (prob * (np - 1) as f64).round() as usize;
            buf[idx.min(np - 1)]
        };
        p05[t] = q(0.05);
        p10[t] = q(0.10);
        p25[t] = q(0.25);
        median[t] = q(0.50);
        p75[t] = q(0.75);
        p90[t] = q(0.90);
        p95[t] = q(0.95);

        let vmean: f64 = step_vars[t * np..(t + 1) * np].iter().sum::<f64>() / np as f64;
        pred_volatility[t] = vmean.max(0.0).sqrt();
        let up_cnt = buf.iter().filter(|&&c| c > last_close).count();
        prob_up[t] = up_cnt as f64 / np as f64;
    }

    // Horizon-end 95% VaR and CVaR (Expected Shortfall)
    let mut losses: Vec<f64> = step_prices[(h - 1) * np..h * np]
        .iter()
        .map(|&p| (last_close - p) / last_close.max(1e-30))
        .collect();
    losses.sort_by(|a, b| a.partial_cmp(b).unwrap_or(core::cmp::Ordering::Equal));
    let var_idx = ((0.95 * (np - 1) as f64).round() as usize).min(np - 1);
    let var95_pct = losses[var_idx];
    let tail = &losses[var_idx..];
    let cvar95_pct = if !tail.is_empty() {
        tail.iter().sum::<f64>() / tail.len() as f64
    } else {
        var95_pct
    };

    ForecastResult {
        horizon: h,
        num_paths: np,
        median,
        p05,
        p10,
        p25,
        p75,
        p90,
        p95,
        pred_volatility,
        prob_up,
        var95_pct,
        cvar95_pct: cvar95_pct.max(var95_pct),
        har_r2: har.r2,
        sample_ohlc,
    }
}
