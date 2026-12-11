// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::HashSet;

use serde_json::{Value, json};
use ytmapi_rs::common::Thumbnail;

use super::{
    ArtistLink, YoutubeError, artist_avatar_url, best_thumbnail_url, browse_sections, home_item,
    is_music_video, media_card, normalized_artist_id, parse_media_song, runs_text, valid_id,
    watch_video_type,
};

pub(super) fn header(raw: &Value) -> Option<&Value> {
    let header = raw.get("header")?;
    [
        "musicImmersiveHeaderRenderer",
        "musicVisualHeaderRenderer",
        "musicHeaderRenderer",
    ]
    .into_iter()
    .find_map(|renderer| {
        header
            .get(renderer)
            .filter(|value| !name(value).trim().is_empty())
    })
}

pub(super) fn name(header: &Value) -> String {
    header.get("title").map(runs_text).unwrap_or_default()
}

pub(super) fn avatar(header: &Value) -> Option<String> {
    let foreground = header
        .pointer("/foregroundThumbnail/musicThumbnailRenderer/thumbnail/thumbnails")
        .and_then(Value::as_array)
        .and_then(|thumbnails| best_thumbnail_url(thumbnails));
    foreground.or_else(|| {
        let pictures = [
            "/thumbnail/musicThumbnailRenderer/thumbnail/thumbnails",
            "/thumbnail/croppedSquareThumbnailRenderer/thumbnail/thumbnails",
            "/thumbnail/thumbnails",
        ]
        .into_iter()
        .filter_map(|path| header.pointer(path).and_then(Value::as_array))
        .flatten()
        .filter_map(|value| {
            Some(Thumbnail {
                url: value.get("url")?.as_str()?.to_owned(),
                width: value.get("width").and_then(Value::as_u64).unwrap_or(0),
                height: value.get("height").and_then(Value::as_u64).unwrap_or(0),
            })
        })
        .collect::<Vec<_>>();
        artist_avatar_url(&pictures)
    })
}

fn subscribe_button(header: &Value) -> Option<&Value> {
    header.pointer("/subscriptionButton/subscribeButtonRenderer")
}

pub(super) fn subscription(header: &Value) -> Option<(&str, bool)> {
    let button = subscribe_button(header)?;
    // A music artist's browse ID may be a different channel ID from its subscription target.
    let channel = button.get("channelId")?.as_str()?;
    (channel.starts_with("UC") && channel.len() == 24 && valid_id(channel))
        .then_some((channel, button.get("subscribed")?.as_bool()?))
}

fn shelf_header(shelf: &Value) -> &Value {
    shelf
        .pointer("/header/musicCarouselShelfBasicHeaderRenderer")
        .or_else(|| shelf.pointer("/header/musicShelfHeaderRenderer"))
        .or_else(|| shelf.pointer("/header/gridHeaderRenderer"))
        .unwrap_or(shelf)
}

fn shelf_browse(shelf: &Value) -> Option<&Value> {
    let header = shelf_header(shelf);
    header
        .pointer("/moreContentButton/buttonRenderer/navigationEndpoint/browseEndpoint")
        .or_else(|| header.pointer("/title/runs/0/navigationEndpoint/browseEndpoint"))
        .or_else(|| shelf.pointer("/bottomEndpoint/browseEndpoint"))
}

fn release_category(shelf_title: &str) -> &'static str {
    let title = shelf_title.to_ascii_lowercase();
    if title.contains("single") || title.contains("シングル") {
        "single"
    } else {
        "album"
    }
}

fn release_date(subtitle: &str) -> Option<&str> {
    subtitle.split('•').map(str::trim).find_map(|part| {
        let year = part.strip_suffix('年').unwrap_or(part);
        (year.len() == 4 && year.bytes().all(|ch| ch.is_ascii_digit())).then_some(year)
    })
}

pub(super) fn parse_page(
    raw: &Value,
    id: &str,
    authenticated: bool,
) -> Result<Value, YoutubeError> {
    let header = header(raw).ok_or(YoutubeError::Response)?;
    let artist_name = name(header);
    let artist_id = normalized_artist_id(id).ok_or(YoutubeError::InvalidRequest)?;
    let subscribers = subscribe_button(header)
        .and_then(|button| button.get("subscriberCountText"))
        .map(runs_text);
    let mut description = header.get("description").map(runs_text);
    let mut songs = Vec::new();
    let mut videos = Vec::new();
    let mut albums = Vec::new();
    let mut seen_tracks = HashSet::new();
    let mut seen_releases = HashSet::new();
    let mut songs_playlist = None;
    let mut videos_playlist = None;
    let mut albums_params = None;
    let mut singles_params = None;
    for section in browse_sections(raw) {
        if description.is_none() {
            description = section
                .pointer("/musicDescriptionShelfRenderer/description")
                .map(runs_text);
        }
        let song_shelf = section.get("musicShelfRenderer");
        let Some(shelf) = song_shelf
            .or_else(|| section.get("musicCarouselShelfRenderer"))
            .or_else(|| section.get("gridRenderer"))
        else {
            continue;
        };
        let title = shelf_header(shelf)
            .get("title")
            .map(runs_text)
            .unwrap_or_default();
        let video_shelf = matches!(
            title.to_ascii_lowercase().as_str(),
            "videos" | "music videos" | "動画" | "ミュージック ビデオ"
        );
        let category = release_category(&title);
        let page_link = shelf_browse(shelf);
        let group_id = page_link
            .and_then(|link| link.get("browseId"))
            .and_then(Value::as_str);
        let params = page_link
            .and_then(|link| link.get("params"))
            .and_then(Value::as_str)
            .filter(|params| {
                !params.is_empty()
                    && params.len() <= 4096
                    && params.bytes().all(|ch| ch.is_ascii_graphic())
            });
        let playlist_id = group_id.filter(|id| valid_id(id) && id.starts_with("VL"));
        let mut release_shelf = matches!(
            title.to_ascii_lowercase().as_str(),
            "albums" | "singles" | "singles & eps" | "アルバム" | "シングル" | "シングルと ep"
        );
        for row in shelf
            .get("contents")
            .or_else(|| shelf.get("items"))
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            let Some(media) = media_card(row) else {
                continue;
            };
            let is_video = video_shelf || is_music_video(media);
            if is_video
                || song_shelf.is_some()
                || watch_video_type(media) == Some("MUSIC_VIDEO_TYPE_ATV")
            {
                if watch_video_type(media).is_some_and(|kind| {
                    matches!(
                        kind,
                        "MUSIC_VIDEO_TYPE_PODCAST_EPISODE"
                            | "MUSIC_VIDEO_TYPE_PRIVATELY_OWNED_TRACK"
                    )
                }) {
                    continue;
                }
                if let Some(mut song) = parse_media_song(media) {
                    if !song.is_playable || !seen_tracks.insert(song.id.clone()) {
                        continue;
                    }
                    if song.artist_items.is_empty()
                        && (song.artists.is_empty() || song.artists == artist_name)
                    {
                        song.artists = artist_name.clone();
                        song.artist_items.push(ArtistLink {
                            id: artist_id.to_owned(),
                            name: artist_name.clone(),
                            uri: format!("youtube:artist:{artist_id}"),
                        });
                    }
                    if is_video {
                        videos_playlist = videos_playlist.or(playlist_id);
                        videos.push(song);
                    } else {
                        songs_playlist = songs_playlist.or(playlist_id);
                        songs.push(song);
                    }
                    continue;
                }
            }
            let Some(mut album) = home_item(row).filter(|item| item["kind"] == "album") else {
                continue;
            };
            let Some(release_id) = album["id"].as_str().filter(|id| id.starts_with("MPRE")) else {
                continue;
            };
            release_shelf = true;
            if seen_releases.insert(release_id.to_owned()) {
                let subtitle = album["artists"].as_str().unwrap_or_default();
                let date = release_date(subtitle).map(str::to_owned);
                album["releaseDate"] = json!(date);
                album["category"] = json!(category);
                album["artists"] = json!(artist_name);
                albums.push(album);
            }
        }
        if release_shelf {
            if category == "single" {
                singles_params = singles_params.or(params);
            } else {
                albums_params = albums_params.or(params);
            }
        }
    }

    let mut result = json!({
        "id": artist_id, "title": artist_name, "description": description, "artworkURL": avatar(header),
        "items": songs, "videos": videos, "albums": albums, "subscribers": subscribers,
        "songsPlaylistID": songs_playlist, "videosPlaylistID": videos_playlist,
        "albumsParams": albums_params, "singlesParams": singles_params,
    });
    if let Some((channel, subscribed)) = subscription(header) {
        result["channelID"] = json!(channel);
        if authenticated {
            result["subscribed"] = json!(subscribed);
        }
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    const CREATOR: &str = "UC0000000000000000000001";
    const ARTIST: &str = "UC0000000000000000000002";

    fn creator_video() -> Value {
        json!({"musicTwoRowItemRenderer": {
            "title": {"runs": [{"text": "A Vocaloid cover"}]},
            "subtitle": {"runs": [{"text": "Creator", "navigationEndpoint": {"browseEndpoint": {
                "browseId": CREATOR, "browseEndpointContextSupportedConfigs": {
                    "browseEndpointContextMusicConfig": {"pageType": "MUSIC_PAGE_TYPE_USER_CHANNEL"}
                }
            }}}, {"text": " • 500 views"}]},
            "navigationEndpoint": {"watchEndpoint": {
                "videoId": "abcdefgh123", "watchEndpointMusicSupportedConfigs": {
                    "watchEndpointMusicConfig": {"musicVideoType": "MUSIC_VIDEO_TYPE_UGC"}
                },
            }},
            "thumbnailRenderer": {"musicThumbnailRenderer": {"thumbnail": {"thumbnails": [
                {"url": "https://i.ytimg.com/vi/abcdefgh123/hqdefault.jpg", "width": 480, "height": 360}
            ]}}}
        }})
    }

    #[test]
    fn visual_channel_shows_public_videos_without_an_album_or_placeholder() {
        let raw = json!({
            "header": {"musicVisualHeaderRenderer": {
                "title": {"runs": [{"text": "Creator"}]},
                "foregroundThumbnail": {"musicThumbnailRenderer": {"thumbnail": {"thumbnails": [
                    {"url": "https://yt3.ggpht.com/avatar=s544", "width": 544, "height": 544},
                    {"url": "https://example.org/untrusted", "width": 4096, "height": 4096}
                ]}}},
                "subscriptionButton": {"subscribeButtonRenderer": {"channelId": CREATOR, "subscribed": false}}
            }},
            "contents": {"singleColumnBrowseResultsRenderer": {"tabs": [{"tabRenderer": {
                "selected": true,
                "content": {"sectionListRenderer": {"contents": [
                    {"musicCarouselShelfRenderer": {
                        "header": {"musicCarouselShelfBasicHeaderRenderer": {"title": {"runs": [{"text": "動画"}]}}},
                        "contents": [creator_video(), creator_video(), {"unknownRenderer": {}}]
                    }},
                    {"musicCarouselShelfRenderer": {
                        "contents": [{"musicTwoRowItemRenderer": {
                            "title": {"runs": [{"text": "Playlist"}]},
                            "navigationEndpoint": {"browseEndpoint": {"browseId": "VLPLexample"}}
                        }}]
                    }}
                ]}}
            }}]}}
        });
        let page = parse_page(&raw, CREATOR, false).unwrap();
        assert_eq!(page["title"], "Creator");
        assert_eq!(page["artworkURL"], "https://yt3.ggpht.com/avatar=s544");
        assert_eq!(page["channelID"], CREATOR);
        assert!(page.get("subscribed").is_none());
        assert_eq!(page["items"].as_array().unwrap().len(), 0);
        assert_eq!(page["albums"].as_array().unwrap().len(), 0);
        assert_eq!(page["videos"].as_array().unwrap().len(), 1);
        assert_eq!(page["videos"][0]["uri"], "youtube:track:abcdefgh123");
        assert_eq!(page["videos"][0]["artistItems"][0]["id"], CREATOR);
        assert_eq!(page["videos"][0]["artists"], "Creator");
    }

    #[test]
    fn music_artist_shows_partial_shelves_and_keeps_the_distinct_subscription_id() {
        let raw = json!({
            "header": {"musicImmersiveHeaderRenderer": {
                "title": {"simpleText": "Recording Artist"},
                "subscriptionButton": {"subscribeButtonRenderer": {"channelId": CREATOR, "subscribed": true}},
                "thumbnail": {"musicThumbnailRenderer": {"thumbnail": {"thumbnails": [
                    {"url": "https://yt3.googleusercontent.com/a=w2880-h1200-p-l90-rj", "width": 2880, "height": 1200}
                ]}}}
            }},
            "contents": {"twoColumnBrowseResultsRenderer": {
                "tabs": [{"tabRenderer": {"content": {"sectionListRenderer": {"contents": [
                    {"musicShelfRenderer": {
                        "title": {"simpleText": "人気曲"},
                        "contents": [{"musicResponsiveListItemRenderer": {
                            "playlistItemData": {"videoId": "abcdefgh124"},
                            "flexColumns": [{"musicResponsiveListItemFlexColumnRenderer": {
                                "text": {"simpleText": "Song"}
                            }}]
                        }}, {"unknownRenderer": {}}]
                    }}
                ]}}}}],
                "secondaryContents": {"sectionListRenderer": {"contents": [
                    {"musicCarouselShelfRenderer": {
                        "header": {"musicCarouselShelfBasicHeaderRenderer": {"title": {"simpleText": "シングルと EP"}}},
                        "contents": [{"musicTwoRowItemRenderer": {
                            "title": {"simpleText": "Release"},
                            "subtitle": {"simpleText": "シングル • 2026年"},
                            "navigationEndpoint": {"browseEndpoint": {"browseId": "MPREb_release"}}
                        }}]
                    }}
                ]}}
            }}
        });
        let page = parse_page(&raw, ARTIST, true).unwrap();
        assert_eq!(page["id"], ARTIST);
        assert_eq!(page["channelID"], CREATOR);
        assert_eq!(page["subscribed"], true);
        assert_eq!(
            page["artworkURL"],
            "https://yt3.googleusercontent.com/a=w544-h544-p-l90-rj"
        );
        assert_eq!(page["items"][0]["artistItems"][0]["id"], ARTIST);
        assert!(page["songsPlaylistID"].is_null());
        assert_eq!(page["albums"][0]["id"], "MPREb_release");
        assert_eq!(page["albums"][0]["releaseDate"], "2026");
        assert_eq!(page["albums"][0]["category"], "single");
        assert!(parse_page(&json!({"responseContext": {}}), ARTIST, false).is_err());
    }
}
