/*
 * Swiftify, a spotify player for desktop
 * Copyright (C) 2026  shred0s
 *
 * This program is free software: you can redistribute it and/or modify
 * it under the terms of the GNU General Public License as published by
 * the Free Software Foundation, either version 3 of the License, or
 * (at your option) any later version.
 *
 * This program is distributed in the hope that it will be useful,
 * but WITHOUT ANY WARRANTY; without even the implied warranty of
 * MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.  See the
 * GNU General Public License for more details.
 *
 * You should have received a copy of the GNU General Public License
 * along with this program.  If not, see <https://www.gnu.org/licenses/>.
 */

//! Local PCM preparation. The decoder and DSP live on the producer thread,
//! and every device frame carries its position in the original recording.

use std::{
    collections::VecDeque,
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use rodio::source::UniformSourceIterator;
use swiftify_native_audio::{
    decode::{FileSource, open_media},
    media::{MediaCancellation, MediaProvider, ReadFailure, open_regular_file},
    render::{PcmFrame, RenderQueue},
};

use crate::dsp::{DspProcessor, SharedDsp};
use crate::spectrum::{AnalysisWindow, RateConverter, SAMPLE_RATE, SharedSpectrum};

#[derive(Clone)]
pub(crate) struct LocalPlayback {
    pub(crate) media: PlaybackMedia,
    pub(crate) duration_ms: u64,
    pub(crate) queue: Arc<RenderQueue>,
    pub(crate) base_position_ms: u64,
    pub(crate) replay_gain: f32,
    pub(crate) revision: u64,
    /// whether this song feeds the visualizers; off once it fades out
    pub(crate) analysed: Arc<AtomicBool>,
}

/// One recording with a reopenable input for seeks and device recovery.
#[derive(Clone)]
pub(crate) enum PlaybackMedia {
    File(PathBuf),
    Provider(Arc<dyn MediaProvider>),
}

pub(crate) struct OpenedMedia {
    pub(crate) decoder: FileSource,
    pub(crate) cancellation: MediaCancellation,
    pub(crate) failure: ReadFailure,
    pub(crate) seek_failure: ReadFailure,
}

impl PlaybackMedia {
    pub(crate) fn is_local(&self) -> bool {
        matches!(self, Self::File(_))
    }

    pub(crate) fn open(&self, cancellation: MediaCancellation) -> Result<OpenedMedia, String> {
        let input = match self {
            Self::File(path) => open_regular_file(path),
            Self::Provider(provider) => provider.open_cancellable(cancellation.clone()),
        }
        .map_err(|error| format!("could not open audio input: {}", error.kind()))?;
        let failure = input.read_failure();
        let seek_failure = input.seek_failure();
        let opened = open_media(input.with_cancellation(cancellation.clone()));
        if let Some(kind) = failure.kind() {
            return Err(format!("could not read audio input: {kind}"));
        }
        let label = if self.is_local() {
            "local track"
        } else {
            "audio stream"
        };
        let decoder = opened.map_err(|error| match seek_failure.kind() {
            Some(kind) => format!("could not seek audio input: {kind}"),
            None => format!("failed to decode {label}: {error}"),
        })?;
        // A successful format probe may have recovered from an optional seek.
        // Keep the tracker clear for the next explicit seek.
        seek_failure.clear();
        Ok(OpenedMedia {
            decoder,
            cancellation,
            failure,
            seek_failure,
        })
    }
}

const DSP_BLOCK: usize = 4_096;

pub(crate) struct LocalTrackSource {
    inner: UniformSourceIterator<FileSource>,
    spectrum: SharedSpectrum,
    sample_rate: u32,
    offset: Duration,
    decoded_frames: u64,
    media_frames: f64,
    block_tempo: f64,
    replay_gain: f32,
    normalise: Arc<AtomicBool>,
    analysed: Arc<AtomicBool>,
    analysis: AnalysisWindow,
    spectrum_pcm: Vec<f32>,
    spectrum_rate: Option<RateConverter>,
    dsp: DspProcessor,
    processed: VecDeque<f32>,
    drained: bool,
}

impl LocalTrackSource {
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn new(
        decoder: FileSource,
        spectrum: SharedSpectrum,
        sample_rate: u32,
        offset: Duration,
        dsp: SharedDsp,
        replay_gain: f32,
        normalise: Arc<AtomicBool>,
        analysed: Arc<AtomicBool>,
    ) -> Self {
        Self {
            inner: UniformSourceIterator::new(decoder, 2, sample_rate),
            spectrum,
            sample_rate,
            offset,
            decoded_frames: 0,
            media_frames: 0.0,
            block_tempo: 1.0,
            replay_gain,
            normalise,
            analysed,
            analysis: AnalysisWindow::default(),
            spectrum_pcm: Vec::new(),
            spectrum_rate: (sample_rate != SAMPLE_RATE)
                .then(|| RateConverter::from_rates(sample_rate, SAMPLE_RATE)),
            dsp: DspProcessor::new(dsp, sample_rate, 2),
            processed: VecDeque::new(),
            drained: false,
        }
    }

    fn fill(&mut self) {
        while self.processed.is_empty() && !self.drained {
            let mut block: Vec<f32> = self.inner.by_ref().take(DSP_BLOCK).collect();
            // UniformSourceIterator normally has complete stereo frames.
            block.truncate(block.len() / 2 * 2);
            if block.is_empty() {
                self.drained = true;
                let outstanding = ((self.decoded_frames as f64 - self.media_frames)
                    / self.block_tempo)
                    .round() as usize;
                self.processed.extend(
                    self.dsp
                        .finish(outstanding.min(self.sample_rate as usize / 4)),
                );
                return;
            }
            self.decoded_frames += (block.len() / 2) as u64;
            if self.normalise.load(Ordering::Relaxed) && (self.replay_gain - 1.0).abs() > 1e-4 {
                for sample in &mut block {
                    *sample *= self.replay_gain;
                }
            }
            self.processed.extend(self.dsp.process(block));
            self.block_tempo = f64::from(self.dsp.tempo());
        }
    }

    pub(crate) fn read(&mut self, output: &mut [PcmFrame]) -> usize {
        let mut count = 0;
        for target in output.iter_mut() {
            if self.processed.is_empty() {
                self.fill();
            }
            let Some(left) = self.processed.pop_front() else {
                break;
            };
            let Some(right) = self.processed.pop_front() else {
                break;
            };
            self.media_frames =
                (self.media_frames + self.block_tempo).min(self.decoded_frames as f64);
            let time = Duration::from_secs_f64(self.media_frames / f64::from(self.sample_rate));
            *target = PcmFrame {
                stereo: [left, right],
                media_end: self.offset.saturating_add(time),
            };
            count += 1;
        }
        if self.spectrum.is_enabled() && self.analysed.load(Ordering::Relaxed) {
            self.analysis.follow(&self.spectrum);
            self.spectrum_pcm.clear();
            self.spectrum_pcm
                .extend(output[..count].iter().flat_map(|frame| frame.stereo));
            if let Some(converter) = &mut self.spectrum_rate {
                let normalized = converter.convert(&self.spectrum_pcm);
                self.analysis.feed(&self.spectrum, 1.0, &normalized);
            } else {
                self.analysis.feed(&self.spectrum, 1.0, &self.spectrum_pcm);
            }
        }
        count
    }
}
