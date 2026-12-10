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

// Favourite Songs (SavedSongsView)
SongListPage {
    id: root

    // the whole liked or saved list, whatever the filter shows
    readonly property SongListModel collection: Library.likedView ? Library.likedSongs : Library.savedSongs

    songs: Library.displayedSavedSongs
    loading: Library.loadingSavedSongs && root.collection.count === 0
    showsEmpty: root.songs.count === 0
    readonly property bool signedOut: Library.youtubeMusic && !Library.youtubeSignedIn
    emptySymbol: root.signedOut ? "account_circle" : root.collection.count === 0 ? "star" : "search_off"
    emptyTitle: root.signedOut ? qsTr("Connect YouTube Music")
        : root.collection.count === 0 ? qsTr("No Saved Songs") : qsTr("No Results for “%1”").arg(Library.savedSongsFilterQuery.trim())
    emptyDescription: root.signedOut ? qsTr("Your saved and liked songs, albums, artists and playlists appear here once your account is connected.")
        : root.collection.count === 0 ? qsTr("Save tracks from Search or a playlist.") : qsTr("Check the spelling or try a new search.")
    emptyAction: root.signedOut ? qsTr("Connect Account") : ""
    emptyActionSymbol: "login"
    onEmptyActionTriggered: UiState.openSettings("account")

    hero: CollectionHero {
        kind: "PLAYLIST"
        title: Library.likedView ? qsTr("Liked Songs") : (Library.youtubeMusic ? qsTr("Library Songs") : qsTr("Favourite Songs"))
        facts: Format.joined([Format.songCount(root.collection.count), Format.totalDuration(root.collection.totalDurationMs)], "  •  ")

        artwork: Rectangle {
            anchors.fill: parent
            radius: Appearance.sizes.artworkRadius
            // in the selected theme's colours, as everything without a cover
            gradient: Gradient {
                GradientStop {
                    position: 0
                    color: Appearance.colors.primary
                }
                GradientStop {
                    position: 1
                    color: Appearance.colors.tertiary
                }
            }

            MaterialSymbol {
                anchors.centerIn: parent
                text: "favorite"
                iconSize: 96
                fill: 1
                color: Appearance.colors.onPrimary
            }
        }

        actions: [
            TextButton {
                iconOnly: parent ? parent.compactActions : false
                compactSize: parent ? parent.actionSize : 48
                implicitHeight: iconOnly ? compactSize : 48
                wavy: true
                symbol: "play_arrow"
                burst: "play"
                text: qsTr("Play")
                enabled: root.songs.count > 0
                onClicked: Player.playFromModel(root.songs, 0)
            }, TextButton {
                visible: Library.youtubeMusic && Library.youtubeSignedIn
                iconOnly: parent ? parent.compactActions : false
                compactSize: parent ? parent.actionSize : 48
                implicitHeight: iconOnly ? compactSize : 48
                symbol: "refresh"
                text: qsTr("Refresh Library")
                enabled: !Library.loadingSavedSongs
                onClicked: Library.refreshYoutubeCollection()
            }
        ]
    }
}
