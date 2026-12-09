/*
 * Swiftify, a spotify player for desktop
 * Copyright (C) 2026  shred0s
 *
 * This program is free software: you can redistribute it and/or modify
 * it under the terms of the GNU General Public License as published by
 * the Free Software Foundation, either version 3 of the License, or
 * (at your option) any later version.
 *
 * This program is distributed in the hope that it will be useful,
 * but WITHOUT ANY WARRANTY; without even the implied warranty of
 * MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.  See the
 * GNU General Public License for more details.
 *
 * You should have received a copy of the GNU General Public License
 * along with this program.  If not, see <https://www.gnu.org/licenses/>.
 */

#pragma once

#include "spotify/SpotifyTypes.h"

#include <QImage>
#include <QObject>
#include <QString>
#include <QVariantMap>

namespace swiftify {

class ArtworkCache;
class PlaybackController;
class Settings;

/// a freedesktop notification for each song as it starts playing, while the
/// window is in the background, as Strawberry, Quod Libet, DeaDBeeF and
/// fooyin show one. it replaces its own last one rather than stacking, is
/// transient (left out of the server's history) and carries the cover.
class SongNotifier : public QObject {
    Q_OBJECT

public:
    SongNotifier(PlaybackController *player, Settings *settings, ArtworkCache *artwork, QObject *parent = nullptr);

    /// the notification's text: the song's name, then who sings it and on
    /// what album, escaped when the server reads the body as markup
    static QString summaryFor(const Song &song);
    static QString bodyFor(const Song &song, bool markup);
    /// the hints sent: transient, low urgency, the desktop entry and, with a
    /// cover, the image-data struct the specification describes
    static QVariantMap hintsFor(const QImage &cover);

private:
    void considerSong();
    void send(const Song &song, quint64 instance, const QImage &cover);

    PlaybackController *m_player;
    Settings *m_settings;
    ArtworkCache *m_artwork;
    /// the occurrence last announced, or passed over while the window was in front
    quint64 m_announced = 0;
    quint32 m_notificationId = 0;
    /// the server reads the body as markup; assumed until it says otherwise,
    /// so a title is never taken for markup
    bool m_bodyMarkup = true;
};

} // namespace swiftify
