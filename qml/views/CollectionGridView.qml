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
import QtQuick.Controls.Basic
import Swiftify

// the YouTube Music library's albums or subscribed artists: an adaptive grid
// like My Playlists, with a filter and a sort order shared by the library pages
GridView {
    id: root

    property bool artists: false
    readonly property int itemCount: artists ? Library.libraryArtists.count : Library.libraryAlbums.count
    readonly property bool loadingItems: artists ? Library.loadingLibraryArtists : Library.loadingLibraryAlbums

    readonly property real margin: Appearance.sizes.pageMargin
    readonly property real available: Math.max(140, width - 2 * margin + 20)
    readonly property int columns: Math.max(1, Math.floor(available / 200))
    readonly property real tile: Math.max(100, available / columns - 20)

    leftMargin: margin - 10
    rightMargin: margin - 10
    topMargin: Appearance.sizes.topBarHeight + 24
    bottomMargin: Appearance.sizes.playerBarClearance
    cellWidth: available / columns
    cellHeight: tile + 86
    boundsBehavior: Flickable.StopAtBounds
    reuseItems: true
    ScrollBar.vertical: StyledScrollBar { topPadding: 3 + Appearance.sizes.topBarHeight }

    model: artists ? Library.libraryArtists : Library.libraryAlbums

    header: Column {
        width: root.available
        spacing: 12
        bottomPadding: 16

        Item {
            width: parent.width
            height: 64
            TitleText {
                x: 10
                anchors.verticalCenter: parent.verticalCenter
                text: root.artists ? qsTr("Artists") : qsTr("Albums")
                font.pixelSize: Appearance.fontSize.display
                font.weight: Font.Bold
            }
            TextButton {
                anchors.right: parent.right
                anchors.rightMargin: 10
                anchors.verticalCenter: parent.verticalCenter
                variant: TextButton.Tonal
                symbol: "refresh"
                text: qsTr("Refresh")
                visible: Library.youtubeSignedIn
                busy: root.loadingItems
                enabled: !root.loadingItems
                onClicked: Library.refreshLibraryCollections()
            }
        }

        Flow {
            x: 10
            width: parent.width - 20
            spacing: 12
            visible: Library.youtubeSignedIn

            OutlinedTextField {
                width: Math.min(320, parent.width)
                placeholder: root.artists ? qsTr("Filter artists") : qsTr("Filter albums")
                text: Library.collectionFilter
                onTextEdited: Library.collectionFilter = text
            }
            SegmentedControl {
                currentIndex: root.artists ? Math.min(Library.collectionSort, 1) : Library.collectionSort
                segments: root.artists ? artistSorts : albumSorts
                onActivated: (index) => Library.collectionSort = index
                property list<Segment> albumSorts: [
                    Segment { text: qsTr("Recently Added"); symbol: "history" },
                    Segment { text: qsTr("Title"); symbol: "sort_by_alpha" },
                    Segment { text: qsTr("Artist"); symbol: "person" }
                ]
                property list<Segment> artistSorts: [
                    Segment { text: qsTr("Recently Added"); symbol: "history" },
                    Segment { text: qsTr("Name"); symbol: "sort_by_alpha" }
                ]
            }
        }

        Item {
            width: parent.width
            height: 280
            visible: !Library.youtubeSignedIn || (!root.loadingItems && root.itemCount === 0)
            EmptyState {
                anchors.centerIn: parent
                symbol: !Library.youtubeSignedIn ? "account_circle" : root.artists ? "person" : "album"
                actionText: Library.youtubeSignedIn ? "" : qsTr("Connect Account")
                actionSymbol: "login"
                onActionTriggered: UiState.openSettings("account")
                title: !Library.youtubeSignedIn ? qsTr("Connect YouTube Music")
                     : Library.collectionFilter.trim().length > 0 ? qsTr("No Results for “%1”").arg(Library.collectionFilter.trim())
                     : root.artists ? qsTr("No Subscribed Artists") : qsTr("No Saved Albums")
                description: !Library.youtubeSignedIn ? qsTr("Your saved and liked songs, albums, artists and playlists appear here once your account is connected.")
                     : root.artists ? qsTr("Subscribe from an artist's page.") : qsTr("Save albums from their page.")
            }
        }
        Item {
            width: parent.width
            height: 160
            visible: root.loadingItems && root.itemCount === 0
            LoadingSpinner { anchors.centerIn: parent }
        }
    }

    delegate: Item {
        id: cell
        required property int index
        readonly property album album: root.artists ? Library.libraryAlbums.at(-1) : Library.libraryAlbums.at(index)
        readonly property artist artist: root.artists ? Library.libraryArtists.at(index) : Library.libraryArtists.at(-1)
        width: root.cellWidth
        height: root.cellHeight

        MediaCard {
            x: 10
            artworkSize: root.tile
            circular: root.artists
            artworkUrl: root.artists ? cell.artist.artworkUrl : cell.album.artworkUrl
            placeholderSymbol: root.artists ? "person" : "album"
            title: root.artists ? cell.artist.name : cell.album.name
            subtitle: root.artists ? "" : Format.joined([cell.album.artists, cell.album.releaseDate], "  •  ")
            onClicked: root.artists ? Library.selectArtist(cell.artist) : Library.selectAlbum(cell.album)
        }
    }
}
