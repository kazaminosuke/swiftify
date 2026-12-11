// SPDX-License-Identifier: GPL-3.0-or-later

//! What the models can run on: the graphics cards there are, and the
//! processor.

use llama_cpp_2::{
    LlamaBackendDeviceType, LogOptions, list_llama_ggml_backend_devices, send_logs_to_tracing,
};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Device {
    /// the graphics card if it has the room, else the processor
    #[default]
    Auto,
    Cpu,
    Gpu,
}

#[derive(Clone, Debug, Serialize)]
pub struct Card {
    pub name: String,
    /// in bytes
    pub memory: usize,
    pub free: usize,
    pub integrated: bool,
    /// its place among ggml's devices
    #[serde(skip)]
    pub index: usize,
}

/// llama.cpp has a great deal to say, to standard error
pub fn hush() {
    if std::env::var_os("SWIFTIFY_AI_LOG").is_none() {
        send_logs_to_tracing(LogOptions::default().with_logs_enabled(false));
    }
}

/// the best first
pub fn cards() -> Vec<Card> {
    let mut cards: Vec<Card> = list_llama_ggml_backend_devices()
        .into_iter()
        .filter_map(|device| {
            let integrated = match device.device_type {
                LlamaBackendDeviceType::Gpu => false,
                LlamaBackendDeviceType::IntegratedGpu => true,
                _ => return None,
            };
            // Mesa's software renderer is a processor by another name
            (!device.description.contains("llvmpipe")).then_some(Card {
                name: device.description,
                memory: device.memory_total,
                free: device.memory_free,
                integrated,
                index: device.index,
            })
        })
        .collect();
    cards.sort_by_key(|card| (card.integrated, std::cmp::Reverse(card.free)));
    cards
}

/// where a model that needs `room` bytes would run: a card, or none for the
/// processor
pub fn place(device: Device, room: usize) -> Result<Option<Card>, String> {
    let cards = cards();
    match device {
        Device::Cpu => Ok(None),
        Device::Auto => Ok(cards
            .into_iter()
            .find(|card| !card.integrated && card.free > room)),
        Device::Gpu => cards
            .into_iter()
            .next()
            .map(Some)
            .ok_or_else(|| "no-gpu".to_owned()),
    }
}
