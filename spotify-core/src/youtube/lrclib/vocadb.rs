// SPDX-License-Identifier: GPL-3.0-or-later

//! VocaDB, and UtaiteDB beside it: databases of songs sung by vocal
//! synthesizers and of covers of them, which know the video each was put out
//! as. Their words have no times, but they are the right ones, and the AI can
//! time them.

use reqwest::header::USER_AGENT;
use serde::Deserialize;

use super::{
    AGENT, Evidence, Found, Provider, Signature, Transport, YoutubeError, artist_matches,
    cover_info, is_video_id, normalize, request_lyrics, valid_lyrics,
};

const VOCADB: &str = "https://vocadb.net/api/songs";
const UTAITEDB: &str = "https://utaitedb.net/api/songs";

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Song {
    #[serde(default)]
    default_name: String,
    #[serde(default)]
    artist_string: String,
    original_version_id: Option<u32>,
    #[serde(default)]
    lyrics: Vec<Words>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Words {
    #[serde(default)]
    translation_type: String,
    #[serde(default)]
    value: String,
}

#[derive(Deserialize)]
struct Songs {
    #[serde(default)]
    items: Vec<Song>,
}

impl Song {
    fn words(&self) -> Option<String> {
        self.lyrics
            .iter()
            .filter(|words| words.translation_type == "Original")
            .map(|words| words.value.replace("\r\n", "\n").trim().to_owned())
            .find(|words| valid_lyrics(words) && words.lines().count() >= 4)
    }
}

async fn ask<T: serde::de::DeserializeOwned>(
    transport: &Transport,
    url: String,
    query: &[(&str, &str)],
) -> Result<Option<T>, YoutubeError> {
    let reply = request_lyrics(
        transport,
        Provider::VocaDb,
        transport
            .client
            .get(url)
            .header(USER_AGENT, AGENT)
            .query(query),
    )
    .await?;
    match reply.status().as_u16() {
        200 => {}
        204 | 404 | 429 | 503 => return Ok(None),
        code => return Err(YoutubeError::HttpStatus(code)),
    }
    let body = reply.read().await?;
    // a song it doesn't know is null
    serde_json::from_slice::<Option<T>>(&body).map_err(|_| YoutubeError::Response)
}

fn plain(words: String, evidence: Evidence) -> Found {
    Found {
        plain: Some(words),
        evidence,
        ..Found::default()
    }
}

async fn by_video(
    transport: &Transport,
    root: &str,
    video_id: &str,
    same_words: bool,
) -> Result<Option<Found>, YoutubeError> {
    let query = [
        ("pvId", video_id),
        ("pvService", "Youtube"),
        ("fields", "Lyrics"),
    ];
    let Some(song) = ask::<Song>(transport, format!("{root}/byPv"), &query).await? else {
        return Ok(None);
    };
    if let Some(words) = song.words() {
        return Ok(Some(plain(words, Evidence::Recording)));
    }
    let Some(original) = song.original_version_id.filter(|_| same_words) else {
        return Ok(None);
    };
    Ok(ask::<Song>(
        transport,
        format!("{root}/{original}"),
        &[("fields", "Lyrics")],
    )
    .await?
    .and_then(|song| song.words())
    .map(|words| plain(words, Evidence::OriginalWork)))
}

/// the song a cover is of, when there is only one it can be
fn original(songs: Vec<Song>, title: &str, artist: Option<&str>) -> Option<Song> {
    let mut named: Vec<Song> = songs
        .into_iter()
        .filter(|song| normalize(&song.default_name) == title && song.words().is_some())
        .filter(|song| artist.is_none_or(|artist| artist_matches(artist, &song.artist_string)))
        .collect();
    (named.len() == 1).then(|| named.remove(0))
}

pub(super) async fn lookup(
    transport: &Transport,
    signature: &Signature<'_>,
) -> Result<Found, YoutubeError> {
    let cover = cover_info(signature.title, signature.artist);
    let same_words = !cover.as_ref().is_some_and(|cover| cover.altered_lyrics);
    if is_video_id(signature.video_id) {
        if let Some(found) = by_video(transport, VOCADB, signature.video_id, same_words).await? {
            return Ok(found);
        }
        // the other one knows covers, and is slower to answer
        if cover.is_some()
            && let Ok(Some(found)) =
                by_video(transport, UTAITEDB, signature.video_id, same_words).await
        {
            return Ok(found);
        }
    }
    let Some(cover) = cover.filter(|_| same_words) else {
        return Ok(Found::default());
    };
    let query = [
        ("query", cover.title.as_str()),
        ("nameMatchMode", "Exact"),
        ("songTypes", "Original"),
        ("fields", "Lyrics"),
        ("maxResults", "6"),
        ("sort", "FavoritedTimes"),
    ];
    let songs = ask::<Songs>(transport, VOCADB.to_owned(), &query).await?;
    Ok(songs
        .and_then(|songs| {
            original(
                songs.items,
                &normalize(&cover.title),
                cover.original_artist.as_deref(),
            )
        })
        .and_then(|song| song.words())
        .map_or_else(Found::default, |words| plain(words, Evidence::OriginalWork)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_original_words_of_the_only_song_are_taken() {
        let songs = |second: &str| -> Vec<Song> {
            serde_json::from_str::<Songs>(&format!(
                r#"{{"items":[
                    {{"defaultName":"点.mp4","artistString":"安見すや feat. flower","lyrics":[
                        {{"translationType":"Romanized","value":"a\nb\nc\nd"}},
                        {{"translationType":"Original","value":"一\r\n二\r\n三\r\n四"}}]}},
                    {{"defaultName":"{second}","artistString":"別の人","lyrics":[
                        {{"translationType":"Original","value":"あ\nい\nう\nえ"}}]}},
                    {{"defaultName":"点.mp4","artistString":"詞のない人"}}]}}"#
            ))
            .unwrap()
            .items
        };
        let title = normalize("点.mp4");
        let found = original(songs("別の曲"), &title, None).unwrap();
        assert_eq!(found.words().as_deref(), Some("一\n二\n三\n四"));
        // two with the name, and nothing to choose by
        assert!(original(songs("点.mp4"), &title, None).is_none());
        let found = original(songs("点.mp4"), &title, Some("別の人")).unwrap();
        assert_eq!(found.words().as_deref(), Some("あ\nい\nう\nえ"));
    }
}
