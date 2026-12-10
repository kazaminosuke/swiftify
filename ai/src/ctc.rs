// SPDX-License-Identifier: GPL-3.0-or-later

//! The likeliest times for a known sequence of sounds, from how likely each
//! sound is in each frame: a Viterbi search over a CTC trellis.

/// what a frame is of when it is none of the sounds
pub const BLANK: usize = 0;
/// the most states kept, four to a byte
const MOST_CELLS: usize = 1 << 31;

/// how likely each label is, frame by frame, as natural logarithms
pub struct Scores {
    pub labels: usize,
    pub values: Vec<f32>,
}

impl Scores {
    pub fn frames(&self) -> usize {
        self.values.len() / self.labels.max(1)
    }

    pub fn frame(&self, index: usize) -> &[f32] {
        &self.values[index * self.labels..(index + 1) * self.labels]
    }

    /// raw scores as logarithms of probabilities
    pub fn normalize(&mut self) {
        for frame in self.values.chunks_exact_mut(self.labels) {
            let most = frame.iter().copied().fold(f32::NEG_INFINITY, f32::max);
            let total: f32 = frame.iter().map(|value| (value - most).exp()).sum();
            let log = most + total.ln();
            frame.iter_mut().for_each(|value| *value -= log);
        }
    }
}

/// the frames each target label takes, as start and end
pub type Bounds = Vec<(usize, usize)>;

#[derive(Debug, PartialEq, Eq)]
pub enum Unaligned {
    /// more sounds than there are frames to put them in
    TooShort,
    /// more than can be held in memory
    TooLong,
    /// no way through, within the windows given
    NoPath,
}

/// `windows`, when given, has the first and last frame each target may take,
/// neither ever going back
pub fn align(
    scores: &Scores,
    target: &[usize],
    windows: Option<&[(usize, usize)]>,
) -> Result<Bounds, Unaligned> {
    let frames = scores.frames();
    let repeats = target.windows(2).filter(|pair| pair[0] == pair[1]).count();
    if target.is_empty() || target.len() + repeats > frames {
        return Err(Unaligned::TooShort);
    }
    let states = 2 * target.len() + 1;
    let label = |state: usize| {
        if state % 2 == 1 {
            target[state / 2]
        } else {
            BLANK
        }
    };
    // the states worth looking at in each frame: those reachable from the
    // start, that can still reach the end, and within their windows
    let mut first_state = vec![0usize; frames];
    let mut last_state = vec![states - 1; frames];
    for (t, (first, last)) in first_state.iter_mut().zip(&mut last_state).enumerate() {
        *last = (*last).min(2 * t + 1);
        *first = (*first).max(states.saturating_sub(2 * (frames - t)));
    }
    if let Some(windows) = windows {
        let mut closed = 0;
        let mut opened = 0;
        for t in 0..frames {
            // every target whose window has passed must be behind
            while closed < target.len() && windows[closed].1 < t {
                closed += 1;
            }
            while opened < target.len() && windows[opened].0 <= t {
                opened += 1;
            }
            first_state[t] = first_state[t].max(2 * closed);
            last_state[t] = last_state[t].min(2 * opened);
        }
    }
    let mut offsets = Vec::with_capacity(frames + 1);
    let mut cells = 0usize;
    for t in 0..frames {
        if first_state[t] > last_state[t] {
            return Err(Unaligned::NoPath);
        }
        offsets.push(cells);
        cells += last_state[t] - first_state[t] + 1;
    }
    if cells > MOST_CELLS {
        return Err(Unaligned::TooLong);
    }
    // how many states each was reached by stepping over, two bits apiece
    let mut steps = vec![0u8; cells.div_ceil(4)];
    let mut before = vec![f32::NEG_INFINITY; states];
    let mut now = vec![f32::NEG_INFINITY; states];
    let mut range = (0, 0);
    for t in 0..frames {
        let frame = scores.frame(t);
        let (first, last) = (first_state[t], last_state[t]);
        for state in first..=last {
            let (mut best, mut step) = if t == 0 {
                (if state <= 1 { 0.0 } else { f32::NEG_INFINITY }, 0u8)
            } else {
                let reach = |state: usize| {
                    if state >= range.0 && state <= range.1 {
                        before[state]
                    } else {
                        f32::NEG_INFINITY
                    }
                };
                let mut best = reach(state);
                let mut step = 0u8;
                if state >= 1 && reach(state - 1) > best {
                    best = reach(state - 1);
                    step = 1;
                }
                // one sound straight after another, if they can be told apart
                if state >= 2
                    && state % 2 == 1
                    && target[state / 2] != target[state / 2 - 1]
                    && reach(state - 2) > best
                {
                    best = reach(state - 2);
                    step = 2;
                }
                (best, step)
            };
            if t == 0 && state == 1 {
                step = 1;
            }
            best += frame[label(state)];
            now[state] = best;
            let cell = offsets[t] + state - first;
            steps[cell / 4] |= step << (2 * (cell % 4));
        }
        std::mem::swap(&mut before, &mut now);
        range = (first, last);
    }

    let reach = |state: usize| {
        if state >= range.0 && state <= range.1 {
            before[state]
        } else {
            f32::NEG_INFINITY
        }
    };
    let mut state = if reach(states - 1) >= reach(states - 2) {
        states - 1
    } else {
        states - 2
    };
    if !reach(state).is_finite() {
        return Err(Unaligned::NoPath);
    }
    let mut bounds = vec![(frames, 0); target.len()];
    for t in (0..frames).rev() {
        if state % 2 == 1 {
            let bound: &mut (usize, usize) = &mut bounds[state / 2];
            bound.0 = t;
            bound.1 = bound.1.max(t + 1);
        }
        if t > 0 {
            let cell = offsets[t] + state - first_state[t];
            state -= usize::from(steps[cell / 4] >> (2 * (cell % 4)) & 3);
        }
    }
    Ok(bounds)
}

/// how sure it is of some targets where it put them, 0 to 1: how likely each
/// is beside the likeliest, in the frame it is likeliest in
pub fn confidence(scores: &Scores, target: &[usize], bounds: &[(usize, usize)]) -> f32 {
    if target.is_empty() {
        return 0.0;
    }
    let total: f32 = target
        .iter()
        .zip(bounds)
        .map(|(&label, &(start, end))| {
            (start..end)
                .map(|t| {
                    let frame = scores.frame(t);
                    // a blank beside it says nothing: between sounds it always wins
                    let rival = frame
                        .iter()
                        .skip(1)
                        .copied()
                        .fold(f32::NEG_INFINITY, f32::max);
                    (frame[label] - rival).exp()
                })
                .fold(0.0, f32::max)
        })
        .sum();
    total / target.len() as f32
}

#[cfg(test)]
mod tests {
    use super::*;

    /// frames that are each surely one label
    fn sure(labels: usize, said: &[usize]) -> Scores {
        let mut values = vec![-20.0; labels * said.len()];
        for (t, &label) in said.iter().enumerate() {
            values[t * labels + label] = 0.0;
        }
        Scores { labels, values }
    }

    #[test]
    fn each_sound_is_found_where_it_is() {
        let scores = sure(4, &[0, 1, 1, 0, 2, 0, 0, 3, 3, 0]);
        assert_eq!(
            align(&scores, &[1, 2, 3], None).unwrap(),
            [(1, 3), (4, 5), (7, 9)]
        );
    }

    #[test]
    fn the_same_sound_twice_needs_a_gap() {
        let scores = sure(3, &[1, 1, 0, 1, 2]);
        assert_eq!(
            align(&scores, &[1, 1, 2], None).unwrap(),
            [(0, 2), (3, 4), (4, 5)]
        );
        assert_eq!(
            align(&sure(3, &[1, 1]), &[1, 1], None),
            Err(Unaligned::TooShort)
        );
    }

    #[test]
    fn a_window_keeps_a_sound_near_where_it_should_be() {
        // the sound is heard twice; alone, the first or the second will do
        let scores = sure(3, &[0, 1, 0, 0, 0, 1, 0, 2]);
        let late = align(&scores, &[1, 2], Some(&[(4, 6), (5, 7)])).unwrap();
        assert_eq!(late, [(5, 6), (7, 8)]);
        let early = align(&scores, &[1, 2], Some(&[(0, 2), (5, 7)])).unwrap();
        assert_eq!(early, [(1, 2), (7, 8)]);
        assert_eq!(
            align(&scores, &[1, 2], Some(&[(4, 1), (5, 7)])),
            Err(Unaligned::NoPath)
        );
    }

    #[test]
    fn what_was_heard_is_surer_than_what_was_not() {
        let scores = sure(4, &[0, 1, 0, 2, 0]);
        let heard = align(&scores, &[1, 2], None).unwrap();
        let wrong = align(&scores, &[3, 2], None).unwrap();
        assert!(confidence(&scores, &[1, 2], &heard) > 0.95);
        assert!(confidence(&scores, &[3, 2], &wrong) < 0.6);
    }
}
