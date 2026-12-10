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
#include <QRandomGenerator>

namespace swiftify::shuffle {

/// how a queue is put in random order
enum class Mode {
    /// every order as likely as any other
    Random,
    /// the songs played most, and lately, tend to come sooner
    Favourites,
    /// an artist's songs spread out across the queue rather than bunched
    Spread,
};

Mode modeFromName(const QString &name);

/// how often and how lately a song was heard, from the listening history
struct Plays {
    int count = 0;
    qint64 lastPlayedMs = 0;
};
using PlayCounts = QHash<QString, Plays>;

/// the songs in a random order of the kind asked for. `plays` is read by
/// Favourites, by song uri; `now` is the time it is measured from
QList<Song> shuffled(QList<Song> songs, Mode mode, const PlayCounts &plays, qint64 nowMs, QRandomGenerator &random);

/// the artist a song is spread by: the first one credited, in any case
QString spreadKey(const Song &song);

// --- ported from MusicBeatSP (GPL-3.0-only): WeightedShuffle.cpp -------------------------

/// how strongly a song is drawn toward the front: 1, more for plays, more
/// for having been played lately (MusicBeatSP `weightedScore`)
double favouriteWeight(const Plays &plays, qint64 nowMs);
/// a weighted order without replacement, Efraimidis–Spirakis (MusicBeatSP
/// `weightedShuffle`): each index is drawn by -ln(u) / weight
QList<int> weightedOrder(const QList<double> &weights, QRandomGenerator &random);
/// a shuffle that came out unchanged is turned once, so a tap on shuffle
/// never seems to have done nothing (MusicBeatSP `avoidIdentityShuffle`)
QList<int> avoidingIdentity(const QList<int> &order);

} // namespace swiftify::shuffle
