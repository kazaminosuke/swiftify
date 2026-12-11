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

#include "app/Paths.h"
#include "core/Async.h"
#include "library/SongQuery.h"
#include "library/CollectionModels.h"
#include "library/SongListCache.h"
#include "library/SongListModel.h"
#include "spotify/SpotifyLink.h"
#include "spotify/SpotifyTypes.h"

#include <QCache>
#include <QHash>
#include <QPointer>
#include <QObject>
#include <QSet>
#include <QStringList>
#include <QtQml/qqmlregistration.h>

#include <optional>

class QQmlEngine;
class QJSEngine;

namespace swiftify {

class ErrorCenter;
class LocalLibrary;
class SmartPlaylists;
class PlaybackController;
class Settings;
class SpotifySession;

/// the last few things of a kind that were opened, keyed by id. bounded on
/// purpose: a playlist can run to thousands of songs. eviction is by insertion
/// order, since the point is to make going back cheap.
template <typename Value>
class RecentlyOpened {
public:
    explicit RecentlyOpened(int limit)
        : m_limit(std::max(1, limit))
    {
    }

    const Value *find(const QString &id) const
    {
        const auto found = m_values.constFind(id);
        return found == m_values.cend() ? nullptr : &found.value();
    }

    void insert(const QString &id, const Value &value)
    {
        m_order.removeAll(id);
        m_values.insert(id, value);
        m_order.append(id);
        while (m_order.size() > m_limit) {
            m_values.remove(m_order.takeFirst());
        }
    }

    void remove(const QString &id)
    {
        m_order.removeAll(id);
        m_values.remove(id);
    }

    void clear()
    {
        m_order.clear();
        m_values.clear();
    }

private:
    int m_limit;
    QStringList m_order;
    QHash<QString, Value> m_values;
};

/// what the user has in spotify and where they are in it: playlists, saved
/// songs, recent plays, search, and the page on screen. the library half of
/// PlayerModel.swift, plus the back history ContentView.swift keeps.
class LibraryStore : public QObject {
    Q_OBJECT
    QML_NAMED_ELEMENT(Library)
    Q_CLASSINFO("RegisterEnumClassesUnscoped", "false")
    QML_SINGLETON

    Q_PROPERTY(Page page READ page NOTIFY destinationChanged FINAL)
    Q_PROPERTY(QString selectedPlaylistId READ selectedPlaylistId NOTIFY destinationChanged FINAL)
    Q_PROPERTY(swiftify::Playlist selectedPlaylist READ selectedPlaylist NOTIFY selectedPlaylistChanged FINAL)
    Q_PROPERTY(bool selectedPlaylistEditable READ isSelectedPlaylistEditable NOTIFY selectedPlaylistChanged FINAL)
    Q_PROPERTY(swiftify::Album currentAlbum READ currentAlbum NOTIFY browseDetailsChanged FINAL)
    Q_PROPERTY(swiftify::Artist currentArtist READ currentArtist NOTIFY browseDetailsChanged FINAL)
    Q_PROPERTY(bool canGoBack READ canGoBack NOTIFY destinationChanged FINAL)
    /// how many destinations back goes through; the page host keeps one
    /// page for each, so going back shows the page as it was left
    Q_PROPERTY(int historyDepth READ historyDepth NOTIFY destinationChanged FINAL)

    Q_PROPERTY(QString profileId READ profileId NOTIFY profileChanged FINAL)
    Q_PROPERTY(QString profileName READ profileName NOTIFY profileChanged FINAL)
    Q_PROPERTY(QUrl profileArtworkUrl READ profileArtworkUrl NOTIFY profileChanged FINAL)

    Q_PROPERTY(swiftify::PlaylistListModel *playlists READ playlists CONSTANT FINAL)
    Q_PROPERTY(swiftify::PlaylistListModel *pinnedPlaylists READ pinnedPlaylists CONSTANT FINAL)
    Q_PROPERTY(int pinsRevision READ pinsRevision NOTIFY pinsChanged FINAL)

    /// the open playlist as stored, and as shown (filtered and sorted)
    Q_PROPERTY(swiftify::SongListModel *playlistSongs READ playlistSongs CONSTANT FINAL)
    Q_PROPERTY(swiftify::SongListModel *displayedPlaylistSongs READ displayedPlaylistSongs NOTIFY displayedPlaylistSongsChanged FINAL)
    Q_PROPERTY(QString playlistFilterQuery READ playlistFilterQuery WRITE setPlaylistFilterQuery NOTIFY playlistViewChanged FINAL)
    Q_PROPERTY(SortOrder playlistSortOrder READ playlistSortOrder WRITE setPlaylistSortOrder NOTIFY playlistViewChanged FINAL)
    Q_PROPERTY(bool playlistSortReversed READ playlistSortReversed WRITE setPlaylistSortReversed NOTIFY playlistViewChanged FINAL)
    Q_PROPERTY(bool canReorderPlaylist READ canReorderPlaylist NOTIFY playlistViewChanged FINAL)

    Q_PROPERTY(bool youtubeMusic READ youtubeMusic CONSTANT FINAL)
    Q_PROPERTY(bool youtubeHomeHasMore READ youtubeHomeHasMore NOTIFY youtubeHomePagingChanged FINAL)
    Q_PROPERTY(bool youtubeSignedIn READ youtubeSignedIn NOTIFY youtubeAccountChanged FINAL)
    Q_PROPERTY(bool likedView READ likedView NOTIFY destinationChanged FINAL)
    Q_PROPERTY(swiftify::SongListModel *likedSongs READ likedSongs CONSTANT FINAL)
    Q_PROPERTY(swiftify::SongListModel *recommendedSongs READ recommendedSongs CONSTANT FINAL)
    Q_PROPERTY(swiftify::PlaylistListModel *recommendedPlaylists READ recommendedPlaylists CONSTANT FINAL)

    Q_PROPERTY(swiftify::SongListModel *savedSongs READ savedSongs CONSTANT FINAL)
    /// the liked or saved songs the songs page shows: the whole list, or the
    /// rows matching savedSongsFilterQuery
    Q_PROPERTY(swiftify::SongListModel *displayedSavedSongs READ displayedSavedSongs NOTIFY displayedSavedSongsChanged FINAL)
    Q_PROPERTY(QString savedSongsFilterQuery READ savedSongsFilterQuery WRITE setSavedSongsFilterQuery NOTIFY savedSongsFilterChanged FINAL)
    Q_PROPERTY(swiftify::SongListModel *recentlyPlayed READ recentlyPlayed CONSTANT FINAL)
    Q_PROPERTY(swiftify::ArtistListModel *recommendedArtists READ recommendedArtists CONSTANT FINAL)
    Q_PROPERTY(swiftify::AlbumListModel *recommendedAlbums READ recommendedAlbums CONSTANT FINAL)
    Q_PROPERTY(swiftify::SongListModel *albumSongs READ albumSongs CONSTANT FINAL)
    Q_PROPERTY(swiftify::SongListModel *artistTopSongs READ artistTopSongs CONSTANT FINAL)
    Q_PROPERTY(swiftify::SongListModel *artistVideos READ artistVideos CONSTANT FINAL)
    Q_PROPERTY(swiftify::AlbumListModel *artistAlbums READ artistAlbums CONSTANT FINAL)

    Q_PROPERTY(QString searchQuery READ searchQuery WRITE setSearchQuery NOTIFY searchChanged FINAL)
    Q_PROPERTY(bool searchIsCatchphrase READ searchIsCatchphrase NOTIFY searchChanged FINAL)
    Q_PROPERTY(bool searchIsLink READ searchIsLink NOTIFY searchChanged FINAL)
    Q_PROPERTY(SearchFilter searchFilter READ searchFilter WRITE setSearchFilter NOTIFY searchChanged FINAL)
    Q_PROPERTY(QStringList searchSuggestions READ searchSuggestions NOTIFY searchChanged FINAL)
    Q_PROPERTY(bool canLoadMoreSearch READ canLoadMoreSearch NOTIFY searchChanged FINAL)
    Q_PROPERTY(bool loadingMoreSearch READ isLoadingMoreSearch NOTIFY loadingChanged FINAL)
    Q_PROPERTY(bool searchFailed READ searchFailed NOTIFY searchChanged FINAL)
    Q_PROPERTY(swiftify::SongListModel *searchSongs READ searchSongs CONSTANT FINAL)
    Q_PROPERTY(swiftify::AlbumListModel *searchAlbums READ searchAlbums CONSTANT FINAL)
    Q_PROPERTY(swiftify::ArtistListModel *searchArtists READ searchArtists CONSTANT FINAL)
    Q_PROPERTY(swiftify::PlaylistListModel *searchPlaylists READ searchPlaylists CONSTANT FINAL)
    Q_PROPERTY(bool hasSearchResults READ hasSearchResults NOTIFY searchChanged FINAL)
    Q_PROPERTY(swiftify::SongListModel *searchHistory READ searchHistory CONSTANT FINAL)
    /// the first eight, which is what the search page shows
    Q_PROPERTY(swiftify::SongListModel *searchHistoryPreview READ searchHistoryPreview CONSTANT FINAL)

    Q_PROPERTY(int savedRevision READ savedRevision NOTIFY savedChanged FINAL)
    /// how many songs are saved, before their list has loaded too; -1 unknown
    Q_PROPERTY(int savedSongTotal READ savedSongTotal NOTIFY savedSongTotalChanged FINAL)

    Q_PROPERTY(bool loadingPlaylists READ isLoadingPlaylists NOTIFY loadingChanged FINAL)
    Q_PROPERTY(bool loadingSongs READ isLoadingSongs NOTIFY loadingChanged FINAL)
    Q_PROPERTY(bool loadingHome READ isLoadingHome NOTIFY loadingChanged FINAL)
    Q_PROPERTY(bool loadingSavedSongs READ isLoadingSavedSongs NOTIFY loadingChanged FINAL)
    Q_PROPERTY(bool searching READ isSearching NOTIFY loadingChanged FINAL)
    Q_PROPERTY(bool loadingArtist READ isLoadingArtist NOTIFY loadingChanged FINAL)
    Q_PROPERTY(bool savingPlaylist READ isSavingPlaylist NOTIFY loadingChanged FINAL)

    // YouTube Music library collections, saves and subscriptions (LibraryCollections.cpp)
    Q_PROPERTY(bool currentAlbumSaveKnown READ currentAlbumSaveKnown NOTIFY collectionStateChanged FINAL)
    Q_PROPERTY(bool currentAlbumSaved READ currentAlbumSaved NOTIFY collectionStateChanged FINAL)
    Q_PROPERTY(QString currentAlbumFacts READ currentAlbumFacts NOTIFY collectionStateChanged FINAL)
    Q_PROPERTY(bool currentArtistSubscribeKnown READ currentArtistSubscribeKnown NOTIFY collectionStateChanged FINAL)
    Q_PROPERTY(bool currentArtistSubscribed READ currentArtistSubscribed NOTIFY collectionStateChanged FINAL)
    Q_PROPERTY(QString currentArtistSubscribers READ currentArtistSubscribers NOTIFY collectionStateChanged FINAL)
    Q_PROPERTY(bool currentArtistHasAllSongs READ currentArtistHasAllSongs NOTIFY collectionStateChanged FINAL)
    Q_PROPERTY(bool currentArtistHasAllVideos READ currentArtistHasAllVideos NOTIFY collectionStateChanged FINAL)
    Q_PROPERTY(bool currentArtistHasMoreReleases READ currentArtistHasMoreReleases NOTIFY collectionStateChanged FINAL)
    Q_PROPERTY(bool loadingArtistReleases READ isLoadingArtistReleases NOTIFY loadingChanged FINAL)
    Q_PROPERTY(bool canSaveSelectedPlaylist READ canSaveSelectedPlaylist NOTIFY collectionStateChanged FINAL)
    Q_PROPERTY(bool selectedPlaylistSaved READ selectedPlaylistSaved NOTIFY collectionStateChanged FINAL)
    Q_PROPERTY(bool collectionBusy READ collectionBusy NOTIFY collectionStateChanged FINAL)
    Q_PROPERTY(bool playlistPagesLoading READ playlistPagesLoading NOTIFY loadingChanged FINAL)
    Q_PROPERTY(swiftify::AlbumListModel *libraryAlbums READ libraryAlbums CONSTANT FINAL)
    Q_PROPERTY(swiftify::ArtistListModel *libraryArtists READ libraryArtists CONSTANT FINAL)
    Q_PROPERTY(swiftify::PlaylistListModel *displayedPlaylists READ displayedPlaylists CONSTANT FINAL)
    Q_PROPERTY(bool loadingLibraryAlbums READ isLoadingLibraryAlbums NOTIFY loadingChanged FINAL)
    Q_PROPERTY(bool loadingLibraryArtists READ isLoadingLibraryArtists NOTIFY loadingChanged FINAL)
    Q_PROPERTY(QString collectionFilter READ collectionFilter WRITE setCollectionFilter NOTIFY collectionViewChanged FINAL)
    Q_PROPERTY(int collectionSort READ collectionSort WRITE setCollectionSort NOTIFY collectionViewChanged FINAL)
    Q_PROPERTY(swiftify::SongListModel *playHistory READ playHistory CONSTANT FINAL)
    Q_PROPERTY(bool loadingPlayHistory READ isLoadingPlayHistory NOTIFY loadingChanged FINAL)
    Q_PROPERTY(QStringList recentSearches READ recentSearches NOTIFY recentSearchesChanged FINAL)
    Q_PROPERTY(QString accountHandle READ accountHandle NOTIFY profileChanged FINAL)

public:
    /// LocalFiles is the grid of playlists made on this computer, opening on
    /// LocalTracks, every music file of the person's own as a list
    enum class Page { Home, Search, Songs, Playlists, PinnedPlaylists, Playlist, Album, Artist, LocalFiles, LocalTracks, Stats,
                      Albums, Artists, History, SmartPlaylists };
    Q_ENUM(Page)
    enum class SortOrder { Playlist, Title, Artist, Album, Duration };
    Q_ENUM(SortOrder)
    enum class SearchFilter { All, Songs, Albums, Artists, Playlists };
    Q_ENUM(SearchFilter)

    LibraryStore(SpotifySession *session, Settings *settings, ErrorCenter *errors, QObject *parent = nullptr,
                 bool youtubeMusic = false);
    ~LibraryStore() override;

    static LibraryStore *instance();
    static LibraryStore *create(QQmlEngine *, QJSEngine *);

    /// the player records search plays here
    void attachPlayer(PlaybackController *player);
    /// playlists made on this computer open, and are edited, like the
    /// person's own spotify playlists
    void attachLocalFiles(LocalLibrary *localFiles);
    /// and those that fill themselves open like any other
    void attachSmartPlaylists(SmartPlaylists *smart);

    Page page() const { return m_destination.page; }
    QString selectedPlaylistId() const { return m_destination.page == Page::Playlist ? m_destination.playlistId : QString(); }
    Playlist selectedPlaylist() const;
    bool isSelectedPlaylistEditable() const;
    Album currentAlbum() const { return m_destination.album; }
    Artist currentArtist() const { return m_destination.artist; }
    bool canGoBack() const { return !m_history.isEmpty(); }
    int historyDepth() const { return int(m_history.size()); }

    QString profileId() const { return m_profile.id; }
    QString profileName() const { return m_profile.displayName; }
    QUrl profileArtworkUrl() const { return m_profile.artworkUrl; }

    PlaylistListModel *playlists() const { return m_playlists; }
    PlaylistListModel *pinnedPlaylists() const { return m_pinnedPlaylists; }
    int pinsRevision() const { return m_pinsRevision; }
    SongListModel *playlistSongs() const { return m_playlistSongs; }
    SongListModel *displayedPlaylistSongs() const { return m_displayedPlaylistSongs; }
    QString playlistFilterQuery() const { return m_playlistFilterQuery; }
    void setPlaylistFilterQuery(const QString &query);
    SortOrder playlistSortOrder() const { return m_sortOrder; }
    void setPlaylistSortOrder(SortOrder order);
    bool playlistSortReversed() const { return m_sortReversed; }
    void setPlaylistSortReversed(bool reversed);
    Q_INVOKABLE void togglePlaylistSortOrder(SortOrder order);
    Q_INVOKABLE void togglePlaylistSortOrder();
    bool canReorderPlaylist() const;
    void setPlaylistSongsForTesting(const QList<Song> &songs) { setSongs(songs); }

    bool youtubeMusic() const { return m_youtubeMusic; }
    bool youtubeHomeHasMore() const { return !m_youtubeHomeCursor.isEmpty(); }
    bool youtubeSignedIn() const { return m_youtubeSignedIn; }
    bool likedView() const { return m_destination.page == Page::Songs && m_destination.liked; }
    void setYoutubeSignedIn(bool signedIn, bool explicitChange = false);
    SongListModel *likedSongs() const { return m_likedSongs; }
    SongListModel *recommendedSongs() const { return m_recommendedSongs; }
    PlaylistListModel *recommendedPlaylists() const { return m_recommendedPlaylists; }

    SongListModel *savedSongs() const { return m_savedSongs; }
    SongListModel *displayedSavedSongs() const;
    QString savedSongsFilterQuery() const { return m_savedSongsFilterQuery; }
    void setSavedSongsFilterQuery(const QString &query);
    SongListModel *recentlyPlayed() const { return m_recentlyPlayed; }
    ArtistListModel *recommendedArtists() const { return m_recommendedArtists; }
    AlbumListModel *recommendedAlbums() const { return m_recommendedAlbums; }
    SongListModel *albumSongs() const { return m_albumSongs; }
    SongListModel *artistTopSongs() const { return m_artistTopSongs; }
    SongListModel *artistVideos() const { return m_artistVideos; }
    AlbumListModel *artistAlbums() const { return m_artistAlbums; }

    QString searchQuery() const { return m_searchQuery; }
    void setSearchQuery(const QString &query);
    bool searchIsCatchphrase() const;
    bool searchIsLink() const;
    SearchFilter searchFilter() const { return m_searchFilter; }
    void setSearchFilter(SearchFilter filter);
    QStringList searchSuggestions() const { return m_searchSuggestions; }
    bool canLoadMoreSearch() const { return !m_searchNextCursor.isEmpty(); }
    bool isLoadingMoreSearch() const { return m_loadingMoreSearch; }
    bool searchFailed() const { return m_searchFailed; }
    Q_INVOKABLE void loadMoreSearch();
    Q_INVOKABLE void retrySearch();
    Q_INVOKABLE void useSearchSuggestion(const QString &suggestion);
    SongListModel *searchSongs() const { return m_searchSongs; }
    AlbumListModel *searchAlbums() const { return m_searchAlbums; }
    ArtistListModel *searchArtists() const { return m_searchArtists; }
    PlaylistListModel *searchPlaylists() const { return m_searchPlaylists; }
    bool hasSearchResults() const;
    SongListModel *searchHistory() const { return m_searchHistory; }
    SongListModel *searchHistoryPreview() const { return m_searchHistoryPreview; }

    int savedRevision() const { return m_savedRevision; }
    int savedSongTotal() const { return m_hasLoadedSavedSongs ? m_savedSongs->count() : m_savedSongTotal; }

    bool isLoadingPlaylists() const { return m_loadingPlaylists; }
    bool isLoadingSongs() const { return m_loadingSongs; }
    bool isLoadingHome() const { return m_loadingHome; }
    bool isLoadingSavedSongs() const { return m_loadingSavedSongs; }
    bool isSearching() const { return m_searching; }
    bool isLoadingArtist() const { return m_loadingArtist; }
    bool isSavingPlaylist() const { return m_savingPlaylist; }

    QList<Playlist> editablePlaylistList() const;

    // --- YouTube Music collections (LibraryCollections.cpp) -------------------------
    bool currentAlbumSaveKnown() const { return m_albumSaved.has_value(); }
    bool currentAlbumSaved() const { return m_albumSaved.value_or(false); }
    QString currentAlbumFacts() const { return m_albumFacts; }
    bool currentArtistSubscribeKnown() const { return m_artistSubscribed.has_value(); }
    bool currentArtistSubscribed() const { return m_artistSubscribed.value_or(false); }
    QString currentArtistSubscribers() const { return m_artistInfo.subscribers; }
    bool currentArtistHasAllSongs() const { return !m_artistInfo.songsPlaylistId.isEmpty(); }
    bool currentArtistHasAllVideos() const { return !m_artistInfo.videosPlaylistId.isEmpty(); }
    bool currentArtistHasMoreReleases() const
    {
        return !m_artistInfo.releasesComplete
            && (!m_artistInfo.albumsParams.isEmpty() || !m_artistInfo.singlesParams.isEmpty());
    }
    bool isLoadingArtistReleases() const { return m_loadingArtistReleases; }
    bool canSaveSelectedPlaylist() const;
    bool selectedPlaylistSaved() const;
    bool collectionBusy() const { return !m_collectionWrites.isEmpty(); }
    bool playlistPagesLoading() const { return m_playlistPagesLoading; }
    AlbumListModel *libraryAlbums() const { return m_libraryAlbums; }
    ArtistListModel *libraryArtists() const { return m_libraryArtists; }
    PlaylistListModel *displayedPlaylists() const { return m_displayedPlaylists; }
    bool isLoadingLibraryAlbums() const { return m_loadingLibraryAlbums; }
    bool isLoadingLibraryArtists() const { return m_loadingLibraryArtists; }
    QString collectionFilter() const { return m_collectionFilter; }
    void setCollectionFilter(const QString &filter);
    int collectionSort() const { return m_collectionSort; }
    void setCollectionSort(int sort);
    SongListModel *playHistory() const { return m_playHistory; }
    bool isLoadingPlayHistory() const { return m_loadingPlayHistory; }
    QStringList recentSearches() const { return m_recentSearches; }
    QString accountHandle() const { return m_accountHandle; }

    Q_INVOKABLE void toggleCurrentAlbumSaved();
    Q_INVOKABLE void toggleSelectedPlaylistSaved();
    Q_INVOKABLE void toggleCurrentArtistSubscribed();
    Q_INVOKABLE void showArtistAllSongs();
    Q_INVOKABLE void showArtistAllVideos();
    Q_INVOKABLE void loadAllArtistReleases();
    Q_INVOKABLE void showLibraryAlbums();
    Q_INVOKABLE void showLibraryArtists();
    Q_INVOKABLE void showPlayHistory();
    Q_INVOKABLE void refreshLibraryCollections();
    Q_INVOKABLE bool canRemoveFromPlayHistory(const swiftify::Song &song) const;
    Q_INVOKABLE void removeFromPlayHistory(const swiftify::Song &song);
    /// keeps the typed search term, when search history is on
    Q_INVOKABLE void commitSearch();
    Q_INVOKABLE void useRecentSearch(const QString &term);
    Q_INVOKABLE void removeRecentSearch(const QString &term);
    Q_INVOKABLE void clearRecentSearches();

    // --- navigation ---------------------------------------------------------------

    Q_INVOKABLE void showHome();
    Q_INVOKABLE void loadMoreYoutubeHome();
    Q_INVOKABLE void refreshYoutubeHome();
    Q_INVOKABLE void showSearch();
    Q_INVOKABLE void openYoutubeMusicLink(const QString &text);
    Q_INVOKABLE QString selectedYoutubePlaylistLink() const;
    Q_INVOKABLE void showSavedSongs();
    Q_INVOKABLE void showLikedSongs();
    Q_INVOKABLE void refreshYoutubeCollection();
    Q_INVOKABLE void startRadio(const swiftify::Song &song);
    Q_INVOKABLE void showPlaylists();
    Q_INVOKABLE void showPinnedPlaylists();
    /// music files of the person's own (LocalLibrary): the playlists made of
    /// them, and a way to all of them
    Q_INVOKABLE void showSmartPlaylists();
    Q_INVOKABLE void showLocalFiles();
    /// every music file of the person's own, as a list
    Q_INVOKABLE void showLocalTracks();
    /// what the person has been listening to (StatsStore)
    Q_INVOKABLE void showStats();
    Q_INVOKABLE void selectPlaylist(const swiftify::Playlist &playlist);
    Q_INVOKABLE void selectPlaylistById(const QString &id);
    Q_INVOKABLE void selectAlbum(const swiftify::Album &album);
    Q_INVOKABLE void selectArtist(const swiftify::Artist &artist);
    Q_INVOKABLE void goToAlbum(const swiftify::Song &song);
    Q_INVOKABLE void goToArtist(const swiftify::Song &song);
    Q_INVOKABLE void goBack();

    // --- library ---------------------------------------------------------------------

    Q_INVOKABLE bool isPinned(const QString &playlistId) const { return m_pinnedIds.contains(playlistId); }
    Q_INVOKABLE void togglePinned(const swiftify::Playlist &playlist);
    Q_INVOKABLE bool isSaved(const QString &uri) const { return m_savedUris.contains(uri); }
    Q_INVOKABLE void toggleSaved(const swiftify::Song &song);
    Q_INVOKABLE bool isLiked(const QString &uri) const { return m_likedUris.contains(uri); }
    Q_INVOKABLE bool isDisliked(const QString &uri) const { return m_dislikedUris.contains(uri); }
    Q_INVOKABLE void toggleDisliked(const swiftify::Song &song);
    Q_INVOKABLE void toggleLiked(const swiftify::Song &song);
    Q_INVOKABLE QVariantList editablePlaylists() const;
    Q_INVOKABLE bool canEditPlaylist(const swiftify::Playlist &playlist) const;
    Q_INVOKABLE void clearSearchHistory();
    Q_INVOKABLE void retryLoadingPlaylists();
    Q_INVOKABLE void addToPlaylist(const swiftify::Song &song, const swiftify::Playlist &playlist);
    Q_INVOKABLE void removeFromPlaylist(const swiftify::Song &song, const swiftify::Playlist &playlist);
    Q_INVOKABLE void removeFromSelectedPlaylist(const swiftify::Song &song);
    /// moves `count` rows starting at `from` to before row `to`, in the open
    /// playlist's own order. contiguous ranges only.
    Q_INVOKABLE void moveSongs(int from, int count, int to);
    Q_INVOKABLE void deletePlaylist(const swiftify::Playlist &playlist);
    /// creates a playlist or updates the open one, then uploads `coverJpeg`
    /// when one is given. reports through playlistSaveFinished.
    Q_INVOKABLE void savePlaylist(bool isNew, const QString &name, const QString &description, bool isPublic,
                                  const QByteArray &coverJpeg);
    Q_INVOKABLE void saveYoutubePlaylist(bool isNew, const swiftify::Playlist &playlist,
                                         const QString &name, const QString &description, const QString &privacy);
    /// creates a playlist of music files on this computer, holding
    /// `firstSong` when that is one (a song, or null), or updates the open
    /// one. reports through playlistSaveFinished.
    Q_INVOKABLE void saveLocalPlaylist(bool isNew, const QString &name, const QString &description,
                                       const QByteArray &coverJpeg, const QVariant &firstSong);

    /// what a library login runs before it counts as done
    QCoro::Task<> loadInitialLibrary();
    void recordSearchPlayback(const Song &song);

signals:
    void youtubeAccountChanged();
    void youtubeHomePagingChanged();
    void destinationChanged();
    void browseDetailsChanged();
    void selectedPlaylistChanged();
    void profileChanged();
    void pinsChanged();
    void playlistViewChanged();
    void displayedPlaylistSongsChanged();
    void displayedSavedSongsChanged();
    void savedSongsFilterChanged();
    void searchChanged();
    void savedChanged();
    void savedSongTotalChanged();
    void loadingChanged();
    void playlistSaveFinished(bool ok);
    void playlistDeleted(const QString &id);
    void collectionStateChanged();
    void collectionViewChanged();
    void recentSearchesChanged();

private:
    struct YoutubeRadio {
        QString seed;
        QString cursor;
        quint64 queueRevision = 0;
        QSet<QString> seenTracks;
        QSet<QString> usedCursors;
        /// how often in a row more of it couldn't be had
        int failures = 0;
    };

    struct Destination {
        Page page = Page::Home;
        QString playlistId;
        Album album;
        Artist artist;
        /// as opened, for a playlist from search that is not in the library
        Playlist playlist;
        bool liked = false;

        bool operator==(const Destination &other) const;
    };
    struct ArtistDetail {
        QList<Song> topSongs;
        QList<Album> albums;
        QList<Song> videos;
    };

    void navigate(const Destination &destination);
    void cancelDetailLoads();
    void setLoading(bool &flag, bool value);
    void setProfile(const Profile &profile);
    void setPlaylistList(const QList<Playlist> &playlists);
    void refreshPinnedPlaylists();
    void persistPins();
    void setSongs(const QList<Song> &songs);
    void refreshDisplayedSongs();
    void refreshDisplayedSavedSongs();
    void queueSavedSongsFilterRefresh();
    void announceDisplayedSavedSongs();
    void clearSavedSongsFilter();
    void refreshRecommendations();
    void persistSearchHistory();
    void setSearchHistory(const QList<Song> &songs);
    void appendPlaylistSongs(const QList<Song> &rows);
    void trimPlaylistSongs(int count);
    void reconcileYoutubePlaylistPage(const QList<Song> &rows, int offset);
    void rememberPlaylistSongs(const QString &playlistId);
    void adjustPlaylistSongCount(const QString &id, int delta);
    void reportError(const QString &context, const QString &message);
    void reset();
    QString reorderFailureMessage(const QString &message, bool forbidden, const Playlist &playlist) const;
    /// the open playlist's songs again, once a playlist made here or the
    /// files it holds changed
    void refreshLocalPlaylist();
    /// a playlist kept on this computer, and what it holds
    bool isKeptHere(const QString &id) const;
    Playlist keptHere(const QString &id) const;
    QList<Song> songsKeptHere(const QString &id) const;
    void removeFromLocalPlaylist(const Song &song, const Playlist &playlist);
    void deleteLocalPlaylist(const Playlist &playlist);

    QCoro::Task<QJsonObject> youtubePage(QJsonObject request, CancelToken token = {});
    QCoro::Task<QJsonArray> youtubePages(QJsonObject request, CancelToken token = {}, int pageLimit = 0,
                                        bool *completePlaylistOrder = nullptr);
    QList<Song> youtubeSongs(const QJsonArray &items);
    void clearYoutubeHomePaging();
    QCoro::Task<> loadYoutubeHome(quint64 generation, QString continuation = {});
    QCoro::Task<> loadYoutubeCollection(bool liked);
    enum class YoutubeChange { Saved, Liked, Disliked };
    void toggleYoutubeRating(const Song &song, YoutubeChange change);
    QCoro::Task<> runYoutubeToggle(Song song, YoutubeChange change, bool desired, quint64 generation);
    void stopYoutubeRadio();
    void refillYoutubeRadio();
    QCoro::Task<> runYoutubeRadio(YoutubeRadio radio, quint64 currentSongInstance, CancelToken token);

    QCoro::Task<> loadPlaylists();
    QCoro::Task<> loadHome();
    QCoro::Task<> loadSavedSongs();
    QCoro::Task<> loadSavedSongTotal();
    /// a save or removal before the list has loaded
    void adjustSavedSongTotal(int delta);
    QCoro::Task<> loadSavedStatuses(QList<Song> songs);
    QCoro::Task<> runPlaylistLoad(Playlist playlist, CancelToken token);
    QCoro::Task<> runAlbumLoad(Album album, CancelToken token);
    QCoro::Task<> runArtistLoad(Artist artist, CancelToken token);
    void clearSearchResults();
    void clearYoutubeSearchState();
    void restartYoutubeSearch();
    QCoro::Task<> runSearch(QString query, CancelToken token, QString continuation = {});
    QCoro::Task<> loadSearchSuggestions(QString query, CancelToken token);
    QCoro::Task<> runToggleSaved(Song song, bool shouldSave, quint64 generation);
    QCoro::Task<> runSongNavigation(Song song, bool toAlbum, CancelToken token);
    QCoro::Task<> runLinkNavigation(SpotifyLink link, CancelToken token);
    QCoro::Task<> loadYoutubeLinkedTrack(QString id, CancelToken token);
    QCoro::Task<> runAdd(Song song, Playlist playlist);
    QCoro::Task<> runRemove(Song song, Playlist playlist);
    QCoro::Task<> runMove(Playlist playlist, int from, int count, int to, QList<Song> previous, QList<Song> reordered);
    QCoro::Task<> runYoutubePlaylistMove(Playlist playlist, QJsonObject request);
    QCoro::Task<> runDelete(Playlist playlist);
    QCoro::Task<> runSave(bool isNew, QString name, QString description, bool isPublic, QByteArray coverJpeg);
    QCoro::Task<QJsonObject> youtubePlaylistWrite(QJsonObject request, QString context);
    void reloadEditedYoutubePlaylist(const Playlist &playlist);
    void removeDeletedPlaylist(const Playlist &playlist);
    QCoro::Task<> runSaveYoutubePlaylist(bool isNew, Playlist target, QString name,
                                         QString description, QString privacy);
    QCoro::Task<bool> uploadCover(Playlist playlist, QByteArray jpeg);

    // YouTube Music collections (LibraryCollections.cpp)
    struct ArtistInfo {
        QString subscribers;
        QString songsPlaylistId;
        QString videosPlaylistId;
        QString albumsParams;
        QString singlesParams;
        bool releasesComplete = false;
    };
    void initCollections();
    void resetCollections();
    void applyAlbumDetails(const QJsonObject &result);
    void applyArtistDetails(const QJsonObject &result);
    void showArtistPlaylist(QString id, QString name);
    void clearDetailCollectionState();
    void refreshCollectionViews();
    void recordRecentSearch(const QString &term);
    QCoro::Task<> runCollectionWrite(QString operation, QString id, bool desired, quint64 generation);
    QCoro::Task<> loadLibraryCollection(bool albums, quint64 generation);
    QCoro::Task<> loadPlayHistory(quint64 generation);
    QCoro::Task<> runArtistReleases(Artist artist, ArtistInfo info, quint64 generation);
    QCoro::Task<> loadYoutubeAccount(quint64 generation);
    QCoro::Task<> runHistoryRemove(Song song, quint64 generation);
    QCoro::Task<> appendPlaylistPages(Playlist playlist, QJsonObject request, int loadedCount, CancelToken token);
    QCoro::Task<> fillYoutubePlaylistCounts(QStringList ids, quint64 generation, CancelToken token);
    void loadYoutubePlaylistCounts();
    void saveYoutubePlaylistCounts() const;
    bool rememberYoutubePlaylistCount(const QString &id, int count);
    void recordYoutubePlaylistCount(const QString &id, int count);
    QCoro::Task<> refreshCover(Playlist playlist);

    SpotifySession *m_session;
    Settings *m_settings;
    ErrorCenter *m_errors;
    const bool m_youtubeMusic;
    bool m_youtubeSignedIn = false;
    quint64 m_youtubeGeneration = 0;
    quint64 m_youtubePlaylistRevision = 0;
    bool m_youtubePlaylistMutating = false;
    bool m_youtubePlaylistOrderComplete = false;
    QString m_youtubeHomeCursor;
    QSet<QString> m_youtubeHomeCursors;
    QSet<QString> m_youtubeHomeUris;
    QPointer<PlaybackController> m_attachedPlayer;
    LocalLibrary *m_localFiles = nullptr;
    SmartPlaylists *m_smart = nullptr;

    Destination m_destination;
    QList<Destination> m_history;
    std::optional<Destination> m_restoreTarget;

    Profile m_profile;
    QList<Playlist> m_playlistList;
    QSet<QString> m_pinnedIds;
    int m_pinsRevision = 0;
    PlaylistListModel *m_playlists;
    PlaylistListModel *m_pinnedPlaylists;

    SongListModel *m_playlistSongs;
    SongListModel *m_projectedPlaylistSongs;
    SongListModel *m_displayedPlaylistSongs;
    QString m_playlistFilterQuery;
    /// titles, artists and albums as the Find fields compare them
    textmatch::FoldCache m_foldCache;
    SortOrder m_sortOrder = SortOrder::Playlist;
    bool m_sortReversed = false;

    SongListModel *m_likedSongs;
    SongListModel *m_recommendedSongs;
    PlaylistListModel *m_recommendedPlaylists;
    SongListModel *m_savedSongs;
    SongListModel *m_filteredSavedSongs;
    SongListModel *m_announcedSavedSongs = nullptr;
    QString m_savedSongsFilterQuery;
    bool m_savedSongsFilterRefreshQueued = false;
    SongListModel *m_recentlyPlayed;
    ArtistListModel *m_recommendedArtists;
    AlbumListModel *m_recommendedAlbums;
    SongListModel *m_albumSongs;
    SongListModel *m_artistTopSongs;
    SongListModel *m_artistVideos;
    AlbumListModel *m_artistAlbums;

    QString m_searchQuery;
    SearchFilter m_searchFilter = SearchFilter::All;
    QStringList m_searchSuggestions;
    QString m_searchNextCursor;
    bool m_loadingMoreSearch = false;
    bool m_searchFailed = false;
    SongListModel *m_searchSongs;
    AlbumListModel *m_searchAlbums;
    ArtistListModel *m_searchArtists;
    PlaylistListModel *m_searchPlaylists;
    SongListModel *m_searchHistory;
    SongListModel *m_searchHistoryPreview;

    QSet<QString> m_likedUris;
    QSet<QString> m_dislikedUris;
    QSet<QString> m_pendingLikedUris;
    QSet<QString> m_savedUris;
    QSet<QString> m_pendingSavedUris;
    int m_savedRevision = 0;
    int m_savedStatusRevision = 0;
    /// spotify's count, kept up with saves and removals until the list loads
    int m_savedSongTotal = -1;

    bool m_hasLoadedHome = false;
    bool m_hasLoadedSavedSongs = false;
    bool m_hasLoadedLikedSongs = false;
    bool m_loadingPlaylists = false;
    bool m_loadingSongs = false;
    bool m_loadingHome = false;
    bool m_loadingSavedSongs = false;
    bool m_searching = false;
    bool m_loadingArtist = false;
    bool m_savingPlaylist = false;

    // The active playlist lives in its model. Only departed lists use this cache.
    QCache<QString, QList<Song>> m_openedPlaylists {16 * 1024 * 1024};
    /// the playlists' and saved songs' last loaded lists, kept across restarts
    SongListCache m_songListCache {paths::cacheDirectory() + QStringLiteral("/song-lists")};
    RecentlyOpened<QList<Song>> m_openedAlbums {8};
    RecentlyOpened<ArtistDetail> m_openedArtists {8};

    TaskSlot m_songLoad;
    TaskSlot m_artistLoad;
    TaskSlot m_songNavigation;
    TaskSlot m_search;
    TaskSlot m_searchSuggestionLoad;
    TaskSlot m_radioLoad;
    TaskSlot m_playlistCountLoad;
    std::optional<YoutubeRadio> m_youtubeRadio;
    QHash<QString, int> m_youtubePlaylistCounts;
    QSet<QString> m_youtubePlaylistCountsAsked;

    std::optional<bool> m_albumSaved;
    QString m_albumFacts;
    std::optional<bool> m_artistSubscribed;
    ArtistInfo m_artistInfo;
    QSet<QString> m_collectionWrites;
    bool m_loadingArtistReleases = false;
    bool m_playlistPagesLoading = false;
    QList<Album> m_libraryAlbumList;
    QList<Artist> m_libraryArtistList;
    AlbumListModel *m_libraryAlbums = nullptr;
    ArtistListModel *m_libraryArtists = nullptr;
    PlaylistListModel *m_displayedPlaylists = nullptr;
    bool m_loadingLibraryAlbums = false;
    bool m_loadingLibraryArtists = false;
    bool m_hasLoadedLibraryAlbums = false;
    bool m_hasLoadedLibraryArtists = false;
    QString m_collectionFilter;
    int m_collectionSort = 0;
    SongListModel *m_playHistory = nullptr;
    bool m_loadingPlayHistory = false;
    QStringList m_recentSearches;
    QString m_accountHandle;
};

} // namespace swiftify
