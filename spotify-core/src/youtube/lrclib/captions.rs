// SPDX-License-Identifier: GPL-3.0-or-later

use serde::Deserialize;

use super::{
    BROWSER_AGENT, Evidence, Found, Provider, Session, Signature, Url, Value, YoutubeError,
    build_ttml, https_service_url, is_han, is_kana, is_video_id, json, request_lyrics,
    timeline_limit, valid_lyrics,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Kind {
    Manual,
    Automatic,
}

impl Kind {
    pub(super) fn name(self) -> &'static str {
        match self {
            Self::Manual => "manual",
            Self::Automatic => "automatic",
        }
    }
}

#[derive(Deserialize)]
struct Json3 {
    events: Vec<Event>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Event {
    t_start_ms: Option<u64>,
    d_duration_ms: Option<u64>,
    w_win_id: Option<u32>,
    a_append: Option<u8>,
    segs: Option<Vec<Segment>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Segment {
    #[serde(default)]
    utf8: String,
    t_offset_ms: Option<u64>,
}

struct Cue {
    start: u64,
    end: u64,
    text: String,
    window: Option<u32>,
}

fn skip_caption(text: &str) -> bool {
    let text = text.trim_matches(['♪', '♫', '♬', ' ', '\t', '\r', '\n']);
    text.is_empty()
        || text.starts_with('[') && text.ends_with(']')
        || text.starts_with('［') && text.ends_with('］')
        || text.starts_with('【') && text.ends_with('】')
}

fn parse_json3(body: &[u8], kind: Kind, duration_ms: u64) -> Option<Found> {
    let payload: Json3 = serde_json::from_slice(body).ok()?;
    let limit = timeline_limit(duration_ms);
    let mut cues: Vec<Cue> = Vec::new();
    for event in payload.events {
        let Some(segments) = event.segs else { continue };
        let Some(event_start) = event.t_start_ms.filter(|start| *start <= limit) else {
            continue;
        };
        let duration = event.d_duration_ms.unwrap_or_default();
        let end = event_start.saturating_add(duration).min(limit);
        let first_sung_offset = segments
            .iter()
            .find(|segment| !skip_caption(&segment.utf8))
            .and_then(|segment| segment.t_offset_ms)
            .filter(|offset| *offset < duration && *offset <= limit - event_start);
        let start = event_start + first_sung_offset.unwrap_or_default();
        let text = segments
            .iter()
            .map(|segment| segment.utf8.as_str())
            .collect::<String>();
        let text = text.trim_matches(['♪', '♫', '♬', ' ', '\t', '\r', '\n']);
        if skip_caption(text) {
            continue;
        }
        let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
        // JSON3 rolling captions update the visible window. Preserve separate
        // later repetitions, and join only an append to the same live cue.
        if let Some(previous) = cues.last_mut()
            && previous.window == event.w_win_id
            && start < previous.end
        {
            if event.a_append == Some(1) {
                previous.text.push(' ');
                previous.text.push_str(&text);
                previous.end = previous.end.max(end);
                continue;
            }
            if previous.text == text {
                previous.end = previous.end.max(end);
                continue;
            }
            if kind == Kind::Automatic && text.starts_with(&previous.text) {
                previous.text = text;
                previous.end = previous.end.max(end);
                continue;
            }
        }
        cues.push(Cue {
            start,
            end,
            text,
            window: event.w_win_id,
        });
    }
    if cues.len() < 3 {
        return None;
    }
    cues.sort_by_key(|cue| cue.start);
    let (synced, plain) = match kind {
        Kind::Manual => {
            let lines: Vec<_> = cues
                .into_iter()
                .map(|cue| (cue.start, cue.end, cue.text, Vec::new()))
                .collect();
            (Some(build_ttml(&lines, duration_ms)?), None)
        }
        Kind::Automatic => {
            // Recognition cue times mark subtitle presentation, not phonetic
            // boundaries. Auto captions remain readable if no better source is available.
            let plain = cues
                .into_iter()
                .map(|cue| cue.text)
                .collect::<Vec<_>>()
                .join("\n");
            (None, valid_lyrics(&plain).then_some(plain))
        }
    };
    Some(Found {
        synced,
        plain,
        evidence: Evidence::Captions(kind),
        ..Found::default()
    })
}

fn caption_url(raw: &str, video_id: &str) -> Option<Url> {
    let mut url = Url::parse(raw).ok()?;
    if !https_service_url(&url)
        || !matches!(
            url.host_str(),
            Some("www.youtube.com" | "music.youtube.com")
        )
        || url.path() != "/api/timedtext"
    {
        return None;
    }
    let mut video_ids = url.query_pairs().filter(|(key, _)| key == "v");
    if !video_ids.next().is_some_and(|(_, value)| value == video_id) || video_ids.next().is_some() {
        return None;
    }
    if url.query_pairs().any(|(key, _)| key == "tlang") {
        return None;
    }
    // Keep the remainder of the signed timed-text URL byte-for-byte.
    let mut format_count = url.query_pairs().filter(|(key, _)| key == "fmt").count();
    let mut parameters: Vec<_> = url
        .query()?
        .split('&')
        .filter(|field| {
            if field.starts_with("fmt=") && format_count > 0 {
                format_count -= 1;
                false
            } else {
                true
            }
        })
        .collect();
    if format_count != 0 {
        return None;
    }
    parameters.push("fmt=json3");
    let query = parameters.join("&");
    url.set_query(Some(&query));
    Some(url)
}

fn language_code(value: &str) -> Option<&str> {
    let base = value.split('-').next()?;
    (!base.is_empty()).then_some(base)
}

fn select_tracks(
    tracks: &[Value],
    video_id: &str,
    preferred_lang: &str,
    original_lang_known: bool,
) -> Vec<(Kind, Url)> {
    let mut ranked = Vec::new();
    for track in tracks.iter().take(32) {
        let Some(url) = track["baseUrl"]
            .as_str()
            .and_then(|raw| caption_url(raw, video_id))
        else {
            continue;
        };
        let automatic = track["kind"].as_str() == Some("asr")
            || track["vssId"]
                .as_str()
                .is_some_and(|id| id.starts_with("a."));
        let kind = if automatic {
            Kind::Automatic
        } else {
            Kind::Manual
        };
        let language_matches = track["languageCode"]
            .as_str()
            .and_then(language_code)
            .is_some_and(|lang| lang.eq_ignore_ascii_case(preferred_lang));
        ranked.push((language_matches, kind, url));
    }
    // If we know the original language, a mismatched track can be a human
    // translation even without a tlang parameter. Keep the desired-language
    // track even when the only available choice for it is automatically timed.
    let only_preferred = original_lang_known || ranked.iter().any(|(preferred, _, _)| *preferred);
    ranked.sort_by_key(|(_, kind, _)| *kind == Kind::Automatic);
    ranked
        .into_iter()
        .filter(|(preferred, _, _)| *preferred || !only_preferred)
        .map(|(_, kind, url)| (kind, url))
        .take(2)
        .collect()
}

pub(super) async fn lookup(
    session: &Session,
    signature: &Signature<'_>,
) -> Result<Found, YoutubeError> {
    if !is_video_id(signature.video_id) {
        return Ok(Found::default());
    }
    let player = session
        .post("player", &[], json!({ "videoId": signature.video_id }))
        .await?;
    let Some(tracks) = player
        .pointer("/captions/playerCaptionsTracklistRenderer/captionTracks")
        .and_then(Value::as_array)
    else {
        return Ok(Found::default());
    };
    let original_lang = player
        .pointer("/videoDetails/defaultAudioLanguage")
        .and_then(Value::as_str)
        .and_then(language_code);
    let preferred_lang = original_lang.unwrap_or_else(|| {
        let japanese_title = signature
            .title
            .chars()
            .chain(signature.artist.chars())
            .any(|ch| is_kana(ch) || is_han(ch));
        if japanese_title || session.transport().prefer_japanese() {
            "ja"
        } else {
            "en"
        }
    });

    let mut automatic_text = None;
    let mut failure = None;
    for (kind, url) in select_tracks(
        tracks,
        signature.video_id,
        preferred_lang,
        original_lang.is_some(),
    ) {
        let response = request_lyrics(
            session.transport(),
            Provider::YoutubeCaptions,
            session
                .transport()
                .client
                .get(url)
                .header(reqwest::header::USER_AGENT, BROWSER_AGENT),
        )
        .await;
        let body = match response {
            Ok(response) if response.status() == reqwest::StatusCode::OK => response.read().await,
            Ok(_) => continue,
            Err(error) => Err(error),
        };
        match body {
            Ok(body) => {
                if let Some(found) = parse_json3(&body, kind, u64::from(signature.duration_ms)) {
                    if kind == Kind::Manual {
                        return Ok(found);
                    }
                    if automatic_text.is_none() {
                        automatic_text = Some(found);
                    }
                }
            }
            Err(error) => failure = Some(error),
        }
    }
    match (automatic_text, failure) {
        (Some(found), _) => Ok(found),
        (None, Some(error)) => Err(error),
        _ => Ok(Found::default()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn manual_keeps_cue_end_and_offsets_only_to_the_first_sung_segment() {
        let body = br#"{"events":[
            {"tStartMs":500,"dDurationMs":1500,"segs":[{"utf8":"\u266a "},{"utf8":"Alpha","tOffsetMs":300},{"utf8":" beta","tOffsetMs":600}]},
            {"tStartMs":2500,"dDurationMs":800,"segs":[{"utf8":"Gamma"}]},
            {"tStartMs":4000,"dDurationMs":800,"segs":[{"utf8":"Alpha"}]}
        ]}"#;
        let found = parse_json3(body, Kind::Manual, 6000).unwrap();
        assert!(
            found
                .synced
                .unwrap()
                .contains(r#"<p begin="800ms" end="2000ms">Alpha beta</p>"#)
        );
        assert_eq!(found.evidence, Evidence::Captions(Kind::Manual));
        let found = parse_json3(body, Kind::Automatic, 6000).unwrap();
        assert!(found.synced.is_none());
        assert_eq!(found.plain.as_deref(), Some("Alpha beta\nGamma\nAlpha"));
    }

    #[test]
    fn collapses_rolling_updates_without_losing_later_repetitions() {
        let body = br#"{"events":[
            {"tStartMs":1000,"dDurationMs":2000,"wWinId":1,"segs":[{"utf8":"One"}]},
            {"tStartMs":1300,"dDurationMs":2000,"wWinId":1,"aAppend":1,"segs":[{"utf8":"two"}]},
            {"tStartMs":1800,"dDurationMs":2000,"wWinId":1,"segs":[{"utf8":"One two three"}]},
            {"tStartMs":4400,"dDurationMs":900,"wWinId":1,"segs":[{"utf8":"Two"}]},
            {"tStartMs":5400,"dDurationMs":900,"wWinId":1,"segs":[{"utf8":"One"}]}
        ]}"#;
        let found = parse_json3(body, Kind::Automatic, 6000).unwrap();
        assert_eq!(found.plain.as_deref(), Some("One two three\nTwo\nOne"));
    }

    #[test]
    fn an_original_language_auto_track_beats_a_different_language_manual_track() {
        let video = "eSW2LVbPThw";
        let mut tracks = vec![
            json!({"languageCode":"en", "baseUrl":format!("https://www.youtube.com/api/timedtext?v={video}&lang=en")}),
            json!({"languageCode":"ja-JP", "kind":"asr", "baseUrl":format!("https://www.youtube.com/api/timedtext?v={video}&lang=ja&kind=asr")}),
        ];
        let selected = select_tracks(&tracks, video, "ja", true);
        assert_eq!(
            selected.iter().map(|(kind, _)| *kind).collect::<Vec<_>>(),
            vec![Kind::Automatic]
        );
        assert!(select_tracks(&tracks, video, "fr", true).is_empty());
        tracks.push(json!({"languageCode":"ja", "baseUrl":format!("https://www.youtube.com/api/timedtext?v={video}&lang=ja")}));
        let selected = select_tracks(&tracks, video, "ja", false);
        assert_eq!(
            selected.iter().map(|(kind, _)| *kind).collect::<Vec<_>>(),
            vec![Kind::Manual, Kind::Automatic]
        );
    }

    #[test]
    fn restricts_url_to_a_nontranslated_track_for_the_same_video() {
        let video = "eSW2LVbPThw";
        let allowed = "https://www.youtube.com/api/timedtext?v=eSW2LVbPThw&fmt=vtt&lang=ja";
        let url = caption_url(allowed, video).unwrap();
        assert!(url.as_str().ends_with("&fmt=json3"));
        assert_eq!(url.query_pairs().filter(|(key, _)| key == "fmt").count(), 1);
        assert!(caption_url(allowed, "sIY2NtZ3wO8").is_none());
        assert!(caption_url(&format!("{allowed}&tlang=en"), video).is_none());
        assert!(caption_url("https://www.youtube.com/", video).is_none());
        let signed = format!("{allowed}&opaque=a%2cb%20c");
        assert!(
            caption_url(&signed, video)
                .unwrap()
                .as_str()
                .contains("opaque=a%2cb%20c")
        );
    }
}
