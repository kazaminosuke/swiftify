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

#include <QHash>
#include <QList>
#include <QString>

#include <initializer_list>

namespace swiftify {

namespace textmatch {

/// text in the form it is compared in: compatibility forms joined (full-
/// and half-width), case folded, katakana read as hiragana, accents taken
/// off letters (the kana voicing marks stay), quotes, dashes and the wave
/// dash written one way, and runs of spaces made one
QString folded(const QString &text);

/// the folded forms of what it has been asked about, so a list filtered
/// once per key press folds each title, artist and album once
class FoldCache {
public:
    QString get(const QString &text);
    void clear() { m_folded.clear(); }

private:
    QHash<QString, QString> m_folded;
};

} // namespace textmatch

/// what is typed into a list's Find field, read as words that must all be
/// found, in any order:
///
///   word           in the title, artists or album
///   "two words"    the words together
///   -word          not in any of them
///   title:word     in the title (t:), artist: (a:), album: (al:)
///   time>3:00      longer than three minutes; <, >=, <=, or time:3:00
///
/// A key it doesn't know, as in "Re:Zero", is part of the word.
class SongQuery {
public:
    explicit SongQuery(const QString &text = {});

    bool isEmpty() const { return m_terms.isEmpty(); }
    bool matches(const Song &song, textmatch::FoldCache &cache) const;
    /// for albums, artists and playlists: every word in one of `fields`.
    /// Field keys and times don't apply and match nothing
    bool matchesAny(std::initializer_list<QString> fields, textmatch::FoldCache &cache) const;

private:
    struct Term {
        enum Field { Any, Title, Artist, Album, Time };
        Field field = Any;
        QString text;
        bool negated = false;
        /// for Time: -1 shorter, 1 longer, 0 the same second; `inclusive` adds the same
        int compare = 0;
        bool inclusive = false;
        qint64 ms = 0;
    };
    static bool termMatches(const Term &term, const Song &song, textmatch::FoldCache &cache);

    QList<Term> m_terms;
};

} // namespace swiftify
