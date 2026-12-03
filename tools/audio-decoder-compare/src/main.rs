// SPDX-License-Identifier: GPL-3.0-or-later
//! Decodes the same files through rodio 0.21 (Symphonia 0.5, the decoder local
//! playback used before) and through swiftify-native-audio, and reports what
//! differs: PCM, alignment, duration, seek accuracy and decode time.
//!
//!   audio-decoder-compare compare FILE...
//!   audio-decoder-compare against REFERENCE.wav FILE...
//!   audio-decoder-compare packets FILE [COUNT]   (Symphonia 0.6 packet timing)
//!   audio-decoder-compare decode old|new FILE [REPEAT]   (for /usr/bin/time -v)

use std::{
    env,
    fs::File,
    io::BufReader,
    path::Path,
    process::ExitCode,
    time::{Duration, Instant},
};

use rodio::Source;

type FileSource = Box<dyn Source + Send>;

fn open_old(path: &Path) -> Result<FileSource, String> {
    let file = File::open(path).map_err(|error| error.to_string())?;
    let length = file.metadata().map_err(|error| error.to_string())?.len();
    let mut builder = rodio::Decoder::builder()
        .with_data(BufReader::new(file))
        .with_seekable(true)
        .with_byte_len(length);
    if let Some(extension) = path.extension().and_then(|value| value.to_str()) {
        builder = builder.with_hint(extension);
    }
    Ok(Box::new(
        builder.build().map_err(|error| error.to_string())?,
    ))
}

fn open_new(path: &Path) -> Result<FileSource, String> {
    swiftify_native_audio::decode::open_file(path)
        .map(|source| source as FileSource)
        .map_err(|error| error.to_string())
}

fn open(decoder: &str, path: &Path) -> Result<FileSource, String> {
    match decoder {
        "old" => open_old(path),
        "new" => open_new(path),
        other => Err(format!("unknown decoder {other}")),
    }
}

struct Decoded {
    channels: u16,
    rate: u32,
    duration: Option<Duration>,
    samples: Vec<f32>,
    elapsed: Duration,
}

fn decode(decoder: &str, path: &Path) -> Result<Decoded, String> {
    let started = Instant::now();
    let source = open(decoder, path)?;
    let (channels, rate, duration) = (
        source.channels(),
        source.sample_rate(),
        source.total_duration(),
    );
    let samples: Vec<f32> = source.collect();
    Ok(Decoded {
        channels,
        rate,
        duration,
        samples,
        elapsed: started.elapsed(),
    })
}

/// The frame offset of `b` against `a` that matches best around the middle,
/// then the largest and RMS difference over the overlap at that offset.
fn difference(a: &[f32], b: &[f32], channels: usize) -> (i64, f32, f64) {
    let frames = a.len().min(b.len()) / channels;
    let window = 4096.min(frames / 4);
    let middle = frames / 2;
    let mean_at = |offset: i64| -> f64 {
        let mut total = 0.0f64;
        for frame in middle..middle + window {
            let other = frame as i64 + offset;
            if other < 0 || other as usize >= b.len() / channels {
                return f64::INFINITY;
            }
            for channel in 0..channels {
                total += f64::from(
                    (a[frame * channels + channel] - b[other as usize * channels + channel]).abs(),
                );
            }
        }
        total
    };
    let offset = (-2048i64..=2048)
        .min_by(|x, y| mean_at(*x).total_cmp(&mean_at(*y)))
        .unwrap_or(0);
    let mut largest = 0.0f32;
    let mut squares = 0.0f64;
    let mut count = 0usize;
    for frame in 0..frames {
        let other = frame as i64 + offset;
        if other < 0 || other as usize >= b.len() / channels {
            continue;
        }
        for channel in 0..channels {
            let delta = a[frame * channels + channel] - b[other as usize * channels + channel];
            largest = largest.max(delta.abs());
            squares += f64::from(delta) * f64::from(delta);
            count += 1;
        }
    }
    (offset, largest, (squares / count.max(1) as f64).sqrt())
}

/// After a seek: where the output really starts relative to the requested
/// time, in frames (the clock error), and the largest difference from a
/// whole-file decode by the same decoder once 1024 frames of codec warm-up
/// have passed.
fn seek_error(
    decoder: &str,
    path: &Path,
    whole: &Decoded,
    seconds: f64,
) -> Result<(i64, f32, Duration), String> {
    let mut source = open(decoder, path)?;
    let started = Instant::now();
    source
        .try_seek(Duration::from_secs_f64(seconds))
        .map_err(|error| format!("{error:?}"))?;
    let channels = usize::from(whole.channels);
    let read: Vec<f32> = source.by_ref().take(4096 * channels).collect();
    let elapsed = started.elapsed();
    let target = (seconds * f64::from(whole.rate)).round() as i64;
    let warm = 1024usize;
    let frames = read.len() / channels;
    if frames <= warm + 256 {
        return Err(format!("only {frames} frames after the seek"));
    }
    let total = whole.samples.len() / channels;
    let cost = |offset: i64| -> f64 {
        let mut sum = 0.0f64;
        for frame in warm..frames {
            let other = target + offset + frame as i64;
            if other < 0 || other as usize >= total {
                return f64::INFINITY;
            }
            for channel in 0..channels {
                sum += f64::from(
                    (read[frame * channels + channel]
                        - whole.samples[other as usize * channels + channel])
                        .abs(),
                );
            }
        }
        sum
    };
    let offset = (-4096i64..=4096)
        .min_by(|x, y| cost(*x).total_cmp(&cost(*y)))
        .unwrap_or(0);
    let mut largest = 0.0f32;
    for frame in warm..frames {
        let other = (target + offset + frame as i64) as usize;
        for channel in 0..channels {
            largest = largest.max(
                (read[frame * channels + channel] - whole.samples[other * channels + channel])
                    .abs(),
            );
        }
    }
    Ok((offset, largest, elapsed))
}

fn compare(path: &Path) {
    let name = path
        .file_name()
        .and_then(|value| value.to_str())
        .unwrap_or("?");
    let new = match decode("new", path) {
        Ok(new) => new,
        Err(error) => {
            println!("{{\"file\":\"{name}\",\"new_error\":\"{error}\"}}");
            return;
        }
    };
    let seeks = [0.5, 3.21, 7.77, 12.0, 17.5, 25.0];
    let seek_report = |decoder: &str, whole: &Decoded| -> String {
        seeks
            .iter()
            .map(|seconds| match seek_error(decoder, path, whole, *seconds) {
                Ok((offset, largest, elapsed)) => format!(
                    "[{seconds},{offset},{largest:.6},{:.3}]",
                    elapsed.as_secs_f64() * 1000.0
                ),
                Err(error) => format!("[{seconds},\"{error}\"]"),
            })
            .collect::<Vec<_>>()
            .join(",")
    };
    let new_seeks = seek_report("new", &new);
    let mut line = format!(
        "{{\"file\":\"{name}\",\"new\":{{\"channels\":{},\"rate\":{},\"frames\":{},\"duration_ms\":{},\"decode_ms\":{:.2},\"seeks\":[{new_seeks}]}}",
        new.channels,
        new.rate,
        new.samples.len() / usize::from(new.channels.max(1)),
        new.duration.map_or(-1, |value| value.as_millis() as i64),
        new.elapsed.as_secs_f64() * 1000.0,
    );
    match decode("old", path) {
        Ok(old) => {
            let old_seeks = seek_report("old", &old);
            let (offset, largest, rms) =
                difference(&old.samples, &new.samples, usize::from(old.channels.max(1)));
            line += &format!(
                ",\"old\":{{\"channels\":{},\"rate\":{},\"frames\":{},\"duration_ms\":{},\"decode_ms\":{:.2},\"seeks\":[{old_seeks}]}},\"new_vs_old\":{{\"offset_frames\":{offset},\"max_abs\":{largest:.8},\"rms\":{rms:.10}}}",
                old.channels,
                old.rate,
                old.samples.len() / usize::from(old.channels.max(1)),
                old.duration.map_or(-1, |value| value.as_millis() as i64),
                old.elapsed.as_secs_f64() * 1000.0,
            );
        }
        Err(error) => line += &format!(",\"old_error\":\"{error}\""),
    }
    println!("{line}}}");
}

/// How each decoder's output of `path` lines up with an uncompressed decode
/// of the source signal: the offset (encoder plus decoder delay left in the
/// output; zero when priming and padding are trimmed), the frame count
/// difference, and how far the aligned samples are from the reference.
fn against(reference: &Decoded, path: &Path) {
    let name = path
        .file_name()
        .and_then(|value| value.to_str())
        .unwrap_or("?");
    let mut line = format!("{{\"file\":\"{name}\"");
    for decoder in ["new", "old"] {
        match decode(decoder, path) {
            Ok(decoded)
                if decoded.rate == reference.rate && decoded.channels == reference.channels =>
            {
                let channels = usize::from(decoded.channels.max(1));
                let (offset, largest, rms) =
                    difference(&reference.samples, &decoded.samples, channels);
                let extra = (decoded.samples.len() / channels) as i64
                    - (reference.samples.len() / channels) as i64;
                line += &format!(
                    ",\"{decoder}\":{{\"offset_frames\":{offset},\"extra_frames\":{extra},\"max_abs\":{largest:.6},\"rms\":{rms:.8}}}"
                );
            }
            Ok(decoded) => {
                line += &format!(
                    ",\"{decoder}\":\"{} Hz, {} channels\"",
                    decoded.rate, decoded.channels
                )
            }
            Err(error) => line += &format!(",\"{decoder}_error\":\"{error}\""),
        }
    }
    println!("{line}}}");
}

/// The first and last packets the Symphonia 0.6 demuxer returns, with the
/// timing fields a decoder must apply: pts, duration and trims, in track ticks.
fn packets(path: &Path, count: usize) -> Result<(), String> {
    use symphonia::core::formats::{
        FormatOptions, TrackType,
        probe::{Hint, Probe},
    };
    let mut probe = Probe::default();
    symphonia::default::register_enabled_formats(&mut probe);
    probe.register_format::<symphonia_format_mkv::MkvReader<'_>>();
    let file = File::open(path).map_err(|error| error.to_string())?;
    let stream = symphonia::core::io::MediaSourceStream::new(Box::new(file), Default::default());
    let mut format = probe
        .probe(
            &Hint::new(),
            stream,
            FormatOptions::default(),
            Default::default(),
        )
        .map_err(|error| error.to_string())?;
    let track = format
        .default_track(TrackType::Audio)
        .ok_or("no audio track")?;
    println!(
        "track {} time_base {:?} delay {:?} padding {:?} frames {:?} duration {:?}",
        track.id, track.time_base, track.delay, track.padding, track.num_frames, track.duration
    );
    let id = track.id;
    // Decoded frame counts show whether the decoder trims by itself. (The
    // Opus decoder is not in this registry; those packets show an error.)
    let mut decoder = track
        .codec_params
        .as_ref()
        .and_then(|params| params.audio())
        .and_then(|params| {
            symphonia::default::get_codecs()
                .make_audio_decoder(params, &Default::default())
                .ok()
        });
    let mut tail = std::collections::VecDeque::new();
    let mut index = 0usize;
    while let Some(packet) = format.next_packet().map_err(|error| error.to_string())? {
        if packet.track_id != id {
            continue;
        }
        let decoded = match decoder
            .as_mut()
            .map(|decoder| decoder.decode(&packet).map(|audio| audio.frames()))
        {
            Some(Ok(frames)) => frames.to_string(),
            Some(Err(error)) => format!("error ({error})"),
            None => "no decoder".to_owned(),
        };
        let line = format!(
            "#{index} pts {} dur {} trim_start {} trim_end {} decoded {decoded}",
            packet.pts.get(),
            packet.dur.get(),
            packet.trim_start.get(),
            packet.trim_end.get()
        );
        if index < count {
            println!("{line}");
        } else {
            tail.push_back(line);
            if tail.len() > count {
                tail.pop_front();
            }
        }
        index += 1;
    }
    println!("...");
    for line in tail {
        println!("{line}");
    }
    Ok(())
}

fn main() -> ExitCode {
    let arguments: Vec<String> = env::args().skip(1).collect();
    match arguments.first().map(String::as_str) {
        Some("compare") if arguments.len() > 1 => {
            for file in &arguments[1..] {
                compare(Path::new(file));
            }
            ExitCode::SUCCESS
        }
        Some("against") if arguments.len() > 2 => {
            let reference = match decode("new", Path::new(&arguments[1])) {
                Ok(reference) => reference,
                Err(error) => {
                    eprintln!("{error}");
                    return ExitCode::FAILURE;
                }
            };
            for file in &arguments[2..] {
                against(&reference, Path::new(file));
            }
            ExitCode::SUCCESS
        }
        Some("packets") if arguments.len() >= 2 => {
            let count = arguments
                .get(2)
                .and_then(|value| value.parse().ok())
                .unwrap_or(4);
            match packets(Path::new(&arguments[1]), count) {
                Ok(()) => ExitCode::SUCCESS,
                Err(error) => {
                    eprintln!("{error}");
                    ExitCode::FAILURE
                }
            }
        }
        Some("decode") if arguments.len() >= 3 => {
            let repeat: usize = arguments
                .get(3)
                .and_then(|value| value.parse().ok())
                .unwrap_or(1);
            let mut best = Duration::MAX;
            let mut frames = 0;
            for _ in 0..repeat {
                match decode(&arguments[1], Path::new(&arguments[2])) {
                    Ok(decoded) => {
                        best = best.min(decoded.elapsed);
                        frames = decoded.samples.len() / usize::from(decoded.channels.max(1));
                    }
                    Err(error) => {
                        eprintln!("{error}");
                        return ExitCode::FAILURE;
                    }
                }
            }
            println!(
                "{} {} frames={frames} best_ms={:.2}",
                arguments[1],
                arguments[2],
                best.as_secs_f64() * 1000.0
            );
            ExitCode::SUCCESS
        }
        _ => {
            eprintln!(
                "usage: audio-decoder-compare compare FILE... | against REFERENCE FILE... | decode old|new FILE [REPEAT]"
            );
            ExitCode::FAILURE
        }
    }
}
