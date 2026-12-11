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

//! playback dsp: a parametric equalizer, and tempo and pitch that can be moved
//! independently of one another.

use std::{
    f32::consts::TAU,
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
    },
};

use crate::crossfeed::{Crossfeed, CrossfeedLevel};
use crate::karaoke::VocalReducer;
use crate::spectrum::NUM_CHANNELS;
#[cfg(test)]
use crate::spectrum::SAMPLE_RATE;

const CHANNELS: usize = NUM_CHANNELS;

pub(crate) const EQ_BAND_COUNT: usize = 6;
/// the same centres spotify's own equalizer uses, so a curve copied from there
/// means the same thing here.
pub(crate) const EQ_FREQUENCIES: [f32; EQ_BAND_COUNT] =
    [60.0, 150.0, 400.0, 1_000.0, 2_400.0, 15_000.0];
/// wide enough that five bands cover the spectrum without gaps between them.
const EQ_Q: f32 = 0.9;
pub(crate) const MAX_GAIN_DB: f32 = 12.0;

/// the most filters a parametric profile may hold; AutoEq's have ten
pub(crate) const MAX_PARAMETRIC_BANDS: usize = 32;

/// a filter of an Equalizer APO / AutoEq parametric profile
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub(crate) enum FilterKind {
    #[default]
    Peaking,
    LowShelf,
    HighShelf,
    LowPass,
    HighPass,
}

impl FilterKind {
    pub(crate) fn from_code(code: u32) -> Option<Self> {
        Some(match code {
            0 => Self::Peaking,
            1 => Self::LowShelf,
            2 => Self::HighShelf,
            3 => Self::LowPass,
            4 => Self::HighPass,
            _ => return None,
        })
    }
}

#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub(crate) struct ParametricBand {
    pub kind: FilterKind,
    pub frequency: f32,
    pub gain_db: f32,
    pub q: f32,
}

impl ParametricBand {
    fn sanitized(self) -> Option<Self> {
        let finite = [self.frequency, self.gain_db, self.q].iter().all(|value| value.is_finite());
        (finite && self.frequency >= 10.0 && self.q > 0.0).then_some(Self {
            frequency: self.frequency.min(24_000.0),
            gain_db: self.gain_db.clamp(-30.0, 30.0),
            q: self.q.clamp(0.05, 20.0),
            ..self
        })
    }
}

/// how the two channels reach the ears after the equalizers
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) struct ChannelMix {
    /// -1 only the left, 1 only the right
    pub balance: f32,
    pub mono: bool,
    pub swap: bool,
    pub crossfeed: Option<CrossfeedLevel>,
}

impl Default for ChannelMix {
    fn default() -> Self {
        Self { balance: 0.0, mono: false, swap: false, crossfeed: None }
    }
}

impl ChannelMix {
    fn is_neutral(&self) -> bool {
        self.balance.abs() < 1e-3 && !self.mono && !self.swap && self.crossfeed.is_none()
    }

    /// the gains for each side: the far side is turned down, the near one kept
    fn balance_gains(&self) -> (f32, f32) {
        let balance = self.balance.clamp(-1.0, 1.0);
        ((1.0 - balance).min(1.0), (1.0 + balance).min(1.0))
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) struct DspSettings {
    pub gains_db: [f32; EQ_BAND_COUNT],
    pub preamp_db: f32,
    /// a parametric profile after the graphic equalizer: `bands` filters
    /// of `parametric`, behind `parametric_preamp_db`
    pub parametric: [ParametricBand; MAX_PARAMETRIC_BANDS],
    pub parametric_count: usize,
    pub parametric_preamp_db: f32,
    pub channels: ChannelMix,
    /// karaoke: how much of the voice is taken out, 0 to 1
    pub vocal_reduction: f32,
    /// duration factor: 0.5 plays the track in twice the time.
    pub tempo: f32,
    pub pitch_semitones: f32,
    /// whether tempo leaves pitch alone. off is the slowed-and-reverb or
    /// nightcore effect: the whole recording is simply played at another rate.
    pub preserves_pitch: bool,
}

impl Default for DspSettings {
    fn default() -> Self {
        Self {
            gains_db: [0.0; EQ_BAND_COUNT],
            preamp_db: 0.0,
            parametric: [ParametricBand::default(); MAX_PARAMETRIC_BANDS],
            parametric_count: 0,
            parametric_preamp_db: 0.0,
            channels: ChannelMix::default(),
            vocal_reduction: 0.0,
            tempo: 1.0,
            pitch_semitones: 0.0,
            preserves_pitch: true,
        }
    }
}

impl DspSettings {
    pub(crate) fn sanitized(mut self) -> Self {
        for gain in &mut self.gains_db {
            *gain = gain.clamp(-MAX_GAIN_DB, MAX_GAIN_DB);
            if !gain.is_finite() {
                *gain = 0.0;
            }
        }
        self.preamp_db = if self.preamp_db.is_finite() {
            self.preamp_db.clamp(-MAX_GAIN_DB, MAX_GAIN_DB)
        } else {
            0.0
        };
        self.tempo = if self.tempo.is_finite() {
            self.tempo.clamp(0.5, 2.0)
        } else {
            1.0
        };
        let mut kept = 0;
        for index in 0..self.parametric_count.min(MAX_PARAMETRIC_BANDS) {
            if let Some(band) = self.parametric[index].sanitized() {
                self.parametric[kept] = band;
                kept += 1;
            }
        }
        self.parametric_count = kept;
        self.parametric_preamp_db = if self.parametric_preamp_db.is_finite() {
            self.parametric_preamp_db.clamp(-30.0, 30.0)
        } else {
            0.0
        };
        if !self.channels.balance.is_finite() {
            self.channels.balance = 0.0;
        }
        self.channels.balance = self.channels.balance.clamp(-1.0, 1.0);
        self.vocal_reduction = if self.vocal_reduction.is_finite() {
            self.vocal_reduction.clamp(0.0, 1.0)
        } else {
            0.0
        };
        self.pitch_semitones = if self.pitch_semitones.is_finite() {
            self.pitch_semitones.clamp(-12.0, 12.0)
        } else {
            0.0
        };
        self
    }

    fn preamp_factor(&self) -> f32 {
        if self.preamp_db.abs() > 0.01 {
            10.0f32.powf(self.preamp_db / 20.0)
        } else {
            1.0
        }
    }

    fn equalizes(&self) -> bool {
        self.gains_db.iter().any(|gain| gain.abs() > 0.01)
    }

    fn parametric_bands(&self) -> &[ParametricBand] {
        &self.parametric[..self.parametric_count]
    }

    /// how much faster the input is read. multiplies pitch, divides duration.
    fn resample_ratio(&self) -> f32 {
        let pitch = 2f32.powf(self.pitch_semitones / 12.0);
        if self.preserves_pitch {
            pitch
        } else {
            pitch * self.tempo
        }
    }

    /// how much the resampled audio is stretched back out. multiplies duration, leaves
    /// pitch alone.
    fn stretch_factor(&self) -> f32 {
        self.resample_ratio() / self.tempo
    }
}

/// the settings, as the ui sets them and the audio thread reads them.
#[derive(Clone)]
pub(crate) struct SharedDsp {
    settings: Arc<Mutex<DspSettings>>,
    generation: Arc<AtomicU64>,
}

impl SharedDsp {
    pub(crate) fn new() -> Self {
        Self {
            settings: Arc::new(Mutex::new(DspSettings::default())),
            generation: Arc::new(AtomicU64::new(0)),
        }
    }

    pub(crate) fn set(&self, settings: DspSettings) {
        if let Ok(mut current) = self.settings.lock() {
            let sanitized = settings.sanitized();
            if *current == sanitized {
                return;
            }
            *current = sanitized;
            self.generation.fetch_add(1, Ordering::Release);
        }
    }

    pub(crate) fn get(&self) -> DspSettings {
        self.settings
            .lock()
            .map(|settings| *settings)
            .unwrap_or_default()
    }

    fn generation(&self) -> u64 {
        self.generation.load(Ordering::Acquire)
    }
}

/// one chain, owned by whichever thread is feeding the output.
pub(crate) struct DspProcessor {
    shared: SharedDsp,
    settings: DspSettings,
    generation: u64,
    sample_rate: u32,
    equalizers: Vec<ChannelEqualizer>,
    /// one chain of the profile's filters for each channel
    parametric: Vec<Vec<Biquad>>,
    crossfeed: Option<Crossfeed>,
    /// there while the voice is being taken out
    reducer: Option<VocalReducer>,
    resampler: Resampler,
    stretch: TimeStretch,
    /// how much faster than its settings say the song plays, in a mix
    nudge: Option<f32>,
}

impl DspProcessor {
    pub(crate) fn new(shared: SharedDsp, sample_rate: u32, channels: u16) -> Self {
        let settings = shared.get();
        Self {
            generation: shared.generation(),
            sample_rate,
            equalizers: (0..channels)
                .map(|_| ChannelEqualizer::new(settings.gains_db, sample_rate))
                .collect(),
            parametric: parametric_chains(&settings, sample_rate, channels),
            crossfeed: settings.channels.crossfeed.map(|level| Crossfeed::new(level, sample_rate)),
            reducer: None,
            resampler: Resampler::default(),
            stretch: TimeStretch::new(),
            nudge: None,
            settings,
            shared,
        }
    }

    /// drops every buffer. called between tracks, so the tail of one cannot
    /// be overlap-added onto the head of the next.
    #[cfg(feature = "spotify")]
    pub(crate) fn reset(&mut self) {
        self.reducer = None;
        self.resampler = Resampler::default();
        self.stretch = TimeStretch::new();
    }

    pub(crate) fn process(&mut self, samples: Vec<f32>) -> Vec<f32> {
        self.refresh();
        let samples = self.reduce_vocals(samples);
        self.shape(samples)
    }

    fn reduce_vocals(&mut self, mut samples: Vec<f32>) -> Vec<f32> {
        let strength = self.settings.vocal_reduction;
        if self.reducer.is_none() && strength > 0.0 && self.equalizers.len() == 2 {
            self.reducer = Some(VocalReducer::new(self.sample_rate));
        }
        let Some(reducer) = &mut self.reducer else {
            return samples;
        };
        reducer.set_strength(strength);
        samples = reducer.process(&samples);
        // off, and faded out: what it held back follows, and it is gone
        if let Some(reducer) = self.reducer.take_if(|reducer| reducer.is_resting()) {
            samples.extend(reducer.finish());
        }
        samples
    }

    fn shape(&mut self, mut samples: Vec<f32>) -> Vec<f32> {
        let preamp = self.settings.preamp_factor();
        if (preamp - 1.0).abs() > 1e-4 {
            for sample in &mut samples {
                *sample *= preamp;
            }
        }

        if self.settings.equalizes() {
            let channels = self.equalizers.len();
            for (index, sample) in samples.iter_mut().enumerate() {
                *sample = self.equalizers[index % channels].process(*sample);
            }
        }
        self.shape_channels(&mut samples);

        let ratio = self.settings.resample_ratio();
        if (ratio - 1.0).abs() > 1e-4 {
            samples = self.resampler.process(&samples, ratio);
        }

        if self.stretches() {
            let stretch = self.stretch_factor();
            samples = self.stretch.process(&samples, stretch);
        }

        samples
    }

    /// plays so many times as fast as the settings say, at the same pitch.
    /// once asked for, it goes on being stretched at 1 too, so that nothing
    /// held back for it is lost
    pub(crate) fn nudge(&mut self, rate: f32) {
        self.nudge = Some(rate);
    }

    fn stretch_factor(&self) -> f32 {
        self.settings.stretch_factor() / self.nudge.unwrap_or(1.0)
    }

    fn stretches(&self) -> bool {
        self.nudge.is_some() || (self.settings.stretch_factor() - 1.0).abs() > 1e-4
    }

    pub(crate) fn tempo(&self) -> f32 {
        self.settings.tempo * self.nudge.unwrap_or(1.0)
    }

    /// Emit what is held back at local-file EOF. Limit the padding to the
    /// requested output length so zero input does not extend the recording.
    pub(crate) fn finish(&mut self, frames: usize) -> Vec<f32> {
        let mut tail = match self.reducer.take() {
            Some(reducer) => self.shape(reducer.finish()),
            None => Vec::new(),
        };
        if frames > 0 && self.stretches() {
            let stretch = self.stretch_factor();
            let padding = (frames as f64 / f64::from(stretch)).ceil() as usize + FRAME + 2 * SEARCH as usize;
            tail.extend(self.stretch.process(&vec![0.0; padding * CHANNELS], stretch));
        }
        tail.truncate(frames * CHANNELS);
        tail
    }

    /// the equalizer alone, in place: for live audio, which can be neither
    /// slowed down nor sped up, so tempo and pitch are left out
    pub(crate) fn equalize(&mut self, samples: &mut [f32]) {
        self.refresh();
        let preamp = self.settings.preamp_factor();
        if (preamp - 1.0).abs() > 1e-4 {
            for sample in samples.iter_mut() {
                *sample *= preamp;
            }
        }
        if self.settings.equalizes() {
            let channels = self.equalizers.len();
            for (index, sample) in samples.iter_mut().enumerate() {
                *sample = self.equalizers[index % channels].process(*sample);
            }
        }
        self.shape_channels(samples);
    }

    /// the parametric profile, then balance, mono, swap and crossfeed
    fn shape_channels(&mut self, samples: &mut [f32]) {
        if !self.parametric.is_empty() && self.settings.parametric_count > 0 {
            let preamp = 10f32.powf(self.settings.parametric_preamp_db / 20.0);
            let channels = self.parametric.len();
            for (index, sample) in samples.iter_mut().enumerate() {
                let mut value = *sample * preamp;
                for filter in &mut self.parametric[index % channels] {
                    value = filter.process(value);
                }
                *sample = value;
            }
        }
        let mix = self.settings.channels;
        if mix.is_neutral() || self.equalizers.len() != 2 {
            return;
        }
        let (left_gain, right_gain) = mix.balance_gains();
        for frame in samples.as_chunks_mut::<2>().0 {
            let [mut left, mut right] = *frame;
            if mix.swap {
                std::mem::swap(&mut left, &mut right);
            }
            if mix.mono {
                let centre = 0.5 * (left + right);
                (left, right) = (centre, centre);
            }
            *frame = [left, right];
        }
        if !mix.mono && let Some(crossfeed) = &mut self.crossfeed {
            crossfeed.process(samples);
        }
        if mix.balance.abs() >= 1e-3 {
            for frame in samples.as_chunks_mut::<2>().0 {
                frame[0] *= left_gain;
                frame[1] *= right_gain;
            }
        }
    }

    fn refresh(&mut self) {
        let generation = self.shared.generation();
        if generation == self.generation {
            return;
        }
        self.generation = generation;
        let settings = self.shared.get();
        if settings.gains_db != self.settings.gains_db {
            for equalizer in &mut self.equalizers {
                equalizer.retune(settings.gains_db);
            }
        }
        if settings.parametric_bands() != self.settings.parametric_bands() {
            self.parametric = parametric_chains(&settings, self.sample_rate, self.equalizers.len() as u16);
        }
        if settings.channels.crossfeed != self.settings.channels.crossfeed {
            self.crossfeed = settings.channels.crossfeed.map(|level| Crossfeed::new(level, self.sample_rate));
        }
        // A disabled transform must not replay buffered audio if it is
        // enabled again later within the same track.
        if self.nudge.is_none()
            && (settings.stretch_factor() - 1.0).abs() <= 1e-4
            && (self.settings.stretch_factor() - 1.0).abs() > 1e-4
        {
            self.stretch = TimeStretch::new();
        }
        if (settings.resample_ratio() - 1.0).abs() <= 1e-4 {
            self.resampler = Resampler::default();
        }
        self.settings = settings;
    }
}

fn parametric_chains(settings: &DspSettings, sample_rate: u32, channels: u16) -> Vec<Vec<Biquad>> {
    if settings.parametric_count == 0 {
        return Vec::new();
    }
    let chain: Vec<Biquad> = settings.parametric_bands().iter()
        .map(|band| Biquad::design(*band, sample_rate))
        .collect();
    (0..channels).map(|_| chain.clone()).collect()
}

// mark: - equalizer

/// direct form i. peaking filters in series, one per band.
#[derive(Clone, Copy, Default)]
struct Biquad {
    b0: f32,
    b1: f32,
    b2: f32,
    a1: f32,
    a2: f32,
    x1: f32,
    x2: f32,
    y1: f32,
    y2: f32,
}

impl Biquad {
    /// rbj cookbook peaking eq.
    fn peaking(frequency: f32, q: f32, gain_db: f32, sample_rate: u32) -> Self {
        if gain_db == 0.0 || frequency >= sample_rate as f32 / 2.0 {
            return Self {
                b0: 1.0,
                ..Default::default()
            };
        }
        let amplitude = 10f32.powf(gain_db / 40.0);
        let omega = TAU * frequency / sample_rate as f32;
        let (sin, cos) = (omega.sin(), omega.cos());
        let alpha = sin / (2.0 * q);

        let a0 = 1.0 + alpha / amplitude;
        Self {
            b0: (1.0 + alpha * amplitude) / a0,
            b1: (-2.0 * cos) / a0,
            b2: (1.0 - alpha * amplitude) / a0,
            a1: (-2.0 * cos) / a0,
            a2: (1.0 - alpha / amplitude) / a0,
            ..Default::default()
        }
    }

    /// the rbj cookbook's filters, for a parametric band
    fn design(band: ParametricBand, sample_rate: u32) -> Self {
        let nyquist = sample_rate as f32 / 2.0;
        if band.frequency >= nyquist * 0.99 {
            return Self { b0: 1.0, ..Default::default() };
        }
        if band.kind == FilterKind::Peaking {
            return Self::peaking(band.frequency, band.q, band.gain_db, sample_rate);
        }
        let amplitude = 10f32.powf(band.gain_db / 40.0);
        let omega = TAU * band.frequency / sample_rate as f32;
        let (sin, cos) = (omega.sin(), omega.cos());
        let alpha = sin / (2.0 * band.q);
        let root = 2.0 * amplitude.sqrt() * alpha;
        let (b0, b1, b2, a0, a1, a2) = match band.kind {
            FilterKind::LowShelf => (
                amplitude * ((amplitude + 1.0) - (amplitude - 1.0) * cos + root),
                2.0 * amplitude * ((amplitude - 1.0) - (amplitude + 1.0) * cos),
                amplitude * ((amplitude + 1.0) - (amplitude - 1.0) * cos - root),
                (amplitude + 1.0) + (amplitude - 1.0) * cos + root,
                -2.0 * ((amplitude - 1.0) + (amplitude + 1.0) * cos),
                (amplitude + 1.0) + (amplitude - 1.0) * cos - root,
            ),
            FilterKind::HighShelf => (
                amplitude * ((amplitude + 1.0) + (amplitude - 1.0) * cos + root),
                -2.0 * amplitude * ((amplitude - 1.0) + (amplitude + 1.0) * cos),
                amplitude * ((amplitude + 1.0) + (amplitude - 1.0) * cos - root),
                (amplitude + 1.0) - (amplitude - 1.0) * cos + root,
                2.0 * ((amplitude - 1.0) - (amplitude + 1.0) * cos),
                (amplitude + 1.0) - (amplitude - 1.0) * cos - root,
            ),
            FilterKind::LowPass => (
                (1.0 - cos) / 2.0, 1.0 - cos, (1.0 - cos) / 2.0, 1.0 + alpha, -2.0 * cos, 1.0 - alpha,
            ),
            FilterKind::HighPass => (
                (1.0 + cos) / 2.0, -(1.0 + cos), (1.0 + cos) / 2.0, 1.0 + alpha, -2.0 * cos, 1.0 - alpha,
            ),
            FilterKind::Peaking => unreachable!(),
        };
        Self { b0: b0 / a0, b1: b1 / a0, b2: b2 / a0, a1: a1 / a0, a2: a2 / a0, ..Default::default() }
    }

    fn process(&mut self, x: f32) -> f32 {
        let y = self.b0 * x + self.b1 * self.x1 + self.b2 * self.x2
            - self.a1 * self.y1
            - self.a2 * self.y2;
        self.x2 = self.x1;
        self.x1 = x;
        self.y2 = self.y1;
        self.y1 = y;
        y
    }
}

struct ChannelEqualizer {
    bands: [Biquad; EQ_BAND_COUNT],
    sample_rate: u32,
    active: bool,
}

impl ChannelEqualizer {
    fn new(gains_db: [f32; EQ_BAND_COUNT], sample_rate: u32) -> Self {
        let mut equalizer = Self {
            bands: [Biquad::default(); EQ_BAND_COUNT],
            sample_rate,
            active: false,
        };
        equalizer.retune(gains_db);
        equalizer
    }

    /// coefficients change, filter state does not: recreating the whole filter
    /// on a slider drag would zero its history and click.
    fn retune(&mut self, gains_db: [f32; EQ_BAND_COUNT]) {
        self.active = gains_db.iter().any(|gain| gain.abs() > 0.01);
        for (index, gain) in gains_db.iter().enumerate() {
            let tuned = Biquad::peaking(EQ_FREQUENCIES[index], EQ_Q, *gain, self.sample_rate);
            let band = &mut self.bands[index];
            band.b0 = tuned.b0;
            band.b1 = tuned.b1;
            band.b2 = tuned.b2;
            band.a1 = tuned.a1;
            band.a2 = tuned.a2;
        }
    }

    fn process(&mut self, sample: f32) -> f32 {
        if !self.active {
            return sample;
        }
        let mut value = sample;
        for band in &mut self.bands {
            value = band.process(value);
        }
        value
    }
}

// mark: - resampling

/// linear interpolation. changes tempo and pitch together, which is exactly
/// the slowed or sped-up sound when pitch is not being preserved, and is the
/// pitch stage of the chain when it is.
#[derive(Default)]
struct Resampler {
    /// fractional read position within the block, carried across calls.
    position: f32,
    /// last frame of the previous block, so interpolation has somewhere to
    /// come from at a block boundary.
    carry: [f32; CHANNELS],
    primed: bool,
}

impl Resampler {
    fn process(&mut self, input: &[f32], ratio: f32) -> Vec<f32> {
        let frames = input.len() / CHANNELS;
        if frames == 0 {
            return Vec::new();
        }
        if !self.primed {
            self.carry = [input[0], input[1.min(input.len() - 1)]];
            self.primed = true;
        }

        let mut output = Vec::with_capacity((frames as f32 / ratio) as usize * CHANNELS + 4);
        let limit = frames as f32;
        while self.position < limit {
            let index = self.position.floor() as usize;
            let fraction = self.position - index as f32;
            for channel in 0..CHANNELS {
                let a = if index == 0 {
                    self.carry[channel]
                } else {
                    input[(index - 1) * CHANNELS + channel]
                };
                let b = input[index * CHANNELS + channel];
                output.push(a + (b - a) * fraction);
            }
            self.position += ratio;
        }
        self.position -= limit;

        self.carry
            .copy_from_slice(&input[(frames - 1) * CHANNELS..frames * CHANNELS]);
        output
    }
}

// mark: - time stretching

/// frame length, per channel. about 23 ms at 44.1 khz, which is long enough to
/// hold a bass period and short enough not to smear transients.
const FRAME: usize = 1_024;
const SYNTHESIS_HOP: usize = FRAME / 2;
/// how far the search may slide a frame to find a phase-aligned join.
const SEARCH: isize = 256;
/// the correlation search runs on every fourth sample, then refines. a full
/// search costs about sixteen times as much for no audible gain.
const COARSE: isize = 4;
const COMPACT_AFTER_FRAMES: usize = FRAME * 4;

/// wsola: overlap-add at a fixed output rate, taking each frame from wherever nearby it
/// lines up best with what has already been written.
struct TimeStretch {
    /// interleaved, and consumed from the front as frames are taken.
    input: Vec<f32>,
    /// the part of the last output frame not yet emitted, waiting to be
    /// overlap-added with the next one.
    tail: Vec<f32>,
    window: Vec<f32>,
    /// fractional read position, in frames, from the head of input.
    read: f64,
}

impl TimeStretch {
    fn new() -> Self {
        Self {
            input: Vec::new(),
            tail: vec![0.0; (FRAME - SYNTHESIS_HOP) * CHANNELS],
            window: (0..FRAME)
                .map(|index| {
                    let phase = TAU * index as f32 / FRAME as f32;
                    0.5 - 0.5 * phase.cos()
                })
                .collect(),
            // starts a search window in, so the very first frame has room to
            // slide backwards. at zero the search could never fit and the
            // loop below never ran at all.
            read: SEARCH as f64,
        }
    }

    fn process(&mut self, input: &[f32], stretch: f32) -> Vec<f32> {
        self.input.extend_from_slice(input);

        let analysis_hop = (SYNTHESIS_HOP as f64 / stretch as f64).max(1.0);
        let overlap = FRAME - SYNTHESIS_HOP;
        let mut output = Vec::with_capacity(input.len());

        loop {
            let centre = self.read.floor() as isize;
            // room for the whole frame, plus the search window either side.
            let last = centre + SEARCH + FRAME as isize;
            if centre - SEARCH < 0 || last as usize * CHANNELS > self.input.len() {
                break;
            }

            let start = self.best_offset(centre);
            for index in 0..overlap {
                for channel in 0..CHANNELS {
                    let sample = self.input[(start as usize + index) * CHANNELS + channel]
                        * self.window[index];
                    output.push(self.tail[index * CHANNELS + channel] + sample);
                }
            }

            // what is left of this frame becomes the tail the next one joins.
            for index in 0..overlap {
                for channel in 0..CHANNELS {
                    let source = start as usize + SYNTHESIS_HOP + index;
                    self.tail[index * CHANNELS + channel] = self.input[source * CHANNELS + channel]
                        * self.window[SYNTHESIS_HOP + index];
                }
            }

            self.read += analysis_hop;

            // drop what the search can no longer reach back to.
            let consumed = (self.read.floor() as isize - SEARCH).max(0) as usize;
            if consumed >= COMPACT_AFTER_FRAMES {
                self.input.drain(..consumed * CHANNELS);
                self.read -= consumed as f64;
            }
        }

        output
    }

    /// the frame start, within the search window, whose opening overlap best
    /// matches the tail it is about to be added to.
    fn best_offset(&self, centre: isize) -> isize {
        let overlap = FRAME - SYNTHESIS_HOP;
        let mut best = centre;
        let mut best_score = f32::NEG_INFINITY;

        let mut coarse = -SEARCH;
        while coarse <= SEARCH {
            let score = self.correlation(centre + coarse, overlap, COARSE as usize);
            if score > best_score {
                best_score = score;
                best = centre + coarse;
            }
            coarse += COARSE;
        }

        let mut fine = best - COARSE + 1;
        while fine < best + COARSE {
            if fine >= centre - SEARCH && fine <= centre + SEARCH {
                let score = self.correlation(fine, overlap, 1);
                if score > best_score {
                    best_score = score;
                    best = fine;
                }
            }
            fine += 1;
        }
        best
    }

    fn correlation(&self, start: isize, overlap: usize, step: usize) -> f32 {
        if start < 0 {
            return f32::NEG_INFINITY;
        }
        let start = start as usize;
        let mut sum = 0.0;
        let mut index = 0;
        while index < overlap {
            let offset = (start + index) * CHANNELS;
            // the left channel alone is enough to find the join, and costs
            // half of what mixing both down would.
            sum += self.input[offset] * self.tail[index * CHANNELS];
            index += step;
        }
        sum
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(frequency: f32, seconds: f32) -> Vec<f32> {
        let frames = (SAMPLE_RATE as f32 * seconds) as usize;
        (0..frames)
            .flat_map(|frame| {
                let value = (TAU * frequency * frame as f32 / SAMPLE_RATE as f32).sin() * 0.5;
                [value, value]
            })
            .collect()
    }

    /// zero crossings per second of the left channel, which is a frequency
    /// measurement that does not need an fft.
    fn crossings_per_second(samples: &[f32]) -> f32 {
        let frames = samples.len() / CHANNELS;
        if frames < 2 {
            return 0.0;
        }
        let crossings = (1..frames)
            .filter(|frame| {
                let previous = samples[(frame - 1) * CHANNELS];
                let current = samples[frame * CHANNELS];
                previous <= 0.0 && current > 0.0
            })
            .count();
        crossings as f32 * SAMPLE_RATE as f32 / frames as f32
    }

    fn settings(tempo: f32, semitones: f32, preserves_pitch: bool) -> DspSettings {
        DspSettings {
            tempo,
            pitch_semitones: semitones,
            preserves_pitch,
            ..DspSettings::default()
        }
    }

    fn rms(samples: &[f32], channel: usize) -> f32 {
        let tail = &samples[samples.len() / 2..];
        let side: Vec<f32> = tail.iter().skip(channel).step_by(CHANNELS).copied().collect();
        (side.iter().map(|value| value * value).sum::<f32>() / side.len() as f32).sqrt()
    }

    #[test]
    fn a_parametric_profile_shapes_its_bands_and_keeps_the_rest() {
        let shared = SharedDsp::new();
        let mut profile = DspSettings::default();
        // AutoEq-style: a bass shelf, a cut in the presence region, its preamp
        profile.parametric[0] = ParametricBand { kind: FilterKind::LowShelf, frequency: 105.0, gain_db: 6.0, q: 0.7 };
        profile.parametric[1] = ParametricBand { kind: FilterKind::Peaking, frequency: 3_000.0, gain_db: -6.0, q: 1.0 };
        profile.parametric[2] = ParametricBand { kind: FilterKind::Peaking, frequency: f32::NAN, gain_db: 3.0, q: 1.0 };
        profile.parametric_count = 3;
        profile.parametric_preamp_db = -6.0;
        shared.set(profile);
        assert_eq!(shared.get().parametric_count, 2, "a broken band is left out");
        let mut processor = DspProcessor::new(shared, SAMPLE_RATE, NUM_CHANNELS as u16);
        let bass = processor.process(tone(40.0, 1.0));
        let presence = processor.process(tone(3_000.0, 1.0));
        let middle = processor.process(tone(800.0, 1.0));
        let db = |samples: &[f32]| 20.0 * (rms(samples, 0) / (0.5 / 2f32.sqrt())).log10();
        assert!((db(&bass) - 0.0).abs() < 0.7, "bass {}", db(&bass));
        assert!((db(&presence) + 12.0).abs() < 0.7, "presence {}", db(&presence));
        assert!((db(&middle) + 6.0).abs() < 1.0, "middle {}", db(&middle));
    }

    #[test]
    fn the_channel_mix_balances_swaps_and_folds_to_mono() {
        let shared = SharedDsp::new();
        let left_only = |seconds: f32| -> Vec<f32> {
            tone(500.0, seconds).chunks(2).flat_map(|frame| [frame[0], 0.0]).collect()
        };
        let mut processor = DspProcessor::new(shared.clone(), SAMPLE_RATE, NUM_CHANNELS as u16);
        let mut mix = DspSettings::default();
        mix.channels.swap = true;
        shared.set(mix);
        let swapped = processor.process(left_only(0.5));
        assert!(rms(&swapped, 0) < 1e-6 && rms(&swapped, 1) > 0.3);

        mix.channels = ChannelMix { mono: true, ..ChannelMix::default() };
        shared.set(mix);
        let mono = processor.process(left_only(0.5));
        assert!((rms(&mono, 0) - rms(&mono, 1)).abs() < 1e-6 && (rms(&mono, 0) - 0.1768).abs() < 1e-3);

        mix.channels = ChannelMix { balance: 0.5, ..ChannelMix::default() };
        shared.set(mix);
        let balanced = processor.process(tone(500.0, 0.5));
        assert!((rms(&balanced, 0) / rms(&balanced, 1) - 0.5).abs() < 1e-3);

        mix.channels = ChannelMix { crossfeed: Some(CrossfeedLevel::Default), ..ChannelMix::default() };
        shared.set(mix);
        let fed = processor.process(left_only(0.5));
        assert!(rms(&fed, 1) > 0.02, "the right ear hears some of the left");
    }

    #[test]
    fn a_flat_chain_returns_the_audio_untouched() {
        let shared = SharedDsp::new();
        let mut processor = DspProcessor::new(shared, SAMPLE_RATE, NUM_CHANNELS as u16);
        let input = tone(440.0, 0.2);
        assert_eq!(processor.process(input.clone()), input);
    }

    #[test]
    fn preamp_gain_scales_the_whole_spectrum_before_the_equalizer() {
        let shared = SharedDsp::new();
        shared.set(DspSettings {
            preamp_db: 6.0,
            ..DspSettings::default()
        });
        let mut processor = DspProcessor::new(shared, SAMPLE_RATE, NUM_CHANNELS as u16);

        let input = tone(440.0, 0.1);
        let output = processor.process(input.clone());
        let expected_factor = 10.0f32.powf(6.0 / 20.0);
        for (in_sample, out_sample) in input.iter().zip(&output) {
            assert!((out_sample - in_sample * expected_factor).abs() < 1e-5);
        }

        let mut live = input.clone();
        processor.equalize(&mut live);
        for (in_sample, out_sample) in input.iter().zip(&live) {
            assert!((out_sample - in_sample * expected_factor).abs() < 1e-5);
        }
    }

    #[test]
    fn live_eq_uses_its_input_rate_and_keeps_mono_filter_state() {
        let shared = SharedDsp::new();
        let mut gains_db = [0.0; EQ_BAND_COUNT];
        gains_db[5] = 12.0;
        shared.set(DspSettings {
            gains_db,
            ..DspSettings::default()
        });

        let rate = 96_000;
        let signal: Vec<f32> = (0..rate / 10)
            .map(|frame| (TAU * 15_000.0 * frame as f32 / rate as f32).sin() * 0.1)
            .collect();
        let mut boosted = signal.clone();
        DspProcessor::new(shared.clone(), rate, 1).equalize(&mut boosted);
        let peak = boosted
            .iter()
            .copied()
            .fold(0.0_f32, |peak, sample| peak.max(sample.abs()));
        assert!((0.37..0.41).contains(&peak), "unexpected peak {peak}");

        let mut below_nyquist = signal.clone();
        DspProcessor::new(shared, 24_000, 1).equalize(&mut below_nyquist);
        assert_eq!(below_nyquist, signal);
    }

    #[test]
    fn halving_the_tempo_doubles_the_length_and_keeps_the_pitch() {
        let shared = SharedDsp::new();
        shared.set(settings(0.5, 0.0, true));
        let mut processor = DspProcessor::new(shared, SAMPLE_RATE, NUM_CHANNELS as u16);

        let mut output = Vec::new();
        for _ in 0..40 {
            output.extend(processor.process(tone(440.0, 0.05)));
        }

        let input_frames = 40 * (SAMPLE_RATE as f32 * 0.05) as usize;
        let ratio = (output.len() / CHANNELS) as f32 / input_frames as f32;
        assert!(
            (ratio - 2.0).abs() < 0.08,
            "expected roughly twice the frames, got {ratio}x"
        );

        let frequency = crossings_per_second(&output);
        assert!(
            (frequency - 440.0).abs() < 20.0,
            "pitch should not move when only the tempo does, measured {frequency} Hz"
        );
    }

    #[test]
    fn letting_pitch_follow_the_tempo_lowers_the_tone() {
        let shared = SharedDsp::new();
        shared.set(settings(0.5, 0.0, false));
        let mut processor = DspProcessor::new(shared, SAMPLE_RATE, NUM_CHANNELS as u16);

        let mut output = Vec::new();
        for _ in 0..20 {
            output.extend(processor.process(tone(440.0, 0.05)));
        }

        let frequency = crossings_per_second(&output);
        assert!(
            (frequency - 220.0).abs() < 10.0,
            "half speed should halve the frequency, measured {frequency} Hz"
        );
    }

    #[test]
    fn an_octave_of_pitch_doubles_the_frequency_and_keeps_the_length() {
        let shared = SharedDsp::new();
        shared.set(settings(1.0, 12.0, true));
        let mut processor = DspProcessor::new(shared, SAMPLE_RATE, NUM_CHANNELS as u16);

        let mut output = Vec::new();
        for _ in 0..40 {
            output.extend(processor.process(tone(440.0, 0.05)));
        }

        let input_frames = 40 * (SAMPLE_RATE as f32 * 0.05) as usize;
        let ratio = (output.len() / CHANNELS) as f32 / input_frames as f32;
        assert!(
            (ratio - 1.0).abs() < 0.08,
            "the track should still take as long, got {ratio}x"
        );

        let frequency = crossings_per_second(&output);
        assert!(
            (frequency - 880.0).abs() < 40.0,
            "an octave up should double the frequency, measured {frequency} Hz"
        );
    }

    #[test]
    fn a_boosted_band_grows_and_leaves_the_others_alone() {
        let shared = SharedDsp::new();
        let mut boosted = DspSettings::default();
        boosted.gains_db[0] = 12.0;
        shared.set(boosted);
        let mut processor = DspProcessor::new(shared, SAMPLE_RATE, NUM_CHANNELS as u16);

        let bass = processor.process(tone(EQ_FREQUENCIES[0], 0.5));
        let mut flat = DspProcessor::new(SharedDsp::new(), SAMPLE_RATE, NUM_CHANNELS as u16);
        let air = processor.process(tone(EQ_FREQUENCIES[5], 0.5));
        let air_reference = flat.process(tone(EQ_FREQUENCIES[5], 0.5));

        // compare the settled half, past the filter's own start-up.
        let energy = |samples: &[f32]| -> f32 {
            let half = samples.len() / 2;
            samples[half..]
                .iter()
                .map(|value| value * value)
                .sum::<f32>()
                / (samples.len() - half) as f32
        };

        assert!(
            energy(&bass) > energy(&air) * 4.0,
            "a 12 dB boost at {} Hz should stand well above an untouched band",
            EQ_FREQUENCIES[0]
        );
        assert!(
            (energy(&air) - energy(&air_reference)).abs() < energy(&air_reference) * 0.25,
            "a band nobody touched should come out roughly as it went in"
        );
    }

    #[test]
    fn settings_are_clamped_to_something_playable() {
        let wild = DspSettings {
            gains_db: [40.0; EQ_BAND_COUNT],
            preamp_db: 50.0,
            tempo: 12.0,
            pitch_semitones: f32::NAN,
            preserves_pitch: true,
            ..DspSettings::default()
        }
        .sanitized();

        assert_eq!(wild.gains_db[0], MAX_GAIN_DB);
        assert_eq!(wild.preamp_db, MAX_GAIN_DB);
        assert_eq!(wild.tempo, 2.0);
        assert_eq!(wild.pitch_semitones, 0.0);
    }
}
