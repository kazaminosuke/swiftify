// SPDX-License-Identifier: GPL-3.0-or-later

//! Swiftify's helper for what is worked out by machine learning, all of it on
//! this computer: when lyrics are sung, how they are read, and what they mean
//! in another language. It is started when first needed and stopped when no
//! longer, so that the player carries none of it.
//!
//! Requests come in on standard input, a JSON object to a line, and what comes
//! of them goes out on standard output the same way. A request with "samples"
//! is followed by that many 16-bit little-endian mono samples at 16 kHz.

mod cards;
mod ear;
mod kana;
mod language;
mod lattice;
mod reading;
mod scores;
mod sound;
mod spelling;
mod timing;

use std::{
    io::{self, BufRead, Read, Write},
    path::PathBuf,
};

use serde::Deserialize;
use serde_json::{Value, json};

use reading::Reader;

#[derive(Deserialize)]
struct Request {
    #[serde(default)]
    id: u64,
    #[serde(default)]
    threads: usize,
    #[serde(flatten)]
    job: Job,
}

#[derive(Deserialize)]
#[serde(tag = "job", rename_all = "lowercase")]
enum Job {
    /// what this helper can do here
    About,
    /// when each word of `lines` is sung in the song that follows
    Timing {
        model: PathBuf,
        #[serde(default)]
        device: cards::Device,
        lines: Vec<String>,
        /// when each line starts by the lyrics' own account, in milliseconds
        known: Option<Vec<u32>>,
        samples: usize,
    },
    /// the romaji and furigana of `lines`
    Readings { lines: Vec<String> },
    /// which of `lines` are spelled with Chinese forms of kanji
    Spelling { lines: Vec<String> },
    /// `lines` in the language `to`
    Translate {
        model: PathBuf,
        device: cards::Device,
        lines: Vec<String>,
        to: String,
    },
}

struct Helper {
    reader: Option<Reader>,
    engine: Option<language::Engine>,
    ear: Option<ear::Ear>,
}

impl Helper {
    fn reader(&mut self) -> Result<&Reader, String> {
        if self.reader.is_none() {
            self.reader = Some(Reader::new()?);
        }
        self.reader.as_ref().ok_or_else(|| "reader".to_owned())
    }

    fn engine(&mut self) -> Result<&mut language::Engine, String> {
        if self.engine.is_none() {
            self.engine = Some(language::Engine::new()?);
        }
        self.engine.as_mut().ok_or_else(|| "engine".to_owned())
    }

    fn run(&mut self, request: Request, input: &mut impl Read) -> Result<Value, String> {
        let id = request.id;
        let threads = match request.threads {
            0 => std::thread::available_parallelism()
                .map_or(2, |count| (count.get() / 2).clamp(1, 6)),
            count => count.min(64),
        };
        match request.job {
            Job::About => self.about(),
            Job::Timing {
                model,
                device,
                lines,
                known,
                samples,
            } => {
                if samples > timing::LONGEST {
                    return Err("too-long".into());
                }
                let mut bytes = vec![0; samples * 2];
                input
                    .read_exact(&mut bytes)
                    .map_err(|error| error.to_string())?;
                let pcm: Vec<i16> = bytes
                    .as_chunks()
                    .0
                    .iter()
                    .map(|pair| i16::from_le_bytes(*pair))
                    .collect();
                drop(bytes);
                let ear = match self.ear.take().filter(|ear| ear.is(&model, device)) {
                    Some(ear) => ear,
                    None => ear::Ear::load(&model, device, threads)?,
                };
                say(&json!({"id": id, "progress": 0.1, "device": ear.card}));
                let scores = ear.hear(&pcm, |part| {
                    say(&json!({"id": id, "progress": 0.1 + 0.85 * part}))
                })?;
                self.ear = Some(ear);
                let timed = timing::lay(self.reader()?, &scores, &lines, known.as_deref())?;
                serde_json::to_value(timed).map_err(|error| error.to_string())
            }
            Job::Readings { lines } => {
                let reader = self.reader()?;
                let lines = lines
                    .iter()
                    .map(|line| {
                        Ok(json!({"romaji": reader.romaji(line)?, "ruby": reader.ruby(line)?}))
                    })
                    .collect::<Result<Vec<_>, String>>()?;
                Ok(json!({ "lines": lines }))
            }
            Job::Spelling { lines } => {
                let changes = spelling::changes(self.reader()?, &lines)?;
                Ok(json!({ "changes": changes }))
            }
            Job::Translate {
                model,
                device,
                lines,
                to,
            } => {
                let engine = self.engine()?;
                let card = engine.load(&model, device)?;
                say(&json!({"id": id, "progress": 0.0, "device": card}));
                let total = lines.len().max(1);
                let speed = engine.translate(&lines, &to, threads as i32, |index, text| {
                    say(&json!({"id": id, "line": index, "text": text, "progress": (index + 1) as f32 / total as f32}));
                })?;
                serde_json::to_value(speed).map_err(|error| error.to_string())
            }
        }
    }

    fn about(&self) -> Result<Value, String> {
        cards::hush();
        Ok(json!({ "gpus": cards::cards() }))
    }
}

fn say(value: &Value) {
    let mut output = io::stdout().lock();
    // nobody left to tell: the app has gone
    if writeln!(output, "{value}")
        .and_then(|()| output.flush())
        .is_err()
    {
        std::process::exit(0);
    }
}

fn main() {
    // the music comes first
    #[cfg(unix)]
    unsafe {
        libc::setpriority(libc::PRIO_PROCESS, 0, 10);
    }
    let mut helper = Helper {
        reader: None,
        engine: None,
        ear: None,
    };
    let mut input = io::stdin().lock();
    let mut line = String::new();
    loop {
        line.clear();
        match input.read_line(&mut line) {
            Ok(0) | Err(_) => return,
            Ok(_) => {}
        }
        if line.trim().is_empty() {
            continue;
        }
        match serde_json::from_str::<Request>(&line) {
            Ok(request) => {
                let id = request.id;
                match helper.run(request, &mut input) {
                    Ok(result) => say(&json!({"id": id, "result": result})),
                    Err(error) => say(&json!({"id": id, "error": error})),
                }
            }
            Err(error) => say(&json!({"id": 0, "error": format!("request: {error}")})),
        }
    }
}
