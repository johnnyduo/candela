"""Core TCS-1 Python implementation.

Automatically loads `libtokcandle_ffi` via `ctypes` for ~4M+ bars/sec speed,
and includes a bit-exact pure-Python fallback with zero external dependencies.
"""

from __future__ import annotations

import ctypes
import math
import os
from enum import IntEnum
from pathlib import Path
from typing import Dict, List, Optional, Sequence, Tuple

SIGMA_INIT = 0.01
SIGMA_MIN = 1e-5
SIGMA_MAX = 10.0
VAR_FLOOR = 1e-10
LAMBDA_SIGMA = 0.94
LAMBDA_VOL = 0.94
VOLUME_EPS = 1e-8

ALPHA_PRICE = 1.5
MAX_SIGMA_PRICE = 60.0
ALPHA_VOL = 0.75
MAX_VOL_RATIO = 12.0

BITS_B, BITS_G, BITS_U, BITS_D = 12, 10, 10, 10
BITS_DV, BITS_PSI, BITS_DT, BITS_OFI = 8, 6, 4, 4


class Tier(IntEnum):
    T0 = 0
    T1 = 1
    T2 = 2


class ChartType(IntEnum):
    OHLCV = 0
    HEIKIN_ASHI = 1
    RENKO = 2
    RANGE = 3
    KAGI = 4
    POINT_AND_FIGURE = 5
    VOLUME_BAR = 6
    DOLLAR_BAR = 7
    TICK_BAR = 8
    LINE_BREAK = 9
    IMBALANCE_BAR = 10
    FOOTPRINT = 11


class CompetitorKind(IntEnum):
    KRONOS_BSQ = 0
    CHRONOS_BIN = 1
    FSQ = 2
    PATCH_REVIN = 3


def _find_native_lib() -> Optional[ctypes.CDLL]:
    names = ["libtokcandle_ffi.dylib", "libtokcandle_ffi.so", "tokcandle_ffi.dll"]
    here = Path(__file__).resolve()
    candidates: List[Path] = []
    if env := os.environ.get("TOKCANDLE_LIB"):
        candidates.append(Path(env))
    # Search repo target/release relative to bindings/python/tokcandle/core.py
    repo_root = here.parents[3]
    for name in names:
        candidates.append(repo_root / "target" / "release" / name)
        candidates.append(repo_root / "target" / "debug" / name)
        candidates.append(here.parent / name)

    for path in candidates:
        if path.exists():
            try:
                lib = ctypes.CDLL(str(path))
                _configure_lib(lib)
                return lib
            except OSError:
                continue
    return None


def _configure_lib(lib: ctypes.CDLL) -> None:
    lib.tcs_version_code.restype = ctypes.c_uint32
    lib.tcs_encode_ohlcv.argtypes = [
        ctypes.POINTER(ctypes.c_double),
        ctypes.c_size_t,
        ctypes.c_double,
        ctypes.c_double,
        ctypes.POINTER(ctypes.c_uint64),
        ctypes.POINTER(ctypes.c_double),
    ]
    lib.tcs_encode_ohlcv.restype = ctypes.c_int32

    lib.tcs_decode_ohlcv.argtypes = [
        ctypes.POINTER(ctypes.c_uint64),
        ctypes.c_size_t,
        ctypes.c_double,
        ctypes.c_double,
        ctypes.c_double,
        ctypes.c_double,
        ctypes.c_uint8,
        ctypes.POINTER(ctypes.c_double),
    ]
    lib.tcs_decode_ohlcv.restype = ctypes.c_int32

    lib.tcs_extract_tiers.argtypes = [
        ctypes.POINTER(ctypes.c_uint64),
        ctypes.c_size_t,
        ctypes.POINTER(ctypes.c_uint16),
        ctypes.POINTER(ctypes.c_uint32),
        ctypes.POINTER(ctypes.c_uint32),
    ]
    lib.tcs_extract_tiers.restype = ctypes.c_int32

    lib.tcs_convert_chart.argtypes = [
        ctypes.POINTER(ctypes.c_double),
        ctypes.c_size_t,
        ctypes.c_uint8,
        ctypes.c_double,
        ctypes.POINTER(ctypes.c_double),
        ctypes.c_size_t,
    ]
    lib.tcs_convert_chart.restype = ctypes.c_int32

    lib.tcs_backtest_sweep.argtypes = [
        ctypes.POINTER(ctypes.c_double),
        ctypes.c_size_t,
        ctypes.c_size_t,
        ctypes.c_double,
        ctypes.c_double,
        ctypes.POINTER(ctypes.c_double),
    ]
    lib.tcs_backtest_sweep.restype = ctypes.c_int32

    lib.tcs_forecast_mc.argtypes = [
        ctypes.POINTER(ctypes.c_double),
        ctypes.c_size_t,
        ctypes.c_size_t,
        ctypes.c_size_t,
        ctypes.c_double,
        ctypes.c_uint64,
        ctypes.POINTER(ctypes.c_double),
    ]
    lib.tcs_forecast_mc.restype = ctypes.c_int32

    lib.tcs_evaluate_fidelity.argtypes = [
        ctypes.POINTER(ctypes.c_double),
        ctypes.POINTER(ctypes.c_double),
        ctypes.c_size_t,
        ctypes.POINTER(ctypes.c_double),
    ]
    lib.tcs_evaluate_fidelity.restype = ctypes.c_int32

    lib.tcs_aggregate_monoid.argtypes = [
        ctypes.POINTER(ctypes.c_double),
        ctypes.c_size_t,
        ctypes.c_size_t,
        ctypes.POINTER(ctypes.c_double),
        ctypes.c_size_t,
    ]
    lib.tcs_aggregate_monoid.restype = ctypes.c_int32

    lib.tcs_competitor_roundtrip.argtypes = [
        ctypes.POINTER(ctypes.c_double),
        ctypes.c_size_t,
        ctypes.c_uint8,
        ctypes.c_size_t,
        ctypes.POINTER(ctypes.c_double),
    ]
    lib.tcs_competitor_roundtrip.restype = ctypes.c_int32

    lib.tcs_forecast_mc_v2.argtypes = [
        ctypes.POINTER(ctypes.c_double),
        ctypes.c_size_t,
        ctypes.c_size_t,
        ctypes.c_size_t,
        ctypes.c_double,
        ctypes.c_uint64,
        ctypes.POINTER(ctypes.c_double),
    ]
    lib.tcs_forecast_mc_v2.restype = ctypes.c_int32


_LIB = _find_native_lib()


def is_native_loaded() -> bool:
    return _LIB is not None


# --- Pure-Python bit-exact TCS-1 reference ---

def _asinh_c_s(y: float, alpha: float, m: float) -> float:
    return max(-1.0, min(1.0, math.asinh(alpha * y) / math.asinh(alpha * m)))


def _asinh_i_s(z: float, alpha: float, m: float) -> float:
    zc = max(-1.0, min(1.0, z))
    return math.sinh(zc * math.asinh(alpha * m)) / alpha


def _asinh_c_u(y: float, alpha: float, m: float) -> float:
    return max(0.0, min(1.0, math.asinh(alpha * max(0.0, y)) / math.asinh(alpha * m)))


def _asinh_i_u(z: float, alpha: float, m: float) -> float:
    zc = max(0.0, min(1.0, z))
    return max(0.0, math.sinh(zc * math.asinh(alpha * m)) / alpha)


def _q_s(z: float, bits: int) -> int:
    levels = (1 << bits) - 2
    t = (max(-1.0, min(1.0, z)) + 1.0) * 0.5 * levels
    return max(0, min(levels, round(t)))


def _dq_s(q: int, bits: int) -> float:
    levels = (1 << bits) - 2
    return 2.0 * min(q, levels) / levels - 1.0


def _q_u(z: float, bits: int) -> int:
    levels = (1 << bits) - 1
    return max(0, min(levels, round(max(0.0, min(1.0, z)) * levels)))


def _dq_u(q: int, bits: int) -> float:
    levels = (1 << bits) - 1
    return min(q, levels) / levels


def _gray_enc(q: int) -> int:
    return q ^ (q >> 1)


def _gray_dec(g: int) -> int:
    g ^= g >> 16
    g ^= g >> 8
    g ^= g >> 4
    g ^= g >> 2
    g ^= g >> 1
    return g


def _gray_prefix_mid(gp: int, avail: int, total: int, signed: bool) -> int:
    if avail == 0:
        return ((1 << total) - 2) // 2 if signed else 0
    bp = _gray_dec(gp)
    if avail >= total:
        q = bp
    else:
        rem = total - avail
        q = (bp << rem) | (1 << (rem - 1))
    max_q = (1 << total) - 2 if signed else (1 << total) - 1
    return min(q, max_q)


def pack_canonical(
    g: float,
    b: float,
    u: float,
    d: float,
    dv: float,
    psi: float,
    dt_log: float,
    ofi: float,
    sigma: float,
) -> int:
    s = max(sigma, 1e-12)
    gb = _gray_enc(_q_s(_asinh_c_s(b / s, ALPHA_PRICE, MAX_SIGMA_PRICE), BITS_B))
    gg = _gray_enc(_q_s(_asinh_c_s(g / s, ALPHA_PRICE, MAX_SIGMA_PRICE), BITS_G))
    gu = _gray_enc(_q_u(_asinh_c_u(u / s, ALPHA_PRICE, MAX_SIGMA_PRICE), BITS_U))
    gd = _gray_enc(_q_u(_asinh_c_u(d / s, ALPHA_PRICE, MAX_SIGMA_PRICE), BITS_D))
    gdv = _gray_enc(_q_s(_asinh_c_s(dv, ALPHA_VOL, MAX_VOL_RATIO), BITS_DV))
    gpsi = _gray_enc(_q_u(max(0.0, min(1.0, psi)), BITS_PSI))
    gdt = _gray_enc(_q_s(_asinh_c_s(dt_log, ALPHA_VOL, MAX_VOL_RATIO), BITS_DT))
    gofi = _gray_enc(_q_s(max(-1.0, min(1.0, ofi)), BITS_OFI))

    t0 = (
        (((gb >> 8) & 0xF) << 8)
        | (((gg >> 8) & 0x3) << 6)
        | (((gu >> 8) & 0x3) << 4)
        | (((gd >> 8) & 0x3) << 2)
        | ((gdv >> 6) & 0x3)
    )
    t1 = (
        (((gb >> 4) & 0xF) << 16)
        | (((gg >> 4) & 0xF) << 12)
        | (((gu >> 4) & 0xF) << 8)
        | (((gd >> 4) & 0xF) << 4)
        | (((gdv >> 4) & 0x3) << 2)
        | ((gpsi >> 4) & 0x3)
    )
    t2 = (
        ((gb & 0xF) << 28)
        | ((gg & 0xF) << 24)
        | ((gu & 0xF) << 20)
        | ((gd & 0xF) << 16)
        | ((gdv & 0xF) << 12)
        | ((gpsi & 0xF) << 8)
        | ((gdt & 0xF) << 4)
        | (gofi & 0xF)
    )
    return (t0 << 52) | (t1 << 32) | t2


def unpack_prefix(token: int, sigma: float, tier: Tier = Tier.T2) -> Tuple[float, ...]:
    s = max(sigma, 1e-12)
    t0 = (token >> 52) & 0x0FFF
    t1 = (token >> 32) & 0x000FFFFF
    t2 = token & 0xFFFFFFFF

    if tier == Tier.T0:
        qb = _gray_prefix_mid((t0 >> 8) & 0xF, 4, BITS_B, True)
        qg = _gray_prefix_mid((t0 >> 6) & 0x3, 2, BITS_G, True)
        qu = _gray_prefix_mid((t0 >> 4) & 0x3, 2, BITS_U, False)
        qd = _gray_prefix_mid((t0 >> 2) & 0x3, 2, BITS_D, False)
        qdv = _gray_prefix_mid(t0 & 0x3, 2, BITS_DV, True)
        qpsi = _gray_prefix_mid(0, 0, BITS_PSI, False)
        qdt = _gray_prefix_mid(0, 0, BITS_DT, True)
        qofi = _gray_prefix_mid(0, 0, BITS_OFI, True)
    elif tier == Tier.T1:
        qb = _gray_prefix_mid((((t0 >> 8) & 0xF) << 4) | ((t1 >> 16) & 0xF), 8, BITS_B, True)
        qg = _gray_prefix_mid((((t0 >> 6) & 0x3) << 4) | ((t1 >> 12) & 0xF), 6, BITS_G, True)
        qu = _gray_prefix_mid((((t0 >> 4) & 0x3) << 4) | ((t1 >> 8) & 0xF), 6, BITS_U, False)
        qd = _gray_prefix_mid((((t0 >> 2) & 0x3) << 4) | ((t1 >> 4) & 0xF), 6, BITS_D, False)
        qdv = _gray_prefix_mid(((t0 & 0x3) << 2) | ((t1 >> 2) & 0x3), 4, BITS_DV, True)
        qpsi = _gray_prefix_mid(t1 & 0x3, 2, BITS_PSI, False)
        qdt = _gray_prefix_mid(0, 0, BITS_DT, True)
        qofi = _gray_prefix_mid(0, 0, BITS_OFI, True)
    else:
        qb = _gray_prefix_mid((((t0 >> 8) & 0xF) << 8) | (((t1 >> 16) & 0xF) << 4) | ((t2 >> 28) & 0xF), BITS_B, BITS_B, True)
        qg = _gray_prefix_mid((((t0 >> 6) & 0x3) << 8) | (((t1 >> 12) & 0xF) << 4) | ((t2 >> 24) & 0xF), BITS_G, BITS_G, True)
        qu = _gray_prefix_mid((((t0 >> 4) & 0x3) << 8) | (((t1 >> 8) & 0xF) << 4) | ((t2 >> 20) & 0xF), BITS_U, BITS_U, False)
        qd = _gray_prefix_mid((((t0 >> 2) & 0x3) << 8) | (((t1 >> 4) & 0xF) << 4) | ((t2 >> 16) & 0xF), BITS_D, BITS_D, False)
        qdv = _gray_prefix_mid(((t0 & 0x3) << 6) | (((t1 >> 2) & 0x3) << 4) | ((t2 >> 12) & 0xF), BITS_DV, BITS_DV, True)
        qpsi = _gray_prefix_mid(((t1 & 0x3) << 4) | ((t2 >> 8) & 0xF), BITS_PSI, BITS_PSI, False)
        qdt = _gray_prefix_mid((t2 >> 4) & 0xF, BITS_DT, BITS_DT, True)
        qofi = _gray_prefix_mid(t2 & 0xF, BITS_OFI, BITS_OFI, True)

    b = s * _asinh_i_s(_dq_s(qb, BITS_B), ALPHA_PRICE, MAX_SIGMA_PRICE)
    g = s * _asinh_i_s(_dq_s(qg, BITS_G), ALPHA_PRICE, MAX_SIGMA_PRICE)
    u = s * _asinh_i_u(_dq_u(qu, BITS_U), ALPHA_PRICE, MAX_SIGMA_PRICE)
    d = s * _asinh_i_u(_dq_u(qd, BITS_D), ALPHA_PRICE, MAX_SIGMA_PRICE)
    dv = _asinh_i_s(_dq_s(qdv, BITS_DV), ALPHA_VOL, MAX_VOL_RATIO)
    psi = 0.5 if tier == Tier.T0 else _dq_u(qpsi, BITS_PSI)
    dt_log = _asinh_i_s(_dq_s(qdt, BITS_DT), ALPHA_VOL, MAX_VOL_RATIO)
    ofi = _dq_s(qofi, BITS_OFI)
    return (g, b, u, d, dv, psi, dt_log, ofi)


def _flatten_ohlcv(bars: Sequence[Sequence[float]]) -> List[float]:
    flat: List[float] = []
    for row in bars:
        o, h, l, c = float(row[0]), float(row[1]), float(row[2]), float(row[3])
        v = float(row[4]) if len(row) > 4 else 0.0
        a = float(row[5]) if len(row) > 5 else v * 0.5 * (o + c)
        flat.extend((o, h, l, c, v, a))
    return flat


def _unflatten_ohlcv(flat: Sequence[float], n: int) -> List[Tuple[float, ...]]:
    return [tuple(flat[i * 6 : (i + 1) * 6]) for i in range(n)]


def _sanitize_bar(row: Sequence[float]) -> Tuple[float, float, float, float, float, float]:
    eps = 1e-12
    o_raw, h_raw, l_raw, c_raw = float(row[0]), float(row[1]), float(row[2]), float(row[3])
    v_raw = float(row[4]) if len(row) > 4 else 0.0
    a_raw = float(row[5]) if len(row) > 5 else v_raw * 0.5 * (o_raw + c_raw)
    o = o_raw if (math.isfinite(o_raw) and o_raw > eps) else 1.0
    c = c_raw if (math.isfinite(c_raw) and c_raw > eps) else o
    b_lo, b_hi = min(o, c), max(o, c)
    h = max(h_raw, b_hi) if math.isfinite(h_raw) else b_hi
    l = min(l_raw, b_lo) if (math.isfinite(l_raw) and l_raw > eps) else b_lo
    v = v_raw if (math.isfinite(v_raw) and v_raw >= 0.0) else 0.0
    a = a_raw if (math.isfinite(a_raw) and a_raw >= 0.0) else v * 0.5 * (o + c)
    return o, h, l, c, v, a


def encode(
    bars: Sequence[Sequence[float]],
    anchor_sigma: float = SIGMA_INIT,
    dt_ref: float = 60.0,
    use_native: bool = True,
) -> Tuple[List[int], Tuple[float, float, float]]:
    """Encode OHLCV(A) rows into `(tokens, (anchor_close, anchor_sigma, anchor_volume))`."""
    n = len(bars)
    anchor_sigma = anchor_sigma if (math.isfinite(anchor_sigma) and anchor_sigma > 0.0) else SIGMA_INIT
    if n == 0:
        return [], (1.0, anchor_sigma, 1.0)

    if use_native and _LIB is not None:
        flat = _flatten_ohlcv(bars)
        c_in = (ctypes.c_double * (n * 6))(*flat)
        c_toks = (ctypes.c_uint64 * n)()
        c_anchor = (ctypes.c_double * 3)()
        rc = _LIB.tcs_encode_ohlcv(c_in, n, anchor_sigma, dt_ref, c_toks, c_anchor)
        if rc == n:
            return list(c_toks), (c_anchor[0], c_anchor[1], c_anchor[2])

    # Pure-Python bit-exact path
    o0, _, _, _, v0, _ = _sanitize_bar(bars[0])
    anchor_close = max(o0, 1e-30)
    anchor_vol = max(v0, 1.0)
    log_close = math.log(anchor_close)
    sigma = max(SIGMA_MIN, min(SIGMA_MAX, anchor_sigma))
    log_vol = max(-40.0, min(40.0, math.log(anchor_vol + VOLUME_EPS)))

    tokens: List[int] = []
    for row in bars:
        o, h, l, c, v, a = _sanitize_bar(row)
        b_hi, b_lo = max(o, c), min(o, c)
        pc = math.exp(log_close)
        vb = max(0.0, math.exp(log_vol) - VOLUME_EPS)
        g = math.log(o / pc)
        b = math.log(c / o)
        u = max(0.0, math.log(h / b_hi))
        d = max(0.0, math.log(b_lo / l))
        dv = math.log((v + VOLUME_EPS) / (vb + VOLUME_EPS))
        lr = math.log(h / l)
        psi = max(0.0, min(1.0, math.log((a / v) / l) / lr)) if (lr > 1e-12 and v > 0 and a > 0) else 0.5
        tok = pack_canonical(g, b, u, d, dv, psi, 0.0, 0.0, sigma)
        tokens.append(tok)

        gh, bh, uh, dh, dvh, _, _, _ = unpack_prefix(tok, sigma, Tier.T2)
        log_close += gh + bh
        rs = uh * (uh + abs(bh)) + dh * (dh + abs(bh))
        vbar = max(VAR_FLOOR, rs + gh * gh + 0.5 * bh * bh)
        sigma = max(SIGMA_MIN, min(SIGMA_MAX, math.sqrt(LAMBDA_SIGMA * sigma * sigma + (1.0 - LAMBDA_SIGMA) * vbar)))
        log_vol = max(-40.0, min(40.0, log_vol + (1.0 - LAMBDA_VOL) * dvh))

    return tokens, (anchor_close, anchor_sigma, anchor_vol)


def decode(
    tokens: Sequence[int],
    anchor: Tuple[float, float, float],
    dt_ref: float = 60.0,
    tier: Tier = Tier.T2,
    use_native: bool = True,
) -> List[Tuple[float, ...]]:
    """Decode `KToken64` integers back into arbitrage-free `(O, H, L, C, V, A)` tuples."""
    n = len(tokens)
    if n == 0:
        return []
    ac, asig, avol = anchor

    if use_native and _LIB is not None:
        c_toks = (ctypes.c_uint64 * n)(*tokens)
        c_out = (ctypes.c_double * (n * 6))()
        rc = _LIB.tcs_decode_ohlcv(c_toks, n, ac, asig, avol, dt_ref, int(tier), c_out)
        if rc == n:
            return _unflatten_ohlcv(c_out, n)

    log_close = math.log(max(ac, 1e-30))
    sigma = max(SIGMA_MIN, min(SIGMA_MAX, asig))
    log_vol = max(-40.0, min(40.0, math.log(max(avol, 0.0) + VOLUME_EPS)))
    out: List[Tuple[float, ...]] = []
    for tok in tokens:
        g, b, u, d, dv, psi, _, _ = unpack_prefix(tok, sigma, tier)
        lo_o = log_close + g
        lo_c = lo_o + b
        lo_hi = max(lo_o, lo_c) + max(0.0, u)
        lo_lo = min(lo_o, lo_c) - max(0.0, d)
        o, c = math.exp(lo_o), math.exp(lo_c)
        bhi, blo = max(o, c), min(o, c)
        h, l = max(bhi, math.exp(lo_hi)), min(blo, math.exp(lo_lo))
        n_lv = max(-40.0, min(40.0, log_vol + dv))
        vol = max(0.0, math.exp(n_lv) - VOLUME_EPS)
        lr = max(0.0, lo_hi - lo_lo)
        vwap = math.exp(lo_lo + max(0.0, min(1.0, psi)) * lr)
        out.append((o, h, l, c, vol, vol * vwap))

        if tier != Tier.T2:
            g, b, u, d, dv, _, _, _ = unpack_prefix(tok, sigma, Tier.T2)
        log_close += g + b
        rs = u * (u + abs(b)) + d * (d + abs(b))
        vbar = max(VAR_FLOOR, rs + g * g + 0.5 * b * b)
        sigma = max(SIGMA_MIN, min(SIGMA_MAX, math.sqrt(LAMBDA_SIGMA * sigma * sigma + (1.0 - LAMBDA_SIGMA) * vbar)))
        log_vol = max(-40.0, min(40.0, log_vol + (1.0 - LAMBDA_VOL) * dv))
    return out


def extract_tiers(tokens: Sequence[int]) -> Tuple[List[int], List[int], List[int]]:
    t0 = [(t >> 52) & 0x0FFF for t in tokens]
    t1 = [(t >> 32) & 0x000FFFFF for t in tokens]
    t2 = [t & 0xFFFFFFFF for t in tokens]
    return t0, t1, t2


def convert_chart(bars: Sequence[Sequence[float]], chart_type: ChartType, param: float = 0.0) -> List[Tuple[float, ...]]:
    if _LIB is None:
        raise RuntimeError("convert_chart requires native libtokcandle_ffi")
    n = len(bars)
    cap = max(n * 4, 64)
    c_in = (ctypes.c_double * (n * 6))(*_flatten_ohlcv(bars))
    c_out = (ctypes.c_double * (cap * 6))()
    total = _LIB.tcs_convert_chart(c_in, n, int(chart_type), param, c_out, cap)
    if total < 0:
        raise RuntimeError("tcs_convert_chart failed")
    return _unflatten_ohlcv(c_out, min(total, cap))


def backtest_sweep(
    bars: Sequence[Sequence[float]],
    num_strats: int = 256,
    cost_bps: float = 2.0,
    bars_per_year: float = 252.0,
) -> List[Dict[str, float]]:
    if _LIB is None:
        raise RuntimeError("backtest_sweep requires native libtokcandle_ffi")
    n = len(bars)
    c_in = (ctypes.c_double * (n * 6))(*_flatten_ohlcv(bars))
    c_out = (ctypes.c_double * (num_strats * 9))()
    rc = _LIB.tcs_backtest_sweep(c_in, n, num_strats, cost_bps, bars_per_year, c_out)
    if rc < 0:
        raise RuntimeError("tcs_backtest_sweep failed")
    keys = ["total_return", "cagr", "sharpe", "sortino", "calmar", "max_drawdown", "win_rate", "turnover", "final_equity"]
    return [dict(zip(keys, c_out[i * 9 : (i + 1) * 9])) for i in range(rc)]


def forecast_mc(
    bars: Sequence[Sequence[float]],
    horizon: int = 24,
    num_paths: int = 256,
    dt_ref: float = 60.0,
    seed: int = 42,
) -> Dict[str, List[float]]:
    if _LIB is None:
        raise RuntimeError("forecast_mc requires native libtokcandle_ffi")
    n = len(bars)
    c_in = (ctypes.c_double * (n * 6))(*_flatten_ohlcv(bars))
    c_out = (ctypes.c_double * (horizon * 7))()
    rc = _LIB.tcs_forecast_mc(c_in, n, horizon, num_paths, dt_ref, seed, c_out)
    if rc < 0:
        raise RuntimeError("tcs_forecast_mc failed")
    names = ["median", "p10", "p25", "p75", "p90", "pred_volatility", "prob_up"]
    return {name: list(c_out[i * horizon : (i + 1) * horizon]) for i, name in enumerate(names)}


def evaluate_fidelity(
    ref_bars: Sequence[Sequence[float]],
    rec_bars: Sequence[Sequence[float]],
) -> Dict[str, float]:
    if _LIB is None:
        raise RuntimeError("evaluate_fidelity requires native libtokcandle_ffi")
    n = min(len(ref_bars), len(rec_bars))
    c_ref = (ctypes.c_double * (n * 6))(*_flatten_ohlcv(ref_bars[:n]))
    c_rec = (ctypes.c_double * (n * 6))(*_flatten_ohlcv(rec_bars[:n]))
    c_rep = (ctypes.c_double * 8)()
    _LIB.tcs_evaluate_fidelity(c_ref, c_rec, n, c_rep)
    keys = [
        "rmse_bps",
        "mae_bps",
        "mse_bps2",
        "p999_err_bps",
        "max_err_bps",
        "gk_vol_err_pct",
        "rs_vol_err_pct",
        "arbitrage_violation_rate",
    ]
    return dict(zip(keys, c_rep))


class TokenizedCandlePredictor:
    """Ergonomic Kronos-style zero-weight predictor interface backed by TCS-1."""

    def __init__(self, dt_ref: float = 60.0) -> None:
        self.dt_ref = dt_ref

    def predict(
        self,
        bars: Sequence[Sequence[float]],
        pred_len: int = 24,
        sample_count: int = 256,
        seed: int = 42,
    ) -> Dict[str, List[float]]:
        return forecast_mc(bars, horizon=pred_len, num_paths=sample_count, dt_ref=self.dt_ref, seed=seed)


class StreamingEncoder:
    """O(1)-memory streaming encoder bit-identical to batch `encode()`."""

    def __init__(self, anchor_sigma: float = SIGMA_INIT, dt_ref: float = 60.0) -> None:
        self.anchor_sigma = anchor_sigma if (math.isfinite(anchor_sigma) and anchor_sigma > 0.0) else SIGMA_INIT
        self.dt_ref = dt_ref
        self._init = False
        self.anchor_close = 1.0
        self.anchor_vol = 1.0
        self.log_close = 0.0
        self.sigma = max(SIGMA_MIN, min(SIGMA_MAX, self.anchor_sigma))
        self.log_vol = 0.0

    def push(self, bar: Sequence[float]) -> int:
        o, h, l, c, v, a = _sanitize_bar(bar)
        if not self._init:
            self.anchor_close = max(o, 1e-30)
            self.anchor_vol = max(v, 1.0)
            self.log_close = math.log(self.anchor_close)
            self.log_vol = max(-40.0, min(40.0, math.log(self.anchor_vol + VOLUME_EPS)))
            self._init = True
        b_hi, b_lo = max(o, c), min(o, c)
        pc = math.exp(self.log_close)
        vb = max(0.0, math.exp(self.log_vol) - VOLUME_EPS)
        g = math.log(o / pc)
        b = math.log(c / o)
        u = max(0.0, math.log(h / b_hi))
        d = max(0.0, math.log(b_lo / l))
        dv = math.log((v + VOLUME_EPS) / (vb + VOLUME_EPS))
        lr = math.log(h / l)
        psi = max(0.0, min(1.0, math.log((a / v) / l) / lr)) if (lr > 1e-12 and v > 0 and a > 0) else 0.5
        tok = pack_canonical(g, b, u, d, dv, psi, 0.0, 0.0, self.sigma)
        gh, bh, uh, dh, dvh, _, _, _ = unpack_prefix(tok, self.sigma, Tier.T2)
        self.log_close += gh + bh
        rs = uh * (uh + abs(bh)) + dh * (dh + abs(bh))
        vbar = max(VAR_FLOOR, rs + gh * gh + 0.5 * bh * bh)
        self.sigma = max(SIGMA_MIN, min(SIGMA_MAX, math.sqrt(LAMBDA_SIGMA * self.sigma * self.sigma + (1.0 - LAMBDA_SIGMA) * vbar)))
        self.log_vol = max(-40.0, min(40.0, self.log_vol + (1.0 - LAMBDA_VOL) * dvh))
        return tok

    def anchor(self) -> Tuple[float, float, float]:
        return (self.anchor_close, self.anchor_sigma, self.anchor_vol)


def aggregate_monoid(bars: Sequence[Sequence[float]], factor: int = 5) -> List[Tuple[float, ...]]:
    """Aggregate candles into higher timeframe via the exact canonical monoid homomorphism."""
    if _LIB is None:
        raise RuntimeError("aggregate_monoid requires native libtokcandle_ffi")
    n = len(bars)
    cap = (n + factor - 1) // max(1, factor)
    c_in = (ctypes.c_double * (n * 6))(*_flatten_ohlcv(bars))
    c_out = (ctypes.c_double * (cap * 6))()
    produced = _LIB.tcs_aggregate_monoid(c_in, n, factor, c_out, cap)
    if produced < 0:
        raise RuntimeError("tcs_aggregate_monoid failed")
    return _unflatten_ohlcv(c_out, min(produced, cap))


def competitor_roundtrip(bars: Sequence[Sequence[float]], kind: CompetitorKind = CompetitorKind.KRONOS_BSQ, window: int = 64) -> List[Tuple[float, ...]]:
    if _LIB is None:
        raise RuntimeError("competitor_roundtrip requires native libtokcandle_ffi")
    n = len(bars)
    c_in = (ctypes.c_double * (n * 6))(*_flatten_ohlcv(bars))
    c_out = (ctypes.c_double * (n * 6))()
    rc = _LIB.tcs_competitor_roundtrip(c_in, n, int(kind), window, c_out)
    if rc < 0:
        raise RuntimeError("tcs_competitor_roundtrip failed")
    return _unflatten_ohlcv(c_out, n)


def export_chart_data(bars: Sequence[Sequence[float]], fmt: str = "lightweight-charts", start_ts: int = 1700000000, step_secs: int = 60):
    """Export bars to Lightweight Charts, ECharts, Plotly, uPlot, or Highcharts schema."""
    key = fmt.lower().replace("-", "").replace("_", "")
    if key in ("lightweight", "lightweightcharts", "tradingview", "tv"):
        return [
            {"time": start_ts + i * step_secs, "open": r[0], "high": r[1], "low": r[2], "close": r[3], "volume": r[4] if len(r) > 4 else 0.0}
            for i, r in enumerate(bars)
        ]
    if key in ("echarts", "apacheecharts"):
        # ECharts candlestick format: [time, open, close, low, high, volume]
        return [
            [start_ts + i * step_secs, r[0], r[3], r[2], r[1], r[4] if len(r) > 4 else 0.0]
            for i, r in enumerate(bars)
        ]
    if key in ("plotly", "plotlyjs"):
        return {
            "type": "candlestick",
            "x": [start_ts + i * step_secs for i in range(len(bars))],
            "open": [r[0] for r in bars],
            "high": [r[1] for r in bars],
            "low": [r[2] for r in bars],
            "close": [r[3] for r in bars],
            "volume": [r[4] if len(r) > 4 else 0.0 for r in bars],
        }
    if key == "uplot":
        return [
            [start_ts + i * step_secs for i in range(len(bars))],
            [r[0] for r in bars],
            [r[1] for r in bars],
            [r[2] for r in bars],
            [r[3] for r in bars],
            [r[4] if len(r) > 4 else 0.0 for r in bars],
        ]
    if key in ("highcharts", "highstock"):
        return [
            [(start_ts + i * step_secs) * 1000, r[0], r[1], r[2], r[3], r[4] if len(r) > 4 else 0.0]
            for i, r in enumerate(bars)
        ]
    raise ValueError(f"Unsupported chart format: {fmt}")


def forecast_mc_v2(
    bars: Sequence[Sequence[float]],
    horizon: int = 24,
    num_paths: int = 256,
    dt_ref: float = 60.0,
    seed: int = 42,
) -> Dict[str, object]:
    """HAR-RV + CTW forecast returning P05..P95 fan, VaR95, CVaR95, and HAR R^2."""
    if _LIB is None:
        raise RuntimeError("forecast_mc_v2 requires native libtokcandle_ffi")
    n = len(bars)
    c_in = (ctypes.c_double * (n * 6))(*_flatten_ohlcv(bars))
    c_out = (ctypes.c_double * (horizon * 9 + 3))()
    rc = _LIB.tcs_forecast_mc_v2(c_in, n, horizon, num_paths, dt_ref, seed, c_out)
    if rc < 0:
        raise RuntimeError("tcs_forecast_mc_v2 failed")
    names = ["median", "p05", "p10", "p25", "p75", "p90", "p95", "pred_volatility", "prob_up"]
    out: Dict[str, object] = {name: list(c_out[i * horizon : (i + 1) * horizon]) for i, name in enumerate(names)}
    out["var95_pct"] = float(c_out[9 * horizon])
    out["cvar95_pct"] = float(c_out[9 * horizon + 1])
    out["har_r2"] = float(c_out[9 * horizon + 2])
    return out
