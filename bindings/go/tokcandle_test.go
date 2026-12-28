package tokcandle

import "testing"

func TestEncodeDecodeChartsMonoidAndFidelity(t *testing.T) {
	if VersionCode() != 0x00010100 {
		t.Fatalf("expected version code 0x00010100, got 0x%08x", VersionCode())
	}

	bars := []float64{
		100.0, 102.5, 99.1, 101.8, 12000.0, 1218000.0,
		101.8, 104.0, 101.2, 103.5, 18500.0, 1900000.0,
		103.5, 103.9, 98.4, 99.0, 29000.0, 2920000.0,
		99.0, 100.5, 98.8, 100.1, 14200.0, 1418000.0,
		100.1, 101.9, 99.7, 101.2, 16000.0, 1612000.0,
		101.2, 103.2, 100.8, 102.8, 21000.0, 2145000.0,
	}
	toks, anc, err := Encode(bars, 0.01, 60.0)
	if err != nil {
		t.Fatalf("Encode failed: %v", err)
	}
	if len(toks) != 6 {
		t.Fatalf("expected 6 tokens, got %d", len(toks))
	}

	for _, tier := range []Tier{TierT0, TierT1, TierT2} {
		rec, err := Decode(toks, anc, tier, 60.0)
		if err != nil {
			t.Fatalf("Decode tier %d failed: %v", tier, err)
		}
		rep, err := EvaluateFidelity(bars, rec)
		if err != nil {
			t.Fatalf("EvaluateFidelity failed: %v", err)
		}
		if rep.ArbitrageViolationRate != 0 {
			t.Fatalf("expected 0 arbitrage violations at tier %d, got %v", tier, rep.ArbitrageViolationRate)
		}
	}

	for ct := ChartOhlcv; ct <= ChartFootprint; ct++ {
		conv, err := ConvertChart(bars, ct, 0.0)
		if err != nil || len(conv) < 6 {
			t.Fatalf("ConvertChart %d failed: len=%d err=%v", ct, len(conv), err)
		}
	}

	agg, err := AggregateMonoid(bars, 3)
	if err != nil || len(agg) != 12 {
		t.Fatalf("AggregateMonoid failed: len=%d err=%v", len(agg), err)
	}

	for ck := CompetitorKronosBSQ; ck <= CompetitorPatchRevIN; ck++ {
		rec, err := CompetitorRoundtrip(bars, ck, 4)
		if err != nil || len(rec) != len(bars) {
			t.Fatalf("CompetitorRoundtrip %d failed: len=%d err=%v", ck, len(rec), err)
		}
	}
}
