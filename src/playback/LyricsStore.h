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

#include <QByteArray>
#include <QString>

#include <chrono>
#include <optional>

namespace swiftify {

/// Lyrics that were found, kept on the disk so that a song heard again
/// doesn't ask for them again: whole replies, as they came. Without a
/// directory nothing is kept.
class LyricsStore {
public:
    struct Entry {
        QByteArray reply;
        bool fromExternal = false;
        /// the song's, when they were looked for
        int durationMs = 0;
        /// since they were found
        std::chrono::seconds age {0};
    };

    void setDirectory(const QString &directory) { m_directory = directory; }
    std::optional<Entry> load(const QString &key, const QString &uri) const;
    void store(const QString &key, const Song &song, const Entry &entry);
    /// one that was kept, and the song it is of: of one kept by an older
    /// version of the app, only the uri
    struct Kept : Entry {
        Song song;
    };
    static std::optional<Kept> read(const QString &path);
    /// what `read` reads, the newest first
    static QStringList files(const QString &directory);
    /// everything found for a song
    void forget(const QString &uri);
    void clear();

private:
    QString path(const QString &key, const QString &uri) const;
    void prune();

    QString m_directory;
    bool m_pruned = false;
};

} // namespace swiftify
