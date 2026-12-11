// SPDX-License-Identifier: GPL-3.0-or-later

//! The AMLL TTML Database: lyrics timed by the word by hand, with duets and
//! backing vocals, given to the public domain (CC0). Its repository has an
//! index of them, small enough to be had once and looked through here, so
//! that nobody is asked about a song that isn't in it.

use std::{collections::HashMap, io::Read, time::Duration};

use flate2::read::GzDecoder;
use reqwest::header::{ACCEPT_ENCODING, CONTENT_ENCODING, USER_AGENT};
use serde::Deserialize;
use tokio::time::Instant;

use super::{
    AGENT, Evidence, Found, Provider, Signature, Transport, YoutubeError, artist_matches, fits,
    normalize, read_bounded, recording_artist_matches, request_lyrics, title_matches_with_variants,
    title_search_variants, ttml,
};

const ROOT: &str = "https://raw.githubusercontent.com/amll-dev/amll-ttml-db/main/";
const LARGEST_INDEX: usize = 4 * 1024 * 1024;
const LARGEST_UNPACKED: u64 = 24 * 1024 * 1024;
/// how long the index is good for
const FRESH: Duration = Duration::from_secs(24 * 3600);
/// and how long until it is asked for again when it couldn't be had
const AGAIN: Duration = Duration::from_secs(600);

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Entry {
    metadata: Vec<(String, Vec<String>)>,
    raw_lyric_file: String,
}

struct Work {
    titles: Vec<String>,
    artists: String,
    file: String,
}

#[derive(Default)]
pub(super) struct Shelf {
    works: Vec<Work>,
    by_title: HashMap<String, Vec<usize>>,
    until: Option<Instant>,
}

impl Shelf {
    fn read(index: &str) -> Self {
        let mut shelf = Self::default();
        for line in index.lines() {
            let Ok(entry) = serde_json::from_str::<Entry>(line) else {
                continue;
            };
            if !plain_name(&entry.raw_lyric_file) {
                continue;
            }
            let mut titles = Vec::new();
            let mut artists = Vec::new();
            for (key, values) in entry.metadata {
                match key.as_str() {
                    "musicName" => titles = values,
                    "artists" => artists = values,
                    _ => {}
                }
            }
            if artists.is_empty() {
                continue;
            }
            let at = shelf.works.len();
            for title in &titles {
                for key in keys(title) {
                    let works = shelf.by_title.entry(key).or_default();
                    if !works.contains(&at) {
                        works.push(at);
                    }
                }
            }
            shelf.works.push(Work {
                titles,
                artists: artists.join(", "),
                file: entry.raw_lyric_file,
            });
        }
        shelf
    }

    /// the files of a recording, the newest first
    fn find(&self, signature: &Signature<'_>) -> Vec<String> {
        let mut found: Vec<&Work> = signature
            .title_variants()
            .iter()
            .flat_map(|title| keys(title))
            .filter_map(|key| self.by_title.get(&key))
            .flatten()
            .map(|at| &self.works[*at])
            .filter(|work| {
                work.titles
                    .iter()
                    .any(|title| title_matches_with_variants(signature.title, title))
                    && (recording_artist_matches(signature, &work.artists)
                        || artist_matches(&signature.credited_artist(), &work.artists))
            })
            .collect();
        // they are named for when they were made
        found.sort_by(|a, b| b.file.cmp(&a.file));
        found.dedup_by(|a, b| a.file == b.file);
        found
            .into_iter()
            .take(2)
            .map(|work| work.file.clone())
            .collect()
    }
}

fn plain_name(file: &str) -> bool {
    file.len() < 128
        && file.ends_with(".ttml")
        && file
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.'))
}

fn keys(title: &str) -> Vec<String> {
    let mut keys: Vec<String> = title_search_variants(title)
        .iter()
        .map(|title| normalize(title))
        .filter(|key| !key.is_empty())
        .collect();
    keys.dedup();
    keys
}

async fn index(transport: &Transport) -> Result<String, YoutubeError> {
    let reply = request_lyrics(
        transport,
        Provider::Amll,
        transport
            .client
            .get(format!("{ROOT}metadata/raw-lyrics-index.jsonl"))
            .header(USER_AGENT, AGENT)
            .header(ACCEPT_ENCODING, "gzip"),
    )
    .await?;
    if reply.status().as_u16() != 200 {
        return Err(YoutubeError::HttpStatus(reply.status().as_u16()));
    }
    let packed = reply
        .headers()
        .get(CONTENT_ENCODING)
        .is_some_and(|encoding| encoding.as_bytes().eq_ignore_ascii_case(b"gzip"));
    let bytes = read_bounded(reply.response, LARGEST_INDEX).await?;
    if !packed {
        return String::from_utf8(bytes).map_err(|_| YoutubeError::Response);
    }
    let mut text = String::new();
    GzDecoder::new(bytes.as_slice())
        .take(LARGEST_UNPACKED)
        .read_to_string(&mut text)
        .map_err(|_| YoutubeError::Response)?;
    Ok(text)
}

pub(super) async fn lookup(
    transport: &Transport,
    signature: &Signature<'_>,
) -> Result<Found, YoutubeError> {
    let files = {
        let mut shelf = transport.lyric_requests.amll.lock().await;
        if shelf.until.is_none_or(|until| until <= Instant::now()) {
            match index(transport).await {
                Ok(text) => {
                    *shelf = Shelf::read(&text);
                    shelf.until = Some(Instant::now() + FRESH);
                }
                // what is there is still good
                Err(error) => {
                    shelf.until = Some(Instant::now() + AGAIN);
                    if shelf.works.is_empty() {
                        return Err(error);
                    }
                }
            }
        }
        shelf.find(signature)
    };
    for file in files {
        let reply = request_lyrics(
            transport,
            Provider::Amll,
            transport
                .client
                .get(format!("{ROOT}raw-lyrics/{file}"))
                .header(USER_AGENT, AGENT),
        )
        .await?;
        if reply.status().as_u16() != 200 {
            continue;
        }
        let Ok(text) = String::from_utf8(reply.read().await?) else {
            continue;
        };
        let Some(timeline) = ttml::examine(&text, signature.duration_ms) else {
            continue;
        };
        return Ok(Found {
            synced: Some(text),
            word_synced: timeline.word_synced,
            evidence: if fits(timeline.end, signature.duration_ms) {
                Evidence::Recording
            } else {
                Evidence::QueryOnly
            },
            ..Found::default()
        });
    }
    Ok(Found::default())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn songs_are_found_by_title_and_singer() {
        let shelf = Shelf::read(concat!(
            r#"{"metadata":[["musicName",["Lemon","レモン"]],["artists",["米津玄師"]],["ncmMusicId",["1"]]],"rawLyricFile":"1700000000000-1-aaaa.ttml"}"#,
            "\n",
            r#"{"metadata":[["musicName",["Lemon"]],["artists",["米津玄師"]]],"rawLyricFile":"1800000000000-1-bbbb.ttml"}"#,
            "\nnonsense\n",
            r#"{"metadata":[["musicName",["Lemon"]],["artists",["Someone"]]],"rawLyricFile":"1800000000000-1-cccc.ttml"}"#,
            "\n",
            r#"{"metadata":[["musicName",["Lemon"]],["artists",["米津玄師"]]],"rawLyricFile":"../../elsewhere.ttml"}"#,
        ));
        assert_eq!(shelf.works.len(), 3);
        let signature = |title, artist| Signature {
            title,
            artist,
            album: "",
            duration_ms: 257_000,
            video_id: "",
            providers: None,
        };
        assert_eq!(
            shelf.find(&signature("Lemon", "米津玄師")),
            ["1800000000000-1-bbbb.ttml", "1700000000000-1-aaaa.ttml"]
        );
        assert_eq!(
            shelf.find(&signature("レモン", "米津玄師")),
            ["1700000000000-1-aaaa.ttml"]
        );
        assert!(shelf.find(&signature("Lemon", "Nobody")).is_empty());
        assert!(
            shelf
                .find(&signature("Lemon (Live at Budokan)", "米津玄師"))
                .is_empty()
        );
    }
}
