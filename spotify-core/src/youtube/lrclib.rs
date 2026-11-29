// SPDX-License-Identifier: GPL-3.0-or-later

use std::time::{Duration, Instant};

use reqwest::header::{RETRY_AFTER, USER_AGENT};
use serde::Deserialize;
use serde_json::{Value, json};

use super::{Transport, YoutubeError, transport::read_bounded};

const API: &str = "https://lrclib.net/api/get";
const MAX_RESPONSE: usize = 256 * 1024;
const MAX_LYRICS: usize = 64 * 1024;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Signature<'a> {
    title: &'a str,
    artist: &'a str,
    #[serde(default)]
    album: &'a str,
    duration_ms: u32,
}

impl Signature<'_> {
    fn is_valid(&self) -> bool {
        !self.title.trim().is_empty()
            && !self.artist.trim().is_empty()
            && [self.title, self.artist, self.album]
                .into_iter()
                .all(|field| field.len() <= 512 && !field.chars().any(char::is_control))
            && (1000..=3_600_000).contains(&self.duration_ms)
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Record {
    track_name: String,
    artist_name: String,
    album_name: String,
    duration: f64,
    instrumental: bool,
    synced_lyrics: Option<String>,
    plain_lyrics: Option<String>,
}

impl Record {
    fn lyrics(self, signature: &Signature<'_>) -> Value {
        let matches = normalize(&self.track_name) == normalize(signature.title)
            && normalize(&self.artist_name) == normalize(signature.artist)
            && (signature.album.trim().is_empty()
                || normalize(&self.album_name) == normalize(signature.album))
            && (1.0..=3600.0).contains(&self.duration)
            && (self.duration * 1000.0 - f64::from(signature.duration_ms)).abs() <= 2000.0;
        if !matches || self.instrumental {
            return empty_lyrics();
        }
        json!({
            "syncedLyrics": self.synced_lyrics.filter(|text| valid_lyrics(text)),
            "plainLyrics": self.plain_lyrics.filter(|text| valid_lyrics(text)),
        })
    }
}

fn normalize(value: &str) -> String {
    value
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

fn valid_lyrics(value: &str) -> bool {
    value.len() <= MAX_LYRICS && !value.trim().is_empty() && !value.contains('\0')
}

fn empty_lyrics() -> Value {
    json!({ "syncedLyrics": null, "plainLyrics": null })
}

pub(super) async fn lookup(transport: &Transport, request: &Value) -> Result<Value, YoutubeError> {
    let signature = Signature::deserialize(request).map_err(|_| YoutubeError::InvalidRequest)?;
    if !signature.is_valid() {
        return Err(YoutubeError::InvalidRequest);
    }

    // Share the provider's cooldown across sessions without blocking the next track on I/O.
    if transport
        .lrclib_retry_after
        .lock()
        .await
        .is_some_and(|until| until > Instant::now())
    {
        return Ok(empty_lyrics());
    }

    let duration = ((signature.duration_ms + 500) / 1000).to_string();
    let response = transport
        .client
        .get(API)
        .header(
            USER_AGENT,
            concat!(
                "Swiftify/",
                env!("CARGO_PKG_VERSION"),
                " (https://github.com/kazaminosuke/swiftify)"
            ),
        )
        .timeout(Duration::from_secs(4))
        .query(&[
            ("track_name", signature.title.trim()),
            ("artist_name", signature.artist.trim()),
            ("album_name", signature.album.trim()),
            ("duration", &duration),
        ])
        .send()
        .await
        .map_err(|_| YoutubeError::Network)?;

    match response.status().as_u16() {
        200 => {
            let body = read_bounded(response, MAX_RESPONSE).await?;
            let record: Record =
                serde_json::from_slice(&body).map_err(|_| YoutubeError::Response)?;
            Ok(record.lyrics(&signature))
        }
        404 => Ok(empty_lyrics()),
        429 | 503 => {
            let seconds: u32 = response
                .headers()
                .get(RETRY_AFTER)
                .and_then(|value| value.to_str().ok())
                .and_then(|value| value.parse().ok())
                .unwrap_or(60);
            let until = Instant::now().checked_add(Duration::from_secs(u64::from(seconds)));
            let mut retry_after = transport.lrclib_retry_after.lock().await;
            *retry_after = (*retry_after).max(until);
            Ok(empty_lyrics())
        }
        code => Err(YoutubeError::HttpStatus(code)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn signature() -> Signature<'static> {
        Signature {
            title: "千本桜",
            artist: "黒うさP",
            album: "Original   Album",
            duration_ms: 244_000,
        }
    }

    fn record() -> Record {
        Record {
            track_name: "千本桜".into(),
            artist_name: "黒うさp".into(),
            album_name: "original album".into(),
            duration: 245.5,
            instrumental: false,
            synced_lyrics: Some("[00:05.20] sample".into()),
            plain_lyrics: Some("sample".into()),
        }
    }

    #[test]
    fn verifies_full_recording_identity_before_returning_lyrics() {
        let signature = signature();
        let expected = json!({"syncedLyrics": "[00:05.20] sample", "plainLyrics": "sample"});
        assert_eq!(record().lyrics(&signature), expected);
        for wrong_version in [
            Record {
                track_name: "千本桜 (Live)".into(),
                ..record()
            },
            Record {
                artist_name: "初音ミク".into(),
                ..record()
            },
            Record {
                album_name: "Cover Album".into(),
                ..record()
            },
            Record {
                duration: 246.01,
                ..record()
            },
            Record {
                instrumental: true,
                ..record()
            },
        ] {
            assert_eq!(wrong_version.lyrics(&signature), empty_lyrics());
        }
    }

    #[test]
    fn skips_invalid_metadata_and_accepts_either_lyric_format() {
        assert!(
            !Signature {
                title: " ",
                ..signature()
            }
            .is_valid()
        );
        assert!(
            !Signature {
                artist: "a\nb",
                ..signature()
            }
            .is_valid()
        );
        assert!(
            !Signature {
                duration_ms: 0,
                ..signature()
            }
            .is_valid()
        );
        assert!(
            !Signature {
                duration_ms: 3_600_001,
                ..signature()
            }
            .is_valid()
        );

        let undated = Record {
            synced_lyrics: Some("\0".into()),
            ..record()
        };
        assert_eq!(
            undated.lyrics(&signature()),
            json!({"syncedLyrics": null, "plainLyrics": "sample"})
        );
        let timed = Record {
            plain_lyrics: Some(" ".repeat(MAX_LYRICS + 1)),
            ..record()
        };
        assert_eq!(
            timed.lyrics(&signature()),
            json!({"syncedLyrics": "[00:05.20] sample", "plainLyrics": null})
        );
    }
}
