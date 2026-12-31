// Package tokcandle provides idiomatic Go bindings to the TCS-1 C ABI (libtokcandle_ffi).
package tokcandle

/*
#cgo CFLAGS: -I${SRCDIR}/../c
#cgo darwin LDFLAGS: -L${SRCDIR}/../../target/release -Wl,-rpath,${SRCDIR}/../../target/release -ltokcandle_ffi -lm
#cgo linux LDFLAGS: -L${SRCDIR}/../../target/release -Wl,-rpath,${SRCDIR}/../../target/release -ltokcandle_ffi -lm
#include "tokcandle.h"
*/
import "C"
import (
	"errors"
	"unsafe"
)

type Tier uint8

const (
	TierT0 Tier = 0
	TierT1 Tier = 1
	TierT2 Tier = 2
)

type ChartType uint8

const (
	ChartOhlcv          ChartType = 0
	ChartHeikinAshi     ChartType = 1
	ChartRenko          ChartType = 2
	ChartRange          ChartType = 3
	ChartKagi           ChartType = 4
	ChartPointAndFigure ChartType = 5
	ChartVolumeBar      ChartType = 6
	ChartDollarBar      ChartType = 7
	ChartTickBar        ChartType = 8
	ChartLineBreak      ChartType = 9
	ChartImbalanceBar   ChartType = 10
	ChartFootprint      ChartType = 11
)

type CompetitorKind uint8

const (
	CompetitorKronosBSQ         CompetitorKind = 0
	CompetitorChronosBin        CompetitorKind = 1
	CompetitorFSQ               CompetitorKind = 2
	CompetitorPatchRevIN        CompetitorKind = 3
	CompetitorKronosBSQRepaired CompetitorKind = 4
	CompetitorKitLogRatio       CompetitorKind = 5
	CompetitorLinearCanon64     CompetitorKind = 6
)

// Anchor stores the initial causal state required to decode a token stream.
type Anchor struct {
	Close  float64
	Sigma  float64
	Volume float64
}

// FidelityReport summarizes reconstruction accuracy and no-arbitrage adherence.
type FidelityReport struct {
	RMSEBps                float64
	MAEBps                 float64
	MSEBps2                float64
	P999ErrBps             float64
	MaxErrBps              float64
	GKVolErrPct            float64
	RSVolErrPct            float64
	ArbitrageViolationRate float64
}

// VersionCode returns major<<16 | minor<<8 | patch.
func VersionCode() uint32 {
	return uint32(C.tcs_version_code())
}

// Encode encodes interleaved OHLCVA bars (length 6*n) into n KToken64 values.
func Encode(ohlcv []float64, anchorSigma, dtRef float64) ([]uint64, Anchor, error) {
	if len(ohlcv) == 0 || len(ohlcv)%6 != 0 {
		return nil, Anchor{}, errors.New("ohlcv length must be a positive multiple of 6")
	}
	n := len(ohlcv) / 6
	tokens := make([]uint64, n)
	var anc [3]float64
	rc := C.tcs_encode_ohlcv(
		(*C.double)(unsafe.Pointer(&ohlcv[0])),
		C.size_t(n),
		C.double(anchorSigma),
		C.double(dtRef),
		(*C.uint64_t)(unsafe.Pointer(&tokens[0])),
		(*C.double)(unsafe.Pointer(&anc[0])),
	)
	if int(rc) != n {
		return nil, Anchor{}, errors.New("tcs_encode_ohlcv failed")
	}
	return tokens, Anchor{Close: anc[0], Sigma: anc[1], Volume: anc[2]}, nil
}

// Decode decodes n KToken64 tokens at the chosen Tier into interleaved OHLCVA bars (6*n).
func Decode(tokens []uint64, anchor Anchor, tier Tier, dtRef float64) ([]float64, error) {
	n := len(tokens)
	if n == 0 {
		return nil, nil
	}
	out := make([]float64, n*6)
	rc := C.tcs_decode_ohlcv(
		(*C.uint64_t)(unsafe.Pointer(&tokens[0])),
		C.size_t(n),
		C.double(anchor.Close),
		C.double(anchor.Sigma),
		C.double(anchor.Volume),
		C.double(dtRef),
		C.uint8_t(tier),
		(*C.double)(unsafe.Pointer(&out[0])),
	)
	if int(rc) != n {
		return nil, errors.New("tcs_decode_ohlcv failed")
	}
	return out, nil
}

// ConvertChart converts OHLCVA bars into any of the 12 supported chart representations.
func ConvertChart(ohlcv []float64, chartType ChartType, param float64) ([]float64, error) {
	if len(ohlcv) == 0 || len(ohlcv)%6 != 0 {
		return nil, errors.New("ohlcv length must be a positive multiple of 6")
	}
	n := len(ohlcv) / 6
	capBars := n * 4
	if capBars < 64 {
		capBars = 64
	}
	out := make([]float64, capBars*6)
	rc := C.tcs_convert_chart(
		(*C.double)(unsafe.Pointer(&ohlcv[0])),
		C.size_t(n),
		C.uint8_t(chartType),
		C.double(param),
		(*C.double)(unsafe.Pointer(&out[0])),
		C.size_t(capBars),
	)
	if rc < 0 {
		return nil, errors.New("tcs_convert_chart failed")
	}
	produced := int(rc)
	if produced > capBars {
		out = make([]float64, produced*6)
		rc2 := C.tcs_convert_chart(
			(*C.double)(unsafe.Pointer(&ohlcv[0])),
			C.size_t(n),
			C.uint8_t(chartType),
			C.double(param),
			(*C.double)(unsafe.Pointer(&out[0])),
			C.size_t(produced),
		)
		if rc2 < 0 {
			return nil, errors.New("tcs_convert_chart retry failed")
		}
		produced = int(rc2)
		if produced > len(out)/6 {
			produced = len(out) / 6
		}
	}
	return out[:produced*6], nil
}

// AggregateMonoid aggregates OHLCVA bars using the exact canonical monoid homomorphism (Theorem 6).
func AggregateMonoid(ohlcv []float64, factor int) ([]float64, error) {
	if len(ohlcv) == 0 || len(ohlcv)%6 != 0 || factor <= 0 {
		return nil, errors.New("ohlcv must be a positive multiple of 6 and factor > 0")
	}
	n := len(ohlcv) / 6
	capBars := (n + factor - 1) / factor
	out := make([]float64, capBars*6)
	rc := C.tcs_aggregate_monoid(
		(*C.double)(unsafe.Pointer(&ohlcv[0])),
		C.size_t(n),
		C.size_t(factor),
		(*C.double)(unsafe.Pointer(&out[0])),
		C.size_t(capBars),
	)
	if rc < 0 {
		return nil, errors.New("tcs_aggregate_monoid failed")
	}
	produced := int(rc)
	if produced > capBars {
		produced = capBars
	}
	return out[:produced*6], nil
}

// CompetitorRoundtrip executes one of the 7 reference competitor or ablation proxy round-trips.
func CompetitorRoundtrip(ohlcv []float64, kind CompetitorKind, window int) ([]float64, error) {
	if len(ohlcv) == 0 || len(ohlcv)%6 != 0 || window <= 0 {
		return nil, errors.New("ohlcv length must be a positive multiple of 6 and window > 0")
	}
	n := len(ohlcv) / 6
	out := make([]float64, n*6)
	rc := C.tcs_competitor_roundtrip(
		(*C.double)(unsafe.Pointer(&ohlcv[0])),
		C.size_t(n),
		C.uint8_t(kind),
		C.size_t(window),
		(*C.double)(unsafe.Pointer(&out[0])),
	)
	if int(rc) != n {
		return nil, errors.New("tcs_competitor_roundtrip failed")
	}
	return out, nil
}

// EvaluateFidelity evaluates RMSE, MAE, volatility errors, and arbitrage violations.
func EvaluateFidelity(refOhlcv, recOhlcv []float64) (FidelityReport, error) {
	if len(refOhlcv) == 0 || len(refOhlcv)%6 != 0 || len(recOhlcv) < len(refOhlcv) {
		return FidelityReport{}, errors.New("invalid OHLCVA slices for fidelity evaluation")
	}
	n := len(refOhlcv) / 6
	var r [8]float64
	rc := C.tcs_evaluate_fidelity(
		(*C.double)(unsafe.Pointer(&refOhlcv[0])),
		(*C.double)(unsafe.Pointer(&recOhlcv[0])),
		C.size_t(n),
		(*C.double)(unsafe.Pointer(&r[0])),
	)
	if rc != 0 {
		return FidelityReport{}, errors.New("tcs_evaluate_fidelity failed")
	}
	return FidelityReport{
		RMSEBps:                r[0],
		MAEBps:                 r[1],
		MSEBps2:                r[2],
		P999ErrBps:             r[3],
		MaxErrBps:              r[4],
		GKVolErrPct:            r[5],
		RSVolErrPct:            r[6],
		ArbitrageViolationRate: r[7],
	}, nil
}
