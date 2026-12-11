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

#include "core/Async.h"
#include "playback/Lyrics.h"
#include "spotify/SpotifyTypes.h"

#include <QObject>
#include <QStringList>
#include <QVariantList>
#include <QtQml/qqmlregistration.h>

class QJSEngine;
class QQmlEngine;

namespace swiftify {

class PlaybackController;
class PlaybackCore;
class Settings;

/// other lyrics for the song playing: what each of the sources that are
/// turned on has of it, for someone to choose from.
class LyricsFinder : public QObject {
    Q_OBJECT
    QML_ELEMENT
    QML_SINGLETON

    Q_PROPERTY(bool searching READ isSearching NOTIFY changed FINAL)
    /// a search has come to its end
    Q_PROPERTY(bool searched READ hasSearched NOTIFY changed FINAL)
    /// {provider, sync ("word", "line" or "none"), original, different, preview}
    Q_PROPERTY(QVariantList results READ results NOTIFY changed FINAL)
    /// sources that gave no answer
    Q_PROPERTY(QStringList unreachable READ unreachable NOTIFY changed FINAL)

public:
    LyricsFinder(PlaybackController *player, PlaybackCore *core, Settings *settings, QObject *parent = nullptr);
    ~LyricsFinder() override;
    static LyricsFinder *create(QQmlEngine *, QJSEngine *);

    bool isSearching() const { return m_searching; }
    bool hasSearched() const { return m_searched; }
    QVariantList results() const;
    QStringList unreachable() const { return m_unreachable; }

    /// looks for the song under the name and artist given
    Q_INVOKABLE void find(const QString &title, const QString &artist);
    /// makes one of the results the song's lyrics
    Q_INVOKABLE bool use(int index);
    Q_INVOKABLE void clear();

signals:
    void changed();

private:
    struct Result {
        Lyrics lyrics;
        bool different = false;
    };

    QCoro::Task<> run(QString query, int durationMs, CancelToken token);

    PlaybackController *m_player;
    PlaybackCore *m_core;
    Settings *m_settings;
    Song m_song;
    QList<Result> m_results;
    QStringList m_unreachable;
    TaskSlot m_request;
    bool m_searching = false;
    bool m_searched = false;
};

} // namespace swiftify
