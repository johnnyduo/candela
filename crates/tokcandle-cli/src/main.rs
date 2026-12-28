//! Standalone zero-dependency CLI for TCS-1 v1.1.0 (`tokcandle`).
//! Subcommands: encode, decode, stream-encode, stream-decode, convert, aggregate,
//! export, forecast, backtest, bench.

use std::env;
use std::fs;
use std::io::{self, BufRead, Write};
use std::time::Instant;
use tokcandle_core::{
    aggregate_candles_monoid, competitor_roundtrip, convert_chart, decode_kbin, decode_stream,
    default_strategy_grid, encode_kbin, encode_stream, evaluate_expert_metrics, evaluate_fidelity,
    export_chart_json, forecast_mc, generate_regime, ledoit_wolf_cov, run_backtest_sweep,
    run_backtest_sweep_parallel, Candle, ChartLibFormat, ChartType, CompetitorKind, KToken64,
    MarketRegime, StreamingDecoder, StreamingEncoder, Tensor4D, Tier, TokenTransitionMatrix,
    SIGMA_INIT, TCS_VERSION,
};

fn main() {
    let args: Vec<String> = env::args().collect();
    if args.len() < 2 {
        print_usage();
        return;
    }
    match args[1].as_str() {
        "version" | "--version" | "-V" => println!("tokcandle TCS-1 v{TCS_VERSION}"),
        "encode" => cmd_encode(&args[2..]),
        "decode" => cmd_decode(&args[2..]),
        "stream-encode" => cmd_stream_encode(),
        "stream-decode" => cmd_stream_decode(&args[2..]),
        "convert" => cmd_convert(&args[2..]),
        "aggregate" => cmd_aggregate(&args[2..]),
        "export" => cmd_export(&args[2..]),
        "forecast" => cmd_forecast(&args[2..]),
        "backtest" => cmd_backtest(&args[2..]),
        "bench" => cmd_bench(&args[2..]),
        "eval-csv" => cmd_eval_csv(&args[2..]),
        "eval-panel3d" => cmd_eval_panel3d(&args[2..]),
        _ => print_usage(),
    }
}

fn print_usage() {
    eprintln!(
        "tokcandle v{TCS_VERSION} — TCS-1 Canonical Financial Chart Tokenizer (1D-4D)\n\
         Usage:\n\
         \x20 tokcandle encode <in.csv> <out.kbin> [--chart <type>] [--lossless]\n\
         \x20 tokcandle decode <in.kbin> <out.csv> [--tier 0|1|2] [--lossless]\n\
         \x20 tokcandle stream-encode   (stdin OHLCV CSV -> stdout anchor + hex KToken64, O(1) RAM)\n\
         \x20 tokcandle stream-decode [--tier 0|1|2]  (stdin -> stdout OHLCVA CSV, O(1) RAM)\n\
         \x20 tokcandle convert <in.csv> <out.csv> --chart <type> [--param <f64>]\n\
         \x20 tokcandle aggregate <in.csv> <out.csv> --factor <k>\n\
         \x20 tokcandle export <in.csv> --format lightweight|echarts|plotly|uplot|highcharts\n\
         \x20 tokcandle forecast [--bars 2048] [--horizon 24] [--paths 512] [--regime 0|1|2]\n\
         \x20 tokcandle backtest [--bars 50000] [--strats 1000] [--cost-bps 2.0] [--threads 4]\n\
         \x20 tokcandle bench [--json]\n\
         \x20 tokcandle eval-csv <in.csv> [--json] [--charts] [--backtest-strats 500] [--forecast]\n\
         \x20 tokcandle eval-panel3d <a.csv> <b.csv> <c.csv> <d.csv> [--btc5m <f>] [--btc15m <f>] [--json]"
    );
}

fn parse_csv_line(line: &str) -> Option<Candle> {
    let trimmed = line.trim();
    if trimmed.is_empty() || trimmed.starts_with('#') { return None; }
    let cols: Vec<&str> = trimmed.split(',').map(|s| s.trim()).collect();
    if cols.len() < 4 { return None; }
    // Skip header lines or leading timestamp column (e.g. Binance `timestamp_ms,open,high,low,close,...`)
    let first_num = cols[0].parse::<f64>().ok();
    let offset = match first_num {
        None => 1,
        Some(v) if cols.len() >= 9 || (v > 1e8 && cols.len() >= 5) => 1,
        Some(_) => 0,
    };
    if cols.len() < offset + 4 { return None; }
    let open = cols[offset].parse::<f64>().ok()?;
    let high = cols[offset + 1].parse::<f64>().ok()?;
    let low = cols[offset + 2].parse::<f64>().ok()?;
    let close = cols[offset + 3].parse::<f64>().ok()?;
    let volume = cols.get(offset + 4).and_then(|s| s.parse::<f64>().ok()).unwrap_or(0.0);
    let amount = cols.get(offset + 5).and_then(|s| s.parse::<f64>().ok()).unwrap_or_else(|| volume * 0.5 * (open + close));
    let duration_secs = cols.get(offset + 6).and_then(|s| s.parse::<f64>().ok()).unwrap_or(60.0);
    let ofi = cols.get(offset + 7).and_then(|s| s.parse::<f64>().ok()).unwrap_or(0.0);
    Some(Candle::with_meta(open, high, low, close, volume, amount, duration_secs, ofi))
}

fn parse_csv(path: &str) -> Vec<Candle> {
    let text = fs::read_to_string(path).expect("failed to read input CSV");
    text.lines().filter_map(parse_csv_line).collect()
}

fn write_csv(path: &str, bars: &[Candle]) {
    let mut s = String::with_capacity(bars.len() * 64 + 64);
    s.push_str("open,high,low,close,volume,amount\n");
    for c in bars {
        s.push_str(&format!("{:.8},{:.8},{:.8},{:.8},{:.4},{:.4}\n", c.open, c.high, c.low, c.close, c.volume, c.amount));
    }
    fs::write(path, s).expect("failed to write output CSV");
}

fn get_flag_val<'a>(args: &'a [String], flag: &str) -> Option<&'a str> {
    args.windows(2).find(|w| w[0] == flag).map(|w| w[1].as_str())
}

fn cmd_stream_encode() {
    let stdin = io::stdin();
    let stdout = io::stdout();
    let mut out = io::BufWriter::new(stdout.lock());
    let mut enc = StreamingEncoder::new(SIGMA_INIT, 60.0);
    let mut header_emitted = false;
    for line in stdin.lock().lines().map_while(Result::ok) {
        if let Some(c) = parse_csv_line(&line) {
            let tok = enc.push(&c);
            if !header_emitted {
                let (ac, asig, avol) = enc.anchor();
                let _ = writeln!(out, "#TCS1_ANCHOR,{ac:.12},{asig:.12},{avol:.12}");
                header_emitted = true;
            }
            let _ = writeln!(out, "{:016x}", tok.0);
        }
    }
    let _ = out.flush();
}

fn cmd_stream_decode(args: &[String]) {
    let tier = get_flag_val(args, "--tier").and_then(|s| s.parse::<u8>().ok()).map(Tier::from_u8).unwrap_or(Tier::T2);
    let stdin = io::stdin();
    let stdout = io::stdout();
    let mut out = io::BufWriter::new(stdout.lock());
    let mut dec: Option<StreamingDecoder> = None;
    let _ = writeln!(out, "open,high,low,close,volume,amount");
    for line in stdin.lock().lines().map_while(Result::ok) {
        let t = line.trim();
        if t.is_empty() { continue; }
        if let Some(rest) = t.strip_prefix("#TCS1_ANCHOR,") {
            let parts: Vec<f64> = rest.split(',').filter_map(|p| p.parse().ok()).collect();
            if parts.len() >= 3 {
                dec = Some(StreamingDecoder::new(parts[0], parts[1], parts[2], 60.0, tier));
            }
            continue;
        }
        if let (Some(ref mut d), Ok(val)) = (&mut dec, u64::from_str_radix(t, 16)) {
            let c = d.push(KToken64(val));
            let _ = writeln!(out, "{:.8},{:.8},{:.8},{:.8},{:.4},{:.4}", c.open, c.high, c.low, c.close, c.volume, c.amount);
        }
    }
    let _ = out.flush();
}

fn cmd_encode(args: &[String]) {
    if args.len() < 2 { eprintln!("Usage: tokcandle encode <in.csv> <out.kbin> [--chart <type>] [--lossless]"); return; }
    let bars = parse_csv(&args[0]);
    let chart = get_flag_val(args, "--chart").and_then(ChartType::from_str_name).unwrap_or(ChartType::Ohlcv);
    let lossless = args.iter().any(|a| a == "--lossless");
    let conv = convert_chart(&bars, chart, 0.0);
    let kbin = encode_kbin(&conv, chart, SIGMA_INIT, 60.0, 1024, lossless);
    fs::write(&args[1], &kbin).expect("failed to write kbin");
    println!("Encoded {} {} bars -> {} bytes ({:.2} B/bar)", conv.len(), chart.name(), kbin.len(), kbin.len() as f64 / conv.len().max(1) as f64);
}

fn cmd_decode(args: &[String]) {
    if args.len() < 2 { eprintln!("Usage: tokcandle decode <in.kbin> <out.csv> [--tier 0|1|2] [--lossless]"); return; }
    let bytes = fs::read(&args[0]).expect("failed to read kbin");
    let tier = get_flag_val(args, "--tier").and_then(|s| s.parse::<u8>().ok()).map(Tier::from_u8).unwrap_or(Tier::T2);
    let lossless = args.iter().any(|a| a == "--lossless");
    let (chart, bars) = decode_kbin(&bytes, tier, lossless).expect("invalid kbin");
    write_csv(&args[1], &bars);
    println!("Decoded {} {} bars (tier {:?}, lossless={})", bars.len(), chart.name(), tier, lossless);
}

fn cmd_convert(args: &[String]) {
    if args.len() < 2 { eprintln!("Usage: tokcandle convert <in.csv> <out.csv> --chart <type> [--param <f64>]"); return; }
    let bars = parse_csv(&args[0]);
    let chart = get_flag_val(args, "--chart").and_then(ChartType::from_str_name).unwrap_or(ChartType::Renko);
    let param = get_flag_val(args, "--param").and_then(|s| s.parse::<f64>().ok()).unwrap_or(0.0);
    let conv = convert_chart(&bars, chart, param);
    write_csv(&args[1], &conv);
    println!("Converted {} -> {} {} bars", bars.len(), conv.len(), chart.name());
}

fn cmd_aggregate(args: &[String]) {
    if args.len() < 2 { eprintln!("Usage: tokcandle aggregate <in.csv> <out.csv> --factor <k>"); return; }
    let bars = parse_csv(&args[0]);
    let factor = get_flag_val(args, "--factor").and_then(|s| s.parse::<usize>().ok()).unwrap_or(5);
    let agg = aggregate_candles_monoid(&bars, factor);
    write_csv(&args[1], &agg);
    println!("Aggregated {} -> {} bars (exact monoid factor={factor})", bars.len(), agg.len());
}

fn cmd_export(args: &[String]) {
    if args.is_empty() { eprintln!("Usage: tokcandle export <in.csv> --format lightweight|echarts|plotly|uplot|highcharts"); return; }
    let bars = parse_csv(&args[0]);
    let fmt = get_flag_val(args, "--format").and_then(ChartLibFormat::from_str_name).unwrap_or(ChartLibFormat::LightweightCharts);
    println!("{}", export_chart_json(&bars, fmt, 1_700_000_000, 60));
}

fn cmd_forecast(args: &[String]) {
    let n = get_flag_val(args, "--bars").and_then(|s| s.parse().ok()).unwrap_or(2048);
    let horizon = get_flag_val(args, "--horizon").and_then(|s| s.parse().ok()).unwrap_or(24);
    let paths = get_flag_val(args, "--paths").and_then(|s| s.parse().ok()).unwrap_or(512);
    let regime = get_flag_val(args, "--regime").and_then(|s| s.parse().ok()).unwrap_or(0u8);
    let bars = generate_regime(n, MarketRegime::from_u8(regime), 100.0, 2026);
    let t0 = Instant::now();
    let fc = forecast_mc(&bars, horizon, paths, 60.0, 42);
    let ms = t0.elapsed().as_secs_f64() * 1000.0;
    println!(
        "HAR-RV+CTW Forecast {} steps x {} paths in {:.2} ms | median[H]={:.4} [P05={:.4}, P95={:.4}] VaR95={:.2}% CVaR95={:.2}% R2={:.3}",
        horizon, paths, ms, fc.median[horizon - 1], fc.p05[horizon - 1], fc.p95[horizon - 1],
        fc.var95_pct * 100.0, fc.cvar95_pct * 100.0, fc.har_r2
    );
}

fn cmd_backtest(args: &[String]) {
    let n = get_flag_val(args, "--bars").and_then(|s| s.parse().ok()).unwrap_or(50_000);
    let strats = get_flag_val(args, "--strats").and_then(|s| s.parse().ok()).unwrap_or(1000);
    let cost_bps = get_flag_val(args, "--cost-bps").and_then(|s| s.parse().ok()).unwrap_or(2.0);
    let threads = get_flag_val(args, "--threads").and_then(|s| s.parse().ok()).unwrap_or(4);
    let bars = generate_regime(n, MarketRegime::HestonMerton, 100.0, 2026);
    let grid = default_strategy_grid(strats, cost_bps);
    let t0 = Instant::now();
    let res = run_backtest_sweep_parallel(&bars, &grid, 252.0, threads);
    let secs = t0.elapsed().as_secs_f64();
    let best = res.iter().max_by(|a, b| a.sharpe.partial_cmp(&b.sharpe).unwrap()).unwrap();
    println!(
        "Backtested {} strats x {} bars ({} threads) in {:.2} ms ({:.2}M strat-bars/s) | best Sharpe={:.3}",
        strats, n, threads, secs * 1000.0, (strats as f64 * n as f64) / secs / 1e6, best.sharpe
    );
}

fn cmd_bench(args: &[String]) {
    let json = args.iter().any(|a| a == "--json");
    let n_fid = 10_000usize;
    let regimes = [
        MarketRegime::HestonMerton,
        MarketRegime::CryptoFlashCrash,
        MarketRegime::GapHeavyEarnings,
    ];
    let mut fid_json = Vec::new();
    let mut tier_json = Vec::new();
    let mut comp_json = Vec::new();

    for (ri, &reg) in regimes.iter().enumerate() {
        let bars = generate_regime(n_fid, reg, 50_000.0, 1000 + ri as u64);
        let enc = encode_stream(&bars, SIGMA_INIT, 60.0, 1024, true);
        let d0 = decode_stream(&enc.tokens, enc.anchor_close, enc.anchor_sigma, enc.anchor_volume, 60.0, Tier::T0, &enc.checkpoints);
        let d1 = decode_stream(&enc.tokens, enc.anchor_close, enc.anchor_sigma, enc.anchor_volume, 60.0, Tier::T1, &enc.checkpoints);
        let d2 = decode_stream(&enc.tokens, enc.anchor_close, enc.anchor_sigma, enc.anchor_volume, 60.0, Tier::T2, &enc.checkpoints);
        let bsq_d = competitor_roundtrip(&bars, CompetitorKind::KronosBsq20, 64);
        let r0 = evaluate_fidelity(&bars, &d0);
        let r1 = evaluate_fidelity(&bars, &d1);
        let r2 = evaluate_fidelity(&bars, &d2);
        let rb = evaluate_fidelity(&bars, &bsq_d);

        let crash_idx = n_fid / 4;
        let tcs_crash_bps = ((d2[crash_idx].close / bars[crash_idx].close).ln().abs()) * 10_000.0;
        let bsq_crash_bps = ((bsq_d[crash_idx].close / bars[crash_idx].close).ln().abs()) * 10_000.0;
        let mse_ratio = if r2.mse_bps2 > 0.0 { rb.mse_bps2 / r2.mse_bps2 } else { f64::INFINITY };
        let rmse_ratio = if r2.rmse_bps > 0.0 { rb.rmse_bps / r2.rmse_bps } else { f64::INFINITY };

        fid_json.push(format!(
            "{{\"regime\":\"{}\",\"n\":{},\"tcs_t2\":{{\"rmse_bps\":{:.4},\"mae_bps\":{:.4},\"mse_bps2\":{:.4},\"p999_err_bps\":{:.4},\"max_err_bps\":{:.4},\"gk_vol_err_pct\":{:.4},\"rs_vol_err_pct\":{:.4},\"arb_viol_pct\":{:.4}}},\"bsq_20b\":{{\"rmse_bps\":{:.4},\"mae_bps\":{:.4},\"mse_bps2\":{:.4},\"p999_err_bps\":{:.4},\"max_err_bps\":{:.4},\"gk_vol_err_pct\":{:.4},\"rs_vol_err_pct\":{:.4},\"arb_viol_pct\":{:.4}}},\"mse_improvement_x\":{:.2},\"rmse_improvement_x\":{:.2},\"crash_bar_tcs_bps\":{:.4},\"crash_bar_bsq_bps\":{:.4}}}",
            reg.name(), n_fid,
            r2.rmse_bps, r2.mae_bps, r2.mse_bps2, r2.p999_err_bps, r2.max_err_bps, r2.gk_vol_err_pct, r2.rs_vol_err_pct, r2.arbitrage_violation_rate * 100.0,
            rb.rmse_bps, rb.mae_bps, rb.mse_bps2, rb.p999_err_bps, rb.max_err_bps, rb.gk_vol_err_pct, rb.rs_vol_err_pct, rb.arbitrage_violation_rate * 100.0,
            mse_ratio, rmse_ratio, tcs_crash_bps, bsq_crash_bps
        ));

        // All 4 worldwide competitor baselines on every regime
        for kind in [
            CompetitorKind::KronosBsq20,
            CompetitorKind::ChronosBin4096,
            CompetitorKind::Fsq1000,
            CompetitorKind::PatchRevIn8,
        ] {
            let rec = competitor_roundtrip(&bars, kind, 64);
            let rep = evaluate_fidelity(&bars, &rec);
            comp_json.push(format!(
                "{{\"regime\":\"{}\",\"method\":\"{}\",\"bits\":{},\"rmse_bps\":{:.4},\"mae_bps\":{:.4},\"p999_err_bps\":{:.4},\"rs_vol_err_pct\":{:.4},\"arb_viol_pct\":{:.4}}}",
                reg.name(), kind.name(), kind.bits_per_bar(), rep.rmse_bps, rep.mae_bps, rep.p999_err_bps, rep.rs_vol_err_pct, rep.arbitrage_violation_rate * 100.0
            ));
        }
        comp_json.push(format!(
            "{{\"regime\":\"{}\",\"method\":\"tcs1_t1_32b\",\"bits\":32,\"rmse_bps\":{:.4},\"mae_bps\":{:.4},\"p999_err_bps\":{:.4},\"rs_vol_err_pct\":{:.4},\"arb_viol_pct\":{:.4}}}",
            reg.name(), r1.rmse_bps, r1.mae_bps, r1.p999_err_bps, r1.rs_vol_err_pct, r1.arbitrage_violation_rate * 100.0
        ));
        comp_json.push(format!(
            "{{\"regime\":\"{}\",\"method\":\"tcs1_t2_64b\",\"bits\":64,\"rmse_bps\":{:.4},\"mae_bps\":{:.4},\"p999_err_bps\":{:.4},\"rs_vol_err_pct\":{:.4},\"arb_viol_pct\":{:.4}}}",
            reg.name(), r2.rmse_bps, r2.mae_bps, r2.p999_err_bps, r2.rs_vol_err_pct, r2.arbitrage_violation_rate * 100.0
        ));

        if ri == 0 {
            let tm = TokenTransitionMatrix::from_tokens(&enc.tokens, 6);
            let ent = tm.entropy_rate_bits();
            let kbin_std = encode_kbin(&bars, ChartType::Ohlcv, SIGMA_INIT, 60.0, 1024, false);
            let kbin_lossless = encode_kbin(&bars, ChartType::Ohlcv, SIGMA_INIT, 60.0, 1024, true);
            tier_json.push(format!("{{\"tier\":\"T0 (12-bit)\",\"bits\":12,\"bytes_per_bar\":1.5,\"rmse_bps\":{:.4},\"mae_bps\":{:.4},\"gk_vol_err_pct\":{:.4},\"rs_vol_err_pct\":{:.4},\"arb_viol_pct\":{:.4},\"entropy_bits\":{:.4}}}", r0.rmse_bps, r0.mae_bps, r0.gk_vol_err_pct, r0.rs_vol_err_pct, r0.arbitrage_violation_rate * 100.0, ent));
            tier_json.push(format!("{{\"tier\":\"T0+T1 (32-bit)\",\"bits\":32,\"bytes_per_bar\":4.0,\"rmse_bps\":{:.4},\"mae_bps\":{:.4},\"gk_vol_err_pct\":{:.4},\"rs_vol_err_pct\":{:.4},\"arb_viol_pct\":{:.4},\"entropy_bits\":{:.4}}}", r1.rmse_bps, r1.mae_bps, r1.gk_vol_err_pct, r1.rs_vol_err_pct, r1.arbitrage_violation_rate * 100.0, ent));
            tier_json.push(format!("{{\"tier\":\"T0+T1+T2 (64-bit)\",\"bits\":64,\"bytes_per_bar\":{:.4},\"rmse_bps\":{:.4},\"mae_bps\":{:.4},\"gk_vol_err_pct\":{:.4},\"rs_vol_err_pct\":{:.4},\"arb_viol_pct\":{:.4},\"entropy_bits\":{:.4}}}", kbin_std.len() as f64 / n_fid as f64, r2.rmse_bps, r2.mae_bps, r2.gk_vol_err_pct, r2.rs_vol_err_pct, r2.arbitrage_violation_rate * 100.0, ent));
            tier_json.push(format!("{{\"tier\":\"TCS-1 Lossless\",\"bits\":576,\"bytes_per_bar\":{:.4},\"rmse_bps\":0.0,\"mae_bps\":0.0,\"gk_vol_err_pct\":0.0,\"rs_vol_err_pct\":0.0,\"arb_viol_pct\":0.0,\"entropy_bits\":{:.4}}}", kbin_lossless.len() as f64 / n_fid as f64, ent));
            tier_json.push(format!("{{\"tier\":\"Kronos-style BSQ (20-bit)\",\"bits\":20,\"bytes_per_bar\":2.5,\"rmse_bps\":{:.4},\"mae_bps\":{:.4},\"gk_vol_err_pct\":{:.4},\"rs_vol_err_pct\":{:.4},\"arb_viol_pct\":{:.4},\"entropy_bits\":0.0}}", rb.rmse_bps, rb.mae_bps, rb.gk_vol_err_pct, rb.rs_vol_err_pct, rb.arbitrage_violation_rate * 100.0));
        }
    }

    // All 12 universal chart functors
    let base_bars = generate_regime(10_000, MarketRegime::HestonMerton, 200.0, 2026);
    let mut chart_json = Vec::new();
    for ct_id in 0u8..=11u8 {
        let ct = ChartType::from_u8(ct_id);
        let conv = convert_chart(&base_bars, ct, 0.0);
        let enc = encode_stream(&conv, SIGMA_INIT, 60.0, 1024, false);
        let dec = decode_stream(&enc.tokens, enc.anchor_close, enc.anchor_sigma, enc.anchor_volume, 60.0, Tier::T2, &enc.checkpoints);
        let rep = evaluate_fidelity(&conv, &dec);
        chart_json.push(format!(
            "{{\"chart\":\"{}\",\"input_bars\":{},\"output_bars\":{},\"compression_ratio\":{:.4},\"rmse_bps\":{:.4},\"mae_bps\":{:.4},\"rs_vol_err_pct\":{:.4},\"arb_viol_pct\":{:.4}}}",
            ct.name(), base_bars.len(), conv.len(), base_bars.len() as f64 / conv.len().max(1) as f64,
            rep.rmse_bps, rep.mae_bps, rep.rs_vol_err_pct, rep.arbitrage_violation_rate * 100.0
        ));
    }

    // Throughput scaling
    let mut scale_json = Vec::new();
    for &n in &[512usize, 2048, 100_000, 1_000_000] {
        let bars = generate_regime(n, MarketRegime::HestonMerton, 100.0, 42);
        let _ = encode_stream(&bars[..n.min(256)], SIGMA_INIT, 60.0, 0, false);
        let iters = if n <= 2048 { 200 } else if n <= 100_000 { 5 } else { 1 };
        let t_enc = Instant::now();
        let mut last_enc = None;
        for _ in 0..iters { last_enc = Some(encode_stream(&bars, SIGMA_INIT, 60.0, 1024, false)); }
        let enc_secs = t_enc.elapsed().as_secs_f64() / iters as f64;
        let enc = last_enc.unwrap();
        let t_dec = Instant::now();
        for _ in 0..iters { let _ = decode_stream(&enc.tokens, enc.anchor_close, enc.anchor_sigma, enc.anchor_volume, 60.0, Tier::T2, &enc.checkpoints); }
        let dec_secs = t_dec.elapsed().as_secs_f64() / iters as f64;
        let kbin_bytes = 56 + enc.checkpoints.len() * 32 + n * 8;
        let raw_csv_bytes = n * 68;
        scale_json.push(format!(
            "{{\"n\":{},\"encode_ms\":{:.4},\"encode_bars_per_sec\":{:.0},\"decode_ms\":{:.4},\"decode_bars_per_sec\":{:.0},\"kbin_bytes\":{},\"raw_f64_bytes\":{},\"raw_csv_bytes\":{},\"bytes_per_bar\":{:.3},\"ratio_vs_csv\":{:.2}}}",
            n, enc_secs * 1000.0, n as f64 / enc_secs, dec_secs * 1000.0, n as f64 / dec_secs,
            kbin_bytes, n * 48, raw_csv_bytes, kbin_bytes as f64 / n as f64, raw_csv_bytes as f64 / kbin_bytes as f64
        ));
    }

    // 4D tensor & monoid rollup check
    let assets: Vec<Vec<Candle>> = (0..4).map(|k| generate_regime(1200, MarketRegime::HestonMerton, 100.0 + k as f64 * 20.0, 500 + k as u64)).collect();
    let t4 = Tensor4D::build(&assets, &[1, 5, 15, 60], SIGMA_INIT);
    let t4_max_err = t4.verify_consistency(Tier::T2);
    let cov = ledoit_wolf_cov(&assets);

    // Matrix backtest: single-thread vs parallel 4-thread
    let bt_n = 50_000usize;
    let bt_strats = 1_000usize;
    let bt_bars = generate_regime(bt_n, MarketRegime::HestonMerton, 100.0, 999);
    let bt_enc = encode_stream(&bt_bars, SIGMA_INIT, 60.0, 1024, false);
    let bt_dec = decode_stream(&bt_enc.tokens, bt_enc.anchor_close, bt_enc.anchor_sigma, bt_enc.anchor_volume, 60.0, Tier::T2, &bt_enc.checkpoints);
    let bt_bsq = competitor_roundtrip(&bt_bars, CompetitorKind::KronosBsq20, 64);
    let grid = default_strategy_grid(bt_strats, 2.0);
    let t_bt = Instant::now();
    let res_raw = run_backtest_sweep(&bt_bars, &grid, 252.0);
    let bt_secs = t_bt.elapsed().as_secs_f64();
    let t_btp = Instant::now();
    let _res_par = run_backtest_sweep_parallel(&bt_bars, &grid, 252.0, 4);
    let btp_secs = t_btp.elapsed().as_secs_f64();
    let res_tcs = run_backtest_sweep(&bt_dec, &grid, 252.0);
    let res_bsq = run_backtest_sweep(&bt_bsq, &grid, 252.0);
    let mae_fn = |a: &[tokcandle_core::BacktestMetrics], b: &[tokcandle_core::BacktestMetrics], f: fn(&tokcandle_core::BacktestMetrics) -> f64| -> f64 {
        a.iter().zip(b.iter()).map(|(x, y)| (f(x) - f(y)).abs()).sum::<f64>() / a.len() as f64
    };
    let bt_json = format!(
        "{{\"bars\":{},\"strategies\":{},\"latency_ms\":{:.2},\"strategy_bars_per_sec\":{:.0},\"parallel_4t_ms\":{:.2},\"parallel_4t_strat_bars_per_sec\":{:.0},\"tcs_sharpe_mae\":{:.6},\"bsq_sharpe_mae\":{:.6},\"tcs_cagr_mae_bps\":{:.4},\"bsq_cagr_mae_bps\":{:.4},\"tcs_maxdd_mae_bps\":{:.4},\"bsq_maxdd_mae_bps\":{:.4}}}",
        bt_n, bt_strats, bt_secs * 1000.0, (bt_n as f64 * bt_strats as f64) / bt_secs,
        btp_secs * 1000.0, (bt_n as f64 * bt_strats as f64) / btp_secs,
        mae_fn(&res_raw, &res_tcs, |m| m.sharpe), mae_fn(&res_raw, &res_bsq, |m| m.sharpe),
        mae_fn(&res_raw, &res_tcs, |m| m.cagr) * 10_000.0, mae_fn(&res_raw, &res_bsq, |m| m.cagr) * 10_000.0,
        mae_fn(&res_raw, &res_tcs, |m| m.max_drawdown) * 10_000.0, mae_fn(&res_raw, &res_bsq, |m| m.max_drawdown) * 10_000.0
    );

    // Walk-forward HAR-RV + CTW forecast evaluation
    let fc_bars = generate_regime(3000, MarketRegime::HestonMerton, 100.0, 31415);
    let (win, hor, step) = (1024usize, 12usize, 64usize);
    let mut fc_preds = Vec::new();
    let mut fc_actuals = Vec::new();
    let mut vol_errs = Vec::new();
    let mut ci80_hits = 0usize;
    let mut ci90_hits = 0usize;
    let mut dir_hits = 0usize;
    let mut total_eval = 0usize;
    let mut r2_sum = 0.0;
    let t_fc = Instant::now();
    let mut idx = win;
    while idx + hor < fc_bars.len() {
        let fc = forecast_mc(&fc_bars[idx - win..idx], hor, 256, 60.0, idx as u64);
        let c0 = fc_bars[idx - 1].close;
        let c_h = fc_bars[idx + hor - 1].close;
        let pred_ret = (fc.median[hor - 1] / c0).ln();
        let act_ret = (c_h / c0).ln();
        fc_preds.push(pred_ret);
        fc_actuals.push(act_ret);
        if (pred_ret >= 0.0) == (act_ret >= 0.0) { dir_hits += 1; }
        if c_h >= fc.p10[hor - 1] && c_h <= fc.p90[hor - 1] { ci80_hits += 1; }
        if c_h >= fc.p05[hor - 1] && c_h <= fc.p95[hor - 1] { ci90_hits += 1; }
        let mut rv = 0.0;
        for k in idx..idx + hor { let r = (fc_bars[k].close / fc_bars[k - 1].close).ln(); rv += r * r; }
        let realized_vol = (rv / hor as f64).sqrt();
        let pred_vol = fc.pred_volatility.iter().sum::<f64>() / hor as f64;
        vol_errs.push((pred_vol - realized_vol).abs());
        r2_sum += fc.har_r2;
        total_eval += 1;
        idx += step;
    }
    let fc_ms = t_fc.elapsed().as_secs_f64() * 1000.0;
    let fc_json = format!(
        "{{\"windows\":{},\"horizon\":{},\"paths\":256,\"total_ms\":{:.2},\"ms_per_window\":{:.3},\"rank_ic\":{:.4},\"dir_acc_pct\":{:.2},\"ci80_coverage_pct\":{:.2},\"ci90_coverage_pct\":{:.2},\"vol_mae_bps\":{:.4},\"mean_har_r2\":{:.4}}}",
        total_eval, hor, fc_ms, fc_ms / total_eval.max(1) as f64,
        spearman_rank_ic(&fc_preds, &fc_actuals),
        dir_hits as f64 / total_eval.max(1) as f64 * 100.0,
        ci80_hits as f64 / total_eval.max(1) as f64 * 100.0,
        ci90_hits as f64 / total_eval.max(1) as f64 * 100.0,
        (vol_errs.iter().sum::<f64>() / vol_errs.len().max(1) as f64) * 10_000.0,
        r2_sum / total_eval.max(1) as f64
    );

    if json {
        println!(
            "{{\"version\":\"{TCS_VERSION}\",\"fidelity\":[{}],\"competitors\":[{}],\"tier_ablation\":[{}],\"chart_functors\":[{}],\"scaling\":[{}],\"tensor4d\":{{\"assets\":4,\"timeframes\":[1,5,15,60],\"max_consistency_bps\":{:.4},\"ledoit_wolf_delta\":{:.4}}},\"backtest\":{},\"forecast\":{},\"kronos_ref\":{{\"mini_params\":4100000,\"small_params\":24700000,\"base_params\":102300000,\"large_params\":499200000,\"base_context\":512,\"mini_context\":2048,\"bits_per_bar\":20}}}}",
            fid_json.join(","), comp_json.join(","), tier_json.join(","), chart_json.join(","),
            scale_json.join(","), t4_max_err, cov.shrinkage_intensity, bt_json, fc_json
        );
    } else {
        println!("TCS-1 v{TCS_VERSION} bench complete. Use --json for structured output.");
    }
}

fn spearman_rank_ic(x: &[f64], y: &[f64]) -> f64 {
    let n = x.len().min(y.len());
    if n < 3 { return 0.0; }
    let rx = ranks(&x[..n]);
    let ry = ranks(&y[..n]);
    let mx = rx.iter().sum::<f64>() / n as f64;
    let my = ry.iter().sum::<f64>() / n as f64;
    let (mut num, mut dx, mut dy) = (0.0, 0.0, 0.0);
    for i in 0..n {
        let (a, b) = (rx[i] - mx, ry[i] - my);
        num += a * b; dx += a * a; dy += b * b;
    }
    let den = (dx * dy).sqrt();
    if den > 1e-12 { num / den } else { 0.0 }
}

fn ranks(vals: &[f64]) -> Vec<f64> {
    let mut idx: Vec<usize> = (0..vals.len()).collect();
    idx.sort_by(|&a, &b| vals[a].partial_cmp(&vals[b]).unwrap_or(core::cmp::Ordering::Equal));
    let mut out = vec![0.0; vals.len()];
    for (r, &i) in idx.iter().enumerate() { out[i] = r as f64; }
    out
}

fn fmt_json_f64(v: f64, prec: usize) -> String {
    if v.is_finite() { format!("{:.prec$}", v) } else { "0".to_string() }
}

fn cmd_eval_csv(args: &[String]) {
    if args.is_empty() {
        eprintln!("Usage: tokcandle eval-csv <in.csv> [--json] [--charts] [--backtest-strats 500] [--forecast]");
        return;
    }
    let path = &args[0];
    let bars = parse_csv(path);
    if bars.len() < 16 {
        eprintln!("eval-csv requires at least 16 valid bars (got {})", bars.len());
        return;
    }
    let do_charts = args.iter().any(|a| a == "--charts");
    let do_forecast = args.iter().any(|a| a == "--forecast");
    let bt_strats: usize = get_flag_val(args, "--backtest-strats").and_then(|s| s.parse().ok()).unwrap_or(500);
    let dt_ref = bars[0].duration_secs.max(1.0);
    let n = bars.len();

    let grid = default_strategy_grid(bt_strats, 2.0);
    let raw_bt = run_backtest_sweep(&bars, &grid, 252.0);
    let raw_sharpes: Vec<f64> = raw_bt.iter().map(|m| m.sharpe).collect();
    let mae_of = |a: &[tokcandle_core::BacktestMetrics], b: &[tokcandle_core::BacktestMetrics], f: fn(&tokcandle_core::BacktestMetrics) -> f64| -> f64 {
        a.iter().zip(b.iter()).map(|(x, y)| (f(x) - f(y)).abs()).sum::<f64>() / a.len().max(1) as f64
    };

    let mut method_rows: Vec<String> = Vec::new();
    let eval_one = |name: &str, bits: u32, rec: &[Candle], elapsed_ms: f64, bytes_per_bar: f64| -> String {
        let em = evaluate_expert_metrics(&bars, rec);
        let rec_bt = run_backtest_sweep(rec, &grid, 252.0);
        let rec_sharpes: Vec<f64> = rec_bt.iter().map(|m| m.sharpe).collect();
        let sh_mae = mae_of(&raw_bt, &rec_bt, |m| m.sharpe);
        let sh_rho = spearman_rank_ic(&raw_sharpes, &rec_sharpes);
        let cagr_mae_bps = mae_of(&raw_bt, &rec_bt, |m| m.cagr) * 10_000.0;
        let maxdd_mae_bps = mae_of(&raw_bt, &rec_bt, |m| m.max_drawdown) * 10_000.0;
        let bps_thr = n as f64 / (elapsed_ms.max(0.001) / 1000.0);
        format!(
            "{{\"method\":\"{}\",\"bits\":{},\"bytes_per_bar\":{},\"elapsed_ms\":{},\"bars_per_sec\":{:.0},\"rmse_bps\":{},\"mae_bps\":{},\"p99_err_bps\":{},\"p999_err_bps\":{},\"max_err_bps\":{},\"log_ret_corr\":{},\"sqnr_db\":{},\"parkinson_vol_err_pct\":{},\"gk_vol_err_pct\":{},\"rs_vol_err_pct\":{},\"yz_vol_err_pct\":{},\"vol_log_rmse\":{},\"vwap_err_bps\":{},\"arb_viol_pct\":{},\"bt_sharpe_mae\":{},\"bt_sharpe_rank_rho\":{},\"bt_cagr_mae_bps\":{},\"bt_maxdd_mae_bps\":{}}}",
            name, bits, fmt_json_f64(bytes_per_bar, 3), fmt_json_f64(elapsed_ms, 3), bps_thr,
            fmt_json_f64(em.rmse_bps, 4), fmt_json_f64(em.mae_bps, 4),
            fmt_json_f64(em.p99_err_bps, 4), fmt_json_f64(em.p999_err_bps, 4), fmt_json_f64(em.max_err_bps, 4),
            fmt_json_f64(em.log_ret_corr, 6), fmt_json_f64(em.sqnr_db, 2),
            fmt_json_f64(em.parkinson_vol_err_pct, 4), fmt_json_f64(em.gk_vol_err_pct, 4),
            fmt_json_f64(em.rs_vol_err_pct, 4), fmt_json_f64(em.yz_vol_err_pct, 4),
            fmt_json_f64(em.vol_log_rmse, 4), fmt_json_f64(em.vwap_err_bps, 4),
            fmt_json_f64(em.arbitrage_violation_rate * 100.0, 2),
            fmt_json_f64(sh_mae, 6), fmt_json_f64(sh_rho, 6),
            fmt_json_f64(cagr_mae_bps, 4), fmt_json_f64(maxdd_mae_bps, 4)
        )
    };

    // TCS-1 tiers (timed across encode+decode)
    let t0 = Instant::now();
    let enc = encode_stream(&bars, SIGMA_INIT, dt_ref, 1024, false);
    let d0 = decode_stream(&enc.tokens, enc.anchor_close, enc.anchor_sigma, enc.anchor_volume, dt_ref, Tier::T0, &enc.checkpoints);
    let ms_t0 = t0.elapsed().as_secs_f64() * 1000.0;
    method_rows.push(eval_one("tcs1_t0_12b", 12, &d0, ms_t0, 1.5));

    let t1 = Instant::now();
    let enc1 = encode_stream(&bars, SIGMA_INIT, dt_ref, 1024, false);
    let d1 = decode_stream(&enc1.tokens, enc1.anchor_close, enc1.anchor_sigma, enc1.anchor_volume, dt_ref, Tier::T1, &enc1.checkpoints);
    let ms_t1 = t1.elapsed().as_secs_f64() * 1000.0;
    method_rows.push(eval_one("tcs1_t1_32b", 32, &d1, ms_t1, 4.0));

    let t2 = Instant::now();
    let enc2 = encode_stream(&bars, SIGMA_INIT, dt_ref, 1024, false);
    let d2 = decode_stream(&enc2.tokens, enc2.anchor_close, enc2.anchor_sigma, enc2.anchor_volume, dt_ref, Tier::T2, &enc2.checkpoints);
    let ms_t2 = t2.elapsed().as_secs_f64() * 1000.0;
    let kbin_std_len = 56 + enc2.checkpoints.len() * 32 + n * 8;
    method_rows.push(eval_one("tcs1_t2_64b", 64, &d2, ms_t2, kbin_std_len as f64 / n as f64));

    let tl = Instant::now();
    let kbin_l = encode_kbin(&bars, ChartType::Ohlcv, SIGMA_INIT, dt_ref, 1024, true);
    let (_, dl) = decode_kbin(&kbin_l, Tier::T2, true).expect("lossless decode");
    let ms_tl = tl.elapsed().as_secs_f64() * 1000.0;
    method_rows.push(eval_one("tcs1_lossless", 576, &dl, ms_tl, kbin_l.len() as f64 / n as f64));

    // All 7 competitor / ablation baselines
    for kind in [
        CompetitorKind::KronosBsq20,
        CompetitorKind::KronosBsq20Repaired,
        CompetitorKind::ChronosBin4096,
        CompetitorKind::Fsq1000,
        CompetitorKind::PatchRevIn8,
        CompetitorKind::KitLogRatioInt8,
        CompetitorKind::LinearCanonical64,
    ] {
        let tc = Instant::now();
        let rec = competitor_roundtrip(&bars, kind, 64);
        let ms_c = tc.elapsed().as_secs_f64() * 1000.0;
        let bits = kind.bits_per_bar();
        method_rows.push(eval_one(kind.name(), bits, &rec, ms_c, bits as f64 / 8.0));
    }

    // Optional 12-chart cross-competitor matrix
    let mut chart_rows: Vec<String> = Vec::new();
    if do_charts {
        for ct_id in 0u8..=11u8 {
            let ct = ChartType::from_u8(ct_id);
            let conv = convert_chart(&bars, ct, 0.0);
            if conv.is_empty() { continue; }
            let enc_c = encode_stream(&conv, SIGMA_INIT, dt_ref, 1024, false);
            let d_t2 = decode_stream(&enc_c.tokens, enc_c.anchor_close, enc_c.anchor_sigma, enc_c.anchor_volume, dt_ref, Tier::T2, &enc_c.checkpoints);
            let d_t1 = decode_stream(&enc_c.tokens, enc_c.anchor_close, enc_c.anchor_sigma, enc_c.anchor_volume, dt_ref, Tier::T1, &enc_c.checkpoints);
            let candidates = [
                ("tcs1_t2_64b", d_t2),
                ("tcs1_t1_32b", d_t1),
                ("kronos_bsq_20b", competitor_roundtrip(&conv, CompetitorKind::KronosBsq20, 64)),
                ("chronos_bin_4096", competitor_roundtrip(&conv, CompetitorKind::ChronosBin4096, 64)),
                ("patch_revin_8b", competitor_roundtrip(&conv, CompetitorKind::PatchRevIn8, 64)),
                ("kit_logratio_40b", competitor_roundtrip(&conv, CompetitorKind::KitLogRatioInt8, 64)),
            ];
            for (mname, rec) in candidates {
                let em = evaluate_expert_metrics(&conv, &rec);
                chart_rows.push(format!(
                    "{{\"chart\":\"{}\",\"output_bars\":{},\"method\":\"{}\",\"rmse_bps\":{},\"sqnr_db\":{},\"rs_vol_err_pct\":{},\"arb_viol_pct\":{}}}",
                    ct.name(), conv.len(), mname,
                    fmt_json_f64(em.rmse_bps, 4), fmt_json_f64(em.sqnr_db, 2),
                    fmt_json_f64(em.rs_vol_err_pct, 4), fmt_json_f64(em.arbitrage_violation_rate * 100.0, 2)
                ));
            }
        }
    }

    // Optional walk-forward HAR-RV + CTW forecast on real CSV
    let fc_json = if do_forecast && n >= 120 {
        let win = (n / 2).min(512).max(64);
        let hor = 12usize;
        let step = ((n - win - hor) / 30).max(16);
        let mut fc_preds = Vec::new();
        let mut fc_actuals = Vec::new();
        let mut vol_errs = Vec::new();
        let mut ci80 = 0usize;
        let mut ci90 = 0usize;
        let mut dir_hits = 0usize;
        let mut evals = 0usize;
        let mut r2_sum = 0.0;
        let t_fc = Instant::now();
        let mut idx = win;
        while idx + hor < n {
            let fc = forecast_mc(&bars[idx - win..idx], hor, 256, dt_ref, idx as u64);
            let c0 = bars[idx - 1].close;
            let ch = bars[idx + hor - 1].close;
            let pr = (fc.median[hor - 1] / c0).ln();
            let ar = (ch / c0).ln();
            fc_preds.push(pr);
            fc_actuals.push(ar);
            if (pr >= 0.0) == (ar >= 0.0) { dir_hits += 1; }
            if ch >= fc.p10[hor - 1] && ch <= fc.p90[hor - 1] { ci80 += 1; }
            if ch >= fc.p05[hor - 1] && ch <= fc.p95[hor - 1] { ci90 += 1; }
            let mut rv = 0.0;
            for k in idx..idx + hor { let r = (bars[k].close / bars[k - 1].close).ln(); rv += r * r; }
            let realized_vol = (rv / hor as f64).sqrt();
            let pred_vol = fc.pred_volatility.iter().sum::<f64>() / hor as f64;
            vol_errs.push((pred_vol - realized_vol).abs());
            r2_sum += fc.har_r2;
            evals += 1;
            idx += step;
        }
        let ms = t_fc.elapsed().as_secs_f64() * 1000.0;
        format!(
            "{{\"windows\":{},\"window_len\":{},\"horizon\":{},\"paths\":256,\"ms_per_window\":{},\"rank_ic\":{},\"dir_acc_pct\":{},\"ci80_coverage_pct\":{},\"ci90_coverage_pct\":{},\"vol_mae_bps\":{},\"mean_har_r2\":{}}}",
            evals, win, hor, fmt_json_f64(ms / evals.max(1) as f64, 3),
            fmt_json_f64(spearman_rank_ic(&fc_preds, &fc_actuals), 4),
            fmt_json_f64(dir_hits as f64 / evals.max(1) as f64 * 100.0, 2),
            fmt_json_f64(ci80 as f64 / evals.max(1) as f64 * 100.0, 2),
            fmt_json_f64(ci90 as f64 / evals.max(1) as f64 * 100.0, 2),
            fmt_json_f64((vol_errs.iter().sum::<f64>() / vol_errs.len().max(1) as f64) * 10_000.0, 4),
            fmt_json_f64(r2_sum / evals.max(1) as f64, 4)
        )
    } else {
        "null".to_string()
    };

    println!(
        "{{\"file\":\"{}\",\"bars\":{},\"dt_ref\":{},\"backtest_strats\":{},\"methods\":[{}],\"charts\":[{}],\"forecast\":{}}}",
        path, n, dt_ref, bt_strats, method_rows.join(","), chart_rows.join(","), fc_json
    );
}

fn cmd_eval_panel3d(args: &[String]) {
    if args.len() < 4 {
        eprintln!("Usage: tokcandle eval-panel3d <a.csv> <b.csv> <c.csv> <d.csv> [--btc5m <f>] [--btc15m <f>] [--json]");
        return;
    }
    let raw_assets: Vec<Vec<Candle>> = args[0..4].iter().map(|p| parse_csv(p)).collect();
    let min_n = raw_assets.iter().map(|v| v.len()).min().unwrap_or(0);
    let assets: Vec<Vec<Candle>> = raw_assets.iter().map(|v| v[v.len() - min_n..].to_vec()).collect();
    let cov_raw = ledoit_wolf_cov(&assets);

    let tcs_assets: Vec<Vec<Candle>> = assets.iter().map(|b| {
        let e = encode_stream(b, SIGMA_INIT, 60.0, 1024, false);
        decode_stream(&e.tokens, e.anchor_close, e.anchor_sigma, e.anchor_volume, 60.0, Tier::T2, &e.checkpoints)
    }).collect();
    let bsq_assets: Vec<Vec<Candle>> = assets.iter().map(|b| competitor_roundtrip(b, CompetitorKind::KronosBsq20, 64)).collect();
    let lin_assets: Vec<Vec<Candle>> = assets.iter().map(|b| competitor_roundtrip(b, CompetitorKind::LinearCanonical64, 64)).collect();
    let cov_tcs = ledoit_wolf_cov(&tcs_assets);
    let cov_bsq = ledoit_wolf_cov(&bsq_assets);
    let cov_lin = ledoit_wolf_cov(&lin_assets);

    let frob = |a: &[f64], b: &[f64]| -> f64 {
        a.iter().zip(b.iter()).map(|(x, y)| (x - y) * (x - y)).sum::<f64>().sqrt()
    };

    // Theorem 6 monoid rollup against official Binance 5m & 15m klines
    let mut rollup_json = Vec::new();
    for (flag, factor, label) in [("--btc5m", 5usize, "5m"), ("--btc15m", 15usize, "15m")] {
        if let Some(p) = get_flag_val(args, flag) {
            let official = parse_csv(p);
            let btc1m = &raw_assets[0];
            let agg_raw = aggregate_candles_monoid(btc1m, factor);
            let e1 = encode_stream(btc1m, SIGMA_INIT, 60.0, 1024, false);
            let d1 = decode_stream(&e1.tokens, e1.anchor_close, e1.anchor_sigma, e1.anchor_volume, 60.0, Tier::T2, &e1.checkpoints);
            let agg_tcs = aggregate_candles_monoid(&d1, factor);
            let k = official.len().min(agg_raw.len()).min(agg_tcs.len());
            let r_raw = evaluate_fidelity(&official[..k], &agg_raw[..k]);
            let r_tcs = evaluate_fidelity(&official[..k], &agg_tcs[..k]);
            rollup_json.push(format!(
                "{{\"timeframe\":\"{}\",\"factor\":{},\"aligned_bars\":{},\"raw_monoid_vs_exchange_rmse_bps\":{},\"tcs1_t2_monoid_vs_exchange_rmse_bps\":{},\"arb_viol_pct\":{}}}",
                label, factor, k, fmt_json_f64(r_raw.rmse_bps, 6), fmt_json_f64(r_tcs.rmse_bps, 4), fmt_json_f64(r_tcs.arbitrage_violation_rate * 100.0, 2)
            ));
        }
    }

    println!(
        "{{\"assets\":4,\"aligned_bars\":{},\"raw_ledoit_wolf_delta\":{},\"tcs1_corr_frob_err\":{},\"bsq_corr_frob_err\":{},\"linear64_corr_frob_err\":{},\"exchange_rollup\":[{}]}}",
        min_n,
        fmt_json_f64(cov_raw.shrinkage_intensity, 4),
        fmt_json_f64(frob(&cov_raw.corr, &cov_tcs.corr), 6),
        fmt_json_f64(frob(&cov_raw.corr, &cov_bsq.corr), 6),
        fmt_json_f64(frob(&cov_raw.corr, &cov_lin.corr), 6),
        rollup_json.join(",")
    );
}
