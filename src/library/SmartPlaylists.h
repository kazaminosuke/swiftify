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

#include "library/CollectionModels.h"
#include "spotify/SpotifyTypes.h"

#include <QDateTime>
#include <QJsonObject>
#include <QList>
#include <QObject>
#include <QString>
#include <QStringList>
#include <QVariantMap>
#include <QtQml/qqmlregistration.h>

#include <functional>

class QJSEngine;
class QQmlEngine;

namespace swiftify {

class LocalLibrary;
class PlayHistory;

/// playlists that fill themselves: each is a set of rules, and holds the
/// songs that meet them, of those that were heard on this computer and of
/// its music files. What they hold is worked out when they are opened.
class SmartPlaylists : public QObject {
    Q_OBJECT
    QML_ELEMENT
    QML_SINGLETON

    Q_PROPERTY(swiftify::PlaylistListModel *playlists READ playlists CONSTANT FINAL)

public:
    /// `path` is where they are kept, and `tempoDirectory` where what is
    /// known of songs' tempi is (SongAnalysis); without a path, nowhere
    /// and `canPlay` whether a song that is no file can be played, which
    /// without it all can
    SmartPlaylists(PlayHistory *history, LocalLibrary *files, const QString &path, const QString &tempoDirectory = {},
                   std::function<bool(const Song &)> canPlay = {}, QObject *parent = nullptr);
    ~SmartPlaylists() override;
    static SmartPlaylists *create(QQmlEngine *, QJSEngine *);

    static bool isSmartId(const QString &id) { return id.startsWith(QLatin1StringView("smart:")); }

    PlaylistListModel *playlists() const { return m_playlists; }
    /// invalid if there is none by that id
    Playlist playlist(const QString &id) const;
    /// the songs it holds now, each its own occurrence
    QList<Song> songsOf(const QString &id) const;

    /// what a playlist is made by: {name, match: "all" or "any", rules: a
    /// list of {field, op, value}, sort, limit: 0 for none}
    Q_INVOKABLE QVariantMap definition(const QString &id) const;
    /// makes it, when `id` is empty, or changes it; its id, or nothing if it
    /// couldn't be kept
    Q_INVOKABLE QString save(const QString &id, const QVariantMap &definition);
    Q_INVOKABLE bool remove(const QString &id);
    /// {count, names}: how many songs a definition comes to, and the first few
    Q_INVOKABLE QVariantMap preview(const QVariantMap &definition) const;
    /// counts what each holds again
    Q_INVOKABLE void refresh();

    /// as it is understood: what isn't is left out
    static QJsonObject sanitised(const QVariantMap &definition);

    /// a song, and what is known of how it is heard
    struct Candidate {
        Song song;
        int plays = 0;
        /// in the last thirty days
        int recentPlays = 0;
        /// when it was first heard and last, if it was
        QDateTime first;
        QDateTime last;
        QString genre;
        int year = 0;
        /// beats a minute, 0 while unknown
        double tempo = 0;
    };
    /// the songs of `candidates` that meet a definition, in its order
    static QList<Song> pick(const QJsonObject &definition, const QList<Candidate> &candidates, const QDateTime &now);

signals:
    /// one was made, changed or deleted
    void changed();

private:
    struct Stored {
        QString id;
        QJsonObject definition;
    };

    void load();
    bool keep() const;
    const Stored *find(const QString &id) const;
    /// every song there is to pick from
    QList<Candidate> candidates(bool withTempi) const;
    void publish();
    static bool asksForTempo(const QJsonObject &definition);

    PlayHistory *m_history;
    LocalLibrary *m_files;
    QString m_path;
    QString m_tempoDirectory;
    std::function<bool(const Song &)> m_canPlay;
    /// false when what is kept could not be read: then it isn't written over
    bool m_readable = true;
    QList<Stored> m_stored;
    PlaylistListModel *m_playlists;
};

} // namespace swiftify
