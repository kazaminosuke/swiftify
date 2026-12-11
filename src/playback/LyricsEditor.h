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

#include "playback/Lyrics.h"
#include "spotify/SpotifyTypes.h"

#include <QAbstractListModel>
#include <QtQml/qqmlregistration.h>

class QJSEngine;
class QQmlEngine;

namespace swiftify {

class LyricsTools;
class PlaybackController;

/// the lyrics of a song as they are being edited: their words, and when each
/// line is sung, set by hand or marked as the song plays. Nothing is kept
/// until they are saved.
class LyricsEditor : public QAbstractListModel {
    Q_OBJECT
    QML_ELEMENT
    QML_SINGLETON

    Q_PROPERTY(int count READ count NOTIFY edited FINAL)
    /// how many lines have no time yet
    Q_PROPERTY(int untimed READ untimed NOTIFY edited FINAL)
    Q_PROPERTY(bool changed READ isChanged NOTIFY edited FINAL)
    /// the song whose lyrics these are is the one playing
    Q_PROPERTY(bool playing READ isPlaying NOTIFY playingChanged FINAL)

public:
    enum Role {
        WordsRole = Qt::UserRole + 1,
        /// -1 for none yet
        TimeRole,
        /// before the line above it: saved, it would be sung before that
        EarlyRole,
        HasWordTimingsRole,
    };

    LyricsEditor(PlaybackController *player, LyricsTools *tools, QObject *parent = nullptr);
    ~LyricsEditor() override;
    static LyricsEditor *create(QQmlEngine *, QJSEngine *);

    int rowCount(const QModelIndex &parent = {}) const override;
    QVariant data(const QModelIndex &index, int role) const override;
    QHash<int, QByteArray> roleNames() const override;

    int count() const { return int(m_rows.size()); }
    int untimed() const;
    bool isChanged() const { return m_changed; }
    bool isPlaying() const;

    /// starts on the lyrics of the song playing, or on none; gives the row
    /// of their line `line`, or -1
    Q_INVOKABLE int begin(int line = -1);
    /// keeps them for the song; false if they couldn't be
    Q_INVOKABLE bool save();

    Q_INVOKABLE void setWords(int row, const QString &words);
    Q_INVOKABLE void setTime(int row, int ms);
    Q_INVOKABLE void nudge(int row, int byMs);
    /// the line is sung now
    Q_INVOKABLE void mark(int row);
    Q_INVOKABLE void clearTimes();
    /// an empty line after `row`
    Q_INVOKABLE void insertAfter(int row);
    Q_INVOKABLE void remove(int row);
    /// plays the song from where the line is sung
    Q_INVOKABLE void playFrom(int row);
    /// the line that is sung at `ms`, or -1
    Q_INVOKABLE int rowAt(qreal ms) const;

    /// the words alone, a line to each line
    Q_INVOKABLE QString text() const;
    /// other words for them: lines that stay as they were keep their times.
    /// An LRC file's text brings its own.
    Q_INVOKABLE void setText(const QString &text);

    /// what saving comes to
    Lyrics result() const;

    /// `line`, words, backing and all, begun at `ms`
    static LyricLine begunAt(LyricLine line, quint32 ms);

signals:
    void edited();
    void playingChanged();

private:
    struct Row {
        LyricLine line;
        bool timed = false;
    };

    static Row timedAt(const Row &row, quint32 ms);
    void change(int row, const Row &changed);
    void reset(QList<Row> rows, bool changed);
    bool isEarly(int row) const;

    PlaybackController *m_player;
    LyricsTools *m_tools;
    Song m_song;
    /// where they came from
    QString m_provider;
    QString m_language;
    QList<Row> m_rows;
    bool m_changed = false;
};

} // namespace swiftify
