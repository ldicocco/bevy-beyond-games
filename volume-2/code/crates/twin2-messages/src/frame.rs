//! Messages on a byte stream (a serial line): one COBS frame per message.
//!
//! COBS (consistent overhead byte stuffing) rewrites a message so that it
//! contains no zero byte, at a cost of one byte per 254, and a zero ends
//! every frame. A reader that starts in the middle of a stream, or loses a
//! byte, discards what it has at the next zero and is in step again.

use core::marker::PhantomData;

use postcard::accumulator::{CobsAccumulator, FeedResult};
use serde::Serialize;
use serde::de::DeserializeOwned;

/// The longest frame, its final zero included. Every message of this crate
/// fits (a test checks the largest one).
pub const MAX_FRAME: usize = 192;

// ANCHOR: encode
/// Encodes one message as a COBS frame into `buf`, and returns the frame.
pub fn encode<'a, T: Serialize>(
    message: &T,
    buf: &'a mut [u8],
) -> Result<&'a [u8], postcard::Error> {
    postcard::to_slice_cobs(message, buf).map(|frame| &*frame)
}
// ANCHOR_END: encode

/// What was wrong with one frame. The reader drops that frame and goes on
/// with the next.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FrameError {
    /// Not a message of the expected type: a frame cut by a restart, noise,
    /// or a peer that speaks another protocol version.
    Garbled,
    /// Longer than [`MAX_FRAME`]: the bytes up to the next zero are dropped.
    TooLong,
}

// ANCHOR: deframer
/// Cuts a byte stream into frames and decodes them, whatever pieces the
/// bytes arrive in. Holds at most one frame, in a fixed buffer.
pub struct Deframer<T> {
    accumulator: CobsAccumulator<MAX_FRAME>,
    /// Nothing accumulated since the last zero: a zero now is not a frame.
    empty: bool,
    /// Dropping the rest of a frame that was too long, up to its zero.
    skipping: bool,
    message: PhantomData<fn() -> T>,
}

impl<T: DeserializeOwned> Deframer<T> {
    /// A deframer with nothing accumulated.
    pub const fn new() -> Self {
        Self {
            accumulator: CobsAccumulator::new(),
            empty: true,
            skipping: false,
            message: PhantomData,
        }
    }

    /// Feeds the bytes that arrived, and calls `each` once per frame that
    /// they complete.
    pub fn feed(
        &mut self,
        mut bytes: &[u8],
        mut each: impl FnMut(Result<T, FrameError>),
    ) {
        while let Some((&first, rest)) = bytes.split_first() {
            if self.skipping {
                let Some(end) = bytes.iter().position(|&b| b == 0) else {
                    return;
                };
                self.skipping = false;
                bytes = &bytes[end + 1..];
                continue;
            }
            if first == 0 && self.empty {
                bytes = rest; // an empty frame: a peer resynchronizing
                continue;
            }
            let ends_a_frame = bytes.contains(&0);
            self.empty = true;
            bytes = match self.accumulator.feed::<T>(bytes) {
                FeedResult::Consumed => {
                    self.empty = false;
                    return;
                }
                FeedResult::Success { data, remaining } => {
                    each(Ok(data));
                    remaining
                }
                FeedResult::DeserError(remaining) => {
                    each(Err(FrameError::Garbled));
                    remaining
                }
                FeedResult::OverFull(remaining) => {
                    // Without a zero in sight, the frame goes on: drop the
                    // rest of it too, rather than decode its tail.
                    self.skipping = !ends_a_frame;
                    each(Err(FrameError::TooLong));
                    remaining
                }
            };
        }
    }
}
// ANCHOR_END: deframer

impl<T: DeserializeOwned> Default for Deframer<T> {
    fn default() -> Self {
        Self::new()
    }
}
