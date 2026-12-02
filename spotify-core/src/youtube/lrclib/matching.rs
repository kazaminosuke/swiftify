// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::LazyLock;

use regex::Regex;

use super::{DURATION_TOLERANCE_MS, Signature};

#[derive(Debug, PartialEq, Eq)]
pub(super) struct Cover {
    pub title: String,
    pub performer: Option<String>,
    pub original_artist: Option<String>,
    pub altered_lyrics: bool,
}

fn fold_width(text: &str) -> String {
    text.chars()
        .map(|ch| match ch {
            '\u{FF01}'..='\u{FF5E}' => char::from_u32(ch as u32 - 0xFEE0).unwrap_or(ch),
            '\u{3000}' => ' ',
            _ => ch,
        })
        .collect()
}

fn cover_note(text: &str) -> bool {
    let lower = text.trim().to_lowercase();
    matches!(
        lower.as_str(),
        "cover"
            | "カバー"
            | "歌ってみた"
            | "vocaloid cover"
            | "utau cover"
            | "synthv cover"
            | "synthesizer v cover"
            | "english cover"
            | "japanese cover"
    ) || lower.starts_with("covered by ")
        || lower.starts_with("cover by ")
        || lower.starts_with("歌ってみた ")
}

fn trim_title(text: &str) -> &str {
    let text = text
        .trim()
        .trim_matches([' ', '-', '–', '—', '/', '／', '|', '｜', '・']);
    for (start, end) in [('「', '」'), ('『', '』'), ('"', '"'), ('“', '”')] {
        if let Some(inner) = text.strip_prefix(start).and_then(|s| s.strip_suffix(end)) {
            return inner.trim();
        }
    }
    text.trim()
}

pub(super) fn cover_info(text: &str, uploader: &str) -> Option<Cover> {
    static NOTES: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"[\[（(【]([^\]）)】]{1,200})[\]）)】]").unwrap());
    static INLINE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)(?:\s|[」』\-/｜|–—])(?:covered\s+by|cover\s+by)\s+(.+)$").unwrap()
    });
    static ORIGINAL: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)^(?:原曲(?:アーティスト)?|本家|original(?:\s+by|\s+artist)?)[\s:：]+(.+)$")
            .unwrap()
    });
    static ALTERED: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)替え歌|歌詞改変|翻訳カバー|英語版|日本語版|\b(?:parody|translated|english|japanese)\s+cover\b")
            .unwrap()
    });

    let folded = fold_width(text);
    let mut performer = None;
    let mut original_artist = None;
    let mut marked = false;
    let stripped = NOTES.replace_all(&folded, |caps: &regex::Captures<'_>| {
        let note = caps[1].trim();
        if cover_note(note) {
            marked = true;
            let lower = note.to_ascii_lowercase();
            if let Some(prefix) = ["covered by ", "cover by "]
                .into_iter()
                .find(|prefix| lower.starts_with(prefix))
            {
                performer = Some(note[prefix.len()..].trim().to_owned());
            }
            String::new()
        } else if let Some(credit) = ORIGINAL.captures(note) {
            original_artist = Some(credit[1].trim().to_owned());
            String::new()
        } else {
            caps[0].to_owned()
        }
    });
    let mut title = stripped.as_ref();
    if let Some(credit) = INLINE.captures(title) {
        marked = true;
        performer = Some(credit[1].trim().to_owned());
        title = &title[..credit.get(0)?.start()];
    }
    // A marker following a separator or immediately following a Japanese title
    // may stand outside brackets. The suffix supplies no original artist.
    if let Some((head, note)) = title.rsplit_once(['/', '｜', '|', '–', '—'])
        && cover_note(note)
    {
        title = head;
        marked = true;
    }
    if let Some((head, note)) = title.rsplit_once(" - ")
        && cover_note(note)
    {
        title = head;
        marked = true;
    }
    if let Some(head) = title.strip_suffix("歌ってみた") {
        title = head.trim_end_matches([' ', 'を']);
        marked = true;
    }
    if !marked {
        return None;
    }

    let without_voice_note = NOTES.replace_all(title, |caps: &regex::Captures<'_>| {
        let note = caps[1].trim();
        if note.chars().count() <= 18 && synthetic_voice(note) {
            if performer.is_none() {
                performer = Some(note.to_owned());
            }
            String::new()
        } else {
            caps[0].to_owned()
        }
    });
    title = trim_title(&without_voice_note);
    if let Some((work, credit)) = title.rsplit_once('/').or_else(|| title.rsplit_once(" - "))
        && (artist_matches(uploader, credit)
            || performer
                .as_deref()
                .is_some_and(|name| artist_matches(name, credit)))
    {
        title = trim_title(work);
    }
    if let Some((work, translated_title)) = title.split_once(" / ")
        && work
            .chars()
            .any(|ch| super::is_kana(ch) || super::is_han(ch))
        && translated_title.is_ascii()
    {
        title = trim_title(work);
    }
    if let Some((author, work)) = title.split_once(" - ")
        && original_artist
            .as_deref()
            .is_some_and(|name| artist_matches(name, author))
    {
        title = trim_title(work);
    }
    (!title.is_empty()).then(|| Cover {
        title: title.to_owned(),
        performer,
        original_artist,
        altered_lyrics: ALTERED.is_match(&folded),
    })
}

/// Fold width/case, featured-artist suffixes, display annotations and punctuation.
pub(super) fn normalize(value: &str) -> String {
    let mut folded = fold_width(value).to_lowercase();
    for marker in [" feat.", " feat ", " ft.", "(feat"] {
        if let Some(index) = folded.find(marker).filter(|index| *index > 0) {
            folded.truncate(index);
        }
    }
    let stripped = strip_parens_and_feat(&folded);
    let canonical: String = stripped.chars().filter(|ch| ch.is_alphanumeric()).collect();
    if canonical.is_empty() {
        folded.chars().filter(|ch| ch.is_alphanumeric()).collect()
    } else {
        canonical
    }
}

pub(super) fn artists(value: &str) -> Vec<String> {
    static ARTIST_SEPARATOR: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)\s+(?:feat\.?|ft\.?|×|x|&|and|with|/|・)\s+|[,、，]").unwrap()
    });
    let folded = fold_width(value);
    let mut names = Vec::new();
    for part in ARTIST_SEPARATOR.split(&folded) {
        let name = normalize(part.trim().strip_suffix(" - Topic").unwrap_or(part.trim()));
        if !name.is_empty() && !names.contains(&name) {
            names.push(name);
        }
    }
    names
}

pub(super) fn artist_matches(requested: &str, candidate: &str) -> bool {
    let candidate_names = artists(candidate);
    artists(requested)
        .iter()
        .any(|name| candidate_names.contains(name))
}

fn version_flags(title: &str) -> u32 {
    static VERSION: LazyLock<regex::RegexSet> = LazyLock::new(|| {
        regex::RegexSet::new([
            r"(?i)\blive\b|ライブ",
            r"(?i)\binstrumental\b|\binst\.?\b|\boff[ -]?vocal\b|カラオケ|\bkaraoke\b",
            r"(?i)\bremix\b|リミックス",
            r"(?i)\btv[ -]?size\b",
            r"(?i)\bacoustic\b|アコースティック",
            r"(?i)\bnightcore\b|\bsped[ -]?up\b|\bslowed\b",
        ])
        .unwrap()
    });
    VERSION
        .matches(&fold_width(title))
        .into_iter()
        .fold(0, |bits, index| bits | (1 << index))
}

pub(super) fn version_mismatch(requested: &str, candidate: &str) -> bool {
    version_flags(requested) != version_flags(candidate)
}

fn strip_parens_and_feat(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut depth = 0usize;
    for ch in text.chars() {
        match ch {
            '(' | '[' | '【' | '〔' | '（' | '［' => depth += 1,
            ')' | ']' | '】' | '〕' | '）' | '］' => depth = depth.saturating_sub(1),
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

pub(super) fn title_search_variants(title: &str) -> Vec<String> {
    let raw = title.trim().to_owned();
    let clean = cover_info(title, "")
        .map(|cover| cover.title)
        .unwrap_or_else(|| strip_parens_and_feat(title));
    if clean.is_empty() || clean == raw {
        vec![raw]
    } else {
        vec![raw, clean]
    }
}

pub(super) fn first_artist_name(artist: &str) -> &str {
    let first_credit = artist.split([',', '、']).next().unwrap_or(artist);
    first_credit
        .split_once(" / ")
        .map_or(first_credit, |(first, _)| first)
        .trim()
}

pub(super) fn title_matches_with_variants(requested: &str, candidate: &str) -> bool {
    if version_mismatch(requested, candidate)
        || (cover_info(requested, "").is_none() && cover_info(candidate, "").is_some())
    {
        return false;
    }
    let found = title_search_variants(candidate);
    title_search_variants(requested)
        .iter()
        .map(|title| normalize(title))
        .filter(|title| !title.is_empty())
        .any(|title| found.iter().any(|candidate| normalize(candidate) == title))
}

fn synthetic_voice(name: &str) -> bool {
    let name = normalize(name);
    [
        "初音ミク",
        "hatsunemiku",
        "鏡音リン",
        "鏡音レン",
        "巡音ルカ",
        "可不",
        "重音テト",
        "v4flower",
        "flower",
        "gumi",
        "kaito",
        "meiko",
        "歌愛ユキ",
        "vocaloid",
        "synthv",
    ]
    .iter()
    .any(|voice| name.starts_with(voice))
}

pub(super) fn recording_artist_matches(signature: &Signature<'_>, candidate: &str) -> bool {
    let Some(cover) = cover_info(signature.title, signature.artist) else {
        return artist_matches(signature.artist, candidate);
    };
    let candidate_names = artists(candidate);
    let uploader_matches = artists(signature.artist)
        .into_iter()
        .any(|name| !synthetic_voice(&name) && candidate_names.contains(&name));
    uploader_matches
        || cover.performer.as_deref().is_some_and(|performer| {
            !synthetic_voice(performer) && artist_matches(performer, candidate)
        })
}

/// A lyric service must agree on both recording credits and version. Covers
/// require the normal close duration bound even at loosely matched providers.
pub(super) fn same_recording_within(
    signature: &Signature<'_>,
    title: &str,
    artist: &str,
    duration_ms: Option<f64>,
    tolerance_ms: f64,
) -> bool {
    let cover = cover_info(signature.title, signature.artist);
    let candidate_cover = cover_info(title, artist);
    if cover.as_ref().is_some_and(|cover| cover.altered_lyrics)
        || candidate_cover
            .as_ref()
            .is_some_and(|cover| cover.altered_lyrics)
    {
        // A verified uploader can release several language versions. Keep
        // the explicit lyric-alteration qualifier when matching those editions.
        let full_title = |value: &str| {
            fold_width(value)
                .to_lowercase()
                .chars()
                .filter(|character| character.is_alphanumeric())
                .collect::<String>()
        };
        if full_title(signature.title) != full_title(title) {
            return false;
        }
    }
    let title_matches = title_matches_with_variants(signature.title, title)
        || cover.as_ref().is_some_and(|cover| {
            !version_mismatch(signature.title, title)
                && title_matches_with_variants(&cover.title, title)
        });
    if !title_matches || !recording_artist_matches(signature, artist) {
        return false;
    }
    if signature.duration_ms == 0 {
        return cover.is_none();
    }
    let tolerance_ms = if cover.is_some() {
        tolerance_ms.min(DURATION_TOLERANCE_MS)
    } else {
        tolerance_ms
    };
    duration_ms.is_some_and(|ms| {
        (1000.0..=3_600_000.0).contains(&ms)
            && (ms - f64::from(signature.duration_ms)).abs() <= tolerance_ms
    })
}

pub(super) fn same_recording(
    signature: &Signature<'_>,
    title: &str,
    artist: &str,
    duration_ms: Option<f64>,
) -> bool {
    same_recording_within(signature, title, artist, duration_ms, DURATION_TOLERANCE_MS)
}
