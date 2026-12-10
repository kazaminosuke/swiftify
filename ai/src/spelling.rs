// SPDX-License-Identifier: GPL-3.0-or-later

//! Japanese lyrics typed with Chinese forms of kanji, as some lyrics sites
//! have them, put back into the forms Japanese uses: 爱 to 愛, and 言叶 to
//! 言葉, but not the 叶 of 叶う.
//!
//! Which forms those are comes from OpenCC's dictionaries (data/kanji.txt).
//! Where a form is also a Japanese kanji of its own, the dictionary of words
//! decides: it is only taken for the other when that makes a word of what
//! was none. Offering it for lyrics from Chinese sites, and showing it before
//! it is kept, follows MusicBeatSP's spelling correction (an idea; that one
//! is done by a language model, and shares no code).

use std::collections::{HashMap, HashSet};

use serde::Serialize;

use crate::{
    kana::{is_kana, is_kanji},
    reading::Reader,
};

const TABLE: &str = include_str!("../data/kanji.txt");
/// this many old forms in one song are taken for the writing of elsewhere
/// rather than for a choice
const OLD_FORMS: usize = 4;

struct Forms {
    /// not used in Japanese
    foreign: HashMap<char, Vec<char>>,
    /// used, but also written for another
    shared: HashMap<char, Vec<char>>,
    old: HashMap<char, char>,
}

impl Forms {
    fn new() -> Self {
        let mut forms = Self {
            foreign: HashMap::new(),
            shared: HashMap::new(),
            old: HashMap::new(),
        };
        for line in TABLE.lines() {
            let mut chars = line.chars();
            let (Some(mark), Some(form)) = (chars.next(), chars.next()) else {
                continue;
            };
            let wanted: Vec<char> = chars.collect();
            match mark {
                '!' => drop(forms.foreign.insert(form, wanted)),
                '?' => drop(forms.shared.insert(form, wanted)),
                '~' => drop(wanted.first().map(|&wanted| forms.old.insert(form, wanted))),
                _ => {}
            }
        }
        forms
    }
}

/// a line that would be spelled otherwise. It has as many characters as
/// before, so what is timed by their places stays so.
#[derive(Debug, PartialEq, Eq, Serialize)]
pub struct Change {
    pub line: usize,
    pub text: String,
}

pub fn changes(reader: &Reader, lines: &[String]) -> Result<Vec<Change>, String> {
    // without any kana, it is another language's, and right as it is
    if !lines.iter().any(|line| line.chars().any(is_kana)) {
        return Ok(Vec::new());
    }
    let forms = Forms::new();
    let written: HashSet<char> = lines.iter().flat_map(|line| line.chars()).collect();
    let foreign = written.iter().any(|c| forms.foreign.contains_key(c));
    let modernize =
        foreign || written.iter().filter(|c| forms.old.contains_key(c)).count() >= OLD_FORMS;

    let mut found = Vec::new();
    for (index, line) in lines.iter().enumerate() {
        // a line of kanji alone may be the translation beside the lyrics
        if !line.chars().any(is_kana) && line.chars().filter(|&c| is_kanji(c)).count() > 6 {
            continue;
        }
        let mut text: Vec<char> = line.chars().collect();
        for at in 0..text.len() {
            let form = text[at];
            if let Some(&wanted) = forms.old.get(&form).filter(|_| modernize) {
                text[at] = wanted;
                continue;
            }
            let (options, stays): (&[char], bool) =
                match (forms.foreign.get(&form), forms.shared.get(&form)) {
                    (Some(options), _) => (options, false),
                    (_, Some(options)) => (options, true),
                    _ => continue,
                };
            let mut best = form;
            let mut least = stays.then(|| strangeness(reader, &text)).transpose()?;
            for &option in options {
                text[at] = option;
                let strange = strangeness(reader, &text)?;
                if least.is_none_or(|least| strange < least) {
                    least = Some(strange);
                    best = option;
                }
            }
            text[at] = best;
        }
        let text: String = text.into_iter().collect();
        if text != *line {
            found.push(Change { line: index, text });
        }
    }
    Ok(found)
}

fn strangeness(reader: &Reader, text: &[char]) -> Result<(usize, usize, i64), String> {
    reader.strangeness(&text.iter().collect::<String>())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn corrected(lines: &[&str]) -> Vec<String> {
        let reader = Reader::new().unwrap();
        let lines: Vec<String> = lines.iter().map(|&line| line.to_owned()).collect();
        let mut result = lines.clone();
        for change in changes(&reader, &lines).unwrap() {
            result[change.line] = change.text;
        }
        result
    }

    #[test]
    fn chinese_forms_become_japanese_ones() {
        assert_eq!(
            corrected(&["君を爱してる", "この气持ちを传えたい"]),
            ["君を愛してる", "この気持ちを伝えたい"]
        );
        assert_eq!(corrected(&["长い发をなびかせて"]), ["長い髪をなびかせて"]);
    }

    #[test]
    fn a_form_of_both_is_told_by_the_word_it_makes() {
        assert_eq!(
            corrected(&["君の言叶", "梦が叶うまで"]),
            ["君の言葉", "夢が叶うまで"]
        );
        // nothing here needs changing
        for line in [
            "故郷の里に帰る",
            "雲の上で会おう",
            "国を出て学ぶ体",
            "凛と咲く花",
            "千の夜を越えて",
        ] {
            assert_eq!(corrected(&[line]), [line]);
        }
    }

    #[test]
    fn chinese_lyrics_and_translations_stay() {
        assert_eq!(corrected(&["我爱你", "在梦里"]), ["我爱你", "在梦里"]);
        assert_eq!(
            corrected(&["君が好き", "我真的很喜欢你啊"]),
            ["君が好き", "我真的很喜欢你啊"]
        );
    }

    #[test]
    fn a_few_old_forms_are_left_as_meant() {
        assert_eq!(corrected(&["戀の歌を"]), ["戀の歌を"]);
        assert_eq!(
            corrected(&["戀の聲を聽く", "變わる世界と對になる"]),
            ["恋の声を聴く", "変わる世界と対になる"]
        );
    }

    #[test]
    fn a_change_keeps_every_character_in_its_place() {
        for line in TABLE.lines().filter(|line| !line.starts_with('#')) {
            assert!(line.chars().skip(1).all(|c| c.len_utf16() == 1), "{line}");
        }
    }
}
