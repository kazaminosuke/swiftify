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

#include "FakeCore.h"

#include "app/ErrorCenter.h"
#include "app/Settings.h"
#include "library/SongQuery.h"
#include "library/LibraryStore.h"
#include "library/LocalLibrary.h"
#include "library/SongListModel.h"
#include "playback/Lyrics.h"
#include "playback/PlaybackController.h"
#include "spotify/CredentialStore.h"
#include "spotify/SpotifySession.h"

#include <QElapsedTimer>
#include <QDir>
#include <QFile>
#include <QJsonArray>
#include <QJsonDocument>
#include <QJsonObject>
#include <QNetworkAccessManager>
#include <QSignalSpy>
#include <QTemporaryDir>
#include <QTest>
#include <QtEndian>

#include <utility>

using namespace swiftify;

namespace {

/// half a second of silence as a 16-bit wav, its tags in a LIST INFO chunk
/// ahead of the data, where readers look for them
void writeTaggedWav(const QString &path, const QList<std::pair<QByteArray, QByteArray>> &tags)
{
    const auto le32 = [](quint32 value) {
        QByteArray bytes(4, '\0');
        qToLittleEndian(value, bytes.data());
        return bytes;
    };
    const auto le16 = [](quint16 value) {
        QByteArray bytes(2, '\0');
        qToLittleEndian(value, bytes.data());
        return bytes;
    };
    QByteArray info = "INFO";
    for (const auto &[id, text] : tags) {
        QByteArray value = text + '\0';
        if (value.size() % 2) {
            value += '\0';
        }
        info += id + le32(quint32(value.size())) + value;
    }
    const quint32 frames = 22'050;
    const QByteArray format = "fmt " + le32(16) + le16(1) + le16(2) + le32(44'100) + le32(44'100 * 4) + le16(4) + le16(16);
    const QByteArray list = "LIST" + le32(quint32(info.size())) + info;
    const QByteArray data = "data" + le32(frames * 4) + QByteArray(frames * 4, '\0');
    const QByteArray body = "WAVE" + format + list + data;
    QFile file(path);
    QVERIFY(file.open(QIODevice::WriteOnly));
    file.write("RIFF" + le32(quint32(body.size())) + body);
}

/// three tagged songs in a folder of their own, searched by `library`
QStringList addThreeSongs(LocalLibrary &library, const QTemporaryDir &music)
{
    QStringList uris;
    const char *names[] = {"Avalon", "Bluebird", "Comet"};
    for (int index = 0; index < 3; ++index) {
        const QString path = music.filePath(QStringLiteral("%1.wav").arg(index + 1));
        writeTaggedWav(path, {{"INAM", names[index]}, {"IART", "Someone"}, {"IPRD", "Album"},
                              {"IPRT", QByteArray::number(index + 1)}});
        uris.append(QUrl::fromLocalFile(QFileInfo(path).canonicalFilePath()).toString());
    }
    QSignalSpy scanned(&library, &LocalLibrary::scanned);
    library.addSources({QUrl::fromLocalFile(music.path())});
    if (!scanned.wait(5000)) {
        return {};
    }
    return uris;
}

Song songWithUri(const LocalLibrary &library, const QString &uri)
{
    for (const Song &song : library.songs()->songs()) {
        if (song.uri == uri) {
            return song;
        }
    }
    return {};
}

QStringList namesOf(const QList<Song> &songs)
{
    QStringList names;
    for (const Song &song : songs) {
        names.append(song.name);
    }
    return names;
}

} // namespace

/// music files of one's own: found in the folders added, named by their own
/// tags (or their file when they have none), played from disk, with lyrics
/// from a .lrc beside them
class LocalTest : public QObject {
    Q_OBJECT

private slots:
    void invalidPlaylistFileNamesAreIgnored()
    {
        QTemporaryDir storage;
        QVERIFY(storage.isValid());
        const auto path = storage.filePath(QStringLiteral("local-playlists.json"));
        QFile manifest(path);
        QVERIFY(manifest.open(QIODevice::WriteOnly));
        const auto json = QByteArrayLiteral(R"({"version":1,"playlists":[
            {"id":"local:valid","name":"Test","cover":"invalid/name.jpg","songs":[]},
            {"id":"local:invalid/name","name":"Invalid","songs":[]}
        ]})");
        QCOMPARE(manifest.write(json), json.size());
        manifest.close();

        Settings settings(storage.filePath(QStringLiteral("settings.ini")));
        LocalLibrary library(&settings, nullptr, storage.path());
        QVERIFY(library.playlist(QStringLiteral("local:valid")).isValid());
        QVERIFY(library.playlist(QStringLiteral("local:valid")).artworkUrl.isEmpty());
        QVERIFY(!library.playlist(QStringLiteral("local:invalid/name")).isValid());
    }

    void aFolderIsSearchedAndEachSongTakesItsOwnTags()
    {
        QTemporaryDir music;
        QTemporaryDir storage;
        QDir(music.path()).mkpath(QStringLiteral("Diamond Life"));
        writeTaggedWav(music.filePath(QStringLiteral("Diamond Life/02 b.wav")),
                       {{"INAM", "Your Love Is King"}, {"IART", "Sade"}, {"IPRD", "Diamond Life"}, {"IPRT", "2"}});
        writeTaggedWav(music.filePath(QStringLiteral("Diamond Life/01 a.wav")),
                       {{"INAM", "Smooth Operator"}, {"IART", "Sade"}, {"IPRD", "Diamond Life"}, {"IPRT", "1"}});
        // no tags at all: named after its file, its album after its folder
        writeTaggedWav(music.filePath(QStringLiteral("Diamond Life/hidden track.wav")), {});
        // not music, and not looked at
        QFile notes(music.filePath(QStringLiteral("Diamond Life/notes.txt")));
        QVERIFY(notes.open(QIODevice::WriteOnly));
        notes.write("liner notes");
        notes.close();

        Settings settings(storage.filePath(QStringLiteral("swiftify.conf")));
        LocalLibrary library(&settings, nullptr, storage.path());
        QSignalSpy scanned(&library, &LocalLibrary::scanned);
        QCOMPARE(library.addSources({QUrl::fromLocalFile(music.path())}), 1);
        QVERIFY(scanned.wait(5000));
        QCOMPARE(library.songs()->count(), 3);

        // by artist and album, in the album's own order
        const QList<Song> songs = library.songs()->songs();
        const auto byName = [&](const QString &name) {
            return *std::find_if(songs.begin(), songs.end(), [&](const Song &song) { return song.name == name; });
        };
        QCOMPARE(songs.at(0).name, QStringLiteral("Smooth Operator"));
        QCOMPARE(songs.at(1).name, QStringLiteral("Your Love Is King"));
        QCOMPARE(songs.at(0).artists, QStringLiteral("Sade"));
        QCOMPARE(songs.at(0).albumName, QStringLiteral("Diamond Life"));
        QVERIFY(songs.at(0).isLocalFile());
        QVERIFY(std::abs(songs.at(0).durationMs - 500) <= 10);
        QCOMPARE(songs.at(0).localPath(), QFileInfo(music.filePath(QStringLiteral("Diamond Life/01 a.wav"))).canonicalFilePath());
        const Song untagged = byName(QStringLiteral("hidden track"));
        QCOMPARE(untagged.artists, QStringLiteral("Unknown Artist"));
        QCOMPARE(untagged.albumName, QStringLiteral("Diamond Life"));

        // the same folder again is not added twice, nor a file inside it
        QCOMPARE(library.addSources({QUrl::fromLocalFile(music.path())}), 0);
        QCOMPARE(library.addSources({QUrl::fromLocalFile(music.filePath(QStringLiteral("Diamond Life/01 a.wav")))}), 0);

        // what the tags said is kept: a second library shows it at once
        LocalLibrary again(&settings, nullptr, storage.path());
        QCOMPARE(again.songs()->count(), 3);
        QVERIFY(again.isScanning());
        QSignalSpy againScanned(&again, &LocalLibrary::scanned);
        QVERIFY(againScanned.wait(5000));
        QCOMPARE(again.songs()->count(), 3);

        // and removing the folder takes its songs away
        library.removeSource(library.sources().first());
        QCOMPARE(library.songs()->count(), 0);
        QVERIFY(library.sources().isEmpty());
    }

    void opusFilesAppearInTheLibrary()
    {
        QTemporaryDir music;
        QTemporaryDir storage;
        QVERIFY(music.isValid());
        QVERIFY(storage.isValid());
        QVERIFY(QFile::copy(QFINDTESTDATA("../native-audio/tests/audio/two-tones.opus"),
                            music.filePath(QStringLiteral("Ogg.opus"))));
        QVERIFY(QFile::copy(QFINDTESTDATA("../native-audio/tests/audio/two-tones.webm"),
                            music.filePath(QStringLiteral("WebM.webm"))));
        Settings settings(storage.filePath(QStringLiteral("swiftify.conf")));
        LocalLibrary library(&settings, nullptr, storage.path());
        QCOMPARE(library.addSources({QUrl::fromLocalFile(music.path())}), 1);
        QTRY_COMPARE(library.songs()->count(), 2);
        for (const Song &song : library.songs()->songs()) {
            QVERIFY(song.isLocalFile());
            QVERIFY2(std::abs(song.durationMs - 1200) < 30, qPrintable(song.localPath()));
        }
    }

    void playlistsHoldCopiesOfTheirOwn()
    {
        QTemporaryDir music;
        QTemporaryDir storage;
        QTemporaryDir elsewhere;
        Settings settings(storage.filePath(QStringLiteral("swiftify.conf")));
        LocalLibrary library(&settings, nullptr, storage.path());
        const QStringList uris = addThreeSongs(library, music);
        QCOMPARE(uris.size(), 3);
        QSignalSpy changed(&library, &LocalLibrary::playlistsChanged);
        QSignalSpy added(&library, &LocalLibrary::tracksAdded);

        // a spotify song cannot go in, only files, and those once copied
        Song fromSpotify;
        fromSpotify.uri = QStringLiteral("spotify:track:4uLU6hMCjMI75M1A2tKUQC");
        const Playlist made = library.createPlaylist(QStringLiteral("  Night Drive "), QStringLiteral("for the road"),
                                                     QByteArray("a cover"), {songWithUri(library, uris[0]), fromSpotify});
        QVERIFY(made.isValid());
        QVERIFY(made.isLocal());
        QCOMPARE(made.name, QStringLiteral("Night Drive"));
        QCOMPARE(made.ownerDisplayName(), QStringLiteral("Local Files"));
        QVERIFY(QFileInfo::exists(made.artworkUrl.toLocalFile()));
        QCOMPARE(library.playlists()->count(), 1);
        QCOMPARE(library.playlistChoices().size(), 1);
        QVERIFY(changed.count() > 0);
        QVERIFY(!library.createPlaylist(QStringLiteral("  "), {}, {}, {}).isValid());
        QVERIFY(added.wait(5000));
        QCOMPARE(library.playlist(made.id).songCount, 1);

        // a copy of its own, kept with the app, not the file it came from
        const Song first = library.songsOf(made.id).value(0);
        QCOMPARE(first.name, QStringLiteral("Avalon"));
        QVERIFY(first.uri != uris[0]);
        QVERIFY(first.localPath().startsWith(QDir(storage.path()).canonicalPath())
                || first.localPath().startsWith(storage.path()));
        QVERIFY(QFileInfo::exists(first.localPath()));

        // files from anywhere, and a folder's, in the order asked for; what
        // is not music is said so
        writeTaggedWav(elsewhere.filePath(QStringLiteral("Dawn.wav")), {{"INAM", "Dawn"}});
        QVERIFY(QDir(elsewhere.path()).mkpath(QStringLiteral("Album")));
        writeTaggedWav(elsewhere.filePath(QStringLiteral("Album/10.wav")), {{"INAM", "Foxtrot"}});
        writeTaggedWav(elsewhere.filePath(QStringLiteral("Album/2.wav")), {{"INAM", "Echo"}});
        QFile lyrics(elsewhere.filePath(QStringLiteral("Dawn.lrc")));
        QVERIFY(lyrics.open(QIODevice::WriteOnly));
        lyrics.write("[00:01.00]morning\n");
        lyrics.close();
        QFile notes(elsewhere.filePath(QStringLiteral("notes.txt")));
        QVERIFY(notes.open(QIODevice::WriteOnly));
        notes.close();
        added.clear();
        library.addFiles(made.id, {QUrl::fromLocalFile(elsewhere.filePath(QStringLiteral("Dawn.wav"))),
                                   QUrl::fromLocalFile(elsewhere.filePath(QStringLiteral("Album"))),
                                   QUrl::fromLocalFile(elsewhere.filePath(QStringLiteral("notes.txt")))});
        QVERIFY(added.wait(5000));
        QCOMPARE(added.first().at(1).toInt(), 3);
        QVERIFY(added.first().at(2).toString().contains(QStringLiteral("notes.txt")));
        QCOMPARE(namesOf(library.songsOf(made.id)), (QStringList {"Avalon", "Dawn", "Echo", "Foxtrot"}));
        // its lyrics went with it
        const Song dawn = library.songsOf(made.id).value(1);
        QVERIFY(QFileInfo::exists(QFileInfo(dawn.localPath()).dir().filePath(QStringLiteral("Dawn.lrc"))));

        // the same file again is not copied again, and two asked for at once
        // land in the order asked
        added.clear();
        QCOMPARE(library.addSongs(made.id, {songWithUri(library, uris[0])}), 1);
        QCOMPARE(library.addSongs(made.id, {songWithUri(library, uris[1])}), 1);
        QTRY_COMPARE(added.count(), 2);
        QList<Song> songs = library.songsOf(made.id);
        QCOMPARE(namesOf(songs), (QStringList {"Avalon", "Dawn", "Echo", "Foxtrot", "Avalon", "Bluebird"}));
        QCOMPARE(songs[0].uri, songs[4].uri);
        // each its own occurrence, as a spotify playlist's songs are
        QVERIFY(songs[0].instanceId != songs[4].instanceId);

        // the originals moved and deleted: the playlist is whole
        QVERIFY(QFile::remove(elsewhere.filePath(QStringLiteral("Dawn.wav"))));
        QVERIFY(QFile::rename(QUrl(uris[0]).toLocalFile(), elsewhere.filePath(QStringLiteral("moved.wav"))));
        QSignalSpy scanned(&library, &LocalLibrary::scanned);
        library.rescan();
        QVERIFY(scanned.wait(5000));
        QCOMPARE(namesOf(library.songsOf(made.id)),
                 (QStringList {"Avalon", "Dawn", "Echo", "Foxtrot", "Avalon", "Bluebird"}));

        QStringList held;
        for (const Song &song : library.songsOf(made.id)) {
            held.append(song.uri);
        }
        library.reorder(made.id, {held[3], held[0], held[1], held[2], held[4], held[5]});
        QCOMPARE(namesOf(library.songsOf(made.id)),
                 (QStringList {"Foxtrot", "Avalon", "Dawn", "Echo", "Avalon", "Bluebird"}));
        // both of a copy go, and the copy with them: nothing holds it now
        QCOMPARE(library.removeSong(made.id, held[0]), 2);
        QCOMPARE(namesOf(library.songsOf(made.id)), (QStringList {"Foxtrot", "Dawn", "Echo", "Bluebird"}));
        QVERIFY(!QFileInfo::exists(QUrl(held[0]).toLocalFile()));

        // kept: another library made from the same place has it at once
        {
            LocalLibrary again(&settings, nullptr, storage.path());
            QCOMPARE(again.playlists()->count(), 1);
            QCOMPARE(namesOf(again.songsOf(made.id)), (QStringList {"Foxtrot", "Dawn", "Echo", "Bluebird"}));
            QCOMPARE(again.playlist(made.id).description, QStringLiteral("for the road"));
            QSignalSpy againScanned(&again, &LocalLibrary::scanned);
            QVERIFY(againScanned.wait(5000));
            QCOMPARE(namesOf(again.songsOf(made.id)), (QStringList {"Foxtrot", "Dawn", "Echo", "Bluebird"}));
        }

        // a new cover takes the old one's place, under a new name
        const QString oldCover = library.playlist(made.id).artworkUrl.toLocalFile();
        QVERIFY(library.updatePlaylist(made.id, QStringLiteral("Late Drive"), {}, QByteArray("another cover")));
        const Playlist updated = library.playlist(made.id);
        QCOMPARE(updated.name, QStringLiteral("Late Drive"));
        QVERIFY(updated.description.isEmpty());
        QVERIFY(updated.artworkUrl.toLocalFile() != oldCover);
        QVERIFY(!QFileInfo::exists(oldCover));
        QVERIFY(QFileInfo::exists(updated.artworkUrl.toLocalFile()));
        // and no cover leaves it alone
        QVERIFY(library.updatePlaylist(made.id, QStringLiteral("Late Drive"), {}, {}));
        QCOMPARE(library.playlist(made.id).artworkUrl, updated.artworkUrl);

        // deleted, its copies go with it
        const QString copy = library.songsOf(made.id).value(0).localPath();
        QVERIFY(QFileInfo::exists(copy));
        QVERIFY(library.deletePlaylist(made.id));
        QCOMPARE(library.playlists()->count(), 0);
        QVERIFY(!QFileInfo::exists(updated.artworkUrl.toLocalFile()));
        QVERIFY(!QFileInfo::exists(copy));
        LocalLibrary afterwards(&settings, nullptr, storage.path());
        QCOMPARE(afterwards.playlists()->count(), 0);
        QSignalSpy afterwardsScanned(&afterwards, &LocalLibrary::scanned);
        QVERIFY(afterwardsScanned.wait(5000));
    }

    /// a playlist kept before playlists held copies takes copies of the
    /// files it names, each in its place
    void playlistsFromBeforeTakeCopiesOfTheirTracks()
    {
        QTemporaryDir music;
        QTemporaryDir storage;
        Settings settings(storage.filePath(QStringLiteral("swiftify.conf")));
        QStringList uris;
        {
            LocalLibrary library(&settings, nullptr, storage.path());
            uris = addThreeSongs(library, music);
        }
        QCOMPARE(uris.size(), 3);
        QFile kept(storage.filePath(QStringLiteral("local-playlists.json")));
        QVERIFY(kept.open(QIODevice::WriteOnly));
        kept.write(QJsonDocument(QJsonObject {
                                     {QStringLiteral("version"), 1},
                                     {QStringLiteral("playlists"),
                                      QJsonArray {QJsonObject {{QStringLiteral("id"), QStringLiteral("local:old")},
                                                               {QStringLiteral("name"), QStringLiteral("Old")},
                                                               {QStringLiteral("songs"),
                                                                QJsonArray {uris[2], uris[0]}}}}},
                                 })
                       .toJson());
        kept.close();

        LocalLibrary library(&settings, nullptr, storage.path());
        QTRY_VERIFY(!library.isCopying() && library.songsOf(QStringLiteral("local:old")).size() == 2
                    && !library.songsOf(QStringLiteral("local:old")).value(0).localPath().startsWith(music.path()));
        const QList<Song> songs = library.songsOf(QStringLiteral("local:old"));
        QCOMPARE(namesOf(songs), (QStringList {"Comet", "Avalon"}));
        for (const Song &song : songs) {
            QVERIFY(!uris.contains(song.uri));
        }
        // the search at launch is done before the folders go
        QTRY_VERIFY(!library.isScanning());
    }

    void aListThatCannotBeReadLosesNothing_data()
    {
        QTest::addColumn<QByteArray>("unreadable");
        QTest::newRow("corrupt") << QByteArray("{\"version\": 1, \"playlists\": [");
        QTest::newRow("newer") << QJsonDocument(QJsonObject {{QStringLiteral("version"), 2},
                                                             {QStringLiteral("playlists"), QJsonArray {}}})
                                      .toJson();
    }

    /// a list broken, or kept by a newer app, is left as it is, and the
    /// copies it names with it, until it can be read again
    void aListThatCannotBeReadLosesNothing()
    {
        QFETCH(QByteArray, unreadable);
        QTemporaryDir music;
        QTemporaryDir storage;
        Settings settings(storage.filePath(QStringLiteral("swiftify.conf")));
        const QString listPath = storage.filePath(QStringLiteral("local-playlists.json"));
        QString id;
        QString copy;
        {
            LocalLibrary library(&settings, nullptr, storage.path());
            const QStringList uris = addThreeSongs(library, music);
            QCOMPARE(uris.size(), 3);
            QSignalSpy added(&library, &LocalLibrary::tracksAdded);
            id = library.createPlaylist(QStringLiteral("Kept"), {}, {}, {songWithUri(library, uris[0])}).id;
            QVERIFY(added.wait(5000));
            copy = library.songsOf(id).value(0).localPath();
            QTRY_VERIFY(!library.isCopying() && !library.isScanning());
        }
        QVERIFY(QFileInfo::exists(copy));
        QFile list(listPath);
        QVERIFY(list.open(QIODevice::ReadOnly));
        const QByteArray readable = list.readAll();
        list.close();
        QVERIFY(list.open(QIODevice::WriteOnly | QIODevice::Truncate));
        list.write(unreadable);
        list.close();
        const auto listNow = [&] {
            QFile file(listPath);
            return file.open(QIODevice::ReadOnly) ? file.readAll() : QByteArray();
        };

        {
            LocalLibrary library(&settings, nullptr, storage.path());
            QCOMPARE(library.playlists()->count(), 0);
            QTRY_VERIFY(!library.isScanning());
            // the copy stays, and the list is not written over, not even by
            // a playlist made now
            QVERIFY(QFileInfo::exists(copy));
            QVERIFY(library.createPlaylist(QStringLiteral("Meanwhile"), {}, {}, {}).isValid());
            QCOMPARE(listNow(), unreadable);
        }
        QVERIFY(QFileInfo::exists(copy));
        QCOMPARE(listNow(), unreadable);
        // and kept aside besides
        QFile aside(listPath + QStringLiteral(".unreadable"));
        QVERIFY(aside.open(QIODevice::ReadOnly));
        QCOMPARE(aside.readAll(), unreadable);

        // readable again, the playlist is whole
        QVERIFY(list.open(QIODevice::WriteOnly | QIODevice::Truncate));
        list.write(readable);
        list.close();
        LocalLibrary library(&settings, nullptr, storage.path());
        QCOMPARE(library.playlists()->count(), 1);
        QTRY_COMPARE(library.songsOf(id).value(0).localPath(), copy);
        QTRY_VERIFY(!library.isScanning());
        QVERIFY(QFileInfo::exists(copy));
    }

    void aPlaylistMadeHereOpensAndChangesWithoutSpotify()
    {
        QTemporaryDir music;
        QTemporaryDir storage;
        Settings settings(storage.filePath(QStringLiteral("swiftify.conf")));
        ErrorCenter errors {nullptr};
        MemoryCredentialStore credentials;
        QNetworkAccessManager network;
        testing::FakeCore core;
        SpotifySession session(&core, &credentials, &network, &errors);
        LibraryStore store(&session, &settings, &errors);
        LocalLibrary library(&settings, nullptr, storage.path());
        store.attachLocalFiles(&library);
        const QStringList uris = addThreeSongs(library, music);
        QCOMPARE(uris.size(), 3);

        // made from a song's menu: it opens, holding that song
        QSignalSpy saved(&store, &LibraryStore::playlistSaveFinished);
        store.saveLocalPlaylist(true, QStringLiteral("Mine"), {}, {}, QVariant::fromValue(songWithUri(library, uris[0])));
        QCOMPARE(saved.count(), 1);
        QCOMPARE(saved.first().first().toBool(), true);
        QCOMPARE(store.page(), LibraryStore::Page::Playlist);
        const Playlist mine = store.selectedPlaylist();
        QVERIFY(mine.isLocal());
        QCOMPARE(mine.name, QStringLiteral("Mine"));
        QVERIFY(store.isSelectedPlaylistEditable());
        QVERIFY(store.canReorderPlaylist());
        QVERIFY(!store.isLoadingSongs());
        // once copied in
        QTRY_COMPARE(namesOf(store.playlistSongs()->songs()), (QStringList {"Avalon"}));

        // with nobody signed in to spotify
        store.addToPlaylist(songWithUri(library, uris[1]), mine);
        store.addToPlaylist(songWithUri(library, uris[2]), mine);
        QTRY_COMPARE(namesOf(store.playlistSongs()->songs()), (QStringList {"Avalon", "Bluebird", "Comet"}));
        QCOMPARE(store.selectedPlaylist().songCount, 3);
        Song fromSpotify;
        fromSpotify.uri = QStringLiteral("spotify:track:4uLU6hMCjMI75M1A2tKUQC");
        store.addToPlaylist(fromSpotify, mine);
        QVERIFY(errors.message().contains(QStringLiteral("Only music files")));
        QCOMPARE(store.playlistSongs()->count(), 3);

        // a drag moves the rows where they are, and the order is kept
        const quint64 avalon = store.playlistSongs()->songs().at(0).instanceId;
        store.moveSongs(0, 1, 3);
        QCOMPARE(namesOf(store.playlistSongs()->songs()), (QStringList {"Bluebird", "Comet", "Avalon"}));
        QCOMPARE(store.playlistSongs()->songs().at(2).instanceId, avalon);
        QCOMPARE(namesOf(library.songsOf(mine.id)), (QStringList {"Bluebird", "Comet", "Avalon"}));

        // the row's own song: the playlist's copy
        store.removeFromSelectedPlaylist(store.playlistSongs()->songs().at(0));
        QCOMPARE(namesOf(store.playlistSongs()->songs()), (QStringList {"Comet", "Avalon"}));
        // the occurrences left are the ones that were shown
        QCOMPARE(store.playlistSongs()->songs().at(1).instanceId, avalon);

        store.saveLocalPlaylist(false, QStringLiteral("Still Mine"), QStringLiteral("two left"), {}, QVariant());
        QCOMPARE(saved.count(), 2);
        QCOMPARE(store.selectedPlaylist().name, QStringLiteral("Still Mine"));

        // pinned, it shows with the pinned spotify playlists
        store.togglePinned(store.selectedPlaylist());
        QCOMPARE(store.pinnedPlaylists()->count(), 1);

        // away and back again
        store.showLocalFiles();
        store.showLocalTracks();
        QCOMPARE(store.page(), LibraryStore::Page::LocalTracks);
        store.goBack();
        QCOMPARE(store.page(), LibraryStore::Page::LocalFiles);
        store.goBack();
        QCOMPARE(store.selectedPlaylistId(), mine.id);
        store.showLocalFiles();
        store.selectPlaylistById(mine.id);
        QCOMPARE(store.selectedPlaylistId(), mine.id);
        QCOMPARE(store.playlistSongs()->count(), 2);

        QSignalSpy deleted(&store, &LibraryStore::playlistDeleted);
        store.deletePlaylist(store.selectedPlaylist());
        QCOMPARE(deleted.count(), 1);
        QCOMPARE(store.page(), LibraryStore::Page::LocalFiles);
        QCOMPARE(store.pinnedPlaylists()->count(), 0);
        QCOMPARE(library.playlists()->count(), 0);
    }

    void youtubePlaylistEditsWaitForAcknowledgementAndTargetOneOccurrence()
    {
        QTemporaryDir storage;
        Settings settings(storage.filePath(QStringLiteral("swiftify.conf")));
        ErrorCenter errors {nullptr};
        QNetworkAccessManager network;
        testing::FakeCore core;
        SpotifySession session(&core, nullptr, &network, &errors, nullptr, false);
        LibraryStore store(&session, &settings, &errors, nullptr, true);
        const auto payload = [](const auto &call) {
            return QJsonDocument::fromJson(call->argument.toUtf8()).object();
        };
        const auto request = [&](QLatin1StringView operation) -> std::shared_ptr<testing::PendingCall> {
            for (qsizetype i = 0; i < core.pending.size(); ++i) {
                const auto &call = core.pending.at(i);
                if (call->name == QLatin1StringView("youtubeRequest")
                    && payload(call).value(QStringLiteral("operation")).toString() == operation) {
                    return core.pending.takeAt(i);
                }
            }
            return {};
        };

        store.setYoutubeSignedIn(true);
        auto list = request(QLatin1StringView("playlists"));
        QVERIFY(list);
        list->succeed(QStringLiteral(R"({"items":[
            {"id":"PLsample","name":"Owned","owned":true},
            {"id":"PLother","name":"Saved","owned":false}]})"));
        QTRY_COMPARE(store.playlists()->count(), 2);
        QVERIFY(store.canEditPlaylist(store.playlists()->at(0)));
        QVERIFY(!store.canEditPlaylist(store.playlists()->at(1)));

        store.selectPlaylist(store.playlists()->at(0));
        auto page = request(QLatin1StringView("playlist"));
        QVERIFY(page);
        page->succeed(QStringLiteral(R"({"owned":true,"privacy":"UNLISTED","completePlaylistOrder":true,"items":[
            {"name":"Repeated","uri":"youtube:track:NPdgPZ0u3zQ","playlistItemId":"first"},
            {"name":"Repeated","uri":"youtube:track:NPdgPZ0u3zQ","playlistItemId":"second"}]})"));
        QTRY_COMPARE(store.playlistSongs()->count(), 2);
        QVERIFY(store.canReorderPlaylist());
        QCOMPARE(store.selectedPlaylist().youtubePrivacy, QStringLiteral("UNLISTED"));

        const Song second = store.playlistSongs()->at(1);
        store.removeFromSelectedPlaylist(second);
        auto remove = request(QLatin1StringView("playlistRemove"));
        QVERIFY(remove);
        QCOMPARE(payload(remove).value(QStringLiteral("occurrence")).toString(), QStringLiteral("second"));
        QCOMPARE(store.playlistSongs()->count(), 2);
        remove->fail(QStringLiteral("Synthetic rejection"));
        QTRY_VERIFY(store.canReorderPlaylist());
        QCOMPARE(store.playlistSongs()->count(), 2);

        store.moveSongs(0, 1, 2);
        auto move = request(QLatin1StringView("playlistMove"));
        QVERIFY(move);
        QCOMPARE(payload(move).value(QStringLiteral("occurrence")).toString(), QStringLiteral("first"));
        QVERIFY(!payload(move).contains(QStringLiteral("before")));
        move->succeed(QStringLiteral(R"({"updated":true})"));
        page.reset();
        QTRY_VERIFY(page || (page = request(QLatin1StringView("playlist"))));
        QVERIFY(!store.canReorderPlaylist());
        page->succeed(QStringLiteral(R"({"owned":true,"completePlaylistOrder":true,"items":[
            {"name":"Repeated","uri":"youtube:track:NPdgPZ0u3zQ","playlistItemId":"second"},
            {"name":"Repeated","uri":"youtube:track:NPdgPZ0u3zQ","playlistItemId":"first"}]})"));
        QTRY_COMPARE(store.playlistSongs()->at(0).playlistItemId, QStringLiteral("second"));

        const Playlist target = store.selectedPlaylist();
        store.saveYoutubePlaylist(false, target, QStringLiteral("Renamed"), {}, QStringLiteral("UNLISTED"));
        auto update = request(QLatin1StringView("playlistUpdate"));
        QVERIFY(update);
        QVERIFY(!payload(update).contains(QStringLiteral("privacy")));
        QCOMPARE(store.selectedPlaylist().name, target.name);
        update->succeed(QStringLiteral(R"({"updated":true})"));
        QTRY_COMPARE(store.selectedPlaylist().name, QStringLiteral("Renamed"));
        QCOMPARE(store.selectedPlaylist().youtubePrivacy, QStringLiteral("UNLISTED"));
        store.saveYoutubePlaylist(true, {}, QStringLiteral("Created in service"), {}, QStringLiteral("PRIVATE"));
        auto create = request(QLatin1StringView("playlistCreate"));
        QVERIFY(create);
        create->fail(QStringLiteral("Synthetic missing acknowledgement"));
        list.reset();
        QTRY_VERIFY(list || (list = request(QLatin1StringView("playlists"))));
        QVERIFY(store.isSavingPlaylist());
        QVERIFY(!request(QLatin1StringView("playlistCreate")));
        list->succeed(QStringLiteral(R"({"items":[
            {"id":"PLcreated","name":"Created in service","owned":true}]})"));
        QTRY_VERIFY(!store.isSavingPlaylist());
        QCOMPARE(store.playlists()->at(0).id, QStringLiteral("PLcreated"));

        // an unacknowledged delete is decided by one read of the library, never resent
        QSignalSpy deleted(&store, &LibraryStore::playlistDeleted);
        store.deletePlaylist(store.playlists()->at(0));
        auto erase = request(QLatin1StringView("playlistDelete"));
        QVERIFY(erase);
        erase->fail(QStringLiteral("Synthetic missing acknowledgement"));
        list.reset();
        QTRY_VERIFY(list || (list = request(QLatin1StringView("playlists"))));
        list->succeed(QStringLiteral(R"({"items":[{"id":"PLcreated","name":"Created in service","owned":true}]})"));
        QTRY_VERIFY(!request(QLatin1StringView("playlistDelete")) && !store.isSavingPlaylist());
        QTest::qWait(50);
        QCOMPARE(deleted.count(), 0);
        QCOMPARE(store.playlists()->count(), 1);
        QVERIFY(!errors.message().isEmpty());
        store.deletePlaylist(store.playlists()->at(0));
        erase = request(QLatin1StringView("playlistDelete"));
        QVERIFY(erase);
        erase->fail(QStringLiteral("Synthetic missing acknowledgement"));
        list.reset();
        QTRY_VERIFY(list || (list = request(QLatin1StringView("playlists"))));
        list->succeed(QStringLiteral(R"({"items":[]})"));
        QTRY_COMPARE(deleted.count(), 1);
        QCOMPARE(store.playlists()->count(), 0);
        QVERIFY(errors.message().isEmpty());
        core.reset();
    }

    void loggingOutStopsWaitingForPlaylistPages()
    {
        // signing out cancels a paged playlist load. Nothing may stay marked
        // as loading, or the next account's playlist could not be reordered
        QTemporaryDir storage;
        Settings settings(storage.filePath(QStringLiteral("swiftify.conf")));
        ErrorCenter errors {nullptr};
        QNetworkAccessManager network;
        testing::FakeCore core;
        SpotifySession session(&core, nullptr, &network, &errors, nullptr, false);
        LibraryStore store(&session, &settings, &errors, nullptr, true);
        Playlist playlist;
        playlist.id = QStringLiteral("PLfirst");
        playlist.uri = QStringLiteral("youtube:playlist:PLfirst");
        store.selectPlaylist(playlist);
        const auto request = core.take(QStringLiteral("youtubeRequest"));
        QVERIFY(request);
        request->succeed(QStringLiteral(R"({"continuation":"second-page","items":[
            {"name":"One","uri":"youtube:track:NPdgPZ0u3zQ","playlistItemId":"first","durationMs":1000}]})"));
        QTRY_VERIFY(store.playlistPagesLoading());

        QSignalSpy loading(&store, &LibraryStore::loadingChanged);
        emit session.loggedOut();
        QVERIFY(!store.playlistPagesLoading());
        QVERIFY(loading.count() > 0);
    }

    void removingWhatIsNotListedReportsNothing()
    {
        SongListModel model;
        Song first;
        first.name = QStringLiteral("Avalon");
        first.uri = QStringLiteral("youtube:track:NPdgPZ0u3zQ");
        first.durationMs = 1000;
        Song second = first;
        second.name = QStringLiteral("Bluebird");
        second.uri = QStringLiteral("youtube:track:Pk9vPMurHVo");
        second.durationMs = 2000;
        model.setSongs({first, second});
        QSignalSpy counts(&model, &SongListModel::countChanged);
        model.removeAll([](const Song &song) { return song.uri == QLatin1StringView("youtube:track:dQw4w9WgXcQ"); });
        QCOMPARE(counts.count(), 0);
        QCOMPARE(model.count(), 2);
        model.removeAll([&](const Song &song) { return song.uri == first.uri; });
        QCOMPARE(counts.count(), 1);
        QCOMPARE(model.count(), 1);
        QCOMPARE(model.totalDurationMs(), 2000);
    }

    void savedSongsFilterFollowsTheShownCollection()
    {
        QTemporaryDir storage;
        Settings settings(storage.filePath(QStringLiteral("swiftify.conf")));
        ErrorCenter errors {nullptr};
        QNetworkAccessManager network;
        testing::FakeCore core;
        SpotifySession session(&core, nullptr, &network, &errors, nullptr, false);
        LibraryStore store(&session, &settings, &errors, nullptr, true);
        const auto request = [&](QLatin1StringView operation) -> std::shared_ptr<testing::PendingCall> {
            for (qsizetype i = 0; i < core.pending.size(); ++i) {
                const auto &call = core.pending.at(i);
                if (call->name == QLatin1StringView("youtubeRequest")
                    && QJsonDocument::fromJson(call->argument.toUtf8()).object().value(QStringLiteral("operation")).toString()
                        == operation) {
                    return core.pending.takeAt(i);
                }
            }
            return {};
        };
        const QString avalon = QStringLiteral(
            R"({"name":"Avalon","artists":"Roxy Music","albumName":"Avalon","uri":"youtube:track:NPdgPZ0u3zQ","liked":true,"durationMs":1000})");
        const QString bluebird = QStringLiteral(
            R"({"name":"Bluebird","artists":"Wings","albumName":"Band on the Run","uri":"youtube:track:Pk9vPMurHVo","liked":true,"durationMs":2000})");
        const QString comet = QStringLiteral(
            R"({"name":"Comet","artists":"Roxy Tribute","albumName":"Covers","uri":"youtube:track:dQw4w9WgXcQ","liked":true,"durationMs":3000})");

        store.setYoutubeSignedIn(true);
        store.showLikedSongs();
        auto liked = request(QLatin1StringView("liked"));
        QVERIFY(liked);
        liked->succeed(QStringLiteral(R"({"items":[%1,%2]})").arg(avalon, bluebird));
        QTRY_COMPARE(store.likedSongs()->count(), 2);
        QTRY_VERIFY(!store.isLoadingSavedSongs());
        // without a filter, the list itself shows: nothing is copied
        QCOMPARE(store.displayedSavedSongs(), store.likedSongs());

        QSignalSpy shown(&store, &LibraryStore::displayedSavedSongsChanged);
        QSignalSpy filter(&store, &LibraryStore::savedSongsFilterChanged);
        store.setSavedSongsFilterQuery(QStringLiteral("  band "));
        QCOMPARE(filter.count(), 1);
        QCOMPARE(shown.count(), 1);
        QVERIFY(store.displayedSavedSongs() != store.likedSongs());
        QCOMPARE(namesOf(store.displayedSavedSongs()->songs()), (QStringList {"Bluebird"}));
        QCOMPARE(store.displayedSavedSongs()->totalDurationMs(), 2000);
        // the whole list is left as it is
        QCOMPARE(store.likedSongs()->count(), 2);
        store.setSavedSongsFilterQuery(QStringLiteral("ROXY"));
        QCOMPARE(shown.count(), 1);
        QCOMPARE(namesOf(store.displayedSavedSongs()->songs()), (QStringList {"Avalon"}));

        // a list fetched again is filtered again
        store.refreshYoutubeCollection();
        auto again = request(QLatin1StringView("liked"));
        QVERIFY(again);
        again->succeed(QStringLiteral(R"({"items":[%1,%2,%3]})").arg(avalon, bluebird, comet));
        QTRY_COMPARE(store.likedSongs()->count(), 3);
        QTRY_COMPARE(namesOf(store.displayedSavedSongs()->songs()), (QStringList {"Avalon", "Comet"}));

        // the list opened afresh shows whole, the filter gone
        store.showPlaylists();
        store.showLikedSongs();
        QVERIFY(store.savedSongsFilterQuery().isEmpty());
        QCOMPARE(store.displayedSavedSongs(), store.likedSongs());
        QCOMPARE(store.displayedSavedSongs()->count(), 3);
        QCOMPARE(shown.count(), 2);

        // the saved list filters its own songs, not the liked ones
        store.setSavedSongsFilterQuery(QStringLiteral("Avalon"));
        store.showSavedSongs();
        QVERIFY(store.savedSongsFilterQuery().isEmpty());
        QVERIFY(!store.likedView());
        auto library = request(QLatin1StringView("library"));
        QVERIFY(library);
        library->succeed(QStringLiteral(R"({"items":[%1]})").arg(comet));
        QTRY_COMPARE(store.savedSongs()->count(), 1);
        QCOMPARE(store.displayedSavedSongs(), store.savedSongs());
        store.setSavedSongsFilterQuery(QStringLiteral("Avalon"));
        QCOMPARE(store.displayedSavedSongs()->count(), 0);
        store.setSavedSongsFilterQuery(QStringLiteral("covers"));
        QCOMPARE(namesOf(store.displayedSavedSongs()->songs()), (QStringList {"Comet"}));

        // signing out forgets the filter with the account's songs
        store.setYoutubeSignedIn(false);
        QVERIFY(store.savedSongsFilterQuery().isEmpty());
        QCOMPARE(store.displayedSavedSongs()->count(), 0);
    }

    void youtubePlaylistRefreshKeepsConfirmedRowsAndCancelsOldPages()
    {
        QTemporaryDir storage;
        Settings settings(storage.filePath(QStringLiteral("swiftify.conf")));
        ErrorCenter errors {nullptr};
        QNetworkAccessManager network;
        testing::FakeCore core;
        SpotifySession session(&core, nullptr, &network, &errors, nullptr, false);
        LibraryStore store(&session, &settings, &errors, nullptr, true);
        Playlist playlist;
        playlist.id = QStringLiteral("PLfirst");
        playlist.uri = QStringLiteral("youtube:playlist:PLfirst");
        const QString first = QStringLiteral(R"({"continuation":"second-page","items":[
            {"name":"One","uri":"youtube:track:NPdgPZ0u3zQ","playlistItemId":"first","durationMs":1000}]})");
        const QString second = QStringLiteral(R"({"items":[
            {"name":"Two","uri":"youtube:track:Pk9vPMurHVo","playlistItemId":"second","durationMs":2000}]})");
        const QString empty = QStringLiteral(R"({"items":[]})");
        const auto nextRequest = [&] { return core.take(QStringLiteral("youtubeRequest")); };
        const auto finishRequest = [&](const QString &payload) {
            const auto request = nextRequest();
            if (!request) return false;
            request->succeed(payload);
            return true;
        };

        store.selectPlaylist(playlist);
        QVERIFY(finishRequest(first));
        QTRY_COMPARE(store.playlistSongs()->count(), 1);
        QCOMPARE(store.displayedPlaylistSongs(), store.playlistSongs());
        QCOMPARE(store.playlistSongs()->totalDurationMs(), 1000);
        QVERIFY(store.playlistPagesLoading());
        store.setPlaylistFilterQuery(QStringLiteral("Two"));
        QCOMPARE(store.displayedPlaylistSongs()->count(), 0);
        QVERIFY(finishRequest(second));
        QTRY_COMPARE(store.playlistSongs()->count(), 2);
        QCOMPARE(store.displayedPlaylistSongs()->count(), 1);
        QCOMPARE(store.displayedPlaylistSongs()->totalDurationMs(), 2000);
        QCOMPARE(store.playlistSongs()->totalDurationMs(), 3000);
        QTRY_VERIFY(!store.playlistPagesLoading());
        const quint64 firstInstance = store.playlistSongs()->at(0).instanceId;

        store.showPlaylists();
        QCOMPARE(store.playlistSongs()->count(), 0);
        QCOMPARE(store.displayedPlaylistSongs()->count(), 0);
        store.goBack();
        QCOMPARE(store.displayedPlaylistSongs(), store.playlistSongs());
        QCOMPARE(store.playlistSongs()->count(), 2);
        QSignalSpy resets(store.playlistSongs(), &SongListModel::modelReset);
        QSignalSpy removals(store.playlistSongs(), &SongListModel::rowsRemoved);
        QVERIFY(finishRequest(first));
        QTRY_VERIFY(store.playlistPagesLoading());
        QCOMPARE(store.playlistSongs()->count(), 2);
        QCOMPARE(store.playlistSongs()->at(0).instanceId, firstInstance);
        QCOMPARE(resets.count(), 0);
        QVERIFY(finishRequest(empty));
        QTRY_VERIFY(!store.playlistPagesLoading());
        QCOMPARE(store.playlistSongs()->count(), 1);
        QCOMPARE(store.playlistSongs()->totalDurationMs(), 1000);
        QCOMPARE(removals.count(), 1);
        QCOMPARE(resets.count(), 0);

        store.selectPlaylist(playlist);
        QVERIFY(finishRequest(first));
        QTRY_VERIFY(store.playlistPagesLoading());
        const auto obsoleteContinuation = nextRequest();
        QVERIFY(obsoleteContinuation);
        Playlist other = playlist;
        other.id = QStringLiteral("PLother");
        other.uri = QStringLiteral("youtube:playlist:PLother");
        store.selectPlaylist(other);
        QVERIFY(!store.playlistPagesLoading());
        QVERIFY(finishRequest(first));
        QTRY_VERIFY(store.playlistPagesLoading());
        const auto currentContinuation = nextRequest();
        QVERIFY(currentContinuation);
        obsoleteContinuation->succeed(second);
        QCoreApplication::processEvents();
        QVERIFY(store.playlistPagesLoading());
        QCOMPARE(store.playlistSongs()->count(), 1);
        currentContinuation->succeed(second);
        QTRY_VERIFY(!store.playlistPagesLoading());
        QCOMPARE(store.playlistSongs()->count(), 2);
        core.reset();
    }

    void youtubeCollectionsSavesAndLongPlaylists()
    {
        QTemporaryDir storage;
        Settings settings(storage.filePath(QStringLiteral("swiftify.conf")));
        ErrorCenter errors {nullptr};
        QNetworkAccessManager network;
        testing::FakeCore core;
        SpotifySession session(&core, nullptr, &network, &errors, nullptr, false);
        LibraryStore store(&session, &settings, &errors, nullptr, true);
        const auto payload = [](const auto &call) {
            return QJsonDocument::fromJson(call->argument.toUtf8()).object();
        };
        const auto request = [&](QLatin1StringView operation) -> std::shared_ptr<testing::PendingCall> {
            for (qsizetype i = 0; i < core.pending.size(); ++i) {
                const auto &call = core.pending.at(i);
                if (call->name == QLatin1StringView("youtubeRequest")
                    && payload(call).value(QStringLiteral("operation")).toString() == operation) {
                    return core.pending.takeAt(i);
                }
            }
            return {};
        };

        store.setYoutubeSignedIn(true);
        auto account = request(QLatin1StringView("account"));
        QVERIFY(account);
        account->succeed(QStringLiteral(R"({"name":"Listener","handle":"@listener","photoURL":null})"));
        QTRY_COMPARE(store.profileName(), QStringLiteral("Listener"));
        QCOMPARE(store.accountHandle(), QStringLiteral("@listener"));
        auto list = request(QLatin1StringView("playlists"));
        QVERIFY(list);
        list->succeed(QStringLiteral(R"({"items":[
            {"id":"PLsaved","name":"Shared","owned":false},
            {"id":"PLmine","name":"Mine","owned":true}]})"));
        QTRY_COMPARE(store.playlists()->count(), 2);
        store.setCollectionSort(1);
        QCOMPARE(store.displayedPlaylists()->at(0).name, QStringLiteral("Mine"));
        store.setCollectionFilter(QStringLiteral("shar"));
        QCOMPARE(store.displayedPlaylists()->count(), 1);
        store.setCollectionFilter({});
        store.setCollectionSort(0);

        // a long playlist shows its first page at once, and the rest follow
        store.selectPlaylist(store.playlists()->at(0));
        QVERIFY(store.canSaveSelectedPlaylist());
        QVERIFY(store.selectedPlaylistSaved());
        auto page = request(QLatin1StringView("playlist"));
        QVERIFY(page);
        page->succeed(QStringLiteral(R"({"owned":false,"completePlaylistOrder":true,"continuation":"next-page","items":[
            {"name":"One","uri":"youtube:track:NPdgPZ0u3zQ"}]})"));
        QTRY_COMPARE(store.playlistSongs()->count(), 1);
        QVERIFY(store.playlistPagesLoading());
        page.reset();
        QTRY_VERIFY(page || (page = request(QLatin1StringView("playlist"))));
        QCOMPARE(payload(page).value(QStringLiteral("continuation")).toString(), QStringLiteral("next-page"));
        page->succeed(QStringLiteral(R"({"completePlaylistOrder":true,"items":[
            {"name":"Two","uri":"youtube:track:Pk9vPMurHVo"}]})"));
        QTRY_VERIFY(!store.playlistPagesLoading());
        QCOMPARE(store.playlistSongs()->count(), 2);
        QCOMPARE(store.selectedPlaylist().songCount, 2);

        // removing someone else's playlist from the library reads the list again
        store.toggleSelectedPlaylistSaved();
        auto unsave = request(QLatin1StringView("playlistUnsave"));
        QVERIFY(unsave);
        QCOMPARE(payload(unsave).value(QStringLiteral("id")).toString(), QStringLiteral("PLsaved"));
        QVERIFY(store.collectionBusy());
        unsave->succeed(QStringLiteral(R"({"saved":false,"confirmed":null})"));
        list.reset();
        QTRY_VERIFY(list || (list = request(QLatin1StringView("playlists"))));
        QVERIFY(!store.collectionBusy());
        list->succeed(QStringLiteral(R"({"items":[{"id":"PLmine","name":"Mine","owned":true}]})"));
        QTRY_VERIFY(!store.selectedPlaylistSaved());

        // an album's library state, kind and year come with the album
        Album album;
        album.id = QStringLiteral("MPREb_sample");
        album.name = QStringLiteral("Sample");
        store.selectAlbum(album);
        QVERIFY(!store.currentAlbumSaveKnown());
        auto albumPage = request(QLatin1StringView("album"));
        QVERIFY(albumPage);
        albumPage->succeed(QStringLiteral(R"({"saved":false,"category":"single","year":"2020","items":[]})"));
        QTRY_VERIFY(store.currentAlbumSaveKnown());
        QVERIFY(!store.currentAlbumSaved());
        QCOMPARE(store.currentAlbumFacts(), QStringLiteral("Single  •  2020"));
        store.toggleCurrentAlbumSaved();
        auto save = request(QLatin1StringView("albumSave"));
        QVERIFY(save);
        save->succeed(QStringLiteral(R"({"saved":true,"confirmed":true})"));
        QTRY_VERIFY(store.currentAlbumSaved());
        QVERIFY(request(QLatin1StringView("libraryAlbums")));
        // accepted but not shown by a fresh read: the old state stays, and says so
        store.toggleCurrentAlbumSaved();
        auto unsaveAlbum = request(QLatin1StringView("albumUnsave"));
        QVERIFY(unsaveAlbum);
        unsaveAlbum->succeed(QStringLiteral(R"({"saved":false,"confirmed":false})"));
        QTRY_VERIFY(!store.collectionBusy());
        QVERIFY(store.currentAlbumSaved());
        QVERIFY(!errors.message().isEmpty());

        // an artist: subscription, every song and every release
        Artist artist;
        artist.id = QStringLiteral("UCsample");
        artist.name = QStringLiteral("Artist");
        store.selectArtist(artist);
        auto artistPage = request(QLatin1StringView("artist"));
        QVERIFY(artistPage);
        artistPage->succeed(QStringLiteral(R"({"subscribed":false,"subscribers":"1.2M","songsPlaylistID":"VLOLAKsongs",
            "albumsParams":"albums-params","items":[],"albums":[{"id":"MPREb_one","name":"One"}]})"));
        QTRY_VERIFY(store.currentArtistSubscribeKnown());
        QCOMPARE(store.currentArtistSubscribers(), QStringLiteral("1.2M"));
        QVERIFY(store.currentArtistHasAllSongs());
        QVERIFY(store.currentArtistHasMoreReleases());
        store.loadAllArtistReleases();
        auto releases = request(QLatin1StringView("artistReleases"));
        QVERIFY(releases);
        QCOMPARE(payload(releases).value(QStringLiteral("params")).toString(), QStringLiteral("albums-params"));
        releases->succeed(QStringLiteral(R"({"items":[{"id":"MPREb_two","name":"Two"},{"id":"MPREb_one","name":"One"}]})"));
        QTRY_VERIFY(!store.currentArtistHasMoreReleases());
        QCOMPARE(store.artistAlbums()->count(), 2);
        store.toggleCurrentArtistSubscribed();
        auto subscribe = request(QLatin1StringView("artistSubscribe"));
        QVERIFY(subscribe);
        subscribe->succeed(QStringLiteral(R"({"subscribed":true,"confirmed":true})"));
        QTRY_VERIFY(store.currentArtistSubscribed());
        store.showArtistAllSongs();
        QCOMPARE(store.selectedPlaylistId(), QStringLiteral("OLAKsongs"));

        // typed searches, newest first, and forgotten when turned off
        store.setSearchQuery(QStringLiteral("初音ミク"));
        store.commitSearch();
        store.setSearchQuery(QStringLiteral("DECO*27"));
        store.commitSearch();
        store.setSearchQuery(QStringLiteral("初音ミク"));
        store.commitSearch();
        QCOMPARE(store.recentSearches(), (QStringList {QStringLiteral("初音ミク"), QStringLiteral("DECO*27")}));
        QCOMPARE(settings.recentSearches(), store.recentSearches());
        store.removeRecentSearch(QStringLiteral("DECO*27"));
        QCOMPARE(store.recentSearches(), QStringList {QStringLiteral("初音ミク")});
        // nothing is remembered while history is paused
        settings.setHistoryPausedUntil(-1);
        store.setSearchQuery(QStringLiteral("ずっと真夜中でいいのに。"));
        store.commitSearch();
        QCOMPARE(store.recentSearches(), QStringList {QStringLiteral("初音ミク")});
        settings.setHistoryPausedUntil(0);
        settings.setSaveSearchHistory(false);
        QVERIFY(store.recentSearches().isEmpty());
        QVERIFY(settings.recentSearches().isEmpty());
        store.commitSearch();
        QVERIFY(store.recentSearches().isEmpty());
        core.reset();
    }

    // what a Find field matches: kana, width, case and accents aside, every
    // word somewhere, and a few keys
    void findFieldsFoldTextAndReadKeys()
    {
        using textmatch::folded;
        QCOMPARE(folded(QStringLiteral("ヨアソビ")), QStringLiteral("よあそび"));
        QCOMPARE(folded(QStringLiteral("ｶﾞｸﾄ")), QStringLiteral("がくと"));
        QCOMPARE(folded(QStringLiteral("ＹＯＡＳＯＢＩ")), QStringLiteral("yoasobi"));
        QCOMPARE(folded(QStringLiteral("Beyoncé  Motörhead")), QStringLiteral("beyonce motorhead"));
        QCOMPARE(folded(QStringLiteral("Don’t Stop")), QStringLiteral("don't stop"));
        QCOMPARE(folded(QStringLiteral("ヴァンパイア")), QStringLiteral("ゔぁんぱいあ"));
        // the voicing marks are not accents
        QVERIFY(folded(QStringLiteral("が")) != folded(QStringLiteral("か")));

        const auto song = [](const char *name, const char *artists, const char *album, qint64 ms) {
            Song out;
            out.name = QString::fromUtf8(name);
            out.artists = QString::fromUtf8(artists);
            out.albumName = QString::fromUtf8(album);
            out.durationMs = ms;
            return out;
        };
        const Song idol = song("アイドル", "YOASOBI", "THE BOOK 3", 213'000);
        const Song night = song("夜に駆ける", "YOASOBI", "THE BOOK", 261'000);
        const Song zero = song("Re:Zero", "Aimer", "Walpurgis", 180'000);
        const Song cafe = song("Café Tacvba", "Beyoncé", "Lemonade", 95'000);
        textmatch::FoldCache cache;
        const auto found = [&](const QString &query) {
            QStringList names;
            const SongQuery parsed(query);
            for (const Song &each : {idol, night, zero, cafe}) {
                if (parsed.matches(each, cache)) names.append(each.name);
            }
            return names;
        };
        QCOMPARE(found(QStringLiteral("あいどる")), QStringList {idol.name});
        QCOMPARE(found(QStringLiteral("ｙｏａｓｏｂｉ 夜")), QStringList {night.name});
        QCOMPARE(found(QStringLiteral("yoasobi -夜")), QStringList {idol.name});
        QCOMPARE(found(QStringLiteral("album:\"book 3\"")), QStringList {idol.name});
        QCOMPARE(found(QStringLiteral("\"the book\" -album:3")), QStringList {night.name});
        QCOMPARE(found(QStringLiteral("a:aimer")), QStringList {zero.name});
        QCOMPARE(found(QStringLiteral("t:yoasobi")), QStringList {});
        // a key it doesn't know is part of the word
        QCOMPARE(found(QStringLiteral("re:zero")), QStringList {zero.name});
        QCOMPARE(found(QStringLiteral("cafe beyonce")), QStringList {cafe.name});
        QCOMPARE(found(QStringLiteral("time>3:30")), (QStringList {idol.name, night.name}));
        QCOMPARE(found(QStringLiteral("time<=3:00")), (QStringList {zero.name, cafe.name}));
        QCOMPARE(found(QStringLiteral("time:3:00")), QStringList {zero.name});
        QCOMPARE(found(QStringLiteral("-time>2:00")), QStringList {cafe.name});
        QCOMPARE(found(QStringLiteral("ｔｉｍｅ＞４：００")), QStringList {night.name});
        QCOMPARE(found(QStringLiteral("timeless")), QStringList {});
        QVERIFY(SongQuery(QStringLiteral("  \"\"  ")).isEmpty());
        // a dash alone is looked for as it is
        QVERIFY(!SongQuery(QStringLiteral("-")).isEmpty());

        // albums, artists and playlists take the words, not the keys
        QVERIFY(SongQuery(QStringLiteral("よあそび")).matchesAny({QStringLiteral("ヨアソビ"), QString()}, cache));
        QVERIFY(!SongQuery(QStringLiteral("a:yoasobi")).matchesAny({QStringLiteral("YOASOBI")}, cache));

        // ten thousand songs, mostly Japanese, filtered per key press
        QList<Song> library;
        for (int index = 0; index < 10'000; ++index) {
            library.append(song(index % 2 ? "夜に駆ける" : "Idol", index % 3 ? "ヨルシカ" : "Aimer",
                                index % 5 ? "だから僕は音楽を辞めた" : "Walpurgis", 200'000));
            library.last().name += QString::number(index);
            library.last().albumName += QString::number(index % 700);
        }
        for (const QString &typed : {QStringLiteral("よ"), QStringLiteral("よる"), QStringLiteral("よるし"),
                                     QStringLiteral("よるしか")}) {
            QElapsedTimer timer;
            timer.start();
            const SongQuery parsed(typed);
            int count = 0;
            for (const Song &each : library) count += parsed.matches(each, cache);
            const qint64 us = timer.nsecsElapsed() / 1000;
            qInfo().noquote() << QStringLiteral("10k songs, \"%1\": %2 matched in %3 us").arg(typed).arg(count).arg(us);
            QVERIFY(count > 0);
        }
    }

    void youtubeAccountReplacementKeepsAnActiveLocalTrack()
    {
        QTemporaryDir storage;
        Settings settings(storage.filePath(QStringLiteral("swiftify.conf")));
        ErrorCenter errors {nullptr};
        QNetworkAccessManager network;
        testing::FakeCore core;
        SpotifySession session(&core, nullptr, &network, &errors, nullptr, false);
        PlaybackController player(&core, &session, &settings, &errors, nullptr, true);

        Song stream;
        stream.uri = QStringLiteral("youtube:track:NPdgPZ0u3zQ");
        Song local;
        local.uri = QUrl::fromLocalFile(storage.filePath(QStringLiteral("owned.wav"))).toString();
        player.play(local, {local, stream});
        auto open = core.take(QStringLiteral("playFile"));
        QVERIFY(open);
        open->succeed(QString());
        QTRY_VERIFY(player.isPlaying());
        QCOMPARE(player.upNext()->count(), 1);

        player.youtubeSessionChanged(true);
        QVERIFY(player.isPlaying());
        QCOMPARE(player.currentSong().uri, local.uri);
        QCOMPARE(player.upNext()->count(), 0);
        const auto saved = settings.value(QStringLiteral("youtubePlaybackStateV1")).toByteArray();
        QVERIFY(saved.contains("owned.wav"));
        QVERIFY(!saved.contains("youtube:track:"));
        core.reset();
    }

    void aSongsTagsAreEditedInItsFile()
    {
        QTemporaryDir music;
        QTemporaryDir storage;
        Settings settings(storage.filePath(QStringLiteral("swiftify.conf")));
        LocalLibrary library(&settings, nullptr, storage.path());
        const QStringList uris = addThreeSongs(library, music);
        QCOMPARE(uris.size(), 3);
        QCOMPARE(library.tagsOf(uris[0]).value(QStringLiteral("title")).toString(), QStringLiteral("Avalon"));
        QCOMPARE(library.tagsOf(uris[0]).value(QStringLiteral("trackNumber")).toString(), QStringLiteral("1"));

        // queued to play, as it is now
        ErrorCenter errors {nullptr};
        MemoryCredentialStore credentials;
        QNetworkAccessManager network;
        testing::FakeCore core;
        SpotifySession session(&core, &credentials, &network, &errors);
        PlaybackController player(&core, &session, &settings, &errors);
        const Song queued = songWithUri(library, uris[0]);
        player.play(queued, {queued});
        for (int pass = 0; pass < 5; ++pass) {
            QCoreApplication::processEvents();
        }

        QSignalSpy saved(&library, &LocalLibrary::tagsSaved);
        QSignalSpy scanned(&library, &LocalLibrary::scanned);
        const QByteArray cover = QByteArrayLiteral("\xff\xd8\xff\xe0 a cover");
        library.editTags(uris[0],
                         {{QStringLiteral("title"), QStringLiteral("Avalon (Live)")},
                          {QStringLiteral("artist"), QStringLiteral("Roxy Music")},
                          {QStringLiteral("trackNumber"), QStringLiteral("9")}},
                         cover, false);
        QTRY_COMPARE_WITH_TIMEOUT(saved.count(), 1, 5000);
        QCOMPARE(saved.first().at(1).toBool(), true);
        QTRY_VERIFY_WITH_TIMEOUT(!scanned.isEmpty(), 5000);
        const Song edited = songWithUri(library, uris[0]);
        QCOMPARE(edited.name, QStringLiteral("Avalon (Live)"));
        QCOMPARE(edited.artists, QStringLiteral("Roxy Music"));
        QVERIFY(!edited.artworkUrl.isEmpty());
        QCOMPARE(library.tagsOf(uris[0]).value(QStringLiteral("trackNumber")).toString(), QStringLiteral("9"));
        // the album was left as it was
        QCOMPARE(edited.albumName, QStringLiteral("Album"));

        // the copy playing takes it on, still the same occurrence
        player.refreshSongDetails(library.songs()->songs());
        QCOMPARE(player.currentSong().name, QStringLiteral("Avalon (Live)"));
        QCOMPARE(player.currentSong().instanceId, queued.instanceId);

        // and the cover can go again
        saved.clear();
        scanned.clear();
        library.editTags(uris[0], {}, {}, true);
        QTRY_COMPARE_WITH_TIMEOUT(saved.count(), 1, 5000);
        QTRY_VERIFY_WITH_TIMEOUT(!scanned.isEmpty(), 5000);
        QVERIFY(songWithUri(library, uris[0]).artworkUrl.isEmpty());

        // a file the library does not hold is not touched
        saved.clear();
        library.editTags(QStringLiteral("file:///nowhere/at/all.mp3"), {{QStringLiteral("title"), QStringLiteral("x")}}, {},
                         false);
        QCOMPARE(saved.count(), 1);
        QCOMPARE(saved.first().at(1).toBool(), false);
    }

    void lrcLinesAreTimedAndSorted()
    {
        const auto lyrics = Lyrics::fromLrc(QStringLiteral("[ar:Sade]\n[ti:Smooth Operator]\n"
                                                           "[00:21.50]Diamond life\n"
                                                           "[00:10.00][00:30.25]Lover boy\n"
                                                           "[00:25]Ooh\n"));
        QVERIFY(lyrics);
        QVERIFY(lyrics->synchronized);
        QCOMPARE(lyrics->lines.size(), 4);
        QCOMPARE(lyrics->lines.at(0).startTimeMs, 10'000u);
        QCOMPARE(lyrics->lines.at(0).words, QStringLiteral("Lover boy"));
        QCOMPARE(lyrics->lines.at(1).startTimeMs, 21'500u);
        QCOMPARE(lyrics->lines.at(1).endTimeMs, 25'000u);
        QCOMPARE(lyrics->lines.at(3).startTimeMs, 30'250u);
        QCOMPARE(lyrics->lineIndex(22'000), 1);

        // spotify's lines carry no end, so each runs to the next one's start
        const auto spotify = Lyrics::fromJson(R"({"syncType":"lineSynced","lines":[
            {"startTimeMs":1000,"endTimeMs":0,"words":"one"},
            {"startTimeMs":4000,"endTimeMs":0,"words":"two"}]})");
        QVERIFY(spotify);
        QCOMPARE(spotify->lines.at(0).endTimeMs, 4'000u);
        QCOMPARE(spotify->lines.at(1).endTimeMs, 9'000u);

        // without times, the lines are there to read along
        const auto plain = Lyrics::fromLrc(QStringLiteral("first line\nsecond line\n"));
        QVERIFY(plain);
        QVERIFY(!plain->synchronized);
        QCOMPARE(plain->lines.size(), 2);
        QVERIFY(!Lyrics::fromLrc(QStringLiteral("[ar:nobody]\n")));
    }

    void aFileOfOnesOwnPlaysFromDiskWithItsLyrics()
    {
        QTemporaryDir directory;
        Settings settings(directory.filePath(QStringLiteral("swiftify.conf")));
        ErrorCenter errors {nullptr};
        MemoryCredentialStore credentials;
        QNetworkAccessManager network;
        testing::FakeCore core;
        SpotifySession session(&core, &credentials, &network, &errors);
        PlaybackController player(&core, &session, &settings, &errors);

        // brackets in a name, as "[HQ]" so often is, are no pattern
        const QString path = directory.filePath(QStringLiteral("Injury [HQ].mp3"));
        QFile lrc(directory.filePath(QStringLiteral("Injury [HQ].LRC")));
        QVERIFY(lrc.open(QIODevice::WriteOnly));
        lrc.write("[00:01.00]one\n[00:02.00]two\n");
        lrc.close();

        Song song;
        song.name = QStringLiteral("song");
        song.uri = QUrl::fromLocalFile(path).toString();
        player.play(song, {song});
        for (int pass = 0; pass < 5; ++pass) {
            QCoreApplication::processEvents();
        }
        // straight from disk: no stream, no spotify session asked for
        const auto call = core.take(QStringLiteral("playFile"));
        QVERIFY(call);
        QCOMPARE(call->argument, path);
        QVERIFY(!core.take(QStringLiteral("playTrack")));
        call->succeed();
        for (int pass = 0; pass < 5; ++pass) {
            QCoreApplication::processEvents();
        }
        QVERIFY(player.isPlaying());
        QVERIFY(player.hasLyrics());
        QVERIFY(player.lyricsSynchronized());
        QCOMPARE(player.lyrics()->count(), 2);
    }
};

QTEST_MAIN(LocalTest)
#include "tst_local.moc"
