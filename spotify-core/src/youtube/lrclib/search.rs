// SPDX-License-Identifier: GPL-3.0-or-later

use std::{borrow::Cow, future::Future, time::Duration};

use futures_util::{StreamExt, stream::FuturesUnordered};
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::time::{self, Instant};

use super::{
    Evidence, Found, MAX_TRACK_MS, Provider, Session, Signature, YoutubeError, captions,
    cover_info, is_video_id,
    matching::{Cover, artist_matches, plain_work_title, requires_verified_timeline},
    normalize, parse_lrc_tag_ms, query_provider,
    reference::{DIFFERENT, Reference},
    strip_html_tags, strip_inline_lrc_stamps, valid_lyrics, version_mismatch, xml_tags,
};

const PARALLEL_PROVIDERS: usize = 3;
const PARALLEL_START_DELAYS: [Duration; PARALLEL_PROVIDERS - 1] =
    [Duration::from_millis(90), Duration::from_millis(240)];
const SOURCE_DEADLINE: Duration = Duration::from_secs(4);
const LOOKUP_DEADLINE: Duration = Duration::from_secs(12);
const QUALITY_WINDOW: Duration = Duration::from_millis(700);
const VERIFIED_WINDOW: Duration = Duration::from_millis(450);
const CAPTIONS_WINDOW: Duration = Duration::from_millis(1600);
const COVER_LOOKUP_DELAY: Duration = Duration::from_millis(450);
const COVER_IDENTITY_DEADLINE: Duration = Duration::from_secs(2);
const COVER_LYRICS_DEADLINE: Duration = Duration::from_secs(4);

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Quality {
    AutomaticCaptions,
    OriginalPlain,
    Plain,
    ManualCaptions,
    QueryLine,
    QueryWord,
    VerifiedLine,
    VerifiedWord,
}

impl Provider {
    fn verifies_duration(self) -> bool {
        matches!(
            self,
            Provider::PetitLyrics
                | Provider::Lrclib
                | Provider::NetEase
                | Provider::Kugou
                | Provider::PaxSenix
                | Provider::BiniLyrics
                | Provider::LrcRed
                | Provider::Amll
        )
    }

    fn best_quality(self) -> Quality {
        match self {
            Provider::YoutubeCaptions => Quality::ManualCaptions,
            Provider::VocaDb => Quality::Plain,
            Provider::Lrclib => Quality::VerifiedLine,
            Provider::QqMusic | Provider::FollowLyrics => Quality::QueryLine,
            Provider::BetterLyrics | Provider::Unison => Quality::QueryWord,
            _ => Quality::VerifiedWord,
        }
    }
}

struct Candidate {
    index: usize,
    provider: Provider,
    found: Found,
    quality: Quality,
}

impl Candidate {
    fn new(index: usize, provider: Provider, found: Found) -> Option<Self> {
        let quality = match (
            found.evidence,
            found.synced.is_some(),
            found.plain.is_some(),
        ) {
            (Evidence::Captions(captions::Kind::Automatic), _, true) => Quality::AutomaticCaptions,
            (Evidence::Captions(captions::Kind::Manual), true, _) => Quality::ManualCaptions,
            (Evidence::OriginalWork, false, true) => Quality::OriginalPlain,
            (_, true, _) => {
                let verified = found.checked
                    || provider.verifies_duration() && found.evidence != Evidence::QueryOnly;
                match (verified, found.word_synced) {
                    (true, true) => Quality::VerifiedWord,
                    (true, false) => Quality::VerifiedLine,
                    (false, true) => Quality::QueryWord,
                    (false, false) => Quality::QueryLine,
                }
            }
            (_, false, true) => Quality::Plain,
            _ => return None,
        };
        Some(Self {
            index,
            provider,
            found,
            quality,
        })
    }

    fn outranked_by(&self, index: usize, quality: Quality) -> bool {
        quality > self.quality || (quality == self.quality && index < self.index)
    }

    fn into_value(self) -> Value {
        let sync = match (self.found.synced.is_some(), self.found.word_synced) {
            (true, true) => "word",
            (true, false) => "line",
            _ => "none",
        };
        let mut value = json!({
            "sync": sync,
            "syncedLyrics": self.found.synced,
            "plainLyrics": self.found.plain,
            "provider": self.provider.label(),
        });
        if let Evidence::Captions(kind) = self.found.evidence {
            value["captionKind"] = json!(kind.name());
        }
        if self.found.evidence == Evidence::OriginalWork {
            value["originalVersion"] = json!(true);
        }
        value
    }
}

async fn bounded_provider<F, Fut>(
    index: usize,
    provider: Provider,
    query: &F,
) -> (usize, Provider, Result<Found, YoutubeError>)
where
    F: Fn(Provider) -> Fut,
    Fut: Future<Output = Result<Found, YoutubeError>>,
{
    let result = time::timeout(SOURCE_DEADLINE, query(provider))
        .await
        .unwrap_or(Err(YoutubeError::Network));
    (index, provider, result)
}

async fn choose<F, Fut>(providers: &[Provider], query: F) -> Result<Option<Candidate>, YoutubeError>
where
    F: Fn(Provider) -> Fut,
    Fut: Future<Output = Result<Found, YoutubeError>>,
{
    choose_by(providers, Provider::best_quality, query).await
}

/// Keep the active futures scoped to this lookup so a winner, deadline, or a
/// withdrawn request immediately drops unfinished network futures and bodies.
async fn choose_by<F, Fut>(
    providers: &[Provider],
    best_quality: impl Fn(Provider) -> Quality,
    query: F,
) -> Result<Option<Candidate>, YoutubeError>
where
    F: Fn(Provider) -> Fut,
    Fut: Future<Output = Result<Found, YoutubeError>>,
{
    let started = Instant::now();
    let mut settling = started + LOOKUP_DEADLINE;
    let mut completed = vec![false; providers.len()];
    let mut active = FuturesUnordered::new();
    let mut waiting = providers.iter().copied().enumerate().peekable();
    let mut parallelism = 1;
    let mut best: Option<Candidate> = None;
    let mut failure = None;
    loop {
        if let Some(current) = best.as_ref()
            && !providers.iter().enumerate().any(|(index, provider)| {
                !completed[index] && current.outranked_by(index, best_quality(*provider))
            })
        {
            break;
        }
        // A quick definitive match need not start a second provider. An
        // empty active set starts the next eligible lookup immediately.
        while active.len() < parallelism
            && let Some((index, provider)) = waiting.next()
        {
            if best
                .as_ref()
                .is_some_and(|current| !current.outranked_by(index, best_quality(provider)))
            {
                completed[index] = true;
                continue;
            }
            active.push(bounded_provider(index, provider, &query));
        }
        if active.is_empty() {
            break;
        }
        let next_start = PARALLEL_START_DELAYS
            .get(parallelism - 1)
            .filter(|_| waiting.peek().is_some())
            .map(|delay| started + *delay);
        let hit = tokio::select! {
            biased;
            _ = time::sleep_until(settling) => break,
            hit = active.next() => hit,
            _ = time::sleep_until(next_start.unwrap_or(settling)), if next_start.is_some() => {
                parallelism += 1;
                continue;
            },
        };
        if let Some((index, provider, result)) = hit {
            completed[index] = true;
            match result {
                Ok(found) => {
                    if let Some(hit) = Candidate::new(index, provider, found)
                        && best
                            .as_ref()
                            .is_none_or(|best| best.outranked_by(index, hit.quality))
                    {
                        let grace = match hit.quality {
                            Quality::VerifiedWord | Quality::VerifiedLine => Some(VERIFIED_WINDOW),
                            Quality::QueryWord | Quality::QueryLine => Some(QUALITY_WINDOW),
                            Quality::ManualCaptions => Some(CAPTIONS_WINDOW),
                            _ => None,
                        };
                        if let Some(window) = grace {
                            settling = settling.min(Instant::now() + window);
                        }
                        best = Some(hit);
                    }
                }
                Err(error) => failure = Some(error),
            }
        }
    }

    match (best, failure) {
        (None, Some(error)) => Err(error),
        (best, _) => Ok(best),
    }
}

fn candidate_providers(signature: &Signature<'_>) -> Vec<Provider> {
    let verified_only = requires_verified_timeline(signature);
    signature
        .providers()
        .into_iter()
        .filter(|provider| {
            if matches!(provider, Provider::YoutubeCaptions | Provider::VocaDb) {
                is_video_id(signature.video_id)
            } else {
                signature.duration_ms > 0 && (!verified_only || provider.verifies_duration())
            }
        })
        .collect()
}

enum OriginalWork<'a> {
    Cover(&'a Cover),
    Video { title: String, artist: Cow<'a, str> },
}

impl OriginalWork<'_> {
    fn title(&self) -> &str {
        match self {
            Self::Cover(cover) => &cover.title,
            Self::Video { title, .. } => title,
        }
    }

    fn artist(&self) -> Option<&str> {
        match self {
            Self::Cover(cover) => cover.original_artist.as_deref(),
            Self::Video { artist, .. } => Some(artist),
        }
    }
}

fn original_recording<'a>(
    signature: &Signature<'_>,
    work: &OriginalWork<'_>,
    songs: &'a [Value],
) -> Option<Signature<'a>> {
    let target = normalize(work.title());
    if target.is_empty() {
        return None;
    }
    let mut match_: Option<Signature<'_>> = None;
    for row in songs.iter().take(20) {
        let Some(video_id) = row["id"].as_str().filter(|id| is_video_id(id)) else {
            continue;
        };
        let Some(title) = row["name"].as_str() else {
            continue;
        };
        let Some(artist) = row["artists"].as_str() else {
            continue;
        };
        let Some(album) = row["albumName"]
            .as_str()
            .filter(|name| !name.trim().is_empty())
        else {
            continue;
        };
        let Some(duration) = row["durationMs"]
            .as_u64()
            .filter(|ms| (1000..=MAX_TRACK_MS).contains(ms))
        else {
            continue;
        };
        if video_id == signature.video_id
            || normalize(title) != target
            || cover_info(title, artist).is_some()
            || version_mismatch("", title)
            || work
                .artist()
                .is_some_and(|name| !artist_matches(name, artist))
        {
            continue;
        }
        if let OriginalWork::Cover(cover) = work {
            if artist_matches(signature.artist, artist)
                || cover
                    .performer
                    .as_deref()
                    .is_some_and(|name| artist_matches(name, artist))
            {
                continue;
            }
            let playing = u64::from(signature.duration_ms);
            if playing > 0 && !(playing / 2..=playing.saturating_mul(3) / 2).contains(&duration) {
                continue;
            }
        }
        let found = Signature {
            title,
            artist,
            album,
            video_id,
            duration_ms: duration as u32,
            providers: None,
        };
        if !found.is_valid() {
            continue;
        }
        if let Some(previous) = &match_ {
            // A cover video title alone cannot disambiguate different works
            // with the same title. Several releases by the same act may occur.
            if !artist_matches(previous.artist, artist) {
                return None;
            }
        } else {
            match_ = Some(found);
        }
    }
    match_
}

pub(super) fn text_without_times(found: &Found) -> Option<String> {
    if let Some(text) = found.plain.as_ref().filter(|text| valid_lyrics(text)) {
        return Some(text.clone());
    }
    let synced = found.synced.as_deref()?;
    let lines = if synced.trim_start().starts_with('<') {
        xml_tags(synced, "p")
            .into_iter()
            .map(strip_html_tags)
            .collect::<Vec<_>>()
    } else {
        synced
            .lines()
            .filter_map(|mut line| {
                let mut time = false;
                while let Some((tag, body)) = line
                    .trim_start()
                    .strip_prefix('[')
                    .and_then(|value| value.split_once(']'))
                {
                    if parse_lrc_tag_ms(tag).is_none() {
                        break;
                    }
                    time = true;
                    line = body;
                }
                time.then(|| strip_inline_lrc_stamps(line.trim()))
            })
            .collect()
    };
    let text = lines
        .iter()
        .map(|line| line.trim())
        .filter(|line| !line.is_empty())
        .filter(|line| !matches!(*line, "♪" | "♫" | "♬"))
        .collect::<Vec<_>>()
        .join("\n");
    valid_lyrics(&text).then_some(text)
}

fn original_value(plain: String, provider: &str) -> Value {
    json!({ "syncedLyrics": null, "plainLyrics": plain,
            "provider": provider, "originalVersion": true })
}

async fn find_original_work(session: &Session, work: &OriginalWork<'_>) -> Option<Value> {
    let term = work.artist().map_or_else(
        || work.title().to_owned(),
        |artist| format!("{} {artist}", work.title()),
    );
    let search = json!({ "operation": "search", "filter": "songs", "query": term });
    // These are first-party read operations. The boxed recursive edge is
    // bounded to search and lyrics; neither can start another fallback search.
    time::timeout(COVER_IDENTITY_DEADLINE, Box::pin(session.catalogue(search)))
        .await
        .ok()?
        .ok()
}

async fn lookup_original_text(
    session: &Session,
    signature: &Signature<'_>,
    work: &OriginalWork<'_>,
    response: &Value,
) -> Option<Value> {
    let original = original_recording(signature, work, response["items"].as_array()?)?;
    let request = json!({ "operation": "lyrics", "id": original.video_id });
    if let Ok(response) = Box::pin(session.catalogue(request)).await
        && let Some(rows) = response["lines"].as_array()
    {
        let plain = rows
            .iter()
            .filter_map(|row| row["text"].as_str())
            .map(str::trim)
            .filter(|line| !line.is_empty() && !matches!(*line, "♪" | "♫" | "♬"))
            .collect::<Vec<_>>()
            .join("\n");
        if valid_lyrics(&plain) {
            return Some(original_value(plain, "YouTube Music"));
        }
    }

    let providers: Vec<_> = signature
        .providers()
        .into_iter()
        .filter(|provider| provider.verifies_duration())
        .collect();
    let candidate = choose(&providers, |provider| {
        query_provider(session, provider, &original)
    })
    .await
    .ok()??;
    let label = candidate.provider.label();
    text_without_times(&candidate.found).map(|plain| original_value(plain, label))
}

pub(super) async fn lookup(session: &Session, request: &Value) -> Result<Value, YoutubeError> {
    let signature = Signature::deserialize(request).map_err(|_| YoutubeError::InvalidRequest)?;
    if !signature.is_valid() {
        return Err(YoutubeError::InvalidRequest);
    }
    let cover = cover_info(signature.title, signature.artist);
    let mut providers = candidate_providers(&signature);
    if let Some(reference) = &Reference::read(&request["known"]) {
        // words alone add nothing to words that are known, and neither do
        // times by the line to those
        let least = if reference.timed() {
            Quality::QueryWord
        } else {
            Quality::ManualCaptions
        };
        providers.retain(|provider| provider.best_quality() >= least);
        let signature = &signature;
        let found = choose_by(
            &providers,
            |provider| match provider.best_quality() {
                Quality::QueryWord => Quality::VerifiedWord,
                Quality::QueryLine => Quality::VerifiedLine,
                quality => quality,
            },
            |provider| async move {
                let found = query_provider(session, provider, signature).await?;
                Ok(reference.weigh(found))
            },
        )
        .await?;
        return Ok(found.map_or_else(nothing, Candidate::into_value));
    }
    let work = match cover.as_ref() {
        Some(cover) if !cover.altered_lyrics => Some(OriginalWork::Cover(cover)),
        None => plain_work_title(&signature).map(|title| OriginalWork::Video {
            title,
            artist: signature.credited_artist(),
        }),
        Some(_) => None,
    };
    let direct = choose(&providers, |provider| {
        query_provider(session, provider, &signature)
    });
    let direct = if let Some(work) = work.as_ref()
        && (providers
            .iter()
            .any(|provider| provider.verifies_duration())
            || (matches!(work, OriginalWork::Cover(_)) && !signature.providers().is_empty()))
    {
        // LRCLIB can return plain text for a positively identified work.
        // For covers or other providers, overlap only the catalogue search.
        tokio::pin!(direct);
        let search_during_direct =
            matches!(work, OriginalWork::Cover(_)) || !providers.contains(&Provider::Lrclib);
        let origin = async {
            time::sleep(COVER_LOOKUP_DELAY).await;
            find_original_work(session, work).await
        };
        tokio::pin!(origin);
        let mut resolved = None;
        let direct = tokio::select! {
            biased;
            direct = &mut direct => direct,
            response = &mut origin, if search_during_direct => {
                resolved = Some(response);
                direct.await
            }
        };
        if !direct.as_ref().is_ok_and(|result| {
            result
                .as_ref()
                .is_some_and(|hit| hit.quality >= Quality::OriginalPlain)
        }) {
            let response = match resolved {
                Some(response) => response,
                None if search_during_direct => origin.await,
                None => find_original_work(session, work).await,
            };
            if let Some(response) = response
                && let Ok(Some(original)) = time::timeout(
                    COVER_LYRICS_DEADLINE,
                    lookup_original_text(session, &signature, work, &response),
                )
                .await
            {
                return Ok(original);
            }
        }
        direct
    } else {
        direct.await
    };
    Ok(direct?.map_or_else(nothing, Candidate::into_value))
}

fn nothing() -> Value {
    json!({ "syncedLyrics": null, "plainLyrics": null })
}

/// what each source has, the best first, for someone to choose from
pub(super) async fn candidates(session: &Session, request: &Value) -> Result<Value, YoutubeError> {
    let signature = Signature::deserialize(request).map_err(|_| YoutubeError::InvalidRequest)?;
    if !signature.is_valid() {
        return Err(YoutubeError::InvalidRequest);
    }
    let reference = Reference::read(&request["known"]);
    let providers = signature.providers();
    let mut asked: FuturesUnordered<_> = providers
        .iter()
        .enumerate()
        .filter(|(_, provider)| {
            signature.duration_ms > 0
                || matches!(provider, Provider::YoutubeCaptions | Provider::VocaDb)
        })
        .map(|(index, provider)| {
            let signature = &signature;
            async move {
                let found = time::timeout(
                    LOOKUP_DEADLINE,
                    query_provider(session, *provider, signature),
                );
                (index, *provider, found.await)
            }
        })
        .collect();
    let mut found = Vec::new();
    let mut unreachable = Vec::new();
    while let Some((index, provider, result)) = asked.next().await {
        match result {
            Ok(Ok(hit)) => {
                let agreement = reference.as_ref().and_then(|known| known.agreement(&hit));
                found.extend(Candidate::new(index, provider, hit).map(|hit| (hit, agreement)));
            }
            _ => unreachable.push(provider.label()),
        }
    }
    // what is of another song comes last, however well it is timed
    let other = |agreement: &Option<f64>| agreement.is_some_and(|agreed| agreed < DIFFERENT);
    found.sort_by_key(|(hit, agreement)| {
        (other(agreement), std::cmp::Reverse(hit.quality), hit.index)
    });
    let items: Vec<Value> = found
        .into_iter()
        .map(|(hit, agreement)| {
            let verified = hit.quality >= Quality::VerifiedLine;
            let different = other(&agreement);
            let mut value = hit.into_value();
            value["verified"] = json!(verified);
            value["different"] = json!(different);
            value
        })
        .collect();
    Ok(json!({ "items": items, "unreachable": unreachable }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lyrics(word_synced: bool) -> Found {
        Found {
            synced: Some("fixture".into()),
            word_synced,
            ..Found::default()
        }
    }

    #[tokio::test]
    async fn quick_verified_match_avoids_speculative_providers() {
        use std::sync::atomic::{AtomicBool, Ordering};
        let speculative_started = &AtomicBool::new(false);
        let selected = choose(
            &[
                Provider::PetitLyrics,
                Provider::LyricsPlus,
                Provider::NetEase,
            ],
            |provider| async move {
                match provider {
                    Provider::PetitLyrics => {
                        time::sleep(Duration::from_millis(15)).await;
                        Ok(lyrics(true))
                    }
                    Provider::LyricsPlus | Provider::NetEase => {
                        speculative_started.store(true, Ordering::Relaxed);
                        Ok(lyrics(true))
                    }
                    _ => unreachable!(),
                }
            },
        )
        .await
        .unwrap()
        .unwrap();
        assert_eq!(selected.provider, Provider::PetitLyrics);
        assert!(!speculative_started.load(Ordering::Relaxed));
    }

    #[tokio::test]
    async fn waits_for_verified_words_and_drops_a_slower_unneeded_provider() {
        use std::sync::atomic::{AtomicBool, Ordering};
        struct OnDrop<'a>(&'a AtomicBool);
        impl Drop for OnDrop<'_> {
            fn drop(&mut self) {
                self.0.store(true, Ordering::Relaxed);
            }
        }
        let dropped = &AtomicBool::new(false);
        let selected = choose(
            &[Provider::Lrclib, Provider::PetitLyrics, Provider::NetEase],
            |provider| async move {
                match provider {
                    Provider::Lrclib => Ok(lyrics(false)),
                    Provider::PetitLyrics => {
                        time::sleep(Duration::from_millis(130)).await;
                        Ok(lyrics(true))
                    }
                    _ => {
                        let _drop = OnDrop(dropped);
                        std::future::pending().await
                    }
                }
            },
        )
        .await
        .unwrap()
        .unwrap();
        assert_eq!(selected.provider, Provider::PetitLyrics);
        assert!(dropped.load(Ordering::Relaxed));
    }

    #[tokio::test]
    async fn does_not_launch_queued_providers_that_cannot_improve_a_match() {
        use std::sync::atomic::{AtomicBool, Ordering};
        let inferior_started = &AtomicBool::new(false);
        let selected = choose(
            &[
                Provider::Lrclib,
                Provider::PetitLyrics,
                Provider::LyricsPlus,
                Provider::QqMusic,
                Provider::NetEase,
            ],
            |provider| async move {
                match provider {
                    Provider::Lrclib => Ok(lyrics(false)),
                    Provider::PetitLyrics => Ok(Found::default()),
                    Provider::LyricsPlus => Ok(lyrics(true)),
                    Provider::QqMusic => {
                        inferior_started.store(true, Ordering::Relaxed);
                        Ok(lyrics(false))
                    }
                    Provider::NetEase => Ok(lyrics(true)),
                    _ => unreachable!(),
                }
            },
        )
        .await
        .unwrap()
        .unwrap();
        assert_eq!(selected.provider, Provider::NetEase);
        assert!(!inferior_started.load(Ordering::Relaxed));
    }

    #[test]
    fn a_missing_recording_duration_allows_only_exact_video_captions() {
        let signature = Signature {
            title: "Example song",
            artist: "Example artist",
            album: "",
            duration_ms: 0,
            video_id: "12345678901",
            providers: Some(vec!["lrclib", "lyricsplus", "youtube_captions"]),
        };
        assert_eq!(
            candidate_providers(&signature),
            vec![Provider::YoutubeCaptions]
        );
        for title in ["Live Forever", "Luov「ロールプレイングライフ」Music Video"] {
            let normal = Signature {
                artist: "Luov",
                title,
                duration_ms: 221_000,
                providers: signature.providers.clone(),
                ..signature
            };
            assert_eq!(
                candidate_providers(&normal),
                vec![
                    Provider::Lrclib,
                    Provider::LyricsPlus,
                    Provider::YoutubeCaptions
                ]
            );
        }
    }

    #[tokio::test]
    async fn verified_line_beats_captions_and_equal_quality_respects_order() {
        let selected = choose(
            &[
                Provider::YoutubeCaptions,
                Provider::Lrclib,
                Provider::NetEase,
            ],
            |provider| async move {
                Ok(match provider {
                    Provider::YoutubeCaptions => Found {
                        evidence: Evidence::Captions(captions::Kind::Manual),
                        ..lyrics(false)
                    },
                    Provider::Lrclib => {
                        time::sleep(Duration::from_millis(30)).await;
                        lyrics(false)
                    }
                    _ => lyrics(false),
                })
            },
        )
        .await
        .unwrap()
        .unwrap();
        assert_eq!(selected.provider, Provider::Lrclib);
    }

    #[test]
    fn finds_only_an_unambiguous_album_recording_and_drops_its_times() {
        let cover = cover_info(
            "『点.mp4』- covered by 初音ミクV6【VOCALOID Cover】",
            "ぶいみく / 444ppi",
        )
        .unwrap();
        let signature = Signature {
            title: "『点.mp4』- covered by 初音ミクV6【VOCALOID Cover】",
            artist: "ぶいみく / 444ppi",
            album: "",
            duration_ms: 132_000,
            video_id: "UQO0HGabJFk",
            providers: None,
        };
        assert_eq!(cover.title, "点.mp4");
        assert_eq!(cover.performer.as_deref(), Some("初音ミクV6"));
        let mut candidates = vec![
            json!({"name":"点.mp4", "artists":"別の人", "id":"12345678901","durationMs":132000}),
            json!({"name":"点.mp4（feat. v4 flower）", "artists":"安見すや","albumName":"点.mp4",
                   "id":"mu3OnG2Zs6U","durationMs":129000}),
        ];
        let work = OriginalWork::Cover(&cover);
        assert_eq!(
            original_recording(&signature, &work, &candidates)
                .unwrap()
                .artist,
            "安見すや"
        );
        candidates.push(
            json!({"name":"点.mp4", "artists":"別の原曲", "albumName":"Another",
                               "id":"12345678902","durationMs":131000}),
        );
        assert!(original_recording(&signature, &work, &candidates).is_none());
        let plain = text_without_times(&Found {
            synced: Some("[00:02.0]<00:02.0>一行<00:02.5>目<00:02.9>\n[00:03.0]二行目".into()),
            ..Found::default()
        })
        .unwrap();
        let response = original_value(plain, "LRCLIB");
        assert_eq!(response["plainLyrics"], "一行目\n二行目");
        assert!(response["syncedLyrics"].is_null());
        assert_eq!(response["originalVersion"], true);
    }

    #[test]
    fn anime_clip_choses_only_its_credited_full_song_for_plain_lyrics() {
        let signature = Signature {
            title: "TVアニメ『チー付与』ノンクレジットエンディング映像／Luov「ロールプレイングライフ」",
            artist: "SHOCHIKU anime Channel",
            album: "",
            duration_ms: 90_000,
            video_id: "1__lAvsdai8",
            providers: Some(vec!["lyricsplus", "qqmusic", "lrclib", "youtube_captions"]),
        };
        assert_eq!(
            candidate_providers(&signature),
            vec![Provider::Lrclib, Provider::YoutubeCaptions]
        );
        let work = OriginalWork::Video {
            title: plain_work_title(&signature).unwrap(),
            artist: signature.credited_artist(),
        };
        let songs = [
            json!({"id":"12345678901", "name":"ロールプレイングライフ", "artists":"別の人",
                   "albumName":"Different Work", "durationMs":220000}),
            json!({"id":"ze8zMuysnJA", "name":"ロールプレイングライフ", "artists":"Luov",
                   "albumName":"Single", "durationMs":221000}),
        ];
        assert_eq!(
            original_recording(&signature, &work, &songs)
                .unwrap()
                .video_id,
            "ze8zMuysnJA"
        );
    }
}
