//! Heavy-tail `asinh` companding, exact zero-preserving quantization,
//! binary-reflected Gray coding, and exact MSB->LSB prefix midpoint decoding.

/// Companding parameters for signed price channels (`b`, `g`) and unsigned wicks (`u`, `d`).
pub const ALPHA_PRICE: f64 = 1.5;
pub const MAX_SIGMA_PRICE: f64 = 60.0;

/// Companding parameters for volume innovation (`dv`) and log duration (`dt_log`).
pub const ALPHA_VOL: f64 = 0.75;
pub const MAX_VOL_RATIO: f64 = 12.0;

/// Forward signed `asinh` compander mapping `x in [-M, M]` -> `[-1, 1]`.
#[inline]
pub fn asinh_compand_signed(y: f64, alpha: f64, max_abs: f64) -> f64 {
    let denom = (alpha * max_abs).asinh();
    ((alpha * y).asinh() / denom).clamp(-1.0, 1.0)
}

/// Inverse signed `asinh` compander mapping `z in [-1, 1]` -> `[-M, M]`.
#[inline]
pub fn asinh_inv_signed(z: f64, alpha: f64, max_abs: f64) -> f64 {
    let denom = (alpha * max_abs).asinh();
    (z.clamp(-1.0, 1.0) * denom).sinh() / alpha
}

/// Forward unsigned `asinh` compander mapping `y >= 0` -> `[0, 1]`.
#[inline]
pub fn asinh_compand_unsigned(y: f64, alpha: f64, max_val: f64) -> f64 {
    let denom = (alpha * max_val).asinh();
    ((alpha * y.max(0.0)).asinh() / denom).clamp(0.0, 1.0)
}

/// Inverse unsigned `asinh` compander mapping `z in [0, 1]` -> `[0, M]`.
#[inline]
pub fn asinh_inv_unsigned(z: f64, alpha: f64, max_val: f64) -> f64 {
    let denom = (alpha * max_val).asinh();
    ((z.clamp(0.0, 1.0) * denom).sinh() / alpha).max(0.0)
}

/// Exact zero-preserving quantization for a signed channel `z in [-1, 1]` with `bits` width.
/// Uses `L = 2^bits - 2` (even) so `q = L / 2` maps to **exact** `z = 0.0`.
#[inline]
pub fn quantize_signed(z: f64, bits: u32) -> u32 {
    if bits < 2 || bits >= 32 {
        return 0;
    }
    let levels = (1u32 << bits) - 2;
    if !z.is_finite() {
        return levels / 2;
    }
    let t = (z.clamp(-1.0, 1.0) + 1.0) * 0.5 * (levels as f64);
    (t.round() as i64).clamp(0, levels as i64) as u32
}

/// Dequantize a signed integer `q in [0, 2^bits - 2]` back to `[-1, 1]`.
#[inline]
pub fn dequantize_signed(q: u32, bits: u32) -> f64 {
    if bits < 2 || bits >= 32 {
        return 0.0;
    }
    let levels = (1u32 << bits) - 2;
    let qc = q.min(levels);
    2.0 * (qc as f64) / (levels as f64) - 1.0
}

/// Exact zero-preserving quantization for an unsigned channel `z in [0, 1]` with `bits` width.
/// Uses `L = 2^bits - 1` so `q = 0` maps to **exact** `z = 0.0`.
#[inline]
pub fn quantize_unsigned(z: f64, bits: u32) -> u32 {
    if bits == 0 || bits >= 32 {
        return 0;
    }
    if !z.is_finite() {
        return 0;
    }
    let levels = (1u32 << bits) - 1;
    let t = z.clamp(0.0, 1.0) * (levels as f64);
    (t.round() as i64).clamp(0, levels as i64) as u32
}

/// Dequantize an unsigned integer `q in [0, 2^bits - 1]` back to `[0, 1]`.
#[inline]
pub fn dequantize_unsigned(q: u32, bits: u32) -> f64 {
    if bits == 0 || bits >= 32 {
        return 0.0;
    }
    let levels = (1u32 << bits) - 1;
    let qc = q.min(levels);
    (qc as f64) / (levels as f64)
}

/// Binary-reflected Gray encode: `G(q) = q ^ (q >> 1)`.
#[inline]
pub const fn gray_encode(q: u32) -> u32 {
    q ^ (q >> 1)
}

/// Inverse binary-reflected Gray decode (exact MSB->LSB cascade).
#[inline]
pub const fn gray_decode(mut g: u32) -> u32 {
    g ^= g >> 16;
    g ^= g >> 8;
    g ^= g >> 4;
    g ^= g >> 2;
    g ^= g >> 1;
    g
}

/// Decode a Gray-coded value given only its top `available_bits` MSBs out of `total_bits`.
///
/// **Key Property:** Because `b_{n-1} = g_{n-1}` and `b_i = b_{i+1} ^ g_i` flows
/// strictly from MSB to LSB, decoding the top `k` Gray bits recovers the **exact**
/// top `k` binary bits of `q`. Setting the remaining `total_bits - k` binary bits
/// to the cell midpoint `2^{total_bits - k - 1}` yields an exact midpoint estimator
/// with strictly shrinking quantization interval as `k` increases.
#[inline]
pub fn gray_prefix_midpoint(gray_prefix: u32, available_bits: u32, total_bits: u32, signed: bool) -> u32 {
    if available_bits == 0 {
        return if signed { ((1u32 << total_bits) - 2) / 2 } else { 0 };
    }
    let bin_prefix = gray_decode(gray_prefix);
    let q = if available_bits >= total_bits {
        bin_prefix
    } else {
        let rem = total_bits - available_bits;
        (bin_prefix << rem) | (1u32 << (rem - 1))
    };
    let max_q = if signed {
        (1u32 << total_bits) - 2
    } else {
        (1u32 << total_bits) - 1
    };
    q.min(max_q)
}
