//! Exact 64-bit Hierarchical Prefix Token (`KToken64`) and lossless residual sidecar.
//!
//! Bit-plane layout (MSB bit 63 -> LSB bit 0):
//! - `T0` (bits 63..52, 12 bits, vocab 4,096 — coarse archetype):
//!   `b[11:8]`(4) | `g[9:8]`(2) | `u[9:8]`(2) | `d[9:8]`(2) | `dv[7:6]`(2)
//! - `T1` (bits 51..32, 20 bits — medium precision, cumulative 32 bits):
//!   `b[7:4]`(4)  | `g[7:4]`(4) | `u[7:4]`(4) | `d[7:4]`(4) | `dv[5:4]`(2) | `psi[5:4]`(2)
//! - `T2` (bits 31..0, 32 bits — fine microstructure, cumulative 64 bits):
//!   `b[3:0]`(4)  | `g[3:0]`(4) | `u[3:0]`(4) | `d[3:0]`(4) | `dv[3:0]`(4) | `psi[3:0]`(4) | `dt[3:0]`(4) | `ofi[3:0]`(4)

use crate::canonical::{from_canonical_log, to_canonical, Candle, CanonicalBar};
use crate::compand::{
    asinh_compand_signed, asinh_compand_unsigned, asinh_inv_signed, asinh_inv_unsigned,
    dequantize_signed, dequantize_unsigned, gray_encode, gray_prefix_midpoint, quantize_signed,
    quantize_unsigned, ALPHA_PRICE, ALPHA_VOL, MAX_SIGMA_PRICE, MAX_VOL_RATIO,
};
use crate::volatility::CausalState;

pub const BITS_B: u32 = 12;
pub const BITS_G: u32 = 10;
pub const BITS_U: u32 = 10;
pub const BITS_D: u32 = 10;
pub const BITS_DV: u32 = 8;
pub const BITS_PSI: u32 = 6;
pub const BITS_DT: u32 = 4;
pub const BITS_OFI: u32 = 4;

/// Resolution tier of a prefix decode of `KToken64`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[repr(u8)]
pub enum Tier {
    /// Coarse 12-bit archetype token (4,096 vocabulary).
    T0 = 0,
    /// Medium 32-bit refined token (T0 + T1).
    T1 = 1,
    /// Full 64-bit precision token (T0 + T1 + T2).
    T2 = 2,
}

impl Tier {
    #[inline]
    pub fn from_u8(v: u8) -> Self {
        match v {
            0 => Self::T0,
            1 => Self::T1,
            _ => Self::T2,
        }
    }

    #[inline]
    pub fn total_bits(self) -> u32 {
        match self {
            Self::T0 => 12,
            Self::T1 => 32,
            Self::T2 => 64,
        }
    }
}

/// 64-bit canonical hierarchical prefix token.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[repr(transparent)]
pub struct KToken64(pub u64);

impl KToken64 {
    /// Extract coarse 12-bit `T0` subtoken (bits 63..52).
    #[inline]
    pub const fn t0(self) -> u16 {
        ((self.0 >> 52) & 0x0FFF) as u16
    }

    /// Extract medium 20-bit `T1` subtoken (bits 51..32).
    #[inline]
    pub const fn t1(self) -> u32 {
        ((self.0 >> 32) & 0x000F_FFFF) as u32
    }

    /// Extract fine 32-bit `T2` subtoken (bits 31..0).
    #[inline]
    pub const fn t2(self) -> u32 {
        (self.0 & 0xFFFF_FFFF) as u32
    }

    /// Extract cumulative 32-bit prefix `T0 | T1` (bits 63..32).
    #[inline]
    pub const fn prefix32(self) -> u32 {
        (self.0 >> 32) as u32
    }

    /// Reconstruct a token from its three tier words.
    #[inline]
    pub const fn from_tiers(t0: u16, t1: u32, t2: u32) -> Self {
        let v = (((t0 & 0x0FFF) as u64) << 52)
            | (((t1 & 0x000F_FFFF) as u64) << 32)
            | (t2 as u64);
        Self(v)
    }

    /// Pack canonical coordinates (quantized using causal `sigma`) into `KToken64`.
    #[inline]
    pub fn pack_canonical(cb: &CanonicalBar, sigma: f64) -> Self {
        let s = sigma.max(1e-12);
        let zb = asinh_compand_signed(cb.b / s, ALPHA_PRICE, MAX_SIGMA_PRICE);
        let zg = asinh_compand_signed(cb.g / s, ALPHA_PRICE, MAX_SIGMA_PRICE);
        let zu = asinh_compand_unsigned(cb.u / s, ALPHA_PRICE, MAX_SIGMA_PRICE);
        let zd = asinh_compand_unsigned(cb.d / s, ALPHA_PRICE, MAX_SIGMA_PRICE);
        let zdv = asinh_compand_signed(cb.dv, ALPHA_VOL, MAX_VOL_RATIO);
        let zpsi = cb.psi.clamp(0.0, 1.0);
        let zdt = asinh_compand_signed(cb.dt_log, ALPHA_VOL, MAX_VOL_RATIO);
        let zofi = cb.ofi.clamp(-1.0, 1.0);

        let gb = gray_encode(quantize_signed(zb, BITS_B)) as u64;
        let gg = gray_encode(quantize_signed(zg, BITS_G)) as u64;
        let gu = gray_encode(quantize_unsigned(zu, BITS_U)) as u64;
        let gd = gray_encode(quantize_unsigned(zd, BITS_D)) as u64;
        let gdv = gray_encode(quantize_signed(zdv, BITS_DV)) as u64;
        let gpsi = gray_encode(quantize_unsigned(zpsi, BITS_PSI)) as u64;
        let gdt = gray_encode(quantize_signed(zdt, BITS_DT)) as u64;
        let gofi = gray_encode(quantize_signed(zofi, BITS_OFI)) as u64;

        // T0: bits 63..52 (12 bits)
        let t0 = (((gb >> 8) & 0xF) << 8)
            | (((gg >> 8) & 0x3) << 6)
            | (((gu >> 8) & 0x3) << 4)
            | (((gd >> 8) & 0x3) << 2)
            | ((gdv >> 6) & 0x3);

        // T1: bits 51..32 (20 bits)
        let t1 = (((gb >> 4) & 0xF) << 16)
            | (((gg >> 4) & 0xF) << 12)
            | (((gu >> 4) & 0xF) << 8)
            | (((gd >> 4) & 0xF) << 4)
            | (((gdv >> 4) & 0x3) << 2)
            | ((gpsi >> 4) & 0x3);

        // T2: bits 31..0 (32 bits)
        let t2 = ((gb & 0xF) << 28)
            | ((gg & 0xF) << 24)
            | ((gu & 0xF) << 20)
            | ((gd & 0xF) << 16)
            | ((gdv & 0xF) << 12)
            | ((gpsi & 0xF) << 8)
            | ((gdt & 0xF) << 4)
            | (gofi & 0xF);

        Self((t0 << 52) | (t1 << 32) | t2)
    }

    /// Unpack canonical coordinates at the chosen resolution prefix `Tier`.
    #[inline]
    pub fn unpack_prefix(self, sigma: f64, tier: Tier) -> CanonicalBar {
        let s = sigma.max(1e-12);
        let t0 = (self.0 >> 52) & 0x0FFF;
        let t1 = (self.0 >> 32) & 0x000F_FFFF;
        let t2 = self.0 & 0xFFFF_FFFF;

        let (qb, qg, qu, qd, qdv, qpsi, qdt, qofi) = match tier {
            Tier::T0 => {
                let pb = ((t0 >> 8) & 0xF) as u32;
                let pg = ((t0 >> 6) & 0x3) as u32;
                let pu = ((t0 >> 4) & 0x3) as u32;
                let pd = ((t0 >> 2) & 0x3) as u32;
                let pdv = (t0 & 0x3) as u32;
                (
                    gray_prefix_midpoint(pb, 4, BITS_B, true),
                    gray_prefix_midpoint(pg, 2, BITS_G, true),
                    gray_prefix_midpoint(pu, 2, BITS_U, false),
                    gray_prefix_midpoint(pd, 2, BITS_D, false),
                    gray_prefix_midpoint(pdv, 2, BITS_DV, true),
                    gray_prefix_midpoint(0, 0, BITS_PSI, false),
                    gray_prefix_midpoint(0, 0, BITS_DT, true),
                    gray_prefix_midpoint(0, 0, BITS_OFI, true),
                )
            }
            Tier::T1 => {
                let pb = ((((t0 >> 8) & 0xF) << 4) | ((t1 >> 16) & 0xF)) as u32;
                let pg = ((((t0 >> 6) & 0x3) << 4) | ((t1 >> 12) & 0xF)) as u32;
                let pu = ((((t0 >> 4) & 0x3) << 4) | ((t1 >> 8) & 0xF)) as u32;
                let pd = ((((t0 >> 2) & 0x3) << 4) | ((t1 >> 4) & 0xF)) as u32;
                let pdv = (((t0 & 0x3) << 2) | ((t1 >> 2) & 0x3)) as u32;
                let ppsi = (t1 & 0x3) as u32;
                (
                    gray_prefix_midpoint(pb, 8, BITS_B, true),
                    gray_prefix_midpoint(pg, 6, BITS_G, true),
                    gray_prefix_midpoint(pu, 6, BITS_U, false),
                    gray_prefix_midpoint(pd, 6, BITS_D, false),
                    gray_prefix_midpoint(pdv, 4, BITS_DV, true),
                    gray_prefix_midpoint(ppsi, 2, BITS_PSI, false),
                    gray_prefix_midpoint(0, 0, BITS_DT, true),
                    gray_prefix_midpoint(0, 0, BITS_OFI, true),
                )
            }
            Tier::T2 => {
                let pb = ((((t0 >> 8) & 0xF) << 8) | (((t1 >> 16) & 0xF) << 4) | ((t2 >> 28) & 0xF)) as u32;
                let pg = ((((t0 >> 6) & 0x3) << 8) | (((t1 >> 12) & 0xF) << 4) | ((t2 >> 24) & 0xF)) as u32;
                let pu = ((((t0 >> 4) & 0x3) << 8) | (((t1 >> 8) & 0xF) << 4) | ((t2 >> 20) & 0xF)) as u32;
                let pd = ((((t0 >> 2) & 0x3) << 8) | (((t1 >> 4) & 0xF) << 4) | ((t2 >> 16) & 0xF)) as u32;
                let pdv = (((t0 & 0x3) << 6) | (((t1 >> 2) & 0x3) << 4) | ((t2 >> 12) & 0xF)) as u32;
                let ppsi = (((t1 & 0x3) << 4) | ((t2 >> 8) & 0xF)) as u32;
                let pdt = ((t2 >> 4) & 0xF) as u32;
                let pofi = (t2 & 0xF) as u32;
                (
                    gray_prefix_midpoint(pb, BITS_B, BITS_B, true),
                    gray_prefix_midpoint(pg, BITS_G, BITS_G, true),
                    gray_prefix_midpoint(pu, BITS_U, BITS_U, false),
                    gray_prefix_midpoint(pd, BITS_D, BITS_D, false),
                    gray_prefix_midpoint(pdv, BITS_DV, BITS_DV, true),
                    gray_prefix_midpoint(ppsi, BITS_PSI, BITS_PSI, false),
                    gray_prefix_midpoint(pdt, BITS_DT, BITS_DT, true),
                    gray_prefix_midpoint(pofi, BITS_OFI, BITS_OFI, true),
                )
            }
        };

        let b = s * asinh_inv_signed(dequantize_signed(qb, BITS_B), ALPHA_PRICE, MAX_SIGMA_PRICE);
        let g = s * asinh_inv_signed(dequantize_signed(qg, BITS_G), ALPHA_PRICE, MAX_SIGMA_PRICE);
        let u = s * asinh_inv_unsigned(dequantize_unsigned(qu, BITS_U), ALPHA_PRICE, MAX_SIGMA_PRICE);
        let d = s * asinh_inv_unsigned(dequantize_unsigned(qd, BITS_D), ALPHA_PRICE, MAX_SIGMA_PRICE);
        let dv = asinh_inv_signed(dequantize_signed(qdv, BITS_DV), ALPHA_VOL, MAX_VOL_RATIO);
        let psi = if tier == Tier::T0 {
            0.5
        } else {
            dequantize_unsigned(qpsi, BITS_PSI)
        };
        let dt_log = asinh_inv_signed(dequantize_signed(qdt, BITS_DT), ALPHA_VOL, MAX_VOL_RATIO);
        let ofi = dequantize_signed(qofi, BITS_OFI);

        CanonicalBar {
            g,
            b,
            u,
            d,
            dv,
            psi,
            dt_log,
            ofi,
        }
    }
}

/// Periodic checkpoint anchor for unbounded streams (prevents floating-point accumulation drift).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AnchorCheckpoint {
    pub bar_index: u32,
    pub log_close: f64,
    pub sigma: f64,
    pub log_vol: f64,
}

/// Exact bit-difference sidecar for archival lossless round-trip of raw `f64` candles.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LosslessResidual {
    pub open_xor: u64,
    pub high_xor: u64,
    pub low_xor: u64,
    pub close_xor: u64,
    pub volume_xor: u64,
    pub amount_xor: u64,
    pub duration_xor: u64,
    pub ofi_xor: u64,
}

impl LosslessResidual {
    #[inline]
    pub fn encode(raw: &Candle, recon: &Candle) -> Self {
        Self {
            open_xor: raw.open.to_bits() ^ recon.open.to_bits(),
            high_xor: raw.high.to_bits() ^ recon.high.to_bits(),
            low_xor: raw.low.to_bits() ^ recon.low.to_bits(),
            close_xor: raw.close.to_bits() ^ recon.close.to_bits(),
            volume_xor: raw.volume.to_bits() ^ recon.volume.to_bits(),
            amount_xor: raw.amount.to_bits() ^ recon.amount.to_bits(),
            duration_xor: raw.duration_secs.to_bits() ^ recon.duration_secs.to_bits(),
            ofi_xor: raw.ofi.to_bits() ^ recon.ofi.to_bits(),
        }
    }

    #[inline]
    pub fn apply(&self, recon: &Candle) -> Candle {
        Candle {
            open: f64::from_bits(recon.open.to_bits() ^ self.open_xor),
            high: f64::from_bits(recon.high.to_bits() ^ self.high_xor),
            low: f64::from_bits(recon.low.to_bits() ^ self.low_xor),
            close: f64::from_bits(recon.close.to_bits() ^ self.close_xor),
            volume: f64::from_bits(recon.volume.to_bits() ^ self.volume_xor),
            amount: f64::from_bits(recon.amount.to_bits() ^ self.amount_xor),
            duration_secs: f64::from_bits(recon.duration_secs.to_bits() ^ self.duration_xor),
            ofi: f64::from_bits(recon.ofi.to_bits() ^ self.ofi_xor),
        }
    }
}

/// Complete encoded TCS-1 stream output.
#[derive(Clone, Debug)]
pub struct EncodedStream {
    pub anchor_close: f64,
    pub anchor_sigma: f64,
    pub anchor_volume: f64,
    pub dt_ref: f64,
    pub checkpoint_interval: u32,
    pub checkpoints: Vec<AnchorCheckpoint>,
    pub tokens: Vec<KToken64>,
    pub residuals: Option<Vec<LosslessResidual>>,
}

/// Encode a sequence of OHLCV+ candles into closed-loop synchronized `KToken64` tokens.
pub fn encode_stream(
    candles: &[Candle],
    anchor_sigma: f64,
    dt_ref: f64,
    checkpoint_interval: u32,
    with_lossless: bool,
) -> EncodedStream {
    if candles.is_empty() {
        return EncodedStream {
            anchor_close: 1.0,
            anchor_sigma,
            anchor_volume: 1.0,
            dt_ref,
            checkpoint_interval,
            checkpoints: Vec::new(),
            tokens: Vec::new(),
            residuals: if with_lossless { Some(Vec::new()) } else { None },
        };
    }

    let first = candles[0].sanitize();
    let anchor_close = first.open;
    let anchor_volume = first.volume.max(1.0);
    let mut state = CausalState::new(anchor_close, anchor_sigma, anchor_volume);

    let mut tokens = Vec::with_capacity(candles.len());
    let mut checkpoints = Vec::new();
    let mut residuals = if with_lossless {
        Some(Vec::with_capacity(candles.len()))
    } else {
        None
    };

    for (i, raw) in candles.iter().enumerate() {
        if checkpoint_interval > 0 && i > 0 && (i as u32) % checkpoint_interval == 0 {
            checkpoints.push(AnchorCheckpoint {
                bar_index: i as u32,
                log_close: state.log_close,
                sigma: state.sigma,
                log_vol: state.log_vol,
            });
        }

        let cb_raw = to_canonical(raw, state.prev_close(), state.vol_baseline(), dt_ref);
        let tok = KToken64::pack_canonical(&cb_raw, state.sigma);
        tokens.push(tok);

        // ZERO-DRIFT INVARIANT: update causal state from the *reconstructed* bar at T2!
        let cb_hat = tok.unpack_prefix(state.sigma, Tier::T2);
        if let Some(ref mut res_vec) = residuals {
            let (recon, _, _) = from_canonical_log(&cb_hat, state.log_close, state.log_vol, dt_ref);
            res_vec.push(LosslessResidual::encode(raw, &recon));
        }
        state.update(&cb_hat);
    }

    EncodedStream {
        anchor_close,
        anchor_sigma,
        anchor_volume,
        dt_ref,
        checkpoint_interval,
        checkpoints,
        tokens,
        residuals,
    }
}

/// Decode a `KToken64` stream back into arbitrage-free `Candle`s at the requested `Tier`.
pub fn decode_stream(
    tokens: &[KToken64],
    anchor_close: f64,
    anchor_sigma: f64,
    anchor_volume: f64,
    dt_ref: f64,
    tier: Tier,
    checkpoints: &[AnchorCheckpoint],
) -> Vec<Candle> {
    let mut state = CausalState::new(anchor_close, anchor_sigma, anchor_volume);
    let mut out = Vec::with_capacity(tokens.len());
    let mut cp_idx = 0usize;

    for (i, tok) in tokens.iter().enumerate() {
        if cp_idx < checkpoints.len() && checkpoints[cp_idx].bar_index as usize == i {
            let cp = checkpoints[cp_idx];
            state.reset_anchor(cp.log_close, cp.sigma, cp.log_vol);
            cp_idx += 1;
        }
        let cb_hat = tok.unpack_prefix(state.sigma, tier);
        let (candle, _, _) = from_canonical_log(&cb_hat, state.log_close, state.log_vol, dt_ref);
        out.push(candle);

        // Synchronize state using the T2 bar when checkpoints/full stream are used
        // for T0/T1 progressive decoding so lower tiers stay globally anchored!
        let sync_cb = if tier == Tier::T2 {
            cb_hat
        } else {
            tok.unpack_prefix(state.sigma, Tier::T2)
        };
        state.update(&sync_cb);
    }
    out
}

/// Decode using *only* the truncated prefix bits (true progressive decoding where
/// even lower-tier bytes are absent on the wire).
pub fn decode_prefix_standalone(
    tokens: &[KToken64],
    anchor_close: f64,
    anchor_sigma: f64,
    anchor_volume: f64,
    dt_ref: f64,
    tier: Tier,
) -> Vec<Candle> {
    let mut state = CausalState::new(anchor_close, anchor_sigma, anchor_volume);
    let mut out = Vec::with_capacity(tokens.len());
    for tok in tokens {
        let cb_hat = tok.unpack_prefix(state.sigma, tier);
        let (candle, _, _) = from_canonical_log(&cb_hat, state.log_close, state.log_vol, dt_ref);
        out.push(candle);
        state.update(&cb_hat);
    }
    out
}
