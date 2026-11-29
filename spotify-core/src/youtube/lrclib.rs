// SPDX-License-Identifier: GPL-3.0-or-later
//
// External synchronized lyrics. The providers are asked in priority order and the
// chain stops at the first verified, line-synchronized match:
//
//   1. LRCLIB, exact signature (`/api/get`), then its search (`/api/search`)
//   2. Kugou lyric search (`krcs.kugou.com`), only when enabled by the caller
//
// A plain-text match is kept while later providers are asked, and returned only
// when nobody has synchronized lyrics. Only title, artist, album and duration are
// sent. Results must agree on title, one of the artists and the duration (±3 s),
// and live, instrumental, karaoke and remix versions are rejected unless the
// requested title says so. Selection was measured on a Japanese/Vocaloid-weighted
// sample (docs/youtube-music-integration.md#外部歌詞).

use std::time::{Duration, Instant};

use reqwest::header::{REFERER, RETRY_AFTER, USER_AGENT};
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::sync::Mutex;

use super::{Transport, YoutubeError, transport::read_bounded};

const LRCLIB_GET: &str = "https://lrclib.net/api/get";
const LRCLIB_SEARCH: &str = "https://lrclib.net/api/search";
const KUGOU_SEARCH: &str = "https://krcs.kugou.com/search";
const KUGOU_DOWNLOAD: &str = "https://lyrics.kugou.com/download";
const MAX_RESPONSE: usize = 512 * 1024;
const MAX_LYRICS: usize = 64 * 1024;
const DURATION_TOLERANCE_MS: f64 = 3000.0;
const AGENT: &str = concat!(
    "Swiftify/",
    env!("CARGO_PKG_VERSION"),
    " (https://github.com/kazaminosuke/swiftify)"
);

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Signature<'a> {
    title: &'a str,
    artist: &'a str,
    #[serde(default)]
    album: &'a str,
    duration_ms: u32,
    #[serde(default)]
    providers: Option<Vec<&'a str>>,
}

impl Signature<'_> {
    fn is_valid(&self) -> bool {
        !self.title.trim().is_empty()
            && !self.artist.trim().is_empty()
            && [self.title, self.artist, self.album]
                .into_iter()
                .all(|field| field.len() <= 512 && !field.chars().any(char::is_control))
            && (1000..=3_600_000).contains(&self.duration_ms)
            && self.providers.as_ref().is_none_or(|providers| {
                providers.len() <= 4
                    && providers
                        .iter()
                        .all(|name| matches!(*name, "lrclib" | "kugou"))
            })
    }

    fn providers(&self) -> Vec<Provider> {
        let mut providers = Vec::new();
        for name in self.providers.as_deref().unwrap_or(&["lrclib"]) {
            let provider = match *name {
                "kugou" => Provider::Kugou,
                _ => Provider::Lrclib,
            };
            if !providers.contains(&provider) {
                providers.push(provider);
            }
        }
        providers
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Provider {
    Lrclib,
    Kugou,
}

impl Provider {
    fn label(self) -> &'static str {
        match self {
            Self::Lrclib => "LRCLIB",
            Self::Kugou => "Kugou",
        }
    }
}

/// Lower case, full-width ASCII folded to half width, and bracketed annotations,
/// spaces and punctuation removed, so "千本桜 (feat. 初音ミク)" and "千本桜" agree.
fn normalize(value: &str) -> String {
    let mut folded = String::with_capacity(value.len());
    for ch in value.chars() {
        let ch = match ch {
            '\u{FF01}'..='\u{FF5E}' => char::from_u32(ch as u32 - 0xFEE0).unwrap_or(ch),
            '\u{3000}' => ' ',
            _ => ch,
        };
        folded.extend(ch.to_lowercase());
    }
    // "feat." outside brackets ends the title proper
    for marker in [" feat.", " feat ", " ft.", "(feat", "（feat"] {
        if let Some(index) = folded.find(marker).filter(|index| *index > 0) {
            folded.truncate(index);
        }
    }
    let mut out = String::with_capacity(folded.len());
    let mut depth = 0usize;
    for ch in folded.chars() {
        match ch {
            '(' | '[' | '【' | '「' | '『' | '〔' | '（' => depth += 1,
            ')' | ']' | '】' | '」' | '』' | '〕' | '）' => depth = depth.saturating_sub(1),
            _ if depth > 0 => {}
            _ if ch.is_alphanumeric() => out.push(ch),
            _ => {}
        }
    }
    if out.is_empty() {
        // a title made only of brackets or punctuation keeps its own letters
        folded.chars().filter(|ch| ch.is_alphanumeric()).collect()
    } else {
        out
    }
}

fn artists(value: &str) -> Vec<String> {
    let mut names = Vec::new();
    let mut rest = value.to_owned();
    for separator in [" feat. ", " ft. ", " feat ", " x ", " × ", " & ", "、", ",", "，", "/", " and "] {
        rest = rest.replace(separator, "\u{1F}");
    }
    for part in rest.split('\u{1F}') {
        let name = normalize(part);
        if !name.is_empty() && !names.contains(&name) {
            names.push(name);
        }
    }
    names
}

const VERSION_WORDS: [&str; 7] = [
    "live", "instrumental", "offvocal", "karaoke", "remix", "inst", "カラオケ",
];

fn version_mismatch(requested: &str, candidate: &str) -> bool {
    let requested = requested.to_lowercase().replace([' ', '-', '_'], "");
    let candidate = candidate.to_lowercase().replace([' ', '-', '_'], "");
    VERSION_WORDS
        .iter()
        .any(|word| candidate.contains(word) && !requested.contains(word))
}

/// Whether a provider's candidate is the requested recording.
fn same_recording(signature: &Signature<'_>, title: &str, artist: &str, duration_ms: Option<f64>) -> bool {
    let wanted = normalize(signature.title);
    let found = normalize(title);
    if wanted.is_empty() || found.is_empty() || version_mismatch(signature.title, title) {
        return false;
    }
    let title_ok = wanted == found
        || (found.starts_with(&wanted) && found.chars().count() <= wanted.chars().count() + 12);
    let candidate_artist = normalize(artist);
    let candidate_names = artists(artist);
    let artist_ok = artists(signature.artist).iter().any(|name| {
        candidate_artist.contains(name.as_str())
            || candidate_names.iter().any(|other| name.contains(other.as_str()))
    });
    let duration_ok = duration_ms.is_some_and(|ms| {
        (1000.0..=3_600_000.0).contains(&ms)
            && (ms - f64::from(signature.duration_ms)).abs() <= DURATION_TOLERANCE_MS
    });
    title_ok && artist_ok && duration_ok
}

fn valid_lyrics(value: &str) -> bool {
    value.len() <= MAX_LYRICS && !value.trim().is_empty() && !value.contains('\0')
}

/// LRC with at least a few timed lines that carry text.
fn is_synchronized(value: &str) -> bool {
    value
        .lines()
        .filter(|line| {
            let line = line.trim_start();
            line.starts_with('[')
                && line[1..].starts_with(|ch: char| ch.is_ascii_digit())
                && line
                    .find(']')
                    .is_some_and(|end| !line[end + 1..].trim().is_empty())
        })
        .take(3)
        .count()
        == 3
}

#[derive(Default)]
struct Found {
    synced: Option<String>,
    plain: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct LrclibRecord {
    track_name: String,
    artist_name: String,
    #[serde(default)]
    duration: f64,
    #[serde(default)]
    instrumental: bool,
    synced_lyrics: Option<String>,
    plain_lyrics: Option<String>,
}

impl LrclibRecord {
    fn matching(self, signature: &Signature<'_>) -> Option<Found> {
        if self.instrumental
            || !same_recording(
                signature,
                &self.track_name,
                &self.artist_name,
                Some(self.duration * 1000.0),
            )
        {
            return None;
        }
        Some(Found {
            synced: self
                .synced_lyrics
                .filter(|text| valid_lyrics(text) && is_synchronized(text)),
            plain: self.plain_lyrics.filter(|text| valid_lyrics(text)),
        })
    }
}

#[derive(Deserialize)]
struct KugouSearch {
    #[serde(default)]
    candidates: Vec<KugouCandidate>,
}

#[derive(Deserialize)]
struct KugouCandidate {
    id: Value,
    accesskey: String,
    #[serde(default)]
    song: String,
    #[serde(default)]
    singer: String,
    #[serde(default)]
    duration: Option<f64>,
}

#[derive(Deserialize)]
struct KugouDownload {
    #[serde(default)]
    content: String,
}

/// Standard base64 without padding requirements, for Kugou's lyric payload.
fn decode_base64(input: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(input.len() * 3 / 4);
    let mut buffer = 0u32;
    let mut bits = 0u8;
    for byte in input.bytes() {
        let value = match byte {
            b'A'..=b'Z' => byte - b'A',
            b'a'..=b'z' => byte - b'a' + 26,
            b'0'..=b'9' => byte - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            b'=' | b'\r' | b'\n' => continue,
            _ => return None,
        };
        buffer = (buffer << 6) | u32::from(value);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((buffer >> bits) as u8);
            buffer &= (1 << bits) - 1;
        }
    }
    Some(out)
}

/// Drops LRC header tags and the credit lines Kugou places at the start.
fn clean_kugou(lrc: &str) -> String {
    lrc.lines()
        .filter(|line| {
            let line = line.trim();
            let Some(end) = line.find(']') else { return !line.is_empty() };
            let tag = &line[1..end];
            if !tag.starts_with(|ch: char| ch.is_ascii_digit()) {
                return false;
            }
            let text = line[end + 1..].trim();
            !["作词", "作曲", "编曲", "词：", "曲：", "词:", "曲:"]
                .iter()
                .any(|credit| text.starts_with(credit))
        })
        .collect::<Vec<_>>()
        .join("\n")
}

async fn cooling(gate: &Mutex<Option<Instant>>) -> bool {
    gate.lock().await.is_some_and(|until| until > Instant::now())
}

async fn cool_down(gate: &Mutex<Option<Instant>>, response: &reqwest::Response) {
    let seconds: u64 = response
        .headers()
        .get(RETRY_AFTER)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.parse().ok())
        .unwrap_or(60)
        .min(3600);
    let until = Instant::now().checked_add(Duration::from_secs(seconds));
    let mut retry_after = gate.lock().await;
    *retry_after = (*retry_after).max(until);
}

async fn lrclib(transport: &Transport, signature: &Signature<'_>) -> Result<Found, YoutubeError> {
    if cooling(&transport.lrclib_retry_after).await {
        return Ok(Found::default());
    }
    let duration = ((signature.duration_ms + 500) / 1000).to_string();
    // The exact signature is cheap and cached by the service; the artist string a
    // service shows ("DECO*27, 初音ミク") often differs, so search follows.
    let mut exact = vec![
        ("track_name", signature.title.trim()),
        ("artist_name", signature.artist.trim()),
        ("duration", duration.as_str()),
    ];
    if !signature.album.trim().is_empty() {
        exact.push(("album_name", signature.album.trim()));
    }
    let response = transport
        .client
        .get(LRCLIB_GET)
        .header(USER_AGENT, AGENT)
        .timeout(Duration::from_secs(4))
        .query(&exact)
        .send()
        .await
        .map_err(|_| YoutubeError::Network)?;
    let mut best = Found::default();
    match response.status().as_u16() {
        200 => {
            let body = read_bounded(response, MAX_RESPONSE).await?;
            if let Some(found) = serde_json::from_slice::<LrclibRecord>(&body)
                .ok()
                .and_then(|record| record.matching(signature))
            {
                if found.synced.is_some() {
                    return Ok(found);
                }
                best = found;
            }
        }
        404 => {}
        429 | 503 => {
            cool_down(&transport.lrclib_retry_after, &response).await;
            return Ok(best);
        }
        code => return Err(YoutubeError::HttpStatus(code)),
    }

    let first_artist = signature
        .artist
        .split([',', '、', '&'])
        .next()
        .unwrap_or(signature.artist)
        .trim();
    let response = transport
        .client
        .get(LRCLIB_SEARCH)
        .header(USER_AGENT, AGENT)
        .timeout(Duration::from_secs(4))
        .query(&[
            ("track_name", signature.title.trim()),
            ("artist_name", first_artist),
        ])
        .send()
        .await
        .map_err(|_| YoutubeError::Network)?;
    match response.status().as_u16() {
        200 => {
            let body = read_bounded(response, MAX_RESPONSE).await?;
            let records: Vec<LrclibRecord> =
                serde_json::from_slice(&body).map_err(|_| YoutubeError::Response)?;
            for found in records
                .into_iter()
                .take(20)
                .filter_map(|record| record.matching(signature))
            {
                if found.synced.is_some() {
                    return Ok(found);
                }
                if best.plain.is_none() {
                    best.plain = found.plain;
                }
            }
            Ok(best)
        }
        404 => Ok(best),
        429 | 503 => {
            cool_down(&transport.lrclib_retry_after, &response).await;
            Ok(best)
        }
        code => Err(YoutubeError::HttpStatus(code)),
    }
}

async fn kugou(transport: &Transport, signature: &Signature<'_>) -> Result<Found, YoutubeError> {
    if cooling(&transport.kugou_retry_after).await {
        return Ok(Found::default());
    }
    let first_artist = signature
        .artist
        .split([',', '、', '&'])
        .next()
        .unwrap_or(signature.artist)
        .trim();
    let keyword = format!("{first_artist} - {}", signature.title.trim());
    let duration = signature.duration_ms.to_string();
    let response = transport
        .client
        .get(KUGOU_SEARCH)
        .header(USER_AGENT, AGENT)
        .timeout(Duration::from_secs(4))
        .query(&[
            ("ver", "1"),
            ("man", "yes"),
            ("client", "mobi"),
            ("keyword", keyword.as_str()),
            ("duration", duration.as_str()),
            ("hash", ""),
        ])
        .send()
        .await
        .map_err(|_| YoutubeError::Network)?;
    match response.status().as_u16() {
        200 => {}
        429 | 503 => {
            cool_down(&transport.kugou_retry_after, &response).await;
            return Ok(Found::default());
        }
        code => return Err(YoutubeError::HttpStatus(code)),
    }
    let body = read_bounded(response, MAX_RESPONSE).await?;
    let search: KugouSearch = serde_json::from_slice(&body).map_err(|_| YoutubeError::Response)?;
    for candidate in search.candidates.into_iter().take(3) {
        if !same_recording(signature, &candidate.song, &candidate.singer, candidate.duration) {
            continue;
        }
        let id = match &candidate.id {
            Value::String(id) => id.clone(),
            Value::Number(id) => id.to_string(),
            _ => continue,
        };
        if id.is_empty()
            || id.len() > 32
            || !id.bytes().all(|ch| ch.is_ascii_digit())
            || candidate.accesskey.is_empty()
            || candidate.accesskey.len() > 64
            || !candidate.accesskey.bytes().all(|ch| ch.is_ascii_alphanumeric())
        {
            continue;
        }
        let response = transport
            .client
            .get(KUGOU_DOWNLOAD)
            .header(USER_AGENT, AGENT)
            .header(REFERER, "https://www.kugou.com/")
            .timeout(Duration::from_secs(4))
            .query(&[
                ("ver", "1"),
                ("client", "pc"),
                ("id", id.as_str()),
                ("accesskey", candidate.accesskey.as_str()),
                ("fmt", "lrc"),
                ("charset", "utf8"),
            ])
            .send()
            .await
            .map_err(|_| YoutubeError::Network)?;
        if response.status().as_u16() != 200 {
            continue;
        }
        let body = read_bounded(response, MAX_RESPONSE).await?;
        let Ok(download) = serde_json::from_slice::<KugouDownload>(&body) else { continue };
        let Some(bytes) = decode_base64(&download.content) else { continue };
        let Ok(text) = String::from_utf8(bytes) else { continue };
        let text = clean_kugou(text.trim_start_matches('\u{FEFF}'));
        if valid_lyrics(&text) && is_synchronized(&text) {
            return Ok(Found { synced: Some(text), plain: None });
        }
    }
    Ok(Found::default())
}

pub(super) async fn lookup(transport: &Transport, request: &Value) -> Result<Value, YoutubeError> {
    let signature = Signature::deserialize(request).map_err(|_| YoutubeError::InvalidRequest)?;
    if !signature.is_valid() {
        return Err(YoutubeError::InvalidRequest);
    }
    let mut plain: Option<(String, Provider)> = None;
    let mut failure = None;
    for provider in signature.providers() {
        let result = match provider {
            Provider::Lrclib => lrclib(transport, &signature).await,
            Provider::Kugou => kugou(transport, &signature).await,
        };
        match result {
            Ok(Found { synced: Some(synced), plain: found_plain }) => {
                return Ok(json!({
                    "syncedLyrics": synced,
                    "plainLyrics": found_plain,
                    "provider": provider.label(),
                }));
            }
            Ok(Found { synced: None, plain: Some(text) }) => {
                if plain.is_none() {
                    plain = Some((text, provider));
                }
            }
            Ok(_) => {}
            // One provider failing must not hide the next one's answer.
            Err(error) => failure = Some(error),
        }
    }
    match plain {
        Some((text, provider)) => Ok(json!({
            "syncedLyrics": null, "plainLyrics": text, "provider": provider.label(),
        })),
        None => match failure {
            Some(error) => Err(error),
            None => Ok(json!({ "syncedLyrics": null, "plainLyrics": null })),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn signature() -> Signature<'static> {
        Signature {
            title: "千本桜",
            artist: "黒うさP, 初音ミク",
            album: "Original   Album",
            duration_ms: 244_000,
            providers: None,
        }
    }

    fn record() -> LrclibRecord {
        LrclibRecord {
            track_name: "千本桜".into(),
            artist_name: "黒うさp feat. 初音ミク".into(),
            duration: 245.5,
            instrumental: false,
            synced_lyrics: Some("[00:05.20] a\n[00:07.00] b\n[00:09.00] c".into()),
            plain_lyrics: Some("sample".into()),
        }
    }

    #[test]
    fn verifies_recording_identity_before_returning_lyrics() {
        let signature = signature();
        let found = record().matching(&signature).unwrap();
        assert!(found.synced.is_some());
        assert_eq!(found.plain.as_deref(), Some("sample"));
        for wrong_version in [
            LrclibRecord { track_name: "千本桜 (Live)".into(), ..record() },
            LrclibRecord { track_name: "千本桜 -Instrumental-".into(), ..record() },
            LrclibRecord { track_name: "夜に駆ける".into(), ..record() },
            LrclibRecord { artist_name: "和楽器バンド".into(), ..record() },
            LrclibRecord { duration: 247.5, ..record() },
            LrclibRecord { instrumental: true, ..record() },
        ] {
            assert!(wrong_version.matching(&signature).is_none());
        }
    }

    #[test]
    fn matches_common_service_metadata_variants() {
        let signature = signature();
        assert!(same_recording(&signature, "千本桜 (feat. 初音ミク)", "黒うさP", Some(244_500.0)));
        assert!(same_recording(&signature, "千本桜", "初音ミク", Some(243_000.0)));
        assert!(same_recording(
            &Signature { title: "ＫＩＮＧ", artist: "Kanaria", ..self::tests::signature() },
            "KING",
            "Kanaria feat. GUMI",
            Some(244_000.0)
        ));
        assert!(!same_recording(&signature, "千本桜", "黒うさP", None));
        assert_eq!(normalize("Lemon  (Official Video)"), "lemon");
        assert_eq!(normalize("【MV】"), "mv");
        assert_eq!(artists("DECO*27 feat. 初音ミク"), vec!["deco27", "初音ミク"]);
    }

    #[test]
    fn requires_timed_lines_for_synchronized_lyrics() {
        assert!(is_synchronized("[ar:x]\n[00:01.00]a\n[00:02.00]b\n[00:03.00]c"));
        assert!(!is_synchronized("[ar:x]\n[00:01.00]\n[00:02.00]b\nplain"));
        assert!(!is_synchronized("just\nplain\nlyrics"));
    }

    #[test]
    fn decodes_kugou_payload_and_drops_credits() {
        // "[ti:x]\n[00:00.00]作词：A\n[00:01.00]a" in base64
        let encoded = "W3RpOnhdClswMDowMC4wMF3kvZzor43vvJpBClswMDowMS4wMF1h";
        let text = String::from_utf8(decode_base64(encoded).unwrap()).unwrap();
        assert_eq!(clean_kugou(&text), "[00:01.00]a");
        assert!(decode_base64("@@@").is_none());
    }

    #[test]
    fn validates_signature_and_provider_order() {
        assert!(signature().is_valid());
        assert!(!Signature { title: " ", ..signature() }.is_valid());
        assert!(!Signature { artist: "a\nb", ..signature() }.is_valid());
        assert!(!Signature { duration_ms: 0, ..signature() }.is_valid());
        assert!(!Signature { duration_ms: 3_600_001, ..signature() }.is_valid());
        assert!(!Signature { providers: Some(vec!["netease"]), ..signature() }.is_valid());
        assert_eq!(signature().providers(), vec![Provider::Lrclib]);
        assert_eq!(
            Signature { providers: Some(vec!["lrclib", "kugou", "lrclib"]), ..signature() }
                .providers(),
            vec![Provider::Lrclib, Provider::Kugou]
        );
    }
}
