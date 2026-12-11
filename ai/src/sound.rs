// SPDX-License-Identifier: GPL-3.0-or-later

//! What the listening model is given of a song: how much there is of 80 bands
//! of pitch, every 10 ms, as Kaldi and the model's own feature extractor
//! (SeamlessM4T's) work it out.

use std::f32::consts::PI;

/// samples a second
pub const RATE: usize = 16_000;
pub const BANDS: usize = 80;
/// samples from one to the next
pub const HOP: usize = 160;
/// samples heard for each
pub const FIELD: usize = 400;
const FFT: usize = 512;
const LOWEST: f32 = 20.0;
const EMPHASIS: f32 = 0.97;
/// no band is quieter than this
const FLOOR: f32 = 1.192_092_9e-7;

fn mel(hertz: f32) -> f32 {
    1127.0 * (1.0 + hertz / 700.0).ln()
}

/// how much of each bin of the spectrum is of each band, as where the band
/// starts and the weights from there
fn bands() -> Vec<(usize, Vec<f32>)> {
    let (low, high) = (mel(LOWEST), mel(RATE as f32 / 2.0));
    let step = (high - low) / (BANDS + 1) as f32;
    (0..BANDS)
        .map(|band| {
            let left = low + step * band as f32;
            let weight = |bin: usize| {
                let at = mel(bin as f32 * RATE as f32 / FFT as f32);
                ((at - left) / step)
                    .min((left + 2.0 * step - at) / step)
                    .max(0.0)
            };
            let start = (0..=FFT / 2)
                .find(|&bin| weight(bin) > 0.0)
                .unwrap_or_default();
            let weights = (start..=FFT / 2)
                .map(weight)
                .take_while(|&weight| weight > 0.0)
                .collect();
            (start, weights)
        })
        .collect()
}

/// a Fourier transform in place, of a power of two of them
fn transform(re: &mut [f32; FFT], im: &mut [f32; FFT], turns: &[(f32, f32)]) {
    let mut swap = 0;
    for at in 1..FFT {
        let mut bit = FFT >> 1;
        while swap & bit != 0 {
            swap ^= bit;
            bit >>= 1;
        }
        swap |= bit;
        if at < swap {
            re.swap(at, swap);
            im.swap(at, swap);
        }
    }
    let mut size = 2;
    while size <= FFT {
        let half = size / 2;
        for start in (0..FFT).step_by(size) {
            for k in 0..half {
                let (cos, sin) = turns[k * FFT / size];
                let (a, b) = (start + k, start + k + half);
                let (x, y) = (re[b] * cos - im[b] * sin, re[b] * sin + im[b] * cos);
                (re[b], im[b]) = (re[a] - x, im[a] - y);
                (re[a], im[a]) = (re[a] + x, im[a] + y);
            }
        }
        size *= 2;
    }
}

/// the bands of each 10 ms of `pcm`, one after another
pub fn features(pcm: &[i16]) -> Vec<f32> {
    if pcm.len() < FIELD {
        return Vec::new();
    }
    let frames = (pcm.len() - FIELD) / HOP + 1;
    let window: Vec<f32> = (0..FIELD)
        .map(|at| (0.5 - 0.5 * (2.0 * PI * at as f32 / (FIELD - 1) as f32).cos()).powf(0.85))
        .collect();
    let turns: Vec<(f32, f32)> = (0..FFT / 2)
        .map(|at| 2.0 * PI * at as f32 / FFT as f32)
        .map(|angle| (angle.cos(), -angle.sin()))
        .collect();
    let bands = bands();
    let mut found = Vec::with_capacity(frames * BANDS);
    let mut heard = [0f32; FIELD];
    for frame in 0..frames {
        let samples = &pcm[frame * HOP..frame * HOP + FIELD];
        let mean = samples.iter().map(|&value| f32::from(value)).sum::<f32>() / FIELD as f32;
        for (to, &from) in heard.iter_mut().zip(samples) {
            *to = f32::from(from) - mean;
        }
        let (mut re, mut im) = ([0f32; FFT], [0f32; FFT]);
        for at in 0..FIELD {
            let before = heard[at.saturating_sub(1)];
            re[at] = (heard[at] - EMPHASIS * before) * window[at];
        }
        transform(&mut re, &mut im, &turns);
        for (start, weights) in &bands {
            let power: f32 = weights
                .iter()
                .enumerate()
                .map(|(at, weight)| {
                    let bin = start + at;
                    weight * (re[bin] * re[bin] + im[bin] * im[bin])
                })
                .sum();
            found.push(power.max(FLOOR).ln());
        }
    }
    found
}

/// evens out each band over a stretch, as the model is used to
pub fn even(features: &mut [f32]) {
    let frames = features.len() / BANDS;
    if frames < 2 {
        return;
    }
    for band in 0..BANDS {
        let each = || features.iter().skip(band).step_by(BANDS);
        let mean = each().map(|&value| f64::from(value)).sum::<f64>() / frames as f64;
        let spread = each()
            .map(|&value| (f64::from(value) - mean).powi(2))
            .sum::<f64>()
            / (frames - 1) as f64;
        let scale = (spread + 1e-7).sqrt();
        for value in features.iter_mut().skip(band).step_by(BANDS) {
            *value = ((f64::from(*value) - mean) / scale) as f32;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tone_is_loudest_in_its_own_band() {
        let tone: Vec<i16> = (0..RATE)
            .map(|at| ((2.0 * PI * 1_000.0 * at as f32 / RATE as f32).sin() * 8_000.0) as i16)
            .collect();
        let found = features(&tone);
        assert_eq!(found.len() / BANDS, (RATE - FIELD) / HOP + 1);
        let frame = &found[50 * BANDS..51 * BANDS];
        let loudest = (0..BANDS).max_by(|&a, &b| frame[a].total_cmp(&frame[b]));
        // 1 kHz among 82 edges evenly apart in mel from 20 Hz to 8 kHz
        let at = (mel(1_000.0) - mel(20.0)) / (mel(8_000.0) - mel(20.0)) * 81.0 - 1.0;
        assert_eq!(loudest, Some(at.round() as usize));
        assert!(features(&tone[..100]).is_empty());
    }

    #[test]
    fn each_band_is_evened_out() {
        let mut values: Vec<f32> = (0..BANDS * 100)
            .map(|at| (at / BANDS) as f32 * (at % BANDS) as f32)
            .collect();
        even(&mut values);
        let band: Vec<f32> = values.iter().skip(7).step_by(BANDS).copied().collect();
        assert!(band.iter().sum::<f32>().abs() < 1e-2);
        let spread = band.iter().map(|value| value * value).sum::<f32>() / 99.0;
        assert!((spread - 1.0).abs() < 1e-3);
        // and one that says nothing stays quiet
        assert!(values.iter().step_by(BANDS).all(|value| value.abs() < 1e-3));
    }
}
