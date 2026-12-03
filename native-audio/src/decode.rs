// SPDX-License-Identifier: GPL-3.0-or-later

use std::{error::Error as StdError, fmt, io, path::Path, sync::LazyLock, time::Duration};

use rodio::{Source, source::SeekError};
use symphonia::core::{
    codecs::audio::{
        AudioCodecId, AudioCodecParameters, AudioDecoder, AudioDecoderOptions,
        well_known::{
            CODEC_ID_AAC, CODEC_ID_MP1, CODEC_ID_MP2, CODEC_ID_MP3, CODEC_ID_OPUS, CODEC_ID_VORBIS,
        },
    },
    errors::{Error, SeekErrorKind},
    formats::{
        FormatOptions, FormatReader, SeekMode, SeekTo, Track, TrackType,
        probe::{Hint, Probe},
    },
    io::MediaSourceStream,
    units::{Time, TimeBase, Timestamp},
};
use symphonia_format_mkv::MkvReader;
use symphonia_opus::OpusDecoder;

use crate::media::{MediaInput, ReadFailure, open_regular_file};

pub type FileSource = Box<dyn Source + Send>;

/// Every container Swiftify plays, from one Symphonia. The Matroska reader is
/// the vendored one, which also reads YouTube's WebM.
static PROBE: LazyLock<Probe> = LazyLock::new(|| {
    let mut probe = Probe::default();
    symphonia::default::register_enabled_formats(&mut probe);
    probe.register_format::<MkvReader<'_>>();
    probe
});

/// The probe that opens every format the decoder plays, for reading tags.
pub fn probe() -> &'static Probe {
    &PROBE
}

/// How long `track` runs by what its container says: the track's duration
/// or frame count, or, for the only track in it, the whole media's (a WebM
/// segment's). `rate` is the decoded sample rate. Ogg Opus counts its
/// pre-skip here; DemuxedSource takes that off once it knows.
pub fn container_duration(format: &dyn FormatReader, track: &Track, rate: u32) -> Option<Duration> {
    let to_duration = |time: Time| Duration::try_from_secs_f64(time.as_secs_f64()).ok();
    track
        .time_base
        .zip(track.duration)
        .and_then(|(time_base, duration)| time_base.calc_duration(duration))
        .and_then(to_duration)
        .or_else(|| {
            let frames = track.num_frames?;
            Duration::try_from_secs_f64(frames as f64 / f64::from(rate.max(1))).ok()
        })
        .or_else(|| {
            // A segment's duration describes all its tracks together.
            if format.tracks().len() != 1 {
                return None;
            }
            let media = format.media_info();
            to_duration(media.time_base?.calc_duration(media.duration?)?)
        })
}

/// Corrupt packets in a row before a stream counts as undecodable. Damaged
/// MP3 frames are common in local files, and skipping a few is inaudible.
const MAX_BAD_PACKETS: u32 = 64;

/// Why media could not be opened for decoding. It carries no input details
/// (paths, URLs), so it can be logged.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DecoderError {
    Io(io::ErrorKind),
    UnrecognizedFormat,
    Invalid(&'static str),
    Limit(&'static str),
}

impl fmt::Display for DecoderError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(kind) => write!(f, "{kind}"),
            Self::UnrecognizedFormat => f.write_str("unrecognized format"),
            Self::Invalid(message) | Self::Limit(message) => f.write_str(message),
        }
    }
}

impl StdError for DecoderError {}

/// Opens a regular file for both Qt's existing DSP path and the native engine.
pub fn open_file(path: &Path) -> Result<FileSource, DecoderError> {
    open_media(open_regular_file(path).map_err(file_error)?)
}

pub fn open_media(mut input: MediaInput) -> Result<FileSource, DecoderError> {
    let mut hint = Hint::new();
    if let Some(extension) = input.extension.take() {
        hint.with_extension(&extension);
    }
    let failure = input.failure.clone();
    let stream = MediaSourceStream::new(Box::new(input), Default::default());
    DemuxedSource::open(stream, &hint, failure)
        .map(|source| Box::new(source) as FileSource)
        .map_err(demux_error)
}

fn file_error(error: io::Error) -> DecoderError {
    DecoderError::Io(error.kind())
}

fn demux_error(error: Error) -> DecoderError {
    match error {
        Error::IoError(error) => file_error(error),
        Error::DecodeError(message) => DecoderError::Invalid(message),
        Error::LimitError(message) => DecoderError::Limit(message),
        Error::SeekError(_) => DecoderError::Invalid("could not position the audio stream"),
        Error::Unsupported(_) => DecoderError::UnrecognizedFormat,
        _ => DecoderError::Invalid("could not decode the audio stream"),
    }
}

fn make_decoder(params: &AudioCodecParameters) -> Result<Box<dyn AudioDecoder>, Error> {
    // DemuxedSource applies every packet's trims itself. Symphonia's MP3 and
    // Vorbis decoders would trim too, and its MP3 reader counts trimmed
    // frames in the packet duration where Ogg does not, so their own gapless
    // handling cannot be told apart from none.
    let options = AudioDecoderOptions::default().gapless(false);
    if params.codec == CODEC_ID_OPUS {
        return Ok(Box::new(OpusDecoder::try_new(params, &options)?));
    }
    symphonia::default::get_codecs().make_audio_decoder(params, &options)
}

/// How much audio before a seek target a codec must decode to rebuild its
/// state. Lossless codecs and PCM decode every packet on its own.
fn seek_preroll(codec: AudioCodecId) -> Duration {
    match codec {
        CODEC_ID_OPUS => Duration::from_millis(80),
        // Vorbis and AAC overlap each block with the previous one. An MP3
        // frame may take its data from up to 511 bytes of earlier frames.
        CODEC_ID_VORBIS | CODEC_ID_AAC | CODEC_ID_MP1 | CODEC_ID_MP2 | CODEC_ID_MP3 => {
            Duration::from_millis(100)
        }
        _ => Duration::ZERO,
    }
}

struct DemuxedSource {
    format: Box<dyn FormatReader>,
    decoder: Box<dyn AudioDecoder>,
    seek_preroll: Duration,
    track: u32,
    rate: u32,
    channels: u16,
    time_base: TimeBase,
    duration: Option<Duration>,
    /// Encoder delay the demuxer reports on the track but leaves on the
    /// timeline: Symphonia 0.6's Ogg Opus reader puts the pre-skip at
    /// timestamp zero without trimming it.
    lead_in: LeadIn,
    pcm: Vec<f32>,
    cursor: usize,
    /// Where output starts, on the media timeline (lead-in excluded).
    target_ns: i128,
    bad_packets: u32,
    /// Vorbis's first block after a reset has no previous block to overlap,
    /// so its output is not audio. Ogg trims it; Matroska does not.
    discard_first_block: bool,
    discards_first_block: bool,
    ended: bool,
    failure: ReadFailure,
}

#[derive(Clone, Copy)]
enum LeadIn {
    /// Decided from the first packet: `frames` of reported delay.
    Undecided {
        frames: u32,
    },
    Nanos(i128),
}

impl DemuxedSource {
    fn open(
        stream: MediaSourceStream<'static>,
        hint: &Hint,
        failure: ReadFailure,
    ) -> Result<Self, Error> {
        let format = PROBE.probe(hint, stream, FormatOptions::default(), Default::default())?;
        let track = format
            .default_track(TrackType::Audio)
            .ok_or(Error::Unsupported("no audio track"))?;
        let params = track
            .codec_params
            .as_ref()
            .and_then(|params| params.audio())
            .ok_or(Error::Unsupported("audio parameters unavailable"))?;
        let decoder = make_decoder(params)?;
        let seek_preroll = seek_preroll(params.codec);
        let discards_first_block = params.codec == CODEC_ID_VORBIS;
        let time_base = track
            .time_base
            .ok_or(Error::Unsupported("no audio time base"))?;
        let decoded = decoder.codec_params();
        let rate = decoded
            .sample_rate
            .ok_or(Error::Unsupported("no decoded sample rate"))?;
        let channels = decoded
            .channels
            .as_ref()
            .ok_or(Error::Unsupported("no decoded channels"))?
            .count() as u16;
        let duration = container_duration(format.as_ref(), track, rate);
        let lead_in = LeadIn::Undecided {
            frames: track.delay.unwrap_or(0),
        };
        let mut source = Self {
            track: track.id,
            format,
            decoder,
            seek_preroll,
            rate,
            channels,
            time_base,
            duration,
            lead_in,
            pcm: Vec::new(),
            cursor: 0,
            target_ns: 0,
            bad_packets: 0,
            discard_first_block: discards_first_block,
            discards_first_block,
            ended: false,
            failure,
        };
        source.fill()?;
        if source.ended {
            return Err(Error::DecodeError("empty audio track"));
        }
        if let (LeadIn::Nanos(lead), Some(duration)) = (source.lead_in, source.duration) {
            // That duration counted the delay as media.
            source.duration = Some(duration.saturating_sub(Duration::from_nanos(lead as u64)));
        }
        Ok(source)
    }

    fn frames(&self, nanos: i128) -> usize {
        // Container ticks need not be frames. Round away jitter from tick quantization.
        ((nanos.max(0) * i128::from(self.rate) + 500_000_000) / 1_000_000_000)
            .min(usize::MAX as i128) as usize
    }

    fn lead_in_nanos(&mut self, pts: Timestamp, trimmed: bool) -> i128 {
        match self.lead_in {
            LeadIn::Nanos(lead) => lead,
            LeadIn::Undecided { frames } => {
                // A demuxer that handles the delay itself starts before zero
                // or trims the first packet. Otherwise the delay is media.
                let lead = if frames > 0 && pts == Timestamp::ZERO && !trimmed {
                    i128::from(frames) * 1_000_000_000 / i128::from(self.rate)
                } else {
                    0
                };
                self.lead_in = LeadIn::Nanos(lead);
                lead
            }
        }
    }

    fn finish(&mut self) {
        self.pcm.clear();
        self.cursor = 0;
        self.ended = true;
    }

    /// The decoder for the track's current parameters, after a chained
    /// stream starts a new one. A new format would change the output, so it ends.
    fn reset_decoder(&mut self) -> Result<(), Error> {
        let params = self
            .format
            .tracks()
            .iter()
            .find(|track| track.id == self.track)
            .and_then(|track| track.codec_params.as_ref()?.audio())
            .ok_or(Error::ResetRequired)?;
        let decoder = make_decoder(params)?;
        let decoded = decoder.codec_params();
        if decoded.sample_rate != Some(self.rate)
            || decoded
                .channels
                .as_ref()
                .map(|channels| channels.count() as u16)
                != Some(self.channels)
        {
            return Err(Error::ResetRequired);
        }
        self.decoder = decoder;
        self.discard_first_block = self.discards_first_block;
        Ok(())
    }

    fn fill(&mut self) -> Result<(), Error> {
        while !self.ended && self.cursor >= self.pcm.len() {
            let packet = match self.format.next_packet() {
                Ok(Some(packet)) => packet,
                Ok(None) => {
                    self.ended = true;
                    break;
                }
                Err(Error::ResetRequired) => {
                    self.reset_decoder()?;
                    continue;
                }
                // A file that stops inside its last packet. Readers that
                // lose their input record that failure themselves.
                Err(Error::IoError(error)) if error.kind() == io::ErrorKind::UnexpectedEof => {
                    self.ended = true;
                    break;
                }
                Err(error) => return Err(error),
            };
            if packet.track_id != self.track {
                continue;
            }
            let lead = self.lead_in_nanos(packet.pts, !packet.trim_start.is_zero());
            let timestamp = self
                .time_base
                .calc_time(packet.pts)
                .ok_or(Error::DecodeError("audio packet timestamp out of range"))?
                .as_nanos()
                - lead;
            let skip = self.frames(self.target_ns - timestamp).max(
                self.frames(
                    self.time_base
                        .calc_duration_saturating(packet.trim_start)
                        .as_nanos(),
                ),
            );
            let padding = self.frames(
                self.time_base
                    .calc_duration_saturating(packet.trim_end)
                    .as_nanos(),
            );
            let audio = match self.decoder.decode(&packet) {
                Ok(audio) => {
                    self.bad_packets = 0;
                    audio
                }
                Err(Error::DecodeError(message)) => {
                    self.bad_packets += 1;
                    if self.bad_packets > MAX_BAD_PACKETS {
                        return Err(Error::DecodeError(message));
                    }
                    continue;
                }
                Err(Error::ResetRequired) => {
                    self.reset_decoder()?;
                    continue;
                }
                Err(error) => return Err(error),
            };
            if std::mem::take(&mut self.discard_first_block) {
                continue;
            }
            let frames = audio.frames().saturating_sub(padding);
            if skip >= frames {
                continue;
            }
            self.pcm.clear();
            audio.copy_to_vec_interleaved(&mut self.pcm);
            self.pcm.truncate(frames * usize::from(self.channels));
            self.cursor = skip * usize::from(self.channels);
        }
        Ok(())
    }
}

impl Iterator for DemuxedSource {
    type Item = f32;

    fn next(&mut self) -> Option<Self::Item> {
        if let Err(error) = self.fill() {
            let kind = match error {
                Error::IoError(error) => error.kind(),
                _ => io::ErrorKind::InvalidData,
            };
            self.failure.record(kind);
            self.ended = true;
            return None;
        }
        let sample = *self.pcm.get(self.cursor)?;
        self.cursor += 1;
        Some(sample)
    }
}

impl Source for DemuxedSource {
    fn current_span_len(&self) -> Option<usize> {
        None
    }
    fn channels(&self) -> u16 {
        self.channels
    }
    fn sample_rate(&self) -> u32 {
        self.rate
    }
    fn total_duration(&self) -> Option<Duration> {
        self.duration
    }

    fn try_seek(&mut self, position: Duration) -> Result<(), SeekError> {
        let target = self
            .duration
            .map_or(position, |duration| position.min(duration));
        let lead = match self.lead_in {
            LeadIn::Nanos(lead) => Duration::from_nanos(lead as u64),
            LeadIn::Undecided { .. } => Duration::ZERO,
        };
        let preroll = (target + lead).saturating_sub(self.seek_preroll);
        let time = Time::try_from_nanos_u128(preroll.as_nanos())
            .ok_or_else(|| seek_error("audio seek time out of range"))?;
        let seeked = self.format.seek(
            SeekMode::Accurate,
            SeekTo::Time {
                time,
                track_id: Some(self.track),
            },
        );
        match seeked {
            Ok(_) => {}
            // A seek to the end, or past the last packet of a file shorter
            // than it says: there is nothing left to play.
            Err(Error::SeekError(SeekErrorKind::OutOfRange)) => {
                self.finish();
                return Ok(());
            }
            Err(Error::IoError(error)) if error.kind() == io::ErrorKind::UnexpectedEof => {
                self.finish();
                return Ok(());
            }
            Err(error) => return Err(seek_error(error)),
        }
        self.decoder.reset();
        self.discard_first_block = self.discards_first_block;
        self.target_ns = target.as_nanos() as i128;
        self.pcm.clear();
        self.cursor = 0;
        self.bad_packets = 0;
        self.ended = false;
        self.fill().map_err(seek_error)
    }
}

fn seek_error(error: impl ToString) -> SeekError {
    SeekError::Other(Box::new(io::Error::other(error.to_string())))
}
