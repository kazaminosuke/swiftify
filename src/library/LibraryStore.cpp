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

#include "library/LibraryStore.h"

#include "app/ErrorCenter.h"
#include "app/Settings.h"
#include "core/BoundedRead.h"
#include "core/PlaybackCore.h"
#include "library/LocalLibrary.h"
#include "library/SmartPlaylists.h"
#include "library/YoutubeCards.h"
#include "playback/PlaybackController.h"
#include "spotify/SpotifyJson.h"
#include "spotify/SpotifyLink.h"
#include "youtube/YouTubeMusicLink.h"
#include "spotify/SpotifySession.h"

#include <QCollator>
#include <QDir>
#include <QFile>
#include <QJsonArray>
#include <QJsonDocument>
#include <QLoggingCategory>
#include <QPointer>
#include <QQmlEngine>
#include <QSaveFile>
#include <QCoroTimer>

#include <algorithm>
#include <chrono>
#include <iterator>
#include <memory>

namespace swiftify {

Q_LOGGING_CATEGORY(lcLibrary, "swiftify.library")

namespace {

LibraryStore *s_instance = nullptr;

const QString kPinnedKey = QStringLiteral("pinnedPlaylistIDs");
const QString kSearchHistoryKey = QStringLiteral("searchPlaybackHistory");
/// the saved songs' file in the song list cache: no playlist id looks like it
const QString kSavedSongsCacheKey = QStringLiteral("saved-songs");
const QString kCatchphrase = QStringLiteral("i mean i guess bro");
const QString kReconnectToEdit = QStringLiteral("Reconnect your library once to create and edit playlists.");
const QString kYoutubePlaylistCountCache = QStringLiteral("/youtube-playlist-counts.json");
constexpr int kSearchHistoryLimit = 20;
constexpr qsizetype kYoutubePlaylistCountEntries = 4096;
constexpr qint64 kYoutubePlaylistCountCacheBytes = 1024 * 1024;

/// a playlist made on this computer (LocalLibrary)
bool isLocalId(const QString &id)
{
    return id.startsWith(QLatin1StringView("local:"));
}

/// `next`, with each occurrence `previous` already had kept as it was, in
/// order: the rows stay where they are and the song playing stays marked
QList<Song> keepingInstances(const QList<Song> &previous, QList<Song> next)
{
    QHash<QString, QList<quint64>> held;
    for (const Song &song : previous) {
        held[song.uri].append(song.instanceId);
    }
    for (Song &song : next) {
        const auto found = held.find(song.uri);
        if (found != held.end() && !found->isEmpty()) {
            song.instanceId = found->takeFirst();
        }
    }
    return next;
}

bool sameSongs(const QList<Song> &left, const QList<Song> &right)
{
    return std::equal(left.begin(), left.end(), right.begin(), right.end(), [](const Song &a, const Song &b) {
        return a.uri == b.uri && a.name == b.name && a.artists == b.artists && a.albumName == b.albumName
            && a.artworkUrl == b.artworkUrl && a.durationMs == b.durationMs && a.isPlayable == b.isPlayable;
    });
}

bool samePlaylistRow(const Song &a, const Song &b)
{
    return a.uri == b.uri && a.playlistItemId == b.playlistItemId && a.name == b.name && a.artists == b.artists
        && a.albumName == b.albumName && a.albumId == b.albumId && a.albumUri == b.albumUri
        && a.artistItems == b.artistItems && a.artworkUrl == b.artworkUrl && a.durationMs == b.durationMs
        && a.isPlayable == b.isPlayable && a.isExplicit == b.isExplicit && a.historyToken == b.historyToken;
}

qsizetype songListCost(const QList<Song> &songs, qsizetype limit)
{
    const auto stringCost = [](const QString &value) -> qsizetype {
        return value.isEmpty() ? 0 : 32 + (std::max(value.size(), value.capacity()) + 1) * sizeof(QChar);
    };
    const auto urlCost = [&](const QUrl &value) -> qsizetype {
        return value.isEmpty() ? 0 : 128 + stringCost(value.toString());
    };
    qsizetype cost = songs.capacity() * sizeof(Song);
    for (const Song &song : songs) {
        if (cost > limit) break;
        cost += stringCost(song.name) + stringCost(song.artists) + stringCost(song.albumName) + urlCost(song.artworkUrl)
            + stringCost(song.uri) + stringCost(song.albumId) + stringCost(song.albumUri)
            + stringCost(song.playlistItemId) + stringCost(song.historyToken) + song.artistItems.capacity() * sizeof(Artist);
        for (const Artist &artist : song.artistItems) {
            cost += stringCost(artist.id) + stringCost(artist.name) + urlCost(artist.artworkUrl) + stringCost(artist.uri);
        }
    }
    return cost;
}

/// the items page PlaybackCore::playlistJson completes with
QList<Song> songsFromItems(const QString &payload)
{
    QList<Song> songs;
    const QJsonObject page = QJsonDocument::fromJson(payload.toUtf8()).object();
    for (const QJsonValue &value : page.value(QStringLiteral("items")).toArray()) {
        if (const auto song = json::wrappedTrack(value.toObject())) {
            songs.append(*song);
        }
    }
    return songs;
}

/// the top tracks response PlaybackCore::artistTopTracksJson completes with
QList<Song> songsFromTopTracks(const QString &payload)
{
    QList<Song> songs;
    const QJsonObject response = QJsonDocument::fromJson(payload.toUtf8()).object();
    for (const QJsonValue &value : response.value(QStringLiteral("tracks")).toArray()) {
        if (const auto song = json::track(value.toObject())) {
            songs.append(*song);
        }
    }
    return songs;
}

bool isYoutubeTrack(const QString &uri)
{
    return uri.startsWith(QLatin1StringView("youtube:track:"));
}

template<typename Item>
QList<Item> appendSearchPage(QList<Item> current, const QList<Item> &page)
{
    QSet<QString> seen;
    for (const Item &item : current) seen.insert(item.uri);
    for (const Item &item : page) {
        if (seen.contains(item.uri)) continue;
        seen.insert(item.uri);
        current.append(item);
    }
    return current;
}

} // namespace

bool LibraryStore::Destination::operator==(const Destination &other) const
{
    if (page != other.page) {
        return false;
    }
    switch (page) {
    case Page::Playlist: return playlistId == other.playlistId;
    case Page::Songs: return liked == other.liked;
    case Page::Album: return album.id == other.album.id;
    case Page::Artist: return artist.id == other.artist.id;
    default: return true;
    }
}

LibraryStore::LibraryStore(SpotifySession *session, Settings *settings, ErrorCenter *errors, QObject *parent,
                           bool youtubeMusic)
    : QObject(parent)
    , m_session(session)
    , m_settings(settings)
    , m_errors(errors)
    , m_youtubeMusic(youtubeMusic)
    , m_playlists(new PlaylistListModel(this))
    , m_pinnedPlaylists(new PlaylistListModel(this))
    , m_playlistSongs(new SongListModel(this))
    , m_projectedPlaylistSongs(new SongListModel(this))
    , m_displayedPlaylistSongs(m_playlistSongs)
    , m_likedSongs(new SongListModel(this))
    , m_recommendedSongs(new SongListModel(this))
    , m_recommendedPlaylists(new PlaylistListModel(this))
    , m_savedSongs(new SongListModel(this))
    , m_filteredSavedSongs(new SongListModel(this))
    , m_recentlyPlayed(new SongListModel(this))
    , m_recommendedArtists(new ArtistListModel(this))
    , m_recommendedAlbums(new AlbumListModel(this))
    , m_albumSongs(new SongListModel(this))
    , m_artistTopSongs(new SongListModel(this))
    , m_artistVideos(new SongListModel(this))
    , m_artistAlbums(new AlbumListModel(this))
    , m_searchSongs(new SongListModel(this))
    , m_searchAlbums(new AlbumListModel(this))
    , m_searchArtists(new ArtistListModel(this))
    , m_searchPlaylists(new PlaylistListModel(this))
    , m_searchHistory(new SongListModel(this))
    , m_searchHistoryPreview(new SongListModel(this))
{
    if (!s_instance) {
        s_instance = this;
    }

    const QStringList pinned = m_settings->value(kPinnedKey).toStringList();
    m_pinnedIds = QSet<QString>(pinned.begin(), pinned.end());

    QList<Song> history;
    for (const QJsonValue &value : QJsonDocument::fromJson(m_settings->value(kSearchHistoryKey).toByteArray()).array()) {
        const Song song = Song::fromJson(value.toObject());
        if (song.isValid()) {
            history.append(song);
        }
    }
    setSearchHistory(history);
    if (m_youtubeMusic) {
        loadYoutubePlaylistCounts();
    }
    initCollections();

    connect(m_savedSongs, &SongListModel::countChanged, this, &LibraryStore::savedSongTotalChanged);
    // a filtered list follows edits to its source once they have all arrived:
    // setSongs reports a refresh row by row
    for (SongListModel *source : {m_savedSongs, m_likedSongs}) {
        connect(source, &QAbstractItemModel::modelReset, this, &LibraryStore::queueSavedSongsFilterRefresh);
        connect(source, &QAbstractItemModel::rowsInserted, this, &LibraryStore::queueSavedSongsFilterRefresh);
        connect(source, &QAbstractItemModel::rowsRemoved, this, &LibraryStore::queueSavedSongsFilterRefresh);
        connect(source, &QAbstractItemModel::rowsMoved, this, &LibraryStore::queueSavedSongsFilterRefresh);
        connect(source, &QAbstractItemModel::dataChanged, this, &LibraryStore::queueSavedSongsFilterRefresh);
    }
    // the liked and the saved list share the page
    connect(this, &LibraryStore::destinationChanged, this, [this] {
        if (!m_savedSongsFilterQuery.trimmed().isEmpty()) refreshDisplayedSavedSongs();
        announceDisplayedSavedSongs();
    });
    m_announcedSavedSongs = displayedSavedSongs();
    connect(this, &LibraryStore::destinationChanged, this, &LibraryStore::browseDetailsChanged);
    m_session->setInitialLibraryLoader([this] { return loadInitialLibrary(); });
    connect(m_session, &SpotifySession::loggedOut, this, &LibraryStore::reset);
}

LibraryStore::~LibraryStore()
{
    m_session->setInitialLibraryLoader({});
    m_songLoad.cancel();
    m_artistLoad.cancel();
    m_songNavigation.cancel();
    m_search.cancel();
    m_searchSuggestionLoad.cancel();
    m_radioLoad.cancel();
    m_playlistCountLoad.cancel();
    if (s_instance == this) {
        s_instance = nullptr;
    }
}

LibraryStore *LibraryStore::instance()
{
    return s_instance;
}

LibraryStore *LibraryStore::create(QQmlEngine *, QJSEngine *)
{
    QJSEngine::setObjectOwnership(s_instance, QJSEngine::CppOwnership);
    return s_instance;
}

void LibraryStore::attachPlayer(PlaybackController *player)
{
    if (m_attachedPlayer == player) return;
    stopYoutubeRadio();
    if (m_attachedPlayer) {
        disconnect(m_attachedPlayer, nullptr, this, nullptr);
    }
    m_attachedPlayer = player;
    if (!player) return;
    connect(player, &PlaybackController::playedFromSearch, this, &LibraryStore::recordSearchPlayback);
    if (m_youtubeMusic) {
        connect(player, &PlaybackController::queueChanged, this, &LibraryStore::refillYoutubeRadio);
        connect(player, &PlaybackController::youtubeHistoryRecorded, this, [this](const Song &) {
            if (m_youtubeSignedIn && m_destination.page == Page::History && !m_loadingPlayHistory) {
                detach(loadPlayHistory(m_youtubeGeneration));
            }
        });
        connect(player, &PlaybackController::pauseRequested, this, [this] {
            if (!m_youtubeRadio) stopYoutubeRadio();
        });
    }
}

void LibraryStore::attachLocalFiles(LocalLibrary *localFiles)
{
    m_localFiles = localFiles;
    connect(localFiles, &LocalLibrary::playlistsChanged, this, [this] {
        refreshPinnedPlaylists();
        refreshLocalPlaylist();
    });
    refreshPinnedPlaylists();
}

void LibraryStore::attachSmartPlaylists(SmartPlaylists *smart)
{
    m_smart = smart;
    connect(smart, &SmartPlaylists::changed, this, [this] {
        refreshPinnedPlaylists();
        refreshLocalPlaylist();
    });
    refreshPinnedPlaylists();
}

bool LibraryStore::isKeptHere(const QString &id) const
{
    return isLocalId(id) ? m_localFiles != nullptr : SmartPlaylists::isSmartId(id) && m_smart;
}

Playlist LibraryStore::keptHere(const QString &id) const
{
    if (!isKeptHere(id)) return {};
    return isLocalId(id) ? m_localFiles->playlist(id) : m_smart->playlist(id);
}

QList<Song> LibraryStore::songsKeptHere(const QString &id) const
{
    if (!isKeptHere(id)) return {};
    return isLocalId(id) ? m_localFiles->songsOf(id) : m_smart->songsOf(id);
}

void LibraryStore::refreshLocalPlaylist()
{
    const QString id = selectedPlaylistId();
    if (!isKeptHere(id)) {
        return;
    }
    // its name, cover or count may be what changed
    emit selectedPlaylistChanged();
    const QList<Song> next = songsKeptHere(id);
    if (!sameSongs(next, m_playlistSongs->songs())) {
        setSongs(keepingInstances(m_playlistSongs->songs(), next));
    }
}

void LibraryStore::reportError(const QString &context, const QString &message)
{
    qCWarning(lcLibrary).noquote() << context << ':' << message;
    m_errors->show(message);
}

void LibraryStore::setLoading(bool &flag, bool value)
{
    if (flag != value) {
        flag = value;
        emit loadingChanged();
    }
}

// --- state -----------------------------------------------------------------------------

Playlist LibraryStore::selectedPlaylist() const
{
    if (m_destination.page != Page::Playlist) {
        return {};
    }
    if (isLocalId(m_destination.playlistId) || SmartPlaylists::isSmartId(m_destination.playlistId)) {
        const Playlist local = keptHere(m_destination.playlistId);
        return local.isValid() ? local : m_destination.playlist;
    }
    for (const Playlist &playlist : m_playlistList) {
        if (playlist.id == m_destination.playlistId) {
            return playlist;
        }
    }
    // opened from search without being in the library
    return m_destination.playlist;
}

bool LibraryStore::isSelectedPlaylistEditable() const
{
    return canEditPlaylist(selectedPlaylist());
}

bool LibraryStore::canEditPlaylist(const Playlist &playlist) const
{
    return playlist.isValid() && (playlist.isLocal()
        || (playlist.isYoutubeMusic() ? m_youtubeSignedIn && playlist.youtubeOwned
                                      : playlist.canModify(m_profile.id)));
}

QList<Playlist> LibraryStore::editablePlaylistList() const
{
    QList<Playlist> result;
    for (const Playlist &playlist : m_playlistList) {
        if (canEditPlaylist(playlist)) {
            result.append(playlist);
        }
    }
    return result;
}

QVariantList LibraryStore::editablePlaylists() const
{
    QVariantList result;
    for (const Playlist &playlist : editablePlaylistList()) {
        result.append(QVariant::fromValue(playlist));
    }
    return result;
}

void LibraryStore::setProfile(const Profile &profile)
{
    m_profile = profile;
    emit profileChanged();
    emit selectedPlaylistChanged();
}

void LibraryStore::setPlaylistList(const QList<Playlist> &playlists)
{
    m_playlistList = playlists;
    m_playlists->setItems(playlists);
    refreshPinnedPlaylists();
    if (m_displayedPlaylists) {
        refreshCollectionViews();
        emit collectionStateChanged();
    }
    emit selectedPlaylistChanged();
}

void LibraryStore::refreshPinnedPlaylists()
{
    QList<Playlist> pinned;
    for (const Playlist &playlist : m_playlistList) {
        if (m_pinnedIds.contains(playlist.id)) {
            pinned.append(playlist);
        }
    }
    if (m_localFiles) {
        for (const Playlist &playlist : m_localFiles->playlists()->items()) {
            if (m_pinnedIds.contains(playlist.id)) {
                pinned.append(playlist);
            }
        }
    }
    if (m_smart) {
        for (const Playlist &playlist : m_smart->playlists()->items()) {
            if (m_pinnedIds.contains(playlist.id)) {
                pinned.append(playlist);
            }
        }
    }
    m_pinnedPlaylists->setItems(pinned);
}

void LibraryStore::persistPins()
{
    QStringList ids(m_pinnedIds.begin(), m_pinnedIds.end());
    ids.sort();
    m_settings->setValue(kPinnedKey, ids);
}

void LibraryStore::setSongs(const QList<Song> &songs)
{
    m_playlistSongs->setSongs(songs);
    refreshDisplayedSongs();
}

void LibraryStore::appendPlaylistSongs(const QList<Song> &rows)
{
    if (rows.isEmpty()) {
        return;
    }
    m_playlistSongs->appendSongs(rows);
    if (m_displayedPlaylistSongs == m_playlistSongs) return;
    if (m_sortOrder == SortOrder::Playlist && !m_sortReversed) {
        const SongQuery query(m_playlistFilterQuery);
        QList<Song> matched;
        for (const Song &song : rows) {
            if (query.matches(song, m_foldCache)) matched.append(song);
        }
        m_projectedPlaylistSongs->appendSongs(matched);
    } else {
        refreshDisplayedSongs();
    }
}

void LibraryStore::trimPlaylistSongs(int count)
{
    if (count >= m_playlistSongs->count()) return;
    m_playlistSongs->truncate(count);
    if (m_displayedPlaylistSongs == m_projectedPlaylistSongs) refreshDisplayedSongs();
}

void LibraryStore::reconcileYoutubePlaylistPage(const QList<Song> &rows, int offset)
{
    // Keep the cached prefix and its occurrence IDs where the refresh confirms it.
    // Keep showing the suffix until the server sends a different row or reaches the end.
    const QList<Song> &current = m_playlistSongs->songs();
    int matched = 0;
    while (matched < rows.size() && offset + matched < current.size()
           && samePlaylistRow(current.at(offset + matched), rows.at(matched))) {
        ++matched;
    }
    if (matched == rows.size()) return;
    trimPlaylistSongs(offset + matched);
    appendPlaylistSongs(matched == 0 ? rows : rows.mid(matched));
}

void LibraryStore::rememberPlaylistSongs(const QString &playlistId)
{
    const QList<Song> &songs = m_playlistSongs->songs();
    if (songs.isEmpty()) return;
    // Charge at least one eighth of the budget to keep the existing eight-entry
    // limit for short lists. The byte estimate charges shared metadata per row.
    const qsizetype budget = m_openedPlaylists.maxCost();
    const qsizetype cost = std::max(budget / 8, songListCost(songs, budget));
    if (cost <= budget) m_openedPlaylists.insert(playlistId, new QList<Song>(songs), cost);
}

void LibraryStore::refreshDisplayedSongs()
{
    const SongQuery query(m_playlistFilterQuery);
    if (query.isEmpty() && m_sortOrder == SortOrder::Playlist && !m_sortReversed) {
        if (m_displayedPlaylistSongs != m_playlistSongs) {
            m_displayedPlaylistSongs = m_playlistSongs;
            emit displayedPlaylistSongsChanged();
        }
        m_projectedPlaylistSongs->clear();
        return;
    }
    QList<Song> shown;
    const QList<Song> &songs = m_playlistSongs->songs();
    if (query.isEmpty()) {
        shown = songs;
    } else {
        for (const Song &song : songs) {
            if (query.matches(song, m_foldCache)) shown.append(song);
        }
    }

    QCollator collator;
    collator.setCaseSensitivity(Qt::CaseInsensitive);
    collator.setNumericMode(true);
    const auto byText = [&collator](auto field) {
        return [&collator, field](const Song &left, const Song &right) {
            return collator.compare(field(left), field(right)) < 0;
        };
    };
    const auto byTextDesc = [&collator](auto field) {
        return [&collator, field](const Song &left, const Song &right) {
            return collator.compare(field(left), field(right)) > 0;
        };
    };
    switch (m_sortOrder) {
    case SortOrder::Playlist:
        if (m_sortReversed) {
            std::reverse(shown.begin(), shown.end());
        }
        break;
    case SortOrder::Title:
        if (m_sortReversed) {
            std::stable_sort(shown.begin(), shown.end(), byTextDesc([](const Song &song) { return song.name; }));
        } else {
            std::stable_sort(shown.begin(), shown.end(), byText([](const Song &song) { return song.name; }));
        }
        break;
    case SortOrder::Artist:
        if (m_sortReversed) {
            std::stable_sort(shown.begin(), shown.end(), byTextDesc([](const Song &song) { return song.artists; }));
        } else {
            std::stable_sort(shown.begin(), shown.end(), byText([](const Song &song) { return song.artists; }));
        }
        break;
    case SortOrder::Album:
        if (m_sortReversed) {
            std::stable_sort(shown.begin(), shown.end(), byTextDesc([](const Song &song) { return song.albumName; }));
        } else {
            std::stable_sort(shown.begin(), shown.end(), byText([](const Song &song) { return song.albumName; }));
        }
        break;
    case SortOrder::Duration:
        if (m_sortReversed) {
            std::stable_sort(shown.begin(), shown.end(), [](const Song &left, const Song &right) {
                const int a = left.durationMs > 0 ? left.durationMs : -1;
                const int b = right.durationMs > 0 ? right.durationMs : -1;
                return a > b;
            });
        } else {
            std::stable_sort(shown.begin(), shown.end(), [](const Song &left, const Song &right) {
                const int a = left.durationMs > 0 ? left.durationMs : std::numeric_limits<int>::max();
                const int b = right.durationMs > 0 ? right.durationMs : std::numeric_limits<int>::max();
                return a < b;
            });
        }
        break;
    }
    m_projectedPlaylistSongs->setSongs(shown);
    if (m_displayedPlaylistSongs != m_projectedPlaylistSongs) {
        m_displayedPlaylistSongs = m_projectedPlaylistSongs;
        emit displayedPlaylistSongsChanged();
    }
}

SongListModel *LibraryStore::displayedSavedSongs() const
{
    if (m_savedSongsFilterQuery.trimmed().isEmpty()) {
        return likedView() ? m_likedSongs : m_savedSongs;
    }
    return m_filteredSavedSongs;
}

void LibraryStore::refreshDisplayedSavedSongs()
{
    m_savedSongsFilterRefreshQueued = false;
    const SongQuery query(m_savedSongsFilterQuery);
    if (m_savedSongsFilterQuery.trimmed().isEmpty()) {
        if (m_filteredSavedSongs->count() > 0) m_filteredSavedSongs->clear();
        return;
    }
    QList<Song> shown;
    for (const Song &song : (likedView() ? m_likedSongs : m_savedSongs)->songs()) {
        if (query.matches(song, m_foldCache)) shown.append(song);
    }
    m_filteredSavedSongs->setSongs(shown);
}

void LibraryStore::queueSavedSongsFilterRefresh()
{
    if (m_savedSongsFilterRefreshQueued || m_savedSongsFilterQuery.trimmed().isEmpty()) return;
    m_savedSongsFilterRefreshQueued = true;
    QMetaObject::invokeMethod(this, [this] {
        if (m_savedSongsFilterRefreshQueued) refreshDisplayedSavedSongs();
    }, Qt::QueuedConnection);
}

void LibraryStore::announceDisplayedSavedSongs()
{
    SongListModel *const shown = displayedSavedSongs();
    if (shown == m_announcedSavedSongs) return;
    m_announcedSavedSongs = shown;
    emit displayedSavedSongsChanged();
}

void LibraryStore::setSavedSongsFilterQuery(const QString &query)
{
    if (m_savedSongsFilterQuery == query) {
        return;
    }
    m_savedSongsFilterQuery = query;
    refreshDisplayedSavedSongs();
    emit savedSongsFilterChanged();
    announceDisplayedSavedSongs();
}

void LibraryStore::clearSavedSongsFilter()
{
    setSavedSongsFilterQuery({});
}

void LibraryStore::setPlaylistFilterQuery(const QString &query)
{
    if (m_playlistFilterQuery == query) {
        return;
    }
    m_playlistFilterQuery = query;
    refreshDisplayedSongs();
    emit playlistViewChanged();
}

void LibraryStore::setPlaylistSortOrder(SortOrder order)
{
    if (m_sortOrder == order) {
        return;
    }
    m_sortOrder = order;
    m_sortReversed = false;
    refreshDisplayedSongs();
    emit playlistViewChanged();
}

void LibraryStore::setPlaylistSortReversed(bool reversed)
{
    if (m_sortReversed == reversed) {
        return;
    }
    m_sortReversed = reversed;
    refreshDisplayedSongs();
    emit playlistViewChanged();
}

void LibraryStore::togglePlaylistSortOrder(SortOrder order)
{
    if (m_sortOrder == order) {
        m_sortReversed = !m_sortReversed;
    } else {
        m_sortOrder = order;
        m_sortReversed = false;
    }
    refreshDisplayedSongs();
    emit playlistViewChanged();
}

void LibraryStore::togglePlaylistSortOrder()
{
    m_sortReversed = !m_sortReversed;
    refreshDisplayedSongs();
    emit playlistViewChanged();
}

bool LibraryStore::canReorderPlaylist() const
{
    // dragging is offered only where it means something: on a playlist this
    // account may edit, showing every song, in the playlist's own order.
    const Playlist playlist = selectedPlaylist();
    return canEditPlaylist(playlist) && m_sortOrder == SortOrder::Playlist && !m_sortReversed
        && m_playlistFilterQuery.trimmed().isEmpty()
        && (!playlist.isYoutubeMusic()
            || (m_youtubePlaylistOrderComplete && !m_youtubePlaylistMutating && !m_loadingSongs
                && !m_playlistPagesLoading));
}

void LibraryStore::refreshRecommendations()
{
    QList<Artist> artists;
    QList<Album> albums;
    QSet<QString> seenArtists;
    QSet<QString> seenAlbums;
    for (const Song &song : m_recentlyPlayed->songs()) {
        Artist artist = song.primaryArtist();
        if (artist.isValid() && !seenArtists.contains(artist.id)) {
            seenArtists.insert(artist.id);
            if (artist.artworkUrl.isEmpty()) {
                artist.artworkUrl = song.artworkUrl;
            }
            artists.append(artist);
        }
        const Album album = song.albumDestination();
        if (album.isValid() && !seenAlbums.contains(album.id)) {
            seenAlbums.insert(album.id);
            albums.append(album);
        }
    }
    m_recommendedArtists->setItems(artists);
    m_recommendedAlbums->setItems(albums);
}

// --- navigation ---------------------------------------------------------------------

void LibraryStore::navigate(const Destination &destination)
{
    m_songNavigation.cancel();
    const Destination previous = m_destination;
    const bool leftPlaylist = previous.page == Page::Playlist && !(previous == destination);
    if (leftPlaylist) rememberPlaylistSongs(previous.playlistId);
    m_destination = destination;

    // going back must not record the screen it came from, or back would
    // bounce between the last two destinations forever.
    bool record = true;
    if (m_restoreTarget) {
        const Destination target = *m_restoreTarget;
        m_restoreTarget.reset();
        if (target == destination) {
            record = false;
        }
    }
    if (record && !(previous == destination) && (m_history.isEmpty() || !(m_history.last() == previous))) {
        m_history.append(previous);
    }
    emit destinationChanged();
    if (leftPlaylist) setSongs({});
    emit selectedPlaylistChanged();
    emit playlistViewChanged();
}

void LibraryStore::goBack()
{
    if (m_history.isEmpty()) {
        return;
    }
    const Destination destination = m_history.takeLast();
    m_restoreTarget = destination;
    switch (destination.page) {
    case Page::Home: showHome(); break;
    case Page::Search: showSearch(); break;
    case Page::Songs: destination.liked ? showLikedSongs() : showSavedSongs(); break;
    case Page::Playlists: showPlaylists(); break;
    case Page::PinnedPlaylists: showPinnedPlaylists(); break;
    case Page::SmartPlaylists: showSmartPlaylists(); break;
    case Page::LocalFiles: showLocalFiles(); break;
    case Page::LocalTracks: showLocalTracks(); break;
    case Page::Stats: showStats(); break;
    case Page::Albums: showLibraryAlbums(); break;
    case Page::Artists: showLibraryArtists(); break;
    case Page::History: showPlayHistory(); break;
    case Page::Playlist: {
        if (isLocalId(destination.playlistId) || SmartPlaylists::isSmartId(destination.playlistId)) {
            const Playlist local = keptHere(destination.playlistId);
            if (local.isValid()) {
                selectPlaylist(local);
            } else if (SmartPlaylists::isSmartId(destination.playlistId)) {
                showSmartPlaylists();
            } else {
                showLocalFiles();
            }
            break;
        }
        const auto found = std::find_if(m_playlistList.begin(), m_playlistList.end(),
                                        [&](const Playlist &playlist) { return playlist.id == destination.playlistId; });
        if (found != m_playlistList.end()) {
            selectPlaylist(*found);
        } else if (m_youtubeMusic && destination.playlist.isValid()) {
            selectPlaylist(destination.playlist);
        } else {
            showPlaylists();
        }
        break;
    }
    case Page::Album: selectAlbum(destination.album); break;
    case Page::Artist: selectArtist(destination.artist); break;
    }
}

void LibraryStore::cancelDetailLoads()
{
    m_songLoad.cancel();
    m_artistLoad.cancel();
    setLoading(m_playlistPagesLoading, false);
    setLoading(m_loadingSongs, false);
    setLoading(m_loadingArtist, false);
}

void LibraryStore::showHome()
{
    cancelDetailLoads();
    navigate({Page::Home});
    if (!m_hasLoadedHome) {
        detach(loadHome());
    }
}

void LibraryStore::showSearch()
{
    cancelDetailLoads();
    navigate({Page::Search});
}

void LibraryStore::showSavedSongs()
{
    cancelDetailLoads();
    navigate({Page::Songs});
    // after the page is set, so the list it shows changes once
    clearSavedSongsFilter();
    if (m_youtubeMusic) {
        if (!m_hasLoadedSavedSongs) detach(loadYoutubeCollection(false));
        return;
    }
    if (!m_hasLoadedSavedSongs) {
        // what was loaded last time shows while the list is fetched again
        if (m_savedSongs->count() == 0) {
            if (const std::optional<QList<Song>> stored = m_songListCache.load(kSavedSongsCacheKey)) {
                m_savedSongs->setSongs(*stored);
            }
        }
        detach(loadSavedSongs());
    }
}

void LibraryStore::showPlaylists()
{
    cancelDetailLoads();
    navigate({Page::Playlists});
    if (m_youtubeMusic && m_youtubeSignedIn && m_playlistList.isEmpty()) detach(loadPlaylists());
}

void LibraryStore::showPinnedPlaylists()
{
    cancelDetailLoads();
    navigate({Page::PinnedPlaylists});
}

void LibraryStore::showSmartPlaylists()
{
    cancelDetailLoads();
    navigate({Page::SmartPlaylists});
}

void LibraryStore::showLocalFiles()
{
    cancelDetailLoads();
    navigate({Page::LocalFiles});
}

void LibraryStore::showLocalTracks()
{
    cancelDetailLoads();
    navigate({Page::LocalTracks});
}

void LibraryStore::showStats()
{
    cancelDetailLoads();
    navigate({Page::Stats});
}

void LibraryStore::selectPlaylistById(const QString &id)
{
    if (isLocalId(id) || SmartPlaylists::isSmartId(id)) {
        const Playlist local = keptHere(id);
        if (local.isValid()) {
            selectPlaylist(local);
        }
        return;
    }
    for (const Playlist &playlist : m_playlistList) {
        if (playlist.id == id) {
            selectPlaylist(playlist);
            return;
        }
    }
}

void LibraryStore::selectPlaylist(const Playlist &playlist)
{
    cancelDetailLoads();
    m_youtubePlaylistOrderComplete = false;
    m_playlistFilterQuery.clear();
    m_sortOrder = SortOrder::Playlist;
    m_sortReversed = false;
    m_errors->clear();
    // shown at once when it is already known, and refreshed underneath: a
    // playlist can be edited from anywhere.
    const bool alreadyShown = selectedPlaylistId() == playlist.id;
    std::unique_ptr<QList<Song>> opened(m_openedPlaylists.take(playlist.id));
    // not opened since the app started: what was loaded last time, if any
    if (!opened && !playlist.isLocal() && !playlist.isSmart() && !m_youtubeMusic) {
        if (std::optional<QList<Song>> stored = m_songListCache.load(playlist.id)) {
            opened = std::make_unique<QList<Song>>(std::move(*stored));
        }
    }
    navigate({Page::Playlist, playlist.id, {}, {}, playlist});
    // a filtered or sorted view is still the playlist, profile and all
    for (SongListModel *model : {m_playlistSongs, m_projectedPlaylistSongs}) {
        model->setCollection(QStringLiteral("playlist:") + playlist.id, playlist.name);
    }
    if (playlist.isLocal() || playlist.isSmart()) {
        // nothing to load: the files are already known, and what was heard
        const QList<Song> openedSongs = alreadyShown ? m_playlistSongs->songs() : opened ? *opened : QList<Song> {};
        setSongs(keepingInstances(openedSongs, songsKeptHere(playlist.id)));
        return;
    }
    if (alreadyShown) {
        refreshDisplayedSongs();
    } else {
        setSongs(opened ? *opened : QList<Song> {});
    }
    if (!m_youtubeMusic && !m_session->hasLibraryToken()) {
        return;
    }
    setLoading(m_loadingSongs, !opened && m_playlistSongs->count() == 0);
    opened.reset();
    detach(runPlaylistLoad(playlist, m_songLoad.renew()));
}

QCoro::Task<> LibraryStore::runPlaylistLoad(Playlist playlist, CancelToken token)
{
    const Destination target {Page::Playlist, playlist.id};
    std::optional<QJsonObject> morePages;
    try {
        QList<Song> loaded;
        if (m_youtubeMusic) {
            QJsonObject request {
                {QStringLiteral("operation"), QStringLiteral("playlist")},
                {QStringLiteral("id"), playlist.id},
            };
            const QJsonObject first = co_await youtubePage(request, token);
            loaded = youtubeSongs(first.value(QStringLiteral("items")).toArray());
            const bool completeOrder = first.value(QStringLiteral("completePlaylistOrder")).toBool();
            const QString cursor = first.value(QStringLiteral("continuation")).toString();
            if (!cursor.isEmpty()) {
                // the first page is shown at once and the rest follow it
                request.insert(QStringLiteral("continuation"), cursor);
                morePages = request;
            }
            if (m_destination == target) {
                m_youtubePlaylistOrderComplete = completeOrder;
                if (completeOrder && cursor.isEmpty()) {
                    QSet<QString> occurrences;
                    for (const Song &song : loaded) occurrences.insert(song.playlistItemId);
                    m_youtubePlaylistOrderComplete = !occurrences.contains(QString()) && occurrences.size() == loaded.size();
                }
                const QString title = first.value(QStringLiteral("title")).toString();
                const QString description = first.value(QStringLiteral("description")).toString();
                const QUrl cover(first.value(QStringLiteral("artworkURL")).toString());
                Playlist updated = selectedPlaylist();
                if (!title.isEmpty()) updated.name = title;
                if (first.contains(QStringLiteral("description"))) updated.description = description;
                if (cover.isValid()) updated.artworkUrl = cover;
                const int headerCount = first.value(QStringLiteral("songCount")).toInt(cursor.isEmpty() ? -1 : updated.songCount);
                updated.songCount = headerCount >= int(loaded.size()) ? headerCount : int(loaded.size());
                recordYoutubePlaylistCount(updated.id, updated.songCount);
                updated.youtubeOwned = updated.youtubeOwned || first.value(QStringLiteral("owned")).toBool();
                const QString privacy = first.value(QStringLiteral("privacy")).toString();
                if (!privacy.isEmpty()) {
                    updated.youtubePrivacy = privacy;
                    updated.isPublic = privacy == QLatin1StringView("PUBLIC");
                }
                m_destination.playlist = updated;
                QList<Playlist> playlists = m_playlistList;
                const auto listed = std::find_if(playlists.begin(), playlists.end(), [&](const Playlist &item) {
                    return item.id == updated.id;
                });
                if (listed != playlists.end() && *listed != updated) {
                    *listed = updated;
                    setPlaylistList(playlists);
                }
                emit selectedPlaylistChanged();
            }
        } else if (playlist.canModify(m_profile.id)) {
            loaded = co_await m_session->withLibraryAccessToken<QList<Song>>(
                [this, id = playlist.id, token](QString accessToken) { return m_session->webApi().playlistSongs(id, accessToken, token); });
        } else {
            // the web api only gives the name and cover of a playlist someone
            // else made, the session still reads its songs
            co_await m_session->ensureFreshPlaybackConnection();
            throwIfCancelled(token);
            loaded = songsFromItems(co_await m_session->core()->playlistJson(playlist.uri));
        }
        throwIfCancelled(token);
        if (!m_youtubeMusic) m_songListCache.save(playlist.id, loaded);
        if (!(m_destination == target)) {
            co_return;
        }
        const int loadedCount = int(loaded.size());
        if (m_youtubeMusic) {
            reconcileYoutubePlaylistPage(loaded, 0);
            if (!morePages) trimPlaylistSongs(loadedCount);
            loaded.clear();
        } else {
            setSongs(loaded);
        }
        setLoading(m_playlistPagesLoading, morePages.has_value());
        setLoading(m_loadingSongs, false);
        if (playlist.isYoutubeMusic()) emit playlistViewChanged();
        if (morePages) {
            co_await appendPlaylistPages(playlist, *morePages, loadedCount, token);
            throwIfCancelled(token);
        }
        m_songLoad.finish(token);
        co_await loadSavedStatuses(loaded);
    } catch (const Cancelled &) {
        co_return;
    } catch (const SpotifyError &error) {
        if (!isCancelled(token) && m_destination == target) {
            setLoading(m_loadingSongs, false);
            reportError(QStringLiteral("Loading songs from \"%1\"").arg(playlist.name), error.message());
        }
    }
    m_songLoad.finish(token);
}

void LibraryStore::selectAlbum(const Album &album)
{
    cancelDetailLoads();
    clearDetailCollectionState();
    const QList<Song> *opened = m_openedAlbums.find(album.id);
    navigate({Page::Album, {}, album});
    m_albumSongs->setCollection(QStringLiteral("album:") + album.id, album.name);
    m_albumSongs->setSongs(opened ? *opened : QList<Song> {});
    if (!m_youtubeMusic && !m_session->hasLibraryToken()) {
        return;
    }
    setLoading(m_loadingSongs, opened == nullptr);
    detach(runAlbumLoad(album, m_songLoad.renew()));
}

QCoro::Task<> LibraryStore::runAlbumLoad(Album album, CancelToken token)
{
    const Destination target {Page::Album, {}, album};
    try {
        QList<Song> loaded;
        if (m_youtubeMusic) {
            const QJsonObject request {
                {QStringLiteral("operation"), QStringLiteral("album")},
                {QStringLiteral("id"), album.id},
            };
            const QJsonObject result = co_await youtubePage(request, token);
            loaded = youtubeSongs(result.value(QStringLiteral("items")).toArray());
            if (m_destination == target) {
                const QString title = result.value(QStringLiteral("title")).toString();
                const QUrl artwork(result.value(QStringLiteral("artworkURL")).toString());
                if (!title.isEmpty()) m_destination.album.name = title;
                if (!artwork.isEmpty()) m_destination.album.artworkUrl = artwork;
                m_destination.album.songCount = int(loaded.size());
                applyAlbumDetails(result);
                emit browseDetailsChanged();
            }
        } else {
            loaded = co_await m_session->withLibraryAccessToken<QList<Song>>(
                [this, album, token](QString accessToken) { return m_session->webApi().albumSongs(album, accessToken, token); });
        }
        throwIfCancelled(token);
        if (!(m_destination == target)) {
            co_return;
        }
        m_albumSongs->setSongs(loaded);
        m_openedAlbums.insert(album.id, loaded);
        setLoading(m_loadingSongs, false);
        m_songLoad.finish(token);
        co_await loadSavedStatuses(loaded);
    } catch (const Cancelled &) {
        co_return;
    } catch (const SpotifyError &error) {
        if (!isCancelled(token) && m_destination == target) {
            setLoading(m_loadingSongs, false);
            reportError(QStringLiteral("Loading \"%1\"").arg(album.name), error.message());
        }
    }
    m_songLoad.finish(token);
}

void LibraryStore::selectArtist(const Artist &artist)
{
    cancelDetailLoads();
    clearDetailCollectionState();
    const ArtistDetail *opened = m_openedArtists.find(artist.id);
    navigate({Page::Artist, {}, {}, artist});
    m_artistAlbums->setItems(opened ? opened->albums : QList<Album> {});
    m_artistTopSongs->setSongs(opened ? opened->topSongs : QList<Song> {});
    m_artistVideos->setSongs(opened ? opened->videos : QList<Song> {});
    m_errors->clear();
    if (!m_youtubeMusic && !m_session->hasLibraryToken()) {
        return;
    }
    setLoading(m_loadingArtist, opened == nullptr);
    detach(runArtistLoad(artist, m_artistLoad.renew()));
}

QCoro::Task<> LibraryStore::runArtistLoad(Artist artist, CancelToken token)
{
    const Destination target {Page::Artist, {}, {}, artist};
    try {
        if (m_youtubeMusic) {
            const QJsonObject request {
                {QStringLiteral("operation"), QStringLiteral("artist")},
                {QStringLiteral("id"), artist.id},
            };
            const QJsonObject result = co_await youtubePage(request, token);
            if (!(m_destination == target)) co_return;
            const QList<Song> songs = youtubeSongs(result.value(QStringLiteral("items")).toArray());
            const QList<Song> videos = youtubeSongs(result.value(QStringLiteral("videos")).toArray());
            const QList<Album> albums = youtubeCards<Album>(result.value(QStringLiteral("albums")).toArray(), youtubeAlbum);
            const QString title = result.value(QStringLiteral("title")).toString();
            const QUrl artwork(result.value(QStringLiteral("artworkURL")).toString());
            if (!title.isEmpty()) m_destination.artist.name = title;
            if (!artwork.isEmpty()) m_destination.artist.artworkUrl = artwork;
            applyArtistDetails(result);
            emit browseDetailsChanged();
            m_artistTopSongs->setSongs(songs);
            m_artistVideos->setSongs(videos);
            m_artistAlbums->setItems(albums);
            m_openedArtists.insert(artist.id, {songs, albums, videos});
            setLoading(m_loadingArtist, false);
            m_artistLoad.finish(token);
            co_return;
        }
        // top tracks are the reason you open an artist. albums still load if
        // they fail. the web api no longer has them, the session does
        QList<Song> topSongs;
        bool topSongsLoaded = false;
        try {
            co_await m_session->ensureFreshPlaybackConnection();
            throwIfCancelled(token);
            topSongs = songsFromTopTracks(
                co_await m_session->core()->artistTopTracksJson(QStringLiteral("spotify:artist:%1").arg(artist.id)));
            topSongsLoaded = true;
        } catch (const SpotifyError &error) {
            qCWarning(lcLibrary).noquote() << "loading top songs for" << artist.name << ':' << error.message();
        }
        throwIfCancelled(token);
        if (!(m_destination == target)) {
            co_return;
        }
        if (topSongsLoaded) {
            m_artistTopSongs->setSongs(topSongs);
            m_openedArtists.insert(artist.id, {topSongs, m_artistAlbums->items(), {}});
            co_await loadSavedStatuses(topSongs);
            throwIfCancelled(token);
        }

        const QList<Album> albums = co_await m_session->withLibraryAccessToken<QList<Album>>(
            [this, artist, token](QString accessToken) { return m_session->webApi().artistAlbums(artist, accessToken, token); });
        throwIfCancelled(token);
        if (!(m_destination == target)) {
            co_return;
        }
        m_artistAlbums->setItems(albums);
        m_openedArtists.insert(artist.id, {m_artistTopSongs->songs(), albums, {}});
        setLoading(m_loadingArtist, false);
    } catch (const Cancelled &) {
        co_return;
    } catch (const SpotifyError &error) {
        if (!isCancelled(token) && m_destination == target) {
            setLoading(m_loadingArtist, false);
            reportError(QStringLiteral("Loading %1").arg(artist.name), error.message());
        }
    }
    m_artistLoad.finish(token);
}

void LibraryStore::goToAlbum(const Song &song)
{
    detach(runSongNavigation(song, true, m_songNavigation.renew()));
}

void LibraryStore::goToArtist(const Song &song)
{
    detach(runSongNavigation(song, false, m_songNavigation.renew()));
}

QCoro::Task<> LibraryStore::runSongNavigation(Song song, bool toAlbum, CancelToken token)
{
    const QPointer<LibraryStore> owner(this);
    try {
        if (m_youtubeMusic && isYoutubeTrack(song.uri)) {
            if (toAlbum) {
                const Album album = song.albumDestination();
                if (album.isValid()) {
                    selectAlbum(album);
                } else {
                    m_errors->show(tr("YouTube Music did not return an album for this track."));
                }
            } else {
                Artist artist = song.primaryArtist();
                if (!artist.isValid()) {
                    if (const auto link = parseYouTubeMusicLink(song.uri)) {
                        const QJsonObject request {
                            {QStringLiteral("operation"), QStringLiteral("track")},
                            {QStringLiteral("id"), link->id},
                            {QStringLiteral("allowMissing"), true},
                        };
                        const QJsonObject result = co_await youtubePage(request, token);
                        const auto tracks = youtubeSongs(result.value(QStringLiteral("items")).toArray());
                        const auto exact = std::find_if(tracks.cbegin(), tracks.cend(), [&song](const Song &item) {
                            return item.uri == song.uri;
                        });
                        if (exact != tracks.cend()) artist = exact->primaryArtist();
                    }
                }
                if (!artist.isValid() && !song.artists.isEmpty()) {
                    const QJsonObject request {
                        {QStringLiteral("operation"), QStringLiteral("search")},
                        {QStringLiteral("query"), song.artists},
                        {QStringLiteral("all"), true},
                    };
                    const QJsonObject result = co_await youtubePage(request, token);
                    const auto matches = youtubeCards<Artist>(result.value(QStringLiteral("artists")).toArray(), Artist::fromJson);
                    const auto exact = std::find_if(matches.cbegin(), matches.cend(), [&song](const auto &item) {
                        return item.name.compare(song.artists, Qt::CaseInsensitive) == 0;
                    });
                    if (exact != matches.cend() && std::none_of(std::next(exact), matches.cend(), [&song](const Artist &item) {
                        return item.name.compare(song.artists, Qt::CaseInsensitive) == 0;
                    })) artist = *exact;
                }
                if (artist.isValid()) {
                    selectArtist(artist);
                } else {
                    m_errors->show(tr("YouTube Music did not return an artist for this track."));
                }
            }
            if (owner) m_songNavigation.finish(token);
            co_return;
        }
        if (toAlbum) {
            Album album = song.albumDestination();
            if (!album.isValid()) {
                const Song resolved = co_await m_session->withLibraryAccessToken<Song>(
                    [this, id = song.spotifyId()](QString accessToken) { return m_session->webApi().song(id, accessToken); });
                if (!owner) co_return;
                throwIfCancelled(token);
                album = resolved.albumDestination();
                if (!album.isValid()) {
                    throw SpotifyError::invalidData(QStringLiteral("Spotify did not return an album for this track."));
                }
            }
            selectAlbum(album);
        } else {
            Artist artist = song.primaryArtist();
            if (!artist.isValid()) {
                const Song resolved = co_await m_session->withLibraryAccessToken<Song>(
                    [this, id = song.spotifyId()](QString accessToken) { return m_session->webApi().song(id, accessToken); });
                if (!owner) co_return;
                throwIfCancelled(token);
                artist = resolved.primaryArtist();
                if (!artist.isValid()) {
                    throw SpotifyError::invalidData(QStringLiteral("Spotify did not return an artist for this track."));
                }
            }
            selectArtist(artist);
        }
    } catch (const Cancelled &) {
    } catch (const SpotifyError &error) {
        if (owner && !isCancelled(token)) {
            reportError(QStringLiteral("Opening %1 for %2").arg(toAlbum ? QStringLiteral("album") : QStringLiteral("artist"), song.uri),
                        error.message());
        }
    }
    if (owner) m_songNavigation.finish(token);
}

void LibraryStore::openYoutubeMusicLink(const QString &text)
{
    if (!m_youtubeMusic || page() != Page::Search || text != m_searchQuery) return;
    const auto link = parseYouTubeMusicLink(text);
    if (!link) {
        m_errors->show(tr("This YouTube Music link is unsupported."));
        return;
    }
    setSearchFilter(SearchFilter::All);
    using Kind = YouTubeMusicLink::Kind;
    switch (link->kind) {
    case Kind::Track:
        setLoading(m_searching, true);
        detach(loadYoutubeLinkedTrack(link->id, m_search.renew()));
        break;
    case Kind::Album: {
        Album album;
        album.id = link->id;
        album.name = tr("Album");
        album.uri = QStringLiteral("youtube:album:") + album.id;
        selectAlbum(album);
        break;
    }
    case Kind::Artist: {
        Artist artist;
        artist.id = link->id;
        artist.name = tr("Artist");
        artist.uri = QStringLiteral("youtube:artist:") + artist.id;
        selectArtist(artist);
        break;
    }
    case Kind::Playlist: {
        Playlist playlist;
        playlist.id = link->id;
        if (playlist.id.startsWith(QLatin1StringView("VL"))) playlist.id.remove(0, 2);
        playlist.name = tr("Playlist");
        playlist.uri = QStringLiteral("youtube:playlist:") + playlist.id;
        selectPlaylist(playlist);
        break;
    }
    }
}

QString LibraryStore::selectedYoutubePlaylistLink() const
{
    const Playlist playlist = selectedPlaylist();
    if (!m_youtubeMusic || !playlist.isValid() || playlist.isLocal() || playlist.isSmart()) return {};
    return youtubeMusicShareLink(YouTubeMusicLink::Kind::Playlist, playlist.id);
}

QCoro::Task<> LibraryStore::loadYoutubeLinkedTrack(QString id, CancelToken token)
{
    const QPointer<LibraryStore> owner(this);
    const QJsonObject request {{QStringLiteral("operation"), QStringLiteral("track")}, {QStringLiteral("id"), id}};
    try {
        const QJsonObject result = co_await youtubePage(request, token);
        m_searchSongs->setSongs(youtubeSongs(result.value(QStringLiteral("items")).toArray()));
        emit searchChanged();
    } catch (const Cancelled &) {
        co_return;
    } catch (const SpotifyError &error) {
        if (owner && !isCancelled(token)) reportError(tr("Opening YouTube Music link"), error.message());
    }
    if (owner && !isCancelled(token)) {
        setLoading(m_searching, false);
        m_search.finish(token);
    }
}

QCoro::Task<> LibraryStore::runLinkNavigation(SpotifyLink link, CancelToken token)
{
    try {
        switch (link.kind) {
        case SpotifyLink::Kind::Track: {
            const Song song = co_await m_session->withLibraryAccessToken<Song>(
                [session = m_session, id = link.id, token](QString accessToken) { return session->webApi().song(id, accessToken, token); });
            throwIfCancelled(token);
            const Album album = song.albumDestination();
            if (!album.isValid()) {
                throw SpotifyError::invalidData(QStringLiteral("Spotify did not return an album for this track."));
            }
            setLoading(m_searching, false);
            selectAlbum(album);
            break;
        }
        case SpotifyLink::Kind::Album: {
            const Album album = co_await m_session->withLibraryAccessToken<Album>(
                [session = m_session, id = link.id, token](QString accessToken) { return session->webApi().album(id, accessToken, token); });
            throwIfCancelled(token);
            setLoading(m_searching, false);
            selectAlbum(album);
            break;
        }
        case SpotifyLink::Kind::Playlist: {
            const Playlist playlist = co_await m_session->withLibraryAccessToken<Playlist>(
                [session = m_session, id = link.id, token](QString accessToken) { return session->webApi().playlist(id, accessToken, token); });
            throwIfCancelled(token);
            setLoading(m_searching, false);
            selectPlaylist(playlist);
            break;
        }
        case SpotifyLink::Kind::Artist: {
            const Artist artist = co_await m_session->withLibraryAccessToken<Artist>(
                [session = m_session, id = link.id, token](QString accessToken) { return session->webApi().artist(id, accessToken, token); });
            throwIfCancelled(token);
            setLoading(m_searching, false);
            selectArtist(artist);
            break;
        }
        }
        m_search.finish(token);
        setSearchQuery(QString());
    } catch (const Cancelled &) {
        co_return;
    } catch (const SpotifyError &error) {
        if (!isCancelled(token)) {
            setLoading(m_searching, false);
            reportError(QStringLiteral("Opening Spotify link %1").arg(link.id), error.message());
        }
    }
    m_search.finish(token);
}

// --- search ------------------------------------------------------------------------

bool LibraryStore::searchIsCatchphrase() const
{
    return m_searchQuery.trimmed().toLower() == kCatchphrase;
}

bool LibraryStore::searchIsLink() const
{
    const QString query = m_searchQuery.trimmed();
    return m_youtubeMusic && (query.startsWith(QLatin1StringView("https://"), Qt::CaseInsensitive)
        || query.startsWith(QLatin1StringView("http://"), Qt::CaseInsensitive)
        || query.startsWith(QLatin1StringView("youtube:"), Qt::CaseInsensitive));
}

bool LibraryStore::hasSearchResults() const
{
    return m_searchSongs->count() > 0 || m_searchAlbums->count() > 0 || m_searchArtists->count() > 0
        || m_searchPlaylists->count() > 0;
}

void LibraryStore::clearSearchResults()
{
    m_searchSongs->clear();
    m_searchAlbums->setItems({});
    m_searchArtists->setItems({});
    m_searchPlaylists->setItems({});
    setLoading(m_searching, false);
}

void LibraryStore::clearYoutubeSearchState()
{
    m_search.cancel();
    m_searchSuggestionLoad.cancel();
    m_searchSuggestions.clear();
    m_searchNextCursor.clear();
    m_searchFailed = false;
    setLoading(m_loadingMoreSearch, false);
}

void LibraryStore::restartYoutubeSearch()
{
    m_search.cancel();
    m_searchNextCursor.clear();
    m_searchFailed = false;
    setLoading(m_loadingMoreSearch, false);
    clearSearchResults();
    const QString term = m_searchQuery.trimmed();
    if (!term.isEmpty() && !searchIsCatchphrase() && !searchIsLink()) {
        setLoading(m_searching, true);
        detach(runSearch(term, m_search.renew()));
    }
    emit searchChanged();
}

void LibraryStore::setSearchFilter(SearchFilter filter)
{
    if (!m_youtubeMusic || filter == m_searchFilter
        || filter < SearchFilter::All || filter > SearchFilter::Playlists) {
        return;
    }
    m_searchFilter = filter;
    restartYoutubeSearch();
}

void LibraryStore::loadMoreSearch()
{
    if (!m_youtubeMusic || m_searching || m_loadingMoreSearch || !canLoadMoreSearch()) return;
    setLoading(m_loadingMoreSearch, true);
    detach(runSearch(m_searchQuery.trimmed(), m_search.renew(), m_searchNextCursor));
}

void LibraryStore::retrySearch()
{
    if (m_youtubeMusic && m_searchFailed) restartYoutubeSearch();
}

void LibraryStore::useSearchSuggestion(const QString &suggestion)
{
    if (!m_searchSuggestions.contains(suggestion)) return;
    setSearchQuery(suggestion);
    m_searchSuggestionLoad.cancel();
    m_searchSuggestions.clear();
    emit searchChanged();
}

void LibraryStore::setSearchQuery(const QString &query)
{
    if (m_searchQuery == query) {
        return;
    }
    m_searchQuery = query;
    m_search.cancel();

    const QString trimmed = query.trimmed();
    if (m_youtubeMusic) {
        clearYoutubeSearchState();
        restartYoutubeSearch();
        if (!trimmed.isEmpty() && !searchIsCatchphrase() && !searchIsLink()) {
            detach(loadSearchSuggestions(trimmed, m_searchSuggestionLoad.renew()));
        }
        return;
    }
    if (trimmed.isEmpty() || searchIsCatchphrase()) {
        clearSearchResults();
    } else if (!m_session->hasLibraryToken()) {
        m_errors->show(QStringLiteral("Connect your Spotify library to search the catalog."));
    } else if (const auto link = parseSpotifyLink(trimmed)) {
        clearSearchResults();
        setLoading(m_searching, true);
        detach(runLinkNavigation(*link, m_search.renew()));
    } else {
        setLoading(m_searching, true);
        detach(runSearch(trimmed, m_search.renew()));
    }
    emit searchChanged();
}

QCoro::Task<> LibraryStore::loadSearchSuggestions(QString query, CancelToken token)
{
    const QPointer<LibraryStore> owner(this);
    try {
        co_await QCoro::sleepFor(std::chrono::milliseconds(200));
        if (!owner) co_return;
        throwIfCancelled(token);
        const QJsonObject request {
            {QStringLiteral("operation"), QStringLiteral("searchSuggestions")},
            {QStringLiteral("query"), query},
        };
        const QJsonObject page = co_await youtubePage(request, token);
        if (!owner) co_return;
        throwIfCancelled(token);
        QStringList suggestions;
        for (const QJsonValue &item : page.value(QStringLiteral("items")).toArray()) {
            if (item.isString() && item.toString() != query) suggestions.append(item.toString());
        }
        m_searchSuggestions = std::move(suggestions);
        emit searchChanged();
    } catch (const Cancelled &) {
        co_return;
    } catch (const SpotifyError &) {
        // Suggestions are optional and the search request reports its own errors.
    }
    if (owner) m_searchSuggestionLoad.finish(token);
}

QCoro::Task<> LibraryStore::runSearch(QString query, CancelToken token, QString continuation)
{
    const QPointer<LibraryStore> owner(this);
    const SearchFilter filter = m_searchFilter;
    const bool more = !continuation.isEmpty();
    try {
        if (!more) co_await QCoro::sleepFor(std::chrono::milliseconds(350));
        if (!owner) co_return;
        throwIfCancelled(token);
        SearchResults results;
        if (m_youtubeMusic) {
            static const QString filters[] {
                QStringLiteral("all"), QStringLiteral("songs"), QStringLiteral("albums"),
                QStringLiteral("artists"), QStringLiteral("playlists"),
            };
            QJsonObject request {
                {QStringLiteral("operation"), QStringLiteral("search")},
                {QStringLiteral("query"), query},
                {QStringLiteral("filter"), filters[static_cast<size_t>(filter)]},
            };
            if (more) request.insert(QStringLiteral("continuation"), continuation);
            const QJsonObject page = co_await youtubePage(request, token);
            if (!owner) co_return;
            throwIfCancelled(token);
            const QJsonArray items = page.value(QStringLiteral("items")).toArray();
            switch (filter) {
            case SearchFilter::All:
                results.songs = youtubeSongs(items);
                results.albums = youtubeCards<Album>(page.value(QStringLiteral("albums")).toArray(), youtubeAlbum);
                results.artists = youtubeCards<Artist>(page.value(QStringLiteral("artists")).toArray(), Artist::fromJson);
                results.playlists = youtubeCards<Playlist>(page.value(QStringLiteral("playlists")).toArray(), youtubePlaylist);
                break;
            case SearchFilter::Songs: results.songs = youtubeSongs(items); break;
            case SearchFilter::Albums: results.albums = youtubeCards<Album>(items, youtubeAlbum); break;
            case SearchFilter::Artists: results.artists = youtubeCards<Artist>(items, Artist::fromJson); break;
            case SearchFilter::Playlists: results.playlists = youtubeCards<Playlist>(items, youtubePlaylist); break;
            }
            const QString next = page.value(QStringLiteral("continuation")).toString();
            m_searchNextCursor = filter != SearchFilter::All && next != continuation ? next : QString();
        } else {
            results = co_await m_session->withLibraryAccessToken<SearchResults>(
                [session = m_session, query, token](QString accessToken) { return session->webApi().search(query, accessToken, token); });
        }
        if (!owner) co_return;
        throwIfCancelled(token);
        m_searchSongs->setSongs(more ? appendSearchPage(m_searchSongs->songs(), results.songs) : results.songs);
        m_searchAlbums->setItems(more ? appendSearchPage(m_searchAlbums->items(), results.albums) : results.albums);
        m_searchArtists->setItems(more ? appendSearchPage(m_searchArtists->items(), results.artists) : results.artists);
        m_searchPlaylists->setItems(more ? appendSearchPage(m_searchPlaylists->items(), results.playlists) : results.playlists);
        setLoading(m_searching, false);
        setLoading(m_loadingMoreSearch, false);
        emit searchChanged();
        m_search.finish(token);
        co_await loadSavedStatuses(results.songs);
    } catch (const Cancelled &) {
        co_return;
    } catch (const SpotifyError &error) {
        if (owner && !isCancelled(token)) {
            setLoading(m_searching, false);
            setLoading(m_loadingMoreSearch, false);
            if (m_youtubeMusic) {
                m_searchFailed = !more;
                emit searchChanged();
                reportError(tr("Searching YouTube Music…"), error.message());
            } else {
                reportError(QStringLiteral("Searching for \"%1\"").arg(query), error.message());
            }
        }
    }
    if (owner) m_search.finish(token);
}

void LibraryStore::recordSearchPlayback(const Song &song)
{
    recordRecentSearch(m_searchQuery);
    QList<Song> history = m_searchHistory->songs();
    history.removeIf([&](const Song &item) { return item.uri == song.uri; });
    history.prepend(song);
    if (history.size() > kSearchHistoryLimit) {
        history.resize(kSearchHistoryLimit);
    }
    setSearchHistory(history);
    persistSearchHistory();
}

void LibraryStore::clearSearchHistory()
{
    setSearchHistory({});
    persistSearchHistory();
}

void LibraryStore::setSearchHistory(const QList<Song> &songs)
{
    m_searchHistory->setSongs(songs);
    m_searchHistoryPreview->setSongs(songs.mid(0, 8));
}

void LibraryStore::persistSearchHistory()
{
    QJsonArray array;
    for (const Song &song : m_searchHistory->songs()) {
        array.append(song.toJson());
    }
    m_settings->setValue(kSearchHistoryKey, QJsonDocument(array).toJson(QJsonDocument::Compact));
}

// --- saved songs and pins ------------------------------------------------------------

void LibraryStore::togglePinned(const Playlist &playlist)
{
    if (m_pinnedIds.contains(playlist.id)) {
        m_pinnedIds.remove(playlist.id);
    } else {
        m_pinnedIds.insert(playlist.id);
    }
    persistPins();
    refreshPinnedPlaylists();
    ++m_pinsRevision;
    emit pinsChanged();
}

void LibraryStore::toggleSaved(const Song &song)
{
    if (m_youtubeMusic && isYoutubeTrack(song.uri)) {
        if (!m_youtubeSignedIn) {
            m_errors->show(tr("Sign in to YouTube Music to save songs."));
            return;
        }
        if (song.albumId.isEmpty()) {
            m_errors->show(tr("This song has no album information for saving."));
            return;
        }
        if (!m_pendingSavedUris.contains(song.uri)) {
            m_pendingSavedUris.insert(song.uri);
            ++m_savedStatusRevision;
            detach(runYoutubeToggle(song, YoutubeChange::Saved, !isSaved(song.uri), m_youtubeGeneration));
        }
        return;
    }
    if (!m_session->hasFullLibraryAccess()) {
        m_errors->show(QStringLiteral("Reconnect your library once to enable saved songs and playlist editing."));
        return;
    }
    if (!m_session->hasLibraryToken()) {
        m_errors->show(QStringLiteral("Connect your Spotify library to save songs."));
        return;
    }
    // never send contradictory save and remove requests for the same song.
    if (m_pendingSavedUris.contains(song.uri)) {
        return;
    }
    m_pendingSavedUris.insert(song.uri);
    ++m_savedStatusRevision;

    const bool shouldSave = !m_savedUris.contains(song.uri);
    if (shouldSave) {
        m_savedUris.insert(song.uri);
        const QList<Song> &saved = m_savedSongs->songs();
        if (std::none_of(saved.begin(), saved.end(), [&](const Song &item) { return item.uri == song.uri; })) {
            QList<Song> updated = saved;
            updated.prepend(song);
            m_savedSongs->setSongs(updated);
        }
    } else {
        m_savedUris.remove(song.uri);
        m_savedSongs->removeAll([&](const Song &item) { return item.uri == song.uri; });
    }
    adjustSavedSongTotal(shouldSave ? 1 : -1);
    ++m_savedRevision;
    emit savedChanged();
    detach(runToggleSaved(song, shouldSave, m_session->generation()));
}

QCoro::Task<> LibraryStore::runToggleSaved(Song song, bool shouldSave, quint64 generation)
{
    try {
        co_await m_session->withLibraryAccessToken<void>([this, shouldSave, uri = song.uri](QString accessToken) {
            return m_session->webApi().setSaved(shouldSave, uri, accessToken);
        });
    } catch (const Cancelled &) {
        co_return;
    } catch (const SpotifyError &error) {
        if (shouldSave) {
            m_savedUris.remove(song.uri);
            m_savedSongs->removeAll([&](const Song &item) { return item.uri == song.uri; });
        } else {
            m_savedUris.insert(song.uri);
            QList<Song> updated = m_savedSongs->songs();
            updated.prepend(song);
            m_savedSongs->setSongs(updated);
        }
        adjustSavedSongTotal(shouldSave ? -1 : 1);
        ++m_savedRevision;
        emit savedChanged();
        reportError(QStringLiteral("Updating saved songs"), error.message());
    }
    if (generation == m_session->generation()) {
        m_pendingSavedUris.remove(song.uri);
    }
}

QCoro::Task<> LibraryStore::loadSavedStatuses(QList<Song> songs)
{
    if (m_youtubeMusic || m_session->libraryNeedsAuthorizationUpgrade() || !m_session->hasLibraryToken() || songs.isEmpty()) {
        co_return;
    }
    const int revision = m_savedStatusRevision;
    const QSet<QString> pendingAtRequest = m_pendingSavedUris;
    QStringList uris;
    for (const Song &song : songs) {
        uris.append(song.uri);
    }
    try {
        const QHash<QString, bool> statuses = co_await m_session->withLibraryAccessToken<QHash<QString, bool>>(
            [this, uris](QString accessToken) { return m_session->webApi().savedStatuses(uris, accessToken); });
        if (revision != m_savedStatusRevision) {
            co_return;
        }
        bool changed = false;
        for (auto status = statuses.cbegin(); status != statuses.cend(); ++status) {
            if (m_pendingSavedUris.contains(status.key()) || pendingAtRequest.contains(status.key())) {
                continue;
            }
            if (status.value() && !m_savedUris.contains(status.key())) {
                m_savedUris.insert(status.key());
                changed = true;
            } else if (!status.value() && m_savedUris.remove(status.key())) {
                changed = true;
            }
        }
        if (changed) {
            ++m_savedRevision;
            emit savedChanged();
        }
    } catch (const Cancelled &) {
    } catch (const SpotifyError &error) {
        qCInfo(lcLibrary).noquote() << "checking saved songs:" << error.message();
    }
}


// YouTube Music uses the same models and destinations as the rest of the store.

QCoro::Task<QJsonObject> LibraryStore::youtubePage(QJsonObject request, CancelToken token)
{
    const QPointer<LibraryStore> owner(this);
    const quint64 generation = m_youtubeGeneration;
    throwIfCancelled(token);
    QByteArray result;
    try {
        result = co_await m_session->core()->youtubeRequestBytes(QJsonDocument(request).toJson(QJsonDocument::Compact), token);
    } catch (const SpotifyError &) {
        throwIfCancelled(token);
        if (!owner || generation != m_youtubeGeneration) throw Cancelled();
        throw;
    }
    throwIfCancelled(token);
    if (!owner || generation != m_youtubeGeneration) throw Cancelled();
    QJsonParseError error;
    const QJsonDocument document = QJsonDocument::fromJson(result, &error);
    if (error.error != QJsonParseError::NoError || !document.isObject()) {
        throw SpotifyError(SpotifyError::Kind::InvalidResponse, tr("Could not read the YouTube Music response."));
    }
    co_return document.object();
}

QCoro::Task<QJsonArray> LibraryStore::youtubePages(QJsonObject request, CancelToken token, int pageLimit,
                                                 bool *completePlaylistOrder)
{
    QJsonArray items;
    QSet<QString> seen;
    int count = 0;
    for (;;) {
        const QString cursor = request.value(QStringLiteral("continuation")).toString();
        if (!cursor.isEmpty()) {
            if (seen.contains(cursor)) {
                throw SpotifyError(SpotifyError::Kind::InvalidResponse, tr("YouTube Music repeated a page."));
            }
            seen.insert(cursor);
        }
        const QJsonObject page = co_await youtubePage(request, token);
        if (completePlaylistOrder && !page.value(QStringLiteral("completePlaylistOrder")).toBool()) {
            *completePlaylistOrder = false;
        }
        const QJsonArray rows = page.value(QStringLiteral("items")).toArray();
        for (const QJsonValue &row : rows) items.append(row);
        ++count;
        const QString next = page.value(QStringLiteral("continuation")).toString();
        if (next.isEmpty() || (pageLimit > 0 && count >= pageLimit)) break;
        request.insert(QStringLiteral("continuation"), next);
    }
    co_return items;
}

QList<Song> LibraryStore::youtubeSongs(const QJsonArray &items)
{
    QList<Song> songs;
    bool changed = false;
    const auto update = [&changed](QSet<QString> &set, const QString &uri, const QJsonValue &state) {
        if (!state.isBool() || state.toBool() == set.contains(uri)) return;
        if (state.toBool()) set.insert(uri);
        else set.remove(uri);
        changed = true;
    };
    for (const QJsonValue &value : items) {
        const QJsonObject row = value.toObject();
        Song song = Song::fromJson(row);
        if (!isYoutubeTrack(song.uri)) continue;
        if (m_youtubeSignedIn) {
            if (!m_pendingSavedUris.contains(song.uri)) update(m_savedUris, song.uri, row.value(QStringLiteral("saved")));
            if (!m_pendingLikedUris.contains(song.uri)) {
                update(m_likedUris, song.uri, row.value(QStringLiteral("liked")));
                update(m_dislikedUris, song.uri, row.value(QStringLiteral("disliked")));
            }
        }
        songs.append(std::move(song));
    }
    if (changed) {
        ++m_savedRevision;
        emit savedChanged();
    }
    return songs;
}

void LibraryStore::setYoutubeSignedIn(bool signedIn, bool explicitChange)
{
    if (!m_youtubeMusic) return;
    ++m_youtubeGeneration;
    m_youtubeSignedIn = signedIn;
    m_youtubePlaylistMutating = false;
    m_youtubePlaylistOrderComplete = false;
    if (m_savingPlaylist) {
        setLoading(m_savingPlaylist, false);
        emit playlistSaveFinished(false);
    }
    cancelDetailLoads();
    m_songNavigation.cancel();
    stopYoutubeRadio();
    m_playlistCountLoad.cancel();
    m_youtubePlaylistCountsAsked.clear();
    if (explicitChange) {
        m_youtubePlaylistCounts.clear();
        QFile::remove(paths::cacheDirectory() + kYoutubePlaylistCountCache);
        QList<Song> searchHistory = m_searchHistory->songs();
        if (searchHistory.removeIf([](const Song &song) { return song.isYoutubeMusic(); }) > 0) {
            setSearchHistory(searchHistory);
            persistSearchHistory();
        }
        clearRecentSearches();
    }
    m_searchQuery.clear();
    clearYoutubeSearchState();
    setLoading(m_searching, false);
    setLoading(m_loadingPlaylists, false);
    setLoading(m_loadingHome, false);
    setLoading(m_loadingSavedSongs, false);
    clearYoutubeHomePaging();
    m_hasLoadedHome = m_hasLoadedSavedSongs = m_hasLoadedLikedSongs = false;
    m_savedSongTotal = -1;
    m_savedUris.clear();
    m_likedUris.clear();
    m_dislikedUris.clear();
    m_pendingSavedUris.clear();
    m_pendingLikedUris.clear();
    m_savedSongs->clear();
    m_likedSongs->clear();
    clearSavedSongsFilter();
    m_recentlyPlayed->clear();
    m_recommendedSongs->clear();
    m_recommendedAlbums->setItems({});
    m_recommendedArtists->setItems({});
    m_recommendedPlaylists->setItems({});
    setPlaylistList({});
    m_openedPlaylists.clear();
    m_openedAlbums.clear();
    m_openedArtists.clear();
    m_albumSongs->clear();
    m_artistTopSongs->clear();
    m_artistVideos->clear();
    m_artistAlbums->setItems({});
    if (!isKeptHere(selectedPlaylistId())) setSongs({});
    m_searchSongs->clear();
    m_searchAlbums->setItems({});
    m_searchArtists->setItems({});
    m_searchPlaylists->setItems({});
    m_history.clear();
    m_restoreTarget.reset();
    resetCollections();
    if (explicitChange || !signedIn) setProfile({});
    ++m_savedRevision;
    emit savedChanged();
    emit savedSongTotalChanged();
    emit searchChanged();
    emit youtubeAccountChanged();
    if (page() == Page::LocalTracks || page() == Page::LocalFiles || page() == Page::Stats
        || page() == Page::SmartPlaylists || (page() == Page::Playlist && isKeptHere(selectedPlaylistId()))) {
        emit destinationChanged();
    } else {
        m_destination = {Page::Home};
        showHome();
    }
    if (signedIn) {
        detach(loadPlaylists());
        detach(loadYoutubeAccount(m_youtubeGeneration));
    }
}

void LibraryStore::clearYoutubeHomePaging()
{
    m_youtubeHomeCursor.clear();
    m_youtubeHomeCursors.clear();
    m_youtubeHomeUris.clear();
    emit youtubeHomePagingChanged();
}

void LibraryStore::loadMoreYoutubeHome()
{
    if (m_youtubeMusic && !m_loadingHome && youtubeHomeHasMore()) {
        detach(loadYoutubeHome(m_youtubeGeneration, m_youtubeHomeCursor));
    }
}

void LibraryStore::refreshYoutubeHome()
{
    if (m_youtubeMusic && !m_loadingHome) {
        detach(loadYoutubeHome(m_youtubeGeneration));
    }
}

QCoro::Task<> LibraryStore::loadYoutubeHome(quint64 generation, QString continuation)
{
    const QPointer<LibraryStore> owner(this);
    setLoading(m_loadingHome, true);
    try {
        QJsonObject request {{QStringLiteral("operation"), QStringLiteral("home")}};
        const bool append = !continuation.isEmpty();
        if (append) request.insert(QStringLiteral("continuation"), continuation);
        const QJsonObject page = co_await youtubePage(request);
        if (!owner || generation != m_youtubeGeneration) co_return;
        if (!append) clearYoutubeHomePaging();
        QList<Album> albums = append ? m_recommendedAlbums->items() : QList<Album>{};
        QList<Artist> artists = append ? m_recommendedArtists->items() : QList<Artist>{};
        QList<Playlist> playlists = append ? m_recommendedPlaylists->items() : QList<Playlist>{};
        QJsonArray songs;
        for (const QJsonValue &shelf : page.value(QStringLiteral("shelves")).toArray()) {
            const QJsonArray cards = shelf.toObject().value(QStringLiteral("items")).toArray();
            for (const QJsonValue &value : cards) {
                const QJsonObject row = value.toObject();
                const QString kind = row.value(QStringLiteral("kind")).toString();
                const QJsonObject item = kind == QLatin1StringView("song")
                    ? row.value(QStringLiteral("song")).toObject() : row;
                const QString uri = item.value(QStringLiteral("uri")).toString();
                if (uri.isEmpty() || m_youtubeHomeUris.contains(uri)) continue;
                m_youtubeHomeUris.insert(uri);
                if (kind == QLatin1StringView("song")) songs.append(item);
                else if (kind == QLatin1StringView("album")) albums.append(youtubeAlbum(item));
                else if (kind == QLatin1StringView("artist")) artists.append(Artist::fromJson(item));
                else if (kind == QLatin1StringView("playlist")) playlists.append(youtubePlaylist(item));
            }
        }
        const QList<Song> pageSongs = youtubeSongs(songs);
        if (append) {
            QList<Song> accumulated = m_recommendedSongs->songs();
            accumulated.append(pageSongs);
            m_recommendedSongs->setSongs(accumulated);
        } else {
            m_recommendedSongs->setSongs(pageSongs);
        }
        m_recommendedAlbums->setItems(albums);
        m_recommendedArtists->setItems(artists);
        m_recommendedPlaylists->setItems(playlists);
        const QString next = page.value(QStringLiteral("continuation")).toString();
        m_youtubeHomeCursor.clear();
        if (!next.isEmpty() && m_youtubeHomeCursors.size() < 24 && !m_youtubeHomeCursors.contains(next)) {
            m_youtubeHomeCursors.insert(next);
            m_youtubeHomeCursor = next;
        }
        emit youtubeHomePagingChanged();
        m_hasLoadedHome = true;
        if (!append && m_youtubeSignedIn) {
            const QJsonObject historyRequest {{QStringLiteral("operation"), QStringLiteral("history")}};
            const QJsonObject history = co_await youtubePage(historyRequest);
            if (owner && generation == m_youtubeGeneration) {
                m_recentlyPlayed->setSongs(youtubeSongs(history.value(QStringLiteral("items")).toArray()));
            }
        }
    } catch (const Cancelled &) {
    } catch (const SpotifyError &error) {
        if (owner && generation == m_youtubeGeneration) reportError(tr("Loading YouTube Music"), error.message());
    }
    if (owner && generation == m_youtubeGeneration) setLoading(m_loadingHome, false);
}

void LibraryStore::showLikedSongs()
{
    if (!m_youtubeMusic) {
        showSavedSongs();
        return;
    }
    cancelDetailLoads();
    Destination target {Page::Songs};
    target.liked = true;
    navigate(target);
    clearSavedSongsFilter();
    if (!m_hasLoadedLikedSongs) detach(loadYoutubeCollection(true));
}

void LibraryStore::refreshYoutubeCollection()
{
    if (m_youtubeMusic && m_youtubeSignedIn && page() == Page::Songs && !m_loadingSavedSongs) {
        detach(loadYoutubeCollection(likedView()));
    }
}

QCoro::Task<> LibraryStore::loadYoutubeCollection(bool liked)
{
    // signed out, the page itself says so and how to connect
    if (!m_youtubeSignedIn || m_loadingSavedSongs) co_return;
    setLoading(m_loadingSavedSongs, true);
    const QPointer<LibraryStore> owner(this);
    const quint64 generation = m_youtubeGeneration;
    const int statusRevision = m_savedStatusRevision;
    bool needsRefresh = false;
    try {
        const QJsonObject request {
            {QStringLiteral("operation"), liked ? QStringLiteral("liked") : QStringLiteral("library")},
        };
        const QJsonArray items = co_await youtubePages(request);
        if (statusRevision != m_savedStatusRevision) {
            needsRefresh = true;
            throw Cancelled();
        }
        QList<Song> songs = youtubeSongs(items);
        auto &target = liked ? m_likedUris : m_savedUris;
        const auto &pending = liked ? m_pendingLikedUris : m_pendingSavedUris;
        const auto *model = liked ? m_likedSongs : m_savedSongs;
        for (const Song &song : model->songs()) {
            if (pending.contains(song.uri) && target.contains(song.uri)
                && std::none_of(songs.cbegin(), songs.cend(), [&song](const auto &row) { return row.uri == song.uri; })) {
                songs.prepend(song);
            }
        }
        const QSet<QString> previous = target;
        target.clear();
        for (const Song &song : songs) {
            if (!pending.contains(song.uri) || previous.contains(song.uri)) target.insert(song.uri);
        }
        songs.removeIf([&target](const Song &song) { return !target.contains(song.uri); });
        if (liked) {
            m_hasLoadedLikedSongs = true;
            m_likedSongs->setSongs(songs);
        } else {
            m_hasLoadedSavedSongs = true;
            m_savedSongs->setSongs(songs);
        }
        ++m_savedRevision;
        emit savedChanged();
    } catch (const Cancelled &) {
    } catch (const SpotifyError &error) {
        if (owner && generation == m_youtubeGeneration) {
            reportError(liked ? tr("Loading liked songs") : tr("Loading saved songs"), error.message());
        }
    }
    if (owner && generation == m_youtubeGeneration) {
        setLoading(m_loadingSavedSongs, false);
        // The other list can be requested while this list is still being loaded.
        if (page() == Page::Songs && (needsRefresh || likedView() != liked)
            && (likedView() ? !m_hasLoadedLikedSongs : !m_hasLoadedSavedSongs)) {
            detach(loadYoutubeCollection(likedView()));
        }
    }
}

void LibraryStore::toggleLiked(const Song &song)
{
    toggleYoutubeRating(song, YoutubeChange::Liked);
}

void LibraryStore::toggleDisliked(const Song &song)
{
    toggleYoutubeRating(song, YoutubeChange::Disliked);
}

void LibraryStore::toggleYoutubeRating(const Song &song, YoutubeChange change)
{
    if (!m_youtubeMusic || !isYoutubeTrack(song.uri)) return;
    if (!m_youtubeSignedIn) {
        m_errors->show(tr("Sign in to YouTube Music to rate songs."));
        return;
    }
    if (!m_pendingLikedUris.contains(song.uri)) {
        m_pendingLikedUris.insert(song.uri);
        ++m_savedStatusRevision;
        const bool desired = change == YoutubeChange::Disliked ? !isDisliked(song.uri) : !isLiked(song.uri);
        detach(runYoutubeToggle(song, change, desired, m_youtubeGeneration));
    }
}

QCoro::Task<> LibraryStore::runYoutubeToggle(Song song, YoutubeChange change, bool desired, quint64 generation)
{
    const QPointer<LibraryStore> owner(this);
    const bool isRating = change != YoutubeChange::Saved;
    const QString state = change == YoutubeChange::Disliked ? QStringLiteral("disliked")
        : isRating ? QStringLiteral("liked") : QStringLiteral("saved");
    const QString operation = isRating
        ? (desired ? (change == YoutubeChange::Disliked ? QStringLiteral("dislike") : QStringLiteral("like"))
                   : QStringLiteral("unlike"))
        : (desired ? QStringLiteral("save") : QStringLiteral("unsave"));
    try {
        const QJsonObject request {
            {QStringLiteral("operation"), operation},
            {QStringLiteral("id"), song.uri},
            {QStringLiteral("albumID"), song.albumId},
        };
        const QJsonObject response = co_await youtubePage(request);
        const auto value = response.value(state);
        if (!value.isBool() || value.toBool() != desired) {
            throw SpotifyError(SpotifyError::Kind::InvalidResponse, tr("YouTube Music did not confirm the change."));
        }
        if (isRating) {
            const auto disliked = response.value(QStringLiteral("disliked"));
            const auto liked = response.value(QStringLiteral("liked"));
            if (!disliked.isBool() || !liked.isBool() || (disliked.toBool() && liked.toBool())) {
                throw SpotifyError(SpotifyError::Kind::InvalidResponse, tr("YouTube Music did not confirm the change."));
            }
            if (disliked.toBool()) m_dislikedUris.insert(song.uri);
            else m_dislikedUris.remove(song.uri);
        }
        auto &known = isRating ? m_likedUris : m_savedUris;
        auto *model = isRating ? m_likedSongs : m_savedSongs;
        if (isRating ? response.value(QStringLiteral("liked")).toBool() : desired) {
            known.insert(song.uri);
            QList<Song> items = model->songs();
            if (std::none_of(items.cbegin(), items.cend(), [&song](const auto &row) { return row.uri == song.uri; })) {
                items.prepend(song);
                model->setSongs(items);
            }
        } else {
            known.remove(song.uri);
            model->removeAll([&song](const Song &row) { return row.uri == song.uri; });
        }
        ++m_savedStatusRevision;
        ++m_savedRevision;
        emit savedChanged();
        if (!isRating) emit savedSongTotalChanged();
    } catch (const Cancelled &) {
    } catch (const SpotifyError &error) {
        if (owner && generation == m_youtubeGeneration) reportError(tr("Updating YouTube Music"), error.message());
    }
    if (owner && generation == m_youtubeGeneration) {
        (isRating ? m_pendingLikedUris : m_pendingSavedUris).remove(song.uri);
    }
}

void LibraryStore::startRadio(const Song &song)
{
    if (m_youtubeMusic && m_attachedPlayer && isYoutubeTrack(song.uri)) {
        stopYoutubeRadio();
        YoutubeRadio radio {song.uri, {}, m_attachedPlayer->queueRevision(), {}, {}};
        const quint64 currentSongInstance = m_attachedPlayer->hasSong() ? m_attachedPlayer->currentSong().instanceId : 0;
        detach(runYoutubeRadio(std::move(radio), currentSongInstance, m_radioLoad.renew()));
    }
}

void LibraryStore::stopYoutubeRadio()
{
    m_radioLoad.cancel();
    m_youtubeRadio.reset();
}

void LibraryStore::refillYoutubeRadio()
{
    if (!m_youtubeRadio || !m_attachedPlayer) return;
    if (m_youtubeRadio->queueRevision != m_attachedPlayer->queueRevision()) {
        stopYoutubeRadio();
        return;
    }
    if (m_radioLoad.isRunning() || m_attachedPlayer->repeatMode() != PlaybackController::RepeatMode::Off) return;

    constexpr int refillWhenRemaining = 5;
    const auto &upcoming = m_attachedPlayer->upNext()->songs();
    if (std::count_if(upcoming.cbegin(), upcoming.cend(), [](const Song &song) { return song.isPlayable; })
        <= refillWhenRemaining) {
        detach(runYoutubeRadio(*m_youtubeRadio, 0, m_radioLoad.renew()));
    }
}

QCoro::Task<> LibraryStore::runYoutubeRadio(YoutubeRadio radio, quint64 currentSongInstance, CancelToken token)
{
    const QPointer<LibraryStore> owner(this);
    const QPointer<PlaybackController> player(m_attachedPlayer);
    const bool starting = radio.cursor.isEmpty();
    bool failed = false;
    try {
        QJsonObject request {
            {QStringLiteral("operation"), QStringLiteral("radio")},
            {QStringLiteral("id"), radio.seed},
        };
        QList<Song> tracks;
        constexpr int maxPagesWithoutTracks = 3;
        for (int attempt = 0; attempt < maxPagesWithoutTracks; ++attempt) {
            if (!radio.cursor.isEmpty()) {
                radio.usedCursors.insert(radio.cursor);
                request.insert(QStringLiteral("continuation"), radio.cursor);
            }
            const QJsonObject page = co_await youtubePage(request, token);
            if (!owner || !player || player->queueRevision() != radio.queueRevision) {
                throw Cancelled();
            }
            const quint64 songInstance = player->hasSong() ? player->currentSong().instanceId : 0;
            if (starting && songInstance != currentSongInstance) throw Cancelled();
            tracks = youtubeSongs(page.value(QStringLiteral("items")).toArray());
            tracks.removeIf([&radio](const Song &track) {
                if (!track.isPlayable || radio.seenTracks.contains(track.uri)) return true;
                radio.seenTracks.insert(track.uri);
                return false;
            });
            radio.cursor = page.value(QStringLiteral("continuation")).toString();
            if (radio.usedCursors.contains(radio.cursor)) radio.cursor.clear();
            if (!tracks.isEmpty() || radio.cursor.isEmpty()) break;
        }
        if (!tracks.isEmpty()) {
            if (starting) {
                player->play(tracks.first(), tracks);
                radio.queueRevision = player->queueRevision();
            } else {
                player->appendRadioTracks(radio.queueRevision, tracks);
            }
        }
        throwIfCancelled(token);
        radio.failures = 0;
        if (!tracks.isEmpty() && !radio.cursor.isEmpty()) m_youtubeRadio = std::move(radio);
        else m_youtubeRadio.reset();
    } catch (const Cancelled &) {
        if (owner && !isCancelled(token)) m_youtubeRadio.reset();
    } catch (const SpotifyError &error) {
        if (owner && !isCancelled(token)) {
            failed = true;
            // songs are left to play yet, and it is asked again when the next
            // of them starts
            const auto upcoming = player ? player->upNext()->songs() : QList<Song>();
            if (!starting && m_youtubeRadio && ++m_youtubeRadio->failures < 3
                && std::any_of(upcoming.cbegin(), upcoming.cend(), [](const Song &song) { return song.isPlayable; })) {
                qCInfo(lcLibrary).noquote() << "more of the radio could not be had:" << error.message();
                m_radioLoad.finish(token);
                co_return;
            }
            m_youtubeRadio.reset();
            reportError(starting ? tr("Starting YouTube Music radio") : tr("Loading YouTube Music"), error.message());
        }
    }
    if (owner && !isCancelled(token)) {
        m_radioLoad.finish(token);
        if (!failed) refillYoutubeRadio();
    }
}

// --- loading ---------------------------------------------------------------------------

QCoro::Task<> LibraryStore::loadInitialLibrary()
{
    const QPointer<LibraryStore> owner(this);
    if (m_youtubeMusic) {
        co_await loadHome();
        co_return;
    }
    if (!m_session->hasLibraryToken()) {
        co_return;
    }
    if (!m_session->libraryNeedsAuthorizationUpgrade()) {
        try {
            const Profile profile = co_await m_session->withLibraryAccessToken<Profile>(
                [session = m_session](QString accessToken) { return session->webApi().profile(accessToken); });
            if (!owner) co_return;
            setProfile(profile);
        } catch (const Cancelled &) {
            co_return;
        } catch (const SpotifyError &error) {
            qCWarning(lcLibrary).noquote() << "loading spotify profile:" << error.message();
        }
    }
    if (!owner) co_return;
    co_await loadPlaylists();
    if (owner && !m_session->libraryNeedsAuthorizationUpgrade()) {
        co_await loadHome();
    }
}

QCoro::Task<> LibraryStore::loadPlaylists()
{
    const QPointer<LibraryStore> owner(this);
    if (m_youtubeMusic) {
        if (!m_youtubeSignedIn || m_loadingPlaylists) co_return;
        setLoading(m_loadingPlaylists, true);
        const quint64 generation = m_youtubeGeneration;
        const quint64 revision = m_youtubePlaylistRevision;
        try {
            const QJsonObject request {{QStringLiteral("operation"), QStringLiteral("playlists")}};
            const QJsonArray items = co_await youtubePages(request);
            if (owner && generation == m_youtubeGeneration && revision == m_youtubePlaylistRevision) {
                QList<Playlist> playlists = youtubeCards<Playlist>(items, youtubePlaylist);
                QStringList missingCounts;
                bool countsUpdated = false;
                for (Playlist &playlist : playlists) {
                    const auto existing = std::find_if(m_playlistList.cbegin(), m_playlistList.cend(), [&](const Playlist &item) {
                        return item.id == playlist.id;
                    });
                    if (existing != m_playlistList.cend()) {
                        playlist.description = existing->description;
                        playlist.youtubeOwned = playlist.youtubeOwned || existing->youtubeOwned;
                        playlist.youtubePrivacy = existing->youtubePrivacy;
                        playlist.isPublic = existing->isPublic;
                        if (playlist.songCount < 0 && existing->songCount >= 0) {
                            playlist.songCount = existing->songCount;
                        }
                    }
                    if (playlist.songCount >= 0) {
                        countsUpdated |= rememberYoutubePlaylistCount(playlist.id, playlist.songCount);
                    } else if (m_youtubePlaylistCounts.contains(playlist.id)) {
                        playlist.songCount = m_youtubePlaylistCounts.value(playlist.id);
                    } else if (!m_youtubePlaylistCountsAsked.contains(playlist.id) && missingCounts.size() < 16) {
                        m_youtubePlaylistCountsAsked.insert(playlist.id);
                        missingCounts.append(playlist.id);
                    }
                }
                if (countsUpdated) {
                    saveYoutubePlaylistCounts();
                }
                setPlaylistList(playlists);
                if (!missingCounts.isEmpty()) {
                    detach(fillYoutubePlaylistCounts(std::move(missingCounts), generation, m_playlistCountLoad.renew()));
                }
            }
        } catch (const Cancelled &) {
        } catch (const SpotifyError &error) {
            if (owner && generation == m_youtubeGeneration) reportError(tr("Loading playlists"), error.message());
        }
        if (owner && generation == m_youtubeGeneration) setLoading(m_loadingPlaylists, false);
        co_return;
    }
    if (!m_session->hasLibraryToken() || m_loadingPlaylists) {
        co_return;
    }
    setLoading(m_loadingPlaylists, true);
    const quint64 generation = m_session->generation();
    try {
        const QList<Playlist> playlists = co_await m_session->withLibraryAccessToken<QList<Playlist>>(
            [session = m_session](QString accessToken) { return session->webApi().playlists(accessToken); });
        if (!owner) co_return;
        setPlaylistList(playlists);
        m_session->setLibraryStatus(QStringLiteral("Connected"));
    } catch (const Cancelled &) {
    } catch (const SpotifyError &error) {
        if (!owner) co_return;
        reportError(QStringLiteral("Loading playlists"), error.message());
    }
    if (owner && generation == m_session->generation()) {
        setLoading(m_loadingPlaylists, false);
    }
}

void LibraryStore::retryLoadingPlaylists()
{
    detach(loadPlaylists());
}

QCoro::Task<> LibraryStore::loadHome()
{
    const QPointer<LibraryStore> owner(this);
    if (m_youtubeMusic) {
        if (!m_loadingHome) co_await loadYoutubeHome(m_youtubeGeneration);
        co_return;
    }
    if (m_session->libraryNeedsAuthorizationUpgrade() || !m_session->hasLibraryToken() || m_loadingHome) {
        co_return;
    }
    setLoading(m_loadingHome, true);
    const quint64 generation = m_session->generation();
    // the favourite songs' card counts them, long before their list is opened
    detach(loadSavedSongTotal());
    try {
        const QList<Song> recent = co_await m_session->withLibraryAccessToken<QList<Song>>(
            [session = m_session](QString accessToken) { return session->webApi().recentlyPlayed(accessToken); });
        if (!owner) co_return;
        m_recentlyPlayed->setSongs(recent);
        refreshRecommendations();
        m_hasLoadedHome = true;
        co_await loadSavedStatuses(recent);
    } catch (const Cancelled &) {
    } catch (const SpotifyError &error) {
        qCWarning(lcLibrary).noquote() << "loading recently played songs:" << error.message();
    }
    if (owner && generation == m_session->generation()) {
        setLoading(m_loadingHome, false);
    }
}

QCoro::Task<> LibraryStore::loadSavedSongs()
{
    const QPointer<LibraryStore> owner(this);
    if (m_session->libraryNeedsAuthorizationUpgrade()) {
        m_errors->show(QStringLiteral("Reconnect your library once to enable saved songs and playlist editing."));
        co_return;
    }
    if (!m_session->hasLibraryToken() || m_loadingSavedSongs) {
        co_return;
    }
    setLoading(m_loadingSavedSongs, true);
    const quint64 generation = m_session->generation();
    const int revision = m_savedStatusRevision;
    try {
        const QList<Song> loaded = co_await m_session->withLibraryAccessToken<QList<Song>>(
            [session = m_session](QString accessToken) { return session->webApi().savedSongs(accessToken); });
        if (!owner) co_return;
        if (revision == m_savedStatusRevision) {
            QList<Song> merged;
            for (const Song &song : m_savedSongs->songs()) {
                if (m_pendingSavedUris.contains(song.uri)) {
                    merged.append(song);
                }
            }
            for (const Song &song : loaded) {
                if (!m_pendingSavedUris.contains(song.uri)) {
                    merged.append(song);
                }
            }
            m_savedSongs->setSongs(merged);
            m_songListCache.save(kSavedSongsCacheKey, loaded);
            for (const Song &song : merged) {
                m_savedUris.insert(song.uri);
            }
            m_hasLoadedSavedSongs = true;
            ++m_savedRevision;
            emit savedChanged();
            emit savedSongTotalChanged();
        }
    } catch (const Cancelled &) {
    } catch (const SpotifyError &error) {
        if (!owner) co_return;
        reportError(QStringLiteral("Loading saved songs"), error.message());
    }
    if (owner && generation == m_session->generation()) {
        setLoading(m_loadingSavedSongs, false);
    }
}

QCoro::Task<> LibraryStore::loadSavedSongTotal()
{
    if (m_hasLoadedSavedSongs) {
        co_return;
    }
    const int revision = m_savedStatusRevision;
    try {
        const int total = co_await m_session->withLibraryAccessToken<int>(
            [this](QString accessToken) { return m_session->webApi().savedSongTotal(accessToken); });
        // a song saved or removed meanwhile may or may not be counted in it
        if (revision == m_savedStatusRevision && !m_hasLoadedSavedSongs) {
            m_savedSongTotal = total;
            emit savedSongTotalChanged();
        }
    } catch (const Cancelled &) {
    } catch (const SpotifyError &error) {
        qCWarning(lcLibrary).noquote() << "counting saved songs:" << error.message();
    }
}

void LibraryStore::adjustSavedSongTotal(int delta)
{
    if (!m_hasLoadedSavedSongs && m_savedSongTotal >= 0) {
        m_savedSongTotal = std::max(0, m_savedSongTotal + delta);
        emit savedSongTotalChanged();
    }
}

// --- editing -------------------------------------------------------------------------------

QCoro::Task<QJsonObject> LibraryStore::youtubePlaylistWrite(QJsonObject request, QString context)
{
    if (!m_youtubeSignedIn) {
        m_errors->show(tr("Sign in to YouTube Music to edit playlists."));
        co_return QJsonObject {};
    }
    if (m_youtubePlaylistMutating) {
        m_errors->show(tr("Wait for the current playlist change to finish."));
        co_return QJsonObject {};
    }
    m_youtubePlaylistMutating = true;
    emit playlistViewChanged();
    const QPointer<LibraryStore> owner(this);
    const quint64 generation = m_youtubeGeneration;
    QJsonObject result;
    try {
        result = co_await youtubePage(std::move(request));
        if (owner && generation == m_youtubeGeneration && !result.isEmpty()) {
            ++m_youtubePlaylistRevision;
        }
    } catch (const Cancelled &) {
    } catch (const SpotifyError &error) {
        if (owner && generation == m_youtubeGeneration) reportError(context, error.message());
    }
    if (!owner || generation != m_youtubeGeneration) co_return QJsonObject {};
    m_youtubePlaylistMutating = false;
    emit playlistViewChanged();
    co_return result;
}

void LibraryStore::reloadEditedYoutubePlaylist(const Playlist &playlist)
{
    m_openedPlaylists.remove(playlist.id);
    if (selectedPlaylistId() != playlist.id) return;
    m_youtubePlaylistOrderComplete = false;
    setLoading(m_playlistPagesLoading, false);
    emit playlistViewChanged();
    detach(runPlaylistLoad(playlist, m_songLoad.renew()));
}

void LibraryStore::adjustPlaylistSongCount(const QString &id, int delta)
{
    QList<Playlist> playlists = m_playlistList;
    for (Playlist &playlist : playlists) {
        if (playlist.id == id) {
            if (playlist.songCount < 0) return;
            playlist.songCount = std::max(playlist.songCount + delta, 0);
            if (playlist.isYoutubeMusic()) {
                recordYoutubePlaylistCount(playlist.id, playlist.songCount);
            }
            setPlaylistList(playlists);
            return;
        }
    }
}

void LibraryStore::loadYoutubePlaylistCounts()
{
    QFile file(paths::cacheDirectory() + kYoutubePlaylistCountCache);
    if (!file.open(QIODevice::ReadOnly) || file.size() > kYoutubePlaylistCountCacheBytes) return;
    const auto bytes = readBounded(file, kYoutubePlaylistCountCacheBytes);
    if (!bytes) return;
    const QJsonObject root = QJsonDocument::fromJson(*bytes).object();
    for (auto it = root.begin(); it != root.end(); ++it) {
        if (m_youtubePlaylistCounts.size() >= kYoutubePlaylistCountEntries) break;
        rememberYoutubePlaylistCount(it.key(), it.value().toInt(-1));
    }
}

void LibraryStore::saveYoutubePlaylistCounts() const
{
    const QString dir = paths::cacheDirectory();
    QDir().mkpath(dir);
    QJsonObject root;
    for (auto it = m_youtubePlaylistCounts.cbegin(); it != m_youtubePlaylistCounts.cend(); ++it) {
        if (it.value() >= 0) root.insert(it.key(), it.value());
    }
    QSaveFile file(dir + kYoutubePlaylistCountCache);
    if (!file.open(QIODevice::WriteOnly)) return;
    const QByteArray payload = QJsonDocument(root).toJson(QJsonDocument::Compact);
#ifdef Q_OS_UNIX
    if (!file.setPermissions(QFileDevice::ReadOwner | QFileDevice::WriteOwner)) return;
#endif
    if (file.write(payload) == payload.size()) file.commit();
}

bool LibraryStore::rememberYoutubePlaylistCount(const QString &id, int count)
{
    if (id.isEmpty() || id.size() > 160 || count < 0) return false;
    const auto existing = m_youtubePlaylistCounts.constFind(id);
    if (existing != m_youtubePlaylistCounts.cend()) {
        if (*existing == count) return false;
    } else if (m_youtubePlaylistCounts.size() >= kYoutubePlaylistCountEntries) {
        m_youtubePlaylistCounts.erase(m_youtubePlaylistCounts.cbegin());
    }
    m_youtubePlaylistCounts.insert(id, count);
    return true;
}

void LibraryStore::recordYoutubePlaylistCount(const QString &id, int count)
{
    if (rememberYoutubePlaylistCount(id, count)) saveYoutubePlaylistCounts();
}

QCoro::Task<> LibraryStore::fillYoutubePlaylistCounts(QStringList ids, quint64 generation, CancelToken token)
{
    const QPointer<LibraryStore> owner(this);
    if (!m_youtubeMusic || !m_youtubeSignedIn || ids.isEmpty()) {
        m_playlistCountLoad.finish(token);
        co_return;
    }
    try {
        QJsonArray idArray;
        for (const QString &id : ids) idArray.append(id);
        const QJsonObject request {
            {QStringLiteral("operation"), QStringLiteral("playlistCounts")},
            {QStringLiteral("ids"), idArray},
        };
        const QJsonObject response = co_await youtubePage(request, token);
        if (!owner || generation != m_youtubeGeneration) co_return;
        const QJsonObject counts = response.value(QStringLiteral("counts")).toObject();
        if (!counts.isEmpty()) {
            QList<Playlist> playlists = m_playlistList;
            bool listChanged = false;
            bool cacheChanged = false;
            for (auto it = counts.begin(); it != counts.end(); ++it) {
                const int count = it.value().toInt(-1);
                if (count < 0) continue;
                cacheChanged |= rememberYoutubePlaylistCount(it.key(), count);
                for (Playlist &playlist : playlists) {
                    if (playlist.id == it.key() && playlist.songCount != count) {
                        playlist.songCount = count;
                        listChanged = true;
                    }
                }
            }
            if (cacheChanged) saveYoutubePlaylistCounts();
            if (listChanged) setPlaylistList(playlists);
        }
    } catch (const Cancelled &) {
    } catch (const SpotifyError &error) {
        qCInfo(lcLibrary).noquote() << "youtube playlist counts:" << error.message();
    }
    if (owner) m_playlistCountLoad.finish(token);
}

void LibraryStore::addToPlaylist(const Song &song, const Playlist &playlist)
{
    if (playlist.isLocal()) {
        // what changes shows once the library says so (refreshLocalPlaylist)
        if (!song.isLocalFile()) {
            m_errors->show(QStringLiteral("Only music files on this computer can go in “%1”.").arg(playlist.name));
        } else if (m_localFiles) {
            m_localFiles->addSongs(playlist.id, {song});
        }
        return;
    }
    detach(runAdd(song, playlist));
}

QCoro::Task<> LibraryStore::runAdd(Song song, Playlist playlist)
{
    if (playlist.isYoutubeMusic()) {
        if (!canEditPlaylist(playlist) || !song.isYoutubeMusic()) co_return;
        const QJsonObject result = co_await youtubePlaylistWrite({
            {QStringLiteral("operation"), QStringLiteral("playlistAdd")},
            {QStringLiteral("id"), playlist.id},
            {QStringLiteral("videoId"), song.uri},
        }, tr("Adding to playlist"));
        if (result.value(QStringLiteral("updated")).toBool()) reloadEditedYoutubePlaylist(playlist);
        co_return;
    }
    if (!m_session->hasFullLibraryAccess()) {
        m_errors->show(kReconnectToEdit);
        co_return;
    }
    if (!m_session->hasLibraryToken()) {
        m_errors->show(QStringLiteral("Connect your Spotify library to edit playlists."));
        co_return;
    }
    try {
        co_await m_session->withLibraryAccessToken<void>([this, uri = song.uri, id = playlist.id](QString accessToken) {
            return m_session->webApi().addToPlaylist(uri, id, accessToken);
        });
        if (selectedPlaylistId() == playlist.id) {
            appendPlaylistSongs({song.freshInstance()});
        }
        adjustPlaylistSongCount(playlist.id, 1);
    } catch (const Cancelled &) {
    } catch (const SpotifyError &error) {
        reportError(QStringLiteral("Adding to \"%1\"").arg(playlist.name), error.message());
    }
}

void LibraryStore::removeFromSelectedPlaylist(const Song &song)
{
    const Playlist playlist = selectedPlaylist();
    if (playlist.isLocal()) {
        removeFromLocalPlaylist(song, playlist);
    } else if (playlist.isValid()) {
        detach(runRemove(song, playlist));
    }
}

void LibraryStore::removeFromPlaylist(const Song &song, const Playlist &playlist)
{
    if (playlist.isLocal()) {
        removeFromLocalPlaylist(song, playlist);
        return;
    }
    detach(runRemove(song, playlist));
}

void LibraryStore::removeFromLocalPlaylist(const Song &song, const Playlist &playlist)
{
    if (m_localFiles) {
        m_localFiles->removeSong(playlist.id, song.uri);
    }
}

QCoro::Task<> LibraryStore::runRemove(Song song, Playlist playlist)
{
    if (playlist.isYoutubeMusic()) {
        if (!canEditPlaylist(playlist) || selectedPlaylistId() != playlist.id) co_return;
        const auto &songs = m_playlistSongs->songs();
        const auto occurrence = std::find_if(songs.cbegin(), songs.cend(), [&](const Song &item) {
            return item.isSameInstance(song) && item.uri == song.uri && item.hasPlaylistOccurrence();
        });
        if (occurrence == songs.cend()) co_return;
        const QJsonObject result = co_await youtubePlaylistWrite({
            {QStringLiteral("operation"), QStringLiteral("playlistRemove")},
            {QStringLiteral("id"), playlist.id},
            {QStringLiteral("videoId"), occurrence->uri},
            {QStringLiteral("occurrence"), occurrence->playlistItemId},
        }, tr("Removing from playlist"));
        if (result.value(QStringLiteral("updated")).toBool()) reloadEditedYoutubePlaylist(playlist);
        co_return;
    }
    if (!m_session->hasFullLibraryAccess()) {
        m_errors->show(kReconnectToEdit);
        co_return;
    }
    if (!playlist.canModify(m_profile.id) || !m_session->hasLibraryToken()) {
        co_return;
    }
    try {
        co_await m_session->withLibraryAccessToken<void>([this, uri = song.uri, id = playlist.id](QString accessToken) {
            return m_session->webApi().removeFromPlaylist(uri, id, accessToken);
        });
        // navigation can change while the request is in flight. never remove
        // matching songs from a newly selected playlist.
        if (selectedPlaylistId() == playlist.id) {
            QList<Song> songs = m_playlistSongs->songs();
            const qsizetype before = songs.size();
            songs.removeIf([&](const Song &item) { return item.uri == song.uri; });
            const int removed = int(before - songs.size());
            setSongs(songs);
            adjustPlaylistSongCount(playlist.id, -removed);
        } else {
            co_await loadPlaylists();
        }
    } catch (const Cancelled &) {
    } catch (const SpotifyError &error) {
        reportError(QStringLiteral("Removing from \"%1\"").arg(playlist.name), error.message());
    }
}

QString LibraryStore::reorderFailureMessage(const QString &message, bool forbidden, const Playlist &playlist) const
{
    // spotify answers a refused reorder with the bare word "forbidden".
    if (!forbidden) {
        return message;
    }
    if (playlist.ownerId != m_profile.id) {
        return QStringLiteral("Only the owner can reorder “%1”. You can still add and remove songs.").arg(playlist.name);
    }
    return QStringLiteral("Spotify would not reorder “%1”. Reconnect your library in Settings and try again.").arg(playlist.name);
}

void LibraryStore::moveSongs(int from, int count, int to)
{
    const QList<Song> &songs = m_playlistSongs->songs();
    // a playlist made here is the person's own, and spotify has no say in it
    const Playlist playlist = selectedPlaylist();
    const bool local = playlist.isLocal();
    if (playlist.isYoutubeMusic()) {
        if (!canReorderPlaylist() || count != 1 || from < 0 || from >= songs.size()
            || to < 0 || to > songs.size() || from == to || from + 1 == to) return;
        QJsonObject request {
            {QStringLiteral("operation"), QStringLiteral("playlistMove")},
            {QStringLiteral("id"), playlist.id},
            {QStringLiteral("occurrence"), songs.at(from).playlistItemId},
        };
        if (to < songs.size()) request.insert(QStringLiteral("before"), songs.at(to).playlistItemId);
        detach(runYoutubePlaylistMove(playlist, std::move(request)));
        return;
    }
    if (!local && !m_session->hasFullLibraryAccess()) {
        m_errors->show(kReconnectToEdit);
        return;
    }
    // every refusal below used to be silent, which looked exactly like a
    // broken drag: the row sprang back and nothing else happened.
    if (!playlist.isValid()) {
        m_errors->show(QStringLiteral("Open the playlist once before reordering it."));
        return;
    }
    if (!local && !playlist.canModify(m_profile.id)) {
        m_errors->show(QStringLiteral("“%1” belongs to someone else, so its order cannot be changed.").arg(playlist.name));
        return;
    }
    if (!local && !m_session->hasLibraryRefreshToken()) {
        m_errors->show(kReconnectToEdit);
        return;
    }
    if (count <= 0 || from < 0 || from + count > songs.size() || to < 0 || to > songs.size()) {
        return;
    }

    QList<Song> reordered = songs;
    const QList<Song> moving = reordered.mid(from, count);
    reordered.remove(from, count);
    const int insertAt = to > from ? to - count : to;
    for (int offset = 0; offset < count; ++offset) {
        reordered.insert(insertAt + offset, moving.at(offset));
    }
    const auto uris = [](const QList<Song> &songs) {
        QStringList result;
        for (const Song &song : songs) {
            result.append(song.uri);
        }
        return result;
    };
    if (uris(reordered) == uris(songs)) {
        return;
    }

    const QList<Song> previous = songs;
    // the rows move in place, so the drag lands without the list resetting.
    m_playlistSongs->moveRows(from, count, to);
    if (m_displayedPlaylistSongs == m_projectedPlaylistSongs) refreshDisplayedSongs();
    if (local) {
        if (m_localFiles) {
            m_localFiles->reorder(playlist.id, uris(reordered));
        }
        return;
    }
    detach(runMove(playlist, from, count, to, previous, reordered));
}

QCoro::Task<> LibraryStore::runYoutubePlaylistMove(Playlist playlist, QJsonObject request)
{
    const auto result = co_await youtubePlaylistWrite(std::move(request), tr("Reordering playlist"));
    if (result.value(QStringLiteral("updated")).toBool()) reloadEditedYoutubePlaylist(playlist);
}

QCoro::Task<> LibraryStore::runMove(Playlist playlist, int from, int count, int to, QList<Song> previous, QList<Song> reordered)
{
    QString failure;
    bool forbidden = false;
    try {
        co_await m_session->withLibraryAccessToken<void>([this, id = playlist.id, from, to, count](QString accessToken) {
            return m_session->webApi().reorderPlaylist(id, from, to, count, accessToken);
        });
        co_return;
    } catch (const Cancelled &) {
        co_return;
    } catch (const SpotifyError &error) {
        failure = error.message();
        forbidden = error.kind() == SpotifyError::Kind::Forbidden;
    }
    reportError(QStringLiteral("Reordering \"%1\" (owner %2, collaborative %3)")
                    .arg(playlist.name, playlist.ownerId.isEmpty() ? QStringLiteral("unknown") : playlist.ownerId)
                    .arg(playlist.isCollaborative),
                reorderFailureMessage(failure, forbidden, playlist));
    // put the order back rather than refetching the playlist: the move did not
    // happen, and a full reload throws away the rest of the page's state.
    const auto &songs = m_playlistSongs->songs();
    const bool stillShown = selectedPlaylistId() == playlist.id && songs.size() == reordered.size()
        && std::equal(songs.cbegin(), songs.cend(), reordered.cbegin(),
                      [](const Song &a, const Song &b) { return a.uri == b.uri; });
    if (stillShown) {
        setSongs(previous);
    }
}

void LibraryStore::deletePlaylist(const Playlist &playlist)
{
    if (playlist.isLocal() || playlist.isSmart()) {
        deleteLocalPlaylist(playlist);
        return;
    }
    detach(runDelete(playlist));
}

void LibraryStore::deleteLocalPlaylist(const Playlist &playlist)
{
    if (!isKeptHere(playlist.id)
        || !(playlist.isSmart() ? m_smart->remove(playlist.id) : m_localFiles->deletePlaylist(playlist.id))) {
        return;
    }
    if (m_pinnedIds.remove(playlist.id)) {
        persistPins();
        refreshPinnedPlaylists();
        ++m_pinsRevision;
        emit pinsChanged();
    }
    m_openedPlaylists.remove(playlist.id);
    m_songListCache.remove(playlist.id);
    if (selectedPlaylistId() == playlist.id) {
        setSongs({});
        m_playlistFilterQuery.clear();
        navigate({playlist.isSmart() ? Page::SmartPlaylists : Page::LocalFiles});
    }
    emit playlistDeleted(playlist.id);
}

QCoro::Task<> LibraryStore::runDelete(Playlist playlist)
{
    if (playlist.isYoutubeMusic()) {
        if (!canEditPlaylist(playlist)) co_return;
        const QPointer<LibraryStore> owner(this);
        const quint64 generation = m_youtubeGeneration;
        const auto result = co_await youtubePlaylistWrite({
            {QStringLiteral("operation"), QStringLiteral("playlistDelete")},
            {QStringLiteral("id"), playlist.id},
        }, tr("Deleting playlist"));
        bool deleted = result.value(QStringLiteral("updated")).toBool();
        if (!deleted && owner && generation == m_youtubeGeneration && m_youtubeSignedIn) {
            // A delete the service did not acknowledge may still have happened. One
            // independent read of the library decides; the request is never resent.
            try {
                const QJsonArray rows = co_await youtubePages({{QStringLiteral("operation"), QStringLiteral("playlists")}},
                                                              {}, 40);
                if (!owner || generation != m_youtubeGeneration) co_return;
                const QList<Playlist> listed = youtubeCards<Playlist>(rows, youtubePlaylist);
                deleted = std::none_of(listed.cbegin(), listed.cend(),
                                       [&](const Playlist &item) { return item.id == playlist.id; });
                if (deleted) {
                    m_errors->clear();
                    qCInfo(lcLibrary) << "an unacknowledged playlist delete was confirmed by reading the library";
                }
            } catch (const Cancelled &) {
                co_return;
            } catch (const SpotifyError &error) {
                qCWarning(lcLibrary).noquote() << "confirming a playlist delete:" << error.message();
            }
        }
        if (deleted) {
            m_history.removeIf([&](const Destination &entry) {
                return entry.page == Page::Playlist && entry.playlistId == playlist.id;
            });
            const bool leaving = selectedPlaylistId() == playlist.id;
            if (leaving) cancelDetailLoads();
            removeDeletedPlaylist(playlist);
            // Navigating away may have recorded the deleted destination.
            if (leaving && !m_history.isEmpty() && m_history.last().playlistId == playlist.id) {
                m_history.removeLast();
                emit destinationChanged();
            }
        }
        co_return;
    }
    if (!m_session->hasFullLibraryAccess()) {
        m_errors->show(kReconnectToEdit);
        co_return;
    }
    if (!m_session->hasLibraryToken()) {
        m_errors->show(QStringLiteral("Connect your Spotify library to delete playlists."));
        co_return;
    }
    try {
        co_await m_session->withLibraryAccessToken<void>(
            [this, id = playlist.id](QString accessToken) { return m_session->webApi().deletePlaylist(id, accessToken); });
    } catch (const Cancelled &) {
        co_return;
    } catch (const SpotifyError &error) {
        reportError(QStringLiteral("Deleting \"%1\"").arg(playlist.name), error.message());
        co_return;
    }

    removeDeletedPlaylist(playlist);
}

void LibraryStore::removeDeletedPlaylist(const Playlist &playlist)
{
    QList<Playlist> playlists = m_playlistList;
    playlists.removeIf([&](const Playlist &item) { return item.id == playlist.id; });
    if (m_pinnedIds.remove(playlist.id)) {
        persistPins();
        ++m_pinsRevision;
        emit pinsChanged();
    }
    m_openedPlaylists.remove(playlist.id);
    m_songListCache.remove(playlist.id);
    setPlaylistList(playlists);
    if (selectedPlaylistId() == playlist.id) {
        setSongs({});
        m_playlistFilterQuery.clear();
        navigate({Page::Playlists});
    }
    emit playlistDeleted(playlist.id);
}

void LibraryStore::savePlaylist(bool isNew, const QString &name, const QString &description, bool isPublic,
                                const QByteArray &coverJpeg)
{
    detach(runSave(isNew, name, description, isPublic, coverJpeg));
}

void LibraryStore::saveYoutubePlaylist(bool isNew, const Playlist &playlist, const QString &name,
                                      const QString &description, const QString &privacy)
{
    const Playlist selected = selectedPlaylist();
    if (!isNew && (selected.id != playlist.id || !selected.isYoutubeMusic() || !canEditPlaylist(selected))) {
        emit playlistSaveFinished(false);
        return;
    }
    if (!m_youtubeMusic || m_savingPlaylist) return;
    detach(runSaveYoutubePlaylist(isNew, selected, name, description, privacy));
}

QCoro::Task<> LibraryStore::runSaveYoutubePlaylist(bool isNew, Playlist target, QString name,
                                                 QString description, QString privacy)
{
    setLoading(m_savingPlaylist, true);
    const QPointer<LibraryStore> owner(this);
    const quint64 generation = m_youtubeGeneration;
    QJsonObject request {
        {QStringLiteral("operation"), isNew ? QStringLiteral("playlistCreate") : QStringLiteral("playlistUpdate")},
        {QStringLiteral("title"), name.trimmed()},
        {QStringLiteral("description"), description.trimmed()},
    };
    if (!isNew) request.insert(QStringLiteral("id"), target.id);
    if (!privacy.isEmpty() && (isNew || privacy != target.youtubePrivacy)) {
        request.insert(QStringLiteral("privacy"), privacy);
    }
    const auto result = co_await youtubePlaylistWrite(std::move(request),
        isNew ? tr("Creating playlist") : tr("Updating playlist"));
    if (!owner || generation != m_youtubeGeneration) co_return;

    const QString id = result.value(QStringLiteral("playlistId")).toString();
    const bool ok = isNew ? !id.isEmpty() : result.value(QStringLiteral("updated")).toBool();
    if (ok) {
        if (isNew) {
            target = Playlist {};
            target.id = id;
            target.uri = QStringLiteral("youtube:playlist:") + id;
            target.ownerName = QStringLiteral("YouTube Music");
            target.songCount = 0;
            target.youtubeOwned = true;
            if (privacy.isEmpty()) privacy = QStringLiteral("PRIVATE");
            recordYoutubePlaylistCount(target.id, 0);
        }
        target.name = name.trimmed();
        target.description = description.trimmed();
        if (!privacy.isEmpty()) {
            target.youtubePrivacy = privacy;
            target.isPublic = privacy == QLatin1StringView("PUBLIC");
        }
        QList<Playlist> playlists = m_playlistList;
        const auto existing = std::find_if(playlists.begin(), playlists.end(), [&](const Playlist &item) {
            return item.id == target.id;
        });
        if (existing != playlists.end()) *existing = target;
        else if (isNew) playlists.prepend(target);
        if (selectedPlaylistId() == target.id) m_destination.playlist = target;
        setPlaylistList(playlists);
        if (isNew) selectPlaylist(target);
    } else if (isNew && m_youtubeSignedIn) {
        // A create can reach the service before its acknowledgement is lost.
        // Refresh the visible library before accepting another save.
        co_await loadPlaylists();
        if (!owner || generation != m_youtubeGeneration) co_return;
        m_errors->show(tr("Could not confirm playlist creation. Check your library before trying again."));
    }
    setLoading(m_savingPlaylist, false);
    emit playlistSaveFinished(ok);
}

void LibraryStore::saveLocalPlaylist(bool isNew, const QString &name, const QString &description,
                                     const QByteArray &coverJpeg, const QVariant &firstSong)
{
    const Song song = firstSong.value<Song>();
    bool ok = false;
    if (name.trimmed().isEmpty()) {
        m_errors->show(QStringLiteral("Enter a playlist name."));
    } else if (m_localFiles && isNew) {
        const Playlist created = m_localFiles->createPlaylist(
            name, description, coverJpeg, song.isLocalFile() ? QList<Song> {song} : QList<Song> {});
        ok = created.isValid();
        // opened, as a new spotify playlist is
        if (ok) {
            selectPlaylist(created);
        }
    } else if (m_localFiles) {
        const Playlist target = selectedPlaylist();
        ok = target.isLocal() && m_localFiles->updatePlaylist(target.id, name, description, coverJpeg);
    }
    emit playlistSaveFinished(ok);
}

QCoro::Task<> LibraryStore::runSave(bool isNew, QString name, QString description, bool isPublic, QByteArray coverJpeg)
{
    const auto finish = [this](bool ok) {
        setLoading(m_savingPlaylist, false);
        emit playlistSaveFinished(ok);
    };
    if (!m_session->hasFullLibraryAccess()) {
        m_errors->show(kReconnectToEdit);
        finish(false);
        co_return;
    }
    if (!m_session->hasLibraryToken()) {
        m_errors->show(isNew ? QStringLiteral("Connect your Spotify library to create playlists.") : QString());
        finish(false);
        co_return;
    }
    name = name.trimmed();
    description = description.trimmed();
    if (name.isEmpty()) {
        m_errors->show(QStringLiteral("Enter a playlist name."));
        finish(false);
        co_return;
    }

    setLoading(m_savingPlaylist, true);
    Playlist target;
    try {
        if (isNew) {
            target = co_await m_session->withLibraryAccessToken<Playlist>([this, name, description, isPublic](QString accessToken) {
                return m_session->webApi().createPlaylist(name, description, isPublic, accessToken);
            });
            QList<Playlist> playlists = m_playlistList;
            playlists.prepend(target);
            setPlaylistList(playlists);
            navigate({Page::Playlist, target.id});
            setSongs({});
        } else {
            target = selectedPlaylist();
            if (!target.isValid()) {
                finish(false);
                co_return;
            }
            co_await m_session->withLibraryAccessToken<void>([this, id = target.id, name, description, isPublic](QString accessToken) {
                return m_session->webApi().updatePlaylist(id, name, description, isPublic, accessToken);
            });
            QList<Playlist> playlists = m_playlistList;
            for (Playlist &playlist : playlists) {
                if (playlist.id == target.id) {
                    playlist.name = name;
                    playlist.description = description;
                    playlist.isPublic = isPublic;
                    target = playlist;
                }
            }
            setPlaylistList(playlists);
        }
    } catch (const Cancelled &) {
        finish(false);
        co_return;
    } catch (const SpotifyError &error) {
        reportError(isNew ? QStringLiteral("Creating playlist") : QStringLiteral("Updating playlist"), error.message());
        finish(false);
        co_return;
    }

    // the macos app only uploaded a chosen cover when editing; a new playlist
    // gets its cover too.
    bool ok = true;
    if (!coverJpeg.isEmpty()) {
        ok = co_await uploadCover(target, coverJpeg);
    }
    finish(ok);
}

QCoro::Task<bool> LibraryStore::uploadCover(Playlist playlist, QByteArray jpeg)
{
    if (!playlist.canModify(m_profile.id) || !m_session->hasLibraryToken()) {
        co_return false;
    }
    try {
        co_await m_session->withLibraryAccessToken<void>([this, id = playlist.id, jpeg](QString accessToken) {
            return m_session->webApi().setPlaylistImage(id, jpeg, accessToken);
        });
    } catch (const Cancelled &) {
        co_return false;
    } catch (const SpotifyError &error) {
        reportError(QStringLiteral("Setting the cover for \"%1\"").arg(playlist.name), error.message());
        co_return false;
    }
    detach(refreshCover(playlist));
    co_return true;
}

QCoro::Task<> LibraryStore::refreshCover(Playlist playlist)
{
    // spotify mints a new image url for an uploaded cover once it has processed
    // it, and the old url keeps serving the old picture until then.
    const QUrl staleUrl = playlist.artworkUrl;
    co_await loadPlaylists();
    const auto currentUrl = [&] {
        for (const Playlist &item : m_playlistList) {
            if (item.id == playlist.id) {
                return item.artworkUrl;
            }
        }
        return QUrl();
    };
    if (currentUrl() != staleUrl) {
        co_return;
    }
    co_await QCoro::sleepFor(std::chrono::seconds(4));
    co_await loadPlaylists();
}

// --- logout ------------------------------------------------------------------------------

void LibraryStore::reset()
{
    resetCollections();
    m_pendingSavedUris.clear();
    ++m_savedStatusRevision;
    m_songLoad.cancel();
    m_artistLoad.cancel();
    m_songNavigation.cancel();
    m_search.cancel();
    m_hasLoadedHome = false;
    m_hasLoadedSavedSongs = false;
    m_savedSongTotal = -1;
    emit savedSongTotalChanged();

    setProfile({});
    setPlaylistList({});
    setSongs({});
    m_openedPlaylists.clear();
    m_songListCache.clear();
    m_openedAlbums.clear();
    m_openedArtists.clear();
    m_savedSongs->clear();
    m_recentlyPlayed->clear();
    m_recommendedAlbums->setItems({});
    m_recommendedArtists->setItems({});
    m_albumSongs->clear();
    m_artistAlbums->setItems({});
    m_artistTopSongs->clear();
    m_artistVideos->clear();
    m_searchSongs->clear();
    m_searchAlbums->setItems({});
    m_searchArtists->setItems({});
    m_searchPlaylists->setItems({});
    m_savedUris.clear();
    ++m_savedRevision;

    m_history.clear();
    m_restoreTarget.reset();
    m_destination = {Page::Home};
    m_searchQuery.clear();
    m_playlistFilterQuery.clear();
    m_sortOrder = SortOrder::Playlist;
    m_sortReversed = false;
    refreshDisplayedSongs();
    clearSavedSongsFilter();

    m_loadingPlaylists = m_loadingSongs = m_loadingHome = m_loadingSavedSongs = false;
    m_searching = m_loadingArtist = m_savingPlaylist = false;
    emit loadingChanged();
    emit destinationChanged();
    emit selectedPlaylistChanged();
    emit searchChanged();
    emit savedChanged();
    emit playlistViewChanged();
}

} // namespace swiftify
