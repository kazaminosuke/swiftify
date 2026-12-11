// SPDX-License-Identifier: GPL-3.0-or-later AND GPL-3.0-only
//
// Swiftify's own code here is GPL-3.0-or-later. `strip_paired_chinese_translations`
// is GPL-3.0-only: see its comment.
//
// External lyrics across keyless providers. The search module considers
// recording confidence, timing granularity and user-configured priority.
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
//   - amll             AMLL TTML Database (CC0 word-synced TTML, found in the index of its repository)
//   - vocadb           VocaDB and UtaiteDB (the words of vocal-synthesizer songs and covers, by video id)
//
use std::{
    borrow::Cow,
    collections::{BTreeMap, BTreeSet},
    io::Read,
    ops::Deref,
    time::{Duration, SystemTime},
};

use base64::{Engine, engine::general_purpose::STANDARD_NO_PAD};
use flate2::read::ZlibDecoder;
use reqwest::header::{ACCEPT, CONTENT_TYPE, COOKIE, LOCATION, REFERER, RETRY_AFTER, USER_AGENT};
use reqwest::{RequestBuilder, Response, Url};
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::{
    sync::{Mutex, Semaphore, SemaphorePermit},
    time::Instant,
};

use super::{Session, Transport, YoutubeError, is_video_id, transport::read_bounded};

mod amll;
mod captions;
mod matching;
#[cfg(test)]
mod probe;
mod reference;
mod search;
mod ttml;
mod vocadb;

use matching::{
    artist_matches, cover_info, first_artist_name, normalize, plain_work_title,
    recording_artist_matches, same_recording, same_recording_within, synthetic_voice,
    title_matches_with_variants, title_search_variants, version_mismatch, video_credit,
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
const LYRICSPLUS_MIRRORS: [&str; 2] = [
    "https://lyricsplus.prjktla.my.id",
    "https://lyricsplus.binimum.org",
];

const KRC_XOR_KEY: [u8; 16] = [
    64, 71, 97, 119, 94, 50, 116, 71, 81, 54, 49, 45, 206, 210, 110, 105,
];

const MAX_RESPONSE: usize = 1024 * 1024;
const MAX_LYRICS: usize = 512 * 1024;
const MAX_TRACK_MS: u64 = 3_600_000;
const TIMELINE_TOLERANCE_MS: u64 = 15_000;
const PROVIDER_TIMEOUT: Duration = Duration::from_secs(5);
const DURATION_TOLERANCE_MS: f64 = 3500.0;
const PETIT_DURATION_TOLERANCE_MS: f64 = 12_000.0;
/// probes run by hand don't speak for the app
#[cfg(test)]
const AGENT: &str = "lyrics-probe/1.0";
#[cfg(not(test))]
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
#[repr(usize)]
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
    Amll,
    VocaDb,
}

impl Provider {
    const COUNT: usize = 15;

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
            "amll" => Some(Self::Amll),
            "vocadb" => Some(Self::VocaDb),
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
            Self::Amll => "amll",
            Self::VocaDb => "vocadb",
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
            Self::Amll => "AMLL TTML Database",
            Self::VocaDb => "VocaDB",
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
            && u64::from(self.duration_ms) <= MAX_TRACK_MS
            && (self.video_id.is_empty() || is_video_id(self.video_id))
            && (self.duration_ms >= 1000 || (self.duration_ms == 0 && !self.video_id.is_empty()))
            && self.providers.as_ref().is_none_or(|providers| {
                providers.len() <= 24
                    && providers
                        .iter()
                        .all(|name| Provider::from_id(name).is_some())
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

    fn title_variants(&self) -> Vec<String> {
        let mut variants = title_search_variants(self.title);
        if let Some(cover) = cover_info(self.title, self.artist)
            && !variants.contains(&cover.title)
        {
            variants.push(cover.title);
        }
        if let Some(credit) = video_credit(self.title) {
            let work = credit.work_title(self.artist);
            if !variants.iter().any(|title| title == work) {
                variants.push(work.to_owned());
            }
        }
        variants
    }

    fn credited_artist(&self) -> Cow<'_, str> {
        if let Some(performer) =
            cover_info(self.title, self.artist).and_then(|cover| cover.performer)
            && !synthetic_voice(&performer)
        {
            return Cow::Owned(performer);
        }
        match video_credit(self.title).and_then(|credit| credit.artist) {
            Some(artist) => Cow::Owned(artist),
            None => Cow::Borrowed(self.artist.trim()),
        }
    }
}

fn valid_lyrics(value: &str) -> bool {
    value.len() <= MAX_LYRICS && !value.trim().is_empty() && !value.contains('\0')
}

fn inspect_lrc(value: &str, duration_ms: u32) -> Option<bool> {
    if !valid_lyrics(value) {
        return None;
    }
    let limit = timeline_limit(u64::from(duration_ms));
    let offset = value
        .lines()
        .filter_map(|line| {
            let (key, number) = line
                .trim()
                .strip_prefix('[')?
                .strip_suffix(']')?
                .split_once(':')?;
            key.eq_ignore_ascii_case("offset")
                .then(|| number.trim().parse::<i32>().ok())
                .flatten()
        })
        .next_back()
        .map_or(0, i64::from);
    let mut starts = BTreeSet::new();
    let mut word_synced = false;
    for row in value.lines() {
        let mut body = row.trim_start_matches('\u{feff}').trim_start();
        let mut line_starts = Vec::new();
        while let Some((tag, text)) = body.strip_prefix('[').and_then(|line| line.split_once(']')) {
            let Some(start) = parse_lrc_tag_ms(tag) else {
                break;
            };
            let adjusted = (start as i64 - offset).max(0) as u64;
            if adjusted > limit {
                return None;
            }
            line_starts.push(adjusted);
            body = text.trim_start();
        }
        let Some(first) = line_starts.first().copied() else {
            continue;
        };
        let (has_text, precise) = lrc_line_detail(body, first, offset, limit);
        if has_text {
            word_synced |= precise;
            starts.extend(line_starts);
        }
    }
    (starts.len() >= 3).then_some(word_synced)
}

fn lrc_line_detail(body: &str, first: u64, offset: i64, limit: u64) -> (bool, bool) {
    let mut previous_time = first;
    let mut previous_marker = 0;
    let mut actual_words = 0;
    let mut has_text = false;
    let mut valid_detail = true;
    for (stamp, time) in inline_lrc_stamps(body) {
        let has_word = !body[previous_marker..stamp.start].trim().is_empty();
        let time = (time as i64 - offset).max(0) as u64;
        valid_detail &= time >= previous_time && time <= limit;
        actual_words += usize::from(has_word && time > previous_time);
        has_text |= has_word;
        previous_time = time;
        previous_marker = stamp.end;
    }
    has_text |= !body[previous_marker..].trim().is_empty();
    (has_text, valid_detail && actual_words >= 2)
}

fn inline_lrc_stamps(body: &str) -> impl Iterator<Item = (std::ops::Range<usize>, u64)> + '_ {
    let mut cursor = 0;
    std::iter::from_fn(move || {
        loop {
            let start = cursor + body[cursor..].find('<')?;
            cursor = start + 1;
            if let Some(length) = body.as_bytes()[cursor..]
                .iter()
                .take(20)
                .position(|byte| *byte == b'>')
                && let Some(time) = parse_lrc_tag_ms(&body[cursor..cursor + length])
            {
                cursor += length + 1;
                return Some((start..cursor, time));
            }
        }
    })
}

fn strip_inline_lrc_stamps(body: &str) -> String {
    let mut text = String::with_capacity(body.len());
    let mut cursor = 0;
    for (stamp, _) in inline_lrc_stamps(body) {
        text.push_str(&body[cursor..stamp.start]);
        cursor = stamp.end;
    }
    text.push_str(&body[cursor..]);
    text
}

fn parse_lrc_tag_ms(tag: &str) -> Option<u64> {
    let (min_str, sec_part) = tag.split_once(':')?;
    if min_str.is_empty() || min_str.len() > 4 || !min_str.bytes().all(|byte| byte.is_ascii_digit())
    {
        return None;
    }
    let minutes: u64 = min_str.parse().ok()?;
    let (sec_str, frac_str) = sec_part
        .split_once('.')
        .or_else(|| sec_part.split_once(':'))
        .unwrap_or((sec_part, ""));
    if sec_str.is_empty() || sec_str.len() > 2 || !sec_str.bytes().all(|byte| byte.is_ascii_digit())
    {
        return None;
    }
    let seconds: u64 = sec_str.parse().ok()?;
    if minutes > MAX_TRACK_MS / 60_000 + 1
        || seconds >= 60
        || !frac_str.bytes().all(|byte| byte.is_ascii_digit())
    {
        return None;
    }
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

fn timeline_limit(duration_ms: u64) -> u64 {
    (if duration_ms == 0 {
        MAX_TRACK_MS
    } else {
        duration_ms
    }) + TIMELINE_TOLERANCE_MS
}

/// the lines of an LRC file, as they are timed
fn lrc_lines(value: &str) -> Vec<(u64, String)> {
    let mut lines = Vec::new();
    for row in value.lines() {
        let mut body = row.trim_start_matches('\u{feff}').trim_start();
        let mut starts = Vec::new();
        while let Some((tag, text)) = body.strip_prefix('[').and_then(|line| line.split_once(']'))
            && let Some(start) = parse_lrc_tag_ms(tag)
        {
            starts.push(start);
            body = text.trim_start();
        }
        let words = strip_inline_lrc_stamps(body).trim().to_owned();
        if !words.is_empty() {
            lines.extend(starts.into_iter().map(|start| (start, words.clone())));
        }
    }
    lines
}

/// whether lyrics that end there can be of a song that long. What was looked
/// for by title and artist, and ends neither past the song's end nor long
/// before it, is taken to be of the same recording.
fn fits(end: u64, duration_ms: u32) -> bool {
    let duration = u64::from(duration_ms);
    duration > 0 && end <= duration + 1500 && end >= duration / 2
}

#[cfg(test)]
fn is_synchronized(value: &str) -> bool {
    if value.trim_start().starts_with('<') {
        ttml::inspect(value, 0).is_some()
    } else {
        inspect_lrc(value, 0).is_some()
    }
}

#[derive(Default)]
struct Found {
    evidence: Evidence,
    synced: Option<String>,
    plain: Option<String>,
    word_synced: bool,
    /// shown to be of this recording by more than what it was found by
    checked: bool,
}

#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
enum Evidence {
    #[default]
    Recording,
    QueryOnly,
    OriginalWork,
    Captions(captions::Kind),
}

pub(super) struct Requests {
    slots: [Mutex<()>; Provider::COUNT],
    http: Semaphore,
    cooldowns: Mutex<BTreeMap<String, Instant>>,
    lrclib_next: Mutex<Instant>,
    lyricsplus_mirror: Mutex<Option<&'static str>>,
    amll: Mutex<amll::Shelf>,
    #[cfg(test)]
    started: std::sync::atomic::AtomicUsize,
    #[cfg(test)]
    pub(super) catalogue_started: std::sync::atomic::AtomicUsize,
}

impl Requests {
    pub(super) fn new() -> Self {
        Self {
            slots: std::array::from_fn(|_| Mutex::new(())),
            http: Semaphore::new(4),
            cooldowns: Mutex::new(BTreeMap::new()),
            lrclib_next: Mutex::new(Instant::now()),
            lyricsplus_mirror: Mutex::new(None),
            amll: Mutex::default(),
            #[cfg(test)]
            started: std::sync::atomic::AtomicUsize::new(0),
            #[cfg(test)]
            catalogue_started: std::sync::atomic::AtomicUsize::new(0),
        }
    }
}

struct LyricsReply<'a> {
    response: Response,
    _permit: SemaphorePermit<'a>,
}

impl Deref for LyricsReply<'_> {
    type Target = Response;

    fn deref(&self) -> &Response {
        &self.response
    }
}

impl LyricsReply<'_> {
    async fn read(self) -> Result<Vec<u8>, YoutubeError> {
        read_bounded(self.response, MAX_RESPONSE).await
    }
}

fn retry_delay(value: Option<&str>, now: SystemTime) -> Duration {
    value
        .and_then(|text| {
            text.trim()
                .parse()
                .ok()
                .map(Duration::from_secs)
                .or_else(|| {
                    httpdate::parse_http_date(text)
                        .ok()
                        .map(|date| date.duration_since(now).unwrap_or_default())
                })
        })
        .unwrap_or(Duration::from_secs(60))
        .max(Duration::from_secs(15))
}

fn https_service_url(url: &Url) -> bool {
    url.scheme() == "https"
        && url.username().is_empty()
        && url.password().is_none()
        && url.port().is_none()
        && url.fragment().is_none()
}

async fn request_lyrics(
    transport: &Transport,
    provider: Provider,
    request: RequestBuilder,
) -> Result<LyricsReply<'_>, YoutubeError> {
    let request = request
        .timeout(PROVIDER_TIMEOUT)
        .build()
        .map_err(|_| YoutubeError::InvalidRequest)?;
    if !https_service_url(request.url()) {
        return Err(YoutubeError::InvalidRequest);
    }
    let requests = &transport.lyric_requests;
    let key = if provider == Provider::LyricsPlus {
        request
            .url()
            .host_str()
            .ok_or(YoutubeError::InvalidRequest)?
            .to_owned()
    } else {
        provider.id().to_owned()
    };
    if provider == Provider::Lrclib {
        let mut next = requests.lrclib_next.lock().await;
        tokio::time::sleep_until(*next).await;
        *next = Instant::now() + Duration::from_millis(250);
    }
    let permit = requests
        .http
        .acquire()
        .await
        .map_err(|_| YoutubeError::Network)?;
    if requests
        .cooldowns
        .lock()
        .await
        .get(&key)
        .is_some_and(|until| *until > Instant::now())
    {
        return Err(YoutubeError::HttpStatus(429));
    }
    #[cfg(test)]
    requests
        .started
        .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let response = transport
        .client
        .execute(request)
        .await
        .map_err(|_| YoutubeError::Network)?;
    if matches!(response.status().as_u16(), 429 | 503) {
        let delay = retry_delay(
            response
                .headers()
                .get(RETRY_AFTER)
                .and_then(|v| v.to_str().ok()),
            SystemTime::now(),
        );
        let now = Instant::now();
        let until = now
            .checked_add(delay)
            .unwrap_or(now + Duration::from_secs(86_400));
        let mut cooldowns = requests.cooldowns.lock().await;
        let cooldown = cooldowns.entry(key).or_insert(until);
        *cooldown = (*cooldown).max(until);
    }
    Ok(LyricsReply {
        response,
        _permit: permit,
    })
}

fn decode_base64(input: &str) -> Option<Vec<u8>> {
    let encoded: Vec<u8> = input
        .bytes()
        .filter(|byte| !byte.is_ascii_whitespace())
        .collect();
    let unpadded = encoded
        .strip_suffix(b"==")
        .or_else(|| encoded.strip_suffix(b"="))
        .unwrap_or(&encoded);
    STANDARD_NO_PAD.decode(unpadded).ok()
}

fn is_credit_line(text: &str) -> bool {
    let trimmed = text.trim();
    const PREFIXES: &[&str] = &[
        "作词",
        "作詞",
        "作曲",
        "编曲",
        "編曲",
        "词：",
        "曲：",
        "詞：",
        "曲：",
        "词:",
        "曲:",
        "詞:",
        "曲:",
        "制作人",
        "製作人",
        "混音",
        "母带",
        "录音",
        "策划",
        "监制",
        "出品",
        "演唱",
        "原唱",
        "和声",
        "吉他",
        "贝斯",
        "鼓",
        "弦乐",
        "lyricist:",
        "composer:",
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
    let norm_title = drop_title_header
        .map(|(t, _)| normalize(t))
        .unwrap_or_default();
    let norm_artist = drop_title_header
        .map(|(_, a)| normalize(first_artist_name(a)))
        .unwrap_or_default();
    let mut out = Vec::new();
    for (idx, line) in lrc.lines().enumerate() {
        let line = line.trim();
        let Some((tag, content)) = line.strip_prefix('[').and_then(|line| line.split_once(']'))
        else {
            if !line.is_empty() {
                out.push(line);
            }
            continue;
        };
        if parse_lrc_tag_ms(tag).is_none() {
            if tag.starts_with("offset:") {
                out.push(line);
            }
            continue;
        }
        let text = content.trim();
        if is_credit_line(text) {
            continue;
        }
        if idx < 4 && !norm_title.is_empty() && !norm_artist.is_empty() && text.contains(" - ") {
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
/// of a Japanese kana-containing line.
///
/// Ported from `removePairedChineseTranslationRows` in MusicBeatSP
/// `app/src/main/java/com/music/bitchord/data/lyrics/NetEaseLyrics.kt`
/// (https://github.com/Kdroidwin/MusicBeatSP, 2026-12-01),
/// Copyright (C) Kdroidwin and the MusicBeatSP contributors, GPL-3.0-only.
/// Rewritten in Rust for Swiftify's LRC rows on 2026-12-01.
fn strip_paired_chinese_translations(lrc: &str) -> String {
    let mut rows: Vec<(&str, Option<u64>, &str)> = Vec::new();
    let mut japanese_times = BTreeSet::new();
    for line in lrc.lines() {
        let trimmed = line.trim();
        let parsed = trimmed.strip_prefix('[').and_then(|rest| {
            let end = rest.find(']')?;
            let ms = parse_lrc_tag_ms(&rest[..end])?;
            Some((ms, rest[end + 1..].trim()))
        });
        if let Some((ms, text)) = parsed {
            if text.chars().any(is_kana) {
                japanese_times.insert(ms);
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
        // XML's named and numeric entities fit in this bounded prefix.
        if let Some(semi) = rest.bytes().take(16).position(|byte| byte == b';') {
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
                    .or_else(|| {
                        ent.strip_prefix('#')
                            .and_then(|dec| dec.parse::<u32>().ok())
                    })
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
            ch if ch < ' ' && !matches!(ch, '\t' | '\n' | '\r') => {}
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

type TimedSpan = (u64, u64, String, bool);
type TimedLine = (u64, u64, String, Vec<TimedSpan>);

/// What a source can say about a line beyond its lead vocal: the backing
/// vocal sung over it, and which singer leads it in a duet.
#[derive(Default)]
struct LineExtras {
    background: Vec<TimedSpan>,
    agent: Option<String>,
}

const TTML_METADATA_NS: &str = "http://www.w3.org/ns/ttml#metadata";

/// Provider adapters express milliseconds on the track clock. In standard TTML
/// span offset expressions are relative to their paragraph's start.
fn build_ttml(lines: &[TimedLine], duration_ms: u64) -> Option<String> {
    build_ttml_with_extras(lines, &[], &[], duration_ms)
}

/// Backing vocals become an Apple-style `ttm:role="x-bg"` span inside the
/// line, and a duet's singers `ttm:agent` declarations, so the TTML reader
/// keeps them apart from the lead vocal's word timing.
fn build_ttml_with_extras(
    lines: &[TimedLine],
    extras: &[LineExtras],
    agents: &[(String, bool)],
    duration_ms: u64,
) -> Option<String> {
    let mut ttml =
        format!(r#"<tt xmlns="http://www.w3.org/ns/ttml" xmlns:ttm="{TTML_METADATA_NS}">"#);
    if !agents.is_empty() {
        ttml.push_str("<head><metadata>");
        for (id, group) in agents {
            ttml.push_str(&format!(
                r#"<ttm:agent type="{}" xml:id="{}"/>"#,
                if *group { "group" } else { "person" },
                escape_xml_text(id)
            ));
        }
        ttml.push_str("</metadata></head>");
    }
    ttml.push_str("<body><div>");
    let limit = timeline_limit(duration_ms);
    let mut starts = BTreeSet::new();
    for (index, (start, end, fallback_text, words)) in lines.iter().enumerate() {
        let extra = extras.get(index);
        if *start > limit {
            return None;
        }
        let timed_words = words
            .iter()
            .filter(|(_, _, text, _)| !text.trim().is_empty());
        let mut previous_start = *start;
        let mut word_end = *start;
        let has_usable_words = !words.is_empty()
            && timed_words.clone().all(|(word_start, word_stop, _, _)| {
                let valid = *word_start >= previous_start
                    && *word_stop > *word_start
                    && *word_stop <= limit;
                previous_start = *word_start;
                word_end = word_end.max(*word_stop);
                valid
            })
            && word_end > *start;
        let words_match_text = fallback_text.trim().is_empty()
            || words
                .iter()
                .flat_map(|(_, _, text, _)| text.chars())
                .filter(|ch| !ch.is_whitespace())
                .eq(fallback_text.chars().filter(|ch| !ch.is_whitespace()));
        let show_words = has_usable_words && words_match_text;
        let line_text = fallback_text.trim();
        if !show_words && line_text.is_empty() {
            continue;
        }
        let line_end = if (*start..=limit).contains(end) {
            *end
        } else {
            *start
        };
        let line_end = if show_words {
            line_end.max(word_end)
        } else {
            line_end
        };
        // Backing vocals are kept only when their own timing holds together
        // and they start within the line.
        let background = extra
            .map(|extra| extra.background.as_slice())
            .filter(|spans| {
                let mut previous = *start;
                !spans.is_empty()
                    && spans.iter().all(|(begin, stop, text, _)| {
                        let valid = text.trim().is_empty()
                            || (*begin >= previous && *stop > *begin && *stop <= limit);
                        if !text.trim().is_empty() {
                            previous = *begin;
                        }
                        valid
                    })
            })
            .unwrap_or_default();
        let line_end = background
            .iter()
            .map(|(_, stop, _, _)| *stop)
            .fold(line_end, u64::max);
        ttml.push_str(&format!(r#"<p begin="{start}ms""#));
        if line_end > *start {
            ttml.push_str(&format!(r#" end="{line_end}ms""#));
        }
        if let Some(agent) = extra.and_then(|extra| extra.agent.as_deref()) {
            ttml.push_str(&format!(r#" ttm:agent="{}""#, escape_xml_text(agent)));
        }
        ttml.push('>');
        if show_words {
            for (word_start, word_end, word, trailing_space) in words {
                let trimmed = word.trim();
                if word.starts_with(char::is_whitespace) && !ttml.ends_with(' ') {
                    ttml.push(' ');
                }
                if !trimmed.is_empty() {
                    let begin = word_start - start;
                    let end = word_end - start;
                    ttml.push_str(&format!(
                        r#"<span begin="{begin}ms" end="{end}ms">{}</span>"#,
                        escape_xml_text(trimmed)
                    ));
                }
                if (*trailing_space || word.ends_with(char::is_whitespace)) && !ttml.ends_with(' ')
                {
                    ttml.push(' ');
                }
                if ttml.len() > MAX_LYRICS {
                    return None;
                }
            }
        } else {
            ttml.push_str(&escape_xml_text(line_text));
        }
        if !background.is_empty() {
            if !ttml.ends_with(' ') {
                ttml.push(' ');
            }
            ttml.push_str(r#"<span ttm:role="x-bg">"#);
            for (word_start, word_end, word, trailing_space) in background {
                let trimmed = word.trim();
                if word.starts_with(char::is_whitespace) && !ttml.ends_with(' ') {
                    ttml.push(' ');
                }
                if !trimmed.is_empty() {
                    ttml.push_str(&format!(
                        r#"<span begin="{}ms" end="{}ms">{}</span>"#,
                        word_start - start,
                        word_end - start,
                        escape_xml_text(trimmed)
                    ));
                }
                if (*trailing_space || word.ends_with(char::is_whitespace)) && !ttml.ends_with(' ')
                {
                    ttml.push(' ');
                }
            }
            ttml.push_str("</span>");
        }
        ttml.push_str("</p>");
        if ttml.len() > MAX_LYRICS {
            return None;
        }
        starts.insert(*start);
    }
    ttml.push_str("</div></body></tt>");
    (starts.len() >= 3 && ttml.len() <= MAX_LYRICS).then_some(ttml)
}

fn ttml_has_word_times(ttml: &str) -> bool {
    ttml.split("<span")
        .skip(1)
        .filter_map(|span| span.split_once('>'))
        .any(|(tag, _)| tag.contains("begin=") && (tag.contains("end=") || tag.contains("dur=")))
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
        if self.instrumental {
            return None;
        }
        let duration_ms = self.duration * 1000.0;
        if !same_recording(
            signature,
            &self.track_name,
            &self.artist_name,
            Some(duration_ms),
        ) {
            let work = plain_work_title(signature)?;
            // A TV edit or live video may use the same lyrics as the studio
            // release, but the timings of that release cannot be transferred.
            if version_mismatch("", &self.track_name)
                || cover_info(&self.track_name, &self.artist_name).is_some()
                || !title_matches_with_variants(&work, &self.track_name)
                || !artist_matches(&signature.credited_artist(), &self.artist_name)
                || !(1000.0..=MAX_TRACK_MS as f64).contains(&duration_ms)
            {
                return None;
            }
            return search::text_without_times(&Found {
                synced: self.synced_lyrics,
                plain: self.plain_lyrics,
                ..Found::default()
            })
            .map(|plain| Found {
                evidence: Evidence::OriginalWork,
                plain: Some(plain),
                ..Found::default()
            });
        }
        let found = Found {
            synced: self.synced_lyrics.filter(|text| {
                valid_lyrics(text) && inspect_lrc(text, signature.duration_ms).is_some()
            }),
            plain: self.plain_lyrics.filter(|text| valid_lyrics(text)),
            word_synced: false,
            ..Found::default()
        };
        (found.synced.is_some() || found.plain.is_some()).then_some(found)
    }
}

async fn lrclib(transport: &Transport, signature: &Signature<'_>) -> Result<Found, YoutubeError> {
    let mut best = Found::default();
    let artist = signature.credited_artist();
    let variants = signature.title_variants();
    let recording_title = if matching::requires_verified_timeline(signature) {
        variants
            .last()
            .map_or(signature.title.trim(), String::as_str)
    } else {
        signature.title.trim()
    };
    if signature.duration_ms > 0 {
        let duration = ((signature.duration_ms + 500) / 1000).to_string();
        let mut exact = vec![
            ("track_name", recording_title),
            ("artist_name", artist.as_ref()),
            ("duration", duration.as_str()),
        ];
        if !signature.album.trim().is_empty() {
            exact.push(("album_name", signature.album.trim()));
        }
        let response = request_lyrics(
            transport,
            Provider::Lrclib,
            transport
                .client
                .get(LRCLIB_GET)
                .header(USER_AGENT, AGENT)
                .query(&exact),
        )
        .await?;
        match response.status().as_u16() {
            200 => {
                let body = response.read().await?;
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
                return Ok(best);
            }
            code => return Err(YoutubeError::HttpStatus(code)),
        }
    }

    let first_artist = first_artist_name(&artist);
    for title_query in variants.iter().rev() {
        let response = match request_lyrics(
            transport,
            Provider::Lrclib,
            transport
                .client
                .get(LRCLIB_SEARCH)
                .header(USER_AGENT, AGENT)
                .query(&[
                    ("track_name", title_query.as_str()),
                    ("artist_name", first_artist),
                ]),
        )
        .await
        {
            Ok(response) => response,
            Err(_) if best.plain.is_some() => break,
            Err(error) => return Err(error),
        };
        match response.status().as_u16() {
            200 => {
                let body = response.read().await?;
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
                    if best.plain.is_none()
                        || (best.evidence == Evidence::OriginalWork
                            && found.evidence != Evidence::OriginalWork)
                    {
                        best = found;
                    }
                }
            }
            404 => {}
            429 | 503 => {
                return Ok(best);
            }
            _ if best.plain.is_some() => break,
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
            let Some(raw_start) =
                xml_tag(word_xml, "starttime").and_then(|s| s.trim().parse::<u64>().ok())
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

async fn petitlyrics_post(
    transport: &Transport,
    body: String,
) -> Result<Option<String>, YoutubeError> {
    let response = request_lyrics(
        transport,
        Provider::PetitLyrics,
        transport
            .client
            .post(PETITLYRICS_URL)
            .header(USER_AGENT, AGENT)
            .header(CONTENT_TYPE, "application/x-www-form-urlencoded")
            .body(body),
    )
    .await?;
    match response.status().as_u16() {
        200 => {
            let raw = response.read().await?;
            Ok(String::from_utf8(raw).ok())
        }
        429 | 503 => Ok(None),
        _ => Ok(None),
    }
}

fn parse_petit_song_payload(song_xml: &str, strict: bool, duration_ms: u32) -> Option<Found> {
    let ltype = xml_tag(song_xml, "lyricsType").unwrap_or_default().trim();
    let encoded = xml_tag(song_xml, "lyricsData")?;
    let bytes = decode_base64(encoded.trim())?;
    let payload = String::from_utf8(bytes).ok()?;
    let payload = payload.trim_start_matches('\u{FEFF}');
    if (ltype == "3" || payload.contains("<wsy"))
        && let Some(ttml) = wsy_to_ttml(payload, u64::from(duration_ms))
    {
        return Some(Found {
            evidence: if strict {
                Evidence::Recording
            } else {
                Evidence::QueryOnly
            },
            word_synced: ttml_has_word_times(&ttml),
            synced: Some(ttml),
            ..Found::default()
        });
    }
    if ltype == "2"
        && strict
        && valid_lyrics(payload)
        && inspect_lrc(payload, duration_ms).is_some()
    {
        return Some(Found {
            synced: Some(payload.to_owned()),
            plain: None,
            word_synced: false,
            ..Found::default()
        });
    }
    if ltype == "1" && strict && valid_lyrics(payload) {
        return Some(Found {
            synced: None,
            plain: Some(payload.to_owned()),
            word_synced: false,
            ..Found::default()
        });
    }
    None
}

async fn petitlyrics(
    transport: &Transport,
    signature: &Signature<'_>,
) -> Result<Found, YoutubeError> {
    let artist = signature.credited_artist();
    let first_artist = first_artist_name(&artist);
    let variants = signature.title_variants();
    let mut queries: Vec<String> = Vec::new();
    for title_query in variants.iter().rev().take(2) {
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
                if let Some(detail_xml) = petitlyrics_post(transport, detail_body).await?
                    && let Some(detail_song) = xml_tags(&detail_xml, "song").into_iter().next()
                    && let Some(found) =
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
        ..Found::default()
    })
}

// ============================================================================
// 3. LyricsPlus (KPoe mirrors - syllable/word-synced JSON -> TTML)
// ============================================================================

#[derive(Deserialize)]
struct KpoeResponse {
    #[serde(default)]
    r#type: String,
    lyrics: Vec<KpoeLine>,
    #[serde(default)]
    metadata: Option<KpoeMetadata>,
}

#[derive(Deserialize, Default)]
struct KpoeMetadata {
    #[serde(default)]
    agents: Option<std::collections::BTreeMap<String, KpoeAgent>>,
}

#[derive(Deserialize)]
struct KpoeAgent {
    #[serde(default)]
    r#type: Option<String>,
}

#[derive(Deserialize)]
struct KpoeLine {
    time: Option<i64>,
    duration: Option<u64>,
    text: Option<String>,
    syllabus: Option<Vec<KpoeSyllable>>,
    #[serde(default)]
    element: Option<KpoeElement>,
}

#[derive(Deserialize)]
struct KpoeElement {
    #[serde(default)]
    singer: Option<String>,
}

/// A duet singer's id as the source names it ("v1", "v2", "v1000"): short
/// and plain, so it can go into an attribute unchanged.
fn kpoe_agent_id(singer: Option<&str>) -> Option<String> {
    let singer = singer?.trim();
    (!singer.is_empty() && singer.len() <= 16 && singer.bytes().all(|b| b.is_ascii_alphanumeric()))
        .then(|| singer.to_owned())
}

#[derive(Deserialize)]
struct KpoeSyllable {
    time: Option<i64>,
    duration: Option<u64>,
    text: Option<String>,
    #[serde(default, rename = "isBackground")]
    is_background: Option<bool>,
}

fn parse_kpoe_json(body: &[u8], max_duration_ms: u64) -> Option<Found> {
    let resp: KpoeResponse = serde_json::from_slice(body).ok()?;
    let is_word_type = resp.r#type.eq_ignore_ascii_case("word");
    let is_line_type = resp.r#type.eq_ignore_ascii_case("line");
    let declared: std::collections::BTreeMap<String, bool> = resp
        .metadata
        .and_then(|metadata| metadata.agents)
        .unwrap_or_default()
        .into_iter()
        .filter_map(|(id, agent)| {
            let id = kpoe_agent_id(Some(&id))?;
            let group = agent
                .r#type
                .as_deref()
                .is_some_and(|kind| kind.eq_ignore_ascii_case("group"));
            Some((id, group))
        })
        .collect();
    let mut agents: Vec<(String, bool)> = Vec::new();
    let mut lines = Vec::new();
    let mut extras = Vec::new();
    let mut plain = Vec::new();
    for line in resp.lyrics {
        let text = line.text.unwrap_or_default();
        if is_credit_line(&text) {
            continue;
        }
        if !text.trim().is_empty() {
            plain.push(text.trim().to_owned());
        }
        let Some(start) = line.time.and_then(|time| u64::try_from(time).ok()) else {
            continue;
        };
        if !is_word_type && !is_line_type {
            continue;
        }
        let end = start.saturating_add(line.duration.unwrap_or_default());
        let agent = kpoe_agent_id(line.element.and_then(|element| element.singer).as_deref());
        if let Some(id) = &agent {
            if !agents.iter().any(|(known, _)| known == id) {
                agents.push((id.clone(), declared.get(id).copied().unwrap_or(false)));
            }
        }
        // The KPoe line and syllable offsets are absolute track milliseconds.
        // An incomplete or missing duration downgrades that line to line timing.
        // Backing vocals overlap the lead vocal, so they are timed apart from it.
        let mut background = Vec::new();
        let words: Option<Vec<_>> = line
            .syllabus
            .unwrap_or_default()
            .into_iter()
            .filter_map(|syllable| {
                let text = syllable.text?;
                if text.trim().is_empty() {
                    return None;
                }
                let timed = (|| {
                    let time = u64::try_from(syllable.time?).ok()?;
                    let end = time.checked_add(syllable.duration?)?;
                    let trailing_space = text.ends_with(char::is_whitespace);
                    Some((time, end, text, trailing_space))
                })();
                if syllable.is_background == Some(true) {
                    if let Some(span) = timed {
                        background.push(span);
                    }
                    return None;
                }
                Some(timed)
            })
            .collect();
        let words = if is_word_type {
            words.unwrap_or_default()
        } else {
            Vec::new()
        };
        // The line text repeats the backing vocal, so the lead vocal's text
        // comes from its own syllables, or the backing vocal leads when
        // nothing else is sung.
        let (text, words, background) = if background.is_empty() || !is_word_type {
            (text, words, Vec::new())
        } else if words.is_empty() {
            let lead: String = background
                .iter()
                .map(|(_, _, word, _)| word.as_str())
                .collect();
            (lead, background, Vec::new())
        } else {
            let lead: String = words.iter().map(|(_, _, word, _)| word.as_str()).collect();
            (lead, words, background)
        };
        lines.push((start, end, text, words));
        extras.push(LineExtras { background, agent });
    }
    let plain = plain.join("\n");
    let plain = valid_lyrics(&plain).then_some(plain);
    // A single singer needs no declaration.
    if agents.iter().filter(|(_, group)| !group).count() < 2 {
        agents.clear();
        extras.iter_mut().for_each(|extra| extra.agent = None);
    }
    let synced = build_ttml_with_extras(&lines, &extras, &agents, max_duration_ms);
    let word_synced = synced.as_deref().is_some_and(ttml_has_word_times);
    (synced.is_some() || plain.is_some()).then_some(Found {
        synced,
        plain,
        word_synced,
        ..Found::default()
    })
}

async fn fetch_lyricsplus_mirror(
    transport: &Transport,
    host: &'static str,
    title: &str,
    artist: &str,
    album: &str,
    duration_ms: u32,
) -> Option<Found> {
    let mut params = vec![("title", title.to_owned()), ("artist", artist.to_owned())];
    if duration_ms > 0 {
        params.push((
            "duration",
            format!("{}.{:03}", duration_ms / 1000, duration_ms % 1000),
        ));
    }
    if !album.is_empty() {
        params.push(("album", album.to_owned()));
    }
    let url = format!("{host}/v2/lyrics/get");
    let response = request_lyrics(
        transport,
        Provider::LyricsPlus,
        transport
            .client
            .get(url)
            .header(USER_AGENT, AGENT)
            .header(ACCEPT, "application/json")
            .query(&params),
    )
    .await
    .ok()?;
    if response.status().as_u16() != 200 {
        return None;
    }
    let mut found = parse_kpoe_json(&response.read().await.ok()?, u64::from(duration_ms))?;
    found.checked = found
        .synced
        .as_deref()
        .and_then(|synced| ttml::examine(synced, duration_ms))
        .is_some_and(|timeline| fits(timeline.end, duration_ms));
    Some(found)
}

async fn lyricsplus(
    transport: &Transport,
    signature: &Signature<'_>,
) -> Result<Found, YoutubeError> {
    let clean_title = signature.title_variants().pop().unwrap_or_default();
    let credit = signature.credited_artist();
    let artist = first_artist_name(&credit);
    let album = signature.album.trim();
    let preferred = *transport.lyric_requests.lyricsplus_mirror.lock().await;
    let [primary, secondary] = if preferred == Some(LYRICSPLUS_MIRRORS[1]) {
        [LYRICSPLUS_MIRRORS[1], LYRICSPLUS_MIRRORS[0]]
    } else {
        LYRICSPLUS_MIRRORS
    };
    let mirror_delay = if preferred.is_some() { 500 } else { 250 };
    let fetch = |host| {
        fetch_lyricsplus_mirror(
            transport,
            host,
            &clean_title,
            artist,
            album,
            signature.duration_ms,
        )
    };
    let mut first = std::pin::pin!(fetch(primary));
    let (winner, result) =
        match tokio::time::timeout(Duration::from_millis(mirror_delay), &mut first).await {
            Ok(Some(found)) if found.synced.is_some() => (primary, Some(found)),
            Ok(first_result) => (secondary, fetch(secondary).await.or(first_result)),
            Err(_) => {
                let mut second = std::pin::pin!(fetch(secondary));
                tokio::select! {
                    first_result = &mut first => {
                        if first_result.as_ref().is_some_and(|found| found.synced.is_some()) {
                            (primary, first_result)
                        } else {
                            (secondary, second.await.or(first_result))
                        }
                    }
                    second_result = &mut second => {
                        if second_result.as_ref().is_some_and(|found| found.synced.is_some()) {
                            (secondary, second_result)
                        } else {
                            (primary, first.await.or(second_result))
                        }
                    }
                }
            }
        };
    if let Some(found) = result {
        if found.synced.is_some() {
            *transport.lyric_requests.lyricsplus_mirror.lock().await = Some(winner);
        }
        return Ok(found);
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
            ) && !word_text.is_empty()
            {
                plain_text.push_str(word_text);
                let trail = word_text.ends_with(char::is_whitespace);
                words.push((ws, ws.saturating_add(wd), word_text.to_owned(), trail));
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

async fn netease(transport: &Transport, signature: &Signature<'_>) -> Result<Found, YoutubeError> {
    let clean_title = signature
        .title_variants()
        .pop()
        .unwrap_or_else(|| signature.title.trim().to_owned());
    let artist = signature.credited_artist();
    let first_artist = first_artist_name(&artist);
    let keyword = format!("{clean_title} {first_artist}");
    let body = format!("s={}&type=1&offset=0&limit=10", url_encode(keyword.trim()));
    let response = request_lyrics(
        transport,
        Provider::NetEase,
        transport
            .client
            .post(NETEASE_SEARCH)
            .header(USER_AGENT, BROWSER_AGENT)
            .header(REFERER, "https://music.163.com/")
            .header(COOKIE, "NMTID=; appver=2.7.1.198277; os=pc")
            .header(CONTENT_TYPE, "application/x-www-form-urlencoded")
            .body(body),
    )
    .await?;
    match response.status().as_u16() {
        200 => {}
        429 | 503 => {
            return Ok(Found::default());
        }
        code => return Err(YoutubeError::HttpStatus(code)),
    }
    let bytes = response.read().await?;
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
        let lyric_resp = request_lyrics(
            transport,
            Provider::NetEase,
            transport
                .client
                .get(NETEASE_LYRIC)
                .header(USER_AGENT, BROWSER_AGENT)
                .header(REFERER, "https://music.163.com/")
                .header(COOKIE, "NMTID=")
                .query(&[
                    ("id", id.to_string()),
                    ("lv", "1".to_owned()),
                    ("kv", "1".to_owned()),
                    ("tv", "-1".to_owned()),
                    ("yv", "1".to_owned()),
                ]),
        )
        .await?;
        if lyric_resp.status().as_u16() != 200 {
            continue;
        }
        let lbytes = lyric_resp.read().await?;
        let Ok(ljson) = serde_json::from_slice::<Value>(&lbytes) else {
            continue;
        };
        if let Some(yrc) = ljson.pointer("/yrc/lyric").and_then(Value::as_str)
            && let Some(ttml) = parse_yrc_to_ttml(yrc, u64::from(signature.duration_ms))
        {
            return Ok(Found {
                word_synced: ttml_has_word_times(&ttml),
                synced: Some(ttml),
                plain: None,
                ..Found::default()
            });
        }
        if let Some(lrc) = ljson.pointer("/lrc/lyric").and_then(Value::as_str) {
            let cleaned = strip_paired_chinese_translations(&clean_lrc_credits(
                lrc.trim_start_matches('\u{FEFF}'),
                Some((signature.title, signature.artist)),
            ));
            if valid_lyrics(&cleaned) && inspect_lrc(&cleaned, signature.duration_ms).is_some() {
                return Ok(Found {
                    synced: Some(cleaned),
                    plain: None,
                    word_synced: false,
                    ..Found::default()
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
    let clean_title = signature
        .title_variants()
        .pop()
        .unwrap_or_else(|| signature.title.trim().to_owned());
    let artist = signature.credited_artist();
    let first_artist = first_artist_name(&artist);
    let key = format!("{clean_title} {first_artist}");
    let mut items: Vec<Value> = Vec::new();
    for query_key in [key.trim(), clean_title.trim()] {
        if query_key.is_empty() {
            continue;
        }
        let response = request_lyrics(
            transport,
            Provider::QqMusic,
            transport
                .client
                .get(QQ_SMARTBOX)
                .header(USER_AGENT, BROWSER_AGENT)
                .header(REFERER, "https://y.qq.com/")
                .query(&[
                    ("format", "json"),
                    ("inCharset", "utf-8"),
                    ("outCharset", "utf-8"),
                    ("key", query_key),
                ]),
        )
        .await?;
        match response.status().as_u16() {
            200 => {}
            429 | 503 => {
                return Ok(Found::default());
            }
            code => return Err(YoutubeError::HttpStatus(code)),
        }
        let bytes = response.read().await?;
        let payload: Value = serde_json::from_slice(&bytes).map_err(|_| YoutubeError::Response)?;
        if let Some(found) = payload
            .pointer("/data/song/itemlist")
            .and_then(Value::as_array)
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
        if mid.is_empty() || mid.len() > 64 || !mid.bytes().all(|b| b.is_ascii_alphanumeric()) {
            continue;
        }
        let c_title = item.get("name").and_then(Value::as_str).unwrap_or_default();
        let c_artist = item
            .get("singer")
            .and_then(Value::as_str)
            .unwrap_or_default();
        if !title_matches_with_variants(signature.title, c_title)
            || !recording_artist_matches(signature, c_artist)
        {
            continue;
        }
        let lyric_resp = request_lyrics(
            transport,
            Provider::QqMusic,
            transport
                .client
                .get(QQ_LYRIC)
                .header(USER_AGENT, BROWSER_AGENT)
                .header(REFERER, "https://y.qq.com/")
                .query(&[("songmid", mid), ("format", "json"), ("nobase64", "1")]),
        )
        .await?;
        if lyric_resp.status().as_u16() != 200 {
            continue;
        }
        let lbytes = lyric_resp.read().await?;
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
        if valid_lyrics(&cleaned) && inspect_lrc(&cleaned, signature.duration_ms).is_some() {
            return Ok(Found {
                synced: Some(cleaned),
                plain: None,
                word_synced: false,
                ..Found::default()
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
            ) && !word_text.is_empty()
            {
                let ws = line_start.saturating_add(offset);
                plain_text.push_str(word_text);
                let trail = word_text.ends_with(char::is_whitespace);
                words.push((ws, ws.saturating_add(wd), word_text.to_owned(), trail));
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
    let artist = signature.credited_artist();
    let first_artist = first_artist_name(&artist);
    let clean_title = signature
        .title_variants()
        .pop()
        .unwrap_or_else(|| signature.title.trim().to_owned());
    let keyword = format!("{first_artist} - {clean_title}");
    let duration = signature.duration_ms.to_string();
    let response = request_lyrics(
        transport,
        Provider::Kugou,
        transport
            .client
            .get(KUGOU_SEARCH)
            .header(USER_AGENT, AGENT)
            .query(&[
                ("ver", "1"),
                ("man", "yes"),
                ("client", "mobi"),
                ("keyword", keyword.as_str()),
                ("duration", duration.as_str()),
                ("hash", ""),
            ]),
    )
    .await?;
    match response.status().as_u16() {
        200 => {}
        429 | 503 => {
            return Ok(Found::default());
        }
        code => return Err(YoutubeError::HttpStatus(code)),
    }
    let body = response.read().await?;
    let search: KugouSearch = serde_json::from_slice(&body).map_err(|_| YoutubeError::Response)?;
    for candidate in search.candidates.into_iter().take(3) {
        if !same_recording(
            signature,
            &candidate.song,
            &candidate.singer,
            candidate.duration,
        ) {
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
        if let Ok(krc_resp) = request_lyrics(
            transport,
            Provider::Kugou,
            transport
                .client
                .get(KUGOU_DOWNLOAD)
                .header(USER_AGENT, AGENT)
                .header(REFERER, "https://www.kugou.com/")
                .query(&[
                    ("ver", "1"),
                    ("client", "pc"),
                    ("id", id.as_str()),
                    ("accesskey", candidate.accesskey.as_str()),
                    ("fmt", "krc"),
                    ("charset", "utf8"),
                ]),
        )
        .await
            && krc_resp.status().as_u16() == 200
            && let Ok(krc_body) = krc_resp.read().await
            && let Ok(download) = serde_json::from_slice::<KugouDownload>(&krc_body)
            && let Some(raw_bytes) = decode_base64(&download.content)
            && let Some(decrypted) = decrypt_krc_bytes(&raw_bytes)
            && let Some(ttml) = parse_krc_to_ttml(
                decrypted.trim_start_matches('\u{FEFF}'),
                u64::from(signature.duration_ms),
            )
        {
            return Ok(Found {
                word_synced: ttml_has_word_times(&ttml),
                synced: Some(ttml),
                plain: None,
                ..Found::default()
            });
        }
        // Fallback to LRC line-synced
        let response = request_lyrics(
            transport,
            Provider::Kugou,
            transport
                .client
                .get(KUGOU_DOWNLOAD)
                .header(USER_AGENT, AGENT)
                .header(REFERER, "https://www.kugou.com/")
                .query(&[
                    ("ver", "1"),
                    ("client", "pc"),
                    ("id", id.as_str()),
                    ("accesskey", candidate.accesskey.as_str()),
                    ("fmt", "lrc"),
                    ("charset", "utf8"),
                ]),
        )
        .await?;
        if response.status().as_u16() != 200 {
            continue;
        }
        let body = response.read().await?;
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
        if valid_lyrics(&text) && inspect_lrc(&text, signature.duration_ms).is_some() {
            return Ok(Found {
                synced: Some(text),
                plain: None,
                word_synced: false,
                ..Found::default()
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
    if trimmed.starts_with('<') {
        return valid_lyrics(trimmed).then(|| trimmed.to_owned());
    }
    let val: Value = serde_json::from_str(trimmed).ok()?;
    for key in ["content", "ttml", "ttmlContent", "lyrics"] {
        if let Some(s) = val.get(key).and_then(Value::as_str) {
            let s = s.trim();
            if s.starts_with('<') && valid_lyrics(s) {
                return Some(s.to_owned());
            }
        }
    }
    None
}

async fn paxsenix(transport: &Transport, signature: &Signature<'_>) -> Result<Found, YoutubeError> {
    let clean_title = signature
        .title_variants()
        .pop()
        .unwrap_or_else(|| signature.title.trim().to_owned());
    let artist = signature.credited_artist();
    let first_artist = first_artist_name(&artist);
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
    let search_resp = request_lyrics(
        transport,
        Provider::PaxSenix,
        transport
            .client
            .get(ITUNES_SEARCH)
            .header(USER_AGENT, BROWSER_AGENT)
            .query(&[
                ("term", term.trim()),
                ("country", country),
                ("entity", "song"),
                ("limit", "10"),
            ]),
    )
    .await?;
    if search_resp.status().as_u16() != 200 {
        return Ok(Found::default());
    }
    let bytes = search_resp.read().await?;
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
        let resp = request_lyrics(
            transport,
            Provider::PaxSenix,
            transport
                .client
                .get(PAXSENIX_APPLE)
                .header(USER_AGENT, BROWSER_AGENT)
                .query(&[("id", track_id.to_string()), ("ttml", "true".to_owned())]),
        )
        .await?;
        match resp.status().as_u16() {
            200 => {
                let raw = resp.read().await?;
                let Ok(text) = String::from_utf8(raw) else {
                    continue;
                };
                if let Some(ttml) = extract_ttml_from_json_or_xml(&text)
                    && let Some(word_synced) = ttml::inspect(&ttml, signature.duration_ms)
                {
                    return Ok(Found {
                        synced: Some(ttml),
                        plain: None,
                        word_synced,
                        ..Found::default()
                    });
                }
            }
            429 | 503 => {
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
}

fn is_allowed_ttml_host(url: &Url) -> bool {
    https_service_url(url)
        && matches!(
            url.host_str(),
            Some("lrc.red" | "lyrics-api.binimum.org" | "cdn.lrc.red")
        )
}

async fn binilyrics(
    transport: &Transport,
    signature: &Signature<'_>,
) -> Result<Found, YoutubeError> {
    let clean_title = signature
        .title_variants()
        .pop()
        .unwrap_or_else(|| signature.title.trim().to_owned());
    let artist = signature.credited_artist();
    let first_artist = first_artist_name(&artist);
    let mut query: Vec<(&str, String)> =
        vec![("title", clean_title), ("artist", first_artist.to_owned())];
    if !signature.album.trim().is_empty() {
        query.push(("album", signature.album.trim().to_owned()));
    }
    if signature.duration_ms > 0 {
        query.push((
            "duration",
            ((signature.duration_ms + 500) / 1000).to_string(),
        ));
    }
    let mut resp = request_lyrics(
        transport,
        Provider::BiniLyrics,
        transport
            .client
            .get(BINILYRICS_URL)
            .header(USER_AGENT, AGENT)
            .query(&query),
    )
    .await?;
    if matches!(resp.status().as_u16(), 301 | 302 | 307 | 308)
        && let Some(loc) = resp.headers().get(LOCATION).and_then(|v| v.to_str().ok())
        && let Ok(next_url) = Url::parse(loc)
        && is_allowed_ttml_host(&next_url)
    {
        drop(resp);
        resp = request_lyrics(
            transport,
            Provider::BiniLyrics,
            transport.client.get(next_url).header(USER_AGENT, AGENT),
        )
        .await?;
    }
    match resp.status().as_u16() {
        200 => {}
        404 => return Ok(Found::default()),
        429 | 503 => {
            return Ok(Found::default());
        }
        code => return Err(YoutubeError::HttpStatus(code)),
    }
    let body = resp.read().await?;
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
        let doc_resp = request_lyrics(
            transport,
            Provider::BiniLyrics,
            transport.client.get(url).header(USER_AGENT, AGENT),
        )
        .await?;
        if doc_resp.status().as_u16() != 200 {
            continue;
        }
        let doc_bytes = doc_resp.read().await?;
        let Ok(ttml) = String::from_utf8(doc_bytes) else {
            continue;
        };
        if let Some(word_synced) = ttml::inspect(&ttml, signature.duration_ms) {
            return Ok(Found {
                synced: Some(ttml),
                plain: None,
                word_synced,
                ..Found::default()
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
    let clean_title = signature
        .title_variants()
        .pop()
        .unwrap_or_else(|| signature.title.trim().to_owned());
    let artist = signature.credited_artist();
    let first_artist = first_artist_name(&artist);
    let q = format!("{clean_title} {first_artist}");
    let resp = request_lyrics(
        transport,
        Provider::LrcRed,
        transport
            .client
            .get(LRCRED_SEARCH)
            .header(USER_AGENT, AGENT)
            .query(&[("q", q.trim())]),
    )
    .await?;
    match resp.status().as_u16() {
        200 => {}
        404 => return Ok(Found::default()),
        429 | 503 => {
            return Ok(Found::default());
        }
        code => return Err(YoutubeError::HttpStatus(code)),
    }
    let body = resp.read().await?;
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
        let doc_resp = request_lyrics(
            transport,
            Provider::LrcRed,
            transport.client.get(&doc_url).header(USER_AGENT, AGENT),
        )
        .await?;
        if doc_resp.status().as_u16() != 200 {
            continue;
        }
        let doc_bytes = doc_resp.read().await?;
        let Ok(ttml) = String::from_utf8(doc_bytes) else {
            continue;
        };
        if let Some(word_synced) = ttml::inspect(&ttml, signature.duration_ms) {
            return Ok(Found {
                synced: Some(ttml),
                plain: None,
                word_synced,
                ..Found::default()
            });
        }
    }
    Ok(Found::default())
}

// ============================================================================
// 10. BetterLyrics (lyrics-api.boidu.dev/getLyrics - cached Apple TTML)
// ============================================================================

async fn betterlyrics(
    transport: &Transport,
    signature: &Signature<'_>,
) -> Result<Found, YoutubeError> {
    let clean_title = signature
        .title_variants()
        .pop()
        .unwrap_or_else(|| signature.title.trim().to_owned());
    let artist = signature.credited_artist();
    let first_artist = first_artist_name(&artist);
    let mut query: Vec<(&str, String)> = vec![("s", clean_title), ("a", first_artist.to_owned())];
    if signature.duration_ms > 0 {
        query.push(("d", ((signature.duration_ms + 500) / 1000).to_string()));
    }
    if !signature.album.trim().is_empty() {
        query.push(("al", signature.album.trim().to_owned()));
    }
    let resp = request_lyrics(
        transport,
        Provider::BetterLyrics,
        transport
            .client
            .get(BETTERLYRICS_URL)
            .header(USER_AGENT, AGENT)
            .query(&query),
    )
    .await?;
    match resp.status().as_u16() {
        200 => {
            let body = resp.read().await?;
            let Ok(text) = String::from_utf8(body) else {
                return Ok(Found::default());
            };
            if let Some(ttml) = extract_ttml_from_json_or_xml(&text)
                && let Some(word_synced) = ttml::inspect(&ttml, signature.duration_ms)
            {
                return Ok(Found {
                    synced: Some(ttml),
                    plain: None,
                    word_synced,
                    ..Found::default()
                });
            }
            Ok(Found::default())
        }
        // Uncached tracks return 401 ("API key required") or 404: treat as normal cache miss.
        401 | 404 => Ok(Found::default()),
        429 | 503 => Ok(Found::default()),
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
    let clean_title = signature
        .title_variants()
        .pop()
        .unwrap_or_else(|| signature.title.trim().to_owned());
    let artist = signature.credited_artist();
    let first_artist = first_artist_name(&artist);
    let mut query: Vec<(&str, String)> =
        vec![("song", clean_title), ("artist", first_artist.to_owned())];
    if !signature.album.trim().is_empty() {
        query.push(("album", signature.album.trim().to_owned()));
    }
    if signature.duration_ms > 0 {
        query.push((
            "duration",
            ((signature.duration_ms + 500) / 1000).to_string(),
        ));
    }
    let resp = request_lyrics(
        transport,
        Provider::Unison,
        transport
            .client
            .get(UNISON_URL)
            .header(USER_AGENT, AGENT)
            .query(&query),
    )
    .await?;
    match resp.status().as_u16() {
        200 => {}
        404 => return Ok(Found::default()),
        429 | 503 => {
            return Ok(Found::default());
        }
        code => return Err(YoutubeError::HttpStatus(code)),
    }
    let body = resp.read().await?;
    let parsed: UnisonResponse =
        serde_json::from_slice(&body).map_err(|_| YoutubeError::Response)?;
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
        && !recording_artist_matches(signature, artist)
    {
        return Ok(Found::default());
    }
    let Some(text) = entry.lyrics.filter(|t| valid_lyrics(t)) else {
        return Ok(Found::default());
    };
    if !text.trim_start().starts_with('<')
        && entry
            .sync_type
            .as_deref()
            .is_some_and(|s| s.eq_ignore_ascii_case("plain"))
    {
        return Ok(Found {
            synced: None,
            plain: Some(text),
            word_synced: false,
            ..Found::default()
        });
    }
    let is_ttml = entry
        .format
        .as_deref()
        .is_some_and(|f| f.eq_ignore_ascii_case("ttml"))
        || text.trim_start().starts_with('<');
    let quality = if is_ttml {
        ttml::inspect(&text, signature.duration_ms)
    } else {
        inspect_lrc(&text, signature.duration_ms)
    };
    if let Some(word_synced) = quality {
        return Ok(Found {
            synced: Some(text),
            plain: None,
            word_synced,
            ..Found::default()
        });
    }
    if !is_ttml
        && !text.lines().any(|line| {
            line.trim_start()
                .strip_prefix('[')
                .and_then(|line| line.split_once(']'))
                .is_some_and(|(tag, _)| parse_lrc_tag_ms(tag).is_some())
        })
    {
        return Ok(Found {
            plain: Some(text),
            ..Found::default()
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
        if bytes[i] == b'['
            && let Some(rel_end) = bytes[i..].iter().take(24).position(|byte| *byte == b']')
        {
            let end = i + rel_end;
            let tag = &text[i + 1..end];
            if let Some(ms) = parse_lrc_tag_ms(tag) {
                stamps.push((i, end + 1, ms, text[i..=end].to_owned()));
                i = end + 1;
                continue;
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
    valid_lyrics(&joined).then_some(joined)
}

async fn followlyrics(
    transport: &Transport,
    signature: &Signature<'_>,
) -> Result<Found, YoutubeError> {
    let clean_title = signature
        .title_variants()
        .pop()
        .unwrap_or_else(|| signature.title.trim().to_owned());
    let search_url = format!("{FOLLOWLYRICS_BASE}/search");
    let resp = request_lyrics(
        transport,
        Provider::FollowLyrics,
        transport
            .client
            .get(&search_url)
            .header(USER_AGENT, BROWSER_AGENT)
            .query(&[("name", clean_title.as_str()), ("type", "song")]),
    )
    .await?;
    match resp.status().as_u16() {
        200 => {}
        429 | 503 => {
            return Ok(Found::default());
        }
        _ => return Ok(Found::default()),
    }
    let body = resp.read().await?;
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
        if href.len() > 256
            || !href.starts_with("/lyrics/")
            || href
                .bytes()
                .any(|byte| byte.is_ascii_whitespace() || b"?#\\".contains(&byte))
        {
            continue;
        }
        let tds = xml_tags(row, "td");
        let (c_title, c_artist) = if tds.len() >= 2 {
            (strip_html_tags(tds[0]), strip_html_tags(tds[1]))
        } else {
            continue;
        };
        if title_matches_with_variants(signature.title, &c_title)
            && recording_artist_matches(signature, &c_artist)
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
        let Ok(page_resp) = request_lyrics(
            transport,
            Provider::FollowLyrics,
            transport
                .client
                .get(&page_url)
                .header(USER_AGENT, BROWSER_AGENT),
        )
        .await
        else {
            continue;
        };
        if page_resp.status().as_u16() != 200 {
            continue;
        }
        let Ok(page_bytes) = page_resp.read().await else {
            continue;
        };
        let Ok(page_html) = String::from_utf8(page_bytes) else {
            continue;
        };
        if let Some(lrc) = extract_followlyrics_lrc(&page_html, signature.title, signature.artist)
            && inspect_lrc(&lrc, signature.duration_ms).is_some()
        {
            return Ok(Found {
                synced: Some(lrc),
                plain: None,
                word_synced: false,
                ..Found::default()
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
    let _slot = transport.lyric_requests.slots[provider as usize]
        .lock()
        .await;
    let mut found = match provider {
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
        Provider::YoutubeCaptions => captions::lookup(session, signature).await,
        Provider::FollowLyrics => followlyrics(transport, signature).await,
        Provider::Amll => amll::lookup(transport, signature).await,
        Provider::VocaDb => vocadb::lookup(transport, signature).await,
    }?;
    if signature.duration_ms == 0 && found.evidence == Evidence::Recording {
        found.evidence = Evidence::QueryOnly;
    }
    Ok(found)
}

pub(super) async fn lookup(session: &Session, request: &Value) -> Result<Value, YoutubeError> {
    search::lookup(session, request).await
}

pub(super) async fn candidates(session: &Session, request: &Value) -> Result<Value, YoutubeError> {
    search::candidates(session, request).await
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
            LrclibRecord {
                track_name: "千本桜 (Live)".into(),
                ..record()
            },
            LrclibRecord {
                track_name: "千本桜 -Instrumental-".into(),
                ..record()
            },
            LrclibRecord {
                track_name: "夜に駆ける".into(),
                ..record()
            },
            LrclibRecord {
                artist_name: "和楽器バンド".into(),
                ..record()
            },
            LrclibRecord {
                duration: 249.0,
                ..record()
            },
            LrclibRecord {
                instrumental: true,
                ..record()
            },
        ] {
            assert!(wrong_version.matching(&signature).is_none());
        }
    }

    #[test]
    fn matches_common_service_metadata_variants() {
        let signature = signature();
        assert!(same_recording(
            &signature,
            "千本桜 (feat. 初音ミク)",
            "黒うさP",
            Some(244_500.0)
        ));
        assert!(same_recording(
            &signature,
            "千本桜",
            "初音ミク",
            Some(243_000.0)
        ));
        assert!(same_recording(
            &Signature {
                title: "ＫＩＮＧ",
                artist: "Kanaria",
                ..self::tests::signature()
            },
            "KING",
            "Kanaria feat. GUMI",
            Some(244_000.0)
        ));
        assert!(!same_recording(&signature, "千本桜", "黒うさP", None));
        assert_eq!(normalize("Lemon  (Official Video)"), "lemon");
        assert_eq!(normalize("【MV】"), "mv");
        assert_eq!(
            matching::artists("DECO*27 feat. 初音ミク"),
            vec!["deco27", "初音ミク"]
        );
    }

    #[test]
    fn extracts_anime_credit_and_refuses_to_transfer_full_length_timings() {
        let release = Signature {
            title: "TVアニメ『チー付与』ノンクレジットエンディング映像／Luov「ロールプレイングライフ」",
            artist: "SHOCHIKU anime Channel",
            duration_ms: 90_000,
            video_id: "1__lAvsdai8",
            ..signature()
        };
        assert_eq!(release.credited_artist(), "Luov");
        assert_eq!(
            release.title_variants().last().unwrap(),
            "ロールプレイングライフ"
        );
        for title in [
            "ロールプレイングライフ (TV Size)",
            "ロールプレイングライフ - TVサイズ",
            "ロールプレイングライフ テレビ版",
        ] {
            assert!(
                same_recording(&release, title, "Luov", Some(90_500.0)),
                "{title}"
            );
            assert!(!same_recording(&release, title, "Luov", Some(104_000.0)));
            assert!(!same_recording(
                &release,
                title,
                "SHOCHIKU anime Channel",
                Some(90_000.0)
            ));
        }
        // Even the same running time alone does not identify a TV edit.
        assert!(!same_recording(
            &release,
            "ロールプレイングライフ",
            "Luov",
            Some(90_000.0)
        ));
        let full = LrclibRecord {
            track_name: "ロールプレイングライフ".into(),
            artist_name: "Luov".into(),
            duration: 221.0,
            plain_lyrics: None,
            ..record()
        };
        let found = full.matching(&release).unwrap();
        assert_eq!(found.evidence, Evidence::OriginalWork);
        assert!(found.synced.is_none());
        assert_eq!(found.plain.as_deref(), Some("a\nb\nc"));
    }

    #[test]
    fn separates_publisher_performer_and_live_editions() {
        let mv = Signature {
            title: "Luov「ロールプレイングライフ」Music Video",
            artist: "Label official",
            ..signature()
        };
        assert_eq!(mv.credited_artist(), "Luov");
        assert!(same_recording(
            &mv,
            "ロールプレイングライフ",
            "Luov",
            Some(244_500.0)
        ));
        assert!(!same_recording(
            &mv,
            "ロールプレイングライフ",
            "Label official",
            Some(244_500.0)
        ));
        let official = Signature {
            title: "Luov - ロールプレイングライフ (Official MV)",
            artist: "Luov",
            ..signature()
        };
        assert_eq!(
            official.title_variants().last().unwrap(),
            "ロールプレイングライフ"
        );
        assert!(same_recording(
            &official,
            "ロールプレイングライフ",
            "Luov",
            Some(244_500.0)
        ));
        let cover = Signature {
            title: "「カノン」を歌ってみた / Hana（原曲: 柊マグネタイト）",
            artist: "Different uploader",
            ..signature()
        };
        assert_eq!(cover.credited_artist(), "Hana");
        assert!(same_recording(&cover, "カノン", "Hana", Some(244_500.0)));
        assert!(!same_recording(
            &cover,
            "カノン",
            "Different uploader",
            Some(244_500.0)
        ));
        let live = Signature {
            title: "カノン - Live Version",
            artist: "Hana",
            ..signature()
        };
        assert!(same_recording(
            &live,
            "カノン (Live)",
            "Hana",
            Some(244_000.0)
        ));
        assert!(!same_recording(&live, "カノン", "Hana", Some(244_000.0)));
        assert!(!same_recording(
            &live,
            "カノン (Live)",
            "Hana",
            Some(249_000.0)
        ));
        assert!(!same_recording(
            &live,
            "カノン (Live at Budokan)",
            "Hana",
            Some(244_000.0)
        ));
        assert!(!same_recording(
            &Signature {
                title: "カノン (Live at Osaka)",
                ..live
            },
            "カノン (Live at Budokan)",
            "Hana",
            Some(244_000.0)
        ));
    }

    #[test]
    fn requires_timed_lines_for_synchronized_lyrics() {
        assert!(is_synchronized(
            "[ar:x]\n[00:01.00]a\n[00:02.00]b\n[00:03.00]c"
        ));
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
    fn rejects_invalid_timestamp_syntax_and_honors_both_retry_after_formats() {
        assert_eq!(parse_lrc_tag_ms("01:02.034"), Some(62_034));
        assert_eq!(parse_lrc_tag_ms("00:60.3"), None);
        assert_eq!(parse_lrc_tag_ms("00:01.あ"), None);
        assert_eq!(parse_lrc_tag_ms("99999999999999:00"), None);
        assert_eq!(
            clean_lrc_credits("日本語]\n[00:01]歌詞", None),
            "日本語]\n[00:01]歌詞"
        );
        let now = httpdate::parse_http_date("Wed, 02 Dec 2026 00:00:00 GMT").unwrap();
        assert_eq!(retry_delay(Some("75"), now), Duration::from_secs(75));
        assert_eq!(
            retry_delay(Some("Wed, 02 Dec 2026 00:02:00 GMT"), now),
            Duration::from_secs(120)
        );
        assert_eq!(retry_delay(None, now), Duration::from_secs(60));
    }

    #[test]
    fn keeps_cover_credits_separate_and_requires_independent_cover_duration() {
        let cover =
            cover_info("【歌ってみた】カノン / Hana (原曲: 柊マグネタイト)", "Hana").unwrap();
        assert_eq!(cover.title, "カノン");
        assert_eq!(cover.original_artist.as_deref(), Some("柊マグネタイト"));
        assert!(cover_info("Cover Me in Sunshine", "P!nk").is_none());
        assert!(
            cover_info("カノン (English Cover)", "Hana")
                .unwrap()
                .altered_lyrics
        );
        let signature = Signature {
            title: "【歌ってみた】カノン / Hana (原曲: 柊マグネタイト)",
            artist: "Hana",
            ..signature()
        };
        assert!(same_recording(
            &signature,
            "カノン",
            "Hana",
            Some(244_000.0)
        ));
        assert!(!same_recording(
            &signature,
            "カノン",
            "柊マグネタイト",
            Some(244_000.0)
        ));
        assert!(!same_recording(&signature, "カノン", "Hana", None));
        assert!(!title_matches_with_variants("愛", "愛について"));
    }

    #[test]
    fn kpoe_does_not_invent_syllable_length_and_preserves_untimed_text() {
        let body = br#"{"type":"Word","lyrics":[
            {"time":3100,"duration":1000,"text":"first line","syllabus":[{"time":3100,"duration":300,"text":"first "},{"time":3400,"text":"line"}]},
            {"time":5100,"duration":500,"text":"second line","syllabus":[{"time":5,"duration":10,"text":"second line"}]},
            {"time":6100,"duration":500,"text":"third line"},
            {"time":6200,"text":null,"syllabus":null}
        ]}"#;
        let found = parse_kpoe_json(body, 10_000).unwrap();
        assert!(!found.word_synced);
        let synced = found.synced.unwrap();
        assert!(synced.contains(r#"<p begin="3100ms" end="4100ms">first line</p>"#));
        assert!(!synced.contains("<span "));
        assert_eq!(
            found.plain.as_deref(),
            Some("first line\nsecond line\nthird line")
        );
    }

    #[test]
    fn kpoe_backing_vocals_keep_the_lead_vocal_word_timing() {
        // Shaped like a LyricsPlus reply from Apple's word-timed lyrics: the
        // backing vocal echoes the lead and overlaps it.
        let body = br#"{"type":"Word","metadata":{"agents":{"v1":{"type":"person"}}},"lyrics":[
            {"time":55644,"duration":2349,"text":"(Yes)I know","element":{"singer":"v1"},"syllabus":[
                {"time":55644,"duration":642,"text":"(Yes)","isBackground":true},
                {"time":55911,"duration":250,"text":"I "},
                {"time":56161,"duration":318,"text":"know"}]},
            {"time":58000,"duration":1000,"text":"plain one","element":{"singer":"v1"},"syllabus":[
                {"time":58000,"duration":400,"text":"plain "},{"time":58400,"duration":500,"text":"one"}]},
            {"time":153154,"duration":2884,"text":"Move it oh (Move it oh)","element":{"singer":"v1"},"syllabus":[
                {"time":153154,"duration":195,"text":"Move "},
                {"time":153349,"duration":136,"text":"it "},
                {"time":154842,"duration":480,"text":"oh "},
                {"time":153905,"duration":312,"text":"(Move ","isBackground":true},
                {"time":154217,"duration":139,"text":"it ","isBackground":true},
                {"time":155399,"duration":639,"text":"oh)","isBackground":true}]}
        ]}"#;
        let found = parse_kpoe_json(body, 200_000).unwrap();
        assert!(found.word_synced);
        let synced = found.synced.unwrap();
        // the lead keeps its own words, and its space, and the echo is its own span
        assert!(synced.contains(
            r#"<p begin="55644ms" end="57993ms"><span begin="267ms" end="517ms">I</span> <span begin="517ms" end="835ms">know</span> <span ttm:role="x-bg"><span begin="0ms" end="642ms">(Yes)</span></span></p>"#
        ), "{synced}");
        assert!(synced.contains(
            r#"<span begin="0ms" end="195ms">Move</span> <span begin="195ms" end="331ms">it</span> <span begin="1688ms" end="2168ms">oh</span> <span ttm:role="x-bg"><span begin="751ms" end="1063ms">(Move</span> <span begin="1063ms" end="1202ms">it</span> <span begin="2245ms" end="2884ms">oh)</span></span>"#
        ), "{synced}");
        assert!(synced.contains(r#"xmlns:ttm="http://www.w3.org/ns/ttml#metadata""#));
        // one singer: no duet markup
        assert!(!synced.contains("ttm:agent"));
        assert_eq!(ttml::inspect(&synced, 200_000), Some(true));
    }

    #[test]
    fn kpoe_duet_singers_are_declared_once_and_marked_per_line() {
        let body = br#"{"type":"Word","metadata":{"agents":{"v1":{"type":"person"},"v2":{"type":"person"},"v1000":{"type":"group"}}},"lyrics":[
            {"time":1000,"duration":900,"text":"one","element":{"singer":"v1"},"syllabus":[{"time":1000,"duration":900,"text":"one"}]},
            {"time":2000,"duration":900,"text":"two","element":{"singer":"v2"},"syllabus":[{"time":2000,"duration":900,"text":"two"}]},
            {"time":3000,"duration":900,"text":"all","element":{"singer":"v1000"},"syllabus":[{"time":3000,"duration":900,"text":"all"}]},
            {"time":4000,"duration":900,"text":"odd","element":{"singer":"v\"3"},"syllabus":[{"time":4000,"duration":900,"text":"odd"}]}
        ]}"#;
        let synced = parse_kpoe_json(body, 10_000).unwrap().synced.unwrap();
        assert!(synced.contains(
            r#"<head><metadata><ttm:agent type="person" xml:id="v1"/><ttm:agent type="person" xml:id="v2"/><ttm:agent type="group" xml:id="v1000"/></metadata></head>"#
        ), "{synced}");
        assert!(synced.contains(r#"<p begin="2000ms" end="2900ms" ttm:agent="v2">"#));
        assert!(synced.contains(r#"<p begin="3000ms" end="3900ms" ttm:agent="v1000">"#));
        // an id that is not a plain token is left out rather than escaped into markup
        assert!(synced.contains(r#"<p begin="4000ms" end="4900ms">"#));
        assert!(ttml::inspect(&synced, 10_000).is_some());
    }

    #[test]
    fn lrc_preflight_rejects_lines_collapsed_by_offsets_and_preserves_text() {
        let lyrics = "[00:01]<00:01>歌<00:01.5>声<00:01.9>\n[00:02]a\n[00:03]b";
        assert_eq!(inspect_lrc(lyrics, 7_000), Some(true));
        assert_eq!(
            inspect_lrc(&format!("[offset:8000]\n{lyrics}"), 7_000),
            None
        );
        assert_eq!(
            inspect_lrc("[00:01]<00:01>\n[00:02]a\n[00:03]b", 7_000),
            None
        );
        assert_eq!(
            strip_inline_lrc_stamps("<00:01.23>歌<literal>声<00:02>"),
            "歌<literal>声"
        );
    }

    #[test]
    fn altered_cover_does_not_accept_a_different_lyric_edition() {
        let request = Signature {
            title: "カノン (English Cover)",
            artist: "Hana",
            ..signature()
        };
        assert!(!same_recording(&request, "カノン", "Hana", Some(244_000.0)));
        assert!(!same_recording(
            &request,
            "カノン (Japanese Cover)",
            "Hana",
            Some(244_000.0)
        ));
        assert!(same_recording(
            &request,
            "カノン （English Cover）",
            "Hana",
            Some(244_000.0)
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
        assert!(ttml.contains(
            r#"<span begin="0ms" end="500ms">大</span><span begin="500ms" end="1000ms">胆</span>"#
        ));
    }

    #[test]
    fn validates_signature_and_all_provider_ids() {
        assert!(signature().is_valid());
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
                video_id: "",
                ..signature()
            }
            .is_valid()
        );
        assert!(
            Signature {
                duration_ms: 0,
                video_id: "shs0rAiwsGQ",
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
        assert!(
            !Signature {
                providers: Some(vec!["unknown_provider"]),
                ..signature()
            }
            .is_valid()
        );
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
            "amll",
            "vocadb",
        ];
        let sig = Signature {
            providers: Some(all),
            ..signature()
        };
        assert!(sig.is_valid());
        assert_eq!(sig.providers().len(), 15);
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
            r#"<p begin="1000ms" end="1800ms"><span begin="0ms" end="400ms">大</span><span begin="400ms" end="800ms">胆</span></p>"#
        ));

        let yrc = "[1000,900](1000,400,0)愛(1400,500,0)を\n[2000,900](2000,900,0)歌う\n[3000,900](3000,900,0)よ";
        let yrc_ttml = parse_yrc_to_ttml(yrc, 20_000).unwrap();
        assert!(yrc_ttml.contains(
            r#"<span begin="0ms" end="400ms">愛</span><span begin="400ms" end="900ms">を</span>"#
        ));

        let kpoe = br#"{"type":"Word","lyrics":[
            {"time":1000,"duration":800,"text":"Hello world","syllabus":[{"time":1000,"duration":400,"text":"Hello "},{"time":1400,"duration":400,"text":"world"}]},
            {"time":2000,"duration":800,"text":"Second","syllabus":[{"time":2000,"duration":800,"text":"Second"}]},
            {"time":3000,"duration":800,"text":"Third","syllabus":[{"time":3000,"duration":800,"text":"Third"}]}
        ]}"#;
        let kpoe_found = parse_kpoe_json(kpoe, 20_000).unwrap();
        assert!(kpoe_found.word_synced);
        assert!(kpoe_found.synced.unwrap().contains(r#"<span begin="0ms" end="400ms">Hello</span> <span begin="400ms" end="800ms">world</span>"#));

        let paired =
            "[00:05.00]夢を見ていた\n[00:05.00]做了一个梦\n[00:10.00]光の中へ\n[00:10.00]走向光芒";
        let stripped = strip_paired_chinese_translations(paired);
        assert!(stripped.contains("夢を見ていた"));
        assert!(!stripped.contains("做了一个梦"));
        assert!(valid_isrc("JPC231500511"));
        assert!(!valid_isrc("../etc/passwd"));
    }
}
