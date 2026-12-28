#include <iostream>
#include <vector>
#include "tokcandle.hpp"

int main() {
    std::vector<double> bars = {
        100.0, 102.5, 99.1, 101.8, 12000.0, 1218000.0,
        101.8, 104.0, 101.2, 103.5, 18500.0, 1900000.0,
        103.5, 103.9, 98.4, 99.0,  29000.0, 2920000.0,
        99.0,  100.5, 98.8, 100.1, 14200.0, 1418000.0
    };
    auto enc = tcs::encode(bars);
    auto dec = tcs::decode(enc.tokens, enc.anchor, tcs::Tier::T2);
    auto rep = tcs::evaluate_fidelity(bars, dec);
    auto agg = tcs::aggregate_monoid(bars, 2);
    std::cout << "C++20 TCS-1 OK | tokens=" << enc.tokens.size()
              << " | RMSE=" << rep.rmse_bps << " bps"
              << " | ArbViol=" << (rep.arb_viol_rate * 100.0) << "%"
              << " | monoid_2x_bars=" << (agg.size() / 6) << "\n";
    return rep.arb_viol_rate == 0.0 ? 0 : 1;
}
