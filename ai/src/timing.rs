// SPDX-License-Identifier: GPL-3.0-or-later

//! When each word of a song's lyrics is sung, worked out from the song: a
//! speech model says which sounds each 20 ms holds, and the words are laid
//! along them.

use std::{path::Path, sync::Arc};

use rten::{Model, ModelOptions, RunOptions, ThreadPool};
use rten_tensor::NdTensor;
use rten_tensor::prelude::*;
use serde::{Deserialize, Serialize};
use unicode_normalization::UnicodeNormalization;

use crate::{
    ctc::{self, Scores, Unaligned},
    kana,
    reading::Reader,
};

/// what the models hear
pub const RATE: usize = 16_000;
const FRAME_MS: u32 = 20;
const STRIDE: usize = 320;
const FIELD: usize = 400;
/// heard this much at a time, with this much more at either side
const WINDOW: usize = 12 * RATE;
const CONTEXT: usize = RATE;
/// the longest song taken
pub const LONGEST: usize = 15 * 60 * RATE;

/// how far a line may be from where timed lyrics already have it
const LEEWAY_FRAMES: usize = 60;
/// timed lyrics that disagree by more than this are not trusted
const AGREEMENT_MS: f32 = 800.0;
/// a word is taken to be held until the next, for up to this long
const HELD_MS: u32 = 900;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Voice {
    /// Japanese HuBERT, over Japanese phonemes
    Hubert,
    /// Meta's MMS, over romanized text
    Mms,
}

const HUBERT: &str = "PAD UNK SOS EOS a i u e o I U k g s z t d n h b p m y r w f j v N cl sh ch ts ky gy hy by py my ny ry fy ty dy kw gw pau sil";
const MMS: &str = "PAD UNK SOS EOS a i e n o u t s r m k l d g h y b p w c v j z f ' q x";

impl Voice {
    fn labels(self) -> usize {
        match self {
            Self::Hubert => 48,
            Self::Mms => 31,
        }
    }

    fn label(self, sound: &str) -> Option<usize> {
        let sounds = match self {
            Self::Hubert => HUBERT,
            Self::Mms => MMS,
        };
        sounds
            .split(' ')
            .position(|known| known == sound)
            .filter(|&label| label >= 4)
    }

    /// the labels of one mora; `next` is the mora after it
    fn mora(self, mora: &kana::Mora, next: Option<&kana::Mora>) -> Vec<usize> {
        match self {
            Self::Hubert => [mora.onset, mora.vowel]
                .iter()
                .filter_map(|sound| self.label(sound))
                .collect(),
            Self::Mms => {
                let spelled = if mora.is_geminate() {
                    match next.and_then(|next| next.onset.chars().next()) {
                        Some('c') => "t".to_owned(),
                        Some(first) => first.to_string(),
                        None => String::new(),
                    }
                } else if mora.is_nasal() {
                    "n".to_owned()
                } else {
                    format!("{}{}", mora.onset, mora.vowel)
                };
                self.letters(&spelled)
            }
        }
    }

    /// the labels of a word in Latin letters
    fn letters(self, word: &str) -> Vec<usize> {
        let plain: String = word
            .nfkd()
            .filter(|c| c.is_ascii_alphabetic() || matches!(c, '\'' | '’'))
            .collect();
        let plain = plain.to_ascii_lowercase().replace('’', "'");
        match self {
            Self::Mms => plain
                .chars()
                .filter_map(|c| self.label(c.encode_utf8(&mut [0; 4])))
                .collect(),
            Self::Hubert => english(&plain)
                .iter()
                .filter_map(|sound| self.label(sound))
                .collect(),
        }
    }
}

/// roughly the Japanese sounds nearest an English word, letter by letter:
/// enough to place it among words that are known better
fn english(word: &str) -> Vec<&'static str> {
    let letters: Vec<char> = word.chars().filter(|c| *c != '\'').collect();
    let mut sounds = Vec::new();
    let mut at = 0;
    while at < letters.len() {
        let pair = letters.get(at + 1).copied();
        let (taken, said): (usize, &[&'static str]) = match (letters[at], pair) {
            ('s', Some('h')) => (2, &["sh"]),
            ('c', Some('h')) => (2, &["ch"]),
            ('t', Some('h')) => (2, &["z"]),
            ('p', Some('h')) => (2, &["f"]),
            ('c', Some('k')) => (2, &["k"]),
            ('w', Some('h')) => (2, &["w"]),
            ('n', Some('g')) => (2, &["N"]),
            ('g', Some('h')) => (2, &[]),
            ('e', Some('e' | 'a')) => (2, &["i"]),
            ('o', Some('o')) => (2, &["u"]),
            ('o', Some('u' | 'w')) => (2, &["a", "u"]),
            ('a', Some('i' | 'y')) => (2, &["e", "i"]),
            ('l', Some('l')) => (2, &["r"]),
            // a last e is seldom said
            ('e', None) if letters.len() > 2 => (1, &[]),
            ('i', Some(_)) if at + 3 == letters.len() && letters[at + 2] == 'e' => (1, &["a", "i"]),
            ('y', None) if letters.len() <= 3 => (1, &["a", "i"]),
            ('y', None) => (1, &["i"]),
            ('a', _) => (1, &["a"]),
            ('b', _) => (1, &["b"]),
            ('c', Some('e' | 'i' | 'y')) => (1, &["s"]),
            ('c' | 'k' | 'q', _) => (1, &["k"]),
            ('d', _) => (1, &["d"]),
            ('e', _) => (1, &["e"]),
            ('f', _) => (1, &["f"]),
            ('g', _) => (1, &["g"]),
            ('h', _) => (1, &["h"]),
            ('i', _) => (1, &["i"]),
            ('j', _) => (1, &["j"]),
            ('l' | 'r', _) => (1, &["r"]),
            ('m', _) => (1, &["m"]),
            ('n', _) => (1, &["n"]),
            ('o', _) => (1, &["o"]),
            ('p', _) => (1, &["p"]),
            ('s', _) => (1, &["s"]),
            ('t', _) => (1, &["t"]),
            ('u', _) => (1, &["a"]),
            ('v', _) => (1, &["v"]),
            ('w', _) => (1, &["w"]),
            ('x', _) => (1, &["k", "s"]),
            ('y', _) => (1, &["y"]),
            ('z', _) => (1, &["z"]),
            _ => (1, &[]),
        };
        sounds.extend_from_slice(said);
        at += taken;
    }
    sounds
}

/// a stretch of a line and the labels it is heard as
#[derive(Debug, PartialEq, Eq)]
struct Piece {
    /// in UTF-16 units, as Qt counts
    at: usize,
    length: usize,
    labels: Vec<usize>,
}

/// a line in the pieces it can be timed by: words, and a word in kana by its morae
fn pieces(reader: &Reader, voice: Voice, line: &str) -> Result<Vec<Piece>, String> {
    let words = reader.words(line)?;
    let utf16 = |from: usize, to: usize| line[from..to].encode_utf16().count();
    let sounds: Vec<Vec<kana::Mora>> = words.iter().map(|word| kana::morae(&word.sound)).collect();
    let mut found: Vec<Piece> = Vec::new();
    for (index, word) in words.iter().enumerate() {
        let text = &line[word.start..word.end];
        let at = utf16(0, word.start);
        let said = &sounds[index];
        // っ at the end of 歌っ is said as the て after it
        let after = words
            .get(index + 1)
            .filter(|next| next.start == word.end)
            .and_then(|_| sounds[index + 1].first());
        if said.is_empty() {
            found.push(Piece {
                at,
                length: utf16(word.start, word.end),
                labels: voice.letters(text),
            });
            continue;
        }
        let labels = |mora: usize| voice.mora(&said[mora], said.get(mora + 1).or(after));
        let written: usize = said.iter().map(|mora| mora.kana.chars().count()).sum();
        if text.chars().all(kana::is_kana) && written == text.chars().count() {
            let mut at = at;
            for (mora, part) in said.iter().enumerate() {
                let length = part.kana.encode_utf16().count();
                found.push(Piece {
                    at,
                    length,
                    labels: labels(mora),
                });
                at += length;
            }
        } else {
            found.push(Piece {
                at,
                length: utf16(word.start, word.end),
                labels: (0..said.len()).flat_map(labels).collect(),
            });
        }
    }
    // what makes no sound of its own goes with the piece before
    let mut merged: Vec<Piece> = Vec::new();
    for piece in found {
        match merged.last_mut() {
            Some(last) if piece.labels.is_empty() => {
                last.length = piece.at + piece.length - last.at
            }
            _ if piece.labels.is_empty() => {}
            _ => merged.push(piece),
        }
    }
    Ok(merged)
}

#[derive(Debug, Serialize, PartialEq)]
pub struct TimedWord {
    pub at: usize,
    pub length: usize,
    pub start: u32,
    pub end: u32,
}

#[derive(Debug, Serialize, PartialEq)]
pub struct TimedLine {
    pub start: u32,
    pub end: u32,
    /// 0 to 1; 0 too for a line with nothing to hear
    pub confidence: f32,
    pub words: Vec<TimedWord>,
}

#[derive(Debug, Serialize)]
pub struct Timed {
    pub lines: Vec<TimedLine>,
    pub confidence: f32,
    /// how far the song is from the times the lyrics came with
    #[serde(skip_serializing_if = "Option::is_none")]
    pub offset: Option<i32>,
    /// whether those times were kept to
    pub anchored: bool,
}

/// what the song holds, frame by frame
pub fn listen(
    model: &Path,
    voice: Voice,
    pcm: &[f32],
    threads: usize,
    mut progress: impl FnMut(f32),
) -> Result<Scores, String> {
    if pcm.len() > LONGEST {
        return Err("too-long".into());
    }
    if pcm.len() < RATE {
        return Err("too-short".into());
    }
    // SAFETY: the model is a file of the app's own, checked when it was
    // downloaded and not written to since
    let model: Model = unsafe { ModelOptions::with_all_ops().load_mmap(model) }
        .map_err(|error| format!("model: {error}"))?;
    let input = model
        .node_id("input_values")
        .map_err(|error| format!("model: {error}"))?;
    let mask = model.node_id("attention_mask").ok();
    let output = model
        .node_id("logits")
        .map_err(|error| format!("model: {error}"))?;
    let pool = Arc::new(ThreadPool::with_num_threads(threads));
    let labels = voice.labels();
    let mut values = Vec::with_capacity((pcm.len() / STRIDE + 1) * labels);
    for start in (0..pcm.len()).step_by(WINDOW) {
        let from = start.saturating_sub(CONTEXT);
        let middle = (start + WINDOW).min(pcm.len());
        let to = (middle + CONTEXT).min(pcm.len());
        let mut clip = pcm[from..to].to_vec();
        if clip.len() < FIELD {
            break;
        }
        if voice == Voice::Mms {
            let mean = clip.iter().sum::<f32>() / clip.len() as f32;
            let spread =
                clip.iter().map(|value| (value - mean).powi(2)).sum::<f32>() / clip.len() as f32;
            let scale = (spread + 1e-7).sqrt();
            clip.iter_mut()
                .for_each(|value| *value = (*value - mean) / scale);
        }
        let length = clip.len();
        let mut inputs = vec![(input, NdTensor::from_data([1, length], clip).into())];
        if let Some(mask) = mask {
            inputs.push((mask, NdTensor::<i32, 2>::full([1, length], 1).into()));
        }
        let mut options = RunOptions::default();
        options.thread_pool = Some(Arc::clone(&pool));
        let [logits] = model
            .run_n(inputs, [output], Some(options))
            .map_err(|error| format!("model: {error}"))?;
        let logits: NdTensor<f32, 3> = logits
            .try_into()
            .map_err(|_| "model: not the output expected".to_owned())?;
        let frames = (length - FIELD) / STRIDE + 1;
        if logits.shape() != [1, frames, labels] {
            return Err(format!("model: an output of {:?}", logits.shape()));
        }
        let left = (start - from) / STRIDE;
        let right = if middle == pcm.len() {
            frames
        } else {
            (middle - from) / STRIDE
        };
        let data = logits.to_vec();
        values.extend_from_slice(&data[left.min(frames) * labels..right.min(frames) * labels]);
        progress(middle as f32 / pcm.len() as f32);
    }
    if values.iter().any(|value| !value.is_finite()) {
        return Err("model: not a number".into());
    }
    let mut scores = Scores { labels, values };
    scores.normalize();
    Ok(scores)
}

/// lays `lines` along what was heard. `known` has when each line starts where
/// the lyrics already say so, in milliseconds.
pub fn lay(
    reader: &Reader,
    voice: Voice,
    scores: &Scores,
    lines: &[String],
    known: Option<&[u32]>,
) -> Result<Timed, String> {
    let lines: Vec<Vec<Piece>> = lines
        .iter()
        .map(|line| pieces(reader, voice, line))
        .collect::<Result<_, _>>()?;
    let target: Vec<usize> = lines
        .iter()
        .flatten()
        .flat_map(|piece| piece.labels.iter().copied())
        .collect();
    let describe = |error: Unaligned| match error {
        Unaligned::TooShort if target.is_empty() => "no-words".to_owned(),
        Unaligned::TooShort => "too-many-words".to_owned(),
        Unaligned::TooLong => "too-long".to_owned(),
        Unaligned::NoPath => "no-path".to_owned(),
    };
    let free = ctc::align(scores, &target, None).map_err(describe)?;
    // where each line's labels are in the target
    let mut spans = Vec::with_capacity(lines.len());
    let mut at = 0;
    for line in &lines {
        let length: usize = line.iter().map(|piece| piece.labels.len()).sum();
        spans.push(at..at + length);
        at += length;
    }

    let mut bounds = free;
    let mut offset = None;
    let mut anchored = false;
    if let Some(known) = known.filter(|known| known.len() == lines.len()) {
        let mut apart: Vec<f32> = spans
            .iter()
            .zip(known)
            .filter(|(span, _)| !span.is_empty())
            .map(|(span, &known)| (bounds[span.start].0 as f32) * FRAME_MS as f32 - known as f32)
            .collect();
        let middle = median(&mut apart);
        let mut strays: Vec<f32> = apart.iter().map(|value| (value - middle).abs()).collect();
        let spread = median(&mut strays);
        if spread <= AGREEMENT_MS {
            offset = Some(middle.round() as i32);
            let frame = |known: u32| ((known as f32 + middle).max(0.0) / FRAME_MS as f32) as usize;
            let last = scores.frames() - 1;
            let mut windows = Vec::with_capacity(target.len());
            for (index, span) in spans.iter().enumerate() {
                let opens = frame(known[index]).saturating_sub(LEEWAY_FRAMES).min(last);
                let closes = known
                    .get(index + 1)
                    .map_or(last, |&next| (frame(next) + LEEWAY_FRAMES).min(last));
                windows.extend(span.clone().map(|_| (opens, closes.max(opens))));
            }
            // neither edge goes back, whatever order the times came in
            let mut latest = 0;
            for window in &mut windows {
                latest = latest.max(window.0);
                window.0 = latest;
            }
            let mut earliest = last;
            for window in windows.iter_mut().rev() {
                earliest = earliest.min(window.1);
                window.1 = earliest;
            }
            if let Ok(kept) = ctc::align(scores, &target, Some(&windows)) {
                bounds = kept;
                anchored = true;
            }
        }
    }

    let length_ms = scores.frames() as u32 * FRAME_MS;
    let mut timed: Vec<TimedLine> = Vec::with_capacity(lines.len());
    let mut sure = Vec::new();
    for (line, span) in lines.iter().zip(&spans) {
        let mut words = Vec::with_capacity(line.len());
        let mut at = span.start;
        for piece in line {
            let part = &bounds[at..at + piece.labels.len()];
            words.push(TimedWord {
                at: piece.at,
                length: piece.length,
                start: part[0].0 as u32 * FRAME_MS,
                end: part[part.len() - 1].1 as u32 * FRAME_MS,
            });
            at += piece.labels.len();
        }
        let confidence = ctc::confidence(scores, &target[span.clone()], &bounds[span.clone()]);
        if !span.is_empty() {
            sure.push(confidence);
        }
        timed.push(TimedLine {
            start: words.first().map_or(0, |word| word.start),
            end: words.last().map_or(0, |word| word.end),
            confidence,
            words,
        });
    }
    hold(&mut timed, length_ms);
    let confidence = if sure.is_empty() {
        0.0
    } else {
        sure.iter().sum::<f32>() / sure.len() as f32
    };
    Ok(Timed {
        lines: timed,
        confidence,
        offset,
        anchored,
    })
}

/// the model marks where sounds begin, so each word is held until the next
/// does; and a line with nothing to hear takes the time between its neighbours
fn hold(lines: &mut [TimedLine], length_ms: u32) {
    let mut next_start = length_ms;
    for line in lines.iter_mut().rev() {
        if line.words.is_empty() {
            line.end = next_start;
            line.start = next_start;
            continue;
        }
        let mut until = next_start;
        for word in line.words.iter_mut().rev() {
            word.end = word
                .end
                .max(until.min(word.end + HELD_MS))
                .min(until.max(word.start));
            until = word.start;
        }
        line.end = line.words.last().map_or(line.end, |word| word.end);
        next_start = line.start;
    }
    let mut last_end = 0;
    for line in lines.iter_mut() {
        if line.words.is_empty() {
            line.start = last_end.min(line.end);
        }
        last_end = line.end.max(last_end);
    }
}

fn median(values: &mut [f32]) -> f32 {
    if values.is_empty() {
        return 0.0;
    }
    values.sort_by(f32::total_cmp);
    values[values.len() / 2]
}

#[cfg(test)]
mod tests {
    use super::*;

    /// what would be heard if each label were sung for five frames, with
    /// as many silent between, from `lead` frames in
    fn sung(voice: Voice, labels: &[usize], lead: usize) -> Scores {
        let count = voice.labels();
        let mut values = Vec::new();
        let mut push = |label: usize| {
            let mut frame = vec![-12.0; count];
            frame[label] = 0.0;
            values.extend(frame);
        };
        (0..lead).for_each(|_| push(0));
        for &label in labels {
            (0..5).for_each(|_| push(label));
            (0..5).for_each(|_| push(0));
        }
        Scores {
            labels: count,
            values,
        }
    }

    fn labels(reader: &Reader, voice: Voice, lines: &[String]) -> Vec<usize> {
        lines
            .iter()
            .flat_map(|line| pieces(reader, voice, line).unwrap())
            .flat_map(|piece| piece.labels)
            .collect()
    }

    #[test]
    fn a_line_is_split_where_it_can_be_timed() {
        let reader = Reader::new().unwrap();
        let spans = |line: &str| {
            pieces(&reader, Voice::Hubert, line)
                .unwrap()
                .iter()
                .map(|piece| (piece.at, piece.length))
                .collect::<Vec<_>>()
        };
        // 君 whole, then は; the space and the heart belong to nobody
        assert_eq!(spans("君は"), [(0, 1), (1, 1)]);
        assert_eq!(spans("Love ♥ きみ"), [(0, 4), (7, 1), (8, 1)]);
        assert_eq!(spans("♪"), []);
        // every sound is one the model knows
        for voice in [Voice::Hubert, Voice::Mms] {
            assert!(
                pieces(&reader, voice, "きゃっきゃ 2026 ファイト")
                    .unwrap()
                    .iter()
                    .all(|piece| !piece.labels.is_empty())
            );
        }
    }

    #[test]
    fn words_are_found_where_they_are_sung() {
        let reader = Reader::new().unwrap();
        let lines = vec!["君の夢".to_owned(), "♪".to_owned(), "そら".to_owned()];
        let scores = sung(Voice::Hubert, &labels(&reader, Voice::Hubert, &lines), 50);
        let timed = lay(&reader, Voice::Hubert, &scores, &lines, None).unwrap();
        assert_eq!(timed.lines[0].start, 1_000);
        // き み の: six sounds of 200 ms each before ゆめ
        assert_eq!(timed.lines[0].words[2].start, 1_000 + 6 * 200);
        assert_eq!(timed.lines[2].start, 1_000 + 10 * 200);
        assert!(
            timed.lines[1].start >= timed.lines[0].end
                && timed.lines[1].end <= timed.lines[2].start
        );
        assert!(timed.confidence > 0.9);
        // a word is held until the next
        assert_eq!(timed.lines[0].words[0].end, timed.lines[0].words[1].start);
    }

    #[test]
    fn lyrics_that_are_all_late_say_by_how_much() {
        let reader = Reader::new().unwrap();
        let lines = vec!["そら".to_owned(), "うみ".to_owned(), "ほし".to_owned()];
        let scores = sung(Voice::Mms, &labels(&reader, Voice::Mms, &lines), 100);
        let free = lay(&reader, Voice::Mms, &scores, &lines, None).unwrap();
        let known: Vec<u32> = free.lines.iter().map(|line| line.start - 640).collect();
        let timed = lay(&reader, Voice::Mms, &scores, &lines, Some(&known)).unwrap();
        assert_eq!(timed.offset, Some(640));
        assert!(timed.anchored);
        assert_eq!(timed.lines, free.lines);
        // times that have nothing to do with the song are not kept to
        let wild = lay(
            &reader,
            Voice::Mms,
            &scores,
            &lines,
            Some(&[0, 60_000, 200_000]),
        )
        .unwrap();
        assert!(!wild.anchored);
    }
}
