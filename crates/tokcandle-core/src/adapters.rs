//! Zero-friction exporters for major open-source charting libraries:
//! TradingView Lightweight Charts, Apache ECharts, Plotly.js, uPlot, and Highcharts Stock.

use crate::canonical::Candle;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum ChartLibFormat {
    LightweightCharts = 0,
    ECharts = 1,
    Plotly = 2,
    UPlot = 3,
    Highcharts = 4,
}

impl ChartLibFormat {
    pub fn from_u8(v: u8) -> Self {
        match v {
            0 => Self::LightweightCharts,
            1 => Self::ECharts,
            2 => Self::Plotly,
            3 => Self::UPlot,
            4 => Self::Highcharts,
            _ => Self::LightweightCharts,
        }
    }

    pub fn from_str_name(s: &str) -> Option<Self> {
        match s.to_ascii_lowercase().replace(['-', '_', ' '], "").as_str() {
            "lightweight" | "lightweightcharts" | "tradingview" | "tv" => Some(Self::LightweightCharts),
            "echarts" | "apacheecharts" => Some(Self::ECharts),
            "plotly" | "plotlyjs" => Some(Self::Plotly),
            "uplot" => Some(Self::UPlot),
            "highcharts" | "highstock" | "highchartsstock" => Some(Self::Highcharts),
            _ => None,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::LightweightCharts => "lightweight-charts",
            Self::ECharts => "echarts",
            Self::Plotly => "plotly",
            Self::UPlot => "uplot",
            Self::Highcharts => "highcharts",
        }
    }
}

#[inline]
fn fin(v: f64) -> f64 {
    if v.is_finite() { v } else { 0.0 }
}

/// Emit exact schema-compliant JSON for any supported open-source charting library.
pub fn export_chart_json(
    bars: &[Candle],
    format: ChartLibFormat,
    start_ts_secs: i64,
    step_secs: i64,
) -> String {
    let step = step_secs.max(1);
    match format {
        ChartLibFormat::LightweightCharts => {
            let mut s = String::with_capacity(bars.len() * 96 + 4);
            s.push('[');
            for (i, b) in bars.iter().enumerate() {
                if i > 0 {
                    s.push(',');
                }
                let t = start_ts_secs + (i as i64) * step;
                s.push_str(&format!(
                    "{{\"time\":{t},\"open\":{:.6},\"high\":{:.6},\"low\":{:.6},\"close\":{:.6},\"volume\":{:.4}}}",
                    fin(b.open), fin(b.high), fin(b.low), fin(b.close), fin(b.volume)
                ));
            }
            s.push(']');
            s
        }
        // Apache ECharts candlestick ordering is strictly [open, close, low, high]!
        ChartLibFormat::ECharts => {
            let mut s = String::with_capacity(bars.len() * 64 + 4);
            s.push('[');
            for (i, b) in bars.iter().enumerate() {
                if i > 0 {
                    s.push(',');
                }
                let t = start_ts_secs + (i as i64) * step;
                s.push_str(&format!(
                    "[{t},{:.6},{:.6},{:.6},{:.6},{:.4}]",
                    fin(b.open), fin(b.close), fin(b.low), fin(b.high), fin(b.volume)
                ));
            }
            s.push(']');
            s
        }
        ChartLibFormat::Plotly => {
            let n = bars.len();
            let mut xs = String::with_capacity(n * 12);
            let mut os = String::with_capacity(n * 12);
            let mut hs = String::with_capacity(n * 12);
            let mut ls = String::with_capacity(n * 12);
            let mut cs = String::with_capacity(n * 12);
            let mut vs = String::with_capacity(n * 12);
            for (i, b) in bars.iter().enumerate() {
                if i > 0 {
                    xs.push(',');
                    os.push(',');
                    hs.push(',');
                    ls.push(',');
                    cs.push(',');
                    vs.push(',');
                }
                xs.push_str(&(start_ts_secs + (i as i64) * step).to_string());
                os.push_str(&format!("{:.6}", fin(b.open)));
                hs.push_str(&format!("{:.6}", fin(b.high)));
                ls.push_str(&format!("{:.6}", fin(b.low)));
                cs.push_str(&format!("{:.6}", fin(b.close)));
                vs.push_str(&format!("{:.4}", fin(b.volume)));
            }
            format!("{{\"type\":\"candlestick\",\"x\":[{xs}],\"open\":[{os}],\"high\":[{hs}],\"low\":[{ls}],\"close\":[{cs}],\"volume\":[{vs}]}}")
        }
        // uPlot columnar SoA arrays: [timestamps, open, high, low, close, volume]
        ChartLibFormat::UPlot => {
            let n = bars.len();
            let mut xs = String::with_capacity(n * 12);
            let mut os = String::with_capacity(n * 12);
            let mut hs = String::with_capacity(n * 12);
            let mut ls = String::with_capacity(n * 12);
            let mut cs = String::with_capacity(n * 12);
            let mut vs = String::with_capacity(n * 12);
            for (i, b) in bars.iter().enumerate() {
                if i > 0 {
                    xs.push(',');
                    os.push(',');
                    hs.push(',');
                    ls.push(',');
                    cs.push(',');
                    vs.push(',');
                }
                xs.push_str(&(start_ts_secs + (i as i64) * step).to_string());
                os.push_str(&format!("{:.6}", fin(b.open)));
                hs.push_str(&format!("{:.6}", fin(b.high)));
                ls.push_str(&format!("{:.6}", fin(b.low)));
                cs.push_str(&format!("{:.6}", fin(b.close)));
                vs.push_str(&format!("{:.4}", fin(b.volume)));
            }
            format!("[[{xs}],[{os}],[{hs}],[{ls}],[{cs}],[{vs}]]")
        }
        // Highcharts Stock OHLCV uses millisecond Unix timestamps
        ChartLibFormat::Highcharts => {
            let mut s = String::with_capacity(bars.len() * 68 + 4);
            s.push('[');
            for (i, b) in bars.iter().enumerate() {
                if i > 0 {
                    s.push(',');
                }
                let t_ms = (start_ts_secs + (i as i64) * step) * 1000;
                s.push_str(&format!(
                    "[{t_ms},{:.6},{:.6},{:.6},{:.6},{:.4}]",
                    fin(b.open), fin(b.high), fin(b.low), fin(b.close), fin(b.volume)
                ));
            }
            s.push(']');
            s
        }
    }
}
