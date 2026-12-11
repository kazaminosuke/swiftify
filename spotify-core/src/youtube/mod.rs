// SPDX-License-Identifier: GPL-3.0-or-later

mod catalogue;
mod lrclib;
mod resolver;
mod transport;

use std::{
    path::PathBuf,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use reqwest::Url;
use serde_json::{Value, json};
use swiftify_native_audio::media::MediaCancellation;
use tokio::{runtime::Handle, sync::watch};

use crate::{
    automix::Automix,
    file_playback::PlaybackMedia,
    http_audio::{HttpAudio, valid_cdn_url},
};
use resolver::{Resolver, challenge_token, signature_token};
use transport::{Auth, Bundle, Transport};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum YoutubeError {
    InvalidRequest,
    Credentials,
    Denied,
    Unavailable,
    Response,
    HttpStatus(u16),
    Locator,
    Network,
    Player,
}

impl std::fmt::Display for YoutubeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if let Self::HttpStatus(code) = self {
            return write!(f, "YouTube Music returned HTTP {code}.");
        }
        f.write_str(match self {
            Self::InvalidRequest => "Invalid YouTube Music request.",
            Self::Credentials => "YouTube Music did not confirm the supplied signed-in session.",
            Self::Denied => "YouTube Music refused this request.",
            Self::Unavailable => "This item is unavailable on YouTube Music.",
            Self::Response => "YouTube Music returned an unexpected response.",
            Self::Locator => "YouTube Music returned an unsupported audio locator.",
            Self::HttpStatus(_) => unreachable!("handled above"),
            Self::Network => "Could not communicate with YouTube Music.",
            Self::Player => "Swiftify could not read the current YouTube Music player.",
        })
    }
}

const TRACK_PREFIX: &str = "youtube:track:";

pub(super) fn is_video_id(id: &str) -> bool {
    id.len() == 11
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

pub(super) fn track_id(uri: &str) -> Option<&str> {
    uri.strip_prefix(TRACK_PREFIX).filter(|id| is_video_id(id))
}

struct ResolvedMedia {
    provider: HttpAudio,
    duration: u64,
    format: StreamFormat,
}

/// The quietest a loudness correction may make a track: YouTube reports a
/// few videos far above its reference, and a misreported value should not
/// silence a song.
const MIN_LOUDNESS_GAIN_DB: f32 = -24.0;

/// How loud the service measured the recording, in dB above its playback
/// reference. The track value comes first. A value for each format is read
/// only when the response says those are meaningful, because music responses
/// otherwise list zeros for every format.
fn content_loudness_db(response: &Value, offer: &Value) -> Option<f32> {
    let config = response.pointer("/playerConfig/audioConfig");
    let track = config.and_then(|config| config.get("loudnessDb")).and_then(Value::as_f64);
    let per_format = config
        .and_then(|config| config.get("enablePerFormatLoudness"))
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let format = per_format
        .then(|| offer.get("loudnessDb").and_then(Value::as_f64))
        .flatten();
    let loudness = track.or(format)? as f32;
    (loudness.is_finite() && loudness.abs() <= 60.0).then_some(loudness)
}

/// The linear gain that brings a track down to the service's reference, as
/// YouTube's own player does. Quieter recordings stay as they are: the
/// response has no peak level, so a boost could clip.
pub(super) fn loudness_gain(loudness_db: Option<f32>) -> f32 {
    match loudness_db {
        Some(db) if db > 0.0 => 10f32.powf((-db).max(MIN_LOUDNESS_GAIN_DB) / 20.0),
        _ => 1.0,
    }
}

/// Which offered audio format to prefer. The service decides what it offers;
/// the choice only orders the formats Swiftify can decode.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Quality {
    /// Opus 774 (Premium), then AAC 141, Opus 251, AAC 140, Opus 250/249
    Auto,
    /// AAC 141, Opus 774, AAC 140, Opus 251/250/249
    Aac,
    /// the smallest stream: Opus 249/250, AAC 140, then larger ones
    Low,
}

impl Quality {
    pub(super) fn from_code(code: u32) -> Self {
        match code {
            1 => Self::Aac,
            2 => Self::Low,
            _ => Self::Auto,
        }
    }

    fn ladder(self) -> [u64; 6] {
        match self {
            Self::Auto => [774, 141, 251, 140, 250, 249],
            Self::Aac => [141, 774, 140, 251, 250, 249],
            Self::Low => [249, 250, 140, 251, 141, 774],
        }
    }
}

/// The format a track is actually streamed in, as the service described it.
#[derive(Clone, Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct StreamFormat {
    pub(super) itag: u64,
    pub(super) codec: &'static str,
    pub(super) container: &'static str,
    /// average bits per second, falling back to the peak the offer lists
    pub(super) bitrate: u64,
    pub(super) sample_rate: u64,
    pub(super) channels: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) artwork_url: Option<String>,
    /// the service's loudness measurement, in dB above its reference
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) loudness_db: Option<f32>,
}

struct WarmMedia {
    id: String,
    loaded: Instant,
    result: Result<ResolvedMedia, YoutubeError>,
}

pub(super) struct CancelInput(pub Option<MediaCancellation>);

impl Drop for CancelInput {
    fn drop(&mut self) {
        if let Some(input) = &self.0 {
            input.cancel();
        }
    }
}

pub(super) struct YoutubeMusic {
    transport: Arc<Transport>,
    sessions: watch::Sender<Arc<Session>>,
    resolver: Resolver,
    session_changes: tokio::sync::Mutex<()>,
    prefetch_generation: watch::Sender<u64>,
    warm: Mutex<Option<WarmMedia>>,
}

impl YoutubeMusic {
    pub(super) fn new(cache: Option<PathBuf>) -> Result<Self, YoutubeError> {
        let transport = Arc::new(Transport::new()?);
        let anonymous = Arc::new(Session::new(Arc::clone(&transport), None));
        Ok(Self {
            transport,
            sessions: watch::Sender::new(anonymous),
            resolver: Resolver::new(cache),
            session_changes: tokio::sync::Mutex::new(()),
            prefetch_generation: watch::Sender::new(0),
            warm: Mutex::new(None),
        })
    }

    pub(super) fn set_locale(&self, language: &str) {
        self.transport.set_locale(language);
    }

    pub(super) async fn set_session(&self, raw: &str) -> Result<(), YoutubeError> {
        let _guard = self.session_changes.lock().await;
        let auth = if raw.is_empty() {
            None
        } else {
            Some(Auth::parse(raw)?)
        };
        let next = Arc::new(Session::new(Arc::clone(&self.transport), auth));
        if next.is_authenticated() {
            next.bootstrap(None).await?;
        }
        self.sessions.send_replace(next);
        self.begin_prefetch();
        Ok(())
    }

    pub(super) async fn catalogue(&self, body: Value) -> Result<Value, YoutubeError> {
        let mut sessions = self.sessions.subscribe();
        let active = sessions.borrow_and_update().clone();
        tokio::select! {
            biased;
            _ = sessions.changed() => Err(YoutubeError::Credentials),
            result = active.catalogue(body) => result,
        }
    }

    pub(super) fn begin_prefetch(&self) -> u64 {
        let mut warm = self.warm.lock().unwrap_or_else(|error| error.into_inner());
        warm.take();
        let mut ticket = 0;
        self.prefetch_generation.send_modify(|generation| {
            *generation = generation.wrapping_add(1);
            ticket = *generation;
        });
        ticket
    }

    pub(super) async fn prefetch(&self, id: String, ticket: u64, automix: Automix) {
        let mut sessions = self.sessions.subscribe();
        let session = sessions.borrow_and_update().clone();
        let mut generation = self.prefetch_generation.subscribe();
        let input = MediaCancellation::default();
        let _cancel_input = CancelInput(Some(input.clone()));
        let result = tokio::select! {
            biased;
            _ = generation.wait_for(|active| *active != ticket) => return,
            _ = sessions.changed() => return,
            result = async {
                let resolved = self.resolve_media(&session, &id, Quality::Auto).await?;
                let id = id.clone();
                tokio::task::spawn_blocking(move || {
                    resolved.provider.prebuffer(&input).map_err(|error| match error.kind() {
                        std::io::ErrorKind::PermissionDenied => YoutubeError::Denied,
                        _ => YoutubeError::Network,
                    })?;
                    if automix.is_wanted() {
                        // what is read of it stays to be played from
                        automix.listen(&id, &PlaybackMedia::Provider(Arc::new(resolved.provider.clone())), &input);
                    }
                    Ok(resolved)
                }).await.map_err(|_| YoutubeError::Network)?
            } => result,
        };
        if matches!(result, Err(YoutubeError::Network)) {
            return;
        }
        let mut warm = self.warm.lock().unwrap_or_else(|error| error.into_inner());
        if *generation.borrow() == ticket && !sessions.has_changed().unwrap_or(true) {
            *warm = Some(WarmMedia {
                id,
                loaded: Instant::now(),
                result,
            });
        }
    }

    pub(super) async fn media(
        &self,
        video_id: &str,
        quality: Quality,
    ) -> Result<(PlaybackMedia, u64, StreamFormat), YoutubeError> {
        let mut sessions = self.sessions.subscribe();
        let active = sessions.borrow_and_update().clone();
        let ready = {
            let mut warm = self.warm.lock().unwrap_or_else(|error| error.into_inner());
            let found = warm.take().filter(|item| {
                item.id == video_id
                    && (matches!(item.result, Err(YoutubeError::Denied))
                        || (quality == Quality::Auto
                            && item.loaded.elapsed() < Duration::from_secs(600)))
            });
            self.prefetch_generation
                .send_modify(|generation| *generation = generation.wrapping_add(1));
            found
        };
        let resolved = if let Some(warm) = ready {
            warm.result?
        } else {
            tokio::select! {
                biased;
                _ = sessions.changed() => return Err(YoutubeError::Credentials),
                result = self.resolve_media(&active, video_id, quality) => result?,
            }
        };
        if sessions.has_changed().unwrap_or(true) {
            return Err(YoutubeError::Credentials);
        }
        Ok((
            PlaybackMedia::Provider(Arc::new(resolved.provider)),
            resolved.duration,
            resolved.format,
        ))
    }

    /// the smallest stream of a song, to be worked on rather than played
    pub(super) async fn small_media(&self, video_id: &str) -> Result<PlaybackMedia, YoutubeError> {
        let mut sessions = self.sessions.subscribe();
        let active = sessions.borrow_and_update().clone();
        let resolved = tokio::select! {
            biased;
            _ = sessions.changed() => return Err(YoutubeError::Credentials),
            result = self.resolve_media(&active, video_id, Quality::Low) => result?,
        };
        Ok(PlaybackMedia::Provider(Arc::new(resolved.provider)))
    }

    async fn resolve_media(
        &self,
        session: &Session,
        video_id: &str,
        quality: Quality,
    ) -> Result<ResolvedMedia, YoutubeError> {
        if !is_video_id(video_id) {
            return Err(YoutubeError::InvalidRequest);
        }
        let config = session.bootstrap(Some(video_id)).await?;
        let bundle = self.transport.bundle(&config).await?;
        let result = session
            .post_with(
                &config,
                "player",
                &[],
                json!({
                    "videoId": video_id,
                    "playbackContext": {"contentPlaybackContext": {
                        "html5Preference": "HTML5_PREF_WANTS",
                        "lactMilliseconds": "-1",
                        "signatureTimestamp": bundle.timestamp,
                        "splay": false,
                        "vis": 0
                    }}
                }),
                Some(video_id),
                false,
            )
            .await?;
        match result
            .pointer("/playabilityStatus/status")
            .and_then(Value::as_str)
        {
            Some("OK") => {}
            // what asks for a login may ask for it of every song. Anything else,
            // such as a check of age, is about this one.
            Some("LOGIN_REQUIRED") => return Err(YoutubeError::Denied),
            Some(_) => return Err(YoutubeError::Unavailable),
            None => return Err(YoutubeError::Response),
        }
        if result.pointer("/videoDetails/isLive") == Some(&Value::Bool(true)) {
            return Err(YoutubeError::Unavailable);
        }

        let offers = result
            .pointer("/streamingData/adaptiveFormats")
            .and_then(Value::as_array)
            .ok_or(YoutubeError::Unavailable)?;
        // Preserve the service's quality ladder. Match the decoder and the MIME
        // offer together, so an unknown container is never treated as AAC.
        let offer = quality
            .ladder()
            .into_iter()
            .find_map(|itag| offers.iter().find_map(|row| Offer::from_row(row, itag)))
            .ok_or(YoutubeError::Unavailable)?;
        let url = self.resolve_url(offer.row, &bundle).await?;
        let media = HttpAudio::new(
            self.transport.client.clone(),
            url,
            offer.length,
            offer.extension,
            Handle::current(),
            offer.index,
        )
        .map_err(|_| YoutubeError::Response)?;
        let mut format = offer.format();
        format.loudness_db = content_loudness_db(&result, offer.row);
        format.artwork_url = result
            .pointer("/videoDetails/thumbnail/thumbnails")
            .and_then(Value::as_array)
            .and_then(|list| catalogue::best_thumbnail_url(list));
        Ok(ResolvedMedia {
            provider: media,
            duration: offer.duration,
            format,
        })
    }

    async fn resolve_url(&self, row: &Value, bundle: &Bundle) -> Result<Url, YoutubeError> {
        let (mut url, cipher) = if let Some(url) = row.get("url").and_then(Value::as_str) {
            (parse_media_url(url)?, None)
        } else {
            let data = row
                .get("signatureCipher")
                .or_else(|| row.get("cipher"))
                .and_then(Value::as_str)
                .filter(|s| s.len() <= 16_384)
                .ok_or(YoutubeError::Locator)?;
            let mut url = None;
            let mut signature = None;
            let mut parameter = None;
            for (key, value) in reqwest::Url::parse(&format!("https://invalid.invalid/?{data}"))
                .map_err(|_| YoutubeError::Locator)?
                .query_pairs()
            {
                match key.as_ref() {
                    "url" if url.is_none() => url = Some(parse_media_url(&value)?),
                    "s" if signature.is_none() && signature_token(&value) => {
                        signature = Some(value.into_owned());
                    }
                    "sp" if parameter.is_none()
                        && matches!(value.as_ref(), "sig" | "signature") =>
                    {
                        parameter = Some(value.into_owned());
                    }
                    _ => return Err(YoutubeError::Locator),
                }
            }
            (
                url.ok_or(YoutubeError::Locator)?,
                Some((
                    signature.ok_or(YoutubeError::Locator)?,
                    parameter.unwrap_or_else(|| "signature".into()),
                )),
            )
        };

        let mut n = None;
        let mut unsigned = Vec::new();
        for (key, value) in url.query_pairs() {
            if key == "n" {
                if n.is_some() || !challenge_token(&value) {
                    return Err(YoutubeError::Locator);
                }
                n = Some(value.into_owned());
            } else {
                if cipher
                    .as_ref()
                    .is_some_and(|(_, parameter)| key == parameter.as_str())
                {
                    return Err(YoutubeError::Locator);
                }
                unsigned.push((key.into_owned(), value.into_owned()));
            }
        }
        if cipher.is_none() && n.is_none() {
            return Ok(url);
        }
        let (signature, parameter) = cipher.unwrap_or_else(|| (String::new(), "signature".into()));
        let has_signature = !signature.is_empty();
        let (signature, n) = self
            .resolver
            .solve(Arc::clone(&bundle.source), signature, parameter.clone(), n)
            .await
            .map_err(|_| YoutubeError::Player)?;
        url.query_pairs_mut().clear().extend_pairs(unsigned);
        if has_signature {
            url.query_pairs_mut().append_pair(&parameter, &signature);
        }
        if let Some(n) = n {
            url.query_pairs_mut().append_pair("n", &n);
        }
        Ok(url)
    }
}

struct Offer<'a> {
    itag: u64,
    row: &'a Value,
    extension: &'static str,
    length: u64,
    duration: u64,
    index: Option<(u64, u64)>,
}

impl Offer<'_> {
    fn format(&self) -> StreamFormat {
        let m4a = self.extension == "m4a";
        StreamFormat {
            itag: self.itag,
            codec: if m4a { "AAC" } else { "Opus" },
            container: if m4a { "MP4" } else { "WebM" },
            bitrate: decimal(self.row.get("averageBitrate"))
                .or_else(|| decimal(self.row.get("bitrate")))
                .filter(|bits| *bits < 10_000_000)
                .unwrap_or(0),
            sample_rate: decimal(self.row.get("audioSampleRate"))
                .filter(|rate| *rate <= 384_000)
                .unwrap_or(0),
            channels: decimal(self.row.get("audioChannels"))
                .filter(|channels| *channels <= 8)
                .unwrap_or(0),
            artwork_url: None,
            loudness_db: None,
        }
    }
}

fn decimal(value: Option<&Value>) -> Option<u64> {
    let value = value?;
    value.as_u64().or_else(|| value.as_str()?.parse().ok())
}

impl<'a> Offer<'a> {
    fn from_row(row: &'a Value, itag: u64) -> Option<Self> {
        if row["itag"].as_u64()? != itag {
            return None;
        }
        let mime = row["mimeType"].as_str()?;
        let extension = if [141, 140].contains(&itag)
            && mime.starts_with("audio/mp4;")
            && mime.contains("mp4a.")
        {
            "m4a"
        } else if ![141, 140].contains(&itag)
            && mime.starts_with("audio/webm;")
            && mime.contains("opus")
        {
            "webm"
        } else {
            return None;
        };
        let length = decimal(row.get("contentLength")).filter(|n| *n != 0)?;
        let duration = decimal(row.get("approxDurationMs")).unwrap_or(0);
        let index = (extension == "m4a")
            .then(|| {
                let start = decimal(row.pointer("/indexRange/start"))?;
                let end = decimal(row.pointer("/indexRange/end"))?;
                (start <= end && end < length && end - start < 256 * 1024).then_some((start, end))
            })
            .flatten();
        Some(Self {
            itag,
            row,
            extension,
            length,
            duration,
            index,
        })
    }
}

fn parse_media_url(raw: &str) -> Result<Url, YoutubeError> {
    let url = Url::parse(raw).map_err(|_| YoutubeError::Locator)?;
    if raw.len() <= 16_384 && raw.bytes().all(|b| b.is_ascii_graphic()) && valid_cdn_url(&url) {
        Ok(url)
    } else {
        Err(YoutubeError::Locator)
    }
}

use transport::Session;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loudness_comes_from_the_track_and_only_lowers_the_level() {
        let offer = json!({"itag": 251, "loudnessDb": 0.0006});
        let loud = json!({"playerConfig": {"audioConfig": {"loudnessDb": 6.0, "perceptualLoudnessDb": -1.0}}});
        assert_eq!(content_loudness_db(&loud, &offer), Some(6.0));
        assert!((loudness_gain(Some(6.0)) - 0.501_187).abs() < 1e-5);

        let quiet = json!({"playerConfig": {"audioConfig": {"loudnessDb": -1.784}}});
        assert_eq!(content_loudness_db(&quiet, &offer), Some(-1.784));
        assert_eq!(loudness_gain(Some(-1.784)), 1.0);
        assert_eq!(loudness_gain(None), 1.0);
        assert_eq!(loudness_gain(Some(0.0)), 1.0);
        // the floor keeps a misreported value from silencing the song
        assert!((loudness_gain(Some(50.0)) - 10f32.powf(-24.0 / 20.0)).abs() < 1e-6);
    }

    #[test]
    fn format_loudness_needs_the_response_to_vouch_for_it() {
        let offer = json!({"itag": 251, "loudnessDb": 5.22});
        let unflagged = json!({"playerConfig": {"audioConfig": {}}});
        assert_eq!(content_loudness_db(&unflagged, &offer), None);
        let flagged = json!({"playerConfig": {"audioConfig": {"enablePerFormatLoudness": true}}});
        assert_eq!(content_loudness_db(&flagged, &offer), Some(5.22));
        let nonsense = json!({"playerConfig": {"audioConfig": {"loudnessDb": f64::MAX}}});
        assert_eq!(content_loudness_db(&nonsense, &offer), None);
        assert_eq!(content_loudness_db(&json!({}), &offer), None);
    }
}
