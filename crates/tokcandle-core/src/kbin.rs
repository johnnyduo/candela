//! Compact `.kbin` binary wire format for TCS-1 tokenized streams.
//!
//! Layout (all multi-byte integers little-endian):
//! - Magic: `b"TCS1"` (4 bytes)
//! - Version: `u8` (1)
//! - ChartType: `u8` (0..=11)
//! - Flags: `u16` (bit 0 = has_lossless_sidecar, bit 1 = has_checkpoints)
//! - `count`: `u32`
//! - `checkpoint_interval`: `u32`
//! - `anchor_close`: `f64`
//! - `anchor_sigma`: `f64`
//! - `anchor_volume`: `f64`
//! - `dt_ref`: `f64`
//! - `num_checkpoints`: `u32`
//! - `reserved`: `u32`
//! Total header: 56 bytes fixed.
//! Followed by:
//! - `num_checkpoints` × `(bar_index: u32, pad: u32, log_close: f64, sigma: f64, log_vol: f64)` (32 bytes each)
//! - `count` × `KToken64` (8 bytes each)
//! - Optional `count` × `LosslessResidual` (64 bytes each if flag bit 0 is set)

use crate::canonical::{from_canonical_log, Candle};
use crate::charts::ChartType;
use crate::lattice::{
    decode_stream, encode_stream, AnchorCheckpoint, EncodedStream, KToken64, LosslessResidual, Tier,
};
use crate::volatility::CausalState;

pub const KBIN_MAGIC: &[u8; 4] = b"TCS1";
pub const KBIN_VERSION: u8 = 1;
pub const FLAG_LOSSLESS: u16 = 1 << 0;
pub const FLAG_CHECKPOINTS: u16 = 1 << 1;
pub const KBIN_HEADER_LEN: usize = 56;

/// Encode a `Candle` slice directly into a `.kbin` byte buffer.
pub fn encode_kbin(
    candles: &[Candle],
    chart_type: ChartType,
    anchor_sigma: f64,
    dt_ref: f64,
    checkpoint_interval: u32,
    with_lossless: bool,
) -> Vec<u8> {
    let stream = encode_stream(candles, anchor_sigma, dt_ref, checkpoint_interval, with_lossless);
    serialize_kbin(&stream, chart_type)
}

/// Serialize an already-encoded stream into `.kbin` bytes.
pub fn serialize_kbin(stream: &EncodedStream, chart_type: ChartType) -> Vec<u8> {
    let mut flags = 0u16;
    if stream.residuals.is_some() {
        flags |= FLAG_LOSSLESS;
    }
    if !stream.checkpoints.is_empty() {
        flags |= FLAG_CHECKPOINTS;
    }

    let n = stream.tokens.len();
    let ncp = stream.checkpoints.len();
    let n_u32 = u32::try_from(n).expect("token stream exceeds u32::MAX");
    let ncp_u32 = u32::try_from(ncp).expect("checkpoint count exceeds u32::MAX");
    let res_bytes = if stream.residuals.is_some() { n * 64 } else { 0 };
    let mut buf = Vec::with_capacity(KBIN_HEADER_LEN + ncp * 32 + n * 8 + res_bytes);

    buf.extend_from_slice(KBIN_MAGIC);
    buf.push(KBIN_VERSION);
    buf.push(chart_type as u8);
    buf.extend_from_slice(&flags.to_le_bytes());
    buf.extend_from_slice(&n_u32.to_le_bytes());
    buf.extend_from_slice(&stream.checkpoint_interval.to_le_bytes());
    buf.extend_from_slice(&stream.anchor_close.to_le_bytes());
    buf.extend_from_slice(&stream.anchor_sigma.to_le_bytes());
    buf.extend_from_slice(&stream.anchor_volume.to_le_bytes());
    buf.extend_from_slice(&stream.dt_ref.to_le_bytes());
    buf.extend_from_slice(&ncp_u32.to_le_bytes());
    buf.extend_from_slice(&0u32.to_le_bytes());

    for cp in &stream.checkpoints {
        buf.extend_from_slice(&cp.bar_index.to_le_bytes());
        buf.extend_from_slice(&0u32.to_le_bytes());
        buf.extend_from_slice(&cp.log_close.to_le_bytes());
        buf.extend_from_slice(&cp.sigma.to_le_bytes());
        buf.extend_from_slice(&cp.log_vol.to_le_bytes());
    }

    for tok in &stream.tokens {
        buf.extend_from_slice(&tok.0.to_le_bytes());
    }

    if let Some(ref res_vec) = stream.residuals {
        for r in res_vec {
            buf.extend_from_slice(&r.open_xor.to_le_bytes());
            buf.extend_from_slice(&r.high_xor.to_le_bytes());
            buf.extend_from_slice(&r.low_xor.to_le_bytes());
            buf.extend_from_slice(&r.close_xor.to_le_bytes());
            buf.extend_from_slice(&r.volume_xor.to_le_bytes());
            buf.extend_from_slice(&r.amount_xor.to_le_bytes());
            buf.extend_from_slice(&r.duration_xor.to_le_bytes());
            buf.extend_from_slice(&r.ofi_xor.to_le_bytes());
        }
    }
    buf
}

/// Deserialize `.kbin` bytes back into `(ChartType, EncodedStream)`.
pub fn deserialize_kbin(bytes: &[u8]) -> Result<(ChartType, EncodedStream), &'static str> {
    if bytes.len() < KBIN_HEADER_LEN {
        return Err("kbin buffer shorter than header");
    }
    if &bytes[0..4] != KBIN_MAGIC {
        return Err("invalid kbin magic (expected TCS1)");
    }
    if bytes[4] != KBIN_VERSION {
        return Err("unsupported kbin version");
    }
    if bytes[5] > 11 {
        return Err("invalid kbin chart type");
    }
    let chart_type = ChartType::from_u8(bytes[5]);
    let flags = u16::from_le_bytes([bytes[6], bytes[7]]);
    let count = u32::from_le_bytes([bytes[8], bytes[9], bytes[10], bytes[11]]) as usize;
    let checkpoint_interval = u32::from_le_bytes([bytes[12], bytes[13], bytes[14], bytes[15]]);
    let anchor_close = read_f64(bytes, 16);
    let anchor_sigma = read_f64(bytes, 24);
    let anchor_volume = read_f64(bytes, 32);
    let dt_ref = read_f64(bytes, 40);
    let ncp = u32::from_le_bytes([bytes[48], bytes[49], bytes[50], bytes[51]]) as usize;

    if !(anchor_close.is_finite()
        && anchor_close > 0.0
        && anchor_sigma.is_finite()
        && anchor_sigma > 0.0
        && anchor_volume.is_finite()
        && anchor_volume >= 0.0
        && dt_ref.is_finite()
        && dt_ref >= 0.0)
    {
        return Err("invalid kbin anchor metadata");
    }

    let mut off = KBIN_HEADER_LEN;
    let cp_bytes = ncp.checked_mul(32).ok_or("checkpoint table size overflow")?;
    let cp_end = off.checked_add(cp_bytes).ok_or("checkpoint table offset overflow")?;
    if bytes.len() < cp_end {
        return Err("truncated checkpoint table");
    }
    let mut checkpoints = Vec::with_capacity(ncp);
    for _ in 0..ncp {
        let bar_index = u32::from_le_bytes([bytes[off], bytes[off + 1], bytes[off + 2], bytes[off + 3]]);
        let log_close = read_f64(bytes, off + 8);
        let sigma = read_f64(bytes, off + 16);
        let log_vol = read_f64(bytes, off + 24);
        if !(log_close.is_finite() && sigma.is_finite() && sigma > 0.0 && log_vol.is_finite()) {
            return Err("invalid kbin checkpoint metadata");
        }
        checkpoints.push(AnchorCheckpoint {
            bar_index,
            log_close,
            sigma,
            log_vol,
        });
        off += 32;
    }

    let tok_bytes = count.checked_mul(8).ok_or("token payload size overflow")?;
    let tok_end = off.checked_add(tok_bytes).ok_or("token payload offset overflow")?;
    if bytes.len() < tok_end {
        return Err("truncated token payload");
    }
    let mut tokens = Vec::with_capacity(count);
    for _ in 0..count {
        tokens.push(KToken64(read_u64(bytes, off)));
        off += 8;
    }

    let residuals = if flags & FLAG_LOSSLESS != 0 {
        let res_bytes = count.checked_mul(64).ok_or("lossless payload size overflow")?;
        let res_end = off.checked_add(res_bytes).ok_or("lossless payload offset overflow")?;
        if bytes.len() < res_end {
            return Err("truncated lossless residual payload");
        }
        let mut res = Vec::with_capacity(count);
        for _ in 0..count {
            res.push(LosslessResidual {
                open_xor: read_u64(bytes, off),
                high_xor: read_u64(bytes, off + 8),
                low_xor: read_u64(bytes, off + 16),
                close_xor: read_u64(bytes, off + 24),
                volume_xor: read_u64(bytes, off + 32),
                amount_xor: read_u64(bytes, off + 40),
                duration_xor: read_u64(bytes, off + 48),
                ofi_xor: read_u64(bytes, off + 56),
            });
            off += 64;
        }
        Some(res)
    } else {
        None
    };

    Ok((
        chart_type,
        EncodedStream {
            anchor_close,
            anchor_sigma,
            anchor_volume,
            dt_ref,
            checkpoint_interval,
            checkpoints,
            tokens,
            residuals,
        },
    ))
}

/// Decode a `.kbin` buffer directly into candles at the requested `Tier`.
/// If `apply_lossless` is true and the sidecar is present, restores exact IEEE-754 `f64` bits.
pub fn decode_kbin(bytes: &[u8], tier: Tier, apply_lossless: bool) -> Result<(ChartType, Vec<Candle>), &'static str> {
    let (chart_type, stream) = deserialize_kbin(bytes)?;
    if apply_lossless && stream.residuals.is_some() {
        let residuals = stream.residuals.as_ref().unwrap();
        let mut state = CausalState::new(stream.anchor_close, stream.anchor_sigma, stream.anchor_volume);
        let mut out = Vec::with_capacity(stream.tokens.len());
        let mut cp_idx = 0usize;
        for (i, (tok, res)) in stream.tokens.iter().zip(residuals.iter()).enumerate() {
            if cp_idx < stream.checkpoints.len() && stream.checkpoints[cp_idx].bar_index as usize == i {
                let cp = stream.checkpoints[cp_idx];
                state.reset_anchor(cp.log_close, cp.sigma, cp.log_vol);
                cp_idx += 1;
            }
            let cb_hat = tok.unpack_prefix(state.sigma, Tier::T2);
            let (recon, _, _) = from_canonical_log(&cb_hat, state.log_close, state.log_vol, stream.dt_ref);
            out.push(res.apply(&recon));
            state.update(&cb_hat);
        }
        return Ok((chart_type, out));
    }

    let candles = decode_stream(
        &stream.tokens,
        stream.anchor_close,
        stream.anchor_sigma,
        stream.anchor_volume,
        stream.dt_ref,
        tier,
        &stream.checkpoints,
    );
    Ok((chart_type, candles))
}

#[inline]
fn read_u64(b: &[u8], off: usize) -> u64 {
    u64::from_le_bytes([
        b[off], b[off + 1], b[off + 2], b[off + 3],
        b[off + 4], b[off + 5], b[off + 6], b[off + 7],
    ])
}

#[inline]
fn read_f64(b: &[u8], off: usize) -> f64 {
    f64::from_bits(read_u64(b, off))
}
