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

//! Automix: one song taken over by the next in step with its beat.
//!
//! How a song opens is listened to while the one before it still plays. When
//! the time comes, the beats of both are known, and if their tempi are close
//! the new song starts a moment later, so that its beats fall on the old one's,
//! plays at the old one's tempo while both are heard, and then eases into its
//! own.

use std::sync::{
    Arc, Mutex, PoisonError,
    atomic::{AtomicBool, Ordering},
};
use std::time::Duration;

use rodio::Source;
use swiftify_native_audio::media::MediaCancellation;

use crate::analysis::{HOP_SECONDS, SharedAnalysis, estimate_bpm, longest_run};
use crate::file_playback::PlaybackMedia;

/// how much of a song's opening is listened to
const OPENING_SECONDS: f64 = 24.0;
/// and how much of what plays before the next song
const ENDING_SECONDS: f64 = 40.0;
/// tempi further apart than this are left apart
const FURTHEST: f64 = 0.08;
/// how far, in standard deviations, beats stand out from what is between
/// them, at least
const LEAST_CLEAR: f64 = 0.8;
/// silence at a song's start longer than this is left out
const LONGEST_SILENCE: f64 = 0.4;

/// where beats fall in a song, in seconds
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) struct Beats {
    pub(crate) first: f64,
    pub(crate) period: f64,
}

/// how a song opens
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) struct Opening {
    /// where it is first heard, in seconds
    sound: f64,
    beats: Option<Beats>,
}

/// how one song takes over from another
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) struct Entry {
    /// where in the recording it starts
    pub(crate) from: Duration,
    /// how much faster it plays at first than it will
    pub(crate) rate: f64,
    pub(crate) beats: Option<Meeting>,
}

/// the beats two songs meet on
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) struct Meeting {
    /// the outgoing song's, in its own time
    pub(crate) outgoing: Beats,
    /// how fast the outgoing song plays
    pub(crate) tempo: f64,
    /// how long after it starts the new song's first beat is heard
    pub(crate) lead: f64,
}

impl Meeting {
    /// how long the new song has to wait, with the old one at `position`
    pub(crate) fn wait(&self, position: Duration) -> Duration {
        let next = (self.outgoing.first - position.as_secs_f64()) / self.tempo;
        Duration::from_secs_f64((next - self.lead).rem_euclid(self.beat()))
    }

    /// how long a beat is heard for
    pub(crate) fn beat(&self) -> f64 {
        self.outgoing.period / self.tempo
    }
}

#[derive(Clone, Default)]
pub(crate) struct Automix {
    wanted: Arc<AtomicBool>,
    /// how the song that comes next opens
    next: Arc<Mutex<Option<(String, Opening)>>>,
}

impl Automix {
    pub(crate) fn set_wanted(&self, wanted: bool) {
        self.wanted.store(wanted, Ordering::Relaxed);
    }

    pub(crate) fn is_wanted(&self) -> bool {
        self.wanted.load(Ordering::Relaxed)
    }

    /// hears how the song called `name` opens, for when it comes
    pub(crate) fn listen(&self, name: &str, media: &PlaybackMedia, cancellation: &MediaCancellation) {
        if !self.is_wanted() || self.opening(name).is_some() {
            return;
        }
        if let Some(opening) = hear(media, cancellation) {
            *self.next.lock().unwrap_or_else(PoisonError::into_inner) = Some((name.to_owned(), opening));
        }
    }

    fn opening(&self, name: &str) -> Option<Opening> {
        let next = self.next.lock().unwrap_or_else(PoisonError::into_inner);
        next.as_ref().filter(|(known, _)| known == name).map(|(_, opening)| *opening)
    }

    /// how the song called `name` takes over from the one `playing` describes,
    /// at `position` and `tempo`
    pub(crate) fn entry(&self, name: &str, playing: &SharedAnalysis, position: f64, tempo: f64) -> Option<Entry> {
        if !self.is_wanted() {
            return None;
        }
        let opening = self.opening(name)?;
        let from = if opening.sound > LONGEST_SILENCE { opening.sound - 0.05 } else { 0.0 };
        // a file is known beyond what has been heard of it, and what comes
        // is what the beats are wanted for
        let (start, flux, bass) = playing.onsets(position - ENDING_SECONDS, position + 10.0);
        let meeting = opening.beats
            .zip(find_beats(&flux, &bass))
            .and_then(|(incoming, outgoing)| {
                let rate = rate(outgoing.period, incoming.period)?;
                let first = (incoming.first - from).rem_euclid(incoming.period);
                Some((rate, Meeting {
                    outgoing: Beats { first: start + outgoing.first, ..outgoing },
                    tempo,
                    lead: first / (rate * tempo),
                }))
            });
        Some(Entry {
            from: Duration::from_secs_f64(from),
            rate: meeting.map_or(1.0, |(rate, _)| rate),
            beats: meeting.map(|(_, meeting)| meeting),
        })
    }
}

/// how fast a song with beats `incoming` apart must play to keep up with one
/// with beats `outgoing` apart, or half or twice that
fn rate(outgoing: f64, incoming: f64) -> Option<f64> {
    [0.5, 1.0, 2.0]
        .map(|times| times * incoming / outgoing)
        .into_iter()
        .find(|rate| rate.ln().abs() <= FURTHEST)
}

fn hear(media: &PlaybackMedia, cancellation: &MediaCancellation) -> Option<Opening> {
    let opened = media.open(cancellation.clone()).ok()?;
    let decoder = opened.decoder;
    let channels = usize::from(decoder.channels().max(1));
    let rate = decoder.sample_rate();
    let heard = SharedAnalysis::default();
    heard.set_wanted(true, true);
    let song = heard.begin((OPENING_SECONDS * 1000.0) as u64);
    let mut tap = heard.tap(song, rate, Duration::ZERO);
    let mut samples = decoder.into_iter();
    let mut left = (OPENING_SECONDS * f64::from(rate)) as usize;
    let mut block = Vec::with_capacity(8_192);
    while left > 0 && !cancellation.is_cancelled() {
        block.clear();
        for _ in 0..left.min(4_096) {
            let Some(first) = samples.next() else { break };
            let mut sum = first;
            for _ in 1..channels {
                sum += samples.next().unwrap_or(0.0);
            }
            block.extend([sum / channels as f32; 2]);
        }
        if block.is_empty() {
            break;
        }
        left -= block.len() / 2;
        tap.push(&block);
    }
    tap.finish(false);
    if cancellation.is_cancelled() || opened.failure.kind().is_some() {
        return None;
    }
    let (_, flux, bass) = heard.onsets(0.0, OPENING_SECONDS);
    Some(Opening { sound: heard.first_sound(), beats: find_beats(&flux, &bass) })
}

/// where the beats of a song fall, from how suddenly its sound and its bass
/// rise, if they stand out
pub(crate) fn find_beats(flux: &[f32], bass: &[f32]) -> Option<Beats> {
    let run = longest_run(flux);
    let (flux, bass) = (&flux[run.clone()], &bass[run.clone()]);
    let period = 60.0 / estimate_bpm(flux)? / HOP_SECONDS;
    let mean = |values: &[f32]| values.iter().map(|&value| f64::from(value)).sum::<f64>() / values.len() as f64;
    // a bass drum counts for as much as everything else together
    let (flux_mean, bass_mean) = (mean(flux).max(1e-6), mean(bass).max(1e-6));
    let onsets: Vec<f64> = flux.iter().zip(bass)
        .map(|(&flux, &bass)| f64::from(flux) / flux_mean + f64::from(bass) / bass_mean)
        .collect();
    let between = |at: f64| -> f64 {
        let whole = at as usize;
        let part = at - whole as f64;
        let value = |index: usize| onsets.get(index).copied().unwrap_or(0.0);
        value(whole) * (1.0 - part) + value(whole + 1) * part
    };
    let clear = |first: f64, period: f64| -> f64 {
        let count = ((onsets.len() as f64 - 2.0 - first) / period) as usize + 1;
        (0..count).map(|beat| between(first + beat as f64 * period)).sum::<f64>() / count as f64
    };
    let mut best = (0.0, period, f64::NEG_INFINITY);
    let mut consider = |first: f64, period: f64| {
        let score = clear(first, period);
        if score > best.2 {
            best = (first, period, score);
        }
    };
    for step in -40..=40 {
        let period = period * (1.0 + f64::from(step) * 0.0005);
        for half in 0..(2.0 * period) as usize {
            consider(half as f64 / 2.0, period);
        }
    }
    let (first, period, score) = best;
    let mean = onsets.iter().sum::<f64>() / onsets.len() as f64;
    let spread = (onsets.iter().map(|value| (value - mean).powi(2)).sum::<f64>() / onsets.len() as f64).sqrt();
    ((score - mean) / spread >= LEAST_CLEAR).then_some(Beats {
        first: (run.start as f64 + first) * HOP_SECONDS,
        period: period * HOP_SECONDS,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: u32 = 44_100;

    /// a drum every beat, with a hat between
    fn drums(bpm: f64, from: f64, seconds: f64) -> Vec<f32> {
        let period = 60.0 / bpm;
        (0..(seconds * f64::from(RATE)) as usize)
            .flat_map(|frame| {
                let at = frame as f64 / f64::from(RATE);
                let since = (at - from).rem_euclid(period);
                let half = (at - from + period / 2.0).rem_euclid(period);
                let drum = if at < from { 0.0 } else { (-since * 30.0).exp() * (2.0 * std::f64::consts::PI * 60.0 * since).sin() };
                let hat = if at < from { 0.0 } else { 0.2 * (-half * 200.0).exp() * (2.0 * std::f64::consts::PI * 9_000.0 * half).sin() };
                [(0.7 * drum + hat) as f32; 2]
            })
            .collect()
    }

    fn analysed(samples: &[f32], seconds: f64) -> SharedAnalysis {
        let shared = SharedAnalysis::default();
        shared.set_wanted(true, true);
        let song = shared.begin((seconds * 1000.0) as u64);
        let mut tap = shared.tap(song, RATE, Duration::ZERO);
        tap.push(samples);
        tap.finish(true);
        shared
    }

    #[test]
    fn beats_are_found_where_they_fall() {
        for (bpm, from) in [(128.0, 0.31), (92.5, 1.2), (174.0, 0.0)] {
            let heard = analysed(&drums(bpm, from, 30.0), 30.0);
            let (_, flux, bass) = heard.onsets(0.0, 30.0);
            let beats = find_beats(&flux, &bass).unwrap();
            let period = 60.0 / bpm;
            // 174 may be heard as 87
            let times = (beats.period / period).round();
            assert!((beats.period / times - period).abs() < period * 0.002, "{bpm}: {beats:?}");
            let off = (beats.first - from + period / 2.0).rem_euclid(period) - period / 2.0;
            assert!(off.abs() < 0.02, "{bpm}: {off} off");
        }
    }

    #[test]
    fn a_hum_has_no_beats() {
        let hum: Vec<f32> = (0..RATE as usize * 30)
            .flat_map(|frame| [(0.3 * (2.0 * std::f64::consts::PI * 220.0 * frame as f64 / f64::from(RATE)).sin()) as f32; 2])
            .collect();
        let heard = analysed(&hum, 30.0);
        let (_, flux, bass) = heard.onsets(0.0, 30.0);
        assert_eq!(find_beats(&flux, &bass), None);
    }

    #[test]
    fn the_next_song_starts_on_the_beat_and_at_the_tempo() {
        let playing = analysed(&drums(126.0, 0.2, 60.0), 60.0);
        let automix = Automix::default();
        automix.set_wanted(true);
        let beats = Beats { first: 1.5, period: 60.0 / 130.0 };
        *automix.next.lock().unwrap() = Some(("next".to_owned(), Opening { sound: 1.4, beats: Some(beats) }));
        assert_eq!(automix.entry("another", &playing, 50.0, 1.0), None);

        let entry = automix.entry("next", &playing, 50.0, 1.0).unwrap();
        assert!((entry.rate - 126.0 / 130.0).abs() < 0.002, "{entry:?}");
        assert!((entry.from.as_secs_f64() - 1.35).abs() < 1e-6);
        let meeting = entry.beats.unwrap();
        let position = 51.234;
        let start = position + meeting.wait(Duration::from_secs_f64(position)).as_secs_f64();
        assert!((position..position + 0.49).contains(&start));
        // the beat at 1.5 is heard 0.15 s later, or a little more, slowed down
        let beat = start + 0.15 / entry.rate;
        let off = (beat - 0.2 + 0.25).rem_euclid(60.0 / 126.0) - 0.25;
        assert!(off.abs() < 0.02, "{off}");

        // twice as fast is close enough, a quarter faster is not
        assert!(rate(0.5, 0.26).is_some());
        assert!(rate(0.5, 0.4).is_none());
        // its own way of starting is kept for a song without beats
        *automix.next.lock().unwrap() = Some(("next".to_owned(), Opening { sound: 0.0, beats: None }));
        assert_eq!(automix.entry("next", &playing, 50.0, 1.0),
                   Some(Entry { from: Duration::ZERO, rate: 1.0, beats: None }));
    }

    /// songs as one channel of 16-bit samples at 16 kHz, in `SWIFTIFY_SONGS`
    #[test]
    #[ignore = "a measurement"]
    fn beats_of_real_songs() {
        let mut files: Vec<_> = std::fs::read_dir(std::env::var("SWIFTIFY_SONGS").unwrap()).unwrap()
            .map(|entry| entry.unwrap().path())
            .filter(|path| path.extension().is_some_and(|extension| extension == "s16"))
            .collect();
        files.sort();
        for path in files {
            let samples: Vec<f32> = std::fs::read(&path).unwrap().as_chunks::<2>().0.iter()
                .flat_map(|sample| [f32::from(i16::from_le_bytes(*sample)) / 32_768.0; 2])
                .collect();
            let seconds = samples.len() as f64 / 2.0 / 16_000.0;
            let shared = SharedAnalysis::default();
            shared.set_wanted(true, true);
            let song = shared.begin((seconds * 1000.0) as u64);
            let mut tap = shared.tap(song, 16_000, Duration::ZERO);
            tap.push(&samples);
            tap.finish(true);
            let look = |from: f64, to: f64| {
                let (start, flux, bass) = shared.onsets(from, to);
                find_beats(&flux, &bass).map(|beats| Beats { first: start + beats.first, ..beats })
            };
            let show = |beats: Option<Beats>| beats.map_or("-".to_owned(), |beats| format!("{:.1}", 60.0 / beats.period));
            // where two looks that share a part say its beats are
            let apart = |one: Option<Beats>, other: Option<Beats>, at: f64| {
                one.zip(other).map_or("-".to_owned(), |(one, other)| {
                    let next = |beats: Beats| beats.first + ((at - beats.first) / beats.period).ceil() * beats.period;
                    let half = one.period.min(other.period);
                    let off = (next(one) - next(other) + half / 2.0).rem_euclid(half) - half / 2.0;
                    format!("{:.0}", off * 1000.0)
                })
            };
            let opening = look(0.0, OPENING_SECONDS);
            let second = look(10.0, 34.0);
            let before = look(seconds - 75.0, seconds - 35.0);
            let ending = look(seconds - 60.0, seconds - 20.0);
            let last = look(seconds - 48.0, seconds - 8.0);
            println!("{}\t{}\t{}\t{}\t{}\t{}\t|\t{}\t{}\t{}",
                path.file_stem().unwrap().to_string_lossy(), show(opening), show(second), show(before), show(ending), show(last),
                apart(opening, second, 20.0), apart(before, ending, seconds - 40.0), apart(ending, last, seconds - 20.0));
        }
    }
}
