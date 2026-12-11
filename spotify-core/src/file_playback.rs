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

use crate::analysis::AnalysisTap;
use crate::dsp::{DspProcessor, SharedDsp};
use crate::silence::SilenceTrimmer;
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
    /// which song the waveform and tempo analysis is of
    pub(crate) analysis_generation: u64,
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

/// how long a song takes to get back to its own tempo after a mix
const EASE_SECONDS: f64 = 8.0;

/// how a song starts in a mix
#[derive(Clone, Copy)]
pub(crate) struct Start {
    /// how much of it is left out
    pub(crate) from: Duration,
    /// how much faster it plays, and how long before it eases out of that
    pub(crate) rate: f64,
    pub(crate) hold: Duration,
}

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
    /// the recording's frames the DSP has put out so far
    shaped_media: f64,
    skip_silence: Arc<AtomicBool>,
    trimmer: Option<SilenceTrimmer>,
    /// frames put into `processed`, and taken out of it
    queued_frames: u64,
    taken_frames: u64,
    /// where the trimmer left frames out: after which queued frame, how many
    gaps: VecDeque<(u64, u64)>,
    /// the waveform and tempo of a stream, followed as it decodes
    analysis_tap: Option<AnalysisTap>,
    start: Option<Start>,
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
        skip_silence: Arc<AtomicBool>,
        analysis_tap: Option<AnalysisTap>,
        start: Option<Start>,
    ) -> Self {
        let mut inner = UniformSourceIterator::new(decoder, 2, sample_rate);
        if let Some(start) = start {
            let skipped = (start.from.as_secs_f64() * f64::from(sample_rate)).round() as usize;
            inner.by_ref().take(skipped * 2).for_each(drop);
        }
        Self {
            inner,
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
            shaped_media: 0.0,
            skip_silence,
            trimmer: None,
            queued_frames: 0,
            taken_frames: 0,
            gaps: VecDeque::new(),
            analysis_tap,
            start: start.filter(|start| (start.rate - 1.0).abs() > 1e-3),
        }
    }

    /// what the DSP put out, through the silence trimmer while it is on
    fn queue(&mut self, samples: Vec<f32>, end: bool) {
        let skipping = self.skip_silence.load(Ordering::Relaxed);
        if skipping && self.trimmer.is_none() {
            self.trimmer = Some(SilenceTrimmer::new(self.sample_rate));
        }
        let Some(trimmer) = &mut self.trimmer else {
            self.queued_frames += (samples.len() / 2) as u64;
            self.processed.extend(samples);
            return;
        };
        let mut parts = vec![trimmer.push(&samples)];
        if end || !skipping {
            // turned off mid-song, the held silence still plays
            parts.push(if end && skipping { trimmer.finish() } else { trimmer.release() });
        }
        if !skipping {
            self.trimmer = None;
        }
        for part in parts {
            for (at, count) in part.gaps {
                self.gaps.push_back((self.queued_frames + at as u64, count as u64));
            }
            self.queued_frames += (part.frames.len() / 2) as u64;
            self.processed.extend(part.frames);
        }
    }

    fn fill(&mut self) {
        while self.processed.is_empty() && !self.drained {
            let mut block: Vec<f32> = self.inner.by_ref().take(DSP_BLOCK).collect();
            // UniformSourceIterator normally has complete stereo frames.
            block.truncate(block.len() / 2 * 2);
            if block.is_empty() {
                self.drained = true;
                if let Some(mut tap) = self.analysis_tap.take() {
                    tap.finish(true);
                }
                // what the stretcher and the karaoke still hold
                let outstanding = ((self.decoded_frames as f64 - self.shaped_media)
                    / self.block_tempo)
                    .round()
                    .max(0.0) as usize;
                let tail = self.dsp.finish(outstanding.min(self.sample_rate as usize / 4));
                self.queue(tail, true);
                return;
            }
            self.decoded_frames += (block.len() / 2) as u64;
            // the recording as it is, before gain, speed or the equalizer
            if let Some(tap) = &mut self.analysis_tap
                && !tap.push(&block)
            {
                self.analysis_tap = None;
            }
            if self.normalise.load(Ordering::Relaxed) && (self.replay_gain - 1.0).abs() > 1e-4 {
                for sample in &mut block {
                    *sample *= self.replay_gain;
                }
            }
            if let Some(start) = self.start {
                let played = self.queued_frames as f64 / f64::from(self.sample_rate);
                let eased = ((played - start.hold.as_secs_f64()) / EASE_SECONDS).clamp(0.0, 1.0);
                self.dsp.nudge((start.rate + (1.0 - start.rate) * eased) as f32);
                if eased == 1.0 {
                    self.start = None;
                }
            }
            let shaped = self.dsp.process(block);
            self.block_tempo = f64::from(self.dsp.tempo());
            self.shaped_media += (shaped.len() / 2) as f64 * self.block_tempo;
            self.queue(shaped, false);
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
            // the clock goes over what the trimmer left out
            while let Some(&(at, count)) = self.gaps.front()
                && at <= self.taken_frames
            {
                self.media_frames =
                    (self.media_frames + count as f64 * self.block_tempo).min(self.decoded_frames as f64);
                self.gaps.pop_front();
            }
            self.taken_frames += 1;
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

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: u32 = 48_000;

    /// a 440 Hz tone, starting at its peak, and silence, in seconds, as a wav
    fn song(path: &std::path::Path, parts: &[(bool, f32)]) {
        let spec = hound::WavSpec {
            channels: 2,
            sample_rate: RATE,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        };
        let mut wav = hound::WavWriter::create(path, spec).unwrap();
        for &(tone, seconds) in parts {
            for frame in 0..(seconds * RATE as f32) as usize {
                let level = if tone {
                    (frame as f32 * 440.0 * std::f32::consts::TAU / RATE as f32).cos() * 0.5
                } else {
                    0.0
                };
                let sample = (level * f32::from(i16::MAX)) as i16;
                wav.write_sample(sample).unwrap();
                wav.write_sample(sample).unwrap();
            }
        }
        wav.finalize().unwrap();
    }

    fn play(path: &std::path::Path, skip: bool) -> Vec<PcmFrame> {
        play_through(path, skip, SharedDsp::new(), None)
    }

    fn play_through(path: &std::path::Path, skip: bool, dsp: SharedDsp, start: Option<Start>) -> Vec<PcmFrame> {
        let opened = PlaybackMedia::File(path.to_owned()).open(MediaCancellation::default()).unwrap();
        let mut source = LocalTrackSource::new(
            opened.decoder, SharedSpectrum::new(), RATE, start.map_or(Duration::ZERO, |start| start.from), dsp, 1.0,
            Arc::new(AtomicBool::new(false)), Arc::new(AtomicBool::new(false)), Arc::new(AtomicBool::new(skip)), None,
            start,
        );
        let mut frames = Vec::new();
        let mut block = vec![PcmFrame::default(); 1_024];
        loop {
            let count = source.read(&mut block);
            if count == 0 {
                break;
            }
            frames.extend_from_slice(&block[..count]);
        }
        frames
    }

    #[test]
    fn a_song_mixed_in_plays_at_another_tempo_and_then_its_own() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("song.wav");
        // a second of tone at 2 s, at 6 s, and at 20 s
        song(&path, &[(false, 2.0), (true, 1.0), (false, 3.0), (true, 1.0), (false, 13.0), (true, 1.0), (false, 1.0)]);
        let start = Start { from: Duration::from_secs(1), rate: 1.06, hold: Duration::from_secs(4) };
        let frames = play_through(&path, false, SharedDsp::new(), Some(start));
        let tone = |after: f64| {
            frames.iter()
                .position(|frame| frame.stereo[0].abs() > 0.05 && frame.media_end.as_secs_f64() > after)
                .map(|index| (index as f64 / f64::from(RATE), frames[index].media_end.as_secs_f64()))
                .unwrap()
        };
        // the clock stays the recording's
        for (after, at) in [(0.0, 2.0), (4.0, 6.0), (10.0, 20.0)] {
            assert!((tone(after).1 - at).abs() < 0.04, "{:?} for {at}", tone(after));
        }
        // heard 1.06 times as fast while it is held there
        assert!((tone(0.0).0 - 1.0 / 1.06).abs() < 0.04, "{:?}", tone(0.0));
        assert!((frames.last().unwrap().media_end.as_secs_f64() - 22.0).abs() < 0.04);
        // four seconds at 1.06, eight at 1.03 on the way back, and the rest
        let length = 4.0 + 8.0 + (21.0 - 4.0 * 1.06 - 8.0 * 1.03);
        assert!((frames.len() as f64 / f64::from(RATE) - length).abs() < 0.1, "{} of {length}", frames.len() as f64 / f64::from(RATE));
    }

    #[test]
    fn karaoke_keeps_the_length_and_the_clock() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("song.wav");
        song(&path, &[(true, 1.0), (false, 1.0), (true, 1.0)]);
        for tempo in [1.0, 1.25] {
            let dsp = SharedDsp::new();
            dsp.set(crate::dsp::DspSettings { vocal_reduction: 1.0, tempo, ..Default::default() });
            let frames = play_through(&path, false, dsp, None);
            let length = 3.0 * RATE as f32 / tempo;
            assert!((frames.len() as f32 - length).abs() < RATE as f32 * 0.03, "{} of {length}", frames.len());
            assert!((frames.last().unwrap().media_end.as_secs_f64() - 3.0).abs() < 0.03);
            // the second tone is where the recording has it
            let tone = frames.iter()
                .position(|frame| frame.stereo[0].abs() > 0.05 && frame.media_end.as_secs_f64() > 1.5)
                .unwrap();
            let at = frames[tone].media_end.as_secs_f64();
            assert!((at - 2.0).abs() < 0.03, "{at}");
        }
    }

    #[test]
    fn long_silences_are_skipped_and_the_clock_jumps_over_them() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("gaps.wav");
        // a second of sound, five of silence, a second, three of silence
        song(&path, &[(true, 1.0), (false, 5.0), (true, 1.0), (false, 3.0)]);

        let whole = play(&path, false);
        assert_eq!(whole.len(), 10 * RATE as usize);

        let trimmed = play(&path, true);
        // half a second either side of the gap, half a second at the end
        assert_eq!(trimmed.len(), (3.5 * RATE as f32) as usize);
        let seconds = |frame: &PcmFrame| frame.media_end.as_secs_f64();
        // the first half second of the gap plays on the recording's clock ...
        assert!((seconds(&trimmed[(1.5 * RATE as f32) as usize - 1]) - 1.5).abs() < 0.001);
        // ... then the clock jumps four seconds, to where the gap's end plays
        assert!((seconds(&trimmed[(1.5 * RATE as f32) as usize]) - 5.5).abs() < 0.001);
        // the second tone is in its place on the recording's clock, so its
        // lyrics stay in step
        let tone = trimmed.iter().position(|frame| frame.stereo[0].abs() > 0.01 && seconds(frame) > 2.0).unwrap();
        assert!((seconds(&trimmed[tone]) - 6.0).abs() < 0.01, "{}", seconds(&trimmed[tone]));
        assert!(seconds(trimmed.last().unwrap()) <= 7.5);
    }
}
