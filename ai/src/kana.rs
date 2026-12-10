// SPDX-License-Identifier: GPL-3.0-or-later

//! Kana to the sounds they stand for: one entry per mora, as an onset and a
//! vowel in Hepburn romaji, which is also how the timing models spell them.

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mora {
    /// the kana it is written with
    pub kana: String,
    /// "k", "sh", "ky" … or nothing
    pub onset: &'static str,
    /// "a", "i", "u", "e", "o", or "N" and "cl" for ん and っ
    pub vowel: &'static str,
}

impl Mora {
    pub fn is_geminate(&self) -> bool {
        self.vowel == "cl"
    }

    pub fn is_nasal(&self) -> bool {
        self.vowel == "N"
    }
}

/// katakana as hiragana; anything else as it was
pub fn hiragana(c: char) -> char {
    match c {
        'ァ'..='ヶ' => char::from_u32(c as u32 - 0x60).unwrap_or(c),
        'ヽ' => 'ゝ',
        'ヾ' => 'ゞ',
        _ => c,
    }
}

pub fn to_hiragana(text: &str) -> String {
    text.chars().map(hiragana).collect()
}

pub fn is_kana(c: char) -> bool {
    matches!(c, 'ぁ'..='ゖ' | 'ァ'..='ヺ' | 'ー')
}

pub fn is_kanji(c: char) -> bool {
    matches!(c, '\u{3400}'..='\u{4dbf}' | '\u{4e00}'..='\u{9fff}' | '\u{f900}'..='\u{faff}' | '\u{20000}'..='\u{323af}' | '々' | '〆' | 'ヶ' | 'ヵ')
}

pub fn is_japanese(c: char) -> bool {
    is_kana(c) || is_kanji(c)
}

fn plain(c: char) -> Option<(&'static str, &'static str)> {
    Some(match c {
        'あ' | 'ぁ' => ("", "a"),
        'い' | 'ぃ' | 'ゐ' => ("", "i"),
        'う' | 'ぅ' => ("", "u"),
        'え' | 'ぇ' | 'ゑ' => ("", "e"),
        'お' | 'ぉ' | 'を' => ("", "o"),
        'か' | 'ゕ' => ("k", "a"),
        'き' => ("k", "i"),
        'く' => ("k", "u"),
        'け' | 'ゖ' => ("k", "e"),
        'こ' => ("k", "o"),
        'が' => ("g", "a"),
        'ぎ' => ("g", "i"),
        'ぐ' => ("g", "u"),
        'げ' => ("g", "e"),
        'ご' => ("g", "o"),
        'さ' => ("s", "a"),
        'し' => ("sh", "i"),
        'す' => ("s", "u"),
        'せ' => ("s", "e"),
        'そ' => ("s", "o"),
        'ざ' => ("z", "a"),
        'じ' | 'ぢ' => ("j", "i"),
        'ず' | 'づ' => ("z", "u"),
        'ぜ' => ("z", "e"),
        'ぞ' => ("z", "o"),
        'た' => ("t", "a"),
        'ち' => ("ch", "i"),
        'つ' => ("ts", "u"),
        'て' => ("t", "e"),
        'と' => ("t", "o"),
        'だ' => ("d", "a"),
        'で' => ("d", "e"),
        'ど' => ("d", "o"),
        'な' => ("n", "a"),
        'に' => ("n", "i"),
        'ぬ' => ("n", "u"),
        'ね' => ("n", "e"),
        'の' => ("n", "o"),
        'は' => ("h", "a"),
        'ひ' => ("h", "i"),
        'ふ' => ("f", "u"),
        'へ' => ("h", "e"),
        'ほ' => ("h", "o"),
        'ば' => ("b", "a"),
        'び' => ("b", "i"),
        'ぶ' => ("b", "u"),
        'べ' => ("b", "e"),
        'ぼ' => ("b", "o"),
        'ぱ' => ("p", "a"),
        'ぴ' => ("p", "i"),
        'ぷ' => ("p", "u"),
        'ぺ' => ("p", "e"),
        'ぽ' => ("p", "o"),
        'ま' => ("m", "a"),
        'み' => ("m", "i"),
        'む' => ("m", "u"),
        'め' => ("m", "e"),
        'も' => ("m", "o"),
        'や' | 'ゃ' => ("y", "a"),
        'ゆ' | 'ゅ' => ("y", "u"),
        'よ' | 'ょ' => ("y", "o"),
        'ら' => ("r", "a"),
        'り' => ("r", "i"),
        'る' => ("r", "u"),
        'れ' => ("r", "e"),
        'ろ' => ("r", "o"),
        'わ' | 'ゎ' => ("w", "a"),
        'ゔ' => ("v", "u"),
        'ん' => ("", "N"),
        'っ' => ("", "cl"),
        _ => return None,
    })
}

/// the onset き, し and the rest take before a small ゃ, ゅ or ょ
fn palatal(onset: &str) -> Option<&'static str> {
    Some(match onset {
        "k" => "ky",
        "g" => "gy",
        "sh" => "sh",
        "j" => "j",
        "ch" => "ch",
        "n" => "ny",
        "h" => "hy",
        "b" => "by",
        "p" => "py",
        "m" => "my",
        "r" => "ry",
        "t" => "ty",
        "d" => "dy",
        "f" => "fy",
        "v" => "v",
        _ => return None,
    })
}

/// the onset a kana takes before a small vowel of another sound: ふぁ, てぃ
fn foreign(base: char, vowel: &str) -> Option<&'static str> {
    Some(match (base, vowel) {
        ('う', "i" | "e" | "o") => "w",
        ('い', "e") => "y",
        ('ふ', "a" | "i" | "e" | "o") => "f",
        ('ゔ', "a" | "i" | "e" | "o") => "v",
        ('つ', "a" | "i" | "e" | "o") => "ts",
        ('て', "i") | ('と', "u") => "t",
        ('で', "i") | ('ど', "u") => "d",
        ('し', "e") => "sh",
        ('ち', "e") => "ch",
        ('じ' | 'ぢ', "e") => "j",
        ('す', "i") => "s",
        ('ず', "i") => "z",
        ('く', "a" | "i" | "e" | "o") => "kw",
        ('ぐ', "a" | "i" | "e" | "o") => "gw",
        _ => return None,
    })
}

/// the morae of a kana string; anything that is not kana is passed over
pub fn morae(text: &str) -> Vec<Mora> {
    let mut found: Vec<Mora> = Vec::new();
    // the last kana written, in hiragana, when a small one may join it
    let mut base = '\0';
    for written in text.chars() {
        let c = hiragana(written);
        let last = found.last_mut();
        if let (Some(last), 'ゃ' | 'ゅ' | 'ょ') = (last, c)
            && let Some(onset) = palatal(last.onset)
            && matches!(last.vowel, "i" | "e" | "u")
            && base != '\0'
        {
            last.onset = onset;
            last.vowel = plain(c).map_or("a", |(_, vowel)| vowel);
            last.kana.push(written);
            base = '\0';
            continue;
        }
        if let Some(last) = found.last_mut()
            && matches!(c, 'ぁ' | 'ぃ' | 'ぅ' | 'ぇ' | 'ぉ')
            && let Some((_, vowel)) = plain(c)
            && let Some(onset) = foreign(base, vowel)
        {
            last.onset = onset;
            last.vowel = vowel;
            last.kana.push(written);
            base = '\0';
            continue;
        }
        if c == 'ー' {
            // a held vowel; a held ん or っ says nothing more
            let held = found.last().map(|last| last.vowel);
            if let Some(vowel @ ("a" | "i" | "u" | "e" | "o")) = held {
                found.push(Mora {
                    kana: written.to_string(),
                    onset: "",
                    vowel,
                });
            } else if let Some(last) = found.last_mut() {
                last.kana.push(written);
            }
            base = '\0';
            continue;
        }
        if let Some((onset, vowel)) = plain(c) {
            found.push(Mora {
                kana: written.to_string(),
                onset,
                vowel,
            });
            base = c;
        } else {
            base = '\0';
        }
    }
    found
}

/// Hepburn romaji of a run of morae: っ doubles what follows, and ん is n
pub fn romaji(morae: &[Mora]) -> String {
    let mut text = String::new();
    for (index, mora) in morae.iter().enumerate() {
        if mora.is_geminate() {
            if let Some(next) = morae.get(index + 1) {
                match next.onset.chars().next() {
                    Some('c') => text.push('t'),
                    Some(first) => text.push(first),
                    None => {}
                }
            }
        } else if mora.is_nasal() {
            text.push('n');
            if morae.get(index + 1).is_some_and(|next| {
                next.onset.is_empty() && !next.is_geminate() && !next.is_nasal()
                    || next.onset == "y"
            }) {
                text.push('\'');
            }
        } else {
            text.push_str(mora.onset);
            text.push_str(mora.vowel);
        }
    }
    text
}

/// how a whole number is read in Japanese, in hiragana
pub fn number(digits: &str) -> String {
    const ONES: [&str; 10] = [
        "ぜろ",
        "いち",
        "に",
        "さん",
        "よん",
        "ご",
        "ろく",
        "なな",
        "はち",
        "きゅう",
    ];
    let trimmed = digits.trim_start_matches('0');
    if trimmed.len() > 8 || digits.starts_with('0') && digits.len() > 1 {
        return digits
            .bytes()
            .filter_map(|b| ONES.get(usize::from(b.wrapping_sub(b'0'))))
            .copied()
            .collect();
    }
    if trimmed.is_empty() {
        return ONES[0].to_owned();
    }
    let below_ten_thousand = |value: u32| {
        let mut text = String::new();
        match value / 1000 {
            0 => {}
            1 => text.push_str("せん"),
            3 => text.push_str("さんぜん"),
            8 => text.push_str("はっせん"),
            n => {
                text.push_str(ONES[n as usize]);
                text.push_str("せん");
            }
        }
        match value / 100 % 10 {
            0 => {}
            1 => text.push_str("ひゃく"),
            3 => text.push_str("さんびゃく"),
            6 => text.push_str("ろっぴゃく"),
            8 => text.push_str("はっぴゃく"),
            n => {
                text.push_str(ONES[n as usize]);
                text.push_str("ひゃく");
            }
        }
        match value / 10 % 10 {
            0 => {}
            1 => text.push_str("じゅう"),
            n => {
                text.push_str(ONES[n as usize]);
                text.push_str("じゅう");
            }
        }
        if !value.is_multiple_of(10) {
            text.push_str(ONES[(value % 10) as usize]);
        }
        text
    };
    let value: u32 = trimmed.parse().unwrap_or(0);
    let mut text = String::new();
    if value >= 10_000 {
        text.push_str(&below_ten_thousand(value / 10_000));
        text.push_str("まん");
    }
    text.push_str(&below_ten_thousand(value % 10_000));
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spelled(kana: &str) -> String {
        romaji(&morae(kana))
    }

    #[test]
    fn kana_are_spelled_as_they_sound() {
        assert_eq!(spelled("きょうのうた"), "kyounouta");
        assert_eq!(spelled("がっこう"), "gakkou");
        assert_eq!(spelled("マッチ"), "matchi");
        assert_eq!(spelled("ファイティング"), "faitingu");
        assert_eq!(spelled("こんや"), "kon'ya");
        assert_eq!(spelled("ラブソング"), "rabusongu");
        assert_eq!(spelled("ウィンター"), "wintaa");
        assert_eq!(spelled("ねぇ"), "nee");
        assert_eq!(spelled("ジェラシー"), "jerashii");
        assert_eq!(spelled("ヴァイオリン"), "vaiorin");
    }

    #[test]
    fn small_kana_join_the_one_before() {
        let parts: Vec<_> = morae("しゅっぱつ")
            .into_iter()
            .map(|mora| mora.kana)
            .collect();
        assert_eq!(parts, ["しゅ", "っ", "ぱ", "つ"]);
        // a small vowel drawn out is a mora of its own
        assert_eq!(morae("なぁ").len(), 2);
    }

    #[test]
    fn numbers_are_read() {
        assert_eq!(number("0"), "ぜろ");
        assert_eq!(number("24"), "にじゅうよん");
        assert_eq!(number("365"), "さんびゃくろくじゅうご");
        assert_eq!(number("2026"), "にせんにじゅうろく");
        assert_eq!(number("10000"), "いちまん");
        assert_eq!(number("007"), "ぜろぜろなな");
    }
}
