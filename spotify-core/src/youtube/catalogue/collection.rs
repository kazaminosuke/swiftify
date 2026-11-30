// SPDX-License-Identifier: GPL-3.0-or-later
//
// Library collections, saves and subscriptions. Request shapes follow the pinned
// ytmapi-rs queries (MIT, see ../catalogue-NOTICES.txt). The account menu header
// path follows ytmusicapi at 28e00dd (MIT).

use super::{
    Session, YoutubeError, artwork, parse_page, request_cursor, request_id, runs_text, thumbnail,
    valid_id,
};
use serde_json::{Value, json};
use ytmapi_rs::{
    common::{
        AlbumID, ArtistChannelID, BrowseParams, FeedbackTokenRemoveFromHistory, LibraryStatus,
        LikeStatus, PlaylistID, YoutubeID,
    },
    parse::{GetArtistAlbumsAlbum, LibraryArtistSubscription, SearchResultAlbum},
    query::{
        GetAlbumQuery, GetArtistAlbumsQuery, GetArtistQuery, GetLibraryAlbumsQuery,
        GetLibraryArtistSubscriptionsQuery, PostQuery, RatePlaylistQuery,
        RemoveHistoryItemsQuery, SubscribeArtistQuery, UnsubscribeArtistsQuery,
    },
};

/// Operations handled here. Writes are listed separately so the dispatcher can
/// refuse continuation cursors and anonymous sessions before any request.
pub(super) fn operation(operation: &str) -> bool {
    read_operation(operation) || write_operation(operation)
}

fn read_operation(operation: &str) -> bool {
    matches!(
        operation,
        "libraryAlbums" | "libraryArtists" | "artistReleases" | "account"
    )
}

fn write_operation(operation: &str) -> bool {
    matches!(
        operation,
        "albumSave"
            | "albumUnsave"
            | "playlistSave"
            | "playlistUnsave"
            | "artistSubscribe"
            | "artistUnsubscribe"
            | "historyRemove"
    )
}

fn album_card(row: SearchResultAlbum) -> Option<Value> {
    let id = row.album_id.get_raw();
    valid_id(id).then(|| {
        json!({
            "kind": "album", "id": id, "uri": format!("youtube:album:{id}"),
            "name": row.title, "artists": row.artist, "artworkURL": thumbnail(&row.thumbnails),
            "releaseDate": row.year, "saved": true,
        })
    })
}

fn release_card(row: GetArtistAlbumsAlbum) -> Option<Value> {
    let id = row.browse_id.get_raw();
    valid_id(id).then(|| {
        json!({
            "kind": "album", "id": id, "uri": format!("youtube:album:{id}"),
            "name": row.title, "artworkURL": thumbnail(&row.thumbnails),
            "releaseDate": row.year.unwrap_or_default(),
            "category": row.category.unwrap_or_default(),
        })
    })
}

fn artist_card(row: LibraryArtistSubscription) -> Option<Value> {
    let id = row.channel_id.get_raw();
    valid_id(id).then(|| {
        json!({
            "kind": "artist", "id": id, "uri": format!("youtube:artist:{id}"),
            "name": row.name, "artworkURL": thumbnail(&row.thumbnails),
            "subscribers": row.subscribers, "subscribed": true,
        })
    })
}

/// The signed-in account's display name, handle and picture from the account
/// menu. The e-mail address that the same header may carry is never returned.
pub(super) fn account_header(response: &Value) -> Option<Value> {
    let header = response
        .pointer("/actions/0/openPopupAction/popup/multiPageMenuRenderer/header/activeAccountHeaderRenderer")?;
    let name = runs_text(header.get("accountName")?);
    let name = name.trim();
    if name.is_empty() || name.len() > 256 || name.chars().any(char::is_control) {
        return None;
    }
    let handle = header
        .get("channelHandle")
        .map(runs_text)
        .map(|text| text.trim().to_owned())
        .filter(|text| text.len() <= 128 && !text.chars().any(char::is_control))
        .unwrap_or_default();
    let photo = header
        .pointer("/accountPhoto/thumbnails")
        .and_then(Value::as_array)
        .and_then(|items| {
            items
                .iter()
                .filter_map(|item| {
                    let url = item.get("url")?.as_str()?;
                    let width = item.get("width").and_then(Value::as_u64).unwrap_or(0);
                    super::image_url(url).map(|url| (width, url))
                })
                .max_by_key(|(width, _)| *width)
                .map(|(_, url)| url)
        });
    Some(json!({ "name": name, "handle": handle, "photoURL": photo }))
}

/// A write that returned a normal response context, and no error object (the
/// transport already maps error objects to failures).
fn acknowledged(response: &Value) -> bool {
    response.get("responseContext").is_some_and(Value::is_object)
}

fn text_field<'a>(request: &'a Value, key: &str, max: usize) -> Result<&'a str, YoutubeError> {
    request
        .get(key)
        .and_then(Value::as_str)
        .filter(|text| {
            !text.is_empty()
                && text.len() <= max
                && text.bytes().all(|ch| ch.is_ascii_graphic())
        })
        .ok_or(YoutubeError::InvalidRequest)
}

fn parse_library_albums_fallback(response: &Value, continuing: bool) -> Result<Value, YoutubeError> {
    let grid = if continuing {
        response.pointer("/continuationContents/gridContinuation")
    } else {
        response
            .pointer("/contents/singleColumnBrowseResultsRenderer/tabs/0/tabRenderer/content/sectionListRenderer/contents")
            .and_then(Value::as_array)
            .and_then(|sections| {
                sections.iter().find_map(|section| {
                    section.get("gridRenderer").or_else(|| {
                        section
                            .pointer("/itemSectionRenderer/contents")
                            .and_then(Value::as_array)
                            .and_then(|inner| inner.iter().find_map(|row| row.get("gridRenderer")))
                    })
                })
            })
    };
    let Some(grid) = grid else {
        // An empty library returns a message or filter chips with no grid.
        if !continuing
            && response
                .pointer("/contents/singleColumnBrowseResultsRenderer/tabs/0/tabRenderer/content/sectionListRenderer")
                .is_some()
        {
            return Ok(json!({ "items": [], "continuation": null }));
        }
        return Err(YoutubeError::Response);
    };
    let next = grid
        .pointer("/continuations/0/nextContinuationData/continuation")
        .and_then(Value::as_str)
        .filter(|cursor| !cursor.is_empty() && cursor.len() <= 4096)
        .map(str::to_owned);
    let mut items = Vec::new();
    for entry in grid.get("items").and_then(Value::as_array).into_iter().flatten() {
        let Some(card) = entry.get("musicTwoRowItemRenderer") else {
            continue;
        };
        let Some(id) = card
            .pointer("/navigationEndpoint/browseEndpoint/browseId")
            .or_else(|| card.pointer("/title/runs/0/navigationEndpoint/browseEndpoint/browseId"))
            .and_then(Value::as_str)
            .filter(|id| valid_id(id))
        else {
            continue;
        };
        let name = card.get("title").map(runs_text).unwrap_or_default();
        if name.trim().is_empty() {
            continue;
        }
        let subtitle = card.get("subtitle").map(runs_text).unwrap_or_default();
        let parts: Vec<_> = subtitle.split('•').map(str::trim).filter(|s| !s.is_empty()).collect();
        let (artists, release_date) = match parts.as_slice() {
            [_, artist, year, ..] => ((*artist).to_owned(), (*year).to_owned()),
            [first, second] if second.chars().any(|ch| ch.is_ascii_digit()) && second.len() <= 8 => {
                ((*first).to_owned(), (*second).to_owned())
            }
            [_, artist] => ((*artist).to_owned(), String::new()),
            _ => (String::new(), String::new()),
        };
        items.push(json!({
            "kind": "album", "id": id, "uri": format!("youtube:album:{id}"),
            "name": name, "artists": artists, "artworkURL": artwork(card),
            "releaseDate": release_date, "saved": true,
        }));
    }
    Ok(json!({ "items": items, "continuation": next }))
}

impl Session {
    pub(super) async fn catalogue_collection(
        &self,
        operation: &str,
        request: &Value,
    ) -> Result<Value, YoutubeError> {
        let continuation = request_cursor(request)?;
        if continuation.is_some() && !matches!(operation, "libraryAlbums" | "libraryArtists") {
            return Err(YoutubeError::InvalidRequest);
        }
        if (write_operation(operation)
            || matches!(operation, "libraryAlbums" | "libraryArtists" | "account"))
            && !self.is_authenticated()
        {
            return Err(YoutubeError::Unavailable);
        }
        match operation {
            "libraryAlbums" => {
                let query = GetLibraryAlbumsQuery::default();
                let raw = self.catalogue_response(&query, continuation).await?;
                if let Ok((items, next)) = parse_page(&query, raw.clone(), continuation.is_some()) {
                    let items: Vec<_> = items.into_iter().filter_map(album_card).collect();
                    return Ok(json!({ "items": items, "continuation": next }));
                }
                parse_library_albums_fallback(&raw, continuation.is_some())
            }
            "libraryArtists" => {
                let (items, next) = self
                    .catalogue_page(&GetLibraryArtistSubscriptionsQuery::default(), continuation)
                    .await?;
                let items: Vec<_> = items.into_iter().filter_map(artist_card).collect();
                Ok(json!({ "items": items, "continuation": next }))
            }
            "artistReleases" => {
                let channel = request_id(request, "id", "artist")?;
                let params = text_field(request, "params", 4096)?;
                let query = GetArtistAlbumsQuery::new(
                    ArtistChannelID::from_raw(channel),
                    BrowseParams::from_raw(params),
                );
                let items = self.catalogue_query(&query).await?;
                let items: Vec<_> = items.into_iter().filter_map(release_card).collect();
                Ok(json!({ "items": items }))
            }
            "account" => {
                let raw = self.post("account/account_menu", &[], json!({})).await?;
                account_header(&raw).ok_or(YoutubeError::Response)
            }
            "albumSave" | "albumUnsave" => {
                let id = request_id(request, "id", "album")?;
                let desired = operation == "albumSave";
                self.album_library_write(id, desired).await
            }
            "playlistSave" | "playlistUnsave" => {
                let id = request_id(request, "id", "playlist")?;
                let id = id.strip_prefix("VL").unwrap_or(id);
                if id.starts_with("MPRE") || id == "LM" || id.is_empty() {
                    return Err(YoutubeError::InvalidRequest);
                }
                let desired = operation == "playlistSave";
                let rating = if desired { LikeStatus::Liked } else { LikeStatus::Indifferent };
                let query = RatePlaylistQuery::new(PlaylistID::from_raw(id), rating);
                if !acknowledged(&self.write(&query).await?) {
                    return Err(YoutubeError::Response);
                }
                // The playlist header does not carry a stable saved flag, so the
                // caller confirms the change by reloading the library list.
                Ok(json!({ "saved": desired, "confirmed": Value::Null }))
            }
            "artistSubscribe" | "artistUnsubscribe" => {
                let id = request_id(request, "id", "artist")?;
                let desired = operation == "artistSubscribe";
                self.artist_subscription_write(id, desired).await
            }
            "historyRemove" => {
                let token = text_field(request, "token", 4096)?;
                let query = RemoveHistoryItemsQuery::new(vec![
                    FeedbackTokenRemoveFromHistory::from_raw(token),
                ]);
                let outcome = self.catalogue_query(&query).await?;
                if outcome.as_slice() != [ytmapi_rs::common::ApiOutcome::Success] {
                    return Err(YoutubeError::Response);
                }
                Ok(json!({ "removed": true }))
            }
            _ => Err(YoutubeError::InvalidRequest),
        }
    }

    async fn write(&self, query: &impl PostQuery) -> Result<Value, YoutubeError> {
        self.post(query.path(), &[], Value::Object(query.header()))
            .await
    }

    /// Saves or removes an album by rating its audio playlist, then reads the album
    /// again. The answer reports the state the service shows afterwards.
    async fn album_library_write(&self, id: &str, desired: bool) -> Result<Value, YoutubeError> {
        let album = self
            .catalogue_query(&GetAlbumQuery::new(AlbumID::from_raw(id)))
            .await?;
        let current = album.library_status == LibraryStatus::InLibrary;
        if current == desired {
            return Ok(json!({ "saved": desired, "confirmed": true }));
        }
        let playlist = album
            .audio_playlist_id
            .as_ref()
            .map(|id| id.get_raw().to_owned())
            .filter(|id| valid_id(id))
            .ok_or(YoutubeError::Unavailable)?;
        let rating = if desired { LikeStatus::Liked } else { LikeStatus::Indifferent };
        let query = RatePlaylistQuery::new(PlaylistID::from_raw(playlist.as_str()), rating);
        if !acknowledged(&self.write(&query).await?) {
            return Err(YoutubeError::Response);
        }
        let confirmed = match self
            .catalogue_query(&GetAlbumQuery::new(AlbumID::from_raw(id)))
            .await
        {
            Ok(album) => Some((album.library_status == LibraryStatus::InLibrary) == desired),
            Err(_) => None,
        };
        Ok(json!({ "saved": desired, "confirmed": confirmed }))
    }

    async fn artist_subscription_write(
        &self,
        id: &str,
        desired: bool,
    ) -> Result<Value, YoutubeError> {
        let artist = self
            .catalogue_query(&GetArtistQuery::new(ArtistChannelID::from_raw(id)))
            .await?;
        if artist.subscribed == desired {
            return Ok(json!({ "subscribed": desired, "confirmed": true }));
        }
        let channel = artist.channel_id.get_raw().to_owned();
        if !valid_id(&channel) || !channel.starts_with("UC") {
            return Err(YoutubeError::Unavailable);
        }
        let response = if desired {
            self.write(&SubscribeArtistQuery::new(ArtistChannelID::from_raw(channel.as_str())))
                .await?
        } else {
            self.write(&UnsubscribeArtistsQuery::new([ArtistChannelID::from_raw(
                channel.as_str(),
            )]))
            .await?
        };
        if !acknowledged(&response) {
            return Err(YoutubeError::Response);
        }
        let confirmed = match self
            .catalogue_query(&GetArtistQuery::new(ArtistChannelID::from_raw(id)))
            .await
        {
            Ok(artist) => Some(artist.subscribed == desired),
            Err(_) => None,
        };
        Ok(json!({ "subscribed": desired, "confirmed": confirmed }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn account_header_omits_email_and_rejects_untrusted_pictures() {
        let raw = json!({"actions": [{"openPopupAction": {"popup": {"multiPageMenuRenderer": {
            "header": {"activeAccountHeaderRenderer": {
                "accountName": {"runs": [{"text": " Example Listener "}]},
                "channelHandle": {"runs": [{"text": "@example"}]},
                "email": {"runs": [{"text": "listener@example.com"}]},
                "accountPhoto": {"thumbnails": [
                    {"url": "https://yt3.ggpht.com/a=s48", "width": 48},
                    {"url": "https://yt3.ggpht.com/a=s88", "width": 88},
                    {"url": "https://evil.example.com/a.png", "width": 512}
                ]}
            }}
        }}}}]});
        let account = account_header(&raw).unwrap();
        assert_eq!(account["name"], "Example Listener");
        assert_eq!(account["handle"], "@example");
        assert_eq!(account["photoURL"], "https://yt3.ggpht.com/a=s88");
        assert!(!account.to_string().contains("listener@example.com"));
        assert!(account_header(&json!({"actions": []})).is_none());
    }

    #[test]
    fn classifies_collection_operations() {
        for read in ["libraryAlbums", "libraryArtists", "artistReleases", "account"] {
            assert!(operation(read) && !write_operation(read));
        }
        for write in [
            "albumSave",
            "albumUnsave",
            "playlistSave",
            "playlistUnsave",
            "artistSubscribe",
            "artistUnsubscribe",
            "historyRemove",
        ] {
            assert!(operation(write) && write_operation(write));
        }
        assert!(!operation("playlistCreate"));
    }

    #[test]
    fn write_acknowledgement_needs_a_response_context() {
        assert!(acknowledged(&json!({"responseContext": {}})));
        assert!(!acknowledged(&json!({})));
        assert!(!acknowledged(&json!({"responseContext": "x"})));
    }

    #[test]
    fn opaque_fields_must_be_bounded_printable_ascii() {
        assert!(text_field(&json!({"params": "ggMIegYIARoCAQI%3D"}), "params", 64).is_ok());
        assert!(text_field(&json!({"params": "a b"}), "params", 64).is_err());
        assert!(text_field(&json!({"params": ""}), "params", 64).is_err());
        assert!(text_field(&json!({"params": "x".repeat(65)}), "params", 64).is_err());
    }

    #[test]
    fn library_albums_fallback_parses_item_section_and_missing_year() {
        let wrapped = json!({
            "contents": {"singleColumnBrowseResultsRenderer": {"tabs": [{"tabRenderer": {"content": {"sectionListRenderer": {
                "contents": [
                    {"itemSectionRenderer": {"contents": [{"gridRenderer": {"items": [
                        {"musicTwoRowItemRenderer": {
                            "navigationEndpoint": {"browseEndpoint": {"browseId": "MPREb_abc123"}},
                            "title": {"runs": [{"text": "Single Release"}]},
                            "subtitle": {"runs": [{"text": "Single"}, {"text": " • "}, {"text": "Artist"}]}
                        }},
                        {"musicTwoRowItemRenderer": {
                            "navigationEndpoint": {"browseEndpoint": {"browseId": "MPREb_def456"}},
                            "title": {"runs": [{"text": "Album"}]},
                            "subtitle": {"runs": [{"text": "Album"}, {"text": " • "}, {"text": "A"}, {"text": " • "}, {"text": "2024"}]}
                        }}
                    ]}}]}}
                ]
            }}}}]}}
        });
        let page = parse_library_albums_fallback(&wrapped, false).unwrap();
        assert_eq!(page["items"].as_array().unwrap().len(), 2);
        assert_eq!(page["items"][0]["artists"], "Artist");
        assert_eq!(page["items"][0]["releaseDate"], "");
        assert_eq!(page["items"][1]["releaseDate"], "2024");
    }
}
