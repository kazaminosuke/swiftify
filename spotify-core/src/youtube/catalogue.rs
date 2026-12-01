// SPDX-License-Identifier: GPL-3.0-or-later
//
// Home response structure adapted from Caya innertube-rs at 8c212db:
// Copyright (c) 2021 LuanRT; Copyright (c) 2026 Caya8205 (MIT).
// Timed lyrics response structure adapted from ytmusicapi at 28e00dd:
// Copyright (c) 2026 sigma67 (MIT).

use std::collections::HashMap;

use super::{Session, YoutubeError, is_video_id};
mod collection;
mod playlist;
use serde::Serialize;
use serde_json::{Value, json};
use ytmapi_rs::{
    ProcessedResult,
    auth::BrowserToken,
    common::{
        AlbumID, ApiOutcome, ArtistChannelID, Explicit, LibraryStatus, LikeStatus, LyricsID,
        PlaylistID, SearchSuggestion, Thumbnail, VideoID, YoutubeID,
    },
    continuations::ParseFromContinuable,
    parse::{
        AlbumSong, ArtistSong, BasicSearchResultCommunityPlaylist, HistoryItem, ParseFrom,
        ParsedSongAlbum, ParsedSongArtist, PlaylistItem, SearchResultAlbum, SearchResultArtist,
        SearchResultPlaylist, SearchResultSong, TableListSong, WatchPlaylistTrack,
    },
    query::{
        AddHistoryItemQuery, EditSongLibraryStatusQuery, GetAlbumQuery, GetArtistQuery,
        GetContinuationsQuery, GetHistoryQuery, GetLibraryPlaylistsQuery, GetLibrarySongsQuery,
        GetLyricsIDQuery, GetLyricsQuery, GetPlaylistDetailsQuery, GetPlaylistTracksQuery,
        GetQuery, GetSearchSuggestionsQuery, GetSongTrackingUrlQuery, GetWatchPlaylistQuery,
        PostQuery, Query, RateSongQuery, SearchQuery,
        search::{AlbumsFilter, ArtistsFilter, BasicSearch, PlaylistsFilter, SongsFilter},
    },
};

type Parsed<Q> = <Q as Query<BrowserToken>>::Output;

fn processed<Q>(query: &Q, raw: Value) -> ytmapi_rs::Result<ProcessedResult<'_, Q>> {
    // A transport error has already been handled by the session. Keep response bodies
    // out of parser diagnostics, including potentially private catalogue data.
    Ok(ProcessedResult {
        query,
        source: String::new(),
        json: serde_json::from_value(raw).map_err(std::io::Error::from)?,
    })
}

fn parse_query<Q: Query<BrowserToken>>(query: &Q, raw: Value) -> ytmapi_rs::Result<Parsed<Q>> {
    Parsed::<Q>::parse_from(processed(query, raw)?)
}

pub(super) fn parse_page<Q>(
    query: &Q,
    raw: Value,
    continuing: bool,
) -> ytmapi_rs::Result<(Parsed<Q>, Option<String>)>
where
    Q: Query<BrowserToken> + PostQuery,
    Parsed<Q>: ParseFromContinuable<Q>,
{
    let (items, token) = if continuing {
        // This descriptor is only used to select the continuation parser. The real
        // cursor was already used by the session to obtain this response.
        let descriptor = GetContinuationsQuery::new_mock_unchecked(query);
        Parsed::<Q>::parse_continuation(processed(&descriptor, raw)?)?
    } else {
        Parsed::<Q>::parse_from_continuable(processed(query, raw)?)?
    };
    Ok((items, token.map(|token| token.get_raw().to_owned())))
}

fn duration_millis(text: &str) -> u32 {
    let mut parts = text.trim().split(':');
    let Some(hours_or_minutes) = parts.next().and_then(|part| part.parse::<u32>().ok()) else {
        return 0;
    };
    let Some(minutes_or_seconds) = parts.next().and_then(|part| part.parse::<u32>().ok()) else {
        return 0;
    };
    if minutes_or_seconds >= 60 {
        return 0;
    }
    let seconds = match parts.next() {
        None => hours_or_minutes
            .checked_mul(60)
            .and_then(|minutes| minutes.checked_add(minutes_or_seconds)),
        Some(part) => part
            .parse::<u32>()
            .ok()
            .filter(|seconds| *seconds < 60)
            .and_then(|seconds| {
                hours_or_minutes
                    .checked_mul(3600)?
                    .checked_add(minutes_or_seconds * 60 + seconds)
            }),
    };
    if parts.next().is_some() {
        return 0;
    }
    seconds
        .and_then(|value| value.checked_mul(1000))
        .filter(|value| *value <= i32::MAX as u32)
        .unwrap_or_default()
}

fn image_url(value: &str) -> Option<String> {
    let url = reqwest::Url::parse(value).ok()?;
    let host = url.host_str()?;
    (url.scheme() == "https"
        && url.username().is_empty()
        && url.password().is_none()
        && url.port().is_none()
        && (host == "ytimg.com"
            || host.ends_with(".ytimg.com")
            || host == "ggpht.com"
            || host.ends_with(".ggpht.com")
            || host == "googleusercontent.com"
            || host.ends_with(".googleusercontent.com")))
    .then(|| url.to_string())
}

fn thumbnail(thumbnails: &[Thumbnail]) -> Option<String> {
    thumbnails
        .iter()
        .filter_map(|item| image_url(&item.url).map(|url| (item.width, url)))
        .max_by_key(|(width, _)| *width)
        .map(|(_, url)| url)
}

fn square_google_image_url(url: &str) -> String {
    let Ok(parsed) = reqwest::Url::parse(url) else {
        return url.to_owned();
    };
    let Some(host) = parsed.host_str() else {
        return url.to_owned();
    };
    if !(host == "googleusercontent.com"
        || host.ends_with(".googleusercontent.com")
        || host == "ggpht.com"
        || host.ends_with(".ggpht.com"))
    {
        return url.to_owned();
    }
    let Some((prefix, params)) = url.rsplit_once('=') else {
        return url.to_owned();
    };
    // Google artist banner URLs carry `=w<W>-h<H>-...` (e.g. w2880-h1200-p-l90-rj).
    // Request the same image asset with a 1:1 square smart-crop like Search uses.
    let mut parts = params.split('-');
    let width = parts
        .next()
        .and_then(|seg| seg.strip_prefix('w'))
        .and_then(|digits| digits.parse::<u64>().ok());
    let height = parts
        .next()
        .and_then(|seg| seg.strip_prefix('h'))
        .and_then(|digits| digits.parse::<u64>().ok());
    if let (Some(w), Some(h)) = (width, height)
        && w > 0
        && h > 0
        && w * 4 > h * 5
    {
        return format!("{prefix}=w544-h544-p-l90-rj");
    }
    url.to_owned()
}

fn artist_avatar_url(thumbnails: &[Thumbnail]) -> Option<String> {
    let square = thumbnails
        .iter()
        .filter(|item| {
            item.width > 0
                && item.height > 0
                && item.width * 4 <= item.height * 5
                && item.height * 4 <= item.width * 5
        })
        .filter_map(|item| image_url(&item.url).map(|url| (item.width, url)))
        .max_by_key(|(width, _)| *width)
        .map(|(_, url)| url);
    if square.is_some() {
        return square;
    }
    thumbnails
        .iter()
        .filter_map(|item| {
            let url = image_url(&item.url)?;
            let normalized = if item.width > 0 && item.height > 0 && item.width * 4 > item.height * 5 {
                square_google_image_url(&url)
            } else {
                url
            };
            Some((item.width, normalized))
        })
        .max_by_key(|(width, _)| *width)
        .map(|(_, url)| url)
}

fn header_foreground_avatar(raw: &Value) -> Option<String> {
    [
        "/header/musicVisualHeaderRenderer/foregroundThumbnail/musicThumbnailRenderer/thumbnail/thumbnails",
        "/header/musicImmersiveHeaderRenderer/foregroundThumbnail/musicThumbnailRenderer/thumbnail/thumbnails",
    ]
    .into_iter()
    .find_map(|path| raw.pointer(path).and_then(Value::as_array))
    .and_then(|thumbnails| best_thumbnail_url(thumbnails))
}

fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 160
        && id
            .bytes()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, b'-' | b'_'))
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct ArtistLink {
    id: String,
    name: String,
    uri: String,
}

fn artist_links(artists: &[ParsedSongArtist]) -> Vec<ArtistLink> {
    artists
        .iter()
        .filter_map(|artist| {
            let id = artist.id.as_ref()?.get_raw();
            valid_id(id).then(|| ArtistLink {
                id: id.to_owned(),
                name: artist.name.clone(),
                uri: format!("youtube:artist:{id}"),
            })
        })
        .collect()
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Song {
    id: String,
    name: String,
    artists: String,
    uri: String,
    duration_ms: u32,
    #[serde(rename = "artworkURL", skip_serializing_if = "Option::is_none")]
    artwork_url: Option<String>,
    #[serde(skip_serializing_if = "String::is_empty")]
    album_name: String,
    #[serde(rename = "albumID", skip_serializing_if = "String::is_empty")]
    album_id: String,
    #[serde(rename = "albumURI", skip_serializing_if = "String::is_empty")]
    album_uri: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    artist_items: Vec<ArtistLink>,
    is_playable: bool,
    is_explicit: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    liked: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    disliked: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    saved: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    playlist_item_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    history_token: Option<String>,
}

impl Song {
    fn new(id: &str, name: String) -> Option<Self> {
        is_video_id(id).then(|| Self {
            id: id.to_owned(),
            uri: format!("youtube:track:{id}"),
            name,
            artists: String::new(),
            duration_ms: 0,
            artwork_url: None,
            album_name: String::new(),
            album_id: String::new(),
            album_uri: String::new(),
            artist_items: Vec::new(),
            is_playable: true,
            is_explicit: false,
            liked: None,
            disliked: None,
            saved: None,
            playlist_item_id: None,
            history_token: None,
        })
    }

    fn set_rating(&mut self, status: LikeStatus) {
        self.liked = Some(status == LikeStatus::Liked);
        self.disliked = Some(status == LikeStatus::Disliked);
    }

    fn set_album(&mut self, album: &ParsedSongAlbum) {
        self.set_album_by_id(album.id.get_raw(), &album.name);
    }

    fn set_album_by_id(&mut self, id: &str, name: &str) {
        self.album_name = name.to_owned();
        if valid_id(id) {
            self.album_id = id.to_owned();
            self.album_uri = format!("youtube:album:{id}");
        }
    }

    fn set_artists(&mut self, artists: &[ParsedSongArtist]) {
        self.artists = artists
            .iter()
            .map(|artist| artist.name.as_str())
            .collect::<Vec<_>>()
            .join(", ");
        self.artist_items = artist_links(artists);
    }
}

fn search_song(row: SearchResultSong) -> Option<Song> {
    let mut song = Song::new(row.video_id.get_raw(), row.title)?;
    song.artists = row.artist;
    song.duration_ms = duration_millis(&row.duration);
    song.artwork_url = thumbnail(&row.thumbnails);
    song.is_explicit = row.explicit == Explicit::IsExplicit;
    if let Some(album) = &row.album {
        song.set_album(album);
    }
    Some(song)
}

fn album_song(
    id: &str,
    name: &str,
    artists: &[ParsedSongArtist],
    cover: Option<&str>,
    row: AlbumSong,
) -> Option<Song> {
    let mut song = Song::new(row.video_id.get_raw(), row.title)?;
    song.set_album_by_id(id, name);
    song.set_artists(artists);
    song.duration_ms = duration_millis(&row.duration);
    song.artwork_url = cover.map(str::to_owned);
    song.is_explicit = row.explicit == Explicit::IsExplicit;
    song.set_rating(row.like_status);
    song.saved = row
        .library_management
        .map(|item| item.status == LibraryStatus::InLibrary);
    Some(song)
}

fn artist_song(row: ArtistSong) -> Option<Song> {
    let mut song = Song::new(row.video_id.get_raw(), row.title)?;
    song.set_album(&row.album);
    song.set_artists(&row.artists);
    song.is_explicit = row.explicit == Explicit::IsExplicit;
    song.set_rating(row.like_status);
    song.saved = row
        .library_management
        .map(|item| item.status == LibraryStatus::InLibrary);
    Some(song)
}

fn runs_text(value: &Value) -> String {
    if let Some(text) = value.get("simpleText").and_then(Value::as_str) {
        return text.to_owned();
    }
    value
        .get("runs")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|run| run.get("text").and_then(Value::as_str))
        .collect()
}

pub(super) fn best_thumbnail_url(thumbnails: &[Value]) -> Option<String> {
    thumbnails
        .iter()
        .filter_map(|thumb| {
            Some((
                thumb.get("width").and_then(Value::as_u64).unwrap_or(0),
                image_url(thumb.get("url")?.as_str()?)?,
            ))
        })
        .max_by_key(|(width, _)| *width)
        .map(|(_, url)| url)
}

fn artwork(item: &Value) -> Option<String> {
    [
        "/thumbnailRenderer/musicThumbnailRenderer/thumbnail/thumbnails",
        "/thumbnail/musicThumbnailRenderer/thumbnail/thumbnails",
    ]
    .into_iter()
    .find_map(|path| item.pointer(path).and_then(Value::as_array))
    .and_then(|thumbnails| best_thumbnail_url(thumbnails))
}

fn extract_artist_links(runs: &[Value]) -> Vec<ArtistLink> {
    let mut links = Vec::new();
    for run in runs {
        let Some(endpoint) = run.pointer("/navigationEndpoint/browseEndpoint") else {
            continue;
        };
        let Some(id) = endpoint.get("browseId").and_then(Value::as_str) else {
            continue;
        };
        let page_type = endpoint
            .pointer("/browseEndpointContextSupportedConfigs/browseEndpointContextMusicConfig/pageType")
            .and_then(Value::as_str);
        if !matches!(
            page_type,
            Some("MUSIC_PAGE_TYPE_ARTIST" | "MUSIC_PAGE_TYPE_USER_CHANNEL")
        ) && !(page_type.is_none() && id.starts_with("UC"))
        {
            continue;
        }
        let Some(name) = run.get("text").and_then(Value::as_str) else {
            continue;
        };
        if valid_id(id) && !name.is_empty() && !links.iter().any(|link: &ArtistLink| link.id == id) {
            links.push(ArtistLink {
                id: id.to_owned(),
                name: name.to_owned(),
                uri: format!("youtube:artist:{id}"),
            });
        }
    }
    links
}

fn extract_mrlir_album(mrlir: &Value, start_col: usize) -> Option<(String, String)> {
    for col in start_col..4 {
        let Some(runs) = mrlir
            .pointer(&format!("/flexColumns/{col}/musicResponsiveListItemFlexColumnRenderer/text/runs"))
            .and_then(Value::as_array)
        else {
            continue;
        };
        for run in runs {
            let Some(endpoint) = run.pointer("/navigationEndpoint/browseEndpoint") else {
                continue;
            };
            let page_type = endpoint
                .pointer("/browseEndpointContextSupportedConfigs/browseEndpointContextMusicConfig/pageType")
                .and_then(Value::as_str);
            let Some(id) = endpoint.get("browseId").and_then(Value::as_str) else {
                continue;
            };
            if (page_type == Some("MUSIC_PAGE_TYPE_ALBUM") || id.starts_with("MPRE"))
                && valid_id(id)
            {
                let name = run.get("text").and_then(Value::as_str).unwrap_or_default().to_owned();
                if !name.is_empty() {
                    return Some((id.to_owned(), name));
                }
            }
        }
    }
    None
}

fn parse_mrlir_song(mrlir: &Value) -> Option<Song> {
    if mrlir
        .get("musicItemRendererDisplayPolicy")
        .and_then(Value::as_str)
        == Some("MUSIC_ITEM_RENDERER_DISPLAY_POLICY_GREY_OUT")
    {
        return None;
    }
    let video_id = mrlir
        .pointer("/playlistItemData/videoId")
        .or_else(|| mrlir.pointer("/overlay/musicItemThumbnailOverlayRenderer/content/musicPlayButtonRenderer/playNavigationEndpoint/watchEndpoint/videoId"))
        .and_then(Value::as_str)?;
    let title = mrlir
        .pointer("/flexColumns/0/musicResponsiveListItemFlexColumnRenderer/text")
        .map(runs_text)?;
    let mut song = Song::new(video_id, title)?;
    song.artwork_url = artwork(mrlir);

    if let Some(runs1) = mrlir
        .pointer("/flexColumns/1/musicResponsiveListItemFlexColumnRenderer/text/runs")
        .and_then(Value::as_array)
    {
        song.artist_items = extract_artist_links(runs1);
        let full = runs1
            .iter()
            .filter_map(|run| run.get("text").and_then(Value::as_str))
            .collect::<String>();
        let segments: Vec<_> = full.split(" • ").map(str::trim).filter(|s| !s.is_empty()).collect();
        if !song.artist_items.is_empty() {
            song.artists = song
                .artist_items
                .iter()
                .map(|a| a.name.as_str())
                .collect::<Vec<_>>()
                .join(", ");
        } else if let Some(first) = segments.first() {
            // Skip media-type prefixes like "Video" / "Song" if a duration follows.
            let candidate = if segments.len() >= 3 && matches!(*first, "Video" | "Song" | "動画" | "曲") {
                segments[1]
            } else {
                first
            };
            song.artists = (*candidate).to_owned();
        }
        if let Some(last) = segments.last() {
            let ms = duration_millis(last);
            if ms > 0 {
                song.duration_ms = ms;
            }
        }
        if segments.len() >= 3 {
            let maybe_album = segments[segments.len() - 2];
            if !maybe_album.is_empty() && duration_millis(maybe_album) == 0 {
                song.album_name = maybe_album.to_owned();
            }
        }
    }
    if song.duration_ms == 0 {
        if let Some(fixed) = mrlir
            .pointer("/fixedColumns/0/musicResponsiveListItemFixedColumnRenderer/text")
            .map(runs_text)
        {
            song.duration_ms = duration_millis(&fixed);
        }
    }
    if let Some((album_id, album_name)) = extract_mrlir_album(mrlir, 1) {
        song.set_album_by_id(&album_id, &album_name);
    }
    song.is_explicit = mrlir
        .pointer("/badges")
        .and_then(Value::as_array)
        .is_some_and(|badges| {
            badges.iter().any(|badge| {
                badge.pointer("/musicInlineBadgeRenderer/icon/iconType").and_then(Value::as_str)
                    == Some("MUSIC_EXPLICIT_BADGE")
            })
        });
    if let Some(menu_items) = mrlir.pointer("/menu/menuRenderer/items").and_then(Value::as_array) {
        for item in menu_items {
            if let Some(status) = item
                .pointer("/menuServiceItemRenderer/serviceEndpoint/likeEndpoint/status")
                .and_then(Value::as_str)
            {
                match status {
                    "LIKE" => {}
                    "INDIFFERENT" => {
                        // A menu item offering "INDIFFERENT" reflects the opposite active toggle state.
                        let icon = item.pointer("/menuServiceItemRenderer/icon/iconType").and_then(Value::as_str);
                        if icon == Some("LIKE") {
                            song.liked = Some(true);
                        } else if icon == Some("DISLIKE") {
                            song.disliked = Some(true);
                        }
                    }
                    _ => {}
                }
            }
            if let Some(toggle) = item.get("toggleMenuServiceItemRenderer") {
                let default_icon = toggle.pointer("/defaultIcon/iconType").and_then(Value::as_str);
                let toggled = toggle
                    .pointer("/toggledServiceEndpoint/feedbackEndpoint/feedbackToken")
                    .is_some();
                if matches!(default_icon, Some("BOOKMARK_BORDER" | "BOOKMARK" | "LIBRARY_ADD" | "LIBRARY_SAVED")) {
                    song.saved = Some(matches!(default_icon, Some("BOOKMARK" | "LIBRARY_SAVED")) && toggled);
                }
            }
        }
    }
    Some(song)
}

fn shelf_continuation(shelf: &Value) -> Option<String> {
    shelf
        .pointer("/continuations/0/nextContinuationData/continuation")
        .and_then(Value::as_str)
        .filter(|c| !c.is_empty() && c.len() <= 4096)
        .map(str::to_owned)
}

fn find_search_shelf<'a>(response: &'a Value, continuing: bool) -> Option<&'a Value> {
    if continuing {
        return response.pointer("/continuationContents/musicShelfContinuation");
    }
    response
        .pointer("/contents/tabbedSearchResultsRenderer/tabs/0/tabRenderer/content/sectionListRenderer/contents")
        .and_then(Value::as_array)?
        .iter()
        .find_map(|section| section.get("musicShelfRenderer"))
}

fn search_songs_fallback(response: &Value, continuing: bool) -> Result<(Vec<Song>, Option<String>), YoutubeError> {
    let Some(shelf) = find_search_shelf(response, continuing) else {
        if !continuing
            && response
                .pointer("/contents/tabbedSearchResultsRenderer/tabs/0/tabRenderer/content/sectionListRenderer")
                .is_some()
        {
            return Ok((Vec::new(), None));
        }
        return Err(YoutubeError::Response);
    };
    let next = shelf_continuation(shelf);
    let songs = shelf
        .get("contents")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|item| item.get("musicResponsiveListItemRenderer").and_then(parse_mrlir_song))
        .collect();
    Ok((songs, next))
}

fn search_albums_fallback(response: &Value, continuing: bool) -> Result<Value, YoutubeError> {
    let Some(shelf) = find_search_shelf(response, continuing) else {
        if !continuing
            && response
                .pointer("/contents/tabbedSearchResultsRenderer/tabs/0/tabRenderer/content/sectionListRenderer")
                .is_some()
        {
            return Ok(json!({ "items": [], "continuation": null }));
        }
        return Err(YoutubeError::Response);
    };
    let next = shelf_continuation(shelf);
    let items: Vec<Value> = shelf
        .get("contents")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|item| {
            let mrlir = item.get("musicResponsiveListItemRenderer")?;
            let id = mrlir
                .pointer("/navigationEndpoint/browseEndpoint/browseId")
                .and_then(Value::as_str)
                .filter(|id| valid_id(id))?;
            let name = mrlir
                .pointer("/flexColumns/0/musicResponsiveListItemFlexColumnRenderer/text")
                .map(runs_text)?;
            let sub = mrlir
                .pointer("/flexColumns/1/musicResponsiveListItemFlexColumnRenderer/text")
                .map(runs_text)
                .unwrap_or_default();
            let parts: Vec<_> = sub.split(" • ").map(str::trim).filter(|s| !s.is_empty()).collect();
            let (artists, release_date) = match parts.as_slice() {
                [_, artist, year, ..] => ((*artist).to_owned(), (*year).to_owned()),
                [_, artist] => ((*artist).to_owned(), String::new()),
                _ => (sub, String::new()),
            };
            Some(json!({
                "kind": "album", "id": id, "uri": format!("youtube:album:{id}"),
                "name": name, "artists": artists, "artworkURL": artwork(mrlir),
                "releaseDate": release_date,
            }))
        })
        .collect();
    Ok(json!({ "items": items, "continuation": next }))
}

fn enrich_search_songs(songs: &mut [Song], response: &Value, continuing: bool) {
    let Some(shelf) = find_search_shelf(response, continuing) else {
        return;
    };
    let mut artist_map: HashMap<&str, Vec<ArtistLink>> = HashMap::new();
    for item in shelf.get("contents").and_then(Value::as_array).into_iter().flatten() {
        let Some(mrlir) = item.get("musicResponsiveListItemRenderer") else {
            continue;
        };
        let Some(video_id) = [
            "/playlistItemData/videoId",
            "/overlay/musicItemThumbnailOverlayRenderer/content/musicPlayButtonRenderer/playNavigationEndpoint/watchEndpoint/videoId",
            "/flexColumns/0/musicResponsiveListItemFlexColumnRenderer/text/runs/0/navigationEndpoint/watchEndpoint/videoId",
        ]
        .into_iter()
        .find_map(|path| mrlir.pointer(path).and_then(Value::as_str))
        else {
            continue;
        };
        let links = [1usize, 2usize]
            .into_iter()
            .filter_map(|col| {
                mrlir
                    .pointer(&format!("/flexColumns/{col}/musicResponsiveListItemFlexColumnRenderer/text/runs"))
                    .and_then(Value::as_array)
            })
            .map(|runs| extract_artist_links(runs))
            .find(|links| !links.is_empty())
            .unwrap_or_default();
        if !links.is_empty() {
            artist_map.insert(video_id, links);
        }
    }
    for song in songs {
        if song.artist_items.is_empty()
            && let Some(links) = artist_map.get(song.id.as_str())
        {
            song.artist_items = links.clone();
        }
    }
}

fn enrich_watch_songs(songs: &mut [Song], response: &Value, continuing: bool) {
    let contents = if continuing {
        response.pointer("/continuationContents/playlistPanelContinuation/contents")
    } else {
        response.pointer("/contents/singleColumnMusicWatchNextResultsRenderer/tabbedRenderer/watchNextTabbedResultsRenderer/tabs/0/tabRenderer/content/musicQueueRenderer/content/playlistPanelRenderer/contents")
    };
    let Some(rows) = contents.and_then(Value::as_array) else {
        return;
    };
    let mut artist_map: HashMap<&str, Vec<ArtistLink>> = HashMap::new();
    for row in rows {
        let Some(panel) = row
            .get("playlistPanelVideoRenderer")
            .or_else(|| row.pointer("/playlistPanelVideoWrapperRenderer/primaryRenderer/playlistPanelVideoRenderer"))
        else {
            continue;
        };
        let Some(vid) = panel.get("videoId").and_then(Value::as_str) else {
            continue;
        };
        let links = ["/longBylineText/runs", "/shortBylineText/runs"]
            .into_iter()
            .filter_map(|path| panel.pointer(path).and_then(Value::as_array))
            .map(|runs| extract_artist_links(runs))
            .find(|links| !links.is_empty())
            .unwrap_or_default();
        if !links.is_empty() {
            artist_map.insert(vid, links);
        }
    }
    for song in songs {
        if song.artist_items.is_empty()
            && let Some(links) = artist_map.get(song.id.as_str())
        {
            song.artist_items = links.clone();
        }
    }
}

fn parse_library_songs_fallback(response: &Value, continuing: bool) -> Result<Value, YoutubeError> {
    let shelf = if continuing {
        response.pointer("/continuationContents/musicShelfContinuation")
    } else {
        response
            .pointer("/contents/singleColumnBrowseResultsRenderer/tabs/0/tabRenderer/content/sectionListRenderer/contents")
            .and_then(Value::as_array)
            .and_then(|sections| {
                sections.iter().find_map(|section| {
                    section.get("musicShelfRenderer").or_else(|| {
                        section
                            .pointer("/itemSectionRenderer/contents")
                            .and_then(Value::as_array)
                            .and_then(|inner| inner.iter().find_map(|row| row.get("musicShelfRenderer")))
                    })
                })
            })
    };
    let Some(shelf) = shelf else {
        if !continuing
            && response
                .pointer("/contents/singleColumnBrowseResultsRenderer/tabs/0/tabRenderer/content/sectionListRenderer")
                .is_some()
        {
            return Ok(json!({ "items": [], "continuation": null }));
        }
        return Err(YoutubeError::Response);
    };
    let next = shelf_continuation(shelf);
    let items: Vec<Song> = shelf
        .get("contents")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|row| row.get("musicResponsiveListItemRenderer").and_then(parse_mrlir_song))
        .collect();
    Ok(rows(items.into_iter(), next))
}

fn home_item(value: &Value) -> Option<Value> {
    let item = value
        .get("musicTwoRowItemRenderer")
        .or_else(|| value.get("musicResponsiveListItemRenderer"))
        .or_else(|| value.get("musicCardShelfRenderer"))?;
    let title = item.get("title").or_else(|| {
        item.pointer("/flexColumns/0/musicResponsiveListItemFlexColumnRenderer/text")
    })?;
    let name = runs_text(title);
    if name.trim().is_empty() {
        return None;
    }
    let endpoint = item
        .get("navigationEndpoint")
        .or_else(|| title.pointer("/runs/0/navigationEndpoint"));
    let subtitle = item
        .get("subtitle")
        .or_else(|| item.pointer("/flexColumns/1/musicResponsiveListItemFlexColumnRenderer/text"))
        .map(runs_text)
        .unwrap_or_default();
    if let Some(browse) = endpoint.and_then(|end| end.get("browseEndpoint")) {
        let id = browse.get("browseId")?.as_str()?;
        if !valid_id(id) {
            return None;
        }
        let kind = match browse
            .pointer(
                "/browseEndpointContextSupportedConfigs/browseEndpointContextMusicConfig/pageType",
            )
            .and_then(Value::as_str)
        {
            Some("MUSIC_PAGE_TYPE_ALBUM") => "album",
            Some("MUSIC_PAGE_TYPE_ARTIST" | "MUSIC_PAGE_TYPE_USER_CHANNEL") => "artist",
            Some("MUSIC_PAGE_TYPE_PLAYLIST") => "playlist",
            None if id.starts_with("VL") => "playlist",
            _ => return None,
        };
        return Some(
            json!({ "kind": kind, "id": id, "uri": format!("youtube:{kind}:{id}"),
            "name": name, "artists": subtitle, "artworkURL": artwork(item) }),
        );
    }

    let id = [
        endpoint.and_then(|end| end.pointer("/watchEndpoint/videoId")),
        item.pointer("/playlistItemData/videoId"),
        item.pointer("/overlay/musicItemThumbnailOverlayRenderer/content/musicPlayButtonRenderer/playNavigationEndpoint/watchEndpoint/videoId"),
    ].into_iter().flatten().find_map(Value::as_str)?;
    let mut song = Song::new(id, name)?;
    let subtitle_runs = item
        .pointer("/subtitle/runs")
        .or_else(|| item.pointer("/flexColumns/1/musicResponsiveListItemFlexColumnRenderer/text/runs"))
        .and_then(Value::as_array);
    if let Some(runs) = subtitle_runs {
        let links = extract_artist_links(runs);
        if !links.is_empty() {
            song.artists = links
                .iter()
                .map(|artist| artist.name.as_str())
                .collect::<Vec<_>>()
                .join(", ");
            song.artist_items = links;
        }
    }
    if song.artists.is_empty() {
        // Strip trailing view/play counts from home cards when artist links are absent.
        let cleaned: Vec<&str> = subtitle
            .split('•')
            .map(str::trim)
            .filter(|part| {
                let lower = part.to_ascii_lowercase();
                !part.is_empty()
                    && !matches!(lower.as_str(), "song" | "video" | "曲" | "動画")
                    && !lower.contains("play")
                    && !lower.contains("view")
                    && !part.contains("回視聴")
                    && !part.contains("回再生")
            })
            .collect();
        song.artists = if cleaned.is_empty() {
            subtitle
        } else {
            cleaned.join(", ")
        };
    }
    if let Some((album_id, album_name)) = extract_mrlir_album(item, 1) {
        song.set_album_by_id(&album_id, &album_name);
    }
    song.artwork_url = artwork(item);
    Some(json!({ "kind": "song", "song": song }))
}

fn search_section_cards(raw: &Value) -> impl Iterator<Item = Value> {
    raw.pointer("/contents/tabbedSearchResultsRenderer/tabs/0/tabRenderer/content/sectionListRenderer/contents")
        .and_then(Value::as_array).into_iter().flatten().flat_map(|section| {
            let cards = section.pointer("/itemSectionRenderer/contents")
                .or_else(|| section.pointer("/musicShelfRenderer/contents"))
                .and_then(Value::as_array);
            cards.map_or_else(|| std::slice::from_ref(section), Vec::as_slice).iter()
        }).filter_map(home_item)
}

fn home_page(response: &Value) -> Option<Value> {
    let initial = response.pointer("/contents/singleColumnBrowseResultsRenderer/tabs/0/tabRenderer/content/sectionListRenderer");
    let continuation = response.pointer("/continuationContents/sectionListContinuation");
    let container = initial.or(continuation)?;
    let rows = container.get("contents")?.as_array()?;
    let shelves: Vec<_> = rows
        .iter()
        .filter_map(|row| {
            let shelf = row
                .get("musicCarouselShelfRenderer")
                .or_else(|| row.get("musicShelfRenderer"))?;
            let items: Vec<_> = shelf
                .get("contents")?
                .as_array()?
                .iter()
                .filter_map(home_item)
                .collect();
            if items.is_empty() {
                return None;
            }
            let header = shelf
                .pointer("/header/musicCarouselShelfBasicHeaderRenderer")
                .or_else(|| shelf.pointer("/header/musicShelfHeaderRenderer"));
            let title = header
                .and_then(|value| value.get("title"))
                .map(runs_text)
                .unwrap_or_default();
            let subtitle = header
                .and_then(|value| value.get("strapline"))
                .map(runs_text)
                .unwrap_or_default();
            Some(json!({ "title": title, "subtitle": subtitle, "items": items }))
        })
        .collect();
    // This is specifically the feed's cursor. Shelf cursors can appear earlier
    // in the same response and represent independent navigation.
    let cursor = container
        .pointer("/continuations/0/nextContinuationData/continuation")
        .or_else(|| {
            rows.last()?
                .pointer("/continuationItemRenderer/continuationEndpoint/continuationCommand/token")
        })
        .and_then(Value::as_str);
    Some(json!({ "shelves": shelves, "continuation": cursor }))
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct LyricLine {
    text: String,
    start_ms: Option<u64>,
    end_ms: Option<u64>,
}

fn lyric_time(value: &Value) -> Option<u64> {
    value.as_u64().or_else(|| value.as_str()?.parse().ok())
}

fn parse_timed_lyrics(response: &Value) -> Option<Value> {
    let data = response.pointer(
        "/contents/elementRenderer/newElement/type/componentType/model/timedLyricsModel/lyricsData",
    )?;
    let rows: Vec<_> = data
        .get("timedLyricsData")?
        .as_array()?
        .iter()
        .filter_map(|line| {
            let text = line.get("lyricLine")?.as_str()?.to_owned();
            let interval = line.get("cueRange").and_then(|cue| {
                let start = lyric_time(cue.get("startTimeMilliseconds")?)?;
                let end = lyric_time(cue.get("endTimeMilliseconds")?)?;
                (start <= end).then_some((start, end))
            });
            Some(LyricLine {
                text,
                start_ms: interval.map(|(start, _)| start),
                end_ms: interval.map(|(_, end)| end),
            })
        })
        .collect();
    let timed = rows.iter().any(|row| row.start_ms.is_some());
    let source = data
        .get("sourceMessage")
        .map(|value| {
            value
                .as_str()
                .map(str::to_owned)
                .unwrap_or_else(|| runs_text(value))
        })
        .unwrap_or_default();
    (!rows.is_empty()).then(|| json!({ "lines": rows, "source": source, "timed": timed }))
}

fn library_song(row: TableListSong) -> Option<Song> {
    let mut song = Song::new(row.video_id.get_raw(), row.title)?;
    song.set_album(&row.album);
    song.set_artists(&row.artists);
    song.duration_ms = duration_millis(&row.duration);
    song.artwork_url = thumbnail(&row.thumbnails);
    song.is_playable = row.is_available;
    song.is_explicit = row.explicit == Explicit::IsExplicit;
    song.set_rating(row.like_status);
    song.saved = row
        .library_management
        .map(|item| item.status == LibraryStatus::InLibrary);
    Some(song)
}

fn playlist_song(row: PlaylistItem) -> Option<Song> {
    match row {
        PlaylistItem::Song(row) => {
            let mut song = Song::new(row.video_id.get_raw(), row.title)?;
            song.set_album(&row.album);
            song.set_artists(&row.artists);
            song.duration_ms = duration_millis(&row.duration);
            song.artwork_url = thumbnail(&row.thumbnails);
            song.is_playable = row.is_available;
            song.is_explicit = row.explicit == Explicit::IsExplicit;
            song.set_rating(row.like_status);
            song.saved = row
                .library_management
                .map(|item| item.status == LibraryStatus::InLibrary);
            Some(song)
        }
        PlaylistItem::Video(row) => {
            let mut song = Song::new(row.video_id.get_raw(), row.title)?;
            song.artists = row.channel_name.clone();
            if let Some(channel_id) = row.channel_id.as_ref().map(|id| id.get_raw())
                && valid_id(channel_id)
                && !row.channel_name.trim().is_empty()
            {
                song.artist_items.push(ArtistLink {
                    id: channel_id.to_owned(),
                    name: row.channel_name,
                    uri: format!("youtube:artist:{channel_id}"),
                });
            }
            song.duration_ms = duration_millis(&row.duration);
            song.artwork_url = thumbnail(&row.thumbnails);
            song.is_playable = row.is_available;
            song.set_rating(row.like_status);
            Some(song)
        }
        PlaylistItem::UploadSong(row) => {
            let mut song = Song::new(row.video_id.get_raw(), row.title)?;
            song.artists = row
                .artists
                .iter()
                .map(|row| row.name.as_str())
                .collect::<Vec<_>>()
                .join(", ");
            song.duration_ms = duration_millis(&row.duration);
            song.artwork_url = thumbnail(&row.thumbnails);
            song.set_rating(row.like_status);
            Some(song)
        }
        PlaylistItem::Episode(_) => None,
    }
}

fn history_song(row: HistoryItem) -> Option<Song> {
    match row {
        HistoryItem::Song(row) => {
            let mut song = Song::new(row.video_id.get_raw(), row.title)?;
            song.set_album(&row.album);
            song.set_artists(&row.artists);
            song.duration_ms = duration_millis(&row.duration);
            song.artwork_url = thumbnail(&row.thumbnails);
            song.is_playable = row.is_available;
            song.is_explicit = row.explicit == Explicit::IsExplicit;
            song.set_rating(row.like_status);
            song.saved = row
                .library_management
                .map(|item| item.status == LibraryStatus::InLibrary);
            let token = row.feedback_token_remove.get_raw();
            if !token.is_empty() && token.len() <= 4096 && token.bytes().all(|ch| ch.is_ascii_graphic()) {
                song.history_token = Some(token.to_owned());
            }
            Some(song)
        }
        HistoryItem::Video(row) => {
            let mut song = Song::new(row.video_id.get_raw(), row.title)?;
            song.artists = row.channel_name.clone();
            let channel_id = row.channel_id.get_raw();
            if valid_id(channel_id) && !row.channel_name.trim().is_empty() {
                song.artist_items.push(ArtistLink {
                    id: channel_id.to_owned(),
                    name: row.channel_name,
                    uri: format!("youtube:artist:{channel_id}"),
                });
            }
            song.duration_ms = duration_millis(&row.duration);
            song.artwork_url = thumbnail(&row.thumbnails);
            song.is_playable = row.is_available;
            song.set_rating(row.like_status);
            Some(song)
        }
        HistoryItem::UploadSong(row) => {
            let mut song = Song::new(row.video_id.get_raw(), row.title)?;
            song.artists = row
                .artists
                .iter()
                .map(|row| row.name.as_str())
                .collect::<Vec<_>>()
                .join(", ");
            song.duration_ms = duration_millis(&row.duration);
            song.artwork_url = thumbnail(&row.thumbnails);
            song.set_rating(row.like_status);
            Some(song)
        }
        HistoryItem::Episode(_) => None,
    }
}

fn rating_acknowledged(_operation: &str, response: &Value) -> bool {
    if response.get("error").is_some_and(Value::is_object) {
        return false;
    }
    if let Some(actions) = response.get("actions").and_then(Value::as_array) {
        if actions
            .iter()
            .any(|action| action.get("addToToastAction").is_some_and(Value::is_object))
        {
            return true;
        }
        if actions
            .iter()
            .any(|action| action.get("runAttestationCommand").is_some_and(Value::is_object))
        {
            return false;
        }
    }
    response
        .get("responseContext")
        .is_some_and(Value::is_object)
}

fn radio_song(row: WatchPlaylistTrack) -> Option<Song> {
    let mut song = Song::new(row.video_id.get_raw(), row.title)?;
    song.artists = row.author;
    song.duration_ms = duration_millis(&row.duration);
    song.artwork_url = thumbnail(&row.thumbnails);
    Some(song)
}

fn rows(items: impl Iterator<Item = Song>, continuation: Option<String>) -> Value {
    json!({ "items": items.collect::<Vec<_>>(), "continuation": continuation })
}

fn playlist_card(id: &str, title: String, author: String, pictures: &[Thumbnail]) -> Option<Value> {
    valid_id(id).then(|| {
        json!({
            "kind": "playlist", "id": id, "uri": format!("youtube:playlist:{id}"),
            "name": title, "ownerName": author, "artworkURL": thumbnail(pictures),
        })
    })
}

fn search_album(row: SearchResultAlbum) -> Option<Value> {
    let id = row.album_id.get_raw();
    valid_id(id).then(|| {
        json!({
            "kind": "album", "id": id, "uri": format!("youtube:album:{id}"),
            "name": row.title, "artists": row.artist, "artworkURL": thumbnail(&row.thumbnails),
            "releaseDate": row.year,
        })
    })
}

fn search_artist(row: SearchResultArtist) -> Option<Value> {
    let id = row.browse_id.get_raw();
    valid_id(id).then(|| {
        json!({
            "kind": "artist", "id": id, "uri": format!("youtube:artist:{id}"),
            "name": row.artist, "artworkURL": thumbnail(&row.thumbnails),
        })
    })
}

fn search_playlist(row: SearchResultPlaylist) -> Option<Value> {
    match row {
        SearchResultPlaylist::Featured(row) => playlist_card(
            row.playlist_id.get_raw(),
            row.title,
            row.author,
            &row.thumbnails,
        ),
        SearchResultPlaylist::Community(row) => playlist_card(
            row.playlist_id.get_raw(),
            row.title,
            row.author,
            &row.thumbnails,
        ),
        _ => None,
    }
}

fn search_term(request: &Value) -> Result<&str, YoutubeError> {
    request
        .get("query")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|term| !term.is_empty() && term.len() <= 2048)
        .ok_or(YoutubeError::InvalidRequest)
}

fn search_predictions(items: Vec<SearchSuggestion>) -> Vec<String> {
    let mut suggestions = Vec::new();
    for item in items {
        let text = item.get_text();
        let clean = text.trim();
        if !clean.is_empty()
            && clean.len() <= 256
            && !clean.chars().any(char::is_control)
            && !suggestions.iter().any(|existing| existing == clean)
        {
            suggestions.push(clean.to_owned());
            if suggestions.len() == 6 {
                break;
            }
        }
    }
    suggestions
}

fn request_id<'a>(value: &'a Value, key: &str, kind: &str) -> Result<&'a str, YoutubeError> {
    let raw = value
        .get(key)
        .and_then(Value::as_str)
        .ok_or(YoutubeError::InvalidRequest)?;
    let id = raw
        .strip_prefix("youtube:")
        .and_then(|uri| uri.split_once(':'))
        .filter(|(prefix, _)| *prefix == kind)
        .map_or(raw, |(_, id)| id);
    valid_id(id)
        .then_some(id)
        .ok_or(YoutubeError::InvalidRequest)
}

fn request_cursor(request: &Value) -> Result<Option<&str>, YoutubeError> {
    match request.get("continuation") {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(cursor))
            if !cursor.is_empty()
                && cursor.len() <= 8192
                && cursor.bytes().all(|c| c.is_ascii_graphic()) =>
        {
            Ok(Some(cursor))
        }
        Some(_) => Err(YoutubeError::InvalidRequest),
    }
}

impl Session {
    async fn catalogue_response(
        &self,
        query: &impl PostQuery,
        continuation: Option<&str>,
    ) -> Result<Value, YoutubeError> {
        let query_params = query.params();
        let mut params: Vec<_> = query_params
            .iter()
            .map(|(key, value)| (*key, value.as_ref()))
            .collect();
        if let Some(cursor) = continuation {
            params.extend([("ctoken", cursor), ("continuation", cursor)]);
        }
        self.post(query.path(), &params, Value::Object(query.header()))
            .await
    }

    async fn catalogue_query<Q>(&self, query: &Q) -> Result<Parsed<Q>, YoutubeError>
    where
        Q: Query<BrowserToken> + PostQuery,
    {
        let raw = self.catalogue_response(query, None).await?;
        parse_query(query, raw).map_err(|_| YoutubeError::Response)
    }

    async fn catalogue_page<Q>(
        &self,
        query: &Q,
        continuation: Option<&str>,
    ) -> Result<(Parsed<Q>, Option<String>), YoutubeError>
    where
        Q: Query<BrowserToken> + PostQuery,
        Parsed<Q>: ParseFromContinuable<Q>,
    {
        let raw = self.catalogue_response(query, continuation).await?;
        parse_page(query, raw, continuation.is_some()).map_err(|_| YoutubeError::Response)
    }

    async fn catalogue_search_all(&self, term: &str) -> Result<Value, YoutubeError> {
        let all_query = SearchQuery::<BasicSearch>::from(term);
        let song_query = SearchQuery::new_filtered(term, SongsFilter);
        let (raw, raw_songs) = tokio::try_join!(
            self.catalogue_response(&all_query, None),
            self.catalogue_response(&song_query, None),
        )?;
        let (tracks, next) = match parse_page(&song_query, raw_songs.clone(), false) {
            Ok((items, next)) => {
                let mut songs: Vec<_> = items.into_iter().filter_map(search_song).collect();
                enrich_search_songs(&mut songs, &raw_songs, false);
                (songs, next)
            }
            Err(_) => search_songs_fallback(&raw_songs, false)?,
        };
        let mut albums = Vec::new();
        let mut artists = Vec::new();
        let mut playlists = Vec::new();
        // Reuse the pinned mixed-search parser for the Music shelves it recognizes.
        if let Ok(found) = parse_query(&all_query, raw.clone()) {
            albums.extend(found.albums.into_iter().filter_map(search_album));
            artists.extend(found.artists.into_iter().filter_map(search_artist));
            playlists.extend(found.featured_playlists.into_iter().filter_map(|row| {
                playlist_card(
                    row.playlist_id.get_raw(),
                    row.title,
                    row.author,
                    &row.thumbnails,
                )
            }));
            playlists.extend(found.community_playlists.into_iter().filter_map(|row| {
                let BasicSearchResultCommunityPlaylist::Playlist(row) = row else {
                    return None;
                };
                playlist_card(
                    row.playlist_id.get_raw(),
                    row.title,
                    row.author,
                    &row.thumbnails,
                )
            }));
        }
        for card in search_section_cards(&raw) {
            let collection = match card["kind"].as_str() {
                Some("album") => &mut albums,
                Some("artist") => &mut artists,
                Some("playlist") => &mut playlists,
                _ => continue,
            };
            if !collection.iter().any(|other| other["id"] == card["id"]) {
                collection.push(card);
            }
        }
        let mut songs = tracks;
        for song in &mut songs {
            if song.artist_items.is_empty()
                && let Some(artist) = artists
                    .iter()
                    .find(|artist| artist["name"].as_str() == Some(song.artists.as_str()))
            {
                if let (Some(id), Some(name), Some(uri)) = (
                    artist["id"].as_str(),
                    artist["name"].as_str(),
                    artist["uri"].as_str(),
                ) {
                    song.artist_items.push(ArtistLink {
                        id: id.into(),
                        name: name.into(),
                        uri: uri.into(),
                    });
                }
            }
        }
        Ok(
            json!({ "items": songs, "albums": albums, "artists": artists,
                  "playlists": playlists, "continuation": next }),
        )
    }

    async fn catalogue_search_cards<Q, T>(
        &self,
        query: &Q,
        continuation: Option<&str>,
        convert: impl FnMut(T) -> Option<Value>,
    ) -> Result<Value, YoutubeError>
    where
        Q: Query<BrowserToken, Output = Vec<T>> + PostQuery,
        Vec<T>: ParseFromContinuable<Q>,
    {
        let (items, next) = self.catalogue_page(query, continuation).await?;
        let items: Vec<_> = items.into_iter().filter_map(convert).collect();
        Ok(json!({ "items": items, "continuation": next }))
    }

    async fn fetch_album(&self, id: &str) -> Result<ytmapi_rs::parse::GetAlbum, YoutubeError> {
        let query = GetAlbumQuery::new(AlbumID::from_raw(id));
        let mut raw = self.catalogue_response(&query, None).await?;
        // Normalize localized release labels (e.g. Japanese UI responses) so AlbumType parses cleanly.
        if let Some(cat) = raw
            .pointer_mut("/contents/twoColumnBrowseResultsRenderer/tabs/0/tabRenderer/content/sectionListRenderer/contents/0/musicResponsiveHeaderRenderer/subtitle/runs/0/text")
            && let Some(text) = cat.as_str()
        {
            match text {
                "アルバム" => *cat = json!("Album"),
                "シングル" => *cat = json!("Single"),
                _ => {}
            }
        }
        parse_query(&query, raw).map_err(|_| YoutubeError::Response)
    }

    async fn catalogue_album(&self, id: &str) -> Result<Value, YoutubeError> {
        let album = self.fetch_album(id).await?;
        let cover = thumbnail(&album.thumbnails);
        let items: Vec<_> = album
            .tracks
            .into_iter()
            .filter_map(|row| album_song(id, &album.title, &album.artists, cover.as_deref(), row))
            .collect();
        let mut result = json!({
            "id": id, "title": album.title, "description": album.description,
            "artworkURL": cover, "artists": artist_links(&album.artists), "items": items,
            "year": album.year,
            "category": match album.category {
                ytmapi_rs::common::AlbumType::Single => "single",
                ytmapi_rs::common::AlbumType::EP => "ep",
                _ => "album",
            },
        });
        if self.is_authenticated() && album.audio_playlist_id.is_some() {
            result["saved"] = Value::Bool(album.library_status == LibraryStatus::InLibrary);
        }
        Ok(result)
    }

    async fn catalogue_artist(&self, id: &str) -> Result<Value, YoutubeError> {
        let query = GetArtistQuery::new(ArtistChannelID::from_raw(id));
        let mut raw = self.catalogue_response(&query, None).await?;
        // Collect thumbnails and artist links from the raw Top Songs shelf before ytmapi-rs strips them.
        let raw_song_rows = raw
            .pointer("/contents/singleColumnBrowseResultsRenderer/tabs/0/tabRenderer/content/sectionListRenderer/contents")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|section| section.pointer("/musicShelfRenderer/contents").and_then(Value::as_array))
            .flatten()
            .filter_map(|entry| entry.get("musicResponsiveListItemRenderer").and_then(parse_mrlir_song))
            .collect::<Vec<_>>();
        let raw_by_id: HashMap<&str, &Song> = raw_song_rows.iter().map(|s| (s.id.as_str(), s)).collect();

        // Extract raw carousel shelves before any header rewrite so localized UI titles work too.
        let mut raw_albums = Vec::new();
        let mut raw_albums_params = None;
        let mut raw_singles_params = None;
        if let Some(sections) = raw
            .pointer("/contents/singleColumnBrowseResultsRenderer/tabs/0/tabRenderer/content/sectionListRenderer/contents")
            .and_then(Value::as_array)
        {
            for section in sections {
                let Some(carousel) = section.get("musicCarouselShelfRenderer") else {
                    continue;
                };
                let title_text = carousel
                    .pointer("/header/musicCarouselShelfBasicHeaderRenderer/title")
                    .map(runs_text)
                    .unwrap_or_default();
                let lower = title_text.to_ascii_lowercase();
                let kind = if lower == "albums" || title_text == "アルバム" {
                    "album"
                } else if lower.contains("single") || title_text.contains("シングル") {
                    "single"
                } else {
                    continue;
                };
                let params = carousel
                    .pointer("/header/musicCarouselShelfBasicHeaderRenderer/moreContentButton/buttonRenderer/navigationEndpoint/browseEndpoint/params")
                    .or_else(|| carousel.pointer("/header/musicCarouselShelfBasicHeaderRenderer/title/runs/0/navigationEndpoint/browseEndpoint/params"))
                    .and_then(Value::as_str)
                    .filter(|p| !p.is_empty() && p.len() <= 4096 && p.bytes().all(|b| b.is_ascii_graphic()))
                    .map(str::to_owned);
                if kind == "album" && raw_albums_params.is_none() {
                    raw_albums_params = params;
                } else if kind == "single" && raw_singles_params.is_none() {
                    raw_singles_params = params;
                }
                for item in carousel.get("contents").and_then(Value::as_array).into_iter().flatten() {
                    let Some(card) = item.get("musicTwoRowItemRenderer") else {
                        continue;
                    };
                    let Some(album_id) = card
                        .pointer("/navigationEndpoint/browseEndpoint/browseId")
                        .or_else(|| card.pointer("/title/runs/0/navigationEndpoint/browseEndpoint/browseId"))
                        .and_then(Value::as_str)
                        .filter(|aid| valid_id(aid))
                    else {
                        continue;
                    };
                    let name = card.get("title").map(runs_text).unwrap_or_default();
                    let sub = card.get("subtitle").map(runs_text).unwrap_or_default();
                    let year = sub.split('•').map(str::trim).last().unwrap_or_default().to_owned();
                    raw_albums.push(json!({
                        "kind": "album", "id": album_id, "uri": format!("youtube:album:{album_id}"),
                        "name": name, "artworkURL": artwork(card),
                        "releaseDate": year, "category": kind,
                    }));
                }
            }
        }
        // Normalize carousel headings in a clone if needed so ytmapi-rs parses artist metadata under non-English locales.
        if let Some(sections) = raw
            .pointer_mut("/contents/singleColumnBrowseResultsRenderer/tabs/0/tabRenderer/content/sectionListRenderer/contents")
            .and_then(Value::as_array_mut)
        {
            for section in sections {
                if let Some(title_run) = section.pointer_mut("/musicCarouselShelfRenderer/header/musicCarouselShelfBasicHeaderRenderer/title/runs/0/text")
                    && let Some(text) = title_run.as_str()
                {
                    if text == "アルバム" {
                        *title_run = json!("Albums");
                    } else if text == "シングルと EP" || text == "シングル" {
                        *title_run = json!("Singles");
                    }
                }
            }
        }

        let artist = parse_query(&query, raw.clone()).map_err(|_| YoutubeError::Response)?;
        let songs_playlist = artist
            .top_releases
            .songs
            .as_ref()
            .map(|shelf| shelf.browse_id.get_raw().to_owned())
            .filter(|id| valid_id(id));
        let artist_name = artist.name.clone();
        let songs = artist
            .top_releases
            .songs
            .into_iter()
            .flat_map(|shelf| shelf.results)
            .filter_map(|row| {
                let mut song = artist_song(row)?;
                if let Some(rich) = raw_by_id.get(song.id.as_str()) {
                    if song.artwork_url.is_none() {
                        song.artwork_url = rich.artwork_url.clone();
                    }
                    if song.duration_ms == 0 && rich.duration_ms > 0 {
                        song.duration_ms = rich.duration_ms;
                    }
                    if song.artist_items.is_empty() && !rich.artist_items.is_empty() {
                        song.artist_items = rich.artist_items.clone();
                    }
                    if song.album_id.is_empty() && !rich.album_id.is_empty() {
                        song.album_id = rich.album_id.clone();
                        song.album_uri = rich.album_uri.clone();
                    }
                }
                if song.artist_items.is_empty() && valid_id(id) && !artist_name.is_empty() {
                    song.artist_items.push(ArtistLink {
                        id: id.to_owned(),
                        name: artist_name.clone(),
                        uri: format!("youtube:artist:{id}"),
                    });
                }
                Some(song)
            })
            .collect::<Vec<_>>();
        let more = |shelf: &Option<ytmapi_rs::parse::GetArtistAlbums>| {
            shelf.as_ref().and_then(|shelf| {
                let params = shelf.params.as_ref()?.get_raw();
                (!params.is_empty() && params.len() <= 4096 && params.bytes().all(|ch| ch.is_ascii_graphic()))
                    .then(|| params.to_owned())
            })
        };
        let albums_params = more(&artist.top_releases.albums).or(raw_albums_params);
        let singles_params = more(&artist.top_releases.singles).or(raw_singles_params);
        let card = |kind: &'static str| {
            move |row: ytmapi_rs::parse::AlbumResult| {
                let id = row.album_id.get_raw().to_owned();
                valid_id(&id).then(|| {
                    json!({
                        "kind": "album", "id": id, "uri": format!("youtube:album:{id}"),
                        "name": row.title, "artworkURL": thumbnail(&row.thumbnails),
                        "releaseDate": row.year, "category": kind,
                    })
                })
            }
        };
        let mut albums = artist
            .top_releases
            .albums
            .into_iter()
            .flat_map(|shelf| shelf.results)
            .filter_map(card("album"))
            .chain(
                artist
                    .top_releases
                    .singles
                    .into_iter()
                    .flat_map(|shelf| shelf.results)
                    .filter_map(card("single")),
            )
            .collect::<Vec<_>>();
        for extra in raw_albums {
            if !albums.iter().any(|existing| existing["id"] == extra["id"]) {
                albums.push(extra);
            }
        }
        let channel = artist.channel_id.get_raw();
        let artist_artwork = header_foreground_avatar(&raw)
            .or_else(|| artist_avatar_url(&artist.thumbnails));
        let mut result = json!({
            "id": id, "title": artist.name, "description": artist.description,
            "artworkURL": artist_artwork,
            "items": songs,
            "albums": albums,
            "subscribers": artist.subscribers,
            "songsPlaylistID": songs_playlist,
            "albumsParams": albums_params,
            "singlesParams": singles_params,
        });
        if valid_id(channel) {
            result["channelID"] = channel.into();
        }
        if self.is_authenticated() {
            result["subscribed"] = Value::Bool(artist.subscribed);
        }
        Ok(result)
    }

    async fn catalogue_playlist(
        &self,
        id: &str,
        continuation: Option<&str>,
    ) -> Result<Value, YoutubeError> {
        let browse_id = if id.starts_with("VL") {
            id.to_owned()
        } else {
            format!("VL{id}")
        };
        let id = PlaylistID::from_raw(browse_id.as_str());
        let query = GetPlaylistTracksQuery::new(id.clone());
        let raw = self.catalogue_response(&query, continuation).await?;
        let editable = continuation.is_none() && self.is_authenticated();
        let owned_details = editable
            .then(|| playlist::owned_details(&raw, browse_id.as_str()))
            .flatten();
        let source_items = playlist::page_items(&raw, continuation.is_some()).unwrap_or_default();
        let row_count = source_items
            .iter()
            .filter(|row| row.get("continuationItemRenderer").is_none())
            .count();
        let occurrences = if self.is_authenticated() {
            source_items.iter().map(|row| {
                let renderer = row.get("musicResponsiveListItemRenderer")?;
                let video = renderer.pointer("/playlistItemData/videoId")
                    .or_else(|| renderer.pointer("/overlay/musicItemThumbnailOverlayRenderer/content/musicPlayButtonRenderer/playNavigationEndpoint/watchEndpoint/videoId"))
                    .and_then(Value::as_str)?;
                let occurrence = playlist::occurrence(row, browse_id.as_str(), video)?;
                Some((video.to_owned(), occurrence))
            }).collect::<Vec<_>>()
        } else {
            Vec::new()
        };
        let details = if continuation.is_none() {
            parse_query(&GetPlaylistDetailsQuery::new(id), raw.clone()).ok()
        } else {
            None
        };
        let header_count = if continuation.is_none() {
            playlist::header_song_count(&raw)
        } else {
            None
        };
        let (items, next) =
            parse_page(&query, raw, continuation.is_some()).map_err(|_| YoutubeError::Response)?;
        let items = items
            .into_iter()
            .filter_map(|row| {
                let position = match &row {
                    PlaylistItem::Song(item) => item.track_no,
                    PlaylistItem::Video(item) => item.track_no,
                    PlaylistItem::UploadSong(item) => item.track_no,
                    PlaylistItem::Episode(_) => return None,
                };
                let mut song = playlist_song(row)?;
                if let Some(Some((video, occurrence))) = position
                    .checked_sub(1)
                    .and_then(|index| occurrences.get(index))
                    && video == &song.id
                {
                    song.playlist_item_id = Some(occurrence.clone());
                }
                Some(song)
            })
            .collect::<Vec<_>>();
        let complete =
            items.len() == row_count && items.iter().all(|song| song.playlist_item_id.is_some());
        let item_count = u32::try_from(items.len()).ok();
        let has_more = next.is_some();
        let mut result = rows(items.into_iter(), next);
        result["completePlaylistOrder"] = Value::Bool(complete);
        if continuation.is_none()
            && let Some(song_count) = header_count.or_else(|| (!has_more).then_some(item_count).flatten())
        {
            result["songCount"] = json!(song_count);
        }
        if let Some(details) = details {
            let playlist_id = details.id.get_raw();
            if valid_id(playlist_id) {
                result["id"] = playlist_id.into();
            }
            result["title"] = details.title.into();
            result["description"] =
                serde_json::to_value(details.description).map_err(|_| YoutubeError::Response)?;
            result["artworkURL"] = serde_json::to_value(thumbnail(&details.thumbnails))
                .map_err(|_| YoutubeError::Response)?;
        }
        if continuation.is_none() {
            result["owned"] = Value::Bool(owned_details.is_some());
        }
        if let Some(details) = owned_details {
            result["id"] = details.id.into();
            if let Some(title) = details.title {
                result["title"] = title.into();
            }
            if let Some(privacy) = details.privacy {
                result["privacy"] = privacy.into();
            }
        }
        Ok(result)
    }

    async fn catalogue_lyrics(&self, id: &str) -> Result<Value, YoutubeError> {
        let query = GetLyricsIDQuery::new(VideoID::from_raw(id));
        let next = self.catalogue_response(&query, None).await?;
        let tabs = next.pointer("/contents/singleColumnMusicWatchNextResultsRenderer/tabbedRenderer/watchNextTabbedResultsRenderer/tabs")
            .and_then(Value::as_array).ok_or(YoutubeError::Response)?;
        let Some(lyrics_id) = tabs
            .iter()
            .filter_map(|tab| tab.pointer("/tabRenderer/endpoint/browseEndpoint/browseId"))
            .filter_map(Value::as_str)
            .find(|id| id.starts_with("MPLYt") && valid_id(id))
        else {
            return Ok(json!({ "lines": [], "timed": false }));
        };
        match self.timed_lyrics(lyrics_id).await {
            Ok(timed) => {
                if let Some(result) = parse_timed_lyrics(&timed) {
                    return Ok(result);
                }
            }
            Err(YoutubeError::Credentials) => return Err(YoutubeError::Credentials),
            Err(_) => {}
        }
        // Fall back to plain YouTube Music lyrics if ANDROID_MUSIC timed lyrics are absent or refused.
        let Ok(plain) = self
            .catalogue_query(&GetLyricsQuery::new(LyricsID::from_raw(lyrics_id)))
            .await
        else {
            return Ok(json!({ "lines": [], "timed": false }));
        };
        let lines: Vec<_> = plain
            .lyrics
            .lines()
            .map(|text| LyricLine {
                text: text.to_owned(),
                start_ms: None,
                end_ms: None,
            })
            .collect();
        Ok(json!({ "lines": lines, "source": plain.source, "timed": false }))
    }

    async fn record_playback_history(&self, video_id: &str) -> Result<Value, YoutubeError> {
        if !self.is_authenticated() {
            return Ok(json!({ "recorded": false }));
        }
        let query = GetSongTrackingUrlQuery::new(VideoID::from_raw(video_id))
            .map_err(|_| YoutubeError::InvalidRequest)?;
        let tracking = self.catalogue_query(&query).await?;
        let add = AddHistoryItemQuery::new(tracking);
        let owned = add.params();
        let param_refs: Vec<(&str, &str)> = owned.iter().map(|(k, v)| (*k, v.as_ref())).collect();
        self.send_playback_history(add.url(), &param_refs).await?;
        Ok(json!({ "recorded": true }))
    }

    async fn catalogue_playlist_counts(&self, request: &Value) -> Result<Value, YoutubeError> {
        let ids: Vec<String> = request
            .get("ids")
            .and_then(Value::as_array)
            .ok_or(YoutubeError::InvalidRequest)?
            .iter()
            .filter_map(Value::as_str)
            .map(|id| id.strip_prefix("VL").unwrap_or(id).trim())
            .filter(|id| valid_id(id) && (id.starts_with("PL") || id.starts_with("OL") || id.starts_with("RD")))
            .take(16)
            .map(str::to_owned)
            .collect();
        let mut counts = serde_json::Map::new();
        // Read only page 1 headers (bounded count and timeout) — never follow
        // continuations or parse full playlist track lists.
        for id in ids {
            let browse_id = format!("VL{id}");
            let query = GetPlaylistTracksQuery::new(PlaylistID::from_raw(browse_id));
            let fetched = tokio::time::timeout(
                std::time::Duration::from_secs(4),
                self.catalogue_response(&query, None),
            )
            .await;
            if let Ok(Ok(raw)) = fetched
                && let Some(count) = playlist::header_song_count(&raw)
            {
                counts.insert(id, json!(count));
            }
        }
        Ok(json!({ "counts": counts }))
    }

    async fn catalogue_artist_artworks(&self, request: &Value) -> Result<Value, YoutubeError> {
        let entries = request
            .get("artists")
            .and_then(Value::as_array)
            .ok_or(YoutubeError::InvalidRequest)?;
        let mut results = Vec::new();
        for entry in entries.iter().take(20) {
            let id = entry.get("id").and_then(Value::as_str).unwrap_or_default().trim();
            let name = entry.get("name").and_then(Value::as_str).unwrap_or_default().trim();
            if !id.is_empty() && valid_id(id) {
                if let Ok(artist) = self
                    .catalogue_query(&GetArtistQuery::new(ArtistChannelID::from_raw(id)))
                    .await
                    && let Some(url) = artist_avatar_url(&artist.thumbnails)
                {
                    results.push(json!({ "id": id, "name": artist.name, "artworkURL": url }));
                }
            } else if !name.is_empty() && name.len() <= 200 {
                let query = SearchQuery::new_filtered(name, ArtistsFilter);
                if let Ok((found, _)) = self.catalogue_page(&query, None).await
                    && let Some(matched) = found
                        .into_iter()
                        .find(|a| a.artist.eq_ignore_ascii_case(name))
                {
                    let found_id = matched.browse_id.get_raw();
                    let url = artist_avatar_url(&matched.thumbnails);
                    if url.is_some() || valid_id(found_id) {
                        results.push(json!({
                            "id": if valid_id(found_id) { found_id } else { "" },
                            "name": name,
                            "artworkURL": url.unwrap_or_default(),
                        }));
                    }
                }
            }
        }
        Ok(json!({ "items": results }))
    }

    async fn catalogue_save(
        &self,
        video_id: &str,
        album_id: &str,
        desired: bool,
    ) -> Result<Value, YoutubeError> {
        let album = self.fetch_album(album_id).await?;
        let manager = album
            .tracks
            .into_iter()
            .find(|row| row.video_id.get_raw() == video_id)
            .and_then(|row| row.library_management)
            .ok_or(YoutubeError::Unavailable)?;
        if (manager.status == LibraryStatus::InLibrary) != desired {
            let query = if desired {
                EditSongLibraryStatusQuery::new_from_add_to_library_feedback_tokens([
                    manager.add_to_library_token
                ])
            } else {
                EditSongLibraryStatusQuery::new_from_remove_from_library_feedback_tokens([
                    manager.remove_from_library_token
                ])
            };
            if self.catalogue_query(&query).await?.as_slice() != [ApiOutcome::Success] {
                return Err(YoutubeError::Response);
            }
        }
        Ok(json!({ "saved": desired }))
    }

    pub(super) async fn catalogue(&self, request: Value) -> Result<Value, YoutubeError> {
        let operation = request
            .get("operation")
            .and_then(Value::as_str)
            .ok_or(YoutubeError::InvalidRequest)?;
        if collection::operation(operation) {
            return self.catalogue_collection(operation, &request).await;
        }
        let continuation = request_cursor(&request)?;
        if playlist::write_operation(operation) {
            if continuation.is_some() {
                return Err(YoutubeError::InvalidRequest);
            }
            return self.catalogue_playlist_write(operation, &request).await;
        }
        if continuation.is_some()
            && !matches!(
                operation,
                "search" | "home" | "playlist" | "radio" | "liked" | "library" | "playlists"
            )
        {
            return Err(YoutubeError::InvalidRequest);
        }
        if matches!(
            operation,
            "liked"
                | "library"
                | "playlists"
                | "playlistCounts"
                | "history"
                | "like"
                | "dislike"
                | "unlike"
                | "save"
                | "unsave"
        ) && !self.is_authenticated()
        {
            return Err(YoutubeError::Unavailable);
        }
        match operation {
            "search" => {
                let term = search_term(&request)?;
                let filter = request.get("filter").map(Value::as_str);
                match filter {
                    Some(Some("all")) if continuation.is_none() => {
                        self.catalogue_search_all(term).await
                    }
                    None if request["all"] == Value::Bool(true) && continuation.is_none() => {
                        self.catalogue_search_all(term).await
                    }
                    None if request["all"] == Value::Bool(true) => {
                        Err(YoutubeError::InvalidRequest)
                    }
                    None | Some(Some("songs")) => {
                        let query = SearchQuery::new_filtered(term, SongsFilter);
                        let raw = self.catalogue_response(&query, continuation).await?;
                        if let Ok((items, next)) = parse_page(&query, raw.clone(), continuation.is_some()) {
                            let mut songs: Vec<_> = items.into_iter().filter_map(search_song).collect();
                            enrich_search_songs(&mut songs, &raw, continuation.is_some());
                            Ok(rows(songs.into_iter(), next))
                        } else {
                            let (songs, next) = search_songs_fallback(&raw, continuation.is_some())?;
                            Ok(rows(songs.into_iter(), next))
                        }
                    }
                    Some(Some("albums")) => {
                        let query = SearchQuery::new_filtered(term, AlbumsFilter);
                        let raw = self.catalogue_response(&query, continuation).await?;
                        if let Ok((items, next)) = parse_page(&query, raw.clone(), continuation.is_some()) {
                            let items: Vec<_> = items.into_iter().filter_map(search_album).collect();
                            Ok(json!({ "items": items, "continuation": next }))
                        } else {
                            search_albums_fallback(&raw, continuation.is_some())
                        }
                    }
                    Some(Some("artists")) => {
                        self.catalogue_search_cards(
                            &SearchQuery::new_filtered(term, ArtistsFilter),
                            continuation,
                            search_artist,
                        )
                        .await
                    }
                    Some(Some("playlists")) => {
                        self.catalogue_search_cards(
                            &SearchQuery::new_filtered(term, PlaylistsFilter),
                            continuation,
                            search_playlist,
                        )
                        .await
                    }
                    _ => Err(YoutubeError::InvalidRequest),
                }
            }
            "searchSuggestions" => {
                let query = GetSearchSuggestionsQuery::new(search_term(&request)?);
                let raw = self.catalogue_response(&query, None).await?;
                let items = if raw
                    .get("contents")
                    .is_none_or(|items| items.as_array().is_some_and(Vec::is_empty))
                {
                    Vec::new()
                } else {
                    parse_query(&query, raw).map_err(|_| YoutubeError::Response)?
                };
                Ok(json!({ "items": search_predictions(items) }))
            }
            "home" => {
                let params = continuation
                    .map(|token| vec![("ctoken", token), ("continuation", token)])
                    .unwrap_or_default();
                let raw = self
                    .post("browse", &params, json!({ "browseId": "FEmusic_home" }))
                    .await?;
                home_page(&raw).ok_or(YoutubeError::Response)
            }
            "album" => {
                self.catalogue_album(request_id(&request, "id", "album")?)
                    .await
            }
            "artist" => {
                self.catalogue_artist(request_id(&request, "id", "artist")?)
                    .await
            }
            "playlist" => {
                self.catalogue_playlist(request_id(&request, "id", "playlist")?, continuation)
                    .await
            }
            "liked" => self.catalogue_playlist("VLLM", continuation).await,
            "library" => {
                let query = GetLibrarySongsQuery::default();
                let raw = self.catalogue_response(&query, continuation).await?;
                if let Ok((items, next)) = parse_page(&query, raw.clone(), continuation.is_some()) {
                    Ok(rows(items.into_iter().filter_map(library_song), next))
                } else {
                    parse_library_songs_fallback(&raw, continuation.is_some())
                }
            }
            "playlists" => {
                let raw = self
                    .catalogue_response(&GetLibraryPlaylistsQuery, continuation)
                    .await?;
                playlist::library_page(&raw, continuation.is_some())
            }
            "playlistCounts" => self.catalogue_playlist_counts(&request).await,
            "history" => {
                let periods = self.catalogue_query(&GetHistoryQuery).await?;
                let items = periods
                    .into_iter()
                    .flat_map(|period| period.items)
                    .filter_map(history_song);
                Ok(rows(items, None))
            }
            "artistArtworks" => self.catalogue_artist_artworks(&request).await,
            "fallback_lyrics" => self.fallback_lyrics(&request).await,
            "track" | "radio" | "lyrics" | "like" | "dislike" | "unlike" | "save" | "unsave" | "recordHistory" => {
                let id = request_id(&request, "id", "track")?;
                if !is_video_id(id) {
                    return Err(YoutubeError::InvalidRequest);
                }
                match operation {
                    "track" => {
                        let query = GetWatchPlaylistQuery::new_from_video_id(VideoID::from_raw(id));
                        let raw = self.catalogue_response(&query, None).await?;
                        let (items, _) = parse_page(&query, raw.clone(), false).map_err(|_| YoutubeError::Response)?;
                        let mut songs: Vec<_> = items.into_iter().filter_map(radio_song).collect();
                        enrich_watch_songs(&mut songs, &raw, false);
                        let song = songs
                            .into_iter()
                            .find(|item| item.id == id)
                            .ok_or(YoutubeError::Unavailable)?;
                        Ok(rows(std::iter::once(song), None))
                    }
                    "radio" => {
                        let query = GetWatchPlaylistQuery::new_from_video_id(VideoID::from_raw(id));
                        let raw = self.catalogue_response(&query, continuation).await?;
                        let (items, next) = parse_page(&query, raw.clone(), continuation.is_some()).map_err(|_| YoutubeError::Response)?;
                        let mut songs: Vec<_> = items.into_iter().filter_map(radio_song).collect();
                        enrich_watch_songs(&mut songs, &raw, continuation.is_some());
                        Ok(rows(songs.into_iter(), next))
                    }
                    "recordHistory" => self.record_playback_history(id).await,
                    "lyrics" => self.catalogue_lyrics(id).await,
                    "like" | "dislike" | "unlike" => {
                        let rating = match operation {
                            "like" => LikeStatus::Liked,
                            "dislike" => LikeStatus::Disliked,
                            _ => LikeStatus::Indifferent,
                        };
                        let query = RateSongQuery::new(VideoID::from_raw(id), rating);
                        let raw = self.catalogue_response(&query, None).await?;
                        if !rating_acknowledged(operation, &raw) {
                            return Err(YoutubeError::Response);
                        }
                        Ok(
                            json!({ "liked": operation == "like", "disliked": operation == "dislike" }),
                        )
                    }
                    "save" | "unsave" => {
                        let album_id = request_id(&request, "albumID", "album")?;
                        self.catalogue_save(id, album_id, operation == "save").await
                    }
                    _ => unreachable!("validated track operation"),
                }
            }
            _ => Err(YoutubeError::InvalidRequest),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_only_rating_response_shapes_with_an_acknowledgement() {
        let toast = json!({"actions":[{"addToToastAction":{}}]});
        assert!(rating_acknowledged("like", &toast));
        assert!(rating_acknowledged("dislike", &toast));
        assert!(!rating_acknowledged(
            "dislike",
            &json!({"actions":[{"runAttestationCommand":{}}]})
        ));
        assert!(rating_acknowledged(
            "like",
            &json!({"responseContext": {}})
        ));
        assert!(rating_acknowledged(
            "dislike",
            &json!({"responseContext": {}})
        ));
        assert!(!rating_acknowledged(
            "like",
            &json!({"error": {"code": 400}, "responseContext": {}})
        ));
        assert!(rating_acknowledged(
            "unlike",
            &json!({"responseContext": {}})
        ));
        assert!(!rating_acknowledged("unlike", &json!({})));
    }

    #[test]
    fn caps_predictions_and_keeps_plain_japanese_text_in_service_order() {
        let query = GetSearchSuggestionsQuery::new("初音");
        let suggestions: Vec<_> = [
            "初音ミク",
            " 初音ミク ",
            "初音ミク\nライブ",
            "初音ミク ライブ",
            "初音ミク 夜",
            "初音ミク 新曲",
            "初音ミク 人気",
            "初音ミク カバー",
            "初音ミク 海外",
        ]
        .into_iter()
        .map(|text| {
            json!({ "searchSuggestionRenderer": {
                "suggestion": { "runs": [{ "text": text }] }
            }})
        })
        .collect();
        let raw = json!({ "contents": [{
            "searchSuggestionsSectionRenderer": { "contents": suggestions }
        }] });
        let parsed = parse_query(&query, raw).unwrap();
        let result = search_predictions(parsed);
        assert_eq!(result.len(), 6);
        assert_eq!(result[0], "初音ミク");
        assert_eq!(result[1], "初音ミク ライブ");
        assert_eq!(result[5], "初音ミク カバー");
    }

    #[test]
    fn preserves_valid_mixed_timing_without_inventing_intervals() {
        let lyrics = json!({ "contents": { "elementRenderer": { "newElement": {
            "type": { "componentType": { "model": { "timedLyricsModel": { "lyricsData": {
                "sourceMessage": "Test Provider",
                "timedLyricsData": [
                    { "lyricLine": "a", "cueRange": { "startTimeMilliseconds": "100",
                                                    "endTimeMilliseconds": 500 } },
                    { "lyricLine": "b" },
                    { "lyricLine": "c", "cueRange": { "startTimeMilliseconds": "900",
                                                    "endTimeMilliseconds": "700" } }
                ]
            } } } } }
        } } } });
        let page = parse_timed_lyrics(&lyrics).unwrap();
        assert_eq!(page["lines"][0]["startMs"], 100);
        assert_eq!(page["lines"][0]["endMs"], 500);
        assert_eq!(page["timed"], true);
        assert_eq!(page["source"], "Test Provider");
        assert!(page["lines"][1]["startMs"].is_null());
        assert!(page["lines"][2]["endMs"].is_null());
    }

    #[test]
    fn keeps_feed_cursor_and_preserves_song_dto() {
        let raw = json!({ "continuationContents": { "sectionListContinuation": {
            "continuations": [{ "nextContinuationData": { "continuation": "feed" } }],
            "contents": [{ "musicCarouselShelfRenderer": {
                "continuations": [{ "nextContinuationData": { "continuation": "shelf" } }],
                "header": { "musicCarouselShelfBasicHeaderRenderer": {
                    "title": { "runs": [{ "text": "Rail" }] }
                } },
                "contents": [{ "musicResponsiveListItemRenderer": {
                    "flexColumns": [
                        { "musicResponsiveListItemFlexColumnRenderer": { "text": { "runs": [{ "text": "Song" }] } } },
                        { "musicResponsiveListItemFlexColumnRenderer": { "text": { "runs": [{ "text": "Artist" }] } } }
                    ],
                    "playlistItemData": { "videoId": "Pk9vPMurHVo" }
                } }]
            } }]
        } } });
        let output = home_page(&raw).unwrap();
        assert_eq!(output["continuation"], "feed");
        let song = &output["shelves"][0]["items"][0]["song"];
        assert_eq!(song["uri"], "youtube:track:Pk9vPMurHVo");
        assert_eq!(song["name"], "Song");
        assert_eq!(song["artists"], "Artist");
    }

    #[test]
    fn mixed_search_reads_wrapped_browse_cards_without_using_preview_as_track() {
        let result = json!({
            "contents": { "tabbedSearchResultsRenderer": { "tabs": [{ "tabRenderer": {
                "content": { "sectionListRenderer": { "contents": [{ "itemSectionRenderer": {
                    "contents": [{ "musicResponsiveListItemRenderer": {
                        "flexColumns": [{
                            "musicResponsiveListItemFlexColumnRenderer": {
                                "text": { "runs": [{ "text": "Album" }] }
                            }
                        }],
                        "navigationEndpoint": { "browseEndpoint": {
                            "browseId": "MPREb_abc",
                            "browseEndpointContextSupportedConfigs": {
                                "browseEndpointContextMusicConfig": {
                                    "pageType": "MUSIC_PAGE_TYPE_ALBUM"
                                }
                            }
                        }},
                        "playlistItemData": { "videoId": "Pk9vPMurHVo" }
                    }}]
                }}] } }
            }}] } }
        });
        let cards: Vec<_> = search_section_cards(&result).collect();
        assert_eq!(cards.len(), 1);
        assert_eq!(cards[0]["kind"], "album");
        assert_eq!(cards[0]["uri"], "youtube:album:MPREb_abc");
    }

    #[test]
    fn parses_durations_and_rejects_unsafe_catalogue_links() {
        assert_eq!(duration_millis("2:17"), 137_000);
        assert_eq!(duration_millis("1:00:02"), 3_602_000);
        assert_eq!(duration_millis("1:62"), 0);
        assert_eq!(duration_millis("1:2:3:4"), 0);
        assert_eq!(duration_millis("2147483647:00"), 0);
        assert!(image_url("http://i.ytimg.com/image").is_none());
        assert!(image_url("https://i.ytimg.com.example.com/image").is_none());
        assert!(image_url("https://username@i.ytimg.com/image").is_none());
        assert!(image_url("https://i.ytimg.com/image").is_some());
        assert_eq!(
            request_id(&json!({"id": "youtube:album:MPREb_abc"}), "id", "album").unwrap(),
            "MPREb_abc"
        );
        assert!(request_id(&json!({"id": "youtube:playlist:MPREb_abc"}), "id", "album").is_err());
    }

    #[test]
    fn search_and_library_fallbacks_tolerate_missing_plays_and_years() {
        let songs_json = json!({
            "contents": {"tabbedSearchResultsRenderer": {"tabs": [{"tabRenderer": {"content": {"sectionListRenderer": {
                "contents": [{"musicShelfRenderer": {"contents": [
                    {"musicResponsiveListItemRenderer": {
                        "playlistItemData": {"videoId": "ScK0tLE_YS4"},
                        "thumbnail": {"musicThumbnailRenderer": {"thumbnail": {"thumbnails": [
                            {"url": "https://yt3.googleusercontent.com/cover=w120-h120", "width": 120}
                        ]}}},
                        "flexColumns": [
                            {"musicResponsiveListItemFlexColumnRenderer": {"text": {"runs": [{"text": "Aria"}]}}},
                            {"musicResponsiveListItemFlexColumnRenderer": {"text": {"runs": [
                                {"text": "Voices", "navigationEndpoint": {"browseEndpoint": {
                                    "browseId": "UC1234567890",
                                    "browseEndpointContextSupportedConfigs": {"browseEndpointContextMusicConfig": {"pageType": "MUSIC_PAGE_TYPE_ARTIST"}}
                                }}},
                                {"text": " • "},
                                {"text": "90M views"},
                                {"text": " • "},
                                {"text": "9:27"}
                            ]}}}
                        ]
                    }}
                ]}}]
            }}}}]}}
        });
        let (songs, _) = search_songs_fallback(&songs_json, false).unwrap();
        assert_eq!(songs.len(), 1);
        assert_eq!(songs[0].artist_items[0].id, "UC1234567890");
        assert_eq!(songs[0].duration_ms, 567_000);

        let albums_json = json!({
            "contents": {"tabbedSearchResultsRenderer": {"tabs": [{"tabRenderer": {"content": {"sectionListRenderer": {
                "contents": [{"musicShelfRenderer": {"contents": [
                    {"musicResponsiveListItemRenderer": {
                        "navigationEndpoint": {"browseEndpoint": {"browseId": "MPREb_xyz123"}},
                        "flexColumns": [
                            {"musicResponsiveListItemFlexColumnRenderer": {"text": {"runs": [{"text": "Cover Single"}]}}},
                            {"musicResponsiveListItemFlexColumnRenderer": {"text": {"runs": [{"text": "Single"}, {"text": " • "}, {"text": "CRA"}]}}}
                        ]
                    }}
                ]}}]
            }}}}]}}
        });
        let albums = search_albums_fallback(&albums_json, false).unwrap();
        assert_eq!(albums["items"][0]["artists"], "CRA");
        assert_eq!(albums["items"][0]["releaseDate"], "");
    }

    #[test]
    fn artist_avatar_rewrites_wide_google_banner_and_home_extracts_artist_links() {
        let banner = vec![Thumbnail {
            width: 2880,
            height: 1200,
            url: "https://yt3.googleusercontent.com/abc123=w2880-h1200-p-l90-rj".to_owned(),
        }];
        assert_eq!(
            artist_avatar_url(&banner).as_deref(),
            Some("https://yt3.googleusercontent.com/abc123=w544-h544-p-l90-rj")
        );

        let square = vec![Thumbnail {
            width: 544,
            height: 544,
            url: "https://yt3.googleusercontent.com/abc123=w544-h544-p-l90-rj".to_owned(),
        }];
        assert_eq!(
            artist_avatar_url(&square).as_deref(),
            Some("https://yt3.googleusercontent.com/abc123=w544-h544-p-l90-rj")
        );

        let home_card = json!({
            "musicTwoRowItemRenderer": {
                "title": {"runs": [{"text": "Rabbit Hole"}]},
                "subtitle": {"runs": [
                    {"text": "DECO*27", "navigationEndpoint": {"browseEndpoint": {
                        "browseId": "UCEAh-jw5U5L-Lx2zz0So-Eg",
                        "browseEndpointContextSupportedConfigs": {"browseEndpointContextMusicConfig": {"pageType": "MUSIC_PAGE_TYPE_USER_CHANNEL"}}
                    }}},
                    {"text": " • "},
                    {"text": "12M plays"}
                ]},
                "navigationEndpoint": {"watchEndpoint": {"videoId": "eSW2LVbPThw"}}
            }
        });
        let parsed = home_item(&home_card).unwrap();
        assert_eq!(parsed["song"]["artists"], "DECO*27");
        assert_eq!(parsed["song"]["artistItems"][0]["id"], "UCEAh-jw5U5L-Lx2zz0So-Eg");
    }
}
