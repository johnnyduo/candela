import math
import unittest
from tokcandle import (
    ChartType,
    CompetitorKind,
    StreamingEncoder,
    Tier,
    TokenizedCandlePredictor,
    aggregate_monoid,
    backtest_sweep,
    competitor_roundtrip,
    convert_chart,
    decode,
    encode,
    evaluate_fidelity,
    export_chart_data,
    extract_tiers,
    forecast_mc_v2,
    is_native_loaded,
    pack_canonical,
)
from tokcandle.core import _q_s, _q_u


def make_bars(n=240):
    bars = []
    c = 100.0
    for i in range(n):
        o = c * (1.0 + 0.001 * math.sin(i * 0.13))
        c = o * (1.0 + 0.004 * math.cos(i * 0.21))
        h = max(o, c) * (1.0 + 0.002)
        l = min(o, c) * (1.0 - 0.002)
        v = 10000.0 + 2500.0 * abs(math.sin(i * 0.07))
        bars.append((o, h, l, c, v, v * 0.5 * (o + c)))
    return bars


class TestTokCandle(unittest.TestCase):
    def test_native_python_and_streaming_bit_exact(self):
        bars = make_bars(128)
        self.assertTrue(is_native_loaded())
        t_nat, a_nat = encode(bars, use_native=True)
        t_py, a_py = encode(bars, use_native=False)
        self.assertEqual(t_nat, t_py)
        self.assertEqual(a_nat, a_py)

        se = StreamingEncoder()
        t_str = [se.push(b) for b in bars]
        self.assertEqual(t_str, t_nat)

    def test_dt_ref_and_round_half_away_ties(self):
        # Exact .5 ties must round away from zero like Rust f64::round()
        # For bits=4 unsigned (levels=15), z = 2.5 / 15 -> t = 2.5 -> 3 (not 2)
        self.assertEqual(_q_u(2.5 / 15.0, 4), 3)
        self.assertEqual(_q_u(10.5 / 15.0, 4), 11)
        # For bits=4 signed (levels=14), t = 2.5 => z = 2.5 / 7 - 1
        self.assertEqual(_q_s(2.5 / 7.0 - 1.0, 4), 3)
        self.assertEqual(_q_s(float("nan"), 4), 7)
        self.assertEqual(_q_u(float("nan"), 4), 0)

        # dt_ref = 3600 must produce bit-identical tokens across native FFI and pure Python
        bars = make_bars(64)
        t_nat, a_nat = encode(bars, dt_ref=3600.0, use_native=True)
        t_py, a_py = encode(bars, dt_ref=3600.0, use_native=False)
        self.assertEqual(t_nat, t_py)
        self.assertEqual(a_nat, a_py)

    def test_tiers_and_fidelity(self):
        bars = make_bars(256)
        toks, anchor = encode(bars)
        t0, _, _ = extract_tiers(toks)
        self.assertTrue(all(0 <= x < 4096 for x in t0))
        r0 = evaluate_fidelity(bars, decode(toks, anchor, tier=Tier.T0))
        r1 = evaluate_fidelity(bars, decode(toks, anchor, tier=Tier.T1))
        r2 = evaluate_fidelity(bars, decode(toks, anchor, tier=Tier.T2))
        self.assertGreater(r0["rmse_bps"], r1["rmse_bps"])
        self.assertGreater(r1["rmse_bps"], r2["rmse_bps"])
        self.assertEqual(r2["arbitrage_violation_rate"], 0.0)

    def test_12_charts_monoid_adapters_competitors_and_har_rv(self):
        bars = make_bars(300)
        for ct in ChartType:
            conv = convert_chart(bars, ct)
            self.assertGreater(len(conv), 0)
        agg = aggregate_monoid(bars, factor=5)
        self.assertEqual(len(agg), 60)
        for fmt in ("lightweight-charts", "echarts", "plotly", "uplot", "highcharts"):
            out = export_chart_data(bars[:10], fmt)
            self.assertTrue(out)
        self.assertEqual(len(list(CompetitorKind)), 7)
        for ck in CompetitorKind:
            rec = competitor_roundtrip(bars, ck, window=64)
            self.assertEqual(len(rec), len(bars))
        fc = forecast_mc_v2(bars, horizon=12, num_paths=128)
        self.assertLessEqual(fc["p05"][0], fc["p95"][0])
        self.assertGreaterEqual(fc["cvar95_pct"], fc["var95_pct"])
        self.assertEqual(len(backtest_sweep(bars, num_strats=16)), 16)
        self.assertEqual(len(TokenizedCandlePredictor().predict(bars, pred_len=8)["median"]), 8)

    def test_dirty_inputs_and_empty_edge_cases(self):
        self.assertEqual(encode([])[0], [])
        self.assertEqual(decode([], (100.0, 0.01, 1.0)), [])
        self.assertEqual(convert_chart([], ChartType.RENKO), [])
        self.assertEqual(aggregate_monoid([], factor=5), [])
        self.assertEqual(competitor_roundtrip([], CompetitorKind.KRONOS_BSQ), [])
        with self.assertRaises(ValueError):
            aggregate_monoid(make_bars(10), factor=0)
        with self.assertRaises(ValueError):
            competitor_roundtrip(make_bars(10), CompetitorKind.KRONOS_BSQ, window=0)
        dirty = [
            (float("nan"), float("inf"), float("-inf"), -5.0, -1.0, float("nan")),
            (100.0, 90.0, 110.0, 105.0, 0.0, 0.0),
        ]
        t_nat, a_nat = encode(dirty, use_native=True)
        t_py, a_py = encode(dirty, use_native=False)
        self.assertEqual(t_nat, t_py)
        self.assertEqual(a_nat, a_py)
        rec = decode(t_nat, a_nat, tier=Tier.T2)
        for o, h, l, c, v, a in rec:
            self.assertTrue(0 < l <= min(o, c) <= max(o, c) <= h)
            self.assertTrue(math.isfinite(v) and math.isfinite(a))
        # Pack canonical tolerates NaN cleanly without raising
        self.assertIsInstance(pack_canonical(float("nan"), 0.0, 0.0, 0.0, 0.0, 0.5, 0.0, 0.0, 0.01), int)


if __name__ == "__main__":
    unittest.main()
