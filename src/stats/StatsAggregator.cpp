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

#include "stats/StatsAggregator.h"

#include <QSet>

#include <algorithm>
#include <functional>

namespace swiftify {

QDateTime periodStart(StatsPeriod period, const QDateTime &now)
{
    const QDateTime local = now.toLocalTime();
    switch (period) {
    case StatsPeriod::Today: return QDateTime(local.date(), QTime(0, 0));
    case StatsPeriod::Weeks: return local.addDays(-28);
    case StatsPeriod::Months: return local.addMonths(-6);
    case StatsPeriod::Lifetime: return {};
    }
    return {};
}

int streakEndingAt(const QMap<QDate, int> &daily, const QDate &today)
{
    const auto played = [&](const QDate &day) { return daily.value(day) > 0; };
    // a day not over yet does not break a streak it has not added to
    QDate day = played(today) ? today : today.addDays(-1);
    int streak = 0;
    while (played(day)) {
        ++streak;
        day = day.addDays(-1);
    }
    return streak;
}

namespace {

QList<StatEntry> ranked(QHash<QString, StatEntry> tallies)
{
    QList<StatEntry> list = tallies.values();
    // most played first; time heard breaks a tie, then the name, so the
    // order is the same every time
    std::sort(list.begin(), list.end(), [](const StatEntry &a, const StatEntry &b) {
        if (a.plays != b.plays) return a.plays > b.plays;
        if (a.listenedMs != b.listenedMs) return a.listenedMs > b.listenedMs;
        return a.name.localeAwareCompare(b.name) < 0;
    });
    if (list.size() > StatsAggregator::kTopLimit) {
        list.resize(StatsAggregator::kTopLimit);
    }
    return list;
}

void count(QHash<QString, StatEntry> &tallies, const QString &key, const PlayRecord &record,
           const std::function<void(StatEntry &)> &describe,
           const std::function<void(StatEntry &)> &enrich = {})
{
    if (key.isEmpty()) {
        return;
    }
    auto found = tallies.find(key);
    if (found == tallies.end()) {
        StatEntry entry;
        entry.key = key;
        describe(entry);
        found = tallies.insert(key, entry);
    } else if (enrich) {
        enrich(*found);
    }
    found->plays += 1;
    found->listenedMs += record.listenedMs;
}

bool isMetadataNoise(const QString &segment)
{
    const QString lower = segment.trimmed().toLower();
    if (lower.isEmpty()) return true;
    if (lower == QLatin1StringView("song") || lower == QLatin1StringView("video")
        || lower == QStringLiteral("曲") || lower == QStringLiteral("動画")) {
        return true;
    }
    if (lower.contains(QLatin1StringView("play")) || lower.contains(QLatin1StringView("view"))
        || segment.contains(QStringLiteral("回視聴")) || segment.contains(QStringLiteral("回再生"))) {
        return true;
    }
    // Duration fragments such as "3:45" or "1:02:30"
    bool hasColon = false;
    bool allTimeChars = true;
    for (const QChar ch : lower) {
        if (ch == u':') {
            hasColon = true;
        } else if (!ch.isDigit()) {
            allTimeChars = false;
            break;
        }
    }
    return hasColon && allTimeChars;
}

Artist resolveArtist(Artist artist, const QHash<QString, Artist> &knownByName)
{
    artist.name = artist.name.trimmed();
    const QString nameKey = artist.name.toLower();
    if (nameKey.isEmpty()) return artist;
    const auto found = knownByName.constFind(nameKey);
    if (found == knownByName.cend()) return artist;
    if (artist.id.isEmpty() && !found->id.isEmpty()) {
        artist.id = found->id;
        if (artist.uri.isEmpty()) artist.uri = found->uri;
    }
    if (!artist.artworkUrl.isValid() && found->artworkUrl.isValid()) {
        artist.artworkUrl = found->artworkUrl;
    }
    return artist;
}

/// the artists a song names, with an id where the service gave one (or matched
/// by name from other plays / resolved artist metadata), or the names it shows
/// when it gave none (a music file of the person's own)
QList<Artist> artistsOf(const Song &song, const QHash<QString, Artist> &knownByName)
{
    QList<Artist> artists;
    if (!song.artistItems.isEmpty()) {
        artists.reserve(song.artistItems.size());
        for (const Artist &item : song.artistItems) {
            Artist resolved = resolveArtist(item, knownByName);
            if (!resolved.name.isEmpty() || !resolved.id.isEmpty()) {
                artists.append(std::move(resolved));
            }
        }
        if (!artists.isEmpty()) return artists;
    }

    QStringList chunks;
    const QStringList dotParts = song.artists.split(QStringLiteral("•"), Qt::SkipEmptyParts);
    for (const QString &part : dotParts) {
        if (!isMetadataNoise(part)) {
            chunks.append(part.trimmed());
        }
    }
    if (chunks.isEmpty() && !song.artists.trimmed().isEmpty()) {
        chunks.append(song.artists.trimmed());
    }

    QSet<QString> seen;
    for (const QString &chunk : chunks) {
        const QStringList names = chunk.contains(QStringLiteral(", "))
            ? chunk.split(QStringLiteral(", "), Qt::SkipEmptyParts)
            : chunk.split(QStringLiteral("、"), Qt::SkipEmptyParts);
        for (const QString &rawName : names) {
            const QString trimmed = rawName.trimmed();
            if (trimmed.isEmpty()) continue;
            const QString lower = trimmed.toLower();
            if (seen.contains(lower)) continue;
            seen.insert(lower);
            Artist artist;
            artist.name = trimmed;
            artists.append(resolveArtist(std::move(artist), knownByName));
        }
    }
    return artists;
}

} // namespace

StatsSnapshot StatsAggregator::aggregate(const QList<PlayRecord> &records, StatsPeriod period, const QDateTime &now,
                                         const QHash<QString, QStringList> &genres,
                                         const QHash<QString, Artist> &resolvedArtists)
{
    StatsSnapshot snapshot;
    const QDateTime start = periodStart(period, now);

    // Index known artist IDs from both cached resolutions and all plays in the
    // history so older plays missing artistItems still link to the artist page.
    QHash<QString, Artist> knownByName;
    for (auto it = resolvedArtists.cbegin(); it != resolvedArtists.cend(); ++it) {
        if (!it.value().id.isEmpty()) {
            knownByName.insert(it.key().trimmed().toLower(), it.value());
        }
    }
    for (const PlayRecord &record : records) {
        for (const Artist &artist : record.song.artistItems) {
            const QString key = artist.name.trimmed().toLower();
            if (key.isEmpty() || artist.id.isEmpty()) continue;
            auto existing = knownByName.find(key);
            if (existing == knownByName.end()) {
                knownByName.insert(key, artist);
            } else if (!existing->artworkUrl.isValid() && artist.artworkUrl.isValid()) {
                existing->artworkUrl = artist.artworkUrl;
            }
        }
    }

    QHash<QString, StatEntry> tracks;
    QHash<QString, StatEntry> artists;
    QHash<QString, StatEntry> albums;
    QHash<QString, StatEntry> genreTallies;
    QSet<QDate> activeDays;

    for (const PlayRecord &record : records) {
        const QDateTime local = record.startedAt.toLocalTime();
        // every play shows on the calendar and in the streak, whatever the
        // period: they look back over the year
        snapshot.daily[local.date()] += 1;
        if (start.isValid() && local < start) {
            continue;
        }

        const Song &song = record.song;
        snapshot.plays += 1;
        snapshot.listenedMs += record.listenedMs;
        snapshot.hourly[std::clamp(local.time().hour(), 0, 23)] += 1;
        snapshot.weekdays[std::clamp(local.date().dayOfWeek() - 1, 0, 6)] += 1;
        activeDays.insert(local.date());

        count(tracks, song.uri, record, [&](StatEntry &entry) {
            entry.name = song.name;
            entry.subtitle = song.artists;
            entry.artworkUrl = song.artworkUrl;
            entry.song = song;
        });

        const QList<Artist> songArtists = artistsOf(song, knownByName);
        QSet<QString> songGenres;
        for (const Artist &artist : songArtists) {
            const QString key = artist.id.isEmpty() ? QStringLiteral("name:") + artist.name.toLower() : artist.id;
            count(
                artists, key, record,
                [&](StatEntry &entry) {
                    entry.name = artist.name;
                    entry.artworkUrl = artist.artworkUrl;
                    entry.artist = artist;
                },
                [&](StatEntry &entry) {
                    if (!entry.artworkUrl.isValid() && artist.artworkUrl.isValid()) {
                        entry.artworkUrl = artist.artworkUrl;
                        entry.artist.artworkUrl = artist.artworkUrl;
                    }
                    if (entry.artist.id.isEmpty() && !artist.id.isEmpty()) {
                        entry.artist.id = artist.id;
                        entry.artist.uri = artist.uri;
                    }
                });
            for (const QString &genre : genres.value(artist.id)) {
                songGenres.insert(genre);
            }
        }
        // a song counts once for each genre its artists play, however many
        // of them play it
        for (const QString &genre : std::as_const(songGenres)) {
            count(genreTallies, genre, record, [&](StatEntry &entry) { entry.name = genre; });
        }

        const QString albumKey = !song.albumId.isEmpty() ? song.albumId
            : song.albumName.isEmpty() ? QString()
                                       : QStringLiteral("name:") + song.albumName.toLower() + u'|' + song.artists.toLower();
        count(albums, albumKey, record, [&](StatEntry &entry) {
            entry.name = song.albumName;
            entry.subtitle = song.artists;
            entry.artworkUrl = song.artworkUrl;
            entry.album = song.albumDestination();
            if (entry.album.name.isEmpty()) {
                entry.album.name = song.albumName;
                entry.album.artists = song.artists;
                entry.album.artworkUrl = song.artworkUrl;
            }
        });
    }

    snapshot.uniqueTracks = int(tracks.size());
    snapshot.uniqueArtists = int(artists.size());
    snapshot.uniqueAlbums = int(albums.size());
    snapshot.activeDays = int(activeDays.size());
    snapshot.topTracks = ranked(tracks);
    snapshot.topArtists = ranked(artists);
    snapshot.topAlbums = ranked(albums);
    snapshot.topGenres = ranked(genreTallies);
    snapshot.streakDays = streakEndingAt(snapshot.daily, now.toLocalTime().date());

    // the latest first, whatever order the history holds them in
    QList<const PlayRecord *> latest;
    latest.reserve(records.size());
    for (const PlayRecord &record : records) {
        latest.append(&record);
    }
    std::stable_sort(latest.begin(), latest.end(),
                     [](const PlayRecord *a, const PlayRecord *b) { return a->startedAt > b->startedAt; });
    for (qsizetype index = 0; index < latest.size() && snapshot.recent.size() < kRecentLimit; ++index) {
        const PlayRecord &record = *latest.at(index);
        StatEntry entry;
        entry.key = record.song.uri;
        entry.name = record.song.name;
        entry.subtitle = record.song.artists;
        entry.artworkUrl = record.song.artworkUrl;
        entry.playedAt = record.startedAt;
        entry.listenedMs = record.listenedMs;
        entry.plays = 1;
        entry.song = record.song;
        snapshot.recent.append(entry);
    }
    return snapshot;
}

} // namespace swiftify
