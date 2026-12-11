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

#include "app/Settings.h"
#include "FakeCore.h"
#include "library/SmartPlaylists.h"
#include "spotify/SpotifySession.h"
#include "stats/HistoryPause.h"
#include "stats/PlayHistory.h"
#include "stats/StatsAggregator.h"
#include "stats/StatsFmClient.h"
#include "stats/StatsListModel.h"
#include "stats/StatsStore.h"

#include "StatsFixtures.h"

#include <QJsonArray>
#include <QJsonDocument>
#include <QJsonObject>
#include <QNetworkAccessManager>
#include <QScopeGuard>
#include <QSignalSpy>
#include <QStandardPaths>
#include <QTemporaryDir>
#include <QTest>
#include <QThread>
#include <QTimeZone>

using namespace swiftify;

namespace {

Song makeSong(const QString &id, const QString &name, const QString &artistId, const QString &artistName,
              const QString &albumId = QString(), int durationMs = 200'000)
{
    Song song;
    song.uri = QStringLiteral("spotify:track:") + id;
    song.name = name;
    song.artists = artistName;
    song.durationMs = durationMs;
    song.albumId = albumId;
    song.albumName = albumId.isEmpty() ? QString() : QStringLiteral("Album ") + albumId;
    Artist artist;
    artist.id = artistId;
    artist.name = artistName;
    artist.uri = QStringLiteral("spotify:artist:") + artistId;
    song.artistItems = {artist};
    return song;
}

PlayRecord play(const Song &song, const QDateTime &when, qint64 ms = 180'000)
{
    return {when.toUTC(), ms, song};
}

QJsonObject parse(const char *json)
{
    return QJsonDocument::fromJson(json).object();
}

} // namespace

class StatsTest : public QObject {
    Q_OBJECT

private slots:
    void aPlayCountsAfterThirtySecondsOrHalfAShortSong()
    {
        const Song song = makeSong(QStringLiteral("a"), QStringLiteral("A"), QStringLiteral("x"), QStringLiteral("X"));
        QVERIFY(!PlayHistory::counts(song, 29'999));
        QVERIFY(PlayHistory::counts(song, 30'000));

        Song jingle = song;
        jingle.durationMs = 20'000;
        QVERIFY(!PlayHistory::counts(jingle, 9'999));
        QVERIFY(PlayHistory::counts(jingle, 10'000));

        QVERIFY(!PlayHistory::counts(Song {}, 60'000));
    }

    void historyIsKeptAcrossRunsAndSkipsBrokenLines()
    {
        QTemporaryDir directory;
        const QString path = directory.filePath(QStringLiteral("history.jsonl"));
        const Song song = makeSong(QStringLiteral("a"), QStringLiteral("A"), QStringLiteral("x"), QStringLiteral("X"), QStringLiteral("al"));
        const QDateTime when = QDateTime(QDate(2026, 3, 4), QTime(21, 15), QTimeZone::UTC);
        {
            PlayHistory history(path);
            QSignalSpy recorded(&history, &PlayHistory::recorded);
            QVERIFY(history.record(song, when, 120'000));
            QVERIFY(!history.record(song, when, 5'000));
            QCOMPARE(recorded.count(), 1);
        }
        // a line cut short, as a crash mid-write would leave it
        {
            QFile file(path);
            QVERIFY(file.open(QIODevice::Append));
            file.write("{\"t\": 17, \"song\": {\"na");
        }
        PlayHistory again(path);
        QCOMPARE(again.records().size(), 1);
        const PlayRecord &record = again.records().first();
        QCOMPARE(record.startedAt, when);
        QCOMPARE(record.listenedMs, 120'000);
        QCOMPARE(record.song.uri, song.uri);
        QCOMPARE(record.song.albumId, QStringLiteral("al"));
        QCOMPARE(record.song.artistItems.first().id, QStringLiteral("x"));
        QVERIFY(again.toCsv().contains("\"A\",\"X\",\"Album al\""));
    }

    void aSongHeardAgainIsReadAsAnotherPlayOfIt()
    {
        QTemporaryDir directory;
        const QString path = directory.filePath(QStringLiteral("history.jsonl"));
        // a name that looks like the end of a line
        Song song = makeSong(QStringLiteral("a"), QStringLiteral("},\"t\":5}"), QStringLiteral("x"), QStringLiteral("X"));
        const QDateTime when = QDateTime(QDate(2026, 3, 4), QTime(21, 15), QTimeZone::UTC);
        {
            PlayHistory history(path);
            QVERIFY(history.record(song, when, 120'000));
            QVERIFY(history.record(song, when.addSecs(600), 60'000));
            song.name = QStringLiteral("B");
            QVERIFY(history.record(song, when.addSecs(300), 90'000));
        }
        // lines that are not as they are written here
        {
            QFile file(path);
            QVERIFY(file.open(QIODevice::Append));
            file.write("{ \"t\": 1000, \"ms\": 40000, \"song\": {\"uri\": \"spotify:track:z\", \"name\": \"Z\"} }\n"
                       "{\"ms\":1,\"song\":{\"uri\":\"spotify:tra},\"t\":5}\n"
                       "{\"ms\":x,\"song\":{\"uri\":\"spotify:track:y\"},\"t\":5}\n"
                       "{\"ms\":1,\"song\":{\"uri\":\"spotify:track:y\"},\"t\":0}\n");
        }
        PlayHistory again(path);
        const QList<PlayRecord> &records = again.records();
        QCOMPARE(records.size(), 4);
        QCOMPARE(records[0].song.name, QStringLiteral("Z"));
        QCOMPARE(records[0].listenedMs, 40'000);
        QCOMPARE(records[1].song.name, QStringLiteral("},\"t\":5}"));
        QCOMPARE(records[1].listenedMs, 120'000);
        QCOMPARE(records[2].song.name, QStringLiteral("B"));
        QCOMPARE(records[2].startedAt, when.addSecs(300));
        QCOMPARE(records[3].song.name, records[1].song.name);
        QCOMPARE(records[3].listenedMs, 60'000);
        QVERIFY(!records[3].song.isSameInstance(records[1].song));
    }

    void trackerCountsOnlyTimeSpentPlaying()
    {
        PlayHistory history(QString {});
        PlayTracker tracker(nullptr, &history);
        const Song first = makeSong(QStringLiteral("a"), QStringLiteral("A"), QStringLiteral("x"), QStringLiteral("X"), {}, 120);
        const Song second = makeSong(QStringLiteral("b"), QStringLiteral("B"), QStringLiteral("x"), QStringLiteral("X"), {}, 120);

        tracker.observe(first, true);
        QThread::msleep(80);
        tracker.observe(first, false);
        // paused: none of this counts
        QThread::msleep(200);
        tracker.observe(second, true);
        QCOMPARE(history.records().size(), 1);
        QCOMPARE(history.records().first().song.uri, first.uri);
        QVERIFY(history.records().first().listenedMs >= 60);
        QVERIFY(history.records().first().listenedMs < 200);

        // a skip straight away is no play
        tracker.observe(first.freshInstance(), true);
        QCOMPARE(history.records().size(), 1);

        tracker.setEnabled(false);
        tracker.observe(second, true);
        QThread::msleep(80);
        tracker.finish();
        QCOMPARE(history.records().size(), 1);
    }

    void aggregatesTopListsActivityAndStreaks()
    {
        const QDateTime now = QDateTime(QDate(2026, 10, 18), QTime(12, 0));
        const Song a = makeSong(QStringLiteral("a"), QStringLiteral("Alpha"), QStringLiteral("x"), QStringLiteral("Xavier"), QStringLiteral("al1"));
        const Song b = makeSong(QStringLiteral("b"), QStringLiteral("Beta"), QStringLiteral("y"), QStringLiteral("Yara"), QStringLiteral("al2"));
        const Song c = makeSong(QStringLiteral("c"), QStringLiteral("Gamma"), QStringLiteral("x"), QStringLiteral("Xavier"), QStringLiteral("al1"));
        const QList<PlayRecord> records {
            // long ago: only lifetime counts it
            play(b, now.addMonths(-8)),
            play(a, now.addDays(-2).addSecs(-3600)),
            play(a, now.addDays(-1)),
            play(c, now.addDays(-1).addSecs(60)),
            play(a, now.addSecs(-600)),
            play(b, now.addSecs(-300), 60'000),
        };
        const QHash<QString, QStringList> genres {{QStringLiteral("x"), {QStringLiteral("indie"), QStringLiteral("pop")}},
                                                  {QStringLiteral("y"), {QStringLiteral("pop")}}};

        const StatsSnapshot weeks = StatsAggregator::aggregate(records, StatsPeriod::Weeks, now, genres);
        QCOMPARE(weeks.plays, 5);
        QCOMPARE(weeks.uniqueTracks, 3);
        QCOMPARE(weeks.uniqueArtists, 2);
        QCOMPARE(weeks.uniqueAlbums, 2);
        QCOMPARE(weeks.topTracks.first().name, QStringLiteral("Alpha"));
        QCOMPARE(weeks.topTracks.first().plays, 3);
        QCOMPARE(weeks.topArtists.first().name, QStringLiteral("Xavier"));
        QCOMPARE(weeks.topArtists.first().plays, 4);
        QCOMPARE(weeks.topAlbums.first().key, QStringLiteral("al1"));
        // every play of either artist is pop; only xavier's are indie
        QCOMPARE(weeks.topGenres.first().name, QStringLiteral("pop"));
        QCOMPARE(weeks.topGenres.first().plays, 5);
        QCOMPARE(weeks.topGenres.at(1).plays, 4);
        QCOMPARE(weeks.streakDays, 3);
        QCOMPARE(weeks.activeDays, 3);
        QCOMPARE(weeks.recent.first().name, QStringLiteral("Beta"));
        QCOMPARE(weeks.recent.size(), 6);
        int hourly = 0;
        for (const int count : weeks.hourly) hourly += count;
        QCOMPARE(hourly, 5);

        const StatsSnapshot today = StatsAggregator::aggregate(records, StatsPeriod::Today, now, genres);
        QCOMPARE(today.plays, 2);
        // the calendar keeps the whole year whatever the period
        QCOMPARE(today.daily.size(), 4);

        const StatsSnapshot lifetime = StatsAggregator::aggregate(records, StatsPeriod::Lifetime, now, genres);
        QCOMPARE(lifetime.plays, 6);
        QCOMPARE(lifetime.listenedMs, 5 * 180'000 + 60'000);
    }

    void aStreakSurvivesATodayWithNothingYet()
    {
        const QDate today(2026, 10, 18);
        QMap<QDate, int> daily {{today.addDays(-1), 3}, {today.addDays(-2), 1}, {today.addDays(-4), 2}};
        QCOMPARE(streakEndingAt(daily, today), 2);
        daily.insert(today, 1);
        QCOMPARE(streakEndingAt(daily, today), 3);
        QCOMPARE(streakEndingAt({}, today), 0);
    }

    void listsRankByTimeWhenAsked()
    {
        StatsListModel model;
        StatEntry often;
        often.name = QStringLiteral("often");
        often.plays = 10;
        often.listenedMs = 1'000;
        StatEntry long_;
        long_.name = QStringLiteral("long");
        long_.plays = 2;
        long_.listenedMs = 9'000;
        model.setEntries({often, long_}, false);
        QCOMPARE(model.nameAt(0), QStringLiteral("often"));
        QCOMPARE(model.data(model.index(1), StatsListModel::ShareRole).toDouble(), 0.2);
        model.setEntries({often, long_}, true);
        QCOMPARE(model.nameAt(0), QStringLiteral("long"));
        QCOMPARE(model.data(model.index(0), StatsListModel::RankRole).toInt(), 1);
    }

    void usernamesAreTakenFromLinksToo_data()
    {
        QTest::addColumn<QString>("raw");
        QTest::addColumn<QString>("expected");
        QTest::newRow("plain") << "  someone " << "someone";
        QTest::newRow("at") << "@someone" << "someone";
        QTest::newRow("link") << "https://stats.fm/someone" << "someone";
        QTest::newRow("user link") << "stats.fm/user/some.one_2" << "some.one_2";
        QTest::newRow("bad") << "two words" << "";
        QTest::newRow("empty") << "" << "";
    }
    void usernamesAreTakenFromLinksToo()
    {
        QFETCH(QString, raw);
        QFETCH(QString, expected);
        QCOMPARE(StatsFmClient::normalizeUsername(raw), expected);
    }

    void readsStatsFmTopTracks()
    {
        const StatEntry track = StatsFmClient::track(parse(kTrackJson));
        QCOMPARE(track.name, QStringLiteral("Song"));
        QCOMPARE(track.plays, 42);
        QCOMPARE(track.listenedMs, 7'560'000);
        QCOMPARE(track.song.uri, QStringLiteral("spotify:track:4uLU6hMCjMI75M1A2tKUQC"));
        QCOMPARE(track.song.artists, QStringLiteral("Singer, Guest"));
        QCOMPARE(track.song.artistItems.size(), 2);
        QCOMPARE(track.song.albumId, QStringLiteral("alb1"));
        QCOMPARE(track.artworkUrl, QUrl(QStringLiteral("https://i.scdn.co/image/abc")));

        // without plus there is no time heard: the song's length a play
        const StatEntry estimated = StatsFmClient::track(parse(kEstimatedTrackJson));
        QCOMPARE(estimated.listenedMs, 3'000);
    }

    void freeAccountsGetTheirCountsFromEachPlacesStats()
    {
        StatEntry track = StatsFmClient::track(parse(kFreeTrackJson));
        // left out, not none
        QCOMPARE(track.plays, -1);
        QCOMPARE(track.listenedMs, 0);
        QCOMPARE(track.statsFmId, 42997036);
        QCOMPARE(track.statsFmAlbumId, 7756776);
        QCOMPARE(track.song.uri, QStringLiteral("spotify:track:6TxR6ScvxDzMZBj9UgxYx4"));
        QCOMPARE(track.song.artists, QStringLiteral("Marlon Funaki"));

        StatsFmClient::readCounts(parse(kItemStatsJson), track);
        QCOMPARE(track.plays, 13);
        QCOMPARE(track.listenedMs, 4'112'663);

        // albums from songs without counts stay unknown until their own stats come
        const QList<StatEntry> albums = StatsFmClient::albumsFromTracks({StatsFmClient::track(parse(kFreeTrackJson))});
        QCOMPARE(albums.size(), 1);
        QCOMPARE(albums.first().plays, -1);
        QCOMPARE(albums.first().statsFmId, 7756776);

        StatEntry artist = StatsFmClient::artist(parse(kFreeArtistJson));
        QCOMPARE(artist.plays, -1);
        QCOMPARE(artist.statsFmId, 19967);
        artist.plays = 36;
        StatEntry other;
        other.name = QStringLiteral("Other");
        other.plays = 4;
        other.genres = {QStringLiteral("indie")};
        StatEntry psych = StatsFmClient::genre(parse("{\"streams\": null, \"genre\": {\"tag\": \"neo-psychedelic\"}}"));
        StatEntry indie = StatsFmClient::genre(parse("{\"streams\": null, \"genre\": {\"tag\": \"indie\"}}"));
        QCOMPARE(psych.plays, -1);
        QList<StatEntry> genres {psych, indie};
        StatsFmClient::weighGenres(genres, {artist, other});
        QCOMPARE(genres.first().name, QStringLiteral("indie"));
        QCOMPARE(genres.first().plays, 40);
        QCOMPARE(genres.at(1).plays, 36);
    }

    void unknownCountsGetNoShare()
    {
        StatsListModel model;
        StatEntry known;
        known.plays = 5;
        StatEntry unknown;
        unknown.plays = -1;
        model.setEntries({known, unknown}, false);
        QCOMPARE(model.data(model.index(0), StatsListModel::ShareRole).toDouble(), 1.0);
        QCOMPARE(model.data(model.index(1), StatsListModel::ShareRole).toDouble(), 0.0);
    }

    void daysAndHoursAreAskedForInThisTimeZone()
    {
        QVERIFY(!StatsFmClient::timeZoneName().isEmpty());
        QVERIFY(QTimeZone(StatsFmClient::timeZoneName().toUtf8()).isValid());
    }

    void readsStatsFmArtistsGenresAndActivity()
    {
        const StatEntry artist = StatsFmClient::artist(parse(kArtistJson));
        QCOMPARE(artist.artist.id, QStringLiteral("art1"));
        QCOMPARE(artist.subtitle, QStringLiteral("indie, pop"));
        QCOMPARE(artist.plays, 9);

        const StatEntry genre = StatsFmClient::genre(parse(kGenreJson));
        QCOMPARE(genre.name, QStringLiteral("shoegaze"));

        StatsSnapshot snapshot;
        StatsFmClient::readDates(parse(kDatesJson), snapshot);
        QCOMPARE(snapshot.hourly[0], 2);
        QCOMPARE(snapshot.hourly[21], 9);
        QCOMPARE(snapshot.weekdays[0], 4);
        QCOMPARE(snapshot.weekdays[6], 6);

        StatsFmClient::readDays(parse(kDaysJson), snapshot);
        QCOMPARE(snapshot.daily.value(QDate(2026, 10, 16)), 3);
        QVERIFY(!snapshot.daily.contains(QDate(2026, 10, 17)));
    }

    void albumsComeFromTracksWithoutPlus()
    {
        StatEntry one;
        one.song = makeSong(QStringLiteral("a"), QStringLiteral("A"), QStringLiteral("x"), QStringLiteral("X"), QStringLiteral("al1"));
        one.plays = 2;
        StatEntry two;
        two.song = makeSong(QStringLiteral("b"), QStringLiteral("B"), QStringLiteral("y"), QStringLiteral("Y"), QStringLiteral("al2"));
        two.plays = 5;
        StatEntry three;
        three.song = makeSong(QStringLiteral("c"), QStringLiteral("C"), QStringLiteral("x"), QStringLiteral("X"), QStringLiteral("al1"));
        three.plays = 4;
        const QList<StatEntry> albums = StatsFmClient::albumsFromTracks({one, two, three});
        QCOMPARE(albums.size(), 2);
        QCOMPARE(albums.first().key, QStringLiteral("al1"));
        QCOMPARE(albums.first().plays, 6);
        QCOMPARE(albums.first().album.id, QStringLiteral("al1"));
    }

    void calendarEndsOnTheWeekOfToday()
    {
        // a saturday
        const QDate today(2026, 10, 17);
        const QMap<QDate, int> daily {{today, 4}, {today.addDays(-1), 2}, {today.addDays(-400), 9}};
        QVariantList months;
        int maximum = 0;
        int total = 0;
        const QVariantList weeks = StatsStore::calendarFor(daily, today, &months, &maximum, &total);
        QCOMPARE(weeks.size(), 53);
        const QVariantList last = weeks.last().toList();
        QCOMPARE(last.size(), 7);
        QCOMPARE(last.at(4).toInt(), 2);
        QCOMPARE(last.at(5).toInt(), 4);
        // sunday is still to come
        QCOMPARE(last.at(6).toInt(), -1);
        QCOMPARE(maximum, 4);
        // more than a year back is off the calendar
        QCOMPARE(total, 6);
        QVERIFY(months.size() >= 12);
    }

    void storeShowsLocalStatsAndFollowsSettings()
    {
        QTemporaryDir directory;
        Settings settings(directory.filePath(QStringLiteral("swiftify.conf")));
        QCOMPARE(settings.statsSource(), QStringLiteral("local"));
        QVERIFY(settings.trackListening());
        PlayHistory history(QString {});
        PlayTracker tracker(nullptr, &history);
        StatsStore store(&settings, nullptr, nullptr, &history, &tracker);
        QVERIFY(!store.hasData());

        const Song song = makeSong(QStringLiteral("a"), QStringLiteral("A"), QStringLiteral("x"), QStringLiteral("X"));
        QVERIFY(history.record(song, QDateTime::currentDateTimeUtc(), 90'000));
        QTRY_VERIFY(store.hasData());
        QCOMPARE(store.plays(), 1);
        QCOMPARE(store.topTracks()->count(), 1);
        QCOMPARE(store.topTrackSongs()->count(), 1);
        QCOMPARE(store.historyCount(), 1);

        store.setTracking(false);
        QVERIFY(!settings.trackListening());
        QVERIFY(!tracker.isEnabled());

        // stats.fm with no username shows nothing, and asks nothing of the network
        store.setSource(QStringLiteral("statsfm"));
        QCOMPARE(store.source(), QStringLiteral("statsfm"));
        QVERIFY(!store.hasData());
        QVERIFY(!store.isLoading());
        store.setUsername(QStringLiteral("not a name"));
        QVERIFY(store.username().isEmpty());
    }

    // a pause stops the tracker for a while, outlives a restart, ends on
    // its own and leaves the tracking setting alone
    void aPauseStopsTheHistoryForAWhile()
    {
        QTemporaryDir directory;
        Settings settings(directory.filePath(QStringLiteral("swiftify.conf")));
        PlayHistory history(QString {});
        PlayTracker tracker(nullptr, &history);
        StatsStore store(&settings, nullptr, nullptr, &history, &tracker);
        HistoryPause pause(&settings);
        QVERIFY(!pause.isPaused());
        QVERIFY(tracker.isEnabled());

        QSignalSpy changed(&pause, &HistoryPause::changed);
        pause.pauseFor(60);
        QVERIFY(pause.isPaused());
        QCOMPARE(changed.count(), 1);
        QVERIFY(!tracker.isEnabled());
        QVERIFY(settings.trackListening());
        QVERIFY(std::abs(pause.until().secsTo(QDateTime::currentDateTime()) + 3600) < 5);
        pause.resume();
        QVERIFY(!pause.isPaused());
        QVERIFY(tracker.isEnabled());

        // until turned back on, across a restart
        pause.pauseFor(0);
        QVERIFY(pause.isPaused());
        QVERIFY(!pause.until().isValid());
        {
            Settings again(directory.filePath(QStringLiteral("swiftify.conf")));
            HistoryPause later(&again);
            QVERIFY(later.isPaused());
        }
        // a pause that ran out while Swiftify was closed is over
        settings.setHistoryPausedUntil(QDateTime::currentMSecsSinceEpoch() - 1000);
        {
            Settings again(directory.filePath(QStringLiteral("swiftify.conf")));
            HistoryPause later(&again);
            QVERIFY(!later.isPaused());
            QCOMPARE(again.historyPausedUntil(), 0);
        }
        // and one that runs out while it is open ends on time
        settings.setHistoryPausedUntil(QDateTime::currentMSecsSinceEpoch() + 150);
        QVERIFY(pause.isPaused());
        QVERIFY(!tracker.isEnabled());
        QTRY_VERIFY_WITH_TIMEOUT(!pause.isPaused() && settings.historyPausedUntil() == 0, 2000);
        QVERIFY(tracker.isEnabled());
        // tracking stays off when it was off before the pause ended
        store.setTracking(false);
        pause.pauseFor(5);
        pause.resume();
        QVERIFY(!tracker.isEnabled());
    }

    void youtubeArtistArtworksPopulateLocalStats()
    {
        QStandardPaths::setTestModeEnabled(true);
        const QString cacheFile = QStandardPaths::writableLocation(QStandardPaths::GenericCacheLocation)
            + QStringLiteral("/Swiftify/artist-genres.json");
        QFile::remove(cacheFile);
        const auto cleanup = qScopeGuard([&] {
            QFile::remove(cacheFile);
            QStandardPaths::setTestModeEnabled(false);
        });
        QTemporaryDir directory;
        Settings settings(directory.filePath(QStringLiteral("swiftify.conf")));
        QNetworkAccessManager network;
        testing::FakeCore core;
        SpotifySession session(&core, nullptr, &network, nullptr, nullptr, false);
        PlayHistory history(QString {});
        PlayTracker tracker(nullptr, &history);
        StatsStore store(&settings, &session, &network, &history, &tracker);

        Song one = makeSong(QStringLiteral("vid1"), QStringLiteral("Song 1"), QStringLiteral("UCartist1"), QStringLiteral("Yorushika"));
        one.uri = QStringLiteral("youtube:track:vid1");
        Song two = makeSong(QStringLiteral("vid2"), QStringLiteral("Song 2"), QString(), QStringLiteral("YOASOBI"));
        two.uri = QStringLiteral("youtube:track:vid2");
        QVERIFY(history.record(one, QDateTime::currentDateTimeUtc(), 120'000));
        QVERIFY(history.record(two, QDateTime::currentDateTimeUtc(), 120'000));

        QTRY_VERIFY(std::any_of(core.pending.cbegin(), core.pending.cend(), [](const auto &call) {
            return call->name == QLatin1StringView("youtubeRequest");
        }));
        const auto req = core.take(QStringLiteral("youtubeRequest"));
        QVERIFY(req);
        const QJsonObject payload = QJsonDocument::fromJson(req->argument.toUtf8()).object();
        QCOMPARE(payload.value(QStringLiteral("operation")).toString(), QStringLiteral("artistArtworks"));
        req->succeed(QStringLiteral(
            "{\"items\":["
            "{\"id\":\"UCartist1\",\"name\":\"Yorushika\",\"artworkURL\":\"https://yt3.googleusercontent.com/yorushika=w226\"},"
            "{\"id\":\"UCyoasobi\",\"name\":\"YOASOBI\",\"artworkURL\":\"https://lh3.googleusercontent.com/yoasobi=w226\"}"
            "]}"));

        QTRY_COMPARE(store.topArtists()->count(), 2);
        QTRY_VERIFY(store.topArtists()->data(store.topArtists()->index(0), StatsListModel::ArtworkUrlRole).toUrl().isValid()
                    && store.topArtists()->data(store.topArtists()->index(1), StatsListModel::ArtworkUrlRole).toUrl().isValid());

        // Cached artist artwork survives reload without issuing another network lookup.
        testing::FakeCore core2;
        SpotifySession session2(&core2, nullptr, &network, nullptr, nullptr, false);
        StatsStore store2(&settings, &session2, &network, &history, &tracker);
        QTRY_COMPARE(store2.topArtists()->count(), 2);
        QVERIFY(store2.topArtists()->data(store2.topArtists()->index(0), StatsListModel::ArtworkUrlRole).toUrl().isValid());
        QVERIFY(store2.topArtists()->data(store2.topArtists()->index(1), StatsListModel::ArtworkUrlRole).toUrl().isValid());
        // Resolved artist ID from YouTube lookup is persisted and linked to the previously ID-less artist.
        QStringList resolvedIds;
        for (int row = 0; row < store2.topArtists()->count(); ++row) {
            const Artist a = store2.topArtists()->data(store2.topArtists()->index(row), StatsListModel::ArtistRole).value<Artist>();
            resolvedIds.append(a.id);
        }
        QVERIFY(resolvedIds.contains(QStringLiteral("UCartist1")));
        QVERIFY(resolvedIds.contains(QStringLiteral("UCyoasobi")));
        QVERIFY(core2.pending.isEmpty());
    }

    void smartPlaylistsPickByTheirRules()
    {
        const QDateTime now = QDateTime(QDate(2026, 6, 15), QTime(12, 0), QTimeZone::UTC);
        const auto song = [&](const char *name, int plays, int recent, int firstDaysAgo, int lastDaysAgo,
                              double tempo = 0) {
            SmartPlaylists::Candidate candidate;
            candidate.song = makeSong(QString::fromLatin1(name), QString::fromLatin1(name), QStringLiteral("x"),
                                      QStringLiteral("ＡＢＣ"));
            candidate.plays = plays;
            candidate.recentPlays = recent;
            if (plays > 0) {
                candidate.first = now.addDays(-firstDaysAgo);
                candidate.last = now.addDays(-lastDaysAgo);
            }
            candidate.tempo = tempo;
            return candidate;
        };
        QList<SmartPlaylists::Candidate> all {
            song("Daily", 40, 12, 300, 1, 128), song("Old", 25, 0, 500, 90, 90), song("New", 2, 2, 5, 2),
            song("Once", 1, 0, 200, 200, 140),  song("Never", 0, 0, 0, 0),
        };
        all.last().song.uri = QStringLiteral("file:///music/never.flac");
        const auto names = [&](const QVariantMap &definition) {
            QStringList found;
            const auto songs = SmartPlaylists::pick(SmartPlaylists::sanitised(definition), all, now);
            for (const Song &picked : songs) found.append(picked.name);
            return found.join(u' ');
        };
        const auto rule = [](const char *field, const char *op, const QVariant &value) {
            return QVariantMap {{QStringLiteral("field"), QString::fromLatin1(field)},
                                {QStringLiteral("op"), QString::fromLatin1(op)}, {QStringLiteral("value"), value}};
        };
        const auto made = [](const QVariantList &rules, const char *sort, int limit = 0, const char *match = "all") {
            return QVariantMap {{QStringLiteral("rules"), rules}, {QStringLiteral("sort"), QString::fromLatin1(sort)},
                                {QStringLiteral("limit"), limit}, {QStringLiteral("match"), QString::fromLatin1(match)}};
        };

        QCOMPARE(names(made({}, "plays")), QStringLiteral("Daily Old New Once Never"));
        QCOMPARE(names(made({}, "plays", 2)), QStringLiteral("Daily Old"));
        // often played, and not lately
        QCOMPARE(names(made({rule("plays", "atLeast", 5), rule("lastPlayed", "before", 60)}, "plays")),
                 QStringLiteral("Old"));
        QCOMPARE(names(made({rule("plays", "atLeast", 5), rule("firstPlayed", "within", 14)}, "added", 0, "any")),
                 QStringLiteral("New Daily Old"));
        // one never played wasn't played lately, and one of no known tempo has none
        QCOMPARE(names(made({rule("lastPlayed", "before", 100)}, "title")), QStringLiteral("Never Once"));
        QCOMPARE(names(made({rule("tempo", "atMost", 130)}, "tempo")), QStringLiteral("Old Daily"));
        QCOMPARE(names(made({rule("plays", "atMost", 0)}, "plays")), QStringLiteral("Never"));
        QCOMPARE(names(made({rule("source", "is", "file")}, "plays")), QStringLiteral("Never"));
        // however wide the letters
        QCOMPARE(names(made({rule("artist", "contains", "abc"), rule("title", "lacks", "e")}, "plays")),
                 QStringLiteral("Daily Old"));
        QCOMPARE(names(made({rule("title", "is", "old")}, "plays")), QStringLiteral("Old"));
        QCOMPARE(names(made({}, "oldest", 3)), QStringLiteral("Never Once Old"));
        // the same all day
        QCOMPARE(names(made({}, "random")), names(made({}, "random")));

        // what isn't understood is left out
        const auto clean = SmartPlaylists::sanitised(
            made({rule("mood", "is", "happy"), rule("plays", "never", 3), rule("plays", "atLeast", "many"),
                  rule("title", "contains", "  ")}, "backwards", 99'999, "some"));
        QCOMPARE(clean.value(QStringLiteral("rules")).toArray().size(), 1);
        QCOMPARE(clean.value(QStringLiteral("rules")).toArray().first().toObject().value(QStringLiteral("op")).toString(),
                 QStringLiteral("atLeast"));
        QCOMPARE(clean.value(QStringLiteral("sort")).toString(), QStringLiteral("plays"));
        QCOMPARE(clean.value(QStringLiteral("match")).toString(), QStringLiteral("all"));
        QCOMPARE(clean.value(QStringLiteral("limit")).toInt(), 1000);
    }

    void smartPlaylistsAreKeptAndFillThemselves()
    {
        QTemporaryDir directory;
        const QString path = directory.filePath(QStringLiteral("smart-playlists.json"));
        PlayHistory history {QString {}};
        const Song often = makeSong(QStringLiteral("a"), QStringLiteral("Often"), QStringLiteral("x"), QStringLiteral("X"));
        const Song once = makeSong(QStringLiteral("b"), QStringLiteral("Once"), QStringLiteral("x"), QStringLiteral("X"));
        const QDateTime now = QDateTime::currentDateTimeUtc();
        history.record(once, now.addDays(-2), 60'000);
        history.record(often, now.addDays(-2), 60'000);
        history.record(often, now.addDays(-1), 60'000);

        QString id;
        const QVariantMap twice {
            {QStringLiteral("name"), QStringLiteral("  Twice  or more ")},
            {QStringLiteral("rules"), QVariantList {QVariantMap {{QStringLiteral("field"), QStringLiteral("plays")},
                                                                 {QStringLiteral("op"), QStringLiteral("atLeast")},
                                                                 {QStringLiteral("value"), 2}}}}};
        {
            SmartPlaylists smart(&history, nullptr, path);
            QSignalSpy changed(&smart, &SmartPlaylists::changed);
            QCOMPARE(smart.preview(twice).value(QStringLiteral("names")).toStringList(), QStringList {QStringLiteral("Often")});
            QVERIFY(smart.save({}, {}).isEmpty());
            id = smart.save({}, twice);
            QVERIFY(SmartPlaylists::isSmartId(id));
            QCOMPARE(changed.count(), 1);
            QCOMPARE(smart.playlist(id).name, QStringLiteral("Twice or more"));
            QCOMPARE(smart.playlist(id).songCount, 1);
        }
        SmartPlaylists smart(&history, nullptr, path);
        QCOMPARE(smart.playlists()->count(), 1);
        QCOMPARE(smart.songsOf(id).size(), 1);
        // it has the songs that meet its rules by now
        history.record(once, now, 60'000);
        QCOMPARE(smart.songsOf(id).size(), 2);
        QVariantMap definition = smart.definition(id);
        definition.insert(QStringLiteral("limit"), 1);
        QCOMPARE(smart.save(id, definition), id);
        QCOMPARE(smart.songsOf(id).size(), 1);
        QVERIFY(smart.remove(id));
        QVERIFY(!smart.remove(id));
        QCOMPARE(SmartPlaylists(&history, nullptr, path).playlists()->count(), 0);

        // what can't be read isn't written over
        QFile file(path);
        QVERIFY(file.open(QIODevice::WriteOnly));
        file.write("{\"version\": 99}");
        file.close();
        SmartPlaylists later(&history, nullptr, path);
        QVERIFY(later.save({}, twice).isEmpty());
        QCOMPARE(later.playlists()->count(), 0);
        QVERIFY(file.open(QIODevice::ReadOnly));
        QCOMPARE(file.readAll(), QByteArray("{\"version\": 99}"));
    }

    void aggregatorMergesLegacyUnlinkedArtistPlaysWithKnownIds()
    {
        const QDateTime now(QDate(2026, 12, 1), QTime(12, 0));
        // Play 1: legacy Home card play without artistItems and with view count noise.
        Song legacy;
        legacy.uri = QStringLiteral("youtube:track:eSW2LVbPThw");
        legacy.name = QStringLiteral("Rabbit Hole");
        legacy.artists = QStringLiteral("DECO*27 • 12M plays");
        // Play 2: play with proper artistItems.
        Song linked = makeSong(QStringLiteral("abc12345678"), QStringLiteral("Monitoring"),
                               QStringLiteral("UCEAh-jw5U5L-Lx2zz0So-Eg"), QStringLiteral("DECO*27"));
        linked.uri = QStringLiteral("youtube:track:abc12345678");

        const QList<PlayRecord> records {
            {now.addSecs(-600).toUTC(), 150'000, legacy},
            {now.addSecs(-300).toUTC(), 180'000, linked},
        };
        const StatsSnapshot snapshot = StatsAggregator::aggregate(records, StatsPeriod::Lifetime, now);
        QCOMPARE(snapshot.topArtists.size(), 1);
        QCOMPARE(snapshot.topArtists.first().artist.id, QStringLiteral("UCEAh-jw5U5L-Lx2zz0So-Eg"));
        QCOMPARE(snapshot.topArtists.first().name, QStringLiteral("DECO*27"));
        QCOMPARE(snapshot.topArtists.first().plays, 2);
        QCOMPARE(snapshot.topArtists.first().listenedMs, 330'000);
    }
};

QTEST_MAIN(StatsTest)
#include "tst_stats.moc"
