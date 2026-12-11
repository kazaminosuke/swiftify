// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::BTreeSet;

use quick_xml::{
    XmlVersion,
    events::{BytesStart, Event},
    name::ResolveResult,
    reader::NsReader,
};

use super::{timeline_limit, valid_lyrics};

const TTML: &str = "http://www.w3.org/ns/ttml";
const METADATA: &str = "http://www.w3.org/ns/ttml#metadata";
const PARAMETERS: &str = "http://www.w3.org/ns/ttml#parameter";
const APPLE_ABSOLUTE: [&str; 2] = [
    "http://music.apple.com/lyric-ttml-internal",
    "http://lrc.red",
];
const MAX_DEPTH: usize = 64;

#[derive(Clone, Copy)]
struct Rates {
    frames: f64,
    nominal: u32,
    subframes: u32,
    ticks: f64,
}

impl Default for Rates {
    fn default() -> Self {
        Self {
            frames: 30.0,
            nominal: 30,
            subframes: 1,
            ticks: 1.0,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Element {
    Root,
    Body,
    Container,
    Line,
    Span,
    Other,
}

impl Element {
    fn from_tag(event: &BytesStart<'_>, namespace: ResolveResult<'_>) -> Self {
        if !matches!(namespace, ResolveResult::Unbound)
            && !matches!(namespace, ResolveResult::Bound(uri) if uri.as_ref() == TTML)
        {
            return Self::Other;
        }
        match event.local_name().as_ref() {
            "tt" => Self::Root,
            "body" => Self::Body,
            "div" => Self::Container,
            "p" => Self::Line,
            "span" => Self::Span,
            _ => Self::Other,
        }
    }

    fn timed(self) -> bool {
        matches!(self, Self::Body | Self::Container | Self::Line | Self::Span)
    }
}

#[derive(Default)]
struct Timing {
    begin: Option<u64>,
    end: Option<u64>,
    duration: Option<u64>,
}

struct Frame {
    element: Element,
    start: u64,
    end: Option<u64>,
    timing: Timing,
    timed: bool,
    text_at_entry: usize,
    words_at_entry: usize,
    /// a translation or a spelling of the line, which isn't sung
    aside: bool,
}

struct Document {
    rates: Rates,
    absolute: bool,
    limit: u64,
}

impl Document {
    fn root(event: &BytesStart<'_>, reader: &NsReader<&[u8]>, limit: u64) -> Option<Self> {
        let mut document = Self {
            rates: Rates::default(),
            absolute: false,
            limit,
        };
        let mut declared_frames = false;
        let mut multiplier = 1.0;
        let mut ticks: Option<u32> = None;
        for attribute in event.attributes() {
            let attribute = attribute.ok()?;
            if namespace_declaration(attribute.key.as_ref()) {
                document.absolute |= APPLE_ABSOLUTE
                    .iter()
                    .any(|uri| attribute.value.starts_with(uri));
                continue;
            }
            let (namespace, name) = reader.resolver().resolve_attribute(attribute.key);
            if matches!(namespace, ResolveResult::Unknown(_)) {
                return None;
            }
            let value = attribute.normalized_value(XmlVersion::Implicit1_0).ok()?;
            if name.as_ref() == "timing" && value.eq_ignore_ascii_case("none") {
                return None;
            }
            if !matches!(namespace, ResolveResult::Bound(uri) if uri.as_ref() == PARAMETERS) {
                continue;
            }
            match name.as_ref() {
                "timeBase" if value != "media" => return None,
                "frameRate" => {
                    document.rates.nominal = positive_integer(&value)?;
                    declared_frames = true;
                }
                "frameRateMultiplier" => {
                    let mut parts = value.split_whitespace();
                    multiplier = f64::from(positive_integer(parts.next()?)?)
                        / f64::from(positive_integer(parts.next()?)?);
                    if parts.next().is_some() {
                        return None;
                    }
                }
                "subFrameRate" => document.rates.subframes = positive_integer(&value)?,
                "tickRate" => ticks = Some(positive_integer(&value)?),
                _ => {}
            }
        }
        document.rates.frames = f64::from(document.rates.nominal) * multiplier;
        document.rates.ticks = ticks.map(f64::from).unwrap_or_else(|| {
            if declared_frames {
                document.rates.frames * f64::from(document.rates.subframes)
            } else {
                1.0
            }
        });
        Some(document)
    }

    fn frame(
        &self,
        reader: &NsReader<&[u8]>,
        event: &BytesStart<'_>,
        element: Element,
        parent: Option<&Frame>,
        paragraph: Option<&Paragraph>,
    ) -> Option<Frame> {
        let mut timing = Timing::default();
        let mut aside = parent.is_some_and(|frame| frame.aside);
        for attribute in event.attributes() {
            let attribute = attribute.ok()?;
            let (namespace, name) = reader.resolver().resolve_attribute(attribute.key);
            if matches!(namespace, ResolveResult::Unknown(_))
                && !namespace_declaration(attribute.key.as_ref())
            {
                return None;
            }
            let value = attribute.normalized_value(XmlVersion::Implicit1_0).ok()?;
            aside |= name.as_ref() == "role"
                && matches!(namespace, ResolveResult::Bound(uri) if uri.as_ref() == METADATA)
                && matches!(value.as_ref(), "x-translation" | "x-roman");
            if !element.timed() || !matches!(namespace, ResolveResult::Unbound) {
                continue;
            }
            let target = match name.as_ref() {
                "begin" => &mut timing.begin,
                "end" => &mut timing.end,
                "dur" => &mut timing.duration,
                "timeContainer" if value == "seq" => return None,
                _ => continue,
            };
            if !value.is_empty() {
                *target = Some(self.offset_ms(&value)?);
            }
        }
        let parent_start = parent.map_or(0, |frame| frame.start);
        let base = if self.absolute { 0 } else { parent_start };
        let start = timing.begin.map_or(parent_start, |begin| base + begin);
        let end = [
            parent.and_then(|frame| frame.end),
            timing.end.map(|end| base + end),
            timing.duration.map(|duration| start + duration),
        ]
        .into_iter()
        .flatten()
        .min();
        if start > self.limit || end.is_some_and(|end| end > self.limit) {
            return None;
        }
        Some(Frame {
            element,
            start,
            end,
            timed: timing.begin.is_some()
                || timing.end.is_some()
                || timing.duration.is_some()
                || parent.is_some_and(|frame| frame.timed),
            timing,
            text_at_entry: paragraph.map_or(0, |line| line.text),
            words_at_entry: paragraph.map_or(0, |line| line.words),
            aside,
        })
    }

    fn offset_ms(&self, value: &str) -> Option<u64> {
        let value = value.trim();
        let ms = if value.contains(':') {
            let parts: Vec<_> = value.splitn(5, ':').collect();
            let (hours, minutes, seconds) = match parts.as_slice() {
                [minutes, seconds] => (0, integer(minutes)?, decimal(seconds)?),
                [hours, minutes, seconds] => {
                    (integer(hours)?, integer(minutes)?, decimal(seconds)?)
                }
                [hours, minutes, seconds, frames] => {
                    let (frame, subframe) = frames.split_once('.').unwrap_or((frames, "0"));
                    let frame = integer(frame)?;
                    let subframe = integer(subframe)?;
                    if frame >= self.rates.nominal || subframe >= self.rates.subframes {
                        return None;
                    }
                    let seconds = f64::from(integer(seconds)?)
                        + (f64::from(frame)
                            + f64::from(subframe) / f64::from(self.rates.subframes))
                            / self.rates.frames;
                    (integer(hours)?, integer(minutes)?, seconds)
                }
                _ => return None,
            };
            if minutes >= 60 && parts.len() != 2 || seconds >= 60.0 {
                return None;
            }
            f64::from(hours) * 3_600_000.0 + f64::from(minutes) * 60_000.0 + seconds * 1000.0
        } else {
            let end = value
                .bytes()
                .position(|byte| !(byte.is_ascii_digit() || byte == b'.'))
                .unwrap_or(value.len());
            let scale = match &value[end..] {
                "ms" => 1.0,
                "" | "s" => 1000.0,
                "m" => 60_000.0,
                "h" => 3_600_000.0,
                "f" => 1000.0 / self.rates.frames,
                "t" => 1000.0 / self.rates.ticks,
                _ => return None,
            };
            decimal(&value[..end])? * scale
        };
        (ms.is_finite() && ms <= self.limit as f64).then_some(ms.round() as u64)
    }
}

fn namespace_declaration(name: &str) -> bool {
    name == "xmlns" || name.starts_with("xmlns:")
}

fn integer(value: &str) -> Option<u32> {
    (!value.is_empty() && value.bytes().all(|byte| byte.is_ascii_digit()))
        .then(|| value.parse().ok())
        .flatten()
}

fn positive_integer(value: &str) -> Option<u32> {
    integer(value).filter(|count| *count > 0)
}

fn decimal(value: &str) -> Option<f64> {
    if let Some((whole, frac)) = value.split_once('.') {
        integer(whole)?;
        if frac.is_empty() || !frac.bytes().all(|byte| byte.is_ascii_digit()) {
            return None;
        }
    } else {
        integer(value)?;
    }
    value.parse().ok()
}

#[derive(Default)]
struct Paragraph {
    start: u64,
    text: usize,
    sung: String,
    words: usize,
    first_word: Option<u64>,
    last_word: Option<u64>,
}

impl Paragraph {
    fn consider_span(&mut self, span: &Frame) {
        if span.timing.begin.is_none()
            && span.timing.end.is_none()
            && span.timing.duration.is_none()
            || self.text == span.text_at_entry
            || self.words != span.words_at_entry
            || span.start < self.start
            || self.last_word.is_some_and(|last| span.start < last)
            || span.end.is_some_and(|end| end < span.start)
        {
            return;
        }
        self.first_word.get_or_insert(span.start);
        self.last_word = Some(span.start);
        if (span.timing.end.is_some() || span.timing.duration.is_some())
            && span.end.is_some_and(|end| end > span.start)
        {
            self.words += 1;
        }
    }
}

/// Checking untrusted raw TTML before ranking it avoids dropping working
/// alternatives for a document the player cannot synchronize.
pub(super) fn inspect(value: &str, duration_ms: u32) -> Option<bool> {
    examine(value, duration_ms).map(|found| found.word_synced)
}

/// what a document holds
pub(super) struct Timeline {
    pub(super) word_synced: bool,
    /// when the last of the lines ends
    pub(super) end: u64,
    pub(super) lines: Vec<(u64, String)>,
}

/// `inspect`, and what was found
pub(super) fn examine(value: &str, duration_ms: u32) -> Option<Timeline> {
    if !valid_lyrics(value) {
        return None;
    }
    let mut reader = NsReader::from_str(value.trim());
    reader.config_mut().expand_empty_elements = true;
    reader.config_mut().check_comments = true;
    reader.resolver_mut().set_max_namespace_bindings(MAX_DEPTH);
    let mut stack: Vec<Frame> = Vec::new();
    let mut document = None;
    let mut paragraph: Option<Paragraph> = None;
    let mut starts = BTreeSet::new();
    let mut detailed = false;
    let mut last = 0;
    let mut lines = Vec::new();
    loop {
        match reader.read_event().ok()? {
            Event::Start(event) => {
                if stack.len() >= MAX_DEPTH || stack.is_empty() && document.is_some() {
                    return None;
                }
                let (namespace, _) = reader.resolver().resolve_element(event.name());
                if matches!(namespace, ResolveResult::Unknown(_)) {
                    return None;
                }
                let element = Element::from_tag(&event, namespace);
                if stack.is_empty() {
                    if element != Element::Root {
                        return None;
                    }
                    document = Some(Document::root(
                        &event,
                        &reader,
                        timeline_limit(u64::from(duration_ms)),
                    )?);
                }
                let frame = document.as_ref()?.frame(
                    &reader,
                    &event,
                    element,
                    stack.last(),
                    paragraph.as_ref(),
                )?;
                if element == Element::Line
                    && stack.iter().any(|frame| frame.element == Element::Body)
                {
                    if paragraph.is_some() {
                        return None;
                    }
                    paragraph = Some(Paragraph {
                        start: frame.start,
                        ..Paragraph::default()
                    });
                }
                stack.push(frame);
            }
            Event::End(_) => {
                let frame = stack.pop()?;
                if frame.element == Element::Span {
                    if let Some(line) = paragraph.as_mut() {
                        line.consider_span(&frame);
                    }
                } else if frame.element == Element::Line
                    && let Some(line) = paragraph.take()
                    && line.text > 0
                    && (frame.timed || line.first_word.is_some())
                    && frame.end.is_none_or(|end| end >= frame.start)
                {
                    let start = if frame.timing.begin.is_some() {
                        frame.start
                    } else {
                        line.first_word.unwrap_or(frame.start)
                    };
                    starts.insert(start);
                    last = last.max(frame.end.unwrap_or(start));
                    lines.push((start, line.sung.trim().to_owned()));
                    detailed |= line.words >= 2;
                }
            }
            Event::Text(text) => {
                let nonempty = !text.trim().is_empty();
                if nonempty && stack.is_empty() {
                    return None;
                }
                if let Some(line) = &mut paragraph {
                    line.text += usize::from(nonempty);
                    if !stack.last().is_some_and(|frame| frame.aside) {
                        line.sung.push_str(&text);
                    }
                }
            }
            Event::CData(text) => {
                if stack.is_empty() {
                    return None;
                }
                if !text.trim().is_empty()
                    && let Some(line) = &mut paragraph
                {
                    line.text += 1;
                    line.sung.push_str(&text);
                }
            }
            Event::GeneralRef(reference) => {
                if stack.is_empty() {
                    return None;
                }
                let character = match reference.as_ref() {
                    "amp" => '&',
                    "apos" => '\'',
                    "gt" => '>',
                    "lt" => '<',
                    "quot" => '"',
                    _ => reference.resolve_char_ref().ok()??,
                };
                if (character < ' ' && !matches!(character, '\t' | '\r' | '\n'))
                    || matches!(character, '\u{fffe}' | '\u{ffff}')
                {
                    return None;
                }
                if let Some(line) = &mut paragraph {
                    line.text += usize::from(!character.is_whitespace());
                    line.sung.push(character);
                }
            }
            Event::DocType(_) => return None,
            Event::Eof => break,
            _ => {}
        }
    }
    (stack.is_empty() && starts.len() >= 3).then_some(Timeline {
        word_synced: detailed,
        end: last,
        lines,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_relative_and_apple_absolute_timelines_with_real_word_ranges() {
        let relative = r#"<tt xmlns="http://www.w3.org/ns/ttml"><body begin="2s"><div>
            <p begin="1s" end="2s"><span begin="0ms" dur="400ms">a</span><span begin="400ms" end="1s">b</span></p>
            <p begin="3s">c</p><p begin="5s">d</p></div></body></tt>"#;
        assert_eq!(inspect(relative, 8_000), Some(true));
        let apple = r#"<tt xmlns="http://www.w3.org/ns/ttml" xmlns:itunes="http://music.apple.com/lyric-ttml-internal" itunes:timing="Word"><body><div>
            <p begin="3s" end="4s"><span begin="3s" end="3400ms">a</span><span begin="3400ms" end="4s">b</span></p>
            <p begin="5s">c</p><p begin="7s">d</p></div></body></tt>"#;
        assert_eq!(inspect(apple, 8_000), Some(true));
    }

    #[test]
    fn lines_are_read_without_what_is_not_sung() {
        let text = r##"<tt xmlns="http://www.w3.org/ns/ttml" xmlns:ttm="http://www.w3.org/ns/ttml#metadata"><body><div>
            <p begin="1s" end="2s"><span begin="1s" end="1.5s">Rock</span> <span begin="1.5s" end="2s">&amp; roll</span><span ttm:role="x-translation" xml:lang="zh">摇滚</span><span ttm:role="x-roman">rokku</span></p>
            <p begin="3s">b</p><p begin="5s" end="6s">c</p></div></body></tt>"##;
        let found = examine(text, 8_000).unwrap();
        assert!(
            found
                .lines
                .iter()
                .map(|(_, line)| line.as_str())
                .eq(["Rock & roll", "b", "c"])
        );
        assert_eq!(found.end, 6_000);
    }

    #[test]
    fn rejects_incomplete_or_collapsed_documents_and_ignores_untimed_spans() {
        let text = r#"<tt><body><p begin="1s"><span>a</span></p><p begin="2s">b</p><p begin="3s">c</p></body></tt>"#;
        assert_eq!(inspect(text, 8_000), Some(false));
        assert_eq!(inspect(text.trim_end_matches("</tt>"), 8_000), None);
        assert_eq!(
            inspect(&text.replace("2s", "1s").replace("3s", "1s"), 8_000),
            None
        );
        assert_eq!(inspect(&text.replace("3s", "40s"), 8_000), None);
        assert_eq!(inspect(&text.replace("3s", "nonsense"), 8_000), None);
        assert_eq!(inspect(&text.replace(">c<", ">&missing;<"), 8_000), None);
    }
}
