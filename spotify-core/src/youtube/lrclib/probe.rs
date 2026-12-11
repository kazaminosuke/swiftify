// SPDX-License-Identifier: GPL-3.0-or-later

use std::{
    sync::{Arc, atomic::Ordering},
    time::Instant,
};

use super::{
    Found, Session, Signature, Transport, Value, inspect_lrc, json, lookup, query_provider,
    ttml_has_word_times,
};

const PROVIDERS: [&str; 6] = [
    "petitlyrics",
    "lyricsplus",
    "lrclib",
    "netease",
    "qqmusic",
    "kugou",
];

/// The original two-at-a-time wait policy, with the same adapters/transport as
/// the candidate build. This isolates scheduling rather than service drift.
async fn previous_policy(session: &Session, signature: &Signature<'_>) -> Value {
    let providers = signature.providers();
    let mut plain = None;
    for batch in providers.chunks(2) {
        let results: Vec<_> = if let [first, second] = batch {
            let (a, b) = tokio::join!(
                query_provider(session, *first, signature),
                query_provider(session, *second, signature),
            );
            vec![(*first, a), (*second, b)]
        } else {
            vec![(batch[0], query_provider(session, batch[0], signature).await)]
        };
        for (provider, result) in results {
            match result {
                Ok(Found {
                    synced: Some(synced),
                    ..
                }) => {
                    return json!({"provider": provider.label(), "syncedLyrics": synced});
                }
                Ok(Found {
                    plain: Some(text), ..
                }) if plain.is_none() => {
                    plain = Some(json!({"provider": provider.label(), "plainLyrics": text}));
                }
                _ => {}
            }
        }
    }
    plain.unwrap_or_else(|| json!({}))
}

fn elapsed_percentile(records: &[Observation], percent: usize) -> u128 {
    let mut sample: Vec<_> = records.iter().map(|item| item.elapsed_ms).collect();
    sample.sort_unstable();
    sample[(sample.len() * percent).div_ceil(100) - 1]
}

struct Observation {
    elapsed_ms: u128,
    lookup_requests: usize,
    first_party_requests: usize,
    quality: &'static str,
    provider: String,
}

async fn measure(session: &Session, signature: &Signature<'_>, previous: bool) -> Observation {
    let counters = &session.transport().lyric_requests;
    let external = counters.started.load(Ordering::Relaxed);
    let inner_tube = counters.catalogue_started.load(Ordering::Relaxed);
    let start = Instant::now();
    let response = if previous {
        previous_policy(session, signature).await
    } else {
        lookup(
            session,
            &json!({
                "title": signature.title, "artist": signature.artist,
                "durationMs": signature.duration_ms, "videoId": signature.video_id,
                "providers": signature.providers,
            }),
        )
        .await
        .unwrap_or_default()
    };
    let quality = if response["originalVersion"] == true {
        "original-plain"
    } else if let Some(timed) = response["syncedLyrics"].as_str() {
        if ttml_has_word_times(timed) || inspect_lrc(timed, 0).unwrap_or(false) {
            "word"
        } else {
            "line"
        }
    } else if response["plainLyrics"].is_string() {
        "plain"
    } else {
        "miss"
    };
    Observation {
        elapsed_ms: start.elapsed().as_millis(),
        lookup_requests: counters.started.load(Ordering::Relaxed) - external,
        first_party_requests: counters.catalogue_started.load(Ordering::Relaxed) - inner_tube,
        quality,
        provider: response["provider"].as_str().unwrap_or("-").to_owned(),
    }
}

#[tokio::test]
#[ignore = "opt-in anonymous latency and provider coverage probe"]
async fn live_lyrics_accuracy_probe() {
    let session = || {
        let transport = Arc::new(Transport::new().expect("transport"));
        transport.set_locale("ja");
        Session::new(transport, None)
    };
    let baseline = session();
    let parallel = session();
    let sample = [
        // Conventional recording inputs from the previous coverage probe.
        ("regular", "千本桜", "黒うさP", 243, "shs0rAiwsGQ"),
        ("regular", "ラビットホール", "DECO*27", 158, "eSW2LVbPThw"),
        ("regular", "モニタリング", "DECO*27", 177, ""),
        ("regular", "ヴァンパイア", "DECO*27", 180, ""),
        ("regular", "オーバーライド", "吉田夜世", 142, ""),
        ("regular", "メズマライザー", "サツキ", 155, ""),
        ("regular", "シャルル", "バルーン", 230, ""),
        ("regular", "フォニイ", "ツミキ", 188, ""),
        ("regular", "神っぽいな", "ピノキオピー", 204, ""),
        ("regular", "ローリンガール", "wowaka", 196, ""),
        ("regular", "天ノ弱", "164", 190, ""),
        ("regular", "炉心融解", "iroha(sasaki)", 328, ""),
        ("regular", "KING", "Kanaria", 134, ""),
        ("regular", "アイドル", "YOASOBI", 213, "ZRtdQ81jPUQ"),
        ("regular", "うっせぇわ", "Ado", 204, ""),
        ("regular", "Shape of You", "Ed Sheeran", 233, ""),
        ("released-cover", "千本桜", "和楽器バンド", 245, ""),
        // Public uploads, titles/publishers and durations from the catalogue/player.
        (
            "upload-cover",
            "『点.mp4』- covered by 初音ミクV6【VOCALOID Cover】",
            "ぶいみく / 444ppi",
            132,
            "UQO0HGabJFk",
        ),
        (
            "upload-cover",
            "Surges - covered by 初音ミクV6 × 初音ミクV4X【VOCALOID Cover】",
            "ぶいみく / 444ppi",
            145,
            "abFbHCnJjkE",
        ),
        (
            "upload-cover",
            "【初音ミクV4X】カノン【VOCALOID Cover】",
            "ぶいみく / 444ppi",
            163,
            "zI9tWV0aFHM",
        ),
        (
            "upload-cover",
            "【初音ミクV4X】捨て子のステラ / Abandoned Stella【VOCALOID Cover】",
            "ぶいみく / 444ppi",
            209,
            "j6pUnWc1DWQ",
        ),
        (
            "upload-cover",
            "【v flower】ループザルーム / Looping the Rooms 【VOCALOID COVER】",
            "ぶいみく / 444ppi",
            135,
            "T2-KZSVORTc",
        ),
        (
            "lesser-known",
            "文学的なブーバキキ",
            "安見すや",
            156,
            "A1iACX0a-i0",
        ),
        (
            "lesser-known",
            "休眠記憶について（feat. v4 flower）",
            "安見すや",
            152,
            "CUs9TcTzddY",
        ),
        (
            "lesser-known",
            "互い違い少女（feat. v4 flower、知声）",
            "安見すや",
            224,
            "Puic0aWliac",
        ),
        (
            "lesser-known",
            "ランベントアリア（feat. 初音ミク）",
            "ルシノ",
            218,
            "p_AEAX91v4w",
        ),
        ("lesser-known", "失踪チューン", "Neru", 194, "dL39FO6hkYs"),
    ];
    let mut results = [Vec::new(), Vec::new()];
    for (index, (group, title, artist, seconds, video_id)) in sample.into_iter().enumerate() {
        let signature = Signature {
            title,
            artist,
            album: "",
            duration_ms: seconds * 1000,
            video_id,
            providers: Some(PROVIDERS.to_vec()),
        };
        let (old, new) = if index % 2 == 0 {
            let old = measure(&baseline, &signature, true).await;
            (old, measure(&parallel, &signature, false).await)
        } else {
            let new = measure(&parallel, &signature, false).await;
            (measure(&baseline, &signature, true).await, new)
        };
        for (run, observation) in [("batch", &old), ("sliding", &new)] {
            println!(
                "{run}\t{group}\t{title}\t{video_id}\t{}\t{}\t{}\t{}\t{}",
                observation.quality,
                observation.provider,
                observation.elapsed_ms,
                observation.lookup_requests,
                observation.first_party_requests
            );
        }
        results[0].push(old);
        results[1].push(new);
    }
    for (name, records) in ["batch", "sliding"].into_iter().zip(results) {
        let external: usize = records.iter().map(|item| item.lookup_requests).sum();
        let first_party: usize = records.iter().map(|item| item.first_party_requests).sum();
        let counts: Vec<_> = ["word", "line", "plain", "original-plain", "miss"]
            .map(|kind| {
                (
                    kind,
                    records.iter().filter(|item| item.quality == kind).count(),
                )
            })
            .into();
        println!(
            "{name} total={} p50={}ms p95={}ms external={external} first-party={first_party} {counts:?}",
            records.len(),
            elapsed_percentile(&records, 50),
            elapsed_percentile(&records, 95)
        );
    }
}

#[tokio::test]
#[ignore = "opt-in anonymous probe for the anime ED and its separately released MV"]
async fn live_anime_video_probe() {
    let transport = Arc::new(Transport::new().expect("transport"));
    transport.set_locale("ja");
    let session = Session::new(transport, None);
    let samples = [
        (
            "TVアニメ『チー付与』ノンクレジットエンディング映像／Luov「ロールプレイングライフ」",
            "SHOCHIKU anime Channel",
            "1__lAvsdai8",
            90_000,
        ),
        (
            "Luov「ロールプレイングライフ」Music Video",
            "Luov",
            "ze8zMuysnJA",
            221_000,
        ),
    ];
    for (title, artist, video_id, duration_ms) in samples {
        let standard = session
            .catalogue(json!({"operation": "lyrics", "id": video_id}))
            .await;
        let standard_lines = standard
            .as_ref()
            .ok()
            .and_then(|response| response["lines"].as_array())
            .map_or(0, Vec::len);
        let signature = Signature {
            title,
            artist,
            video_id,
            duration_ms,
            album: "",
            providers: Some(PROVIDERS.to_vec()),
        };
        let result = measure(&session, &signature, false).await;
        println!(
            "{video_id} standard={standard_lines} fallback={} provider={} elapsed={}ms external={} first-party={}",
            result.quality,
            result.provider,
            result.elapsed_ms,
            result.lookup_requests,
            result.first_party_requests
        );
    }
}

/// What each song of `SWIFTIFY_SONGS` ("id<TAB>title<TAB>artist<TAB>album<TAB>
/// duration in ms" to a line) gets from YouTube Music, from the sources asked
/// before lyrics that are known were held against theirs, and from those asked
/// since.
#[tokio::test]
#[ignore = "opt-in anonymous probe of the lyrics sources"]
async fn live_sources_probe() {
    const NOW: [&str; 8] = [
        "lyricsplus",
        "amll",
        "petitlyrics",
        "kugou",
        "netease",
        "lrclib",
        "qqmusic",
        "vocadb",
    ];
    let Some(list) = std::env::var_os("SWIFTIFY_SONGS") else {
        return;
    };
    let session = || {
        let transport = Arc::new(Transport::new().expect("transport"));
        transport.set_locale("ja");
        Session::new(transport, None)
    };
    let (before, now) = (session(), session());
    for line in std::fs::read_to_string(list).expect("songs").lines() {
        let fields: Vec<_> = line.split('\t').collect();
        let [id, title, artist, album, duration] = fields[..] else {
            continue;
        };
        let duration: u32 = duration.parse().unwrap_or(0);
        let own = now
            .catalogue(json!({"operation": "lyrics", "id": id}))
            .await
            .unwrap_or_default();
        let lines = own["lines"].as_array().map_or(0, Vec::len);
        let own_quality = match (lines, own["timed"].as_bool()) {
            (0, _) => "none",
            (_, Some(true)) => "line",
            _ => "plain",
        };
        let ask = |providers: &[&str]| {
            json!({"title": title, "artist": artist, "album": album, "durationMs": duration,
                   "videoId": id, "providers": providers})
        };
        let mut shown = Vec::new();
        for (session, known, providers) in
            [(&before, false, &PROVIDERS[..]), (&now, true, &NOW[..])]
        {
            // the sources were not asked at all for a song with timed lyrics
            let asked = known || own_quality != "line";
            let mut request = ask(providers);
            if known && lines > 0 {
                request["known"] = own.clone();
            }
            let count = session
                .transport()
                .lyric_requests
                .started
                .load(Ordering::Relaxed);
            let start = Instant::now();
            let reply = if asked {
                lookup(session, &request).await
            } else {
                Ok(json!({}))
            };
            let quality = reply.as_ref().map_or("error", |reply| {
                reply["sync"]
                    .as_str()
                    .filter(|_| {
                        reply["syncedLyrics"].is_string() || reply["plainLyrics"].is_string()
                    })
                    .unwrap_or("-")
            });
            let provider = reply
                .as_ref()
                .ok()
                .and_then(|reply| reply["provider"].as_str());
            shown.push(format!(
                "{quality}\t{}\t{}\t{}",
                provider.unwrap_or("-"),
                start.elapsed().as_millis(),
                session
                    .transport()
                    .lyric_requests
                    .started
                    .load(Ordering::Relaxed)
                    - count,
            ));
        }
        println!("{id}\t{title}\t{own_quality}\t{}\t{}", shown[0], shown[1]);
    }
}

/// Gathers songs to judge lyric timing by: what can be heard of each of them
/// without an account, and lyrics for it with the time of every word.
/// `SWIFTIFY_CORPUS` is a directory holding `songs.tsv`, a "title<TAB>artist"
/// to a line; each song's files are named after its video.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "opt-in anonymous collection of songs and word-timed lyrics"]
async fn live_timing_corpus() {
    use swiftify_native_audio::media::MediaCancellation;

    let Some(root) = std::env::var_os("SWIFTIFY_CORPUS").map(std::path::PathBuf::from) else {
        return;
    };
    let transport = Arc::new(Transport::new().expect("transport"));
    transport.set_locale("ja");
    let session = Session::new(transport, None);
    let music = super::super::YoutubeMusic::new(Some(root.join("cache"))).expect("music");
    let songs = std::fs::read_to_string(root.join("songs.tsv")).expect("songs.tsv");
    for line in songs.lines().filter(|line| !line.starts_with('#')) {
        let Some((title, artist)) = line.split_once('\t') else {
            continue;
        };
        let request =
            json!({"operation": "search", "filter": "songs", "query": format!("{title} {artist}")});
        let Ok(found) = session.catalogue(request).await else {
            println!("{title}\tno search");
            continue;
        };
        let Some(row) = found["items"].as_array().and_then(|rows| {
            rows.iter().take(5).find(|row| {
                super::title_matches_with_variants(title, row["name"].as_str().unwrap_or(""))
            })
        }) else {
            println!("{title}\tnot found");
            continue;
        };
        let field = |name: &str| row[name].as_str().unwrap_or("").to_owned();
        let (id, name, artists, album) = (
            field("id"),
            field("name"),
            field("artists"),
            field("albumName"),
        );
        let duration_ms = row["durationMs"].as_u64().unwrap_or(0) as u32;
        if root.join(format!("{id}.json")).exists() {
            continue;
        }
        let signature = Signature {
            title: &name,
            artist: &artists,
            album: &album,
            duration_ms,
            video_id: &id,
            providers: None,
        };
        let mut lyrics = serde_json::Map::new();
        for provider in [
            super::Provider::BiniLyrics,
            super::Provider::PaxSenix,
            super::Provider::LrcRed,
            super::Provider::BetterLyrics,
            super::Provider::LyricsPlus,
            super::Provider::PetitLyrics,
            super::Provider::NetEase,
            super::Provider::Kugou,
            super::Provider::Unison,
            super::Provider::Lrclib,
            super::Provider::QqMusic,
        ] {
            let started = Instant::now();
            let result = query_provider(&session, provider, &signature).await;
            let ms = started.elapsed().as_millis() as u64;
            lyrics.insert(
                provider.id().to_owned(),
                match result {
                    Ok(found) => json!({"ms": ms, "synced": found.synced, "plain": found.plain, "word": found.word_synced}),
                    Err(error) => json!({"ms": ms, "error": error.to_string()}),
                },
            );
        }
        let mut heard = 0;
        if let Ok(media) = music.small_media(&id).await {
            let path = root.join(format!("{id}.s16"));
            let part = tokio::task::spawn_blocking(move || {
                crate::hearing::hear_what_can_be(&media, &MediaCancellation::default())
            })
            .await
            .expect("join");
            if let Ok(samples) = part {
                heard = samples.len();
                let bytes: Vec<u8> = samples.into_iter().flat_map(i16::to_le_bytes).collect();
                std::fs::write(path, bytes).expect("write");
            }
        }
        let words: Vec<&String> = lyrics
            .iter()
            .filter(|(_, value)| value["word"] == true && value["synced"].is_string())
            .map(|(id, _)| id)
            .collect();
        println!(
            "{id}\t{name}\t{artists}\t{duration_ms}\theard {} s\t{words:?}",
            heard / 16_000
        );
        let record = json!({"id": id, "title": name, "artist": artists, "album": album, "durationMs": duration_ms,
                            "heardMs": heard as u64 / 16, "lyrics": lyrics});
        std::fs::write(root.join(format!("{id}.json")), record.to_string()).expect("write");
        tokio::time::sleep(std::time::Duration::from_secs(1)).await;
    }
}
