// SPDX-License-Identifier: GPL-3.0-or-later

//! How a line of lyrics is read: its words, their kana, and from those the
//! romaji and the furigana.

use std::borrow::Cow;

use lindera::dictionary::load_dictionary;
use lindera::mode::Mode;
use lindera::segmenter::Segmenter;
use serde::Serialize;
use unicode_normalization::UnicodeNormalization;

use crate::kana::{self, is_kana, is_kanji, to_hiragana};

/// where the IPADIC fields used here stand
const PART_OF_SPEECH: usize = 0;
const DETAIL: usize = 1;
const READING: usize = 7;
const PRONUNCIATION: usize = 8;

/// a run of one line's text, as the reader splits it
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Word {
    /// byte range in the line
    pub start: usize,
    pub end: usize,
    /// how it is written in kana, or nothing for a word that isn't Japanese
    pub reading: String,
    /// how it is said, which differs for particles: は as わ
    pub sound: String,
    /// joined to the word before when spelled out in romaji
    pub joins: bool,
}

/// kana over a stretch of a line
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Ruby {
    /// in UTF-16 units, as Qt counts
    pub at: usize,
    pub length: usize,
    pub kana: String,
}

pub struct Reader {
    segmenter: Segmenter,
}

impl Reader {
    pub fn new() -> Result<Self, String> {
        let dictionary = load_dictionary("embedded://ipadic").map_err(|error| error.to_string())?;
        Ok(Self {
            segmenter: Segmenter::new(Mode::Normal, dictionary, None),
        })
    }

    /// the words of a line, in order; what is between them is punctuation
    pub fn words(&self, line: &str) -> Result<Vec<Word>, String> {
        let mut words = Vec::new();
        // runs of the same kind of writing: only the Japanese go to the dictionary
        let mut rest = line.char_indices().peekable();
        while let Some(&(start, c)) = rest.peek() {
            let same: fn(char) -> bool = if kana::is_japanese(c) {
                kana::is_japanese
            } else if c.is_numeric() {
                char::is_numeric
            } else if c.is_alphabetic() {
                |c| {
                    (c.is_alphabetic() && !kana::is_japanese(c))
                        || matches!(c, '\'' | '’' | '\u{300}'..='\u{36f}')
                }
            } else {
                rest.next();
                continue;
            };
            let mut end = start;
            while let Some(&(at, c)) = rest.peek() {
                if !same(c) {
                    break;
                }
                end = at + c.len_utf8();
                rest.next();
            }
            let text = &line[start..end];
            if kana::is_japanese(c) {
                self.japanese(text, start, &mut words)?;
            } else {
                let plain: String = text.nfkc().collect();
                let number = if plain.bytes().all(|b| b.is_ascii_digit()) {
                    kana::number(&plain)
                } else {
                    String::new()
                };
                words.push(Word {
                    start,
                    end,
                    reading: number.clone(),
                    sound: number,
                    joins: false,
                });
            }
        }
        Ok(words)
    }

    fn japanese(&self, text: &str, offset: usize, words: &mut Vec<Word>) -> Result<(), String> {
        let mut tokens = self
            .segmenter
            .segment(Cow::Borrowed(text))
            .map_err(|error| error.to_string())?;
        let mut first = true;
        for token in &mut tokens {
            let (start, end) = (offset + token.byte_start, offset + token.byte_end);
            let surface = text[token.byte_start..token.byte_end].to_owned();
            let spelled_in_kana = surface.chars().all(is_kana);
            let field = |value: Option<&str>| {
                value
                    .filter(|value| !value.is_empty() && *value != "*")
                    .map(str::to_owned)
            };
            let speech = token
                .get_detail(PART_OF_SPEECH)
                .unwrap_or_default()
                .to_owned();
            let detail = token.get_detail(DETAIL).unwrap_or_default().to_owned();
            let reading = field(token.get_detail(READING));
            let sound = field(token.get_detail(PRONUNCIATION));
            let reading = match reading {
                // what is written in kana is read as it is written
                _ if spelled_in_kana => to_hiragana(&surface),
                Some(reading) if reading.chars().all(is_kana) => to_hiragana(&reading),
                _ => String::new(),
            };
            let sound = match sound {
                // は, へ and を as particles, and what isn't in kana
                Some(sound)
                    if sound.chars().all(is_kana)
                        && (!spelled_in_kana || speech == "助詞" || speech == "感動詞") =>
                {
                    to_hiragana(&sound)
                }
                _ => reading.clone(),
            };
            let joins = !first
                && (speech == "助動詞"
                    || (speech == "助詞" && detail == "接続助詞")
                    || matches!(detail.as_str(), "接尾" | "非自立") && speech != "名詞"
                    || (speech == "名詞" && detail == "接尾"));
            words.push(Word {
                start,
                end,
                reading,
                sound,
                joins,
            });
            first = false;
        }
        Ok(())
    }

    /// how little like Japanese a line is: how many of its words are unknown,
    /// how many there are, and how unlikely they are to follow one another
    pub fn strangeness(&self, line: &str) -> Result<(usize, usize, i64), String> {
        let best = self
            .segmenter
            .segment_nbest(Cow::Borrowed(line), 1, false, None)
            .map_err(|error| error.to_string())?;
        let Some((mut words, cost)) = best.into_iter().next() else {
            return Ok((0, 0, 0));
        };
        let mut unknown = 0;
        for word in &mut words {
            unknown += usize::from(
                word.get_detail(READING)
                    .is_none_or(|reading| matches!(reading, "" | "*")),
            );
        }
        Ok((unknown, words.len(), cost))
    }

    /// the line spelled out in romaji, or nothing when no part of it is Japanese
    pub fn romaji(&self, line: &str) -> Result<String, String> {
        let words = self.words(line)?;
        if !words
            .iter()
            .any(|word| line[word.start..word.end].chars().any(kana::is_japanese))
        {
            return Ok(String::new());
        }
        // words said as one are spelled as one: 歌っ and て make utatte
        let mut groups: Vec<(usize, usize, String)> = Vec::new();
        for word in &words {
            let text = &line[word.start..word.end];
            let japanese = !word.sound.is_empty() && text.chars().any(kana::is_japanese);
            if japanese
                && word.joins
                && let Some(last) = groups.last_mut()
                && last.1 == word.start
            {
                last.1 = word.end;
                last.2.push_str(&word.sound);
            } else {
                groups.push((
                    word.start,
                    word.end,
                    if japanese {
                        word.sound.clone()
                    } else {
                        String::new()
                    },
                ));
            }
        }
        let mut text = String::new();
        let mut cursor = 0;
        for (index, (start, end, sound)) in groups.iter().enumerate() {
            text.push_str(&line[cursor..*start].nfkc().collect::<String>());
            let spelled = if sound.is_empty() {
                line[*start..*end].to_owned()
            } else {
                kana::romaji(&kana::morae(sound))
            };
            if index > 0 && cursor == *start && !text.ends_with(' ') {
                text.push(' ');
            }
            text.push_str(&spelled);
            cursor = *end;
        }
        text.push_str(&line[cursor..].nfkc().collect::<String>());
        Ok(text.split_whitespace().collect::<Vec<_>>().join(" "))
    }

    /// the kana over each kanji, leaving out those written beside it
    pub fn ruby(&self, line: &str) -> Result<Vec<Ruby>, String> {
        let mut found = Vec::new();
        for word in self.words(line)? {
            let text = &line[word.start..word.end];
            if word.reading.is_empty() || !text.chars().any(is_kanji) {
                continue;
            }
            for (start, end, kana) in over_kanji(text, &word.reading) {
                found.push(Ruby {
                    at: line[..word.start + start].encode_utf16().count(),
                    length: text[start..end].encode_utf16().count(),
                    kana,
                });
            }
        }
        Ok(found)
    }
}

/// which of a word's kana belong over its kanji: 食べ物 read たべもの has た
/// over 食 and もの over 物. Byte ranges of the word, with their kana.
fn over_kanji(text: &str, reading: &str) -> Vec<(usize, usize, String)> {
    // the word as runs of kana and of anything else
    let mut runs: Vec<(usize, usize, bool)> = Vec::new();
    for (at, c) in text.char_indices() {
        // ヶ and ヵ stand among the kana, but are read over
        let written = is_kana(c) && !matches!(c, 'ヶ' | 'ヵ');
        match runs.last_mut() {
            Some(run) if run.2 == written => run.1 = at + c.len_utf8(),
            _ => runs.push((at, at + c.len_utf8(), written)),
        }
    }
    let kana: Vec<char> = reading.chars().collect();
    // each run of kana must be found in the reading, after at least one kana
    // for every run before it; the earliest place that lets the rest fit
    fn fit(
        text: &str,
        runs: &[(usize, usize, bool)],
        kana: &[char],
    ) -> Option<Vec<(usize, usize, String)>> {
        let Some((&(start, end, written), rest)) = runs.split_first() else {
            return kana.is_empty().then(Vec::new);
        };
        if written {
            let spelled: Vec<char> = text[start..end].chars().map(kana::hiragana).collect();
            return if kana.starts_with(&spelled) {
                fit(text, rest, &kana[spelled.len()..])
            } else {
                None
            };
        }
        let least = 1;
        (least..=kana.len()).find_map(|taken| {
            let mut tail = fit(text, rest, &kana[taken..])?;
            tail.insert(0, (start, end, kana[..taken].iter().collect()));
            Some(tail)
        })
    }
    fit(text, &runs, &kana).unwrap_or_else(|| vec![(0, text.len(), reading.to_owned())])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kana_over(reader: &Reader, line: &str) -> Vec<(String, String)> {
        let units: Vec<u16> = line.encode_utf16().collect();
        reader
            .ruby(line)
            .unwrap()
            .into_iter()
            .map(|ruby| {
                (
                    String::from_utf16(&units[ruby.at..ruby.at + ruby.length]).unwrap(),
                    ruby.kana,
                )
            })
            .collect()
    }

    #[test]
    fn only_the_kanji_carry_kana() {
        let pairs = |word, reading| {
            over_kanji(word, reading)
                .into_iter()
                .map(|(start, end, kana)| (word[start..end].to_owned(), kana))
                .collect::<Vec<_>>()
        };
        assert_eq!(pairs("輝く", "かがやく"), [("輝".into(), "かがや".into())]);
        assert_eq!(
            pairs("食べ物", "たべもの"),
            [("食".into(), "た".into()), ("物".into(), "もの".into())]
        );
        assert_eq!(
            pairs("お母さん", "おかあさん"),
            [("母".into(), "かあ".into())]
        );
        // a reading that doesn't match what is written covers the whole word
        assert_eq!(
            pairs("煙草の", "たばこ"),
            [("煙草の".into(), "たばこ".into())]
        );
    }

    #[test]
    fn lines_are_read_as_they_are_sung() {
        let reader = Reader::new().unwrap();
        assert_eq!(reader.romaji("君は空へ").unwrap(), "kimi wa sora e");
        assert_eq!(reader.romaji("夢を見ていた").unwrap(), "yume o miteita");
        assert_eq!(reader.romaji("Hello 世界!").unwrap(), "Hello sekai!");
        assert_eq!(reader.romaji("Only English here").unwrap(), "");
        assert_eq!(
            kana_over(&reader, "夜空に輝く星"),
            [
                ("夜空".into(), "よぞら".into()),
                ("輝".into(), "かがや".into()),
                ("星".into(), "ほし".into())
            ]
        );
        // ranges are counted as Qt counts them, after an emoji too
        assert_eq!(kana_over(&reader, "🎵 夢"), [("夢".into(), "ゆめ".into())]);
    }
}
