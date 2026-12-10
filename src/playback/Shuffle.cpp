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

#include "playback/Shuffle.h"

#include <algorithm>
#include <numeric>

namespace swiftify::shuffle {

Mode modeFromName(const QString &name)
{
    if (name == QLatin1StringView("favourites")) return Mode::Favourites;
    if (name == QLatin1StringView("spread")) return Mode::Spread;
    return Mode::Random;
}

QString spreadKey(const Song &song)
{
    QString first = song.artists;
    for (const QString separator : {QStringLiteral(", "), QStringLiteral(" & "), QStringLiteral(" feat. "),
                                    QStringLiteral(" ft. "), QStringLiteral("、")}) {
        const qsizetype at = first.indexOf(separator, 0, Qt::CaseInsensitive);
        if (at > 0) first.truncate(at);
    }
    first = first.simplified().toCaseFolded();
    // songs nobody is credited with spread by album instead
    return first.isEmpty() ? QStringLiteral("album:") + song.albumName.toCaseFolded() : first;
}

namespace {

/// each artist's songs placed at even steps along the queue from a random
/// start, nudged a little, and the queue read off in that order: an artist
/// with a third of the songs comes about every third song. The idea is
/// Martin Fiedler's "balanced shuffle" (2009); this code is Swiftify's own.
QList<int> spreadOrder(const QList<Song> &songs, QRandomGenerator &random)
{
    QHash<QString, QList<int>> groups;
    QStringList keys;
    for (int index = 0; index < songs.size(); ++index) {
        const QString key = spreadKey(songs.at(index));
        if (!groups.contains(key)) keys.append(key);
        groups[key].append(index);
    }
    QList<std::pair<double, int>> placed;
    placed.reserve(songs.size());
    for (const QString &key : keys) {
        QList<int> group = groups.value(key);
        // an artist's own songs come in a random order of their own
        std::shuffle(group.begin(), group.end(), random);
        const double step = 1.0 / double(group.size());
        const double start = random.generateDouble() * step;
        for (int at = 0; at < group.size(); ++at) {
            // up to a tenth of a step either way keeps two artists of the
            // same size from settling into a strict alternation
            const double nudge = (random.generateDouble() - 0.5) * 0.2 * step;
            placed.append({start + at * step + nudge, group.at(at)});
        }
    }
    std::sort(placed.begin(), placed.end());
    QList<int> order;
    order.reserve(placed.size());
    for (const auto &[position, index] : placed) order.append(index);
    return order;
}

} // namespace

QList<Song> shuffled(QList<Song> songs, Mode mode, const PlayCounts &plays, qint64 nowMs, QRandomGenerator &random)
{
    if (songs.size() <= 1) return songs;
    QList<int> order;
    switch (mode) {
    case Mode::Random:
        order.resize(songs.size());
        std::iota(order.begin(), order.end(), 0);
        std::shuffle(order.begin(), order.end(), random);
        break;
    case Mode::Favourites: {
        QList<double> weights;
        weights.reserve(songs.size());
        for (const Song &song : songs) weights.append(favouriteWeight(plays.value(song.uri), nowMs));
        order = weightedOrder(weights, random);
        break;
    }
    case Mode::Spread:
        order = spreadOrder(songs, random);
        break;
    }
    order = avoidingIdentity(order);
    QList<Song> result;
    result.reserve(songs.size());
    for (int index : order) result.append(std::move(songs[index]));
    return result;
}

} // namespace swiftify::shuffle
