// SPDX-License-Identifier: GPL-3.0-or-later

//! The likeliest times for lyrics that may each be sung in more ways than
//! one: a Viterbi search over a CTC trellis whose targets are a lattice, with
//! what the lyrics' own times say weighed in.

use crate::scores::{NOTHING, SPACE, Scores};

/// the most that is kept to find the way back by, in bytes
const MOST_CELLS: usize = 1 << 30;

/// where a line is expected
#[derive(Clone, Copy, Debug)]
pub struct Anchor {
    /// the frame
    pub at: f32,
    /// frames it may be away for nothing
    pub slack: f32,
    /// what each frame more costs, as a logarithm
    pub cost: f32,
    /// what it costs at most
    pub most: f32,
}

impl Anchor {
    fn cost(&self, frame: usize) -> f32 {
        (((frame as f32 - self.at).abs() - self.slack).max(0.0) * self.cost).min(self.most)
    }
}

/// letters in the order they may be sung in
#[derive(Debug, Default)]
pub struct Lattice {
    letters: Vec<u16>,
    /// the letters that may come before each: a range of `from`
    before: Vec<(usize, usize)>,
    from: Vec<u32>,
    /// whether it may be the very first
    opens: Vec<bool>,
    /// the line that begins with it
    line: Vec<Option<usize>>,
    /// the last letters of what was added last
    ends: Vec<u32>,
}

impl Lattice {
    pub fn len(&self) -> usize {
        self.letters.len()
    }

    /// adds what is sung next, as any one of `ways`; where each way's letters
    /// are. `line` is the line that begins here, if one does
    pub fn add(&mut self, ways: &[Vec<u16>], line: Option<usize>) -> Vec<std::ops::Range<usize>> {
        let first = self.letters.is_empty();
        let before = std::mem::take(&mut self.ends);
        let mut places = Vec::with_capacity(ways.len());
        for way in ways.iter().filter(|way| !way.is_empty()) {
            let start = self.letters.len();
            for (index, &letter) in way.iter().enumerate() {
                let from = self.from.len();
                if index == 0 {
                    self.from.extend_from_slice(&before);
                } else {
                    self.from.push((self.letters.len() - 1) as u32);
                }
                self.before.push((from, self.from.len()));
                self.letters.push(letter);
                self.opens.push(first && index == 0);
                self.line.push(line.filter(|_| index == 0));
            }
            self.ends.push((self.letters.len() - 1) as u32);
            places.push(start..self.letters.len());
        }
        if places.is_empty() {
            self.ends = before;
        }
        places
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum Unaligned {
    /// more sounds than there are frames to put them in, or none
    TooShort,
    /// more than can be held in memory
    TooLong,
}

/// the first frame of each letter, and the one after its last; none for those
/// of the ways not taken
pub type Spans = Vec<Option<(usize, usize)>>;

/// `anchors`, when given, has one for each line
pub fn align(
    scores: &Scores,
    lattice: &Lattice,
    anchors: Option<&[Anchor]>,
) -> Result<Spans, Unaligned> {
    const STAY: u8 = 0;
    const OPEN: u8 = 1;
    const SUNG: u8 = 0x80;
    let (frames, count) = (scores.frames(), lattice.len());
    if count == 0 || frames == 0 {
        return Err(Unaligned::TooShort);
    }
    if frames
        .checked_mul(count)
        .is_none_or(|cells| cells > MOST_CELLS)
    {
        return Err(Unaligned::TooLong);
    }
    let none = f32::NEG_INFINITY;
    // the likeliest way to be at each letter, or past it, by now
    let mut sung = vec![none; count];
    let mut past = vec![none; count];
    let mut before_all = 0.0;
    // how each was come by: for a letter, having stayed, or begun with it, or
    // which of those before it and whether straight from it; and, as the top
    // bit, whether what is past it was it just before
    let mut steps = vec![0u8; frames * count];
    for t in 0..frames {
        let frame = scores.frame(t);
        let quiet = frame[usize::from(NOTHING)].max(frame[usize::from(SPACE)]);
        let steps = &mut steps[t * count..(t + 1) * count];
        // from the last, so that what comes before is still of the frame before
        for k in (0..count).rev() {
            let letter = lattice.letters[k];
            let (mut best, mut step) = (none, STAY);
            let (first, end) = lattice.before[k];
            for (index, &from) in lattice.from[first..end].iter().enumerate() {
                let from = from as usize;
                let code = 2 + 2 * index as u8;
                if past[from] > best {
                    (best, step) = (past[from], code + 1);
                }
                // straight after another, if they can be told apart
                if sung[from] > best && lattice.letters[from] != letter {
                    (best, step) = (sung[from], code);
                }
            }
            if lattice.opens[k] && before_all > best {
                (best, step) = (before_all, OPEN);
            }
            if let (Some(line), Some(anchors)) = (lattice.line[k], anchors) {
                best -= anchors[line].cost(t);
            }
            if sung[k] >= best {
                (best, step) = (sung[k], STAY);
            }
            let left = sung[k] > past[k];
            past[k] = sung[k].max(past[k]) + quiet;
            sung[k] = best + frame[usize::from(letter)];
            steps[k] = step | if left { SUNG } else { 0 };
        }
        before_all += quiet;
    }

    let (mut at, mut singing, mut best) = (0, true, none);
    for &end in &lattice.ends {
        let end = end as usize;
        for (value, sings) in [(sung[end], true), (past[end], false)] {
            if value > best {
                (at, singing, best) = (end, sings, value);
            }
        }
    }
    if best == none {
        return Err(Unaligned::TooShort);
    }
    let mut spans: Spans = vec![None; count];
    for t in (0..frames).rev() {
        let step = steps[t * count + at];
        if !singing {
            singing = step & SUNG != 0;
            continue;
        }
        let span = spans[at].get_or_insert((t, t + 1));
        span.0 = t;
        match step & !SUNG {
            STAY => {}
            OPEN => break,
            code => {
                at = lattice.from[lattice.before[at].0 + usize::from(code / 2 - 1)] as usize;
                singing = code % 2 == 0;
            }
        }
    }
    Ok(spans)
}

/// how sure it is of a letter where it was put, 0 to 1: how likely it is
/// beside the likeliest there, at its best
pub fn confidence(scores: &Scores, letter: u16, span: (usize, usize)) -> f32 {
    (span.0..span.1)
        .map(|t| {
            let frame = scores.frame(t);
            // silence says nothing: between letters it always wins
            let rival = frame[usize::from(SPACE) + 1..]
                .iter()
                .copied()
                .fold(f32::NEG_INFINITY, f32::max);
            (frame[usize::from(letter)] - rival).exp()
        })
        .fold(0.0, f32::max)
}

impl Lattice {
    pub fn letter(&self, at: usize) -> u16 {
        self.letters[at]
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::scores::LETTERS;

    /// frames that are each surely one letter
    pub fn sure(sung: &[u16]) -> Scores {
        let mut scores = Scores::new(sung.len());
        for &letter in sung {
            let mut frame = vec![-12.0; LETTERS];
            frame[usize::from(letter)] = 0.0;
            scores.add(&frame, &[if letter == 0 { -9.0 } else { 9.0 }]);
        }
        scores.finish().unwrap()
    }

    fn lattice(parts: &[&[&[u16]]]) -> Lattice {
        let mut lattice = Lattice::default();
        for (line, ways) in parts.iter().enumerate() {
            let ways: Vec<Vec<u16>> = ways.iter().map(|way| way.to_vec()).collect();
            lattice.add(&ways, Some(line));
        }
        lattice
    }

    #[test]
    fn each_letter_is_found_where_it_is() {
        let scores = sure(&[0, 11, 11, 0, 12, 0, 0, 13, 13, 0]);
        assert_eq!(
            align(&scores, &lattice(&[&[&[11, 12, 13]]]), None).unwrap(),
            [Some((1, 3)), Some((4, 5)), Some((7, 9))]
        );
    }

    #[test]
    fn the_same_letter_twice_needs_a_gap() {
        assert_eq!(
            align(
                &sure(&[11, 11, 0, 11, 12]),
                &lattice(&[&[&[11, 11, 12]]]),
                None
            )
            .unwrap(),
            [Some((0, 2)), Some((3, 4)), Some((4, 5))]
        );
        assert_eq!(
            align(&sure(&[11, 11]), &lattice(&[&[&[11, 11]]]), None),
            Err(Unaligned::TooShort)
        );
        assert_eq!(
            align(&sure(&[11]), &Lattice::default(), None),
            Err(Unaligned::TooShort)
        );
    }

    #[test]
    fn the_way_it_is_sung_is_taken() {
        // the second of two ways, between what is only sung one way
        let parts: &[&[&[u16]]] = &[&[&[11]], &[&[20, 21], &[12, 13]], &[&[14]]];
        assert_eq!(
            align(&sure(&[11, 0, 12, 12, 13, 0, 14]), &lattice(parts), None).unwrap(),
            [
                Some((0, 1)),
                None,
                None,
                Some((2, 4)),
                Some((4, 5)),
                Some((6, 7))
            ]
        );
    }

    #[test]
    fn an_anchor_keeps_a_line_near_where_it_should_be() {
        // it is sung twice; alone, either will do
        let scores = sure(&[0, 11, 0, 0, 0, 0, 11, 0]);
        let near = |at: f32| {
            let anchor = Anchor {
                at,
                slack: 1.0,
                cost: 0.5,
                most: 5.0,
            };
            align(&scores, &lattice(&[&[&[11]]]), Some(&[anchor])).unwrap()[0].unwrap()
        };
        assert_eq!(near(1.0), (1, 2));
        assert_eq!(near(6.0), (6, 7));
        // but not where it isn't sung at all: it is worth more than is asked
        assert_eq!(near(3.0), (1, 2));
    }

    #[test]
    fn what_was_heard_is_surer_than_what_was_not() {
        let scores = sure(&[0, 11, 0, 12, 0]);
        assert!(confidence(&scores, 11, (1, 2)) > 0.95);
        assert!(confidence(&scores, 13, (1, 2)) < 0.05);
    }
}
