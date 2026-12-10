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

//! Shortens long silences in a song: the silence before it starts, after it
//! ends and gaps such as the one before a hidden track. Rests shorter than
//! `TRIM_AFTER` are music and pass untouched. What is left out is reported
//! where it was left out, so the clock can jump over it and lyrics stay on
//! the recording's time.

use std::collections::VecDeque;

/// a frame quieter than this on both sides is silent: -50 dBFS
const THRESHOLD: f32 = 0.003_162;
/// a silence longer than this is shortened ...
const TRIM_AFTER_SECONDS: f32 = 2.0;
/// ... to this much of its start and as much of its end
const KEEP_SECONDS: f32 = 0.5;

pub(crate) struct SilenceTrimmer {
    trim_after: usize,
    keep: usize,
    /// the silent run so far, while it is no longer than `trim_after`
    run: VecDeque<[f32; 2]>,
    /// frames of the run left out so far, once it is being trimmed
    dropped: usize,
    trimming: bool,
    /// no sound has come yet: the song's leading silence
    leading: bool,
}

/// what `push` and `finish` put out: frames, and where frames were left out
#[derive(Default, Debug, PartialEq)]
pub(crate) struct Trimmed {
    pub(crate) frames: Vec<f32>,
    /// (frames put out before the gap, frames left out)
    pub(crate) gaps: Vec<(usize, usize)>,
}

impl SilenceTrimmer {
    pub(crate) fn new(sample_rate: u32) -> Self {
        let rate = sample_rate as f32;
        Self {
            trim_after: (rate * TRIM_AFTER_SECONDS) as usize,
            keep: (rate * KEEP_SECONDS) as usize,
            run: VecDeque::new(),
            dropped: 0,
            trimming: false,
            leading: true,
        }
    }

    /// interleaved stereo in; what plays out, with the gaps in it
    pub(crate) fn push(&mut self, samples: &[f32]) -> Trimmed {
        let mut out = Trimmed {
            frames: Vec::with_capacity(samples.len()),
            gaps: Vec::new(),
        };
        for &[left, right] in samples.as_chunks::<2>().0 {
            if left.abs() < THRESHOLD && right.abs() < THRESHOLD {
                self.silent([left, right], &mut out);
            } else {
                self.end_run(&mut out, false);
                self.leading = false;
                out.frames.extend_from_slice(&[left, right]);
            }
        }
        out
    }

    /// the end of the song: a trailing silence keeps only its start
    pub(crate) fn finish(&mut self) -> Trimmed {
        let mut out = Trimmed::default();
        self.end_run(&mut out, true);
        out
    }

    /// whatever silence is held, played as it is: for turning trimming off
    pub(crate) fn release(&mut self) -> Trimmed {
        let mut out = Trimmed::default();
        self.end_run(&mut out, false);
        out
    }

    fn silent(&mut self, frame: [f32; 2], out: &mut Trimmed) {
        self.run.push_back(frame);
        if !self.trimming && self.run.len() > self.trim_after {
            // long enough to shorten: its start plays (unless it leads the
            // song), and from here only its last `keep` frames are held
            self.trimming = true;
            let start = if self.leading { 0 } else { self.keep };
            for frame in self.run.drain(..start) {
                out.frames.extend_from_slice(&frame);
            }
            while self.run.len() > self.keep {
                self.run.pop_front();
                self.dropped += 1;
            }
        } else if self.trimming && self.run.len() > self.keep {
            self.run.pop_front();
            self.dropped += 1;
        }
    }

    fn end_run(&mut self, out: &mut Trimmed, at_end: bool) {
        if at_end && self.trimming {
            self.dropped += self.run.len();
            self.run.clear();
        }
        if self.dropped > 0 {
            out.gaps.push((out.frames.len() / 2, self.dropped));
        }
        for frame in self.run.drain(..) {
            out.frames.extend_from_slice(&frame);
        }
        self.dropped = 0;
        self.trimming = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: u32 = 1_000;

    fn run(trimmer: &mut SilenceTrimmer, pattern: &[(f32, usize)]) -> (usize, Vec<(usize, usize)>) {
        let mut played = 0;
        let mut gaps = Vec::new();
        for &(level, frames) in pattern {
            let block: Vec<f32> = std::iter::repeat_n([level, -level], frames)
                .flatten()
                .collect();
            let out = trimmer.push(&block);
            gaps.extend(out.gaps.iter().map(|(at, count)| (played + at, *count)));
            played += out.frames.len() / 2;
        }
        let out = trimmer.finish();
        gaps.extend(out.gaps.iter().map(|(at, count)| (played + at, *count)));
        played += out.frames.len() / 2;
        (played, gaps)
    }

    #[test]
    fn a_rest_shorter_than_two_seconds_is_music() {
        let mut trimmer = SilenceTrimmer::new(RATE);
        let (played, gaps) = run(&mut trimmer, &[(0.5, 300), (0.0, 1_800), (0.5, 300)]);
        assert_eq!(played, 2_400);
        assert!(gaps.is_empty());
    }

    #[test]
    fn a_long_gap_keeps_half_a_second_either_side() {
        let mut trimmer = SilenceTrimmer::new(RATE);
        let (played, gaps) = run(&mut trimmer, &[(0.5, 300), (0.0, 5_000), (0.5, 300)]);
        assert_eq!(played, 300 + 1_000 + 300);
        // the clock jumps 4 s, half a second into the gap
        assert_eq!(gaps, vec![(800, 4_000)]);
    }

    #[test]
    fn leading_and_trailing_silence_are_cut_to_half_a_second() {
        let mut trimmer = SilenceTrimmer::new(RATE);
        let (played, gaps) = run(&mut trimmer, &[(0.0, 3_000), (0.5, 400), (0.0, 6_000)]);
        assert_eq!(played, 500 + 400 + 500);
        assert_eq!(gaps, vec![(0, 2_500), (1_400, 5_500)]);
    }

    #[test]
    fn quiet_music_is_not_silence() {
        let mut trimmer = SilenceTrimmer::new(RATE);
        let (played, gaps) = run(&mut trimmer, &[(0.5, 100), (0.01, 4_000), (0.5, 100)]);
        assert_eq!(played, 4_200);
        assert!(gaps.is_empty());
    }
}
