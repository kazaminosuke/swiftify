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

//! A song's waveform and tempo, worked out from the samples it decodes to.
//!
//! Each 50 ms gets its loudness for the waveform seek bar. Each 10 ms gets
//! the spectral flux (how much louder each band became since the last 10 ms),
//! and the autocorrelation of that, weighted toward 120 BPM, gives the tempo.
//! The weighting follows librosa's tempo estimate (ISC licence; an idea, not
//! its code). A local file is read through in the background as it starts; a
//! stream is followed as it plays, so its waveform fills in as it is heard.

use std::{
    f32::consts::TAU,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use rustfft::{Fft, FftPlanner, num_complex::Complex};

/// the length of one waveform bar
pub(crate) const BUCKET_MS: u64 = 50;
/// the step of the tempo's onset curve
pub(crate) const HOP_SECONDS: f64 = 0.01;
/// at most this long a song is analysed: three hours
const LONGEST_MS: u64 = 3 * 60 * 60 * 1000;
/// the quietest a bar can show, below full scale
const FLOOR_DB: f32 = -48.0;
/// a bar louder than this is sound and not silence: -42 dB
const HEARD: u8 = 32;
/// the tempi the estimate chooses among
const SLOWEST_BPM: f64 = 50.0;
const FASTEST_BPM: f64 = 220.0;
/// how much the spectral flux must vary, as a standard deviation, to hold a beat
const MIN_FLUX_SPREAD: f64 = 0.2;
/// the highest frequency of a bass drum, in Hz
const BASS_HZ: f64 = 180.0;
/// at least this much of the song, heard in one go, before a tempo is given
const SHORTEST_TEMPO_SECONDS: f64 = 15.0;

#[derive(Default)]
struct TrackAnalysis {
    generation: u64,
    /// loudness per bar, 1–255; 0 for a bar not heard yet
    peaks: Vec<u8>,
    /// spectral flux per hop; NaN for a hop not heard yet
    flux: Vec<f32>,
    /// the same of the bass alone, where a drum marks the beat
    bass: Vec<f32>,
    /// the tempo once worked out from the whole song
    settled_bpm: Option<Option<f64>>,
    /// every bar heard
    complete: bool,
}

/// what the waveform and tempo of the song playing are, shared between the
/// thread decoding it and whoever asks
#[derive(Clone, Default)]
pub(crate) struct SharedAnalysis {
    state: Arc<Mutex<TrackAnalysis>>,
    waveform: Arc<AtomicBool>,
    tempo: Arc<AtomicBool>,
}

/// the song's waveform and tempo as they stand
pub(crate) struct AnalysisSnapshot {
    pub(crate) generation: u64,
    pub(crate) peaks: Vec<u8>,
    pub(crate) bpm: Option<f64>,
    /// every bar is known
    pub(crate) complete: bool,
    /// and the whole of the song went into its tempo
    pub(crate) tempo_complete: bool,
}

impl SharedAnalysis {
    /// what songs are looked through for; true if that is now more than before
    pub(crate) fn set_wanted(&self, waveform: bool, tempo: bool) -> bool {
        let had_waveform = self.waveform.swap(waveform, Ordering::Relaxed);
        let had_tempo = self.tempo.swap(tempo, Ordering::Relaxed);
        (waveform && !had_waveform) || (tempo && !had_tempo)
    }

    /// either the waveform or the tempo is wanted
    pub(crate) fn is_enabled(&self) -> bool {
        self.waveform.load(Ordering::Relaxed) || self.wants_tempo()
    }

    fn wants_tempo(&self) -> bool {
        self.tempo.load(Ordering::Relaxed)
    }

    /// a new song begins: what is known of the last one goes. Its number
    /// tells the taps of the song before, still fading out, to stop
    pub(crate) fn begin(&self, duration_ms: u64) -> u64 {
        let mut state = self
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let generation = state.generation.wrapping_add(1);
        let duration_ms = duration_ms.min(LONGEST_MS);
        *state = TrackAnalysis {
            generation,
            peaks: vec![0; duration_ms.div_ceil(BUCKET_MS) as usize],
            flux: vec![f32::NAN; (duration_ms as f64 / 1000.0 / HOP_SECONDS).ceil() as usize],
            bass: vec![f32::NAN; (duration_ms as f64 / 1000.0 / HOP_SECONDS).ceil() as usize],
            settled_bpm: None,
            complete: false,
        };
        generation
    }

    /// a tap for the samples of song `generation` from `offset` on, at `rate`
    pub(crate) fn tap(&self, generation: u64, rate: u32, offset: Duration) -> AnalysisTap {
        AnalysisTap::new(self.clone(), generation, rate, offset)
    }

    pub(crate) fn snapshot(&self) -> AnalysisSnapshot {
        let mut state = self
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let complete = state.complete;
        let missing = state.flux.iter().filter(|flux| flux.is_nan()).count();
        let tempo_complete = self.wants_tempo() && complete && missing * 50 <= state.flux.len();
        let bpm = match state.settled_bpm {
            _ if !self.wants_tempo() => None,
            Some(bpm) => bpm,
            None => {
                let bpm = estimate_bpm(&state.flux);
                // once the whole song is known, it is worked out only once
                if tempo_complete {
                    state.settled_bpm = Some(bpm);
                }
                bpm
            }
        };
        AnalysisSnapshot {
            generation: state.generation,
            peaks: state.peaks.clone(),
            bpm,
            complete,
            tempo_complete,
        }
    }

    /// reads a local file through to its end, on a thread of its own
    pub(crate) fn analyse_file(&self, generation: u64, path: std::path::PathBuf) {
        let shared = self.clone();
        let _ = std::thread::Builder::new()
            .name("swiftify-analysis".to_owned())
            .spawn(move || {
                use rodio::Source;
                let Ok(decoder) = swiftify_native_audio::decode::open_file(&path) else {
                    return;
                };
                let channels = usize::from(decoder.channels().max(1));
                let rate = decoder.sample_rate();
                let mut tap = shared.tap(generation, rate, Duration::ZERO);
                let mut block = Vec::with_capacity(8_192);
                let mut samples = decoder.into_iter();
                loop {
                    block.clear();
                    for _ in 0..4_096 {
                        let Some(first) = samples.next() else { break };
                        let mut sum = first;
                        for _ in 1..channels {
                            sum += samples.next().unwrap_or(0.0);
                        }
                        let mono = sum / channels as f32;
                        block.extend([mono, mono]);
                    }
                    if block.is_empty() || !tap.push(&block) {
                        break;
                    }
                }
                tap.finish(true);
            });
    }

    fn publish(&self, tap: &mut AnalysisTap, wait: bool) -> bool {
        let mut state = if wait {
            self.state
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
        } else {
            // the decoding thread doesn't wait on whoever is reading
            match self.state.try_lock() {
                Ok(state) => state,
                Err(std::sync::TryLockError::Poisoned(poisoned)) => poisoned.into_inner(),
                Err(std::sync::TryLockError::WouldBlock) => return true,
            }
        };
        if state.generation != tap.generation {
            return false;
        }
        for (index, peak) in tap.pending_peaks.drain(..) {
            if let Some(slot) = state.peaks.get_mut(index) {
                *slot = peak;
            }
        }
        if !state.complete && !state.peaks.is_empty() {
            state.complete = state.peaks.iter().all(|&peak| peak > 0);
        }
        for (index, flux, bass) in tap.pending_flux.drain(..) {
            if let Some(slot) = state.flux.get_mut(index) {
                *slot = flux;
            }
            if let Some(slot) = state.bass.get_mut(index) {
                *slot = bass;
            }
        }
        true
    }

    /// how suddenly the sound rose, all of it and its bass, in each hop of a
    /// part of the song, in seconds; and where the part begins
    pub(crate) fn onsets(&self, from: f64, to: f64) -> (f64, Vec<f32>, Vec<f32>) {
        let state = self
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let hop = |seconds: f64| ((seconds.max(0.0) / HOP_SECONDS) as usize).min(state.flux.len());
        let (from, to) = (hop(from), hop(to).max(hop(from)));
        (from as f64 * HOP_SECONDS, state.flux[from..to].to_vec(), state.bass[from..to].to_vec())
    }

    /// where the song is first heard, in seconds
    pub(crate) fn first_sound(&self) -> f64 {
        let state = self
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let first = state.peaks.iter().position(|&peak| peak > HEARD).unwrap_or(0);
        first as f64 * BUCKET_MS as f64 / 1000.0
    }

    /// where a song known to its end is last heard, in ms: the quiet its
    /// recording ends in is not part of it
    pub(crate) fn last_sound_ms(&self) -> Option<u64> {
        let state = self
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if !state.complete {
            return None;
        }
        // half of what it usually is, as the bars show it: 24 dB
        let mut levels = state.peaks.clone();
        levels.sort_unstable();
        let usual = *levels.get(levels.len() * 3 / 4)?;
        let last = state.peaks.iter().rposition(|&peak| peak > HEARD.max(usual / 2))?;
        Some((last as u64 + 1) * BUCKET_MS)
    }
}

/// follows the samples one song decodes to, from where it started
pub(crate) struct AnalysisTap {
    shared: SharedAnalysis,
    generation: u64,
    /// the frame of the song next pushed
    frame: u64,
    bucket_frames: f64,
    hop_frames: f64,
    bucket: Option<usize>,
    bucket_energy: f64,
    bucket_count: u32,
    hop: Option<usize>,
    window: Vec<f32>,
    ring: Vec<f32>,
    ring_at: usize,
    fft: Arc<dyn Fft<f32>>,
    spectrum: Vec<Complex<f32>>,
    previous: Option<Vec<f32>>,
    pending_peaks: Vec<(usize, u8)>,
    pending_flux: Vec<(usize, f32, f32)>,
    /// how many of the spectrum's bins are bass
    bass_bins: usize,
    alive: bool,
}

impl AnalysisTap {
    fn new(shared: SharedAnalysis, generation: u64, rate: u32, offset: Duration) -> Self {
        let rate = f64::from(rate.max(1));
        let hop_frames = rate * HOP_SECONDS;
        // two hops of samples, rounded up to a power of two: 1024 at 44.1 and 48 kHz
        let size = ((hop_frames * 2.0).ceil() as usize)
            .next_power_of_two()
            .max(64);
        Self {
            shared,
            generation,
            frame: (offset.as_secs_f64() * rate).round() as u64,
            bucket_frames: rate * BUCKET_MS as f64 / 1000.0,
            hop_frames,
            bucket: None,
            bucket_energy: 0.0,
            bucket_count: 0,
            hop: None,
            window: (0..size)
                .map(|at| 0.5 - 0.5 * (TAU * at as f32 / size as f32).cos())
                .collect(),
            ring: vec![0.0; size],
            ring_at: 0,
            fft: FftPlanner::new().plan_fft_forward(size),
            spectrum: vec![Complex::default(); size],
            previous: None,
            pending_peaks: Vec::new(),
            pending_flux: Vec::new(),
            bass_bins: ((BASS_HZ * size as f64 / rate).round() as usize).max(1),
            alive: true,
        }
    }

    /// interleaved stereo samples, in the song's order; false once another
    /// song has begun and nothing more is wanted
    pub(crate) fn push(&mut self, stereo: &[f32]) -> bool {
        if !self.alive {
            return false;
        }
        for pair in stereo.chunks_exact(2) {
            let mono = (pair[0] + pair[1]) * 0.5;
            let bucket = (self.frame as f64 / self.bucket_frames) as usize;
            // past the longest a song is analysed, nothing more is kept, so
            // a file is read no further
            if bucket >= (LONGEST_MS / BUCKET_MS) as usize {
                self.close_bucket();
                let shared = self.shared.clone();
                shared.publish(self, true);
                self.alive = false;
                return false;
            }
            if self.bucket != Some(bucket) {
                self.close_bucket();
                self.bucket = Some(bucket);
            }
            self.bucket_energy += f64::from(mono * mono);
            self.bucket_count += 1;
            self.ring[self.ring_at] = mono;
            self.ring_at = (self.ring_at + 1) % self.ring.len();
            let hop = (self.frame as f64 / self.hop_frames) as usize;
            if self.hop != Some(hop) {
                // the tempo takes most of the work, so none is done unasked
                if self.hop.is_some_and(|last| last + 1 == hop) && self.shared.wants_tempo() {
                    self.close_hop(hop);
                } else {
                    // a fresh start, after a seek: no frame before to compare with
                    self.previous = None;
                }
                self.hop = Some(hop);
            }
            self.frame += 1;
        }
        if self.pending_peaks.len() >= 10 {
            let shared = self.shared.clone();
            self.alive = shared.publish(self, false);
        }
        self.alive
    }

    /// what is left goes in. Reaching the song's end, what its container
    /// said of the length but no sample came for is dropped
    pub(crate) fn finish(&mut self, reached_end: bool) {
        if !self.alive {
            return;
        }
        self.close_bucket();
        let shared = self.shared.clone();
        if shared.publish(self, true) && reached_end {
            let mut state = self
                .shared
                .state
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            if state.generation == self.generation {
                let heard = self.bucket.map_or(0, |bucket| bucket + 1);
                state.peaks.truncate(heard.max(1));
                state.flux.truncate(self.hop.map_or(0, |hop| hop + 1));
                state.complete = state.peaks.iter().all(|&peak| peak > 0);
            }
        }
        self.alive = false;
    }

    fn close_bucket(&mut self) {
        let Some(bucket) = self.bucket else { return };
        if self.bucket_count == 0 {
            return;
        }
        let rms = (self.bucket_energy / f64::from(self.bucket_count)).sqrt() as f32;
        let db = 20.0 * rms.max(1e-6).log10();
        let level = ((db - FLOOR_DB) / -FLOOR_DB).clamp(0.0, 1.0);
        self.pending_peaks
            .push((bucket, 1 + (level * 254.0).round() as u8));
        self.bucket_energy = 0.0;
        self.bucket_count = 0;
    }

    fn close_hop(&mut self, hop: usize) {
        let size = self.ring.len();
        for at in 0..size {
            let sample = self.ring[(self.ring_at + at) % size];
            self.spectrum[at] = Complex::new(sample * self.window[at], 0.0);
        }
        self.fft.process(&mut self.spectrum);
        // a full-scale sine comes to about 1 in its bin; compressed so a
        // kick's rise counts and a steady tone's leakage barely does
        let scale = 4.0 / size as f32;
        let magnitudes: Vec<f32> = self.spectrum[1..size / 2]
            .iter()
            .map(|bin| (1.0 + 100.0 * bin.norm() * scale).ln())
            .collect();
        if let Some(previous) = &self.previous {
            let rise = |from: usize, to: usize| {
                magnitudes[from..to]
                    .iter()
                    .zip(&previous[from..to])
                    .map(|(now, before)| (now - before).max(0.0))
                    .sum::<f32>()
            };
            let bass = rise(0, self.bass_bins.min(magnitudes.len()));
            let rest = rise(self.bass_bins.min(magnitudes.len()), magnitudes.len());
            self.pending_flux.push((hop, bass + rest, bass));
        }
        self.previous = Some(magnitudes);
    }
}

/// the longest run of hops heard one after another
pub(crate) fn longest_run(flux: &[f32]) -> std::ops::Range<usize> {
    let (mut best, mut start) = ((0, 0), None);
    for (at, value) in flux.iter().enumerate() {
        match (value.is_finite(), start) {
            (true, None) => start = Some(at),
            (false, Some(from)) => {
                if at - from > best.1 - best.0 {
                    best = (from, at);
                }
                start = None;
            }
            _ => {}
        }
    }
    if let Some(from) = start
        && flux.len() - from > best.1 - best.0
    {
        best = (from, flux.len());
    }
    best.0..best.1
}

/// the tempo of the longest stretch heard in one go, in beats a minute
pub(crate) fn estimate_bpm(flux: &[f32]) -> Option<f64> {
    let run = &flux[longest_run(flux)];
    if (run.len() as f64) * HOP_SECONDS < SHORTEST_TEMPO_SECONDS {
        return None;
    }
    let mean = run.iter().map(|&value| f64::from(value)).sum::<f64>() / run.len() as f64;
    let onset: Vec<f64> = run.iter().map(|&value| f64::from(value) - mean).collect();
    let energy = onset.iter().map(|value| value * value).sum::<f64>() / onset.len() as f64;
    // a steady tone still wavers a little from one window to the next, and
    // that wavering repeats: too little change to be a beat
    if energy.sqrt() < MIN_FLUX_SPREAD {
        return None;
    }
    let shortest = (60.0 / FASTEST_BPM / HOP_SECONDS).floor() as usize;
    let longest = (60.0 / SLOWEST_BPM / HOP_SECONDS).ceil() as usize;
    let correlation = |lag: usize| -> f64 {
        let pairs = onset.len().saturating_sub(lag);
        if pairs == 0 {
            return 0.0;
        }
        onset[..pairs]
            .iter()
            .zip(&onset[lag..])
            .map(|(a, b)| a * b)
            .sum::<f64>()
            / pairs as f64
            / energy
    };
    let correlations: Vec<f64> = (shortest - 1..=longest + 1).map(correlation).collect();
    let at = |lag: usize| correlations[lag + 1 - shortest];
    let (mut lag, score) = (shortest..=longest)
        .map(|lag| {
            let bpm = 60.0 / (lag as f64 * HOP_SECONDS);
            // a log-normal leaning toward 120 BPM, an octave wide
            let prior = (-0.5 * (bpm / 120.0).log2().powi(2)).exp();
            (lag, at(lag) * prior)
        })
        .max_by(|a, b| a.1.total_cmp(&b.1))?;
    // too weak a beat to name a tempo
    if score < 0.05 {
        return None;
    }
    // the leaning may have moved it off the top of its peak
    while lag > shortest && at(lag - 1) > at(lag) {
        lag -= 1;
    }
    while lag < longest && at(lag + 1) > at(lag) {
        lag += 1;
    }
    // between the hops, by the parabola through the peak and its neighbours
    let (before, peak, after) = (at(lag - 1), at(lag), at(lag + 1));
    let bend = before - 2.0 * peak + after;
    let shift = if bend.abs() > f64::EPSILON {
        (0.5 * (before - after) / bend).clamp(-0.5, 0.5)
    } else {
        0.0
    };
    Some(60.0 / ((lag as f64 + shift) * HOP_SECONDS))
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: u32 = 44_100;

    /// a kick every beat over a quiet hum
    fn beats(bpm: f64, seconds: f64) -> Vec<f32> {
        let frames = (seconds * f64::from(RATE)) as usize;
        let period = 60.0 / bpm * f64::from(RATE);
        let mut out = Vec::with_capacity(frames * 2);
        for frame in 0..frames {
            let since = (frame as f64 % period) / f64::from(RATE);
            let kick = (-since * 30.0).exp() * (TAU as f64 * 60.0 * since).sin();
            let hum = 0.05 * (TAU as f64 * 220.0 * frame as f64 / f64::from(RATE)).sin();
            let sample = (0.8 * kick + hum) as f32;
            out.extend([sample, sample]);
        }
        out
    }

    fn analyse(samples: &[f32], seconds: f64) -> AnalysisSnapshot {
        let shared = SharedAnalysis::default();
        shared.set_wanted(true, true);
        let generation = shared.begin((seconds * 1000.0) as u64);
        let mut tap = shared.tap(generation, RATE, Duration::ZERO);
        for block in samples.chunks(8_192) {
            assert!(tap.push(block));
        }
        tap.finish(true);
        shared.snapshot()
    }

    /// how long five minutes take to analyse, decoding aside:
    /// `cargo test --release --lib analysis_speed -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn analysis_speed() {
        let samples = beats(128.0, 300.0);
        let started = std::time::Instant::now();
        let snapshot = analyse(&samples, 300.0);
        eprintln!(
            "300 s analysed in {:?}, {:.1} BPM, {} bars",
            started.elapsed(),
            snapshot.bpm.unwrap_or(0.0),
            snapshot.peaks.len()
        );
    }

    #[test]
    fn the_tempo_of_a_steady_beat_is_found() {
        // (a beat as fast as 174 may come out as half that, as it does in other
        // tools: the leaning toward 120 decides between the two)
        for bpm in [128.0, 90.0, 140.0, 75.0] {
            let found = analyse(&beats(bpm, 30.0), 30.0).bpm.expect("a tempo");
            assert!((found - bpm).abs() < 1.0, "{bpm} BPM came out as {found}");
        }
    }

    #[test]
    fn no_tempo_is_named_for_a_hum_or_too_short_a_stretch() {
        let hum: Vec<f32> = (0..30 * RATE as usize)
            .flat_map(|frame| {
                let sample = 0.3 * (TAU * 220.0 * frame as f32 / RATE as f32).sin();
                [sample, sample]
            })
            .collect();
        assert_eq!(analyse(&hum, 30.0).bpm, None);
        assert_eq!(analyse(&beats(120.0, 10.0), 10.0).bpm, None);
    }

    #[test]
    fn the_tempo_is_worked_out_only_when_wanted() {
        let shared = SharedAnalysis::default();
        assert!(!shared.is_enabled());
        assert!(shared.set_wanted(true, false));
        assert!(shared.is_enabled());
        let generation = shared.begin(40_000);
        let mut tap = shared.tap(generation, RATE, Duration::ZERO);
        let samples = beats(128.0, 40.0);
        let (start, rest) = samples.split_at(samples.len() / 2);
        assert!(tap.push(start));
        assert!(shared.state.lock().unwrap().flux.iter().all(|flux| flux.is_nan()));
        let snapshot = shared.snapshot();
        assert!(snapshot.bpm.is_none() && !snapshot.tempo_complete);
        // turned on half way, it goes by what comes after
        assert!(shared.set_wanted(true, true));
        assert!(!shared.set_wanted(true, true));
        assert!(tap.push(rest));
        tap.finish(true);
        let snapshot = shared.snapshot();
        assert!(snapshot.complete);
        assert!((snapshot.bpm.expect("a tempo") - 128.0).abs() < 1.0);
        assert!(!snapshot.tempo_complete, "only half of the song went into it");
        // and off again, it is not told, though the waveform may be unwanted too
        assert!(!shared.set_wanted(false, false));
        assert!(shared.snapshot().bpm.is_none());
        // the tempo alone still counts as something to do
        assert!(shared.set_wanted(false, true));
        assert!(shared.is_enabled());
    }

    #[test]
    fn the_waveform_has_a_bar_every_fifty_ms_and_quiet_shows_low() {
        // a second of silence, then a second of tone
        let mut samples = vec![0.0; 2 * RATE as usize];
        samples.extend((0..RATE as usize).flat_map(|frame| {
            let sample = 0.7 * (TAU * 440.0 * frame as f32 / RATE as f32).sin();
            [sample, sample]
        }));
        // the container says a little more than there is
        let snapshot = analyse(&samples, 2.2);
        assert!(snapshot.complete);
        assert_eq!(snapshot.peaks.len(), 40);
        assert!(snapshot.peaks[..20].iter().all(|&peak| peak == 1));
        // a 0.7 sine is about -6 dBFS: seven eighths up the bar
        assert!(
            snapshot.peaks[21..]
                .iter()
                .all(|&peak| (215..=230).contains(&peak)),
            "{:?}",
            snapshot.peaks
        );
    }

    #[test]
    fn a_stream_fills_in_where_it_was_heard_and_a_new_song_stops_the_old_tap() {
        let shared = SharedAnalysis::default();
        let generation = shared.begin(10_000);
        // started at four seconds, as after a seek
        let mut tap = shared.tap(generation, RATE, Duration::from_secs(4));
        assert!(tap.push(&beats(120.0, 1.0)));
        tap.finish(false);
        let snapshot = shared.snapshot();
        assert!(!snapshot.complete);
        assert_eq!(snapshot.peaks.len(), 200);
        assert!(snapshot.peaks[..80].iter().all(|&peak| peak == 0));
        assert!(snapshot.peaks[80..100].iter().all(|&peak| peak > 0));
        assert!(snapshot.peaks[100..].iter().all(|&peak| peak == 0));

        let mut old = shared.tap(generation, RATE, Duration::ZERO);
        let next = shared.begin(5_000);
        assert_ne!(next, generation);
        let mut pushed = true;
        for _ in 0..20 {
            pushed = old.push(&beats(120.0, 0.1));
        }
        assert!(!pushed);
        assert!(shared.snapshot().peaks.iter().all(|&peak| peak == 0));
    }
}
