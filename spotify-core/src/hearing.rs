/*
 * Swiftify, a spotify player for desktop
 * Copyright (C) 2026  Swiftify contributors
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

//! A song as a speech model hears it: one channel at 16 kHz, held in memory
//! while its lyrics are timed and never written anywhere.

use std::f64::consts::PI;

use rodio::Source;
use swiftify_native_audio::media::MediaCancellation;

use crate::file_playback::PlaybackMedia;

const RATE: u32 = 16_000;
/// a song longer than this isn't heard to its end
const LONGEST_SECONDS: usize = 15 * 60;
/// how many zero crossings of the filter lie to either side
const CROSSINGS: f64 = 16.0;
/// where the filter starts to take away, as a part of what there is room for
const PASSED: f64 = 0.94;

/// the whole of a recording, or an error once `cancellation` is cancelled
pub(crate) fn hear(media: &PlaybackMedia, cancellation: &MediaCancellation) -> Result<Vec<i16>, String> {
    let (heard, failure) = read(media, cancellation)?;
    // a read that fails ends the sound as its end would, and words would be
    // found in whatever came before
    match failure {
        Some(failure) => Err(failure),
        None => Ok(heard),
    }
}

/// as much of a recording as could be read
#[cfg(test)]
pub(crate) fn hear_what_can_be(media: &PlaybackMedia, cancellation: &MediaCancellation) -> Result<Vec<i16>, String> {
    read(media, cancellation).map(|(heard, _)| heard)
}

/// what could be read, and what ended it before its end
fn read(media: &PlaybackMedia, cancellation: &MediaCancellation) -> Result<(Vec<i16>, Option<String>), String> {
    let opened = media.open(cancellation.clone())?;
    let (decoder, failure) = (opened.decoder, opened.failure);
    let channels = usize::from(decoder.channels().max(1));
    let mut converter = Converter::new(decoder.sample_rate());
    let mut heard = Vec::new();
    let mut samples = decoder.into_iter();
    let mut block = Vec::with_capacity(8_192);
    while heard.len() < LONGEST_SECONDS * RATE as usize {
        if cancellation.is_cancelled() {
            return Err("cancelled".to_owned());
        }
        block.clear();
        for _ in 0..8_192 {
            let Some(first) = samples.next() else { break };
            let mut sum = first;
            for _ in 1..channels {
                sum += samples.next().unwrap_or(0.0);
            }
            block.push(sum / channels as f32);
        }
        if block.is_empty() {
            break;
        }
        converter.push(&block, &mut heard);
    }
    if cancellation.is_cancelled() {
        return Err("cancelled".to_owned());
    }
    let failure = failure.kind().map(|kind| format!("could not read audio input: {kind}"));
    converter.finish(&mut heard);
    Ok((heard, failure))
}

/// one channel at any rate to 16 kHz: a windowed sinc, worked out once for
/// each of the places an output sample can fall between two input samples
struct Converter {
    /// `rate` is to 16 kHz as `step` is to `phases`
    step: usize,
    phases: usize,
    taps: usize,
    filter: Vec<f32>,
    waiting: Vec<f32>,
    /// where the next output sample falls in `waiting`, in phases
    at: usize,
}

impl Converter {
    fn new(rate: u32) -> Self {
        let rate = rate.max(1);
        let shared = gcd(rate, RATE);
        let step = (rate / shared) as usize;
        let phases = (RATE / shared) as usize;
        // in cycles per input sample
        let cutoff = 0.5 * PASSED * f64::from(rate.min(RATE)) / f64::from(rate);
        let half = (CROSSINGS / (2.0 * cutoff)).ceil() as usize;
        let taps = 2 * half;
        let mut filter = Vec::with_capacity(phases * taps);
        for phase in 0..phases {
            let fraction = phase as f64 / phases as f64;
            let mut row: Vec<f64> = (0..taps)
                .map(|tap| {
                    let distance = tap as f64 - (half as f64 - 1.0) - fraction;
                    let angle = 2.0 * PI * cutoff * distance;
                    let sinc = if angle.abs() < 1e-9 { 1.0 } else { angle.sin() / angle };
                    let window = 0.5 + 0.5 * (PI * distance / half as f64).clamp(-PI, PI).cos();
                    sinc * window
                })
                .collect();
            let total: f64 = row.iter().sum();
            row.iter_mut().for_each(|value| *value /= total);
            filter.extend(row.iter().map(|&value| value as f32));
        }
        // the first output sample is the first input sample
        Self { step, phases, taps, filter, waiting: vec![0.0; half - 1], at: 0 }
    }

    fn push(&mut self, samples: &[f32], heard: &mut Vec<i16>) {
        self.waiting.extend_from_slice(samples);
        loop {
            let first = self.at / self.phases;
            let Some(window) = self.waiting.get(first..first + self.taps) else { break };
            let phase = self.at % self.phases;
            let filter = &self.filter[phase * self.taps..(phase + 1) * self.taps];
            let value: f32 = window.iter().zip(filter).map(|(a, b)| a * b).sum();
            heard.push((value * 32_768.0).round().clamp(-32_768.0, 32_767.0) as i16);
            self.at += self.step;
        }
        let spent = (self.at / self.phases).min(self.waiting.len());
        self.waiting.drain(..spent);
        self.at -= spent * self.phases;
    }

    fn finish(mut self, heard: &mut Vec<i16>) {
        let rest = vec![0.0; self.taps / 2];
        self.push(&rest, heard);
    }
}

fn gcd(a: u32, b: u32) -> u32 {
    if b == 0 { a } else { gcd(b, a % b) }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(rate: u32, hertz: f64, seconds: f64) -> Vec<f32> {
        (0..(f64::from(rate) * seconds) as usize)
            .map(|index| (0.5 * (2.0 * PI * hertz * index as f64 / f64::from(rate)).sin()) as f32)
            .collect()
    }

    fn converted(rate: u32, samples: &[f32]) -> Vec<i16> {
        let mut converter = Converter::new(rate);
        let mut heard = Vec::new();
        for block in samples.chunks(1_000) {
            converter.push(block, &mut heard);
        }
        converter.finish(&mut heard);
        heard
    }

    fn loudness(samples: &[i16]) -> f64 {
        let middle = &samples[samples.len() / 4..samples.len() * 3 / 4];
        (middle.iter().map(|&value| f64::from(value).powi(2)).sum::<f64>() / middle.len() as f64).sqrt() / 32_768.0
    }

    #[test]
    fn a_tone_keeps_its_pitch_its_level_and_its_length() {
        for rate in [44_100, 48_000, 96_000, 22_050, 16_000, 11_025] {
            let heard = converted(rate, &tone(rate, 440.0, 1.0));
            assert!(heard.len().abs_diff(16_000) <= 2, "{rate}: {}", heard.len());
            let level = loudness(&heard);
            assert!((level - 0.5 / 2f64.sqrt()).abs() < 0.005, "{rate}: {level}");
            // in step with the tone as it would be at 16 kHz
            let worst = tone(16_000, 440.0, 1.0)[2_000..14_000]
                .iter()
                .zip(&heard[2_000..14_000])
                .map(|(&wanted, &got)| (wanted - f32::from(got) / 32_768.0).abs())
                .fold(0.0, f32::max);
            assert!(worst < 0.01, "{rate}: {worst}");
        }
    }

    #[test]
    fn what_16_khz_cannot_hold_is_taken_away() {
        for rate in [44_100, 48_000] {
            let level = loudness(&converted(rate, &tone(rate, 10_000.0, 0.5)));
            assert!(level < 0.001, "{rate}: {level}");
        }
    }

    #[test]
    fn a_file_is_heard_in_one_channel_and_can_be_stopped() {
        let file = tempfile::Builder::new().suffix(".wav").tempfile().unwrap();
        let spec = hound::WavSpec { channels: 2, sample_rate: 48_000, bits_per_sample: 16, sample_format: hound::SampleFormat::Int };
        let mut writer = hound::WavWriter::create(file.path(), spec).unwrap();
        for value in tone(48_000, 440.0, 0.5) {
            // the same tone, on one side only
            writer.write_sample((value * 32_000.0) as i16).unwrap();
            writer.write_sample(0i16).unwrap();
        }
        writer.finalize().unwrap();
        let media = PlaybackMedia::File(file.path().to_owned());
        let heard = hear(&media, &MediaCancellation::default()).unwrap();
        assert!(heard.len().abs_diff(8_000) <= 2, "{}", heard.len());
        assert!((loudness(&heard) - 0.25 / 2f64.sqrt()).abs() < 0.01);

        // half of it, and then a refusal
        struct Cut(std::path::PathBuf);
        impl swiftify_native_audio::media::MediaProvider for Cut {
            fn open(&self) -> std::io::Result<swiftify_native_audio::media::MediaInput> {
                struct Half(std::io::Cursor<Vec<u8>>, u64);
                impl std::io::Read for Half {
                    fn read(&mut self, out: &mut [u8]) -> std::io::Result<usize> {
                        if self.0.position() >= self.1 {
                            return Err(std::io::ErrorKind::PermissionDenied.into());
                        }
                        self.0.read(out)
                    }
                }
                impl std::io::Seek for Half {
                    fn seek(&mut self, to: std::io::SeekFrom) -> std::io::Result<u64> {
                        self.0.seek(to)
                    }
                }
                let bytes = std::fs::read(&self.0)?;
                let len = bytes.len() as u64;
                let half = Half(std::io::Cursor::new(bytes), len / 2);
                Ok(swiftify_native_audio::media::MediaInput::new(half, Some(len), Some("wav".to_owned())))
            }
        }
        let cut = PlaybackMedia::Provider(std::sync::Arc::new(Cut(file.path().to_owned())));
        assert!(hear(&cut, &MediaCancellation::default()).is_err());

        let stopped = MediaCancellation::default();
        stopped.cancel();
        assert!(hear(&media, &stopped).is_err());
    }
}
