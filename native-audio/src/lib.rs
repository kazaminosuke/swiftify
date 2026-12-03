// SPDX-License-Identifier: GPL-3.0-or-later

//! Provider-independent, native audio playback for Swiftify.

#[doc(hidden)]
pub mod device;

#[cfg(feature = "file-codecs")]
pub mod decode;

#[cfg(feature = "file-codecs")]
pub mod media;

/// The Symphonia that decodes, for readers of the same files' tags.
#[cfg(feature = "file-codecs")]
pub use symphonia;

#[cfg(feature = "player")]
mod player;

#[cfg(feature = "player")]
pub use device::{OutputDevice, output_devices};

#[cfg(feature = "player")]
pub use player::{AudioError, Player, Snapshot, State};

pub mod render;
