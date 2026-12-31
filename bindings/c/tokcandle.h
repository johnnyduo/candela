#ifndef TOKCANDLE_H
#define TOKCANDLE_H

#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

/* 12 universal chart types */
#define TCS_CHART_OHLCV            0
#define TCS_CHART_HEIKIN_ASHI      1
#define TCS_CHART_RENKO            2
#define TCS_CHART_RANGE            3
#define TCS_CHART_KAGI             4
#define TCS_CHART_POINT_AND_FIGURE 5
#define TCS_CHART_VOLUME_BAR       6
#define TCS_CHART_DOLLAR_BAR       7
#define TCS_CHART_TICK_BAR         8
#define TCS_CHART_LINE_BREAK       9
#define TCS_CHART_IMBALANCE_BAR    10
#define TCS_CHART_FOOTPRINT        11

/* Resolution tiers */
#define TCS_TIER_T0 0
#define TCS_TIER_T1 1
#define TCS_TIER_T2 2

/* Competitor and ablation baseline IDs */
#define TCS_COMP_KRONOS_BSQ          0
#define TCS_COMP_CHRONOS_BIN         1
#define TCS_COMP_FSQ                 2
#define TCS_COMP_PATCH_REVIN         3
#define TCS_COMP_KRONOS_BSQ_REPAIRED 4
#define TCS_COMP_KIT_LOGRATIO        5
#define TCS_COMP_LINEAR_CANON64      6

const uint8_t* tcs_version(void);
uint32_t tcs_version_code(void);

int32_t tcs_encode_ohlcv(const double* in_ohlcv, size_t n, double anchor_sigma, double dt_ref, uint64_t* out_tokens, double* out_anchor);
int32_t tcs_decode_ohlcv(const uint64_t* in_tokens, size_t n, double anchor_close, double anchor_sigma, double anchor_volume, double dt_ref, uint8_t tier, double* out_ohlcv);
int32_t tcs_extract_tiers(const uint64_t* in_tokens, size_t n, uint16_t* out_t0, uint32_t* out_t1, uint32_t* out_t2);
int32_t tcs_convert_chart(const double* in_ohlcv, size_t n, uint8_t chart_type, double param, double* out_ohlcv, size_t out_cap);
int32_t tcs_aggregate_monoid(const double* in_ohlcv, size_t n, size_t factor, double* out_ohlcv, size_t out_cap);
int32_t tcs_backtest_sweep(const double* in_ohlcv, size_t n, size_t num_strats, double cost_bps, double bars_per_year, double* out_metrics);
int32_t tcs_backtest_sweep_parallel(const double* in_ohlcv, size_t n, size_t num_strats, double cost_bps, double bars_per_year, size_t num_threads, double* out_metrics);
int32_t tcs_forecast_mc(const double* in_ohlcv, size_t n, size_t horizon, size_t num_paths, double dt_ref, uint64_t seed, double* out_fc);
int32_t tcs_forecast_mc_v2(const double* in_ohlcv, size_t n, size_t horizon, size_t num_paths, double dt_ref, uint64_t seed, double* out_fc);
int32_t tcs_evaluate_fidelity(const double* ref_ohlcv, const double* rec_ohlcv, size_t n, double* out_report);
int32_t tcs_bsq_roundtrip(const double* in_ohlcv, size_t n, size_t window, double* out_ohlcv);
int32_t tcs_competitor_roundtrip(const double* in_ohlcv, size_t n, uint8_t kind, size_t window, double* out_ohlcv);
double  tcs_panel3d_cov(const double* panel_ohlcv, size_t num_assets, size_t num_bars, double* out_corr, double* out_vols);

#ifdef __cplusplus
}
#endif

#endif /* TOKCANDLE_H */
