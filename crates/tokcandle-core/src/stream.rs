//! True `O(1)`-memory full-logic streaming encoder and decoder.
//!
//! Bit-identical to batch `encode_stream` / `decode_stream` while holding only
//! 3 scalar state floats (`log_close`, `sigma`, `log_vol`) regardless of stream length.

use crate::canonical::{from_canonical_log, to_canonical, Candle};
use crate::lattice::{KToken64, Tier};
use crate::volatility::CausalState;

/// Streaming encoder producing one `KToken64` per incoming `Candle` in `O(1)` memory.
#[derive(Clone, Debug)]
pub struct StreamingEncoder {
    state: CausalState,
    anchor_sigma: f64,
    anchor_close: f64,
    anchor_volume: f64,
    dt_ref: f64,
    count: u64,
    initialized: bool,
}

impl StreamingEncoder {
    pub fn new(anchor_sigma: f64, dt_ref: f64) -> Self {
        Self {
            state: CausalState::new(1.0, anchor_sigma, 1.0),
            anchor_sigma,
            anchor_close: 1.0,
            anchor_volume: 1.0,
            dt_ref,
            count: 0,
            initialized: false,
        }
    }

    /// Push the next raw `Candle` and emit its closed-loop synchronized `KToken64`.
    #[inline]
    pub fn push(&mut self, raw: &Candle) -> KToken64 {
        let s = raw.sanitize();
        if !self.initialized {
            self.anchor_close = s.open;
            self.anchor_volume = s.volume.max(1.0);
            self.state = CausalState::new(self.anchor_close, self.anchor_sigma, self.anchor_volume);
            self.initialized = true;
        }
        let cb_raw = to_canonical(&s, self.state.prev_close(), self.state.vol_baseline(), self.dt_ref);
        let tok = KToken64::pack_canonical(&cb_raw, self.state.sigma);
        let cb_hat = tok.unpack_prefix(self.state.sigma, Tier::T2);
        self.state.update(&cb_hat);
        self.count += 1;
        tok
    }

    #[inline]
    pub fn anchor(&self) -> (f64, f64, f64) {
        (self.anchor_close, self.anchor_sigma, self.anchor_volume)
    }

    #[inline]
    pub fn count(&self) -> u64 {
        self.count
    }

    #[inline]
    pub fn state(&self) -> CausalState {
        self.state
    }
}

/// Streaming decoder reconstructing one arbitrage-free `Candle` per `KToken64` in `O(1)` memory.
#[derive(Clone, Debug)]
pub struct StreamingDecoder {
    state: CausalState,
    dt_ref: f64,
    tier: Tier,
    count: u64,
}

impl StreamingDecoder {
    pub fn new(anchor_close: f64, anchor_sigma: f64, anchor_volume: f64, dt_ref: f64, tier: Tier) -> Self {
        Self {
            state: CausalState::new(anchor_close, anchor_sigma, anchor_volume),
            dt_ref,
            tier,
            count: 0,
        }
    }

    /// Push the next `KToken64` and emit its reconstructed arbitrage-free `Candle`.
    #[inline]
    pub fn push(&mut self, tok: KToken64) -> Candle {
        let cb_hat = tok.unpack_prefix(self.state.sigma, self.tier);
        let (candle, _, _) = from_canonical_log(&cb_hat, self.state.log_close, self.state.log_vol, self.dt_ref);
        let sync_cb = if self.tier == Tier::T2 {
            cb_hat
        } else {
            tok.unpack_prefix(self.state.sigma, Tier::T2)
        };
        self.state.update(&sync_cb);
        self.count += 1;
        candle
    }

    #[inline]
    pub fn count(&self) -> u64 {
        self.count
    }
}
