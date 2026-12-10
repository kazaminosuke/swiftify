// SPDX-License-Identifier: MIT
//
// Bauer stereophonic-to-binaural crossfeed, ported to Rust from libbs2b
// 3.1.0 `src/bs2b.c` (`init` and `cross_feed_d`), https://bs2b.sourceforge.net,
// as mirrored at https://github.com/alexmarsev/libbs2b.
//
// Copyright (c) 2005 Boris Mikhaylov
// Rust port for Swiftify, 2026-12-10: f32 interleaved stereo in place,
// presets as an enum, no runtime level changes outside `new`.
//
// Permission is hereby granted, free of charge, to any person obtaining
// a copy of this software and associated documentation files (the
// "Software"), to deal in the Software without restriction, including
// without limitation the rights to use, copy, modify, merge, publish,
// distribute, sublicense, and/or sell copies of the Software, and to
// permit persons to whom the Software is furnished to do so, subject to
// the following conditions:
//
// The above copyright notice and this permission notice shall be
// included in all copies or substantial portions of the Software.
//
// THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND,
// EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF
// MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT.
// IN NO EVENT SHALL THE AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY
// CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION OF CONTRACT,
// TORT OR OTHERWISE, ARISING FROM, OUT OF OR IN CONNECTION WITH THE
// SOFTWARE OR THE USE OR OTHER DEALINGS IN THE SOFTWARE.

//! Headphone crossfeed: each ear hears a low-passed, delayed copy of the
//! other channel, as it would from speakers, so hard-panned mixes stop
//! sounding inside the head.

use std::f64::consts::PI;

/// libbs2b's three named levels: cut frequency in Hz and feed in tenths of dB.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum CrossfeedLevel {
    /// `BS2B_DEFAULT_CLEVEL`: 700 Hz, 4.5 dB, close to a virtual speaker pair
    Default,
    /// `BS2B_CMOY_CLEVEL`: 700 Hz, 6 dB, Chu Moy's circuit
    Moy,
    /// `BS2B_JMEIER_CLEVEL`: 650 Hz, 9.5 dB, Jan Meier's circuit
    Meier,
}

impl CrossfeedLevel {
    pub(crate) fn from_code(code: u8) -> Option<Self> {
        match code {
            1 => Some(Self::Default),
            2 => Some(Self::Moy),
            3 => Some(Self::Meier),
            _ => None,
        }
    }

    fn cut_and_feed(self) -> (f64, f64) {
        match self {
            Self::Default => (700.0, 45.0),
            Self::Moy => (700.0, 60.0),
            Self::Meier => (650.0, 95.0),
        }
    }
}

pub(crate) struct Crossfeed {
    a0_lo: f64,
    b1_lo: f64,
    a0_hi: f64,
    a1_hi: f64,
    b1_hi: f64,
    gain: f64,
    lo: [f64; 2],
    hi: [f64; 2],
    asis: [f64; 2],
}

impl Crossfeed {
    pub(crate) fn new(level: CrossfeedLevel, sample_rate: u32) -> Self {
        let rate = if (2_000..=384_000).contains(&sample_rate) {
            f64::from(sample_rate)
        } else {
            44_100.0
        };
        let (fc_lo, feed) = level.cut_and_feed();
        let level = feed / 10.0;
        let gb_lo = level * -5.0 / 6.0 - 3.0;
        let gb_hi = level / 6.0 - 3.0;
        let g_lo = 10f64.powf(gb_lo / 20.0);
        let g_hi = 1.0 - 10f64.powf(gb_hi / 20.0);
        let fc_hi = fc_lo * 2f64.powf((gb_lo - 20.0 * g_hi.log10()) / 12.0);

        let x = (-2.0 * PI * fc_lo / rate).exp();
        let (b1_lo, a0_lo) = (x, g_lo * (1.0 - x));
        let x = (-2.0 * PI * fc_hi / rate).exp();
        Self {
            a0_lo,
            b1_lo,
            a0_hi: 1.0 - g_hi * (1.0 - x),
            a1_hi: -x,
            b1_hi: x,
            gain: 1.0 / (1.0 - g_hi + g_lo),
            lo: [0.0; 2],
            hi: [0.0; 2],
            asis: [0.0; 2],
        }
    }

    /// interleaved stereo, in place
    pub(crate) fn process(&mut self, samples: &mut [f32]) {
        for frame in samples.as_chunks_mut::<2>().0 {
            let input = [f64::from(frame[0]), f64::from(frame[1])];
            for side in 0..2 {
                // lowpass for the other ear, highboost for this one
                self.lo[side] = self.a0_lo * input[side] + self.b1_lo * self.lo[side];
                self.hi[side] = self.a0_hi * input[side]
                    + self.a1_hi * self.asis[side]
                    + self.b1_hi * self.hi[side];
                self.asis[side] = input[side];
            }
            // the lowpass costs the bass the allpass sum would have kept
            frame[0] = ((self.hi[0] + self.lo[1]) * self.gain) as f32;
            frame[1] = ((self.hi[1] + self.lo[0]) * self.gain) as f32;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_centred_signal_keeps_its_level() {
        // a mono tone is the same in both ears either way; the crossfeed's
        // gain makes the two paths sum to unity for low frequencies
        let mut feed = Crossfeed::new(CrossfeedLevel::Default, 48_000);
        let mut samples = vec![0.5_f32; 2 * 48_000];
        feed.process(&mut samples);
        let last = &samples[samples.len() - 2..];
        assert!(
            (last[0] - 0.5).abs() < 1e-3 && (last[1] - 0.5).abs() < 1e-3,
            "{last:?}"
        );
    }

    #[test]
    fn a_hard_panned_bass_reaches_the_other_ear() {
        let mut feed = Crossfeed::new(CrossfeedLevel::Meier, 44_100);
        let mut samples: Vec<f32> = (0..44_100).flat_map(|_| [0.5_f32, 0.0]).collect();
        feed.process(&mut samples);
        let last = &samples[samples.len() - 2..];
        // the far ear gets the low-passed copy, the near one less than all
        assert!(last[1] > 0.1 && last[0] < 0.5, "{last:?}");
    }
}
