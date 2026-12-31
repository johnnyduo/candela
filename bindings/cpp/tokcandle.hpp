#pragma once
// Modern header-only C++20 wrapper for TCS-1 (libtokcandle_ffi).

#include <algorithm>
#include <array>
#include <cstdint>
#include <span>
#include <stdexcept>
#include <vector>
#include "tokcandle.h"

namespace tcs {

enum class Tier : uint8_t { T0 = 0, T1 = 1, T2 = 2 };

enum class ChartType : uint8_t {
    Ohlcv = 0, HeikinAshi = 1, Renko = 2, Range = 3, Kagi = 4, PointAndFigure = 5,
    VolumeBar = 6, DollarBar = 7, TickBar = 8, LineBreak = 9, ImbalanceBar = 10, Footprint = 11
};

enum class CompetitorKind : uint8_t {
    KronosBsq20 = 0,
    ChronosBin4096 = 1,
    Fsq1000 = 2,
    PatchRevIn8 = 3,
    KronosBsq20Repaired = 4,
    KitLogRatio40 = 5,
    LinearCanonical64 = 6
};

struct Anchor {
    double close{1.0};
    double sigma{0.01};
    double volume{1.0};
};

struct Encoded {
    std::vector<uint64_t> tokens;
    Anchor anchor;
};

struct FidelityReport {
    double rmse_bps, mae_bps, mse_bps2, p999_err_bps, max_err_bps, gk_vol_err_pct, rs_vol_err_pct, arb_viol_rate;
};

inline Encoded encode(std::span<const double> ohlcva6, double anchor_sigma = 0.01, double dt_ref = 60.0) {
    if (ohlcva6.size() % 6 != 0) throw std::invalid_argument("ohlcva6 length must be multiple of 6");
    size_t n = ohlcva6.size() / 6;
    Encoded res;
    res.tokens.resize(n);
    std::array<double, 3> anc{};
    int32_t rc = tcs_encode_ohlcv(ohlcva6.data(), n, anchor_sigma, dt_ref, res.tokens.data(), anc.data());
    if (rc < 0) throw std::runtime_error("tcs_encode_ohlcv failed");
    res.anchor = {anc[0], anc[1], anc[2]};
    return res;
}

inline std::vector<double> decode(std::span<const uint64_t> tokens, Anchor a, Tier tier = Tier::T2, double dt_ref = 60.0) {
    std::vector<double> out(tokens.size() * 6);
    int32_t rc = tcs_decode_ohlcv(tokens.data(), tokens.size(), a.close, a.sigma, a.volume, dt_ref, static_cast<uint8_t>(tier), out.data());
    if (rc < 0) throw std::runtime_error("tcs_decode_ohlcv failed");
    return out;
}

inline std::vector<double> aggregate_monoid(std::span<const double> ohlcva6, size_t factor) {
    if (ohlcva6.size() % 6 != 0) throw std::invalid_argument("ohlcva6 length must be multiple of 6");
    if (factor == 0) throw std::invalid_argument("factor must be positive");
    size_t n = ohlcva6.size() / 6;
    if (n == 0) return {};
    size_t cap = (n + factor - 1) / factor;
    std::vector<double> out(cap * 6);
    int32_t produced = tcs_aggregate_monoid(ohlcva6.data(), n, factor, out.data(), cap);
    if (produced < 0) throw std::runtime_error("tcs_aggregate_monoid failed");
    out.resize(static_cast<size_t>(produced) * 6);
    return out;
}

inline FidelityReport evaluate_fidelity(std::span<const double> ref, std::span<const double> rec) {
    size_t n = std::min(ref.size(), rec.size()) / 6;
    if (n == 0) throw std::invalid_argument("ref and rec must contain at least one bar");
    std::array<double, 8> rep{};
    int32_t rc = tcs_evaluate_fidelity(ref.data(), rec.data(), n, rep.data());
    if (rc != 0) throw std::runtime_error("tcs_evaluate_fidelity failed");
    return {rep[0], rep[1], rep[2], rep[3], rep[4], rep[5], rep[6], rep[7]};
}

} // namespace tcs
