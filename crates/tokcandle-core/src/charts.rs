//! Universal chart representation functors:
//! OHLCV, Heikin-Ashi, Renko, Range, Kagi, Point & Figure, Volume, Dollar, and Tick bars.
//! Every chart functor produces strictly arbitrage-free `Candle`s ready for `KToken64`.

use crate::canonical::Candle;

/// Supported financial chart types under TCS-1.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum ChartType {
    Ohlcv = 0,
    HeikinAshi = 1,
    Renko = 2,
    Range = 3,
    Kagi = 4,
    PointAndFigure = 5,
    VolumeBar = 6,
    DollarBar = 7,
    TickBar = 8,
    LineBreak = 9,
    ImbalanceBar = 10,
    Footprint = 11,
}

impl ChartType {
    pub fn from_u8(v: u8) -> Self {
        match v {
            0 => Self::Ohlcv,
            1 => Self::HeikinAshi,
            2 => Self::Renko,
            3 => Self::Range,
            4 => Self::Kagi,
            5 => Self::PointAndFigure,
            6 => Self::VolumeBar,
            7 => Self::DollarBar,
            8 => Self::TickBar,
            9 => Self::LineBreak,
            10 => Self::ImbalanceBar,
            11 => Self::Footprint,
            _ => Self::Ohlcv,
        }
    }

    pub fn from_str_name(s: &str) -> Option<Self> {
        match s.to_ascii_lowercase().replace(['-', '_', ' '], "").as_str() {
            "ohlcv" | "candle" | "candlestick" | "kline" => Some(Self::Ohlcv),
            "heikinashi" | "ha" => Some(Self::HeikinAshi),
            "renko" => Some(Self::Renko),
            "range" => Some(Self::Range),
            "kagi" => Some(Self::Kagi),
            "pointandfigure" | "pnf" | "pf" => Some(Self::PointAndFigure),
            "volumebar" | "volume" | "vol" => Some(Self::VolumeBar),
            "dollarbar" | "dollar" | "amount" => Some(Self::DollarBar),
            "tickbar" | "tick" => Some(Self::TickBar),
            "linebreak" | "threelinebreak" | "3lb" => Some(Self::LineBreak),
            "imbalancebar" | "imbalance" | "vib" | "tib" => Some(Self::ImbalanceBar),
            "footprint" | "delta" | "orderflow" => Some(Self::Footprint),
            _ => None,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Ohlcv => "ohlcv",
            Self::HeikinAshi => "heikin_ashi",
            Self::Renko => "renko",
            Self::Range => "range",
            Self::Kagi => "kagi",
            Self::PointAndFigure => "point_and_figure",
            Self::VolumeBar => "volume_bar",
            Self::DollarBar => "dollar_bar",
            Self::TickBar => "tick_bar",
            Self::LineBreak => "line_break",
            Self::ImbalanceBar => "imbalance_bar",
            Self::Footprint => "footprint",
        }
    }
}

/// Convert raw OHLCV candles into any supported chart representation.
///
/// `param`:
/// - `Ohlcv` / `HeikinAshi`: ignored.
/// - `Renko`: brick size (absolute if > 0; auto-estimated as median true range if <= 0).
/// - `Range`: range bar height (auto-estimated if <= 0).
/// - `Kagi`: reversal percentage in log-return space (default 0.015 if <= 0).
/// - `PointAndFigure`: box size (absolute if > 0; auto if <= 0), reversal = 3 boxes.
/// - `VolumeBar`: target cumulative volume per bar (auto if <= 0).
/// - `DollarBar`: target cumulative dollar amount per bar (auto if <= 0).
/// - `TickBar`: number of input bars aggregated per tick bar (default 5 if <= 0).
pub fn convert_chart(bars: &[Candle], chart_type: ChartType, param: f64) -> Vec<Candle> {
    if bars.is_empty() {
        return Vec::new();
    }
    match chart_type {
        ChartType::Ohlcv => bars.iter().map(|b| b.sanitize()).collect(),
        ChartType::HeikinAshi => to_heikin_ashi(bars),
        ChartType::Renko => {
            let brick = if param > 0.0 { param } else { auto_brick_size(bars, 0.75) };
            to_renko(bars, brick)
        }
        ChartType::Range => {
            let r = if param > 0.0 { param } else { auto_brick_size(bars, 1.25) };
            to_range_bars(bars, r)
        }
        ChartType::Kagi => {
            let rev = if param > 0.0 { param } else { 0.015 };
            to_kagi(bars, rev)
        }
        ChartType::PointAndFigure => {
            let box_size = if param > 0.0 { param } else { auto_brick_size(bars, 0.9) };
            to_point_and_figure(bars, box_size, 3)
        }
        ChartType::VolumeBar => {
            let target = if param.is_finite() && param > 0.0 {
                param
            } else {
                let total: f64 = bars.iter().map(|b| b.sanitize().volume).sum();
                (total / (bars.len() as f64 / 4.0).max(1.0)).max(1.0)
            };
            to_volume_bars(bars, target)
        }
        ChartType::DollarBar => {
            let target = if param.is_finite() && param > 0.0 {
                param
            } else {
                let total: f64 = bars.iter().map(|b| b.sanitize().amount).sum();
                (total / (bars.len() as f64 / 4.0).max(1.0)).max(1.0)
            };
            to_dollar_bars(bars, target)
        }
        ChartType::TickBar => {
            let step = if param >= 1.0 { param.round() as usize } else { 5 };
            to_tick_bars(bars, step.max(1))
        }
        ChartType::LineBreak => {
            let n_lines = if param >= 1.0 { param.round() as usize } else { 3 };
            to_line_break(bars, n_lines.max(1))
        }
        ChartType::ImbalanceBar => to_imbalance_bars(bars, if param > 0.0 { param } else { 3.5 }),
        ChartType::Footprint => to_footprint_bars(bars),
    }
}

fn auto_brick_size(bars: &[Candle], mult: f64) -> f64 {
    let mut ranges: Vec<f64> = bars
        .iter()
        .map(|b| {
            let s = b.sanitize();
            (s.high - s.low).max(s.close * 1e-4)
        })
        .collect();
    ranges.sort_by(|a, b| a.partial_cmp(b).unwrap_or(core::cmp::Ordering::Equal));
    let med = ranges[ranges.len() / 2];
    (med * mult).max(bars[0].sanitize().close * 1e-4)
}

/// Heikin-Ashi smoothed candlesticks (exact arbitrage-free definition).
pub fn to_heikin_ashi(bars: &[Candle]) -> Vec<Candle> {
    let mut out = Vec::with_capacity(bars.len());
    let mut prev_ha_open = 0.0;
    let mut prev_ha_close = 0.0;
    for (i, raw) in bars.iter().enumerate() {
        let b = raw.sanitize();
        let ha_close = 0.25 * (b.open + b.high + b.low + b.close);
        let ha_open = if i == 0 {
            0.5 * (b.open + b.close)
        } else {
            0.5 * (prev_ha_open + prev_ha_close)
        };
        let ha_high = b.high.max(ha_open).max(ha_close);
        let ha_low = b.low.min(ha_open).min(ha_close);
        out.push(Candle {
            open: ha_open,
            high: ha_high,
            low: ha_low,
            close: ha_close,
            volume: b.volume,
            amount: b.amount,
            duration_secs: b.duration_secs,
            ofi: b.ofi,
        });
        prev_ha_open = ha_open;
        prev_ha_close = ha_close;
    }
    out
}

/// Renko brick generator with exact accumulated volume, amount, and duration.
pub fn to_renko(bars: &[Candle], brick_size: f64) -> Vec<Candle> {
    if bars.is_empty() {
        return Vec::new();
    }
    let brick_size = if brick_size.is_finite() && brick_size > 0.0 { brick_size } else { 1e-4 };
    let mut out = Vec::new();
    let first = bars[0].sanitize();
    let mut anchor = first.close;
    let mut acc_vol = 0.0;
    let mut acc_amt = 0.0;
    let mut acc_dur = 0.0;

    for raw in bars {
        let b = raw.sanitize();
        acc_vol += b.volume;
        acc_amt += b.amount;
        acc_dur += b.duration_secs.max(1.0);

        let diff = b.close - anchor;
        let n_bricks = (diff.abs() / brick_size).floor() as usize;
        if n_bricks > 0 {
            let capped = n_bricks.min(64);
            let dir = if diff >= 0.0 { 1.0 } else { -1.0 };
            let vol_per = acc_vol / capped as f64;
            let amt_per = acc_amt / capped as f64;
            let dur_per = acc_dur / capped as f64;
            for _ in 0..capped {
                let open = anchor;
                let close = (anchor + dir * brick_size).max(1e-12);
                let high = open.max(close);
                let low = open.min(close);
                out.push(Candle::with_meta(open, high, low, close, vol_per, amt_per, dur_per, dir));
                anchor = close;
            }
            acc_vol = 0.0;
            acc_amt = 0.0;
            acc_dur = 0.0;
        }
    }
    if out.is_empty() {
        out.push(first);
    }
    out
}

/// Range bars where each completed bar spans at least `range_size`.
pub fn to_range_bars(bars: &[Candle], range_size: f64) -> Vec<Candle> {
    if bars.is_empty() {
        return Vec::new();
    }
    let range_size = if range_size.is_finite() && range_size > 0.0 { range_size } else { 1e-4 };
    let mut out = Vec::new();
    let first = bars[0].sanitize();
    let mut open = first.open;
    let mut high = first.high;
    let mut low = first.low;
    let mut close = first.close;
    let mut vol = 0.0;
    let mut amt = 0.0;
    let mut dur = 0.0;

    for raw in bars {
        let b = raw.sanitize();
        high = high.max(b.high);
        low = low.min(b.low);
        close = b.close;
        vol += b.volume;
        amt += b.amount;
        dur += b.duration_secs.max(1.0);
        if high - low >= range_size {
            out.push(Candle::with_meta(open, high, low, close, vol, amt, dur, b.ofi));
            open = close;
            high = close;
            low = close;
            vol = 0.0;
            amt = 0.0;
            dur = 0.0;
        }
    }
    if out.is_empty() || vol > 0.0 {
        out.push(Candle::with_meta(open, high, low, close, vol, amt, dur, 0.0));
    }
    out
}

/// Kagi swing-line chart encoded as arbitrage-free directional bars.
/// `reversal_log`: log-price reversal threshold (e.g., 0.015 for ~1.5%).
pub fn to_kagi(bars: &[Candle], reversal_log: f64) -> Vec<Candle> {
    if bars.is_empty() {
        return Vec::new();
    }
    let reversal_log = if reversal_log.is_finite() && reversal_log > 0.0 { reversal_log } else { 0.015 };
    let mut out = Vec::new();
    let first = bars[0].sanitize();
    let mut dir = 0i8; // +1 yang (up), -1 yin (down)
    let mut line_open = first.close;
    let mut extreme = first.close;
    let mut vol = first.volume;
    let mut amt = first.amount;
    let mut dur = first.duration_secs.max(1.0);

    for raw in bars.iter().skip(1) {
        let b = raw.sanitize();
        let ret = (b.close / extreme).ln();
        vol += b.volume;
        amt += b.amount;
        dur += b.duration_secs.max(1.0);

        if dir == 0 {
            if ret.abs() >= reversal_log {
                dir = if ret > 0.0 { 1 } else { -1 };
                extreme = b.close;
            }
        } else if dir > 0 {
            if b.close > extreme {
                extreme = b.close;
            } else if (extreme / b.close).ln() >= reversal_log {
                let high = line_open.max(extreme);
                let low = line_open.min(extreme);
                out.push(Candle::with_meta(line_open, high, low, extreme, vol, amt, dur, 1.0));
                line_open = extreme;
                extreme = b.close;
                dir = -1;
                vol = 0.0;
                amt = 0.0;
                dur = 0.0;
            }
        } else if b.close < extreme {
            extreme = b.close;
        } else if (b.close / extreme).ln() >= reversal_log {
            let high = line_open.max(extreme);
            let low = line_open.min(extreme);
            out.push(Candle::with_meta(line_open, high, low, extreme, vol, amt, dur, -1.0));
            line_open = extreme;
            extreme = b.close;
            dir = 1;
            vol = 0.0;
            amt = 0.0;
            dur = 0.0;
        }
    }
    let high = line_open.max(extreme);
    let low = line_open.min(extreme);
    out.push(Candle::with_meta(line_open, high, low, extreme, vol, amt, dur.max(1.0), dir as f64));
    out
}

/// Point & Figure columns (X = up, O = down) with `reversal_boxes` reversal criterion.
pub fn to_point_and_figure(bars: &[Candle], box_size: f64, reversal_boxes: usize) -> Vec<Candle> {
    if bars.is_empty() {
        return Vec::new();
    }
    let box_size = if box_size.is_finite() && box_size > 0.0 { box_size } else { 1e-4 };
    let mut out = Vec::new();
    let rev = (reversal_boxes.max(1) as f64) * box_size;
    let first = bars[0].sanitize();
    let mut col_open = (first.close / box_size).floor() * box_size;
    let mut col_ext = col_open;
    let mut dir = 0i8;
    let mut vol = first.volume;
    let mut amt = first.amount;
    let mut dur = first.duration_secs.max(1.0);

    for raw in bars.iter().skip(1) {
        let b = raw.sanitize();
        vol += b.volume;
        amt += b.amount;
        dur += b.duration_secs.max(1.0);
        if dir == 0 {
            if b.close >= col_open + box_size {
                dir = 1;
                col_ext = (b.close / box_size).floor() * box_size;
            } else if b.close <= col_open - box_size {
                dir = -1;
                col_ext = (b.close / box_size).ceil() * box_size;
            }
        } else if dir > 0 {
            let top = (b.close / box_size).floor() * box_size;
            if top > col_ext {
                col_ext = top;
            } else if col_ext - b.close >= rev {
                let high = col_open.max(col_ext).max(1e-12);
                let low = col_open.min(col_ext).max(1e-12);
                out.push(Candle::with_meta(col_open.max(1e-12), high, low, col_ext.max(1e-12), vol, amt, dur, 1.0));
                col_open = col_ext - box_size;
                col_ext = (b.close / box_size).ceil() * box_size;
                dir = -1;
                vol = 0.0;
                amt = 0.0;
                dur = 0.0;
            }
        } else {
            let bot = (b.close / box_size).ceil() * box_size;
            if bot < col_ext {
                col_ext = bot;
            } else if b.close - col_ext >= rev {
                let high = col_open.max(col_ext).max(1e-12);
                let low = col_open.min(col_ext).max(1e-12);
                out.push(Candle::with_meta(col_open.max(1e-12), high, low, col_ext.max(1e-12), vol, amt, dur, -1.0));
                col_open = col_ext + box_size;
                col_ext = (b.close / box_size).floor() * box_size;
                dir = 1;
                vol = 0.0;
                amt = 0.0;
                dur = 0.0;
            }
        }
    }
    let co = col_open.max(1e-12);
    let ce = col_ext.max(1e-12);
    out.push(Candle::with_meta(co, co.max(ce), co.min(ce), ce, vol, amt, dur.max(1.0), dir as f64));
    out
}

/// Information-driven Volume Bars.
pub fn to_volume_bars(bars: &[Candle], target_volume: f64) -> Vec<Candle> {
    aggregate_bars(bars, target_volume, |b| b.volume.max(0.0))
}

/// Information-driven Dollar (Amount) Bars.
pub fn to_dollar_bars(bars: &[Candle], target_amount: f64) -> Vec<Candle> {
    aggregate_bars(bars, target_amount, |b| b.amount.max(0.0))
}

/// Fixed-count Tick Bars.
pub fn to_tick_bars(bars: &[Candle], count: usize) -> Vec<Candle> {
    if bars.is_empty() {
        return Vec::new();
    }
    let count = count.max(1);
    let mut out = Vec::with_capacity((bars.len() + count - 1) / count);
    for chunk in bars.chunks(count) {
        let first = chunk[0].sanitize();
        let last = chunk[chunk.len() - 1].sanitize();
        let mut high = first.high;
        let mut low = first.low;
        let mut vol = 0.0;
        let mut amt = 0.0;
        let mut dur = 0.0;
        let mut ofi_sum = 0.0;
        for raw in chunk {
            let b = raw.sanitize();
            high = high.max(b.high);
            low = low.min(b.low);
            vol += b.volume;
            amt += b.amount;
            dur += b.duration_secs.max(1.0);
            ofi_sum += b.ofi;
        }
        out.push(Candle::with_meta(
            first.open,
            high,
            low,
            last.close,
            vol,
            amt,
            dur,
            (ofi_sum / chunk.len() as f64).clamp(-1.0, 1.0),
        ));
    }
    out
}

fn aggregate_bars<F: Fn(&Candle) -> f64>(bars: &[Candle], threshold: f64, metric: F) -> Vec<Candle> {
    let mut out = Vec::new();
    let mut acc = 0.0;
    let mut open = 0.0;
    let mut high = 0.0;
    let mut low = f64::INFINITY;
    let mut close = 0.0;
    let mut vol = 0.0;
    let mut amt = 0.0;
    let mut dur = 0.0;
    let mut ofi_sum = 0.0;
    let mut cnt = 0usize;

    for raw in bars {
        let b = raw.sanitize();
        if cnt == 0 {
            open = b.open;
            high = b.high;
            low = b.low;
        } else {
            high = high.max(b.high);
            low = low.min(b.low);
        }
        close = b.close;
        vol += b.volume;
        amt += b.amount;
        dur += b.duration_secs.max(1.0);
        ofi_sum += b.ofi;
        cnt += 1;
        acc += metric(&b);

        if acc >= threshold {
            out.push(Candle::with_meta(
                open,
                high,
                low,
                close,
                vol,
                amt,
                dur,
                (ofi_sum / cnt as f64).clamp(-1.0, 1.0),
            ));
            acc = 0.0;
            cnt = 0;
            vol = 0.0;
            amt = 0.0;
            dur = 0.0;
            ofi_sum = 0.0;
            low = f64::INFINITY;
        }
    }
    if cnt > 0 {
        out.push(Candle::with_meta(
            open,
            high,
            low,
            close,
            vol,
            amt,
            dur,
            (ofi_sum / cnt as f64).clamp(-1.0, 1.0),
        ));
    }
    out
}

/// N-Line Break reversal chart (default: 3-Line Break).
pub fn to_line_break(bars: &[Candle], num_lines: usize) -> Vec<Candle> {
    if bars.is_empty() {
        return Vec::new();
    }
    let n_lb = num_lines.max(1);
    let mut out: Vec<Candle> = Vec::new();
    let first = bars[0].sanitize();
    out.push(Candle::with_meta(
        first.open,
        first.open.max(first.close),
        first.open.min(first.close),
        first.close,
        first.volume,
        first.amount,
        first.duration_secs.max(1.0),
        if first.close >= first.open { 1.0 } else { -1.0 },
    ));
    let mut acc_vol = 0.0;
    let mut acc_amt = 0.0;
    let mut acc_dur = 0.0;

    for raw in bars.iter().skip(1) {
        let b = raw.sanitize();
        acc_vol += b.volume;
        acc_amt += b.amount;
        acc_dur += b.duration_secs.max(1.0);
        let last = *out.last().unwrap();
        let last_up = last.close >= last.open;
        let win_start = out.len().saturating_sub(n_lb);
        let mut recent_hi = f64::NEG_INFINITY;
        let mut recent_lo = f64::INFINITY;
        for lb in &out[win_start..] {
            recent_hi = recent_hi.max(lb.open.max(lb.close));
            recent_lo = recent_lo.min(lb.open.min(lb.close));
        }

        if last_up {
            if b.close > last.close {
                let open = last.close;
                out.push(Candle::with_meta(open, open.max(b.close), open.min(b.close), b.close, acc_vol, acc_amt, acc_dur, 1.0));
                acc_vol = 0.0; acc_amt = 0.0; acc_dur = 0.0;
            } else if b.close < recent_lo {
                let open = last.open;
                out.push(Candle::with_meta(open, open.max(b.close), open.min(b.close), b.close, acc_vol, acc_amt, acc_dur, -1.0));
                acc_vol = 0.0; acc_amt = 0.0; acc_dur = 0.0;
            }
        } else if b.close < last.close {
            let open = last.close;
            out.push(Candle::with_meta(open, open.max(b.close), open.min(b.close), b.close, acc_vol, acc_amt, acc_dur, -1.0));
            acc_vol = 0.0; acc_amt = 0.0; acc_dur = 0.0;
        } else if b.close > recent_hi {
            let open = last.open;
            out.push(Candle::with_meta(open, open.max(b.close), open.min(b.close), b.close, acc_vol, acc_amt, acc_dur, 1.0));
            acc_vol = 0.0; acc_amt = 0.0; acc_dur = 0.0;
        }
    }
    out
}

/// López de Prado-inspired Volume Imbalance Bars (strictly causal per-bar EWMA signed imbalance threshold).
pub fn to_imbalance_bars(bars: &[Candle], multiplier: f64) -> Vec<Candle> {
    if bars.is_empty() {
        return Vec::new();
    }
    let mut out = Vec::new();
    let mult = if multiplier.is_finite() { multiplier.max(0.5) } else { 3.5 };
    let mut ewma_vol = bars[0].sanitize().volume.max(1.0);
    let mut theta = 0.0f64;
    let mut open = 0.0;
    let mut high = 0.0;
    let mut low = f64::INFINITY;
    let mut close = 0.0;
    let mut vol = 0.0;
    let mut amt = 0.0;
    let mut dur = 0.0;
    let mut cnt = 0usize;

    for raw in bars {
        let b = raw.sanitize();
        if cnt == 0 {
            open = b.open;
            high = b.high;
            low = b.low;
        } else {
            high = high.max(b.high);
            low = low.min(b.low);
        }
        close = b.close;
        vol += b.volume;
        amt += b.amount;
        dur += b.duration_secs.max(1.0);
        cnt += 1;

        let sign = if b.close >= b.open { 1.0 } else { -1.0 };
        let bar_v = b.volume.max(1.0);
        theta += sign * bar_v;
        let threshold = (ewma_vol * mult).max(1.0);
        // Causal per-input-bar EWMA volume update (prevents runaway threshold blowup)
        ewma_vol = 0.9 * ewma_vol + 0.1 * bar_v;
        if theta.abs() >= threshold {
            let ofi = (theta / vol.max(1.0)).clamp(-1.0, 1.0);
            out.push(Candle::with_meta(open, high, low, close, vol, amt, dur, ofi));
            theta = 0.0;
            vol = 0.0;
            amt = 0.0;
            dur = 0.0;
            cnt = 0;
            low = f64::INFINITY;
        }
    }
    if cnt > 0 {
        let ofi = (theta / vol.max(1.0)).clamp(-1.0, 1.0);
        out.push(Candle::with_meta(open, high, low, close, vol, amt, dur, ofi));
    }
    if out.is_empty() {
        out.push(bars[0].sanitize());
    }
    out
}

/// Orderflow delta / Footprint-compatible candle representation.
/// Estimates buy/sell aggressive delta via close-location value (CLV) inside `[L, H]`
/// and preserves signed delta ratio in `ofi in [-1, 1]` and POC/VWAP locus in `psi`.
pub fn to_footprint_bars(bars: &[Candle]) -> Vec<Candle> {
    bars.iter()
        .map(|raw| {
            let mut b = raw.sanitize();
            let span = (b.high - b.low).max(0.0);
            let clv = if span > 1e-12 {
                ((b.close - b.low) - (b.high - b.close)) / span
            } else if b.close >= b.open {
                1.0
            } else {
                -1.0
            };
            b.ofi = if b.ofi.abs() > 1e-12 { b.ofi.clamp(-1.0, 1.0) } else { clv.clamp(-1.0, 1.0) };
            // Ensure notional amount aligns with VWAP inside [low, high]
            if b.volume > 0.0 && b.amount <= 0.0 {
                let poc = b.low + (0.5 + 0.25 * b.ofi) * span;
                b.amount = b.volume * poc;
            }
            b
        })
        .collect()
}
