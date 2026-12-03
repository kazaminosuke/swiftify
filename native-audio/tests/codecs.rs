// SPDX-License-Identifier: GPL-3.0-or-later

#![cfg(feature = "file-codecs")]

use rodio::Source;
use std::{path::Path, time::Duration};
use swiftify_native_audio::decode::open_file;

#[test]
fn decodes_and_seeks_in_ogg_opus_webm_opus_and_webm_vorbis() {
    for file in ["two-tones.opus", "two-tones.webm", "two-tones-vorbis.webm"] {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/audio")
            .join(file);
        let mut source = open_file(&path).unwrap_or_else(|error| panic!("{file}: {error}"));
        assert_eq!(source.channels(), 1, "{file}");
        assert_eq!(source.sample_rate(), 48_000, "{file}");
        let duration = source.total_duration().expect(file).as_millis();
        assert!(
            (1180..=1230).contains(&duration),
            "{file}: duration was {duration} ms"
        );
        let before = source.by_ref().take(4800).collect::<Vec<_>>();
        assert_tone(&before, 440.0, file);

        source.try_seek(Duration::from_millis(800)).unwrap();
        let after = source.by_ref().take(4800).collect::<Vec<_>>();
        assert_tone(&after, 880.0, file);
        let remaining = source.count();
        assert!(
            (13_900..=15_500).contains(&remaining),
            "{file}: {remaining} frames remaining"
        );
    }
}

#[test]
fn webm_opus_seeks_to_the_correct_audio_across_clusters() {
    let file = "seek-across-clusters.webm";
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/audio")
        .join(file);
    let mut source = open_file(&path).expect(file);

    source.try_seek(Duration::from_millis(1_375)).unwrap();
    let after_seek = source.by_ref().take(4_800).collect::<Vec<_>>();
    assert_tone(&after_seek, 880.0, file);
    let remaining = after_seek.len() + source.by_ref().count();
    assert!(
        (77_760..=78_960).contains(&remaining),
        "{file}: {remaining} frames remaining after seek to 1.375 s"
    );

    source.try_seek(Duration::from_millis(80)).unwrap();
    let after_rewind = source.by_ref().take(4_800).collect::<Vec<_>>();
    assert_tone(&after_rewind, 440.0, file);
}

#[test]
fn webm_uses_the_selected_track_instead_of_the_segment_length() {
    let file = "short-default-track.webm";
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/audio")
        .join(file);
    let mut source = open_file(&path).expect(file);
    assert_eq!(source.total_duration(), None);

    let beginning = source.by_ref().take(4800).collect::<Vec<_>>();
    assert_tone(&beginning, 440.0, file);
    let frames = beginning.len() + source.count();
    // Symphonia 0.6.1 does not expose Matroska DiscardPadding. The default
    // stream can therefore contain up to one extra 20 ms Opus packet here.
    assert!(
        (26_640..=27_600).contains(&frames),
        "{file}: {frames} decoded frames"
    );
}

/// The source of the sweep fixtures, at frame `n` of 48 kHz: a rising
/// sweep from 0.2 s to 0.8 s and silence around it. It never repeats, so a
/// decode lines up with it at exactly one offset.
fn sweep(n: i64) -> f32 {
    let t = n as f64 / 48_000.0;
    if (0.2..=0.8).contains(&t) {
        (0.4 * (std::f64::consts::TAU * (200.0 * t + 400.0 * t * t)).sin()) as f32
    } else {
        0.0
    }
}

/// How many frames later than the source `decoded` runs, where its first
/// sample should be the source's frame `start`. The first 1024 frames are
/// left out, for codecs that rebuild their state after a seek.
fn offset_from_sweep(decoded: &[f32], start: i64) -> i64 {
    let cost = |offset: i64| -> f32 {
        (1024..decoded.len().min(1024 + 2048))
            .map(|frame| (decoded[frame] - sweep(start + frame as i64 - offset)).abs())
            .sum()
    };
    (-2048..=2048)
        .min_by(|a, b| cost(*a).total_cmp(&cost(*b)))
        .unwrap()
}

fn sweep_fixture(file: &str) -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/audio")
        .join(file)
}

#[test]
fn local_formats_trim_encoder_delay_and_padding() {
    // Before Symphonia 0.6 decoded everything, Ogg Opus kept its 312-frame
    // pre-skip. Decoding MP3 and Vorbis gaplessly in both decoder and source
    // would cut 47 frames from the start of an MP3 and 457 from its end.
    for file in ["sweep.flac", "sweep.mp3", "sweep.ogg", "sweep.opus"] {
        let source =
            open_file(&sweep_fixture(file)).unwrap_or_else(|error| panic!("{file}: {error}"));
        assert_eq!(
            (source.channels(), source.sample_rate()),
            (1, 48_000),
            "{file}"
        );
        assert_eq!(
            source.total_duration(),
            Some(Duration::from_secs(1)),
            "{file}"
        );
        let decoded = source.collect::<Vec<_>>();
        assert_eq!(decoded.len(), 48_000, "{file}: decoded frames");
        assert_eq!(
            offset_from_sweep(&decoded[8_000..], 8_000),
            0,
            "{file}: frames late"
        );
    }
}

#[test]
fn seeks_land_on_the_requested_frame() {
    // Ogg Vorbis seeks through rodio's Symphonia 0.5 decoder landed 1024
    // frames late. Matroska's millisecond timestamps are not frame exact, so
    // the WebM fixtures are checked by tone instead.
    for file in ["sweep.flac", "sweep.mp3", "sweep.ogg", "sweep.opus"] {
        let mut source =
            open_file(&sweep_fixture(file)).unwrap_or_else(|error| panic!("{file}: {error}"));
        source.try_seek(Duration::from_millis(500)).unwrap();
        let decoded = source.by_ref().take(6_000).collect::<Vec<_>>();
        assert_eq!(decoded.len(), 6_000, "{file}");
        assert_eq!(
            offset_from_sweep(&decoded, 24_000),
            0,
            "{file}: frames late after a seek"
        );
    }
}

#[test]
fn aac_in_mp4_keeps_its_priming() {
    // Symphonia 0.6.1 reads an MP4 edit list but does not apply it, so AAC
    // keeps the encoder's 1024 frames of priming, as it did before. This
    // pins the known behavior; when it changes, AAC timing has been fixed.
    let decoded = open_file(&sweep_fixture("sweep.m4a"))
        .unwrap()
        .collect::<Vec<_>>();
    assert_eq!(offset_from_sweep(&decoded[8_000..], 8_000), 1024);
    // Seeks are exact on that timeline. (The player seeks a freshly opened
    // decoder: Symphonia 0.6.1's MP4 reader cannot seek once it has ended.)
    let mut source = open_file(&sweep_fixture("sweep.m4a")).unwrap();
    source.try_seek(Duration::from_millis(500)).unwrap();
    let decoded = source.by_ref().take(6_000).collect::<Vec<_>>();
    assert_eq!(offset_from_sweep(&decoded, 24_000), 1024);
}

#[test]
fn a_seek_to_the_end_ends_the_stream() {
    // A FLAC seek at or past the end failed with an unexpected end of file.
    for file in [
        "sweep.flac",
        "sweep.mp3",
        "sweep.ogg",
        "sweep.opus",
        "sweep.m4a",
    ] {
        let mut source = open_file(&sweep_fixture(file)).unwrap();
        source
            .try_seek(Duration::from_secs(5))
            .unwrap_or_else(|error| panic!("{file}: {error}"));
        assert!(source.by_ref().take(48_000).count() < 1_200, "{file}");
    }
}

fn assert_tone(samples: &[f32], expected: f32, file: &str) {
    assert_eq!(samples.len(), 4800, "{file}");
    assert!(samples.iter().any(|sample| sample.abs() > 0.03), "{file}");
    let energy_at = |frequency: f32| {
        let mut sine = 0.0;
        let mut cosine = 0.0;
        for (frame, sample) in samples.iter().enumerate() {
            let phase = std::f32::consts::TAU * frequency * frame as f32 / 48_000.0;
            sine += sample * phase.sin();
            cosine += sample * phase.cos();
        }
        sine.powi(2) + cosine.powi(2)
    };
    let other = if expected == 440.0 { 880.0 } else { 440.0 };
    assert!(
        energy_at(expected) > 20.0 * energy_at(other),
        "{file}: expected {expected} Hz, target energy {}, other energy {}",
        energy_at(expected),
        energy_at(other)
    );
}
