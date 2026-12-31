#include <stdio.h>
#include <stdlib.h>
#include "tokcandle.h"

int main(void) {
    printf("tokcandle C FFI v%s (code 0x%08x)\n", (const char*)tcs_version(), tcs_version_code());

    /* 4 sample OHLCVA bars */
    double raw[4 * 6] = {
        100.0, 102.5, 99.1, 101.8, 12000.0, 1218000.0,
        101.8, 104.0, 101.2, 103.5, 18500.0, 1900000.0,
        103.5, 103.9, 98.4, 99.0,  29000.0, 2920000.0,
        99.0,  100.5, 98.8, 100.1, 14200.0, 1418000.0
    };

    uint64_t tokens[4];
    double anchor[3];
    int32_t enc = tcs_encode_ohlcv(raw, 4, 0.01, 60.0, tokens, anchor);
    if (enc != 4) {
        fprintf(stderr, "encode failed: %d\n", enc);
        return 1;
    }

    uint16_t t0[4];
    uint32_t t1[4], t2[4];
    if (tcs_extract_tiers(tokens, 4, t0, t1, t2) != 4) {
        fprintf(stderr, "extract_tiers failed\n");
        return 1;
    }
    for (int i = 0; i < 4; ++i) {
        printf("bar[%d] token=0x%016llx  T0=0x%03x  T1=0x%05x  T2=0x%08x\n",
               i, (unsigned long long)tokens[i], t0[i], t1[i], t2[i]);
    }

    double recon[4 * 6];
    if (tcs_decode_ohlcv(tokens, 4, anchor[0], anchor[1], anchor[2], 60.0, TCS_TIER_T2, recon) != 4) {
        fprintf(stderr, "decode failed\n");
        return 1;
    }

    double rep[8];
    if (tcs_evaluate_fidelity(raw, recon, 4, rep) != 0) {
        fprintf(stderr, "evaluate_fidelity failed\n");
        return 1;
    }
    printf("T2 Fidelity: RMSE=%.4f bps, MAE=%.4f bps, ArbViol=%.4f%%\n",
           rep[0], rep[1], rep[7] * 100.0);

    if (rep[7] != 0.0) {
        fprintf(stderr, "FAIL: non-zero arbitrage violation!\n");
        return 1;
    }
    return 0;
}
