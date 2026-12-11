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

#include "library/SongListModel.h"
#include "playback/Lyrics.h"
#include "spotify/SpotifyTypes.h"

#include <QHash>
#include <QObject>
#include <QSet>
#include <QTimer>
#include <QVariantList>
#include <QtQml/qqmlregistration.h>

#include <memory>
#include <optional>

class QJSEngine;
class QQmlEngine;

namespace swiftify {

class LocalLibrary;
class PlayHistory;
class PlaybackController;

/// finds songs by a line of their lyrics, among those kept on this computer:
/// what was found for the songs that were played, what is beside or inside
/// the music files of the library, and what was attached to songs.
class LyricsSearch : public QObject {
    Q_OBJECT
    QML_ELEMENT
    QML_SINGLETON

    Q_PROPERTY(QString query READ query WRITE setQuery NOTIFY queryChanged FINAL)
    Q_PROPERTY(int count READ count NOTIFY changed FINAL)
    /// the query reads like part of a line, rather than like a name
    Q_PROPERTY(bool phrase READ isPhrase NOTIFY queryChanged FINAL)
    Q_PROPERTY(swiftify::SongListModel *songs READ songs CONSTANT FINAL)
    /// of each of the songs, {before, hit, after}: the line that matches, in
    /// parts that can go into styled text as they are
    Q_PROPERTY(QVariantList lines READ lines NOTIFY changed FINAL)

public:
    /// a song's lyrics, ready to be searched
    struct Document {
        struct Line {
            /// where it begins in `text`
            qsizetype at = 0;
            quint32 startMs = 0;
            QString words;
        };
        Song song;
        QString text;
        QList<Line> lines;
        bool timed = false;
    };
    struct Match {
        int line = 0;
        /// the line as it is, up to what matches, that, and the rest
        QString before;
        QString hit;
        QString after;
    };

    /// `lyricsDirectory` is where the lyrics that were found are kept
    LyricsSearch(PlaybackController *player, LocalLibrary *files, PlayHistory *history,
                 const QString &lyricsDirectory, QObject *parent = nullptr);
    ~LyricsSearch() override;
    static LyricsSearch *create(QQmlEngine *, QJSEngine *);

    QString query() const { return m_query; }
    void setQuery(const QString &query);
    int count() const { return m_songs->count(); }
    bool isPhrase() const;
    SongListModel *songs() const { return m_songs; }
    QVariantList lines() const { return m_lines; }

    /// plays one of the songs from the line that matches
    Q_INVOKABLE void playLine(int row);

    /// text as it is compared: folded, without punctuation, and with spaces
    /// only between words of scripts that are written with them. `origins`
    /// gets where in `text` each character came from.
    static QString plain(const QString &text, QList<qsizetype> *origins = nullptr);
    static Document document(const Song &song, const Lyrics &lyrics);
    /// where `query`, which is plain, is sung
    static std::optional<Match> match(const Document &document, const QString &query);
    /// whether there is enough of a query to look for
    static bool isEnough(const QString &plainQuery);

signals:
    void queryChanged();
    void changed();

private:
    /// a file lyrics were read from, as it was then
    struct Source {
        qint64 modified = 0;
        Document document;
    };
    struct Index {
        QHash<QString, Source> sources;
        /// what is to be searched, those heard last first
        QList<Document> documents;
    };
    struct Inputs;

    static Index build(Inputs inputs);
    void ensureIndex();
    void search();
    void clearResults();

    PlaybackController *m_player;
    LocalLibrary *m_files;
    PlayHistory *m_history;
    QString m_lyricsDirectory;
    QString m_query;
    SongListModel *m_songs;
    QVariantList m_lines;
    /// where each line begins, in ms, or -1
    QList<int> m_starts;
    Index m_index;
    bool m_indexed = false;
    bool m_indexing = false;
    QTimer m_debounce;
    /// lets go of the index once nothing has been looked for in a while
    QTimer m_idle;
};

} // namespace swiftify
