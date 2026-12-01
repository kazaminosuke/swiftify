// SPDX-License-Identifier: GPL-3.0-or-later
#pragma once

// The YouTube Music catalogue's card JSON (spotify-core youtube/catalogue.rs)
// read into the shared media types.

#include "spotify/SpotifyTypes.h"

#include <QJsonArray>
#include <QJsonObject>

namespace swiftify {

inline Album youtubeAlbum(const QJsonObject &value)
{
    Album album;
    album.id = value.value(QStringLiteral("id")).toString();
    album.name = value.value(QStringLiteral("name")).toString();
    album.artists = value.value(QStringLiteral("artists")).toString();
    album.artworkUrl = QUrl(value.value(QStringLiteral("artworkURL")).toString());
    album.releaseDate = value.value(QStringLiteral("releaseDate")).toString();
    album.uri = value.value(QStringLiteral("uri")).toString();
    return album;
}

inline Playlist youtubePlaylist(const QJsonObject &value)
{
    Playlist playlist;
    playlist.id = value.value(QStringLiteral("id")).toString();
    if (playlist.id.startsWith(QLatin1StringView("VL"))) playlist.id.remove(0, 2);
    playlist.name = value.value(QStringLiteral("name")).toString();
    playlist.description = value.value(QStringLiteral("description")).toString();
    playlist.artworkUrl = QUrl(value.value(QStringLiteral("artworkURL")).toString());
    playlist.ownerName = value.value(QStringLiteral("ownerName")).toString();
    playlist.songCount = value.value(QStringLiteral("songCount")).toInt(-1);
    playlist.youtubeOwned = value.value(QStringLiteral("owned")).toBool();
    if (playlist.ownerName.isEmpty()) playlist.ownerName = QStringLiteral("YouTube Music");
    if (!playlist.id.isEmpty()) playlist.uri = QStringLiteral("youtube:playlist:") + playlist.id;
    return playlist;
}

template<typename Item, typename Read>
inline QList<Item> youtubeCards(const QJsonArray &rows, Read read)
{
    QList<Item> items;
    for (const QJsonValue &row : rows) {
        Item item = read(row.toObject());
        if (item.isValid()) items.append(std::move(item));
    }
    return items;
}

} // namespace swiftify
