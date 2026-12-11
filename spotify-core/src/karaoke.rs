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

//! Karaoke: turns down what both channels share, which in most recordings is
//! the singer.
//!
//! For each band of a short spectrum, the part common to both channels is
//! `c = a(l + r)`, with `a` chosen so that what is left of the two, `l - c` and
//! `r - c`, is at right angles. Taking `c` away leaves what was panned. The
//! bass is left alone, and so, mostly, is what starts and stops at once: drums
//! stand in the middle too, and a song without them falls apart. They are told
//! apart from a voice by its lines lasting through time, where a drum's
//! reach across pitch (Fitzgerald's median filters, 2010).
//!
//! It holds back what it has yet to finish, and puts out exactly the frames it
//! was given, so whoever counts them keeps the recording's time.

use std::{collections::VecDeque, sync::Arc};

use rustfft::{Fft, FftPlanner, num_complex::Complex};

/// as many spectra before and after one decide what in it lasts
const AROUND: usize = 3;
/// and as many bands to either side what reaches across pitch
const BESIDE: usize = 8;
/// how much of a drum is spared
const SPARED: f32 = 0.75;
/// the singer's range, in Hz: nothing is taken below the first, all of it
/// from the second to the third, and nothing from the fourth
const RANGE: [f32; 4] = [110.0, 190.0, 11_000.0, 16_000.0];
/// how long a change of strength takes
const RAMP_SECONDS: f32 = 0.15;

/// one spectrum, waiting for those after it
struct Slice {
    /// the left and right channels, as the real and imaginary parts
    bins: Vec<Complex<f32>>,
    /// how loud the part common to both is, by band
    common: Vec<f32>,
}

pub(crate) struct VocalReducer {
    size: usize,
    hop: usize,
    window: Vec<f32>,
    /// how much of each band may be taken
    range: Vec<f32>,
    forward: Arc<dyn Fft<f32>>,
    inverse: Arc<dyn Fft<f32>>,
    scratch: Vec<Complex<f32>>,
    /// what came in and isn't in a spectrum yet
    waiting: VecDeque<Complex<f32>>,
    slices: VecDeque<Slice>,
    /// what later spectra still add to
    overlap: Vec<Complex<f32>>,
    /// frames from before the song to leave out
    lead: usize,
    held: usize,
    strength: f32,
    target: f32,
    ramp: f32,
    /// how loud the sum and the difference of the channels have been
    sum: f32,
    difference: f32,
    memory: f32,
}

impl VocalReducer {
    pub(crate) fn new(rate: u32) -> Self {
        let size = match rate {
            0..=25_000 => 1_024,
            25_001..=50_000 => 2_048,
            50_001..=100_000 => 4_096,
            _ => 8_192,
        };
        let hop = size / 4;
        let mut planner = FftPlanner::new();
        let hz = rate as f32 / size as f32;
        let [from, full, until, end] = RANGE;
        let hops = rate as f32 / hop as f32;
        let mut reducer = Self {
            size,
            hop,
            window: (0..size)
                .map(|index| (std::f32::consts::PI * index as f32 / size as f32).sin())
                .collect(),
            range: (0..=size / 2)
                .map(|bin| {
                    let frequency = bin as f32 * hz;
                    let rise = ((frequency - from) / (full - from)).clamp(0.0, 1.0);
                    let fall = ((end - frequency) / (end - until)).clamp(0.0, 1.0);
                    rise.min(fall)
                })
                .collect(),
            forward: planner.plan_fft_forward(size),
            inverse: planner.plan_fft_inverse(size),
            scratch: Vec::new(),
            waiting: VecDeque::new(),
            slices: VecDeque::new(),
            overlap: vec![Complex::default(); size],
            lead: size - hop,
            held: 0,
            strength: 0.0,
            target: 0.0,
            ramp: 1.0 / (RAMP_SECONDS * hops),
            sum: 0.0,
            difference: 0.0,
            memory: 1.0 / hops,
        };
        let scratch = reducer
            .forward
            .get_inplace_scratch_len()
            .max(reducer.inverse.get_inplace_scratch_len());
        reducer.scratch = vec![Complex::default(); scratch];
        // the song's first frames are in as many spectra as any other's
        reducer.waiting.extend(std::iter::repeat_n(Complex::default(), size - hop));
        reducer
    }

    /// how much of the voice to take away, 0 to 1
    pub(crate) fn set_strength(&mut self, strength: f32) {
        self.target = strength.clamp(0.0, 1.0);
    }

    /// nothing is taken away any more, nor will be
    pub(crate) fn is_resting(&self) -> bool {
        self.target == 0.0 && self.strength == 0.0
    }

    /// takes interleaved stereo, and gives what is finished
    pub(crate) fn process(&mut self, samples: &[f32]) -> Vec<f32> {
        let (frames, _) = samples.as_chunks::<2>();
        self.held += frames.len();
        self.waiting.extend(frames.iter().map(|[left, right]| Complex::new(*left, *right)));
        let mut out = Vec::with_capacity(samples.len());
        self.run(&mut out);
        self.held -= out.len() / 2;
        out
    }

    /// what is still held back
    pub(crate) fn finish(mut self) -> Vec<f32> {
        let rest = self.held;
        let silence = vec![0.0; 2 * (self.size * 2 + AROUND * self.hop)];
        let mut out = self.process(&silence);
        out.truncate(rest * 2);
        out
    }

    fn run(&mut self, out: &mut Vec<f32>) {
        while self.waiting.len() >= self.size {
            let mut bins: Vec<Complex<f32>> = self.waiting.iter().zip(&self.window)
                .map(|(frame, window)| frame * window)
                .collect();
            self.waiting.drain(..self.hop);
            self.forward.process_with_scratch(&mut bins, &mut self.scratch);
            let common = self.common(&bins);
            // the first has none before it, and stands in for them
            if self.slices.is_empty() {
                for _ in 0..AROUND {
                    self.slices.push_back(Slice { bins: Vec::new(), common: common.clone() });
                }
            }
            self.slices.push_back(Slice { bins, common });
            if self.slices.len() > 2 * AROUND {
                self.put(out);
                self.slices.pop_front();
            }
        }
    }

    /// the left and right channels' values in a band
    fn channels(&self, bins: &[Complex<f32>], bin: usize) -> (Complex<f32>, Complex<f32>) {
        let (one, other) = (bins[bin], bins[(self.size - bin) % self.size].conj());
        let difference = one - other;
        ((one + other) * 0.5, Complex::new(difference.im, -difference.re) * 0.5)
    }

    /// `a`, above
    fn share(left: Complex<f32>, right: Complex<f32>) -> f32 {
        let sum = (left + right).norm_sqr();
        if sum < 1e-12 {
            return 0.0;
        }
        (0.5 - 0.5 * ((left - right).norm_sqr() / sum).sqrt()).max(0.0)
    }

    fn common(&self, bins: &[Complex<f32>]) -> Vec<f32> {
        (0..=self.size / 2)
            .map(|bin| {
                let (left, right) = self.channels(bins, bin);
                (left + right).norm() * Self::share(left, right)
            })
            .collect()
    }

    /// puts out the spectrum in the middle of those waiting
    fn put(&mut self, out: &mut Vec<f32>) {
        let mut bins = std::mem::take(&mut self.slices[AROUND].bins);
        let (mut sum, mut difference) = (0.0, 0.0);
        for bin in 1..self.size / 2 {
            let (left, right) = self.channels(&bins, bin);
            sum += (left + right).norm_sqr();
            difference += (left - right).norm_sqr();
        }
        self.sum += (sum - self.sum) * self.memory;
        self.difference += (difference - self.difference) * self.memory;

        if self.strength < self.target {
            self.strength = (self.strength + self.ramp).min(self.target);
        } else {
            self.strength = (self.strength - self.ramp).max(self.target);
        }
        // a recording in mono has nothing but a middle
        let stereo = (self.difference / self.sum.max(1e-12) * 1_000.0 - 0.1).clamp(0.0, 1.0);
        let strength = self.strength * stereo;
        if strength > 0.0 {
            let common = &self.slices[AROUND].common;
            for bin in 1..self.size / 2 {
                if self.range[bin] == 0.0 {
                    continue;
                }
                let mut lasting = [0.0; 2 * AROUND + 1];
                for (value, slice) in lasting.iter_mut().zip(&self.slices) {
                    *value = slice.common[bin];
                }
                let (start, end) = (bin.saturating_sub(BESIDE), (bin + BESIDE + 1).min(common.len()));
                let mut reaching = [0.0; 2 * BESIDE + 1];
                reaching[..end - start].copy_from_slice(&common[start..end]);
                let lasting = middle(&mut lasting).powi(2);
                let reaching = middle(&mut reaching[..end - start]).powi(2);
                let drum = reaching / (lasting + reaching).max(1e-12);
                let take = strength * self.range[bin] * (1.0 - SPARED * drum);

                let (left, right) = self.channels(&bins, bin);
                let common = (left + right) * Self::share(left, right) * take;
                let (left, right) = (left - common, right - common);
                let turned = Complex::new(-right.im, right.re);
                bins[bin] = left + turned;
                bins[self.size - bin] = (left - turned).conj();
            }
        }

        self.inverse.process_with_scratch(&mut bins, &mut self.scratch);
        // the windows' squares, a quarter apart, add up to two
        let scale = 0.5 / self.size as f32;
        for ((overlap, value), window) in self.overlap.iter_mut().zip(&bins).zip(&self.window) {
            *overlap += value * (window * scale);
        }
        let skipped = self.lead.min(self.hop);
        self.lead -= skipped;
        for frame in &self.overlap[skipped..self.hop] {
            out.extend([frame.re, frame.im]);
        }
        self.overlap.copy_within(self.hop.., 0);
        let kept = self.size - self.hop;
        self.overlap[kept..].fill(Complex::default());
    }
}

fn middle(values: &mut [f32]) -> f32 {
    let half = values.len() / 2;
    *values.select_nth_unstable_by(half, f32::total_cmp).1
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f32::consts::TAU;

    const RATE: u32 = 48_000;

    fn tone(frequency: f32, frames: usize) -> Vec<f32> {
        (0..frames).map(|frame| (TAU * frequency * frame as f32 / RATE as f32).sin() * 0.3).collect()
    }

    fn mix(left: &[f32], right: &[f32]) -> Vec<f32> {
        left.iter().zip(right).flat_map(|(left, right)| [*left, *right]).collect()
    }

    fn run(samples: &[f32], strength: f32) -> Vec<f32> {
        let mut reducer = VocalReducer::new(RATE);
        reducer.set_strength(strength);
        let mut out = Vec::new();
        // in pieces of no particular size
        for piece in samples.chunks(2 * 1_537) {
            out.extend(reducer.process(piece));
        }
        out.extend(reducer.finish());
        out
    }

    /// how loud a frequency is in one channel, over the last second but a bit
    fn level(samples: &[f32], channel: usize, frequency: f32) -> f32 {
        let frames = samples.len() / 2;
        let range = frames - RATE as usize - 4_800..frames - 4_800;
        let sum: Complex<f32> = range.clone()
            .map(|frame| Complex::from_polar(samples[2 * frame + channel], TAU * frequency * frame as f32 / RATE as f32))
            .sum();
        sum.norm() * 2.0 / range.len() as f32
    }

    #[test]
    fn what_comes_in_goes_out_the_same_while_nothing_is_taken() {
        let samples = mix(&tone(440.0, 30_011), &tone(1_320.0, 30_011));
        let out = run(&samples, 0.0);
        assert_eq!(out.len(), samples.len());
        let furthest = samples.iter().zip(&out).map(|(a, b)| (a - b).abs()).fold(0.0, f32::max);
        assert!(furthest < 1e-4, "{furthest}");
    }

    #[test]
    fn the_voice_goes_and_the_band_stays() {
        let frames = RATE as usize * 3;
        let (voice, guitar, keys, bass) =
            (tone(660.0, frames), tone(1_500.0, frames), tone(2_500.0, frames), tone(60.0, frames));
        let left: Vec<f32> = (0..frames).map(|at| voice[at] + guitar[at] + bass[at]).collect();
        let right: Vec<f32> = (0..frames).map(|at| voice[at] + keys[at] + bass[at]).collect();
        let out = run(&mix(&left, &right), 1.0);
        assert_eq!(out.len(), frames * 2);
        for channel in [0, 1] {
            // twenty decibels
            assert!(level(&out, channel, 660.0) < 0.03, "{}", level(&out, channel, 660.0));
            assert!(level(&out, channel, 60.0) > 0.27);
        }
        assert!(level(&out, 0, 1_500.0) > 0.27, "{}", level(&out, 0, 1_500.0));
        assert!(level(&out, 1, 2_500.0) > 0.27, "{}", level(&out, 1, 2_500.0));
        // half of it leaves about half
        let half = run(&mix(&left, &right), 0.5);
        assert!((0.1..0.22).contains(&level(&half, 0, 660.0)), "{}", level(&half, 0, 660.0));
    }

    #[test]
    fn a_drum_in_the_middle_is_mostly_kept() {
        let frames = RATE as usize * 3;
        let mut seed = 1_u32;
        let mut noise = || {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (seed >> 16) as f32 / 32_768.0 - 1.0
        };
        let sides = (tone(1_500.0, frames), tone(2_500.0, frames));
        let drum: Vec<f32> = (0..frames)
            .map(|frame| {
                let since = (frame % (RATE as usize / 2)) as f32 / RATE as f32;
                noise() * 0.5 * (-since * 60.0).exp()
            })
            .collect();
        let both = |side: &[f32]| -> Vec<f32> { side.iter().zip(&drum).map(|(side, drum)| side + drum).collect() };
        let out = run(&mix(&both(&sides.0), &both(&sides.1)), 1.0);
        let energy = |samples: &dyn Fn(usize) -> f32| -> f32 {
            (RATE as usize..RATE as usize + 1_200).map(|frame| samples(frame).powi(2)).sum()
        };
        let kept = energy(&|frame| (out[2 * frame] - sides.0[frame] + out[2 * frame + 1] - sides.1[frame]) / 2.0);
        let was = energy(&|frame| drum[frame]);
        assert!(kept > was * 0.3, "{kept} of {was}");
    }

    #[test]
    fn a_mono_recording_is_left_as_it_is() {
        let voice = tone(660.0, RATE as usize * 3);
        let out = run(&mix(&voice, &voice), 1.0);
        assert!(level(&out, 0, 660.0) > 0.29);
    }

    #[test]
    #[ignore = "a measurement"]
    fn speed() {
        let samples = mix(&tone(440.0, RATE as usize * 60), &tone(660.0, RATE as usize * 60));
        let start = std::time::Instant::now();
        let out = run(&samples, 1.0);
        println!("a minute in {:?} ({} frames)", start.elapsed(), out.len() / 2);
    }
}
