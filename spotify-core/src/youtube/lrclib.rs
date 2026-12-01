// SPDX-License-Identifier: GPL-3.0-or-later
//
// External synchronized lyrics across multiple keyless providers, queried in
// user-configured priority order and verified on title, artist, duration and
// version qualifiers:
//
//   - petitlyrics      PetitLyrics (`p1.petitlyrics.com`, `<wsy>` word-synced XML -> TTML)
//   - lyricsplus       LyricsPlus / KPoe mirrors (word/syllable-synced JSON -> TTML)
//   - lrclib           LRCLIB (`/api/get`, then `/api/search` with cleaned title variants)
//   - netease          NetEase Cloud Music (`cloudsearch/pc` + `song/lyric/v1`, YRC word-sync & LRC)
//   - qqmusic          QQ Music (`smartbox_new.fcg` + `fcg_query_lyric_new.fcg`, LRC)
//   - kugou            Kugou (`krcs.kugou.com` + `lyrics.kugou.com`, KRC word-sync & LRC)
//   - paxsenix         PaxSenix Apple Music (iTunes Search + `lyrics.paxsenix.org` TTML)
//   - binilyrics       BiniLyrics (`lyrics-api.binimum.org` -> Apple Music TTML)
//   - lrcred           lrc.red (`lrc.red/search.json` -> `/s/{ISRC}.ttml`)
//   - betterlyrics     BetterLyrics (`lyrics-api.boidu.dev/getLyrics`, cached Apple Music TTML)
//   - unison           Unison (`unison.boidu.dev/lyrics`, community TTML / Enhanced LRC / LRC / plain)
//   - youtube_captions YouTube timed captions for the exact playing videoId (`timedtext?fmt=json3`)
//   - followlyrics     FollowLyrics (`followlyrics.com`, line-synced LRC)
//
// A plain-text match is kept while later providers are asked, and returned only
// when no enabled provider has synchronized lyrics.

use std::io::Read;
use std::time::{Duration, Instant};

use flate2::read::ZlibDecoder;
use reqwest::Url;
use reqwest::header::{ACCEPT, CONTENT_TYPE, COOKIE, LOCATION, REFERER, RETRY_AFTER, USER_AGENT};
use serde::Deserialize;
use serde_json::{Value, json};

use super::{
    Session, Transport, YoutubeError, is_video_id,
    transport::read_bounded,
};

const LRCLIB_GET: &str = "https://lrclib.net/api/get";
const LRCLIB_SEARCH: &str = "https://lrclib.net/api/search";
const PETITLYRICS_URL: &str = "https://p1.petitlyrics.com/api/GetPetitLyricsData.php";
const PETIT_APP_ID: &str = "p1110417";
const KUGOU_SEARCH: &str = "https://krcs.kugou.com/search";
const KUGOU_DOWNLOAD: &str = "https://lyrics.kugou.com/download";
const NETEASE_SEARCH: &str = "https://music.163.com/api/cloudsearch/pc";
const NETEASE_LYRIC: &str = "https://music.163.com/api/song/lyric/v1";
const QQ_SMARTBOX: &str = "https://c.y.qq.com/splcloud/fcgi-bin/smartbox_new.fcg";
const QQ_LYRIC: &str = "https://c.y.qq.com/lyric/fcgi-bin/fcg_query_lyric_new.fcg";
const ITUNES_SEARCH: &str = "https://itunes.apple.com/search";
const PAXSENIX_APPLE: &str = "https://lyrics.paxsenix.org/apple-music/lyrics";
const BINILYRICS_URL: &str = "https://lyrics-api.binimum.org/lyrics";
const LRCRED_SEARCH: &str = "https://lrc.red/search.json";
const LRCRED_DOC_PREFIX: &str = "https://lrc.red/s/";
const BETTERLYRICS_URL: &str = "https://lyrics-api.boidu.dev/getLyrics";
const UNISON_URL: &str = "https://unison.boidu.dev/lyrics";
const FOLLOWLYRICS_BASE: &str = "https://followlyrics.com";
const LYRICSPLUS_MIRRORS: &[&str] = &[
    "https://lyricsplus.prjktla.my.id",
    "https://lyricsplus.binimum.org",
];

const KRC_XOR_KEY: [u8; 16] = [
    64, 71, 97, 119, 94, 50, 116, 71, 81, 54, 49, 45, 206, 210, 110, 105,
];

const MAX_RESPONSE: usize = 1024 * 1024;
const MAX_LYRICS: usize = 512 * 1024;
const PROVIDER_TIMEOUT: Duration = Duration::from_secs(5);
const DURATION_TOLERANCE_MS: f64 = 3500.0;
const PETIT_DURATION_TOLERANCE_MS: f64 = 12_000.0;
const AGENT: &str = concat!(
    "Swiftify/",
    env!("CARGO_PKG_VERSION"),
    " (https://github.com/kazaminosuke/swiftify)"
);
const BROWSER_AGENT: &str =
    "Mozilla/5.0 (X11; Linux x86_64; rv:140.0) Gecko/20100101 Firefox/140.0";

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Signature<'a> {
    title: &'a str,
    artist: &'a str,
    #[serde(default)]
    album: &'a str,
    #[serde(default)]
    duration_ms: u32,
    #[serde(default)]
    video_id: &'a str,
    #[serde(default)]
    providers: Option<Vec<&'a str>>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Provider {
    PetitLyrics,
    LyricsPlus,
    Lrclib,
    NetEase,
    QqMusic,
    Kugou,
    PaxSenix,
    BiniLyrics,
    LrcRed,
    BetterLyrics,
    Unison,
    YoutubeCaptions,
    FollowLyrics,
}

impl Provider {
    fn from_id(id: &str) -> Option<Self> {
        match id {
            "petitlyrics" => Some(Self::PetitLyrics),
            "lyricsplus" => Some(Self::LyricsPlus),
            "lrclib" => Some(Self::Lrclib),
            "netease" => Some(Self::NetEase),
            "qqmusic" => Some(Self::QqMusic),
            "kugou" => Some(Self::Kugou),
            "paxsenix" => Some(Self::PaxSenix),
            "binilyrics" => Some(Self::BiniLyrics),
            "lrcred" => Some(Self::LrcRed),
            "betterlyrics" => Some(Self::BetterLyrics),
            "unison" => Some(Self::Unison),
            "youtube_captions" => Some(Self::YoutubeCaptions),
            "followlyrics" => Some(Self::FollowLyrics),
            _ => None,
        }
    }

    fn id(self) -> &'static str {
        match self {
            Self::PetitLyrics => "petitlyrics",
            Self::LyricsPlus => "lyricsplus",
            Self::Lrclib => "lrclib",
            Self::NetEase => "netease",
            Self::QqMusic => "qqmusic",
            Self::Kugou => "kugou",
            Self::PaxSenix => "paxsenix",
            Self::BiniLyrics => "binilyrics",
            Self::LrcRed => "lrcred",
            Self::BetterLyrics => "betterlyrics",
            Self::Unison => "unison",
            Self::YoutubeCaptions => "youtube_captions",
            Self::FollowLyrics => "followlyrics",
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::PetitLyrics => "PetitLyrics",
            Self::LyricsPlus => "LyricsPlus",
            Self::Lrclib => "LRCLIB",
            Self::NetEase => "NetEase",
            Self::QqMusic => "QQ Music",
            Self::Kugou => "Kugou",
            Self::PaxSenix => "PaxSenix",
            Self::BiniLyrics => "BiniLyrics",
            Self::LrcRed => "lrc.red",
            Self::BetterLyrics => "BetterLyrics",
            Self::Unison => "Unison",
            Self::YoutubeCaptions => "YouTube Captions",
            Self::FollowLyrics => "FollowLyrics",
        }
    }
}

impl Signature<'_> {
    fn is_valid(&self) -> bool {
        !self.title.trim().is_empty()
            && !self.artist.trim().is_empty()
            && [self.title, self.artist, self.album, self.video_id]
                .into_iter()
                .all(|field| field.len() <= 512 && !field.chars().any(char::is_control))
            && self.duration_ms <= 3_600_000
            && (self.duration_ms >= 1000
                || (self.duration_ms == 0 && !self.video_id.is_empty()))
            && self.providers.as_ref().is_none_or(|providers| {
                providers.len() <= 16
                    && providers.iter().all(|name| Provider::from_id(name).is_some())
            })
    }

    fn providers(&self) -> Vec<Provider> {
        let mut providers = Vec::new();
        for name in self.providers.as_deref().unwrap_or(&["lrclib"]) {
            if let Some(provider) = Provider::from_id(name)
                && !providers.contains(&provider)
            {
                providers.push(provider);
            }
        }
        providers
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
        folded.chars().filter(|ch| ch.is_alphanumeric()).collect()
    } else {
        out
    }
}

fn artists(value: &str) -> Vec<String> {
    let mut names = Vec::new();
    let mut rest = value.to_owned();
    for separator in [
        " feat. ", " ft. ", " feat ", " x ", " × ", " & ", " ＆ ", "、", ",", "，", "/", "／",
        "・", " and ", " with ",
    ] {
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

const VERSION_WORDS: [&str; 12] = [
    "live",
    "instrumental",
    "offvocal",
    "karaoke",
    "remix",
    "inst",
    "カラオケ",
    "tvsize",
    "acoustic",
    "nightcore",
    "spedup",
    "slowed",
];

fn version_mismatch(requested: &str, candidate: &str) -> bool {
    let requested = requested.to_lowercase().replace([' ', '-', '_'], "");
    let candidate = candidate.to_lowercase().replace([' ', '-', '_'], "");
    VERSION_WORDS
        .iter()
        .any(|word| candidate.contains(word) && !requested.contains(word))
}

fn strip_parens_and_feat(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut depth = 0usize;
    for ch in text.chars() {
        match ch {
            '(' | '[' | '【' | '「' | '『' | '〔' | '（' => depth += 1,
            ')' | ']' | '】' | '」' | '』' | '〕' | '）' => depth = depth.saturating_sub(1),
            _ if depth == 0 => out.push(ch),
            _ => {}
        }
    }
    let lower = out.to_ascii_lowercase();
    for marker in [" feat.", " feat ", " ft.", " ft "] {
        if let Some((before, _)) = lower.split_once(marker) {
            return out[..before.len()].trim().to_owned();
        }
    }
    out.trim().to_owned()
}

fn title_search_variants(title: &str) -> Vec<String> {
    let mut variants = Vec::new();
    let push_unique = |list: &mut Vec<String>, item: String| {
        let trimmed = item.trim();
        if !trimmed.is_empty() && !list.iter().any(|existing| existing == trimmed) {
            list.push(trimmed.to_owned());
        }
    };
    push_unique(&mut variants, title.to_owned());
    push_unique(&mut variants, strip_parens_and_feat(title));
    if let Some((left, right)) = title.split_once(" - ") {
        let left_clean = strip_parens_and_feat(left);
        if !left_clean.is_empty() && left_clean != right.trim() {
            push_unique(&mut variants, left_clean);
        }
    }
    variants
}

fn first_artist_name(artist: &str) -> &str {
    artist
        .split([',', '、', '&', '＆', '/'])
        .next()
        .unwrap_or(artist)
        .trim()
}

fn title_matches_with_variants(requested: &str, candidate: &str) -> bool {
    let found = normalize(candidate);
    if found.is_empty() || version_mismatch(requested, candidate) {
        return false;
    }
    for variant in title_search_variants(requested) {
        let wanted = normalize(&variant);
        if wanted.is_empty() {
            continue;
        }
        if wanted == found
            || (found.starts_with(&wanted) && found.chars().count() <= wanted.chars().count() + 12)
        {
            return true;
        }
    }
    false
}

fn artist_matches(requested: &str, candidate: &str) -> bool {
    let candidate_artist = normalize(candidate);
    let candidate_names = artists(candidate);
    artists(requested).iter().any(|name| {
        candidate_artist.contains(name.as_str())
            || candidate_names
                .iter()
                .any(|other| name.contains(other.as_str()))
    })
}

/// Whether a provider's candidate is the requested recording.
fn same_recording_within(
    signature: &Signature<'_>,
    title: &str,
    artist: &str,
    duration_ms: Option<f64>,
    tolerance_ms: f64,
) -> bool {
    if normalize(signature.title).is_empty() || !title_matches_with_variants(signature.title, title)
    {
        return false;
    }
    if !artist_matches(signature.artist, artist) {
        return false;
    }
    if signature.duration_ms == 0 {
        return true;
    }
    duration_ms.is_some_and(|ms| {
        (1000.0..=3_600_000.0).contains(&ms)
            && (ms - f64::from(signature.duration_ms)).abs() <= tolerance_ms
    })
}

fn same_recording(
    signature: &Signature<'_>,
    title: &str,
    artist: &str,
    duration_ms: Option<f64>,
) -> bool {
    same_recording_within(signature, title, artist, duration_ms, DURATION_TOLERANCE_MS)
}

fn valid_lyrics(value: &str) -> bool {
    value.len() <= MAX_LYRICS && !value.trim().is_empty() && !value.contains('\0')
}

/// LRC with at least 3 timed non-empty lines, or TTML with at least 3 timed `<p>` cues.
fn is_synchronized(value: &str) -> bool {
    let trimmed = value.trim_start();
    if trimmed.starts_with('<') && trimmed.contains("<tt") {
        let untimed = trimmed.contains(r#"timing="None""#) || trimmed.contains(r#"timing="none""#);
        if untimed {
            return false;
        }
        return trimmed.matches("<p ").filter(|_| true).count() >= 3 && trimmed.contains("begin=");
    }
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

/// Parse the last LRC timestamp in ms so duration-less search APIs (QQ smartbox,
/// FollowLyrics, etc.) still reject mismatched recordings that overshoot track length.
fn max_lrc_timestamp_ms(lrc: &str) -> Option<u64> {
    let mut max_ms = None;
    for line in lrc.lines() {
        let mut rest = line.trim_start();
        while rest.starts_with('[') {
            let Some(end) = rest.find(']') else { break };
            let tag = &rest[1..end];
            if let Some(ms) = parse_lrc_tag_ms(tag) {
                max_ms = Some(max_ms.map_or(ms, |prev: u64| prev.max(ms)));
            }
            rest = rest[end + 1..].trim_start();
        }
    }
    max_ms
}

fn parse_lrc_tag_ms(tag: &str) -> Option<u64> {
    let (min_str, sec_part) = tag.split_once(':')?;
    let minutes: u64 = min_str.parse().ok()?;
    let (sec_str, frac_str) = sec_part
        .split_once('.')
        .or_else(|| sec_part.split_once(':'))
        .unwrap_or((sec_part, ""));
    let seconds: u64 = sec_str.parse().ok()?;
    let frac_ms: u64 = if frac_str.is_empty() {
        0
    } else {
        let take = frac_str.len().min(3);
        let digits: u64 = frac_str[..take].parse().ok()?;
        match take {
            1 => digits * 100,
            2 => digits * 10,
            _ => digits,
        }
    };
    Some(minutes * 60_000 + seconds * 1000 + frac_ms)
}

fn lrc_fits_duration(lrc: &str, duration_ms: u32) -> bool {
    if duration_ms == 0 {
        return true;
    }
    max_lrc_timestamp_ms(lrc).is_some_and(|last| last <= u64::from(duration_ms) + 15_000)
}

fn format_lrc_stamp(ms: u64) -> String {
    let mins = ms / 60_000;
    let secs = (ms % 60_000) / 1000;
    let millis = ms % 1000;
    format!("[{mins:02}:{secs:02}.{millis:03}]")
}

#[derive(Default)]
struct Found {
    synced: Option<String>,
    plain: Option<String>,
    word_synced: bool,
}

async fn cooling(transport: &Transport, provider: Provider) -> bool {
    transport
        .lyrics_cooldowns
        .lock()
        .await
        .get(provider.id())
        .is_some_and(|until| *until > Instant::now())
}

async fn cool_down(transport: &Transport, provider: Provider, response: &reqwest::Response) {
    let seconds: u64 = response
        .headers()
        .get(RETRY_AFTER)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.parse().ok())
        .unwrap_or(60)
        .clamp(15, 3600);
    if let Some(until) = Instant::now().checked_add(Duration::from_secs(seconds)) {
        let mut map = transport.lyrics_cooldowns.lock().await;
        let entry = map.entry(provider.id()).or_insert(until);
        if until > *entry {
            *entry = until;
        }
    }
}

/// Standard base64 without padding requirements.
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
            b'=' | b'\r' | b'\n' | b' ' | b'\t' => continue,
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

fn is_credit_line(text: &str) -> bool {
    let trimmed = text.trim();
    const PREFIXES: &[&str] = &[
        "作词", "作詞", "作曲", "编曲", "編曲", "词：", "曲：", "詞：", "曲：", "词:", "曲:",
        "詞:", "曲:", "制作人", "製作人", "混音", "母带", "录音", "策划", "监制", "出品",
        "演唱", "原唱", "和声", "吉他", "贝斯", "鼓", "弦乐", "lyricist:", "composer:",
        "arranger:",
    ];
    let lower = trimmed.to_lowercase();
    PREFIXES
        .iter()
        .any(|p| trimmed.starts_with(p) || lower.starts_with(p))
}

fn is_kana(ch: char) -> bool {
    ('\u{3040}'..='\u{30FF}').contains(&ch) || ('\u{31F0}'..='\u{31FF}').contains(&ch)
}

fn is_han(ch: char) -> bool {
    ('\u{4E00}'..='\u{9FFF}').contains(&ch) || ('\u{3400}'..='\u{4DBF}').contains(&ch)
}

/// Drops LRC header tags and common Asian catalog credit lines.
fn clean_lrc_credits(lrc: &str, drop_title_header: Option<(&str, &str)>) -> String {
    let norm_title = drop_title_header.map(|(t, _)| normalize(t)).unwrap_or_default();
    let norm_artist = drop_title_header
        .map(|(_, a)| normalize(first_artist_name(a)))
        .unwrap_or_default();
    let mut out = Vec::new();
    for (idx, line) in lrc.lines().enumerate() {
        let line = line.trim();
        let Some(end) = line.find(']') else {
            if !line.is_empty() {
                out.push(line);
            }
            continue;
        };
        let tag = &line[1..end];
        if !tag.starts_with(|ch: char| ch.is_ascii_digit()) {
            continue;
        }
        let text = line[end + 1..].trim();
        if is_credit_line(text) {
            continue;
        }
        if idx < 4
            && !norm_title.is_empty()
            && !norm_artist.is_empty()
            && text.contains(" - ")
        {
            let norm_text = normalize(text);
            if norm_text.contains(&norm_title) && norm_text.contains(&norm_artist) {
                continue;
            }
        }
        out.push(line);
    }
    out.join("\n")
}

/// Removes paired Han-only Chinese translation rows that share the exact timestamp
/// of a Japanese kana-containing line (adapted from MusicBeatSP's NetEaseLyrics).
fn strip_paired_chinese_translations(lrc: &str) -> String {
    let mut rows: Vec<(&str, Option<u64>, &str)> = Vec::new();
    let mut japanese_times = Vec::new();
    for line in lrc.lines() {
        let trimmed = line.trim();
        let parsed = trimmed.strip_prefix('[').and_then(|rest| {
            let end = rest.find(']')?;
            let ms = parse_lrc_tag_ms(&rest[..end])?;
            Some((ms, rest[end + 1..].trim()))
        });
        if let Some((ms, text)) = parsed {
            if text.chars().any(is_kana) && !japanese_times.contains(&ms) {
                japanese_times.push(ms);
            }
            rows.push((trimmed, Some(ms), text));
        } else {
            rows.push((trimmed, None, ""));
        }
    }
    if japanese_times.is_empty() {
        return lrc.to_owned();
    }
    rows.into_iter()
        .filter(|(_, ms, text)| {
            let Some(ms) = ms else { return true };
            let has_kana = text.chars().any(is_kana);
            let has_han = text.chars().any(is_han);
            !(has_han && !has_kana && japanese_times.contains(ms))
        })
        .map(|(line, _, _)| line)
        .collect::<Vec<_>>()
        .join("\n")
}

fn unescape_xml(text: &str) -> String {
    if !text.contains('&') {
        return text.to_owned();
    }
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(pos) = rest.find('&') {
        out.push_str(&rest[..pos]);
        rest = &rest[pos..];
        if let Some(semi) = rest.find(';') {
            let ent = &rest[1..semi];
            let replacement = match ent {
                "lt" => Some('<'),
                "gt" => Some('>'),
                "amp" => Some('&'),
                "quot" => Some('"'),
                "apos" => Some('\''),
                "nbsp" => Some(' '),
                _ => ent
                    .strip_prefix("#x")
                    .or_else(|| ent.strip_prefix("#X"))
                    .and_then(|hex| u32::from_str_radix(hex, 16).ok())
                    .or_else(|| ent.strip_prefix('#').and_then(|dec| dec.parse::<u32>().ok()))
                    .and_then(char::from_u32),
            };
            if let Some(ch) = replacement {
                out.push(ch);
                rest = &rest[semi + 1..];
                continue;
            }
        }
        out.push('&');
        rest = &rest[1..];
    }
    out.push_str(rest);
    out
}

fn escape_xml_text(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        match ch {
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '&' => out.push_str("&amp;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            _ => out.push(ch),
        }
    }
    out
}

fn xml_tag<'a>(source: &'a str, tag: &str) -> Option<&'a str> {
    let open = format!("<{tag}>");
    let close = format!("</{tag}>");
    let start = source.find(&open)? + open.len();
    let end = source[start..].find(&close)? + start;
    Some(&source[start..end])
}

fn xml_tags<'a>(mut source: &'a str, tag: &str) -> Vec<&'a str> {
    let prefix = format!("<{tag}");
    let close = format!("</{tag}>");
    let mut out = Vec::new();
    while let Some(pos) = source.find(&prefix) {
        let after_name = pos + prefix.len();
        let Some(next_ch) = source[after_name..].chars().next() else {
            break;
        };
        if next_ch != '>' && !next_ch.is_ascii_whitespace() {
            source = &source[after_name..];
            continue;
        }
        let Some(gt_rel) = source[after_name..].find('>') else {
            break;
        };
        let start = after_name + gt_rel + 1;
        let Some(end_rel) = source[start..].find(&close) else {
            break;
        };
        out.push(&source[start..start + end_rel]);
        source = &source[start + end_rel + close.len()..];
    }
    out
}

fn url_encode(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for byte in value.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(char::from(byte));
            }
            b' ' => out.push('+'),
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

/// Build an Apple-style TTML document from timed lines & optional per-word spans.
/// Each word tuple is `(start_ms, end_ms, text, trailing_space)`.
fn build_ttml(lines: &[(u64, u64, String, Vec<(u64, u64, String, bool)>)], max_duration_ms: u64) -> Option<String> {
    let mut ttml = String::from(
        r#"<tt xmlns="http://www.w3.org/ns/ttml" xmlns:itunes="http://music.apple.com/lyric-ttml-internal"><body><div>"#,
    );
    let mut line_count = 0usize;
    let mut max_start_ms = 0u64;
    for (line_start, line_end, fallback_text, words) in lines {
        let mut clean_words: Vec<(u64, u64, &str, bool)> = Vec::new();
        let mut prev_start = *line_start;
        for (ws, we, text, trail_space) in words {
            if text.is_empty() {
                continue;
            }
            let s = (*ws).max(prev_start);
            let e = (*we).max(s);
            prev_start = s;
            clean_words.push((s, e, text.as_str(), *trail_space));
        }
        let actual_start = clean_words.first().map_or(*line_start, |w| w.0);
        let actual_end = clean_words
            .iter()
            .map(|w| w.1)
            .max()
            .unwrap_or(*line_end)
            .max(*line_end)
            .max(actual_start);
        if clean_words.is_empty() {
            let trimmed = fallback_text.trim();
            if trimmed.is_empty() {
                continue;
            }
            max_start_ms = max_start_ms.max(actual_start);
            ttml.push_str(&format!(
                r#"<p begin="{actual_start}ms" end="{actual_end}ms">{}</p>"#,
                escape_xml_text(trimmed)
            ));
            line_count += 1;
            continue;
        }
        max_start_ms = max_start_ms.max(actual_start);
        ttml.push_str(&format!(r#"<p begin="{actual_start}ms" end="{actual_end}ms">"#));
        for (idx, (ws, we, word, trail_space)) in clean_words.iter().enumerate() {
            let trimmed = word.trim();
            if !trimmed.is_empty() {
                if word.starts_with(char::is_whitespace) && idx > 0 {
                    ttml.push(' ');
                }
                ttml.push_str(&format!(
                    r#"<span begin="{ws}ms" end="{we}ms">{}</span>"#,
                    escape_xml_text(trimmed)
                ));
                if *trail_space || word.ends_with(char::is_whitespace) {
                    ttml.push(' ');
                }
            } else if idx > 0 {
                ttml.push(' ');
            }
        }
        ttml.push_str("</p>");
        line_count += 1;
    }
    if line_count < 3 {
        return None;
    }
    if max_duration_ms > 0 && max_start_ms > max_duration_ms.saturating_add(15_000) {
        return None;
    }
    ttml.push_str("</div></body></tt>");
    (ttml.len() <= MAX_LYRICS).then_some(ttml)
}

// ============================================================================
// 1. LRCLIB
// ============================================================================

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
            word_synced: false,
        })
    }
}

async fn lrclib(transport: &Transport, signature: &Signature<'_>) -> Result<Found, YoutubeError> {
    if cooling(transport, Provider::Lrclib).await {
        return Ok(Found::default());
    }
    let mut best = Found::default();
    if signature.duration_ms > 0 {
        let duration = ((signature.duration_ms + 500) / 1000).to_string();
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
            .timeout(PROVIDER_TIMEOUT)
            .query(&exact)
            .send()
            .await
            .map_err(|_| YoutubeError::Network)?;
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
                cool_down(transport, Provider::Lrclib, &response).await;
                return Ok(best);
            }
            code => return Err(YoutubeError::HttpStatus(code)),
        }
    }

    let first_artist = first_artist_name(signature.artist);
    for title_query in title_search_variants(signature.title) {
        let response = transport
            .client
            .get(LRCLIB_SEARCH)
            .header(USER_AGENT, AGENT)
            .timeout(PROVIDER_TIMEOUT)
            .query(&[
                ("track_name", title_query.as_str()),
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
            }
            404 => {}
            429 | 503 => {
                cool_down(transport, Provider::Lrclib, &response).await;
                return Ok(best);
            }
            code => return Err(YoutubeError::HttpStatus(code)),
        }
    }
    Ok(best)
}

// ============================================================================
// 2. PetitLyrics (プチリリ - <wsy> character/word sync -> TTML)
// ============================================================================

fn wsy_to_ttml(wsy: &str, max_duration_ms: u64) -> Option<String> {
    if !wsy.contains("<wsy") {
        return None;
    }
    let mut lines = Vec::new();
    for line_xml in xml_tags(wsy, "line") {
        let line_string = unescape_xml(xml_tag(line_xml, "linestring").unwrap_or_default());
        let mut line_words = Vec::new();
        let mut prev_start = 0u64;
        for word_xml in xml_tags(line_xml, "word") {
            let Some(raw_start) = xml_tag(word_xml, "starttime")
                .and_then(|s| s.trim().parse::<u64>().ok())
            else {
                continue;
            };
            let raw_end = xml_tag(word_xml, "endtime")
                .and_then(|s| s.trim().parse::<u64>().ok())
                .unwrap_or(raw_start);
            let word = unescape_xml(xml_tag(word_xml, "wordstring").unwrap_or_default());
            if word.is_empty() {
                continue;
            }
            let start = raw_start.max(prev_start);
            let end = raw_end.max(start);
            prev_start = start;
            let trail_space = word.ends_with(char::is_whitespace);
            line_words.push((start, end, word, trail_space));
        }
        if line_words.is_empty() {
            continue;
        }
        let line_start = line_words.first().map_or(0, |w| w.0);
        let line_end = line_words
            .iter()
            .map(|w| w.1)
            .max()
            .unwrap_or(line_start)
            .max(line_start);
        // Single whole-line <word> covering a long string -> treat as line-synced cue
        if line_words.len() == 1 && line_string.trim().chars().count() > 4 {
            lines.push((line_start, line_end, line_string, Vec::new()));
        } else {
            lines.push((line_start, line_end, line_string, line_words));
        }
    }
    build_ttml(&lines, max_duration_ms)
}

async fn petitlyrics_post(transport: &Transport, body: String) -> Result<Option<String>, YoutubeError> {
    let response = transport
        .client
        .post(PETITLYRICS_URL)
        .header(USER_AGENT, AGENT)
        .header(CONTENT_TYPE, "application/x-www-form-urlencoded")
        .timeout(PROVIDER_TIMEOUT)
        .body(body)
        .send()
        .await
        .map_err(|_| YoutubeError::Network)?;
    match response.status().as_u16() {
        200 => {
            let raw = read_bounded(response, MAX_RESPONSE).await?;
            Ok(String::from_utf8(raw).ok())
        }
        429 | 503 => {
            cool_down(transport, Provider::PetitLyrics, &response).await;
            Ok(None)
        }
        _ => Ok(None),
    }
}

fn parse_petit_song_payload(song_xml: &str, strict: bool, duration_ms: u32) -> Option<Found> {
    let ltype = xml_tag(song_xml, "lyricsType").unwrap_or_default().trim();
    let encoded = xml_tag(song_xml, "lyricsData")?;
    let bytes = decode_base64(encoded.trim())?;
    let payload = String::from_utf8(bytes).ok()?;
    let payload = payload.trim_start_matches('\u{FEFF}');
    if ltype == "3" || payload.contains("<wsy") {
        if let Some(ttml) = wsy_to_ttml(payload, u64::from(duration_ms)) {
            return Some(Found {
                synced: Some(ttml),
                plain: None,
                word_synced: true,
            });
        }
    }
    if ltype == "2" && strict && valid_lyrics(payload) && is_synchronized(payload) {
        return Some(Found {
            synced: Some(payload.to_owned()),
            plain: None,
            word_synced: false,
        });
    }
    if ltype == "1" && strict && valid_lyrics(payload) {
        return Some(Found {
            synced: None,
            plain: Some(payload.to_owned()),
            word_synced: false,
        });
    }
    None
}

async fn petitlyrics(transport: &Transport, signature: &Signature<'_>) -> Result<Found, YoutubeError> {
    if cooling(transport, Provider::PetitLyrics).await {
        return Ok(Found::default());
    }
    let first_artist = first_artist_name(signature.artist);
    let variants = title_search_variants(signature.title);
    let mut queries: Vec<String> = Vec::new();
    for title_query in variants.iter().take(2) {
        queries.push(format!(
            "clientAppId={PETIT_APP_ID}&key_title={}&key_artist={}&lyricsType=3&terminalType=10&maxCount=5",
            url_encode(title_query),
            url_encode(first_artist)
        ));
    }
    // Title-only fallback (strict artist+duration check still enforced on returned candidates)
    if let Some(clean_title) = variants.last() {
        queries.push(format!(
            "clientAppId={PETIT_APP_ID}&key_title={}&lyricsType=3&terminalType=10&maxCount=10",
            url_encode(clean_title)
        ));
    }

    let mut best_line: Option<Found> = None;
    let mut best_plain: Option<String> = None;
    for body in queries {
        let Some(xml) = petitlyrics_post(transport, body).await? else {
            continue;
        };
        for song_xml in xml_tags(&xml, "song") {
            let c_title = unescape_xml(xml_tag(song_xml, "title").unwrap_or_default());
            let c_artist = unescape_xml(xml_tag(song_xml, "artist").unwrap_or_default());
            let c_dur_ms = xml_tag(song_xml, "duration")
                .and_then(|s| s.trim().parse::<f64>().ok())
                .filter(|d| *d > 0.0);
            let strict = same_recording(signature, &c_title, &c_artist, c_dur_ms);
            let loose = strict
                || same_recording_within(
                    signature,
                    &c_title,
                    &c_artist,
                    c_dur_ms,
                    PETIT_DURATION_TOLERANCE_MS,
                );
            if !loose {
                continue;
            }
            if let Some(found) = parse_petit_song_payload(song_xml, strict, signature.duration_ms) {
                if found.word_synced {
                    return Ok(found);
                }
                if found.synced.is_some() && best_line.is_none() {
                    best_line = Some(found);
                } else if best_plain.is_none() {
                    best_plain = found.plain;
                }
                continue;
            }
            // Fetch by lyricsId if search result omitted inline lyricsData
            let lyrics_id = xml_tag(song_xml, "lyricsId").unwrap_or_default().trim();
            if !lyrics_id.is_empty() && lyrics_id.bytes().all(|b| b.is_ascii_digit()) {
                let detail_body = format!(
                    "clientAppId={PETIT_APP_ID}&key_lyricsId={lyrics_id}&lyricsType=3&terminalType=10&maxCount=1"
                );
                if let Some(detail_xml) = petitlyrics_post(transport, detail_body).await? {
                    if let Some(detail_song) = xml_tags(&detail_xml, "song").into_iter().next() {
                        if let Some(found) =
                            parse_petit_song_payload(detail_song, strict, signature.duration_ms)
                        {
                            if found.word_synced {
                                return Ok(found);
                            }
                            if found.synced.is_some() && best_line.is_none() {
                                best_line = Some(found);
                            } else if best_plain.is_none() {
                                best_plain = found.plain;
                            }
                        }
                    }
                }
            }
        }
        if best_line.is_some() {
            break;
        }
    }
    if let Some(found) = best_line {
        return Ok(found);
    }
    Ok(Found {
        synced: None,
        plain: best_plain,
        word_synced: false,
    })
}

// ============================================================================
// 3. LyricsPlus (KPoe mirrors - syllable/word-synced JSON -> TTML)
// ============================================================================

#[derive(Deserialize)]
struct KpoeResponse {
    #[serde(default)]
    r#type: String,
    #[serde(default)]
    lyrics: Vec<KpoeLine>,
}

#[derive(Deserialize)]
struct KpoeLine {
    time: Option<u64>,
    duration: Option<u64>,
    #[serde(default)]
    text: String,
    #[serde(default)]
    syllabus: Vec<KpoeSyllable>,
}

#[derive(Deserialize)]
struct KpoeSyllable {
    time: Option<u64>,
    duration: Option<u64>,
    #[serde(default)]
    text: String,
}

fn parse_kpoe_json(body: &[u8], max_duration_ms: u64) -> Option<Found> {
    let resp: KpoeResponse = serde_json::from_slice(body).ok()?;
    if resp.lyrics.len() < 3 {
        return None;
    }
    let is_word_type = resp.r#type.eq_ignore_ascii_case("word");
    let mut lines = Vec::new();
    let mut has_word_sync = false;
    for line in resp.lyrics {
        let Some(start) = line.time else { continue };
        let end = start.saturating_add(line.duration.unwrap_or(0));
        let mut words = Vec::new();
        if is_word_type && !line.syllabus.is_empty() {
            for syl in line.syllabus {
                let Some(st) = syl.time else { continue };
                if syl.text.is_empty() {
                    continue;
                }
                let en = st.saturating_add(syl.duration.unwrap_or(150));
                let trail = syl.text.ends_with(char::is_whitespace);
                words.push((st, en, syl.text, trail));
            }
            if !words.is_empty() {
                has_word_sync = true;
            }
        }
        if words.is_empty() && line.text.trim().is_empty() {
            continue;
        }
        lines.push((start, end, line.text, words));
    }
    let ttml = build_ttml(&lines, max_duration_ms)?;
    Some(Found {
        synced: Some(ttml),
        plain: None,
        word_synced: has_word_sync,
    })
}

async fn fetch_lyricsplus_mirror(
    transport: &Transport,
    host: &'static str,
    title: &str,
    artist: &str,
    album: &str,
    duration_ms: u32,
) -> Option<(&'static str, Found)> {
    let mut params: Vec<(&str, String)> = vec![
        ("title", title.to_owned()),
        ("artist", artist.to_owned()),
    ];
    if duration_ms > 0 {
        params.push(("duration", ((duration_ms + 500) / 1000).to_string()));
    }
    if !album.is_empty() {
        params.push(("album", album.to_owned()));
    }
    let url = format!("{host}/v2/lyrics/get");
    let response = transport
        .client
        .get(&url)
        .header(USER_AGENT, BROWSER_AGENT)
        .header(ACCEPT, "application/json")
        .timeout(PROVIDER_TIMEOUT)
        .query(&params)
        .send()
        .await
        .ok()?;
    if response.status().as_u16() == 429 || response.status().as_u16() == 503 {
        cool_down(transport, Provider::LyricsPlus, &response).await;
        return None;
    }
    if response.status().as_u16() != 200 {
        return None;
    }
    let body = read_bounded(response, MAX_RESPONSE).await.ok()?;
    let found = parse_kpoe_json(&body, u64::from(duration_ms))?;
    Some((host, found))
}

async fn lyricsplus(transport: &Transport, signature: &Signature<'_>) -> Result<Found, YoutubeError> {
    if cooling(transport, Provider::LyricsPlus).await {
        return Ok(Found::default());
    }
    let clean_title = title_search_variants(signature.title)
        .into_iter()
        .nth(1)
        .unwrap_or_else(|| signature.title.trim().to_owned());
    let first_artist = first_artist_name(signature.artist);
    let preferred = *transport.lyricsplus_mirror.lock().await;
    let mut hosts: Vec<&'static str> = Vec::with_capacity(LYRICSPLUS_MIRRORS.len());
    if let Some(last) = preferred {
        hosts.push(last);
    }
    for &mirror in LYRICSPLUS_MIRRORS {
        if !hosts.contains(&mirror) {
            hosts.push(mirror);
        }
    }
    // Race the two live verified mirrors concurrently
    if hosts.len() >= 2 {
        let (first, second) = tokio::join!(
            fetch_lyricsplus_mirror(
                transport,
                hosts[0],
                &clean_title,
                first_artist,
                signature.album.trim(),
                signature.duration_ms
            ),
            fetch_lyricsplus_mirror(
                transport,
                hosts[1],
                &clean_title,
                first_artist,
                signature.album.trim(),
                signature.duration_ms
            )
        );
        if let Some((winner, found)) = first.or(second) {
            *transport.lyricsplus_mirror.lock().await = Some(winner);
            return Ok(found);
        }
    } else if let Some(&only) = hosts.first() {
        if let Some((winner, found)) = fetch_lyricsplus_mirror(
            transport,
            only,
            &clean_title,
            first_artist,
            signature.album.trim(),
            signature.duration_ms,
        )
        .await
        {
            *transport.lyricsplus_mirror.lock().await = Some(winner);
            return Ok(found);
        }
    }
    Ok(Found::default())
}

// ============================================================================
// 4. NetEase Cloud Music (網易雲音楽 - YRC word-sync + LRC)
// ============================================================================

fn parse_yrc_to_ttml(yrc: &str, max_duration_ms: u64) -> Option<String> {
    let mut lines = Vec::new();
    for raw_line in yrc.lines() {
        let trimmed = raw_line.trim();
        if trimmed.is_empty() || trimmed.starts_with('{') || !trimmed.starts_with('[') {
            continue;
        }
        let Some(bracket_end) = trimmed.find(']') else {
            continue;
        };
        let header = &trimmed[1..bracket_end];
        let Some((start_s, dur_s)) = header.split_once(',') else {
            continue;
        };
        let (Ok(line_start), Ok(line_dur)) = (start_s.parse::<u64>(), dur_s.parse::<u64>()) else {
            continue;
        };
        let content = &trimmed[bracket_end + 1..];
        let mut words = Vec::new();
        let mut rest = content;
        let mut plain_text = String::new();
        while let Some(open) = rest.find('(') {
            let after_open = &rest[open + 1..];
            let Some(close) = after_open.find(')') else {
                break;
            };
            let meta = &after_open[..close];
            let after_close = &after_open[close + 1..];
            let next_open = after_close.find('(').unwrap_or(after_close.len());
            let word_text = &after_close[..next_open];
            let mut parts = meta.split(',');
            if let (Some(ws), Some(wd)) = (
                parts.next().and_then(|s| s.parse::<u64>().ok()),
                parts.next().and_then(|s| s.parse::<u64>().ok()),
            ) {
                if !word_text.is_empty() {
                    plain_text.push_str(word_text);
                    let trail = word_text.ends_with(char::is_whitespace);
                    words.push((ws, ws.saturating_add(wd), word_text.to_owned(), trail));
                }
            }
            rest = &after_close[next_open..];
        }
        if !words.is_empty() && !is_credit_line(&plain_text) {
            lines.push((line_start, line_start.saturating_add(line_dur), plain_text, words));
        }
    }
    build_ttml(&lines, max_duration_ms)
}

async fn netease(transport: &Transport, signature: &Signature<'_>) -> Result<Found, YoutubeError> {
    if cooling(transport, Provider::NetEase).await {
        return Ok(Found::default());
    }
    let clean_title = title_search_variants(signature.title)
        .pop()
        .unwrap_or_else(|| signature.title.trim().to_owned());
    let first_artist = first_artist_name(signature.artist);
    let keyword = format!("{clean_title} {first_artist}");
    let body = format!(
        "s={}&type=1&offset=0&limit=10",
        url_encode(keyword.trim())
    );
    let response = transport
        .client
        .post(NETEASE_SEARCH)
        .header(USER_AGENT, BROWSER_AGENT)
        .header(REFERER, "https://music.163.com/")
        .header(COOKIE, "NMTID=; appver=2.7.1.198277; os=pc")
        .header(CONTENT_TYPE, "application/x-www-form-urlencoded")
        .timeout(PROVIDER_TIMEOUT)
        .body(body)
        .send()
        .await
        .map_err(|_| YoutubeError::Network)?;
    match response.status().as_u16() {
        200 => {}
        429 | 503 => {
            cool_down(transport, Provider::NetEase, &response).await;
            return Ok(Found::default());
        }
        code => return Err(YoutubeError::HttpStatus(code)),
    }
    let bytes = read_bounded(response, MAX_RESPONSE).await?;
    let payload: Value = serde_json::from_slice(&bytes).map_err(|_| YoutubeError::Response)?;
    let Some(songs) = payload.pointer("/result/songs").and_then(Value::as_array) else {
        return Ok(Found::default());
    };

    for song in songs.iter().take(6) {
        let Some(id) = song.get("id").and_then(Value::as_u64) else {
            continue;
        };
        let Some(name) = song.get("name").and_then(Value::as_str) else {
            continue;
        };
        let artist_joined = song
            .get("ar")
            .or_else(|| song.get("artists"))
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(|a| a.get("name").and_then(Value::as_str))
                    .collect::<Vec<_>>()
                    .join(", ")
            })
            .unwrap_or_default();
        let dur_ms = song
            .get("dt")
            .or_else(|| song.get("duration"))
            .and_then(Value::as_f64);
        if !same_recording_within(signature, name, &artist_joined, dur_ms, 5000.0) {
            continue;
        }
        let lyric_resp = transport
            .client
            .get(NETEASE_LYRIC)
            .header(USER_AGENT, BROWSER_AGENT)
            .header(REFERER, "https://music.163.com/")
            .header(COOKIE, "NMTID=")
            .timeout(PROVIDER_TIMEOUT)
            .query(&[
                ("id", id.to_string()),
                ("lv", "1".to_owned()),
                ("kv", "1".to_owned()),
                ("tv", "-1".to_owned()),
                ("yv", "1".to_owned()),
            ])
            .send()
            .await
            .map_err(|_| YoutubeError::Network)?;
        if lyric_resp.status().as_u16() != 200 {
            continue;
        }
        let lbytes = read_bounded(lyric_resp, MAX_RESPONSE).await?;
        let Ok(ljson) = serde_json::from_slice::<Value>(&lbytes) else {
            continue;
        };
        if let Some(yrc) = ljson.pointer("/yrc/lyric").and_then(Value::as_str) {
            if let Some(ttml) = parse_yrc_to_ttml(yrc, u64::from(signature.duration_ms)) {
                return Ok(Found {
                    synced: Some(ttml),
                    plain: None,
                    word_synced: true,
                });
            }
        }
        if let Some(lrc) = ljson.pointer("/lrc/lyric").and_then(Value::as_str) {
            let cleaned = strip_paired_chinese_translations(&clean_lrc_credits(
                lrc.trim_start_matches('\u{FEFF}'),
                Some((signature.title, signature.artist)),
            ));
            if valid_lyrics(&cleaned)
                && is_synchronized(&cleaned)
                && lrc_fits_duration(&cleaned, signature.duration_ms)
            {
                return Ok(Found {
                    synced: Some(cleaned),
                    plain: None,
                    word_synced: false,
                });
            }
        }
    }
    Ok(Found::default())
}

// ============================================================================
// 5. QQ Music (smartbox_new.fcg + fcg_query_lyric_new.fcg)
// ============================================================================

async fn qqmusic(transport: &Transport, signature: &Signature<'_>) -> Result<Found, YoutubeError> {
    if cooling(transport, Provider::QqMusic).await {
        return Ok(Found::default());
    }
    let clean_title = title_search_variants(signature.title)
        .pop()
        .unwrap_or_else(|| signature.title.trim().to_owned());
    let first_artist = first_artist_name(signature.artist);
    let key = format!("{clean_title} {first_artist}");
    let mut items: Vec<Value> = Vec::new();
    for query_key in [key.trim(), clean_title.trim()] {
        if query_key.is_empty() {
            continue;
        }
        let response = transport
            .client
            .get(QQ_SMARTBOX)
            .header(USER_AGENT, BROWSER_AGENT)
            .header(REFERER, "https://y.qq.com/")
            .timeout(PROVIDER_TIMEOUT)
            .query(&[
                ("format", "json"),
                ("inCharset", "utf-8"),
                ("outCharset", "utf-8"),
                ("key", query_key),
            ])
            .send()
            .await
            .map_err(|_| YoutubeError::Network)?;
        match response.status().as_u16() {
            200 => {}
            429 | 503 => {
                cool_down(transport, Provider::QqMusic, &response).await;
                return Ok(Found::default());
            }
            code => return Err(YoutubeError::HttpStatus(code)),
        }
        let bytes = read_bounded(response, MAX_RESPONSE).await?;
        let payload: Value = serde_json::from_slice(&bytes).map_err(|_| YoutubeError::Response)?;
        if let Some(found) = payload.pointer("/data/song/itemlist").and_then(Value::as_array)
            && !found.is_empty()
        {
            items = found.clone();
            break;
        }
    }
    if items.is_empty() {
        return Ok(Found::default());
    }
    for item in items.iter().take(4) {
        let Some(mid) = item.get("mid").and_then(Value::as_str) else {
            continue;
        };
        if mid.is_empty()
            || mid.len() > 64
            || !mid.bytes().all(|b| b.is_ascii_alphanumeric())
        {
            continue;
        }
        let c_title = item.get("name").and_then(Value::as_str).unwrap_or_default();
        let c_artist = item
            .get("singer")
            .and_then(Value::as_str)
            .unwrap_or_default();
        if !title_matches_with_variants(signature.title, c_title)
            || !artist_matches(signature.artist, c_artist)
        {
            continue;
        }
        let lyric_resp = transport
            .client
            .get(QQ_LYRIC)
            .header(USER_AGENT, BROWSER_AGENT)
            .header(REFERER, "https://y.qq.com/")
            .timeout(PROVIDER_TIMEOUT)
            .query(&[
                ("songmid", mid),
                ("format", "json"),
                ("nobase64", "1"),
            ])
            .send()
            .await
            .map_err(|_| YoutubeError::Network)?;
        if lyric_resp.status().as_u16() != 200 {
            continue;
        }
        let lbytes = read_bounded(lyric_resp, MAX_RESPONSE).await?;
        let Ok(raw_text) = String::from_utf8(lbytes) else {
            continue;
        };
        let trimmed = raw_text.trim();
        let json_slice = trimmed
            .strip_prefix("MusicJsonCallback(")
            .and_then(|s| s.strip_suffix(')'))
            .unwrap_or(trimmed);
        let Ok(ljson) = serde_json::from_str::<Value>(json_slice) else {
            continue;
        };
        let Some(raw_lrc) = ljson.get("lyric").and_then(Value::as_str) else {
            continue;
        };
        let decoded = unescape_xml(raw_lrc.trim_start_matches('\u{FEFF}'));
        let cleaned = clean_lrc_credits(&decoded, Some((signature.title, signature.artist)));
        if valid_lyrics(&cleaned)
            && is_synchronized(&cleaned)
            && lrc_fits_duration(&cleaned, signature.duration_ms)
        {
            return Ok(Found {
                synced: Some(cleaned),
                plain: None,
                word_synced: false,
            });
        }
    }
    Ok(Found::default())
}

// ============================================================================
// 6. Kugou (KRC word-sync XOR+zlib -> TTML, LRC fallback)
// ============================================================================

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

fn decrypt_krc_bytes(raw: &[u8]) -> Option<String> {
    if raw.len() <= 4 || &raw[..4] != b"krc1" {
        return None;
    }
    let xored: Vec<u8> = raw[4..]
        .iter()
        .enumerate()
        .map(|(i, b)| b ^ KRC_XOR_KEY[i % 16])
        .collect();
    let mut decoder = ZlibDecoder::new(xored.as_slice());
    let mut out = Vec::new();
    decoder
        .by_ref()
        .take((MAX_LYRICS + 1) as u64)
        .read_to_end(&mut out)
        .ok()?;
    if out.len() > MAX_LYRICS {
        return None;
    }
    String::from_utf8(out).ok()
}

fn parse_krc_to_ttml(krc: &str, max_duration_ms: u64) -> Option<String> {
    let mut lines = Vec::new();
    for raw_line in krc.lines() {
        let trimmed = raw_line.trim();
        if !trimmed.starts_with('[') {
            continue;
        }
        let Some(bracket_end) = trimmed.find(']') else {
            continue;
        };
        let header = &trimmed[1..bracket_end];
        let Some((start_s, dur_s)) = header.split_once(',') else {
            continue;
        };
        let (Ok(line_start), Ok(line_dur)) = (start_s.parse::<u64>(), dur_s.parse::<u64>()) else {
            continue;
        };
        let content = &trimmed[bracket_end + 1..];
        let mut words = Vec::new();
        let mut rest = content;
        let mut plain_text = String::new();
        while let Some(open) = rest.find('<') {
            let after_open = &rest[open + 1..];
            let Some(close) = after_open.find('>') else {
                break;
            };
            let meta = &after_open[..close];
            let after_close = &after_open[close + 1..];
            let next_open = after_close.find('<').unwrap_or(after_close.len());
            let word_text = &after_close[..next_open];
            let mut parts = meta.split(',');
            if let (Some(offset), Some(wd)) = (
                parts.next().and_then(|s| s.parse::<u64>().ok()),
                parts.next().and_then(|s| s.parse::<u64>().ok()),
            ) {
                if !word_text.is_empty() {
                    let ws = line_start.saturating_add(offset);
                    plain_text.push_str(word_text);
                    let trail = word_text.ends_with(char::is_whitespace);
                    words.push((ws, ws.saturating_add(wd), word_text.to_owned(), trail));
                }
            }
            rest = &after_close[next_open..];
        }
        if !words.is_empty() && !is_credit_line(&plain_text) {
            lines.push((
                line_start,
                line_start.saturating_add(line_dur),
                plain_text,
                words,
            ));
        }
    }
    build_ttml(&lines, max_duration_ms)
}

async fn kugou(transport: &Transport, signature: &Signature<'_>) -> Result<Found, YoutubeError> {
    if cooling(transport, Provider::Kugou).await {
        return Ok(Found::default());
    }
    let first_artist = first_artist_name(signature.artist);
    let clean_title = title_search_variants(signature.title)
        .pop()
        .unwrap_or_else(|| signature.title.trim().to_owned());
    let keyword = format!("{first_artist} - {clean_title}");
    let duration = signature.duration_ms.to_string();
    let response = transport
        .client
        .get(KUGOU_SEARCH)
        .header(USER_AGENT, AGENT)
        .timeout(PROVIDER_TIMEOUT)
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
            cool_down(transport, Provider::Kugou, &response).await;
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
            || !candidate
                .accesskey
                .bytes()
                .all(|ch| ch.is_ascii_alphanumeric())
        {
            continue;
        }
        // Try KRC word-synced first
        if let Ok(krc_resp) = transport
            .client
            .get(KUGOU_DOWNLOAD)
            .header(USER_AGENT, AGENT)
            .header(REFERER, "https://www.kugou.com/")
            .timeout(PROVIDER_TIMEOUT)
            .query(&[
                ("ver", "1"),
                ("client", "pc"),
                ("id", id.as_str()),
                ("accesskey", candidate.accesskey.as_str()),
                ("fmt", "krc"),
                ("charset", "utf8"),
            ])
            .send()
            .await
            && krc_resp.status().as_u16() == 200
            && let Ok(krc_body) = read_bounded(krc_resp, MAX_RESPONSE).await
            && let Ok(download) = serde_json::from_slice::<KugouDownload>(&krc_body)
            && let Some(raw_bytes) = decode_base64(&download.content)
            && let Some(decrypted) = decrypt_krc_bytes(&raw_bytes)
            && let Some(ttml) = parse_krc_to_ttml(
                decrypted.trim_start_matches('\u{FEFF}'),
                u64::from(signature.duration_ms),
            )
        {
            return Ok(Found {
                synced: Some(ttml),
                plain: None,
                word_synced: true,
            });
        }
        // Fallback to LRC line-synced
        let response = transport
            .client
            .get(KUGOU_DOWNLOAD)
            .header(USER_AGENT, AGENT)
            .header(REFERER, "https://www.kugou.com/")
            .timeout(PROVIDER_TIMEOUT)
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
        let Ok(download) = serde_json::from_slice::<KugouDownload>(&body) else {
            continue;
        };
        let Some(bytes) = decode_base64(&download.content) else {
            continue;
        };
        let Ok(text) = String::from_utf8(bytes) else {
            continue;
        };
        let text = clean_lrc_credits(text.trim_start_matches('\u{FEFF}'), None);
        if valid_lyrics(&text) && is_synchronized(&text) {
            return Ok(Found {
                synced: Some(text),
                plain: None,
                word_synced: false,
            });
        }
    }
    Ok(Found::default())
}

// ============================================================================
// 7. PaxSenix (iTunes zero-auth Search + lyrics.paxsenix.org Apple TTML)
// ============================================================================

fn extract_ttml_from_json_or_xml(body: &str) -> Option<String> {
    let trimmed = body.trim();
    if trimmed.starts_with('<') && trimmed.contains("<tt") {
        return valid_lyrics(trimmed).then(|| trimmed.to_owned());
    }
    let val: Value = serde_json::from_str(trimmed).ok()?;
    for key in ["content", "ttml", "ttmlContent", "lyrics"] {
        if let Some(s) = val.get(key).and_then(Value::as_str) {
            let s = s.trim();
            if s.starts_with('<') && s.contains("<tt") && valid_lyrics(s) {
                return Some(s.to_owned());
            }
        }
    }
    None
}

async fn paxsenix(transport: &Transport, signature: &Signature<'_>) -> Result<Found, YoutubeError> {
    if cooling(transport, Provider::PaxSenix).await {
        return Ok(Found::default());
    }
    let clean_title = title_search_variants(signature.title)
        .pop()
        .unwrap_or_else(|| signature.title.trim().to_owned());
    let first_artist = first_artist_name(signature.artist);
    let term = format!("{clean_title} {first_artist}");
    let has_cjk = signature
        .title
        .chars()
        .chain(signature.artist.chars())
        .any(|ch| is_kana(ch) || is_han(ch));
    let country = if has_cjk || transport.prefer_japanese() {
        "jp"
    } else {
        "us"
    };
    let search_resp = transport
        .client
        .get(ITUNES_SEARCH)
        .header(USER_AGENT, BROWSER_AGENT)
        .timeout(PROVIDER_TIMEOUT)
        .query(&[
            ("term", term.trim()),
            ("country", country),
            ("entity", "song"),
            ("limit", "10"),
        ])
        .send()
        .await
        .map_err(|_| YoutubeError::Network)?;
    if search_resp.status().as_u16() != 200 {
        return Ok(Found::default());
    }
    let bytes = read_bounded(search_resp, MAX_RESPONSE).await?;
    let payload: Value = serde_json::from_slice(&bytes).map_err(|_| YoutubeError::Response)?;
    let Some(results) = payload.get("results").and_then(Value::as_array) else {
        return Ok(Found::default());
    };
    for item in results.iter().take(6) {
        let Some(track_id) = item.get("trackId").and_then(Value::as_u64) else {
            continue;
        };
        let c_title = item
            .get("trackName")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let c_artist = item
            .get("artistName")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let c_dur = item.get("trackTimeMillis").and_then(Value::as_f64);
        if !same_recording_within(signature, c_title, c_artist, c_dur, 5000.0) {
            continue;
        }
        let resp = transport
            .client
            .get(PAXSENIX_APPLE)
            .header(USER_AGENT, BROWSER_AGENT)
            .timeout(PROVIDER_TIMEOUT)
            .query(&[("id", track_id.to_string()), ("ttml", "true".to_owned())])
            .send()
            .await
            .map_err(|_| YoutubeError::Network)?;
        match resp.status().as_u16() {
            200 => {
                let raw = read_bounded(resp, MAX_RESPONSE).await?;
                let Ok(text) = String::from_utf8(raw) else {
                    continue;
                };
                if let Some(ttml) = extract_ttml_from_json_or_xml(&text)
                    && is_synchronized(&ttml)
                {
                    let word_synced = ttml.contains("<span ");
                    return Ok(Found {
                        synced: Some(ttml),
                        plain: None,
                        word_synced,
                    });
                }
            }
            429 | 503 => {
                cool_down(transport, Provider::PaxSenix, &resp).await;
                return Ok(Found::default());
            }
            _ => {}
        }
    }
    Ok(Found::default())
}

// ============================================================================
// 8. BiniLyrics (lyrics-api.binimum.org -> Apple Music TTML)
// ============================================================================

#[derive(Deserialize)]
struct BiniResponse {
    #[serde(default)]
    results: Vec<BiniHit>,
}

#[derive(Deserialize)]
struct BiniHit {
    track_name: Option<String>,
    artist_name: Option<String>,
    duration: Option<f64>,
    #[serde(rename = "lyricsUrl")]
    lyrics_url: Option<String>,
    timing_type: Option<String>,
}

fn is_allowed_ttml_host(url: &Url) -> bool {
    url.scheme() == "https"
        && matches!(
            url.host_str(),
            Some("lrc.red" | "lyrics-api.binimum.org" | "cdn.lrc.red")
        )
}

async fn binilyrics(transport: &Transport, signature: &Signature<'_>) -> Result<Found, YoutubeError> {
    if cooling(transport, Provider::BiniLyrics).await {
        return Ok(Found::default());
    }
    let clean_title = title_search_variants(signature.title)
        .pop()
        .unwrap_or_else(|| signature.title.trim().to_owned());
    let first_artist = first_artist_name(signature.artist);
    let mut query: Vec<(&str, String)> = vec![
        ("title", clean_title),
        ("artist", first_artist.to_owned()),
    ];
    if !signature.album.trim().is_empty() {
        query.push(("album", signature.album.trim().to_owned()));
    }
    if signature.duration_ms > 0 {
        query.push(("duration", ((signature.duration_ms + 500) / 1000).to_string()));
    }
    let mut resp = transport
        .client
        .get(BINILYRICS_URL)
        .header(USER_AGENT, AGENT)
        .timeout(PROVIDER_TIMEOUT)
        .query(&query)
        .send()
        .await
        .map_err(|_| YoutubeError::Network)?;
    if matches!(resp.status().as_u16(), 301 | 302 | 307 | 308)
        && let Some(loc) = resp.headers().get(LOCATION).and_then(|v| v.to_str().ok())
        && let Ok(next_url) = Url::parse(loc)
        && is_allowed_ttml_host(&next_url)
    {
        resp = transport
            .client
            .get(next_url)
            .header(USER_AGENT, AGENT)
            .timeout(PROVIDER_TIMEOUT)
            .send()
            .await
            .map_err(|_| YoutubeError::Network)?;
    }
    match resp.status().as_u16() {
        200 => {}
        404 => return Ok(Found::default()),
        429 | 503 => {
            cool_down(transport, Provider::BiniLyrics, &resp).await;
            return Ok(Found::default());
        }
        code => return Err(YoutubeError::HttpStatus(code)),
    }
    let body = read_bounded(resp, MAX_RESPONSE).await?;
    let parsed: BiniResponse = serde_json::from_slice(&body).map_err(|_| YoutubeError::Response)?;
    for hit in parsed.results.into_iter().take(4) {
        let c_title = hit.track_name.as_deref().unwrap_or_default();
        let c_artist = hit.artist_name.as_deref().unwrap_or_default();
        let c_dur_ms = hit.duration.map(|s| s * 1000.0);
        if !same_recording_within(signature, c_title, c_artist, c_dur_ms, 5000.0) {
            continue;
        }
        let Some(raw_url) = hit.lyrics_url.as_deref() else {
            continue;
        };
        let Ok(url) = Url::parse(raw_url) else {
            continue;
        };
        if !is_allowed_ttml_host(&url) {
            continue;
        }
        let doc_resp = transport
            .client
            .get(url)
            .header(USER_AGENT, AGENT)
            .timeout(PROVIDER_TIMEOUT)
            .send()
            .await
            .map_err(|_| YoutubeError::Network)?;
        if doc_resp.status().as_u16() != 200 {
            continue;
        }
        let doc_bytes = read_bounded(doc_resp, MAX_RESPONSE).await?;
        let Ok(ttml) = String::from_utf8(doc_bytes) else {
            continue;
        };
        if valid_lyrics(&ttml) && is_synchronized(&ttml) {
            let word_synced = hit
                .timing_type
                .as_deref()
                .is_some_and(|t| t.eq_ignore_ascii_case("word"))
                || ttml.contains("<span ");
            return Ok(Found {
                synced: Some(ttml),
                plain: None,
                word_synced,
            });
        }
    }
    Ok(Found::default())
}

// ============================================================================
// 9. lrc.red (search.json -> /s/{ISRC}.ttml)
// ============================================================================

#[derive(Deserialize)]
struct LrcRedSearch {
    #[serde(default)]
    hits: Vec<LrcRedHit>,
}

#[derive(Deserialize)]
struct LrcRedHit {
    isrc: Option<String>,
    title: Option<String>,
    artist: Option<String>,
    duration: Option<f64>,
}

fn valid_isrc(isrc: &str) -> bool {
    let bytes = isrc.as_bytes();
    bytes.len() == 12
        && bytes[0..2].iter().all(u8::is_ascii_alphabetic)
        && bytes[2..5].iter().all(u8::is_ascii_alphanumeric)
        && bytes[5..12].iter().all(u8::is_ascii_digit)
}

async fn lrcred(transport: &Transport, signature: &Signature<'_>) -> Result<Found, YoutubeError> {
    if cooling(transport, Provider::LrcRed).await {
        return Ok(Found::default());
    }
    let clean_title = title_search_variants(signature.title)
        .pop()
        .unwrap_or_else(|| signature.title.trim().to_owned());
    let first_artist = first_artist_name(signature.artist);
    let q = format!("{clean_title} {first_artist}");
    let resp = transport
        .client
        .get(LRCRED_SEARCH)
        .header(USER_AGENT, AGENT)
        .timeout(PROVIDER_TIMEOUT)
        .query(&[("q", q.trim())])
        .send()
        .await
        .map_err(|_| YoutubeError::Network)?;
    match resp.status().as_u16() {
        200 => {}
        404 => return Ok(Found::default()),
        429 | 503 => {
            cool_down(transport, Provider::LrcRed, &resp).await;
            return Ok(Found::default());
        }
        code => return Err(YoutubeError::HttpStatus(code)),
    }
    let body = read_bounded(resp, MAX_RESPONSE).await?;
    let parsed: LrcRedSearch = serde_json::from_slice(&body).map_err(|_| YoutubeError::Response)?;
    for hit in parsed.hits.into_iter().take(6) {
        let Some(isrc) = hit.isrc.as_deref().map(str::trim) else {
            continue;
        };
        if !valid_isrc(isrc) {
            continue;
        }
        let c_title = hit.title.as_deref().unwrap_or_default();
        let c_artist = hit.artist.as_deref().unwrap_or_default();
        let c_dur_ms = hit.duration.map(|s| s * 1000.0);
        if !same_recording(signature, c_title, c_artist, c_dur_ms) {
            continue;
        }
        let doc_url = format!("{LRCRED_DOC_PREFIX}{}.ttml", isrc.to_ascii_uppercase());
        let doc_resp = transport
            .client
            .get(&doc_url)
            .header(USER_AGENT, AGENT)
            .timeout(PROVIDER_TIMEOUT)
            .send()
            .await
            .map_err(|_| YoutubeError::Network)?;
        if doc_resp.status().as_u16() != 200 {
            continue;
        }
        let doc_bytes = read_bounded(doc_resp, MAX_RESPONSE).await?;
        let Ok(ttml) = String::from_utf8(doc_bytes) else {
            continue;
        };
        if valid_lyrics(&ttml) && is_synchronized(&ttml) {
            let word_synced = ttml.contains("<span ");
            return Ok(Found {
                synced: Some(ttml),
                plain: None,
                word_synced,
            });
        }
    }
    Ok(Found::default())
}

// ============================================================================
// 10. BetterLyrics (lyrics-api.boidu.dev/getLyrics - cached Apple TTML)
// ============================================================================

async fn betterlyrics(transport: &Transport, signature: &Signature<'_>) -> Result<Found, YoutubeError> {
    if cooling(transport, Provider::BetterLyrics).await {
        return Ok(Found::default());
    }
    let clean_title = title_search_variants(signature.title)
        .pop()
        .unwrap_or_else(|| signature.title.trim().to_owned());
    let first_artist = first_artist_name(signature.artist);
    let mut query: Vec<(&str, String)> = vec![
        ("s", clean_title),
        ("a", first_artist.to_owned()),
    ];
    if signature.duration_ms > 0 {
        query.push(("d", ((signature.duration_ms + 500) / 1000).to_string()));
    }
    if !signature.album.trim().is_empty() {
        query.push(("al", signature.album.trim().to_owned()));
    }
    let resp = transport
        .client
        .get(BETTERLYRICS_URL)
        .header(USER_AGENT, AGENT)
        .timeout(PROVIDER_TIMEOUT)
        .query(&query)
        .send()
        .await
        .map_err(|_| YoutubeError::Network)?;
    match resp.status().as_u16() {
        200 => {
            let body = read_bounded(resp, MAX_RESPONSE).await?;
            let Ok(text) = String::from_utf8(body) else {
                return Ok(Found::default());
            };
            if let Some(ttml) = extract_ttml_from_json_or_xml(&text)
                && is_synchronized(&ttml)
            {
                let word_synced = ttml.contains("<span ");
                return Ok(Found {
                    synced: Some(ttml),
                    plain: None,
                    word_synced,
                });
            }
            Ok(Found::default())
        }
        // Uncached tracks return 401 ("API key required") or 404: treat as normal cache miss.
        401 | 404 => Ok(Found::default()),
        429 | 503 => {
            cool_down(transport, Provider::BetterLyrics, &resp).await;
            Ok(Found::default())
        }
        code => Err(YoutubeError::HttpStatus(code)),
    }
}

// ============================================================================
// 11. Unison (unison.boidu.dev/lyrics - community TTML / Enhanced LRC / LRC)
// ============================================================================

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct UnisonResponse {
    #[serde(default)]
    success: bool,
    data: Option<UnisonEntry>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct UnisonEntry {
    song: Option<String>,
    artist: Option<String>,
    lyrics: Option<String>,
    format: Option<String>,
    sync_type: Option<String>,
}

async fn unison(transport: &Transport, signature: &Signature<'_>) -> Result<Found, YoutubeError> {
    if cooling(transport, Provider::Unison).await {
        return Ok(Found::default());
    }
    let clean_title = title_search_variants(signature.title)
        .pop()
        .unwrap_or_else(|| signature.title.trim().to_owned());
    let first_artist = first_artist_name(signature.artist);
    let mut query: Vec<(&str, String)> = vec![
        ("song", clean_title),
        ("artist", first_artist.to_owned()),
    ];
    if !signature.album.trim().is_empty() {
        query.push(("album", signature.album.trim().to_owned()));
    }
    if signature.duration_ms > 0 {
        query.push(("duration", ((signature.duration_ms + 500) / 1000).to_string()));
    }
    let resp = transport
        .client
        .get(UNISON_URL)
        .header(USER_AGENT, AGENT)
        .timeout(PROVIDER_TIMEOUT)
        .query(&query)
        .send()
        .await
        .map_err(|_| YoutubeError::Network)?;
    match resp.status().as_u16() {
        200 => {}
        404 => return Ok(Found::default()),
        429 | 503 => {
            cool_down(transport, Provider::Unison, &resp).await;
            return Ok(Found::default());
        }
        code => return Err(YoutubeError::HttpStatus(code)),
    }
    let body = read_bounded(resp, MAX_RESPONSE).await?;
    let parsed: UnisonResponse = serde_json::from_slice(&body).map_err(|_| YoutubeError::Response)?;
    if !parsed.success {
        return Ok(Found::default());
    }
    let Some(entry) = parsed.data else {
        return Ok(Found::default());
    };
    if let Some(song) = entry.song.as_deref()
        && !song.trim().is_empty()
        && !title_matches_with_variants(signature.title, song)
    {
        return Ok(Found::default());
    }
    if let Some(artist) = entry.artist.as_deref()
        && !artist.trim().is_empty()
        && !artist_matches(signature.artist, artist)
    {
        return Ok(Found::default());
    }
    let Some(text) = entry.lyrics.filter(|t| valid_lyrics(t)) else {
        return Ok(Found::default());
    };
    if entry
        .sync_type
        .as_deref()
        .is_some_and(|s| s.eq_ignore_ascii_case("plain"))
    {
        return Ok(Found {
            synced: None,
            plain: Some(text),
            word_synced: false,
        });
    }
    let is_ttml = entry
        .format
        .as_deref()
        .is_some_and(|f| f.eq_ignore_ascii_case("ttml"))
        || text.trim_start().starts_with('<');
    if is_synchronized(&text) && (is_ttml || lrc_fits_duration(&text, signature.duration_ms)) {
        let word_synced = entry
            .sync_type
            .as_deref()
            .is_some_and(|s| s.eq_ignore_ascii_case("wordsync"))
            || text.contains("<span ");
        return Ok(Found {
            synced: Some(text),
            plain: None,
            word_synced,
        });
    }
    Ok(Found {
        synced: None,
        plain: Some(text),
        word_synced: false,
    })
}

// ============================================================================
// 12. YouTube Captions / TimedText (for the exact playing videoId)
// ============================================================================

fn parse_youtube_json3_captions(body: &[u8]) -> Option<String> {
    let payload: Value = serde_json::from_slice(body).ok()?;
    let events = payload.get("events")?.as_array()?;
    let mut lines = Vec::new();
    for ev in events {
        let Some(start_ms) = ev.get("tStartMs").and_then(Value::as_u64) else {
            continue;
        };
        let Some(segs) = ev.get("segs").and_then(Value::as_array) else {
            continue;
        };
        let mut text = String::new();
        for seg in segs {
            if let Some(utf8) = seg.get("utf8").and_then(Value::as_str) {
                text.push_str(utf8);
            }
        }
        let cleaned = text
            .replace('\n', " ")
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        let trimmed = cleaned.trim_matches(|ch: char| ch == '♪' || ch.is_whitespace());
        if !trimmed.is_empty() {
            lines.push(format!("{}{}", format_lrc_stamp(start_ms), trimmed));
        }
    }
    if lines.len() < 3 {
        return None;
    }
    let joined = lines.join("\n");
    valid_lyrics(&joined).then_some(joined)
}

async fn youtube_captions(session: &Session, signature: &Signature<'_>) -> Result<Found, YoutubeError> {
    if !is_video_id(signature.video_id) || cooling(session.transport(), Provider::YoutubeCaptions).await {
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
    let prefer_ja = session.transport().prefer_japanese();
    // Score: prefer manual (non-ASR) tracks, and prefer Japanese when UI is Japanese.
    let mut best_url: Option<(i32, Url)> = None;
    for track in tracks {
        let Some(raw_url) = track.get("baseUrl").and_then(Value::as_str) else {
            continue;
        };
        let Ok(mut url) = Url::parse(raw_url) else {
            continue;
        };
        if url.scheme() != "https"
            || !matches!(url.host_str(), Some("www.youtube.com" | "music.youtube.com"))
            || url.path() != "/api/timedtext"
        {
            continue;
        }
        let is_asr = track.get("kind").and_then(Value::as_str) == Some("asr");
        let lang = track
            .get("languageCode")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_ascii_lowercase();
        let mut score = if is_asr { 0 } else { 100 };
        if prefer_ja && lang.starts_with("ja") {
            score += 50;
        } else if !prefer_ja && lang.starts_with("en") {
            score += 50;
        } else if lang.starts_with("ja") {
            score += 20;
        }
        url.query_pairs_mut().append_pair("fmt", "json3");
        if best_url.as_ref().is_none_or(|(best_score, _)| score > *best_score) {
            best_url = Some((score, url));
        }
    }
    let Some((_, caption_url)) = best_url else {
        return Ok(Found::default());
    };
    let resp = session
        .transport()
        .client
        .get(caption_url)
        .header(USER_AGENT, BROWSER_AGENT)
        .timeout(PROVIDER_TIMEOUT)
        .send()
        .await
        .map_err(|_| YoutubeError::Network)?;
    if resp.status().as_u16() != 200 {
        return Ok(Found::default());
    }
    let body = read_bounded(resp, MAX_RESPONSE).await?;
    if let Some(lrc) = parse_youtube_json3_captions(&body) {
        return Ok(Found {
            synced: Some(lrc),
            plain: None,
            word_synced: false,
        });
    }
    Ok(Found::default())
}

// ============================================================================
// 13. FollowLyrics (followlyrics.com - line-synced LRC HTML extraction)
// ============================================================================

fn strip_html_tags(html: &str) -> String {
    let mut out = String::with_capacity(html.len());
    let mut in_tag = false;
    for ch in html.chars() {
        match ch {
            '<' => in_tag = true,
            '>' => {
                in_tag = false;
                out.push(' ');
            }
            _ if !in_tag => out.push(ch),
            _ => {}
        }
    }
    unescape_xml(&out)
}

fn extract_followlyrics_lrc(page_html: &str, title: &str, artist: &str) -> Option<String> {
    let text = strip_html_tags(page_html);
    let mut blocks: Vec<(u64, String, String)> = Vec::new();
    let bytes = text.as_bytes();
    let mut i = 0;
    let mut stamps: Vec<(usize, usize, u64, String)> = Vec::new();
    while i < bytes.len() {
        if bytes[i] == b'[' {
            if let Some(rel_end) = text[i..].find(']') {
                let end = i + rel_end;
                let tag = &text[i + 1..end];
                if let Some(ms) = parse_lrc_tag_ms(tag) {
                    stamps.push((i, end + 1, ms, text[i..=end].to_owned()));
                    i = end + 1;
                    continue;
                }
            }
        }
        i += 1;
    }
    for idx in 0..stamps.len() {
        let (_, body_start, ms, ref stamp) = stamps[idx];
        let body_end = stamps.get(idx + 1).map_or(text.len(), |next| next.0);
        let raw_body = text[body_start..body_end]
            .trim()
            .trim_start_matches('|')
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        blocks.push((ms, stamp.clone(), raw_body));
    }
    let first_time = blocks.first()?.0;
    let mut prev_time = first_time;
    let mut lines = Vec::new();
    for (ms, stamp, body) in blocks {
        // Stop before FollowLyrics' appended pinyin / translation duplicate sections
        if !lines.is_empty() && ms <= first_time + 1000 && prev_time > ms + 10_000 {
            break;
        }
        prev_time = ms;
        if body.is_empty() || is_credit_line(&body) {
            continue;
        }
        let norm_body = normalize(&body);
        if !artist.is_empty()
            && norm_body.contains(&normalize(title))
            && norm_body.contains(&normalize(first_artist_name(artist)))
            && lines.is_empty()
        {
            continue;
        }
        lines.push(format!("{stamp}{body}"));
    }
    let joined = lines.join("\n");
    (valid_lyrics(&joined) && is_synchronized(&joined)).then_some(joined)
}

async fn followlyrics(transport: &Transport, signature: &Signature<'_>) -> Result<Found, YoutubeError> {
    if cooling(transport, Provider::FollowLyrics).await {
        return Ok(Found::default());
    }
    let clean_title = title_search_variants(signature.title)
        .pop()
        .unwrap_or_else(|| signature.title.trim().to_owned());
    let search_url = format!("{FOLLOWLYRICS_BASE}/search");
    let resp = transport
        .client
        .get(&search_url)
        .header(USER_AGENT, BROWSER_AGENT)
        .timeout(PROVIDER_TIMEOUT)
        .query(&[("name", clean_title.as_str()), ("type", "song")])
        .send()
        .await
        .map_err(|_| YoutubeError::Network)?;
    match resp.status().as_u16() {
        200 => {}
        429 | 503 => {
            cool_down(transport, Provider::FollowLyrics, &resp).await;
            return Ok(Found::default());
        }
        _ => return Ok(Found::default()),
    }
    let body = read_bounded(resp, MAX_RESPONSE).await?;
    let Ok(html) = String::from_utf8(body) else {
        return Ok(Found::default());
    };
    let mut candidates = Vec::new();
    let mut rest = html.as_str();
    while let Some(tr_start) = rest.find("<tr") {
        let after = &rest[tr_start..];
        let Some(tr_end) = after.find("</tr>") else {
            break;
        };
        let row = &after[..tr_end];
        rest = &after[tr_end + 5..];
        let Some(href_pos) = row.find("href=\"/lyrics/") else {
            continue;
        };
        let href_after = &row[href_pos + 6..];
        let Some(href_end) = href_after.find('"') else {
            continue;
        };
        let href = &href_after[..href_end];
        let tds = xml_tags(row, "td");
        let (c_title, c_artist) = if tds.len() >= 2 {
            (strip_html_tags(tds[0]), strip_html_tags(tds[1]))
        } else {
            continue;
        };
        if title_matches_with_variants(signature.title, &c_title)
            && artist_matches(signature.artist, &c_artist)
            && !candidates.contains(&href.to_owned())
        {
            candidates.push(href.to_owned());
            if candidates.len() >= 3 {
                break;
            }
        }
    }
    for href in candidates {
        let page_url = format!("{FOLLOWLYRICS_BASE}{href}");
        let Ok(page_resp) = transport
            .client
            .get(&page_url)
            .header(USER_AGENT, BROWSER_AGENT)
            .timeout(PROVIDER_TIMEOUT)
            .send()
            .await
        else {
            continue;
        };
        if page_resp.status().as_u16() != 200 {
            continue;
        }
        let Ok(page_bytes) = read_bounded(page_resp, MAX_RESPONSE).await else {
            continue;
        };
        let Ok(page_html) = String::from_utf8(page_bytes) else {
            continue;
        };
        if let Some(lrc) = extract_followlyrics_lrc(&page_html, signature.title, signature.artist)
            && lrc_fits_duration(&lrc, signature.duration_ms)
        {
            return Ok(Found {
                synced: Some(lrc),
                plain: None,
                word_synced: false,
            });
        }
    }
    Ok(Found::default())
}

// ============================================================================
// Dispatcher
// ============================================================================

async fn query_provider(
    session: &Session,
    provider: Provider,
    signature: &Signature<'_>,
) -> Result<Found, YoutubeError> {
    let transport = session.transport();
    match provider {
        Provider::PetitLyrics => petitlyrics(transport, signature).await,
        Provider::LyricsPlus => lyricsplus(transport, signature).await,
        Provider::Lrclib => lrclib(transport, signature).await,
        Provider::NetEase => netease(transport, signature).await,
        Provider::QqMusic => qqmusic(transport, signature).await,
        Provider::Kugou => kugou(transport, signature).await,
        Provider::PaxSenix => paxsenix(transport, signature).await,
        Provider::BiniLyrics => binilyrics(transport, signature).await,
        Provider::LrcRed => lrcred(transport, signature).await,
        Provider::BetterLyrics => betterlyrics(transport, signature).await,
        Provider::Unison => unison(transport, signature).await,
        Provider::YoutubeCaptions => youtube_captions(session, signature).await,
        Provider::FollowLyrics => followlyrics(transport, signature).await,
    }
}

pub(super) async fn lookup(session: &Session, request: &Value) -> Result<Value, YoutubeError> {
    let signature = Signature::deserialize(request).map_err(|_| YoutubeError::InvalidRequest)?;
    if !signature.is_valid() {
        return Err(YoutubeError::InvalidRequest);
    }
    let providers = signature.providers();
    let mut plain: Option<(String, Provider)> = None;
    let mut failure = None;

    // Query enabled providers in priority-ordered batches of 2 so latency stays
    // low while strictly honoring the user's configured priority order.
    for batch in providers.chunks(2) {
        let results: Vec<(Provider, Result<Found, YoutubeError>)> = if batch.len() == 2 {
            let (first, second) = tokio::join!(
                query_provider(session, batch[0], &signature),
                query_provider(session, batch[1], &signature)
            );
            vec![(batch[0], first), (batch[1], second)]
        } else {
            vec![(batch[0], query_provider(session, batch[0], &signature).await)]
        };

        for (provider, result) in results {
            match result {
                Ok(Found {
                    synced: Some(synced),
                    plain: found_plain,
                    ..
                }) => {
                    return Ok(json!({
                        "syncedLyrics": synced,
                        "plainLyrics": found_plain,
                        "provider": provider.label(),
                    }));
                }
                Ok(Found {
                    synced: None,
                    plain: Some(text),
                    ..
                }) => {
                    if plain.is_none() {
                        plain = Some((text, provider));
                    }
                }
                Ok(_) => {}
                Err(error) => failure = Some(error),
            }
        }
    }

    match plain {
        Some((text, provider)) => Ok(json!({
            "syncedLyrics": null,
            "plainLyrics": text,
            "provider": provider.label(),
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
    use flate2::{Compression, write::ZlibEncoder};
    use std::io::Write;

    fn signature() -> Signature<'static> {
        Signature {
            title: "千本桜",
            artist: "黒うさP, 初音ミク",
            album: "Original   Album",
            duration_ms: 244_000,
            video_id: "shs0rAiwsGQ",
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
            LrclibRecord { duration: 249.0, ..record() },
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
        assert!(is_synchronized(
            r#"<tt xmlns="http://www.w3.org/ns/ttml"><body><div><p begin="1s">a</p><p begin="2s">b</p><p begin="3s">c</p></div></body></tt>"#
        ));
        assert!(!is_synchronized(
            r#"<tt xmlns="http://www.w3.org/ns/ttml" itunes:timing="None"><body><div><p begin="1s">a</p><p begin="2s">b</p><p begin="3s">c</p></div></body></tt>"#
        ));
    }

    #[test]
    fn decodes_kugou_lrc_and_krc_word_sync() {
        let encoded = "W3RpOnhdClswMDowMC4wMF3kvZzor43vvJpBClswMDowMS4wMF1h";
        let text = String::from_utf8(decode_base64(encoded).unwrap()).unwrap();
        assert_eq!(clean_lrc_credits(&text, None), "[00:01.00]a");
        assert!(decode_base64("@@@").is_none());

        let sample_krc = "[1000,1000]<0,500,0>大<500,500,0>胆\n[2000,1000]<0,500,0>不<500,500,0>敵\n[3000,1000]<0,1000,0>に";
        let mut encoder = ZlibEncoder::new(Vec::new(), Compression::default());
        encoder.write_all(sample_krc.as_bytes()).unwrap();
        let compressed = encoder.finish().unwrap();
        let mut krc_bytes = b"krc1".to_vec();
        for (i, b) in compressed.iter().enumerate() {
            krc_bytes.push(b ^ KRC_XOR_KEY[i % 16]);
        }
        let decrypted = decrypt_krc_bytes(&krc_bytes).unwrap();
        assert_eq!(decrypted, sample_krc);
        let ttml = parse_krc_to_ttml(&decrypted, 10_000).unwrap();
        assert!(ttml.contains(r#"<span begin="1000ms" end="1500ms">大</span><span begin="1500ms" end="2000ms">胆</span>"#));
    }

    #[test]
    fn validates_signature_and_all_provider_ids() {
        assert!(signature().is_valid());
        assert!(!Signature { title: " ", ..signature() }.is_valid());
        assert!(!Signature { artist: "a\nb", ..signature() }.is_valid());
        assert!(!Signature { duration_ms: 0, video_id: "", ..signature() }.is_valid());
        assert!(Signature { duration_ms: 0, video_id: "shs0rAiwsGQ", ..signature() }.is_valid());
        assert!(!Signature { duration_ms: 3_600_001, ..signature() }.is_valid());
        assert!(!Signature { providers: Some(vec!["unknown_provider"]), ..signature() }.is_valid());
        let all = vec![
            "petitlyrics",
            "lyricsplus",
            "lrclib",
            "netease",
            "qqmusic",
            "kugou",
            "paxsenix",
            "binilyrics",
            "lrcred",
            "betterlyrics",
            "unison",
            "youtube_captions",
            "followlyrics",
        ];
        let sig = Signature {
            providers: Some(all),
            ..signature()
        };
        assert!(sig.is_valid());
        assert_eq!(sig.providers().len(), 13);
    }

    #[test]
    fn wsy_preserves_cjk_without_bogus_spaces_and_parses_yrc_kpoe_captions() {
        let wsy = concat!(
            "<wsy><linenum>3</linenum>",
            "<line><linestring>大胆</linestring><word><starttime>1000</starttime><endtime>1400</endtime><wordstring>大</wordstring></word>",
            "<word><starttime>1400</starttime><endtime>1800</endtime><wordstring>胆</wordstring></word></line>",
            "<line><linestring>不</linestring><word><starttime>2000</starttime><endtime>2500</endtime><wordstring>不</wordstring></word></line>",
            "<line><linestring>敵</linestring><word><starttime>3000</starttime><endtime>3500</endtime><wordstring>敵</wordstring></word></line></wsy>"
        );
        let ttml = wsy_to_ttml(wsy, 20_000).unwrap();
        assert!(ttml.contains(
            r#"<p begin="1000ms" end="1800ms"><span begin="1000ms" end="1400ms">大</span><span begin="1400ms" end="1800ms">胆</span></p>"#
        ));

        let yrc = "[1000,900](1000,400,0)愛(1400,500,0)を\n[2000,900](2000,900,0)歌う\n[3000,900](3000,900,0)よ";
        let yrc_ttml = parse_yrc_to_ttml(yrc, 20_000).unwrap();
        assert!(yrc_ttml.contains(r#"<span begin="1000ms" end="1400ms">愛</span><span begin="1400ms" end="1900ms">を</span>"#));

        let kpoe = br#"{"type":"Word","lyrics":[
            {"time":1000,"duration":800,"text":"Hello world","syllabus":[{"time":1000,"duration":400,"text":"Hello "},{"time":1400,"duration":400,"text":"world"}]},
            {"time":2000,"duration":800,"text":"Second","syllabus":[{"time":2000,"duration":800,"text":"Second"}]},
            {"time":3000,"duration":800,"text":"Third","syllabus":[{"time":3000,"duration":800,"text":"Third"}]}
        ]}"#;
        let kpoe_found = parse_kpoe_json(kpoe, 20_000).unwrap();
        assert!(kpoe_found.word_synced);
        assert!(kpoe_found.synced.unwrap().contains(r#"<span begin="1000ms" end="1400ms">Hello</span> <span begin="1400ms" end="1800ms">world</span>"#));

        let json3 = r#"{"events":[
            {"tStartMs":1000,"segs":[{"utf8":"一行目"}]},
            {"tStartMs":3000,"segs":[{"utf8":"二行目"}]},
            {"tStartMs":5000,"segs":[{"utf8":"三行目"}]}
        ]}"#
        .as_bytes();
        let captions = parse_youtube_json3_captions(json3).unwrap();
        assert!(captions.contains("[00:01.000]一行目"));
        assert!(is_synchronized(&captions));

        let paired = "[00:05.00]夢を見ていた\n[00:05.00]做了一个梦\n[00:10.00]光の中へ\n[00:10.00]走向光芒";
        let stripped = strip_paired_chinese_translations(paired);
        assert!(stripped.contains("夢を見ていた"));
        assert!(!stripped.contains("做了一个梦"));
        assert!(valid_isrc("JPC231500511"));
        assert!(!valid_isrc("../etc/passwd"));
    }

    #[tokio::test]
    #[ignore = "opt-in live network lyrics accuracy probe"]
    async fn live_lyrics_accuracy_probe() {
        use std::sync::Arc;
        let transport = Arc::new(Transport::new().expect("transport"));
        let session = Session::new(transport, None);

        let sample: &[(&str, &str, &str, u32, &str)] = &[
            // (group, title, artist, duration_ms, video_id)
            ("vocaloid", "千本桜", "黒うさP", 243_000, ""),
            ("vocaloid", "ラビットホール", "DECO*27", 158_000, "eSW2LVbPThw"),
            ("vocaloid", "モニタリング", "DECO*27", 177_000, ""),
            ("vocaloid", "ヴァンパイア", "DECO*27", 180_000, ""),
            ("vocaloid", "オーバーライド", "吉田夜世", 142_000, ""),
            ("vocaloid", "メズマライザー", "サツキ", 155_000, ""),
            ("vocaloid", "シャルル", "バルーン", 230_000, ""),
            ("vocaloid", "フォニイ", "ツミキ", 188_000, ""),
            ("vocaloid", "神っぽいな", "ピノキオピー", 204_000, ""),
            ("vocaloid", "ローリンガール", "wowaka", 196_000, ""),
            ("vocaloid", "天ノ弱", "164", 190_000, ""),
            ("vocaloid", "炉心融解", "iroha(sasaki)", 328_000, ""),
            ("vocaloid", "KING", "Kanaria", 134_000, ""),
            ("jpop", "アイドル", "YOASOBI", 213_000, "ZRtdQ81jPUQ"),
            ("jpop", "うっせぇわ", "Ado", 204_000, ""),
            ("cover", "千本桜", "和楽器バンド", 245_000, ""),
            ("english", "Shape of You", "Ed Sheeran", 233_000, ""),
        ];

        let snippet = |synced: &str| -> String {
            let mut text = String::new();
            let mut in_tag = false;
            for ch in synced.chars() {
                if ch == '<' {
                    in_tag = true;
                    continue;
                }
                if ch == '>' {
                    in_tag = false;
                    text.push(' ');
                    continue;
                }
                if !in_tag {
                    text.push(ch);
                }
            }
            text.split_whitespace()
                .collect::<Vec<_>>()
                .join(" ")
                .chars()
                .take(48)
                .collect()
        };

        let mut synced_hits = 0usize;
        let mut word_hits = 0usize;
        let mut plain_hits = 0usize;
        println!("=== Default 6 providers (petitlyrics, lyricsplus, lrclib, netease, qqmusic, kugou) ===");
        for &(group, title, artist, dur, vid) in sample {
            let mut req = json!({
                "title": title,
                "artist": artist,
                "durationMs": dur,
                "providers": ["petitlyrics", "lyricsplus", "lrclib", "netease", "qqmusic", "kugou"],
            });
            if !vid.is_empty() {
                req["videoId"] = json!(vid);
            }
            let res = lookup(&session, &req).await.unwrap_or_else(|_| json!({}));
            let provider = res["provider"].as_str().unwrap_or("-");
            let synced = res["syncedLyrics"].as_str();
            let plain = res["plainLyrics"].as_str();
            let word = synced.is_some_and(|s| s.contains("<span "));
            if let Some(s) = synced {
                synced_hits += 1;
                if word {
                    word_hits += 1;
                }
                println!(
                    "  [{group:8}] {title} / {artist} => {provider} ({}, {}B) | {}",
                    if word { "WORD" } else { "LINE" },
                    s.len(),
                    snippet(s)
                );
            } else if let Some(p) = plain {
                plain_hits += 1;
                println!("  [{group:8}] {title} / {artist} => {provider} (PLAIN, {}B)", p.len());
            } else {
                println!("  [{group:8}] {title} / {artist} => MISS");
            }
        }
        println!(
            "DEFAULT SUMMARY: synced={synced_hits}/{}, word={word_hits}/{}, plain={plain_hits}/{}",
            sample.len(),
            sample.len(),
            sample.len()
        );

        println!("\n=== Individual provider smoke check (all 13 providers) ===");
        let probes: &[(&str, &str, &str, u32, &str)] = &[
            ("petitlyrics", "千本桜", "黒うさP", 243_000, ""),
            ("lyricsplus", "ラビットホール", "DECO*27", 158_000, ""),
            ("lrclib", "ラビットホール", "DECO*27", 158_000, ""),
            ("netease", "ラビットホール", "DECO*27", 158_000, ""),
            ("qqmusic", "アイドル", "YOASOBI", 213_000, ""),
            ("kugou", "夜に駆ける", "YOASOBI", 261_000, ""),
            ("paxsenix", "ラビットホール", "DECO*27", 158_000, ""),
            ("binilyrics", "夜に駆ける", "YOASOBI", 261_000, ""),
            ("lrcred", "Shape of You", "Ed Sheeran", 233_000, ""),
            ("betterlyrics", "Shape of You", "Ed Sheeran", 233_000, ""),
            ("unison", "Shape of You", "Ed Sheeran", 233_000, ""),
            ("youtube_captions", "ラビットホール", "DECO*27", 158_000, "eSW2LVbPThw"),
            ("followlyrics", "Shape of You", "Ed Sheeran", 233_000, ""),
        ];
        for &(prov, title, artist, dur, vid) in probes {
            let mut req = json!({
                "title": title,
                "artist": artist,
                "durationMs": dur,
                "providers": [prov],
            });
            if !vid.is_empty() {
                req["videoId"] = json!(vid);
            }
            let res = lookup(&session, &req).await.unwrap_or_else(|_| json!({}));
            let got = res["provider"].as_str().unwrap_or("MISS");
            let synced = res["syncedLyrics"].as_str();
            let word = synced.is_some_and(|s| s.contains("<span "));
            if let Some(s) = synced {
                println!(
                    "  [{prov:16}] {title} => {got} ({}, {}B) | {}",
                    if word { "WORD" } else { "LINE" },
                    s.len(),
                    snippet(s)
                );
            } else if let Some(p) = res["plainLyrics"].as_str() {
                println!("  [{prov:16}] {title} => {got} (PLAIN, {}B)", p.len());
            } else {
                println!("  [{prov:16}] {title} => MISS");
            }
        }
    }
}
