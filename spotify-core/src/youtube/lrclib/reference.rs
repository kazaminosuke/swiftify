// SPDX-License-Identifier: GPL-3.0-or-later

//! What is known of a song's words already, which tells lyrics of the song
//! from lyrics of another, and of another version of it.

use std::collections::{HashMap, HashSet};

use serde_json::Value;

use super::{
    Found, MAX_LYRICS, is_han, is_kana, lrc_lines, normalize, search::text_without_times, ttml,
};

/// lyrics that agree less than this are of different songs
pub(super) const DIFFERENT: f64 = 0.2;
/// and those that agree more are of the same one
const SAME: f64 = 0.4;
/// how far apart two sources may put a line of the same recording
const APART_MS: u64 = 1_500;

type Runs = HashSet<[String; 3]>;

/// the runs of three in a text, and how much of it is written without spaces
struct Words {
    runs: Runs,
    solid: f64,
}

impl Words {
    fn of(text: &str) -> Option<Self> {
        let mut words: Vec<String> = Vec::new();
        let mut within = false;
        let mut solid = 0;
        for ch in text.chars() {
            if is_kana(ch) || is_han(ch) || ('\u{ac00}'..='\u{d7a3}').contains(&ch) {
                solid += 1;
                words.push(ch.to_string());
                within = false;
            } else if ch.is_alphanumeric() || ch == '\'' {
                let ch = ch.to_lowercase();
                match words.last_mut().filter(|_| within) {
                    Some(word) => word.extend(ch),
                    None => words.push(ch.collect()),
                }
                within = true;
            } else {
                within = false;
            }
        }
        let runs: Runs = words
            .windows(3)
            .map(|run| [run[0].clone(), run[1].clone(), run[2].clone()])
            .collect();
        (runs.len() >= 30).then(|| Self {
            solid: f64::from(solid) / words.len() as f64,
            runs,
        })
    }

    /// how much of one lyric is in the other, from 0 to 1: how many of the
    /// runs of three words, or three characters where there are no spaces,
    /// they share. Over 713 pairs of lyrics of the same song from different
    /// sources it was 0.34 or more, and over 2048 of different songs 0.18 or
    /// less. Nothing is said of those written in different scripts.
    fn agreement(&self, other: &Self) -> Option<f64> {
        if (self.solid - other.solid).abs() > 0.5 {
            return None;
        }
        let shared = self.runs.intersection(&other.runs).count();
        Some(shared as f64 / self.runs.len().min(other.runs.len()) as f64)
    }
}

pub(super) struct Reference {
    words: Option<Words>,
    /// where each line that is sung is, when that is known
    lines: Vec<(u64, String)>,
    timed: bool,
}

impl Reference {
    /// from lyrics as YouTube Music's are given: `lines` of `text` and
    /// `startMs`, and whether they are `timed`
    pub(super) fn read(known: &Value) -> Option<Self> {
        let mut text = String::new();
        let mut lines = Vec::new();
        for line in known["lines"].as_array()? {
            let words = line["text"].as_str().unwrap_or_default();
            if text.len() + words.len() > MAX_LYRICS {
                return None;
            }
            text.push_str(words);
            text.push('\n');
            if let Some(start) = line["startMs"].as_u64() {
                lines.push((start, words.to_owned()));
            }
        }
        let timed = known["timed"] == true;
        Some(Self {
            words: Words::of(&text),
            lines: if timed { named(lines) } else { Vec::new() },
            timed,
        })
    }

    pub(super) fn timed(&self) -> bool {
        self.timed
    }

    pub(super) fn agreement(&self, found: &Found) -> Option<f64> {
        let theirs = Words::of(&text_without_times(found)?)?;
        self.words.as_ref()?.agreement(&theirs)
    }

    /// the share of the lines that come when those known do
    fn together(&self, found: &Found) -> Option<f64> {
        let synced = found.synced.as_deref()?;
        let lines = if synced.trim_start().starts_with('<') {
            ttml::examine(synced, 0)?.lines
        } else {
            lrc_lines(synced)
        };
        let mut theirs: HashMap<String, Vec<u64>> = HashMap::new();
        for (start, words) in named(lines) {
            theirs.entry(words).or_default().push(start);
        }
        let apart: Vec<u64> = self
            .lines
            .iter()
            .filter_map(|(start, words)| {
                let starts = theirs.get(words)?;
                starts.iter().map(|other| other.abs_diff(*start)).min()
            })
            .collect();
        let near = apart.iter().filter(|apart| **apart <= APART_MS).count();
        (apart.len() >= 4).then(|| near as f64 / apart.len() as f64)
    }

    /// what was found, or nothing if it is of another song, or not as good
    /// as what is known
    pub(super) fn weigh(&self, mut found: Found) -> Found {
        let agreement = self.agreement(&found);
        if agreement.is_some_and(|agreed| agreed < DIFFERENT) {
            return Found::default();
        }
        let same = agreement.is_some_and(|agreed| agreed >= SAME);
        if !self.timed {
            found.checked |= same;
            return found;
        }
        if same && found.word_synced && self.together(&found).is_some_and(|share| share >= 0.7) {
            found.checked = true;
            return found;
        }
        Found::default()
    }
}

fn named(lines: Vec<(u64, String)>) -> Vec<(u64, String)> {
    lines
        .into_iter()
        .map(|(start, words)| (start, normalize(&words)))
        .filter(|(_, words)| words.chars().count() >= 3)
        .collect()
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    const LINES: [&str; 6] = [
        "夜の街を歩いていた僕らは",
        "遠くの空に星を見つけた",
        "言葉にならない想いだけが",
        "風の中でそっと揺れている",
        "いつかまた会えると信じて",
        "朝の光に手を伸ばすんだ",
    ];

    fn known(timed: bool) -> Reference {
        let lines: Vec<_> = LINES
            .iter()
            .enumerate()
            .map(|(at, text)| json!({ "text": text, "startMs": 10_000 + at * 5_000 }))
            .collect();
        Reference::read(&json!({ "timed": timed, "lines": lines })).unwrap()
    }

    /// word-synced lyrics, all of them so much later
    fn found(later: u64, lines: &[&str]) -> Found {
        let mut text = String::from("<tt><body><div>");
        for (at, line) in lines.iter().enumerate() {
            let start = 10_000 + at as u64 * 5_000 + later;
            let (first, rest) = line.split_at(line.char_indices().nth(2).unwrap().0);
            text += &format!(
                r#"<p begin="{start}ms" end="{}ms"><span begin="0ms" end="500ms">{first}</span><span begin="500ms" end="900ms">{rest}</span></p>"#,
                start + 1_000
            );
        }
        text += "</div></body></tt>";
        Found {
            synced: Some(text),
            word_synced: true,
            ..Found::default()
        }
    }

    const OTHERS: [&str; 6] = [
        "雨上がりのアスファルトに映る",
        "君の影がまだ離れないから",
        "さよならなんて聞きたくないよ",
        "傘を閉じて走り出す午後に",
        "ポケットの中の小さな鍵と",
        "終わらない夏をほどいてゆく",
    ];

    #[test]
    fn lyrics_of_another_song_are_turned_away() {
        for timed in [false, true] {
            let reference = known(timed);
            assert!(reference.weigh(found(0, &LINES)).checked);
            assert!(reference.weigh(found(0, &OTHERS)).synced.is_none());
        }
    }

    #[test]
    fn known_times_are_only_given_up_for_words_that_come_with_them() {
        let reference = known(true);
        assert!(reference.weigh(found(400, &LINES)).checked);
        // of a version that begins later
        assert!(reference.weigh(found(9_000, &LINES)).synced.is_none());
        let by_line = Found {
            word_synced: false,
            ..found(0, &LINES)
        };
        assert!(reference.weigh(by_line).synced.is_none());
        assert!(known(false).weigh(found(9_000, &LINES)).checked);
    }
}
