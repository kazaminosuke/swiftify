// SPDX-License-Identifier: GPL-3.0-or-later

//! Lyrics in another language, by a translation model run with llama.cpp.
//!
//! Each line is asked for by itself, with all of the lyrics given along with
//! it, in the form Tencent's Hy-MT models are made for. Going line by line, and
//! giving the lines back by their place, follows MusicBeatSP's lyrics
//! translation (an idea, not its code).

use std::{
    collections::HashMap,
    num::NonZeroU32,
    path::{Path, PathBuf},
    time::Instant,
};

use llama_cpp_2::{
    LlamaBackendDeviceType, LogOptions,
    context::{LlamaContext, params::LlamaContextParams},
    list_llama_ggml_backend_devices,
    llama_backend::LlamaBackend,
    llama_batch::LlamaBatch,
    model::{LlamaChatMessage, LlamaModel, params::LlamaModelParams},
    sampling::LlamaSampler,
    send_logs_to_tracing,
    token::LlamaToken,
};
use serde::{Deserialize, Serialize};

use crate::kana::is_kana;

/// as much as is kept in view at once, in tokens
const CONTEXT: u32 = 4_096;
const BATCH: usize = 512;
/// a line is never longer than this once translated
const LONGEST_LINE: usize = 160;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Device {
    /// the graphics card if it has the room, else the processor
    Auto,
    Cpu,
    Gpu,
}

#[derive(Clone, Debug, Serialize)]
pub struct Card {
    pub name: String,
    /// in bytes
    pub memory: usize,
    pub free: usize,
    pub integrated: bool,
    #[serde(skip)]
    index: usize,
}

/// the languages lyrics can be put into, with their names in English
const LANGUAGES: [(&str, &str); 11] = [
    ("ja", "Japanese"),
    ("en", "English"),
    ("de", "German"),
    ("ru", "Russian"),
    ("ko", "Korean"),
    ("zh", "Chinese"),
    ("es", "Spanish"),
    ("fr", "French"),
    ("it", "Italian"),
    ("pt", "Portuguese"),
    ("id", "Indonesian"),
];

pub fn language_name(code: &str) -> Option<&'static str> {
    LANGUAGES
        .iter()
        .find(|(known, _)| *known == code)
        .map(|(_, name)| *name)
}

pub struct Engine {
    backend: LlamaBackend,
    loaded: Option<(PathBuf, Device, Option<String>, LlamaModel)>,
}

impl Engine {
    pub fn new() -> Result<Self, String> {
        // llama.cpp has a great deal to say, to standard error
        if std::env::var_os("SWIFTIFY_AI_LOG").is_none() {
            send_logs_to_tracing(LogOptions::default().with_logs_enabled(false));
        }
        let backend = LlamaBackend::init().map_err(|error| error.to_string())?;
        Ok(Self {
            backend,
            loaded: None,
        })
    }

    pub fn cards(&self) -> Vec<Card> {
        let mut cards: Vec<Card> = list_llama_ggml_backend_devices()
            .into_iter()
            .filter_map(|device| {
                let integrated = match device.device_type {
                    LlamaBackendDeviceType::Gpu => false,
                    LlamaBackendDeviceType::IntegratedGpu => true,
                    _ => return None,
                };
                // Mesa's software renderer is a processor by another name
                (!device.description.contains("llvmpipe")).then_some(Card {
                    name: device.description,
                    memory: device.memory_total,
                    free: device.memory_free,
                    integrated,
                    index: device.index,
                })
            })
            .collect();
        cards.sort_by_key(|card| (card.integrated, std::cmp::Reverse(card.free)));
        cards
    }

    /// where the model would run: the card, or none for the processor
    fn place(&self, path: &Path, device: Device) -> Result<Option<Card>, String> {
        let size = path
            .metadata()
            .map_or(usize::MAX, |file| file.len() as usize);
        let cards = self.cards();
        match device {
            Device::Cpu => Ok(None),
            // the weights, and as much again in part for what it works in
            Device::Auto => Ok(cards
                .into_iter()
                .find(|card| !card.integrated && card.free > size / 5 * 6 + (512 << 20))),
            Device::Gpu => cards
                .into_iter()
                .next()
                .map(Some)
                .ok_or_else(|| "no-gpu".to_owned()),
        }
    }

    /// loads the model unless it already is; the card it runs on
    pub fn load(&mut self, path: &Path, device: Device) -> Result<Option<String>, String> {
        if let Some((known, as_asked, card, _)) = &self.loaded
            && known == path
            && *as_asked == device
        {
            return Ok(card.clone());
        }
        self.loaded = None;
        let card = self.place(path, device)?;
        let params = LlamaModelParams::default();
        let params = match &card {
            Some(card) => params
                .with_n_gpu_layers(999)
                .with_devices(&[card.index])
                .map_err(|error| error.to_string())?,
            // no devices at all, or the card would still be given the prompts
            None => params
                .with_n_gpu_layers(0)
                .with_devices(&[])
                .map_err(|error| error.to_string())?,
        };
        let model = match LlamaModel::load_from_file(&self.backend, path, &params) {
            Ok(model) => model,
            // a card that is busier than it said
            Err(_) if card.is_some() && device == Device::Auto => {
                return self.load(path, Device::Cpu);
            }
            Err(error) => return Err(format!("model: {error}")),
        };
        let name = card.map(|card| card.name);
        self.loaded = Some((path.to_owned(), device, name.clone(), model));
        Ok(name)
    }

    /// puts each line into the language `to`, telling of each as it is done
    pub fn translate(
        &self,
        lines: &[String],
        to: &str,
        threads: i32,
        mut done: impl FnMut(usize, &str),
    ) -> Result<Speed, String> {
        let (_, _, card, model) = self.loaded.as_ref().ok_or("model: not loaded")?;
        let name = language_name(to).ok_or("language")?;
        let params = LlamaContextParams::default()
            .with_n_ctx(NonZeroU32::new(CONTEXT.min(model.n_ctx_train())))
            .with_n_batch(BATCH as u32)
            .with_n_threads(threads)
            .with_n_threads_batch(threads)
            .with_offload_kqv(card.is_some());
        let context = model
            .new_context(&self.backend, params)
            .map_err(|error| format!("model: {error}"))?;
        let mut mouth = Mouth::new(model, context);
        let started = Instant::now();
        let mut known: HashMap<&str, String> = HashMap::new();
        let mut translator = Translator {
            name,
            whole: whole(lines),
        };
        for (index, line) in lines.iter().enumerate() {
            let text = line.trim();
            if !has_words(text) || is_already(text, to) {
                done(index, "");
                continue;
            }
            if let Some(said) = known.get(text) {
                done(index, said);
                continue;
            }
            let said = translator.line(&mut mouth, text)?;
            done(index, &said);
            known.insert(text, said);
        }
        Ok(Speed {
            tokens: mouth.said,
            seconds: started.elapsed().as_secs_f32(),
            device: card.clone(),
        })
    }
}

#[derive(Debug, Serialize)]
pub struct Speed {
    pub tokens: usize,
    pub seconds: f32,
    /// the graphics card it ran on
    pub device: Option<String>,
}

fn has_words(text: &str) -> bool {
    text.chars().any(char::is_alphabetic)
}

/// the lyrics as one text, for a line to be read in the light of; cut off
/// where they would fill the view
fn whole(lines: &[String]) -> String {
    let mut text = String::new();
    let mut last = "";
    for line in lines {
        let line = line.trim();
        if line.is_empty() || line == last {
            continue;
        }
        if text.len() + line.len() > 3_000 {
            break;
        }
        text.push_str(line);
        text.push('\n');
        last = line;
    }
    text
}

/// whether a line is in the language asked for, going by how it is written
fn is_already(text: &str, to: &str) -> bool {
    match to {
        "ja" => text.chars().any(is_kana),
        "ko" => text.chars().any(|c| ('\u{ac00}'..='\u{d7a3}').contains(&c)),
        _ => false,
    }
}

struct Translator {
    name: &'static str,
    whole: String,
}

impl Translator {
    /// a line in the other language; nothing if that is how it was
    fn line(&mut self, mouth: &mut Mouth<'_>, text: &str) -> Result<String, String> {
        let mut tokens = mouth.tokens(&self.prompt(mouth.model, text)?);
        // past the view, the line has to do without the rest
        if tokens.len() + LONGEST_LINE > mouth.room() {
            self.whole.clear();
            tokens = mouth.tokens(&self.prompt(mouth.model, text)?);
            if tokens.len() + LONGEST_LINE > mouth.room() {
                return Ok(String::new());
            }
        }
        let said = tidy(&mouth.say(&tokens, LONGEST_LINE)?, text);
        Ok(if said.eq_ignore_ascii_case(text) {
            String::new()
        } else {
            said
        })
    }

    fn prompt(&self, model: &LlamaModel, text: &str) -> Result<String, String> {
        let asked = if self.whole.is_empty() {
            format!(
                "Translate the following text into {}. Note that you should only output the translated result without any additional explanation:\n\n{text}",
                self.name
            )
        } else {
            format!(
                "[Background Information]\nThe lyrics of a song:\n{}\nPlease translate the following text into {}, taking the provided background information into consideration. Only output the translation of the source text.\n\n[Source Text]\n{text}",
                self.whole, self.name
            )
        };
        let message =
            LlamaChatMessage::new("user".into(), asked).map_err(|error| error.to_string())?;
        let template = model
            .chat_template(None)
            .map_err(|error| format!("model: {error}"))?;
        model
            .apply_chat_template(&template, &[message], true)
            .map_err(|error| format!("model: {error}"))
    }
}

/// one line, without the quotes a model may add around it
fn tidy(said: &str, text: &str) -> String {
    let mut said = said.trim();
    for (open, close) in [('"', '"'), ('“', '”'), ('「', '」'), ('『', '』')] {
        if said.starts_with(open)
            && said.ends_with(close)
            && said.chars().count() > 1
            && !text.starts_with(open)
            && !text.starts_with(['"', '“', '「'])
        {
            said = said[open.len_utf8()..said.len() - close.len_utf8()].trim();
        }
    }
    said.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// the model in mid-conversation, with what it was last told still in mind
struct Mouth<'a> {
    model: &'a LlamaModel,
    context: LlamaContext<'a>,
    batch: LlamaBatch<'static>,
    heard: Vec<LlamaToken>,
    said: usize,
}

impl<'a> Mouth<'a> {
    fn new(model: &'a LlamaModel, context: LlamaContext<'a>) -> Self {
        Self {
            model,
            context,
            batch: LlamaBatch::new(BATCH, 1),
            heard: Vec::new(),
            said: 0,
        }
    }

    fn room(&self) -> usize {
        self.context.n_ctx() as usize
    }

    fn tokens(&self, text: &str) -> Vec<LlamaToken> {
        self.model.vocab().tokenize(text.as_bytes(), true, true)
    }

    fn hear(&mut self, tokens: &[LlamaToken]) -> Result<(), String> {
        let total = tokens.len();
        for (block, part) in tokens.chunks(BATCH).enumerate() {
            self.batch.clear();
            for (index, &token) in part.iter().enumerate() {
                let last = block * BATCH + index + 1 == total;
                let place = self.heard.len() + index;
                self.batch
                    .add(token, place as i32, &[0], last)
                    .map_err(|error| error.to_string())?;
            }
            self.context
                .decode(&mut self.batch)
                .map_err(|error| format!("model: {error}"))?;
            self.heard.extend_from_slice(part);
        }
        Ok(())
    }

    /// the line that comes after `prompt`, up to `most` tokens
    fn say(&mut self, prompt: &[LlamaToken], most: usize) -> Result<String, String> {
        // what it has in mind already need not be told again; but the last
        // token must be, for what follows it
        let same = self
            .heard
            .iter()
            .zip(prompt)
            .take_while(|(a, b)| a == b)
            .count()
            .min(prompt.len().saturating_sub(1));
        let cleared = self
            .context
            .clear_kv_cache_seq(Some(0), Some(same as u32), None)
            .unwrap_or(false);
        let same = if cleared {
            same
        } else {
            self.context.clear_kv_cache();
            0
        };
        self.heard.truncate(same);
        self.hear(&prompt[same..])?;
        let vocab = self.model.vocab();
        let mut sampler = LlamaSampler::greedy();
        let mut bytes = Vec::new();
        for _ in 0..most {
            let token = sampler.sample(&self.context, self.batch.n_tokens() - 1);
            if vocab.is_eog(token) {
                break;
            }
            self.said += 1;
            bytes.extend(vocab.token_to_piece(token, true, None));
            let text = String::from_utf8_lossy(&bytes);
            let begun = text.len() - text.trim_start().len();
            if let Some(end) = text[begun..].find('\n') {
                return Ok(text[begun..begun + end].to_owned());
            }
            self.hear(&[token])?;
        }
        Ok(String::from_utf8_lossy(&bytes).into_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_translation_is_one_line_without_quotes() {
        assert_eq!(tidy(" \"Hello\" ", "こんにちは"), "Hello");
        assert_eq!(tidy("「こんにちは」", "\"Hello\""), "「こんにちは」");
        assert_eq!(tidy("a  b", "x"), "a b");
    }

    #[test]
    fn lines_without_words_are_left_alone() {
        assert!(!has_words("♪ ... 123"));
        assert!(has_words("ラ"));
        assert!(is_already("夢のつづき", "ja"));
        assert!(!is_already("我爱你", "ja"));
    }
}
