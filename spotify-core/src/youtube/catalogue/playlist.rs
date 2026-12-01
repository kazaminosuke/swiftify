// SPDX-License-Identifier: GPL-3.0-or-later
//
// Playlist edit actions and occurrence identifiers follow ytmusicapi at 28e00dd.
// Copyright (c) 2026 sigma67 (MIT). See ../catalogue-NOTICES.txt.

use super::{Session, YoutubeError, artwork, is_video_id, request_id, runs_text, valid_id};
use serde_json::{Value, json};

const PLAYLIST_SHELF: &str = "/contents/twoColumnBrowseResultsRenderer/secondaryContents/sectionListRenderer/contents/0/musicPlaylistShelfRenderer";

pub(super) fn write_operation(operation: &str) -> bool {
    matches!(
        operation,
        "playlistCreate"
            | "playlistUpdate"
            | "playlistDelete"
            | "playlistAdd"
            | "playlistRemove"
            | "playlistMove"
    )
}

fn editable_id(id: &str) -> Option<&str> {
    let id = id.strip_prefix("VL").unwrap_or(id);
    (id.starts_with("PL") && id.len() > 2 && valid_id(id)).then_some(id)
}

pub(super) struct OwnedDetails {
    pub(super) id: String,
    pub(super) title: Option<String>,
    pub(super) privacy: Option<String>,
}

pub(super) fn owned_details(response: &Value, playlist_id: &str) -> Option<OwnedDetails> {
    let playlist_id = editable_id(playlist_id)?;
    let header = response.pointer(
        "/contents/twoColumnBrowseResultsRenderer/tabs/0/tabRenderer/content/sectionListRenderer/contents/0/musicEditablePlaylistDetailHeaderRenderer",
    )?;
    let edit = header.pointer("/editHeader/musicPlaylistEditHeaderRenderer")?;
    let mut editable_ids = [edit.get("playlistId"), header.get("playlistId")]
        .into_iter()
        .flatten();
    let declared = editable_ids.next()?.as_str().and_then(editable_id)?;
    if declared != playlist_id
        || editable_ids.any(|value| value.as_str().and_then(editable_id) != Some(declared))
        || response
            .pointer(PLAYLIST_SHELF)
            .and_then(|shelf| shelf.get("playlistId"))
            .is_some_and(|value| value.as_str().and_then(editable_id) != Some(declared))
    {
        return None;
    }
    let title = edit
        .get("title")
        .map(runs_text)
        .filter(|title| !title.trim().is_empty());
    let privacy = edit
        .get("privacy")
        .and_then(Value::as_str)
        .filter(|value| matches!(*value, "PRIVATE" | "PUBLIC" | "UNLISTED"))
        .map(str::to_owned);
    Some(OwnedDetails {
        id: declared.to_owned(),
        title,
        privacy,
    })
}

fn owns_card(card: &Value, playlist_id: &str) -> bool {
    let Some(playlist_id) = editable_id(playlist_id) else {
        return false;
    };
    card.pointer("/menu/menuRenderer/items").and_then(Value::as_array)
        .into_iter().flatten().any(|action| {
            [
                "/menuNavigationItemRenderer/navigationEndpoint/playlistEditorEndpoint/playlistId",
                "/menuNavigationItemRenderer/navigationEndpoint/confirmDialogEndpoint/content/confirmDialogRenderer/confirmButton/buttonRenderer/serviceEndpoint/deletePlaylistEndpoint/playlistId",
            ].into_iter().any(|path| {
                action.pointer(path).and_then(Value::as_str).and_then(editable_id) == Some(playlist_id)
            })
        })
}

fn library_grid(response: &Value) -> Result<&Value, YoutubeError> {
    let tabs = response
        .pointer("/contents/singleColumnBrowseResultsRenderer/tabs")
        .and_then(Value::as_array)
        .ok_or(YoutubeError::Response)?;
    let mut found = None;
    for section in tabs
        .iter()
        .filter_map(|tab| {
            tab.pointer("/tabRenderer/content/sectionListRenderer/contents")
                .and_then(Value::as_array)
        })
        .flatten()
    {
        let direct = section.get("gridRenderer").into_iter();
        let wrapped = section
            .pointer("/itemSectionRenderer/contents")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|item| item.get("gridRenderer"));
        for grid in direct.chain(wrapped) {
            if found.replace(grid).is_some() {
                return Err(YoutubeError::Response);
            }
        }
    }
    found.ok_or(YoutubeError::Response)
}

fn library_continuation_items(response: &Value) -> Result<&[Value], YoutubeError> {
    let mut batches = response
        .get("onResponseReceivedActions")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|action| action.pointer("/appendContinuationItemsAction/continuationItems"));
    let items = batches
        .next()
        .and_then(Value::as_array)
        .ok_or(YoutubeError::Response)?;
    if batches.next().is_some() {
        return Err(YoutubeError::Response);
    }
    Ok(items)
}

pub(super) fn parse_song_count_text(text: &str) -> Option<u32> {
    for segment in text.split(['•', '·']) {
        let part = segment.trim();
        let lower = part.to_ascii_lowercase();
        if matches!(
            lower.as_str(),
            "no songs" | "no tracks" | "no videos" | "曲なし" | "曲はありません"
        ) {
            return Some(0);
        }
        let mut prefix_len = 0;
        let mut digits = String::new();
        for (idx, ch) in part.char_indices() {
            if ch.is_ascii_digit() {
                digits.push(ch);
                prefix_len = idx + ch.len_utf8();
            } else if !digits.is_empty() && matches!(ch, ',' | '\u{00a0}' | '\u{202f}') {
                prefix_len = idx + ch.len_utf8();
            } else {
                break;
            }
        }
        if digits.is_empty() {
            continue;
        }
        let rest = part[prefix_len..].trim().to_ascii_lowercase();
        if matches!(
            rest.as_str(),
            "song"
                | "songs"
                | "track"
                | "tracks"
                | "video"
                | "videos"
                | "曲"
                | "本の動画"
                | "本の曲"
                | "本"
                | "件"
        ) {
            if let Ok(count) = digits.parse::<u32>() {
                return Some(count);
            }
        }
    }
    None
}

fn subtitle_song_count(card: &Value) -> Option<u32> {
    ["/subtitle", "/secondSubtitle"]
        .into_iter()
        .filter_map(|path| card.pointer(path).map(runs_text))
        .find_map(|text| parse_song_count_text(&text))
}

pub(super) fn header_song_count(response: &Value) -> Option<u32> {
    let header_paths = [
        "/contents/twoColumnBrowseResultsRenderer/tabs/0/tabRenderer/content/sectionListRenderer/contents/0/musicEditablePlaylistDetailHeaderRenderer/header/musicResponsiveHeaderRenderer/secondSubtitle",
        "/contents/twoColumnBrowseResultsRenderer/tabs/0/tabRenderer/content/sectionListRenderer/contents/0/musicResponsiveHeaderRenderer/secondSubtitle",
        "/header/musicEditablePlaylistDetailHeaderRenderer/header/musicDetailHeaderRenderer/secondSubtitle",
        "/header/musicDetailHeaderRenderer/secondSubtitle",
        "/contents/twoColumnBrowseResultsRenderer/tabs/0/tabRenderer/content/sectionListRenderer/contents/0/musicEditablePlaylistDetailHeaderRenderer/header/musicResponsiveHeaderRenderer/subtitle",
        "/contents/twoColumnBrowseResultsRenderer/tabs/0/tabRenderer/content/sectionListRenderer/contents/0/musicResponsiveHeaderRenderer/subtitle",
        "/header/musicEditablePlaylistDetailHeaderRenderer/header/musicDetailHeaderRenderer/subtitle",
        "/header/musicDetailHeaderRenderer/subtitle",
    ];
    for path in header_paths {
        if let Some(text) = response.pointer(path).map(runs_text)
            && let Some(count) = parse_song_count_text(&text)
        {
            return Some(count);
        }
    }
    if let Some(shelf) = response.pointer(PLAYLIST_SHELF) {
        let items = shelf
            .get("contents")
            .and_then(Value::as_array)
            .map(Vec::as_slice)
            .unwrap_or(&[]);
        let has_continuation = shelf.get("continuations").is_some()
            || items
                .iter()
                .any(|row| row.get("continuationItemRenderer").is_some());
        if !has_continuation {
            let song_rows = items
                .iter()
                .filter(|row| row.get("musicResponsiveListItemRenderer").is_some())
                .count();
            return u32::try_from(song_rows).ok();
        }
    }
    None
}

fn library_card(item: &Value) -> Result<Option<Value>, YoutubeError> {
    if item.get("musicCreatePlaylistButtonRenderer").is_some()
        || item.get("continuationItemRenderer").is_some()
    {
        return Ok(None);
    }
    let card = item
        .get("musicTwoRowItemRenderer")
        .ok_or(YoutubeError::Response)?;
    if card
        .pointer("/navigationEndpoint/createPlaylistEndpoint")
        .is_some()
        || card
            .pointer("/title/runs/0/navigationEndpoint/createPlaylistEndpoint")
            .is_some()
    {
        return Ok(None);
    }
    let direct = card.pointer("/navigationEndpoint/browseEndpoint");
    let title = card.pointer("/title/runs/0/navigationEndpoint/browseEndpoint");
    let page_type = direct
        .or(title)
        .and_then(|endpoint| {
            endpoint.pointer(
                "/browseEndpointContextSupportedConfigs/browseEndpointContextMusicConfig/pageType",
            )
        })
        .and_then(Value::as_str);
    if matches!(
        page_type,
        Some(
            "MUSIC_PAGE_TYPE_ALBUM"
                | "MUSIC_PAGE_TYPE_ARTIST"
                | "MUSIC_PAGE_TYPE_USER_CHANNEL"
                | "MUSIC_PAGE_TYPE_PODCAST_SHOW_DETAIL"
        )
    ) {
        return Ok(None);
    }
    let ids = [direct, title]
        .into_iter()
        .flatten()
        .map(|endpoint| {
            let id = endpoint
                .get("browseId")
                .and_then(Value::as_str)
                .ok_or(YoutubeError::Response)?;
            let canonical = id.strip_prefix("VL").unwrap_or(id);
            (valid_id(canonical) && (id.starts_with("VL") || id.starts_with("PL")))
                .then_some(canonical)
                .ok_or(YoutubeError::Response)
        })
        .collect::<Result<Vec<_>, _>>()?;
    let id = *ids.first().ok_or(YoutubeError::Response)?;
    if ids.iter().any(|other| *other != id) {
        return Err(YoutubeError::Response);
    }
    if matches!(id, "LM" | "SE") {
        return Ok(None);
    }
    let name = card
        .get("title")
        .map(runs_text)
        .filter(|name| !name.trim().is_empty())
        .ok_or(YoutubeError::Response)?;
    let author = card.pointer("/subtitle").map(runs_text).and_then(|text| {
        text.split(['•', '·'])
            .map(str::trim)
            .find(|segment| {
                !segment.is_empty()
                    && !matches!(
                        segment.to_ascii_lowercase().as_str(),
                        "playlist" | "プレイリスト" | "album" | "アルバム"
                    )
                    && parse_song_count_text(segment).is_none()
            })
            .map(str::to_owned)
    });
    let mut result = json!({
        "kind": "playlist", "id": id, "uri": format!("youtube:playlist:{id}"),
        "name": name, "ownerName": author, "artworkURL": artwork(card), "owned": owns_card(card, id),
    });
    if let Some(count) = subtitle_song_count(card) {
        result["songCount"] = json!(count);
    }
    Ok(Some(result))
}

pub(super) fn library_page(response: &Value, continuing: bool) -> Result<Value, YoutubeError> {
    let grid = if continuing {
        response.pointer("/continuationContents/gridContinuation")
    } else {
        Some(library_grid(response)?)
    };
    let items = match grid {
        Some(grid) => match grid.get("items") {
            Some(items) => items.as_array().ok_or(YoutubeError::Response)?.as_slice(),
            // The last library page can be an explicitly scoped continuation
            // with neither rows nor a cursor, only renderer metadata.
            None if continuing
                && grid.as_object().is_some_and(|fields| {
                    fields.len() == 2
                        && fields.get("trackingParams").is_some_and(Value::is_string)
                        && fields.get("itemSize").is_some_and(Value::is_string)
                }) =>
            {
                &[]
            }
            None => return Err(YoutubeError::Response),
        },
        None => library_continuation_items(response)?,
    };
    let levels = match grid.and_then(|grid| grid.get("continuations")) {
        Some(levels) => levels.as_array().ok_or(YoutubeError::Response)?.as_slice(),
        None => &[],
    };
    let mut cursor = None;
    let paths = levels
        .iter()
        .map(|item| item.pointer("/nextContinuationData/continuation"))
        .chain(
            items
                .iter()
                .filter_map(|item| item.get("continuationItemRenderer"))
                .map(|item| item.pointer("/continuationEndpoint/continuationCommand/token")),
        );
    for candidate in paths {
        let token = candidate
            .and_then(Value::as_str)
            .filter(|token| {
                !token.is_empty()
                    && token.len() <= 8192
                    && token.bytes().all(|byte| byte.is_ascii_graphic())
            })
            .ok_or(YoutubeError::Response)?;
        if cursor
            .replace(token)
            .is_some_and(|previous| previous != token)
        {
            return Err(YoutubeError::Response);
        }
    }
    let cards = items
        .iter()
        .filter_map(|item| library_card(item).transpose())
        .collect::<Result<Vec<_>, _>>()?;
    Ok(json!({"items": cards, "continuation": cursor}))
}

pub(super) fn page_items(response: &Value, continuation: bool) -> Option<&[Value]> {
    let rows = if continuation {
        response
            .pointer("/onResponseReceivedActions/0/appendContinuationItemsAction/continuationItems")
    } else {
        response.pointer(PLAYLIST_SHELF)?.get("contents")
    };
    rows?.as_array().map(Vec::as_slice)
}

pub(super) fn occurrence(row: &Value, playlist_id: &str, video_id: &str) -> Option<String> {
    let row = row.get("musicResponsiveListItemRenderer")?;
    let playlist_id = editable_id(playlist_id)?;
    let removal = row
        .pointer("/menu/menuRenderer/items")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|item| {
            item.pointer("/menuServiceItemRenderer/serviceEndpoint/playlistEditEndpoint")
        })
        .filter(|endpoint| {
            endpoint
                .get("playlistId")
                .and_then(Value::as_str)
                .and_then(editable_id)
                == Some(playlist_id)
        })
        .filter_map(|endpoint| endpoint.get("actions").and_then(Value::as_array))
        .flatten()
        .find(|action| {
            action["action"] == "ACTION_REMOVE_VIDEO" && action["removedVideoId"] == video_id
        })
        .and_then(|action| action.get("setVideoId").and_then(Value::as_str));
    let data = row.get("playlistItemData");
    let indexed = data
        .filter(|data| data["videoId"] == video_id)
        .and_then(|data| data.get("playlistSetVideoId").and_then(Value::as_str));
    if let (Some(removal), Some(indexed)) = (removal, indexed)
        && removal != indexed
    {
        return None;
    }
    removal
        .or(indexed)
        .filter(|id| valid_id(id))
        .map(str::to_owned)
}

fn text<'a>(request: &'a Value, field: &str, max: usize) -> Result<&'a str, YoutubeError> {
    request
        .get(field)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| value.encode_utf16().count() <= max)
        .filter(|value| {
            !value
                .chars()
                .any(|ch| ch.is_control() && !matches!(ch, '\n' | '\t'))
        })
        .ok_or(YoutubeError::InvalidRequest)
}

fn privacy(request: &Value) -> Result<Option<&str>, YoutubeError> {
    match request.get("privacy") {
        None => Ok(None),
        Some(Value::String(value))
            if matches!(value.as_str(), "PRIVATE" | "PUBLIC" | "UNLISTED") =>
        {
            Ok(Some(value))
        }
        _ => Err(YoutubeError::InvalidRequest),
    }
}

fn metadata(request: &Value) -> Result<(&str, &str), YoutubeError> {
    let title = text(request, "title", 150)?;
    if title.is_empty()
        || title
            .chars()
            .any(|ch| ch.is_control() || matches!(ch, '<' | '>'))
    {
        return Err(YoutubeError::InvalidRequest);
    }
    let description = text(request, "description", 5_000)?;
    Ok((title, description))
}

fn track_id(request: &Value) -> Result<&str, YoutubeError> {
    let id = request_id(request, "videoId", "track")?;
    is_video_id(id)
        .then_some(id)
        .ok_or(YoutubeError::InvalidRequest)
}

fn occurrence_id<'a>(request: &'a Value, field: &str) -> Result<&'a str, YoutubeError> {
    request
        .get(field)
        .and_then(Value::as_str)
        .filter(|id| valid_id(id))
        .ok_or(YoutubeError::InvalidRequest)
}

fn write_request(operation: &str, request: &Value) -> Result<(&'static str, Value), YoutubeError> {
    if operation == "playlistCreate" {
        let (title, description) = metadata(request)?;
        return Ok((
            "playlist/create",
            json!({
                "title": title, "description": description,
                "privacyStatus": privacy(request)?.unwrap_or("PRIVATE")
            }),
        ));
    }

    let id =
        editable_id(request_id(request, "id", "playlist")?).ok_or(YoutubeError::InvalidRequest)?;
    let actions = match operation {
        "playlistUpdate" => {
            let (title, description) = metadata(request)?;
            let mut actions = vec![
                json!({"action": "ACTION_SET_PLAYLIST_NAME", "playlistName": title}),
                json!({"action": "ACTION_SET_PLAYLIST_DESCRIPTION", "playlistDescription": description}),
            ];
            if let Some(privacy) = privacy(request)? {
                actions.push(
                    json!({"action": "ACTION_SET_PLAYLIST_PRIVACY", "playlistPrivacy": privacy}),
                );
            }
            actions
        }
        "playlistDelete" => return Ok(("playlist/delete", json!({"playlistId": id}))),
        "playlistAdd" => {
            vec![json!({"action": "ACTION_ADD_VIDEO", "addedVideoId": track_id(request)?})]
        }
        "playlistRemove" => vec![json!({
            "action": "ACTION_REMOVE_VIDEO", "removedVideoId": track_id(request)?,
            "setVideoId": occurrence_id(request, "occurrence")?
        })],
        "playlistMove" => {
            let occurrence = occurrence_id(request, "occurrence")?;
            let mut action =
                json!({"action": "ACTION_MOVE_VIDEO_BEFORE", "setVideoId": occurrence});
            if request.get("before").is_some() {
                let before = occurrence_id(request, "before")?;
                if before == occurrence {
                    return Err(YoutubeError::InvalidRequest);
                }
                action["movedSetVideoIdSuccessor"] = before.into();
            }
            vec![action]
        }
        _ => return Err(YoutubeError::InvalidRequest),
    };
    Ok((
        "browse/edit_playlist",
        json!({"playlistId": id, "actions": actions}),
    ))
}

fn confirmed(operation: &str, response: Value) -> Result<Value, YoutubeError> {
    let status = response.get("status");
    if status.is_some() && status != Some(&json!("STATUS_SUCCEEDED")) {
        return Err(YoutubeError::Response);
    }
    if operation == "playlistCreate" {
        let id = response
            .get("playlistId")
            .and_then(Value::as_str)
            .and_then(editable_id)
            .ok_or(YoutubeError::Response)?;
        return Ok(json!({"playlistId": id}));
    }
    if status.is_none() {
        return Err(YoutubeError::Response);
    }
    Ok(json!({"updated": true}))
}

impl Session {
    pub(super) async fn catalogue_playlist_write(
        &self,
        operation: &str,
        request: &Value,
    ) -> Result<Value, YoutubeError> {
        if !self.is_authenticated() {
            return Err(YoutubeError::Unavailable);
        }
        let (endpoint, body) = write_request(operation, request)?;
        confirmed(operation, self.post(endpoint, &[], body).await?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_owned_details_use_the_matching_editable_header() {
        let mut response = json!({"contents":{"twoColumnBrowseResultsRenderer":{
            "tabs":[{"tabRenderer":{"content":{"sectionListRenderer":{"contents":[{
                "musicEditablePlaylistDetailHeaderRenderer":{
                    "playlistId":"VLPLsample",
                    "editHeader":{"musicPlaylistEditHeaderRenderer":{
                        "playlistId":"PLsample", "title":{"runs":[{"text":"Private test"}]}, "privacy":"PRIVATE"
                    }}
                }
            }]}}}}],
            "secondaryContents":{"sectionListRenderer":{"contents":[{"musicPlaylistShelfRenderer":{"playlistId":"PLsample"}}]}}
        }}});
        let details = owned_details(&response, "VLPLsample").unwrap();
        assert_eq!(details.id, "PLsample");
        assert_eq!(details.title.as_deref(), Some("Private test"));
        assert_eq!(details.privacy.as_deref(), Some("PRIVATE"));
        assert!(page_items(&response, false).is_none());
        assert!(owned_details(&response, "VLPLother").is_none());

        let shelf = response.pointer_mut(PLAYLIST_SHELF).unwrap();
        shelf["playlistId"] = json!("PLdifferent");
        assert!(owned_details(&response, "VLPLsample").is_none());
    }

    #[test]
    fn library_requires_exact_owned_id_and_allows_sparse_card_metadata() {
        let menu_item = json!({"menuNavigationItemRenderer":{"navigationEndpoint":{"confirmDialogEndpoint":{
            "content":{"confirmDialogRenderer":{"confirmButton":{"buttonRenderer":{"serviceEndpoint":{
                "deletePlaylistEndpoint":{"playlistId":"PLsample"}
            }}}}}
        }}}});
        let card = |id: &str| {
            json!({"musicTwoRowItemRenderer":{
                "navigationEndpoint":{"browseEndpoint":{"browseId":id}},
                "title":{"runs":[{"text":"Fixture"}]},
                "subtitle":{"runs":[{"text":"0 songs"}]},
                "menu":{"menuRenderer":{"items":[menu_item.clone()]}}
            }})
        };
        let response = json!({"continuationContents":{"gridContinuation":{"items":[
            card("VLPLsample"),
            card("VLPLsaved")
        ]}}});
        let page = library_page(&response, true).unwrap();
        assert_eq!(page["items"][0]["owned"], true);
        assert_eq!(page["items"][0]["id"], "PLsample");
        assert_eq!(page["items"][1]["owned"], false);
        assert!(page["items"][0]["ownerName"].is_null());
        assert!(page["items"][0]["artworkURL"].is_null());
        assert_eq!(page["items"][0]["songCount"], 0);
    }

    #[test]
    fn library_card_reads_track_counts_from_english_and_japanese_subtitles() {
        let with_subtitle = |runs: Value| {
            json!({"musicTwoRowItemRenderer":{
                "navigationEndpoint":{"browseEndpoint":{"browseId":"VLPL123456"}},
                "title":{"runs":[{"text":"Mix"}]},
                "subtitle":{"runs":runs}
            }})
        };
        let a = library_card(&with_subtitle(json!([{"text": "Author"}, {"text": " • "}, {"text": "42 songs"}]))).unwrap().unwrap();
        assert_eq!(a["songCount"], 42);
        let b = library_card(&with_subtitle(json!([{"text": "1 song"}]))).unwrap().unwrap();
        assert_eq!(b["songCount"], 1);
        let c = library_card(&with_subtitle(json!([{"text": "作成者"}, {"text": " • "}, {"text": "18 曲"}]))).unwrap().unwrap();
        assert_eq!(c["songCount"], 18);
        let d = library_card(&with_subtitle(json!([{"text": "2024"}]))).unwrap().unwrap();
        assert!(d.get("songCount").is_none());
    }

    #[test]
    fn library_accepts_both_paging_formats_and_rejects_incomplete_inventory() {
        let control =
            json!({"musicTwoRowItemRenderer":{"navigationEndpoint":{"createPlaylistEndpoint":{}}}});
        let card = json!({"musicTwoRowItemRenderer":{
            "navigationEndpoint":{"browseEndpoint":{"browseId":"VLPLowned"}},
            "title":{"runs":[{"text":"A named playlist"}]}
        }});
        let grid = json!({"items":[control, card.clone()], "continuations":[{"nextContinuationData":{"continuation":"abc"}}]});
        let wrap = |grid: Value| {
            json!({"contents":{"singleColumnBrowseResultsRenderer":{"tabs":[
                {"tabRenderer":{"content":{"sectionListRenderer":{"contents":[]}}}},
                {"tabRenderer":{"content":{"sectionListRenderer":{"contents":[{"itemSectionRenderer":{"contents":[{"gridRenderer":grid}]}}]}}}}
            ]}}})
        };
        let first = library_page(&wrap(grid), false).unwrap();
        assert_eq!(first["items"].as_array().unwrap().len(), 1);
        assert_eq!(first["continuation"], "abc");

        let empty = json!({"continuationContents":{"gridContinuation":{"items":[]}}});
        let end = library_page(&empty, true).unwrap();
        assert_eq!(end["items"], json!([]));
        assert!(end["continuation"].is_null());

        let final_grid = json!({"trackingParams":"fixture", "itemSize":"GRID_ITEM_SIZE_DEFAULT"});
        let final_page = |grid: Value| json!({"continuationContents":{"gridContinuation":grid}});
        assert_eq!(
            library_page(&final_page(final_grid.clone()), true).unwrap()["items"],
            json!([])
        );
        assert!(library_page(&wrap(final_grid.clone()), false).is_err());
        let mut incomplete = final_grid;
        incomplete["continuations"] =
            json!([{"nextContinuationData":{"continuation":"missing-rows"}}]);
        assert!(library_page(&final_page(incomplete), true).is_err());
        assert!(library_page(&final_page(json!({"items":null})), true).is_err());

        let continued = json!({"onResponseReceivedActions":[{"appendContinuationItemsAction":{"continuationItems":[
            card.clone(), {"continuationItemRenderer":{"continuationEndpoint":{"continuationCommand":{"token":"def"}}}}
        ]}}]});
        assert_eq!(
            library_page(&continued, true).unwrap()["continuation"],
            "def"
        );
        let mut ambiguous = card;
        ambiguous["musicTwoRowItemRenderer"]["title"] = json!({"runs":[
            {"text":"A named playlist","navigationEndpoint":{"browseEndpoint":{"browseId":"VLPLdifferent"}}}
        ]});
        assert!(library_page(&wrap(json!({"items":[ambiguous]})), false).is_err());
        assert!(
            library_page(
                &wrap(json!({"items":[{"musicTwoRowItemRenderer":{}}]})),
                false
            )
            .is_err()
        );
    }

    #[test]
    fn binds_occurrence_to_video_and_playlist() {
        let row = json!({"musicResponsiveListItemRenderer": {
            "playlistItemData": {"playlistSetVideoId": "entry-2", "videoId": "NPdgPZ0u3zQ"},
            "menu": {"menuRenderer": {"items": [{"menuServiceItemRenderer": {"serviceEndpoint": {
                "playlistEditEndpoint": {"playlistId": "PLsample", "actions": [{
                    "action": "ACTION_REMOVE_VIDEO", "removedVideoId": "NPdgPZ0u3zQ", "setVideoId": "entry-2"
                }]}
            }}}]}}
        }});
        assert_eq!(
            occurrence(&row, "VLPLsample", "NPdgPZ0u3zQ").as_deref(),
            Some("entry-2")
        );
        assert_eq!(occurrence(&row, "PLsample", "Pk9vPMurHVo"), None);
        let mut conflicting = row;
        conflicting["musicResponsiveListItemRenderer"]["playlistItemData"]["playlistSetVideoId"] =
            json!("entry-1");
        assert_eq!(occurrence(&conflicting, "PLsample", "NPdgPZ0u3zQ"), None);
    }

    #[test]
    fn mutations_use_private_defaults_and_exact_occurrence() {
        let create = json!({"title": " Trip ", "description": ""});
        let (endpoint, body) = write_request("playlistCreate", &create).unwrap();
        assert_eq!(endpoint, "playlist/create");
        assert_eq!(
            body,
            json!({"title": "Trip", "description": "", "privacyStatus": "PRIVATE"})
        );

        let base = json!({"id": "youtube:playlist:VLPLsample", "videoId": "NPdgPZ0u3zQ", "occurrence": "entry-2"});
        let (endpoint, remove) = write_request("playlistRemove", &base).unwrap();
        assert_eq!(endpoint, "browse/edit_playlist");
        assert_eq!(
            remove,
            json!({"playlistId": "PLsample", "actions": [{
                "action": "ACTION_REMOVE_VIDEO", "removedVideoId": "NPdgPZ0u3zQ", "setVideoId": "entry-2"
            }]})
        );
        let (_, add) = write_request("playlistAdd", &base).unwrap();
        assert_eq!(add["actions"][0]["addedVideoId"], "NPdgPZ0u3zQ");
        let (_, end) = write_request("playlistMove", &base).unwrap();
        assert_eq!(
            end["actions"][0],
            json!({"action":"ACTION_MOVE_VIDEO_BEFORE", "setVideoId":"entry-2"})
        );

        let (_, update) = write_request(
            "playlistUpdate",
            &json!({"id":"PLsample","title":"New","description":""}),
        )
        .unwrap();
        assert_eq!(update["actions"].as_array().unwrap().len(), 2);
        assert_eq!(update["actions"][1]["playlistDescription"], "");
        assert!(write_request("playlistDelete", &json!({"id":"VLMPREb_sample"})).is_err());
        assert!(
            write_request(
                "playlistMove",
                &json!({"id":"PLsample","occurrence":"same","before":"same"})
            )
            .is_err()
        );
    }

    #[test]
    fn only_acknowledged_mutations_can_update_ui() {
        assert_eq!(
            confirmed("playlistCreate", json!({"playlistId":"PLsample"})).unwrap()["playlistId"],
            "PLsample"
        );
        assert!(
            confirmed(
                "playlistCreate",
                json!({"status":"STATUS_FAILED", "playlistId":"PLsample"})
            )
            .is_err()
        );
        assert!(confirmed("playlistDelete", json!({})).is_err());
        assert!(confirmed("playlistRemove", json!({"status":"STATUS_FAILED"})).is_err());
        assert_eq!(
            confirmed("playlistMove", json!({"status":"STATUS_SUCCEEDED"})).unwrap()["updated"],
            true
        );
    }

    #[test]
    fn parses_comma_and_japanese_song_counts_and_header_fallbacks() {
        assert_eq!(parse_song_count_text("プレイリスト • Alice • 1,234 曲"), Some(1234));
        assert_eq!(parse_song_count_text("42 本の曲"), Some(42));
        assert_eq!(parse_song_count_text("15 本"), Some(15));
        assert_eq!(parse_song_count_text("No songs"), Some(0));
        assert_eq!(parse_song_count_text("プレイリスト • Alice"), None);

        let header = json!({
            "contents": {"twoColumnBrowseResultsRenderer": {"tabs": [{"tabRenderer": {"content": {"sectionListRenderer": {"contents": [
                {"musicEditablePlaylistDetailHeaderRenderer": {"header": {"musicResponsiveHeaderRenderer": {
                    "secondSubtitle": {"runs": [{"text": "1,024 曲"}, {"text": " • "}, {"text": "50 時間"}]}
                }}}}
            ]}}}}]}}
        });
        assert_eq!(header_song_count(&header), Some(1024));

        let empty_shelf = json!({
            "contents": {"twoColumnBrowseResultsRenderer": {"secondaryContents": {"sectionListRenderer": {"contents": [
                {"musicPlaylistShelfRenderer": {"contents": []}}
            ]}}}}
        });
        assert_eq!(header_song_count(&empty_shelf), Some(0));
    }
}
