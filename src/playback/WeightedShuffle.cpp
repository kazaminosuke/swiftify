// SPDX-License-Identifier: GPL-3.0-only
//
// Ported from MusicBeatSP, app/src/main/java/com/music/bitchord/playback/QueueShuffle.kt
// (`weightedShuffle`, `weightedScore`, `avoidIdentityShuffle`), revision
// 913376cadf35a66475d32f8af725bb85998a76f7, https://github.com/Kdroidwin/MusicBeatSP
// Copyright (C) MusicBeatSP contributors (Kdroidwin). Licensed under the GNU
// General Public License, version 3 only.
//
// Changed for Swiftify on 2026-12-10: rewritten in C++ over Swiftify's play
// counts, with QRandomGenerator, and the weights given as a list.

#include "playback/Shuffle.h"

#include <algorithm>
#include <cmath>
#include <numeric>

namespace swiftify::shuffle {

double favouriteWeight(const Plays &plays, qint64 nowMs)
{
    const double frequency = std::min(1.4, std::log(std::max(0, plays.count) + 1.0) * 0.35);
    const double ageMs = double(std::max<qint64>(0, nowMs - plays.lastPlayedMs));
    const double recency = plays.lastPlayedMs > 0 ? 0.75 * std::exp(-ageMs / (30.0 * 24 * 60 * 60 * 1000)) : 0.0;
    return 1.0 + frequency + recency;
}

QList<int> weightedOrder(const QList<double> &weights, QRandomGenerator &random)
{
    QList<std::pair<double, int>> keys;
    keys.reserve(weights.size());
    for (int index = 0; index < weights.size(); ++index) {
        const double unit = std::max(random.generateDouble(), 1e-12);
        keys.append({-std::log(unit) / std::max(weights.at(index), 0.01), index});
    }
    std::sort(keys.begin(), keys.end());
    QList<int> order;
    order.reserve(keys.size());
    for (const auto &[key, index] : keys) order.append(index);
    return order;
}

QList<int> avoidingIdentity(const QList<int> &order)
{
    if (order.size() <= 1) return order;
    QList<int> unchanged(order.size());
    std::iota(unchanged.begin(), unchanged.end(), 0);
    if (order != unchanged) return order;
    QList<int> turned = order.mid(1);
    turned.append(order.first());
    return turned;
}

} // namespace swiftify::shuffle
