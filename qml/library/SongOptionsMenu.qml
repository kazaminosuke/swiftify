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

pragma ComponentBehavior: Bound
import QtQuick
import Swiftify

// SongOptionsContent: save, go to album or artist, queue, and add to
// or remove from a playlist. one instance per window, opened at the pointer.
// a file of the person's own is nothing spotify knows: it queues, shows
// where it is kept, and goes in playlists made on this computer.
StyledMenu {
    id: root

    property song song
    property bool allowsPlaylistRemoval: false
    property bool queueActions: false
    property bool canMoveQueueUp: false
    property bool canMoveQueueDown: false
    readonly property bool saved: Library.savedRevision >= 0 && Library.isSaved(song.uri)
    property var editablePlaylists: []
    readonly property bool local: song.isLocalFile
    readonly property bool canRemove: allowsPlaylistRemoval && (!song.youtubeMusic || song.playlistOccurrenceKnown)

    function openFor(target: song, allowsRemoval: bool) {
        showFor(target, allowsRemoval, false)
    }

    function openForQueue(target: song) {
        showFor(target, false, true)
    }

    function showFor(target: song, allowsRemoval: bool, fromQueue: bool) {
        song = target
        allowsPlaylistRemoval = allowsRemoval
        queueActions = fromQueue
        canMoveQueueUp = fromQueue && Player.canMoveQueuedSong(target, -1)
        canMoveQueueDown = fromQueue && Player.canMoveQueuedSong(target, 1)
        editablePlaylists = target.isLocalFile ? LocalFiles.playlistChoices() : Library.editablePlaylists()
        popup()
    }

    StyledMenuItem {
        id: saveItem
        visible: !root.local && (!root.song.youtubeMusic || Library.youtubeSignedIn)
        height: visible ? implicitHeight : 0
        text: root.song.youtubeMusic
            ? (root.saved ? qsTr("Remove from Library") : qsTr("Save to Library"))
            : (root.saved ? qsTr("Remove from Songs") : qsTr("Save to Songs"))
        symbol: root.saved ? "star" : "star"
        onTriggered: {
            if (!root.saved) {
                UiState.burst(saveItem, "hearts")
            }
            Library.toggleSaved(root.song)
        }
    }
    StyledMenuItem {
        readonly property bool liked: Library.savedRevision >= 0 && Library.isLiked(root.song.uri)
        visible: root.song.youtubeMusic && Library.youtubeSignedIn
        height: visible ? implicitHeight : 0
        text: liked ? qsTr("Remove Like") : qsTr("Like Song")
        symbol: "thumb_up"
        onTriggered: Library.toggleLiked(root.song)
    }
    StyledMenuItem {
        readonly property bool disliked: Library.savedRevision >= 0 && Library.isDisliked(root.song.uri)
        visible: root.song.youtubeMusic && Library.youtubeSignedIn
        height: visible ? implicitHeight : 0
        text: disliked ? qsTr("Remove Dislike") : qsTr("Dislike Song")
        symbol: "thumb_down"
        onTriggered: Library.toggleDisliked(root.song)
    }
    StyledMenuItem {
        visible: root.local
        height: visible ? implicitHeight : 0
        text: qsTr("Edit Info…")
        symbol: "edit_note"
        onTriggered: UiState.editLocalTrackRequested(root.song)
    }
    StyledMenuItem {
        visible: root.local
        height: visible ? implicitHeight : 0
        text: App.macOS ? qsTr("Show in Finder") : qsTr("Show in Folder")
        symbol: "folder_open"
        onTriggered: App.openUrl(root.song.uri.substring(0, root.song.uri.lastIndexOf("/")))
    }
    StyledMenuSeparator {
        visible: !root.local
        height: visible ? implicitHeight : 0
    }
    StyledMenuItem {
        visible: !root.local && root.song.albumName.length > 0
        height: visible ? implicitHeight : 0
        text: qsTr("Go to Album")
        symbol: "album"
        onTriggered: UiState.goToAlbum(root.song)
    }
    StyledMenuItem {
        visible: !root.local && root.song.artists.length > 0
        height: visible ? implicitHeight : 0
        text: qsTr("Go to Artist")
        symbol: "person"
        onTriggered: UiState.goToArtist(root.song)
    }
    StyledMenuItem {
        visible: !root.local && root.song.shareUrl.length > 0
        height: visible ? implicitHeight : 0
        text: qsTr("Copy Link")
        symbol: "link"
        onTriggered: {
            App.copyToClipboard(root.song.shareUrl)
            UiState.toastRequested(qsTr("Song link copied"))
        }
    }
    StyledMenuItem {
        visible: Library.page === Library.Page.History && Library.collectionBusy >= 0
                 && Library.canRemoveFromPlayHistory(root.song)
        height: visible ? implicitHeight : 0
        text: qsTr("Remove from History")
        symbol: "history_toggle_off"
        onTriggered: Library.removeFromPlayHistory(root.song)
    }
    StyledMenuItem {
        visible: root.song.youtubeMusic
        height: visible ? implicitHeight : 0
        text: qsTr("Start Radio")
        symbol: "radio"
        onTriggered: Library.startRadio(root.song)
    }
    StyledMenuItem {
        visible: App.alignmentLabAvailable && Player.hasSong && root.song.uri === Player.currentSong.uri
                 && (root.local || root.song.youtubeMusic)
        height: visible ? implicitHeight : 0
        text: qsTr("Open Alignment Lab…")
        symbol: "science"
        onTriggered: App.openAlignmentLab()
    }
    StyledMenuItem {
        objectName: "lyricsTimingItem"
        visible: Player.hasSong && root.song.uri === Player.currentSong.uri && Player.lyricsSynchronized
        height: visible ? implicitHeight : 0
        text: qsTr("Lyrics Timing…")
        symbol: "timer"
        onTriggered: UiState.lyricsTimingRequested()
    }
    StyledMenuItem {
        visible: Player.hasSong && root.song.uri === Player.currentSong.uri && Player.hasLocalLyrics
        height: visible ? implicitHeight : 0
        text: qsTr("Stop using this song's lyrics file")
        symbol: "lyrics"
        onTriggered: Player.detachLocalLyrics()
    }
    StyledMenuSeparator {}
    StyledMenuItem {
        visible: !root.queueActions
        height: visible ? implicitHeight : 0
        text: qsTr("Play Next")
        symbol: "queue_play_next"
        onTriggered: Player.playNext(root.song)
    }
    StyledMenuItem {
        visible: !root.queueActions
        height: visible ? implicitHeight : 0
        text: qsTr("Play Last")
        symbol: "playlist_add"
        onTriggered: Player.playLast(root.song)
    }
    StyledMenuItem {
        visible: root.queueActions
        height: visible ? implicitHeight : 0
        enabled: root.canMoveQueueUp
        text: qsTr("Move Up")
        symbol: "arrow_upward"
        onTriggered: Player.moveQueuedSong(root.song, -1)
    }
    StyledMenuItem {
        visible: root.queueActions
        height: visible ? implicitHeight : 0
        enabled: root.canMoveQueueDown
        text: qsTr("Move Down")
        symbol: "arrow_downward"
        onTriggered: Player.moveQueuedSong(root.song, 1)
    }
    StyledMenuItem {
        visible: root.queueActions
        height: visible ? implicitHeight : 0
        text: qsTr("Remove from Queue")
        symbol: "remove"
        onTriggered: Player.removeQueuedSong(root.song)
    }

    StyledMenu {
        id: addMenu
        title: qsTr("Add to Playlist")

        Instantiator {
            model: root.editablePlaylists

            StyledMenuItem {
                id: playlistItem
                required property var modelData
                text: modelData.name
                onTriggered: {
                    UiState.burst(playlistItem, "playlist")
                    Library.addToPlaylist(root.song, playlistItem.modelData)
                }
            }

            onObjectAdded: (index, object) => addMenu.insertItem(index, object as StyledMenuItem)
            onObjectRemoved: (index, object) => addMenu.removeItem(object as StyledMenuItem)
        }

        // spotify's playlists hold spotify's songs, and a file starts a
        // playlist of files
        StyledMenuSeparator {
            visible: root.local && root.editablePlaylists.length > 0
            height: visible ? implicitHeight : 0
        }
        StyledMenuItem {
            visible: root.local
            height: visible ? implicitHeight : 0
            text: qsTr("New Playlist…")
            symbol: "add"
            onTriggered: UiState.createLocalPlaylistRequested(root.song)
        }
    }

    StyledMenuSeparator {
        visible: root.canRemove
        height: visible ? implicitHeight : 0
    }
    StyledMenuItem {
        visible: root.canRemove
        height: visible ? implicitHeight : 0
        text: qsTr("Remove from Playlist")
        symbol: "delete"
        destructive: true
        onTriggered: Library.removeFromSelectedPlaylist(root.song)
    }
}
