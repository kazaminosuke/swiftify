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

// the signed-in account's YouTube Music watch history, newest first
SongListPage {
    id: root

    songs: Library.playHistory
    loading: Library.loadingPlayHistory && Library.playHistory.count === 0
    loadingText: qsTr("Loading history…")
    showsEmpty: Library.playHistory.count === 0
    emptySymbol: "history"
    emptyTitle: Library.youtubeSignedIn ? qsTr("No History") : qsTr("Connect your YouTube Music account")
    emptyDescription: Library.youtubeSignedIn ? qsTr("Songs you play on YouTube Music appear here.")
                                              : qsTr("Settings → Account connects it.")

    hero: CollectionHero {
        kind: "HISTORY"
        title: qsTr("History")
        facts: Format.joined([Format.songCount(root.songs.count)], "  •  ")
        description: qsTr("From your YouTube Music account. Remove a song with its More menu.")
        artwork: Rectangle {
            anchors.fill: parent
            radius: Appearance.sizes.artworkRadius
            gradient: Gradient {
                GradientStop { position: 0; color: Appearance.colors.secondary }
                GradientStop { position: 1; color: Appearance.colors.tertiary }
            }
            MaterialSymbol {
                anchors.centerIn: parent
                text: "history"
                iconSize: 96
                fill: 1
                color: Appearance.colors.onSecondary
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
            },
            TextButton {
                iconOnly: parent ? parent.compactActions : false
                compactSize: parent ? parent.actionSize : 48
                implicitHeight: iconOnly ? compactSize : 48
                variant: TextButton.Tonal
                symbol: "refresh"
                text: qsTr("Refresh")
                busy: Library.loadingPlayHistory
                enabled: Library.youtubeSignedIn && !Library.loadingPlayHistory
                onClicked: Library.refreshLibraryCollections()
            }
        ]
    }
}
