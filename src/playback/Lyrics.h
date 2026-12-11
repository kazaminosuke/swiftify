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

#include <QAbstractListModel>
#include <QString>
#include <QStringList>
#include <QVariantList>
#include <QtQml/qqmlregistration.h>

#include <optional>
#include <utility>

namespace swiftify {

struct LyricWord {
    quint32 startTimeMs = 0;
    quint32 endTimeMs = 0;
    qsizetype offset = 0;
    qsizetype length = 0;
};

struct LyricLine {
    quint32 startTimeMs = 0;
    quint32 endTimeMs = 0;
    QString words;
    QList<LyricWord> timings;
    bool hasKnownEnd = false;
    /// a backing vocal sung over the line (TTML `ttm:role="x-bg"`), with
    /// word timing of its own on the track clock
    QString background;
    QList<LyricWord> backgroundTimings;
    /// led by a duet's other singer (TTML `ttm:agent`), shown from the far side
    bool alternate = false;
    /// nothing is sung: an intro, a break or an outro
    bool rest = false;
};

/// spotify's color-lyrics, as the core returns them (SpotifyLyrics.swift)
struct Lyrics {
    QString language;
    QString provider;
    bool synchronized = false;
    QList<LyricLine> lines;
    bool originalVersion = false;

    static std::optional<Lyrics> fromJson(const QByteArray &json);
    static std::optional<Lyrics> fromYoutubeMusic(const QByteArray &json);
    static std::optional<Lyrics> fromLrclib(const QByteArray &json, int durationMs);
    /// an .lrc file's lines: "[01:02.50]words", timed when they carry times
    static std::optional<Lyrics> fromLrc(const QString &text);
    static std::optional<Lyrics> fromTtml(const QString &text);
    static QString editedPath(const QString &musicPath);
    QByteArray toTtml() const;
    bool editLine(int index, quint32 start, const QString &text);
    /// takes away what isn't sung from before the first line and after the
    /// last: the song's name, and who wrote, played and published it
    void dropCredits(const QString &title, const QString &artists);
    /// puts a rest wherever nothing is sung for a while, and takes away those
    /// the lyrics came with, so that breaks are alike whoever timed them.
    /// `durationMs` is the song's, or 0.
    void markRests(quint32 durationMs);
    /// A timed sidecar with the same base name as the recording.
    static std::optional<Lyrics> besideFile(const QString &musicPath);
    /// those kept in the recording itself, among its tags. It takes as long as
    /// reading its tags does, and can be called from any thread.
    static std::optional<Lyrics> insideFile(const QString &musicPath);
    /// the line playing at `positionMs`, by binary search. -1 before the first
    /// line, and always for unsynchronised lyrics.
    int lineIndex(qint64 positionMs) const;
    /// the first and last of the lines being sung when `index` is the line at
    /// `positionMs`: those begun along with it, and any it was begun over
    std::pair<int, int> sungLines(int index, qint64 positionMs) const;
    int wordIndex(int line, qint64 positionMs) const;
};

class LyricsModel : public QAbstractListModel {
    Q_OBJECT
    QML_ELEMENT
    QML_UNCREATABLE("Lyrics come from the player.")

    Q_PROPERTY(int count READ count NOTIFY countChanged FINAL)

public:
    enum Role {
        WordsRole = Qt::UserRole + 1,
        StartTimeMsRole,
        EndTimeMsRole,
        HasWordTimingsRole,
        BackgroundRole,
        HasBackgroundTimingsRole,
        AlternateRole,
        TranslationRole,
        RomajiRole,
        RubyRole,
        RestRole,
    };

    /// how a line is read: spelled out in romaji, and the kana over its
    /// kanji as at, length (in UTF-16 units) and kana by turns
    struct Reading {
        QString romaji;
        QVariantList ruby;
    };

    explicit LyricsModel(QObject *parent = nullptr);

    int rowCount(const QModelIndex &parent = {}) const override;
    QVariant data(const QModelIndex &index, int role) const override;
    QHash<int, QByteArray> roleNames() const override;

    int count() const { return int(m_lines.size()); }
    /// the lines, with no translation or readings until they are given
    void setLines(const QList<LyricLine> &lines);
    /// one for each line, or none at all
    void setTranslations(const QStringList &translations);
    void setTranslation(int row, const QString &translation);
    void setReadings(const QList<Reading> &readings);
    const LyricLine *lineAt(int row) const { return row >= 0 && row < m_lines.size() ? &m_lines.at(row) : nullptr; }

signals:
    void countChanged();

private:
    void refresh(const QList<int> &roles);

    QList<LyricLine> m_lines;
    QStringList m_translations;
    QList<Reading> m_readings;
};

} // namespace swiftify
