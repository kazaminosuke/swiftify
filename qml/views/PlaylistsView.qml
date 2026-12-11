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

// My Playlists, or the pinned ones (PlaylistGridView / PinnedPlaylistsView):
// an adaptive grid of 180-240 px tiles. `local`, it is Local Files: the
// playlists made on this computer, after a card for every file. `smart`, it
// is those that fill themselves, and some more to make.
GridView {
    id: root

    property bool pinnedOnly: false
    property bool local: false
    property bool smart: false
    readonly property PlaylistListModel source: local ? LocalFiles.playlists
                                                : smart ? SmartPlaylists.playlists
                                                : pinnedOnly ? Library.pinnedPlaylists
                                                : Library.youtubeMusic ? Library.displayedPlaylists : Library.playlists
    /// the library's own list filters and sorts like Albums and Artists
    readonly property bool showsTools: !local && !smart && !pinnedOnly && Library.youtubeMusic && Library.youtubeSignedIn
    /// the tiles ahead of the playlists: a new playlist's, then local tracks'
    readonly property int leading: pinnedOnly ? 0 : (local ? 2 : 1)
    readonly property real margin: Appearance.sizes.pageMargin
    // whole columns at least 200 px wide that fill the width exactly: the
    // grid lays columns out by cellWidth, so tile plus gap has to divide it.
    // each cell's 20 px gap is split either side of its tile, and the grid
    // reaches 10 px past the margin so the tiles themselves line up with it
    readonly property real available: Math.max(140, width - 2 * margin + 20)
    readonly property int columns: Math.max(1, Math.floor(available / 200))
    readonly property real tile: Math.max(100, available / columns - 20)
    property playlist menuPlaylist
    readonly property bool canDelete: local || smart || menuPlaylist.isSmart || (Library.youtubeMusic && Library.youtubeSignedIn
        && Library.canEditPlaylist(menuPlaylist))

    leftMargin: margin - 10
    rightMargin: margin - 10
    // under the top bar, which floats over the page, and a little more
    topMargin: Appearance.sizes.topBarHeight + 24
    bottomMargin: Appearance.sizes.playerBarClearance
    cellWidth: available / columns
    cellHeight: tile + 86
    boundsBehavior: Flickable.StopAtBounds
    reuseItems: true
    ScrollBar.vertical: StyledScrollBar { topPadding: 3 + Appearance.sizes.topBarHeight }

    // what they hold changes with what is listened to
    Component.onCompleted: {
        if (smart) {
            SmartPlaylists.refresh()
        }
    }

    // the new-playlist tile comes first on the full grid; a persistent model
    // wrapper prevents header destruction (and filter focus loss) while typing.
    model: PlaylistGridModel {
        id: gridModel
        source: root.source
        leading: root.leading
    }

    header: Item {
        width: root.available
        height: root.showsTools ? 120 : 64
        // under the tiles, which the grid puts at 1: its stickers reach down
        // behind the first row
        z: 0.5

        Stickers {
            anchors.fill: parent
            anchors.topMargin: -24
            anchors.bottomMargin: -24
            key: root.local ? "local" : root.smart ? "smart" : root.pinnedOnly ? "pinned" : "playlists"
            count: 4
            maximumSize: 150
        }

        Loader {
            x: 10
            y: 72
            width: parent.width - 20
            active: root.showsTools
            sourceComponent: Flow {
                spacing: 12
                OutlinedTextField {
                    objectName: "playlistsFilterField"
                    width: Math.min(320, parent.width)
                    placeholder: qsTr("Filter playlists")
                    text: Library.collectionFilter
                    onTextEdited: Library.collectionFilter = text
                }
                SegmentedControl {
                    currentIndex: Library.collectionSort
                    segments: [
                        Segment { text: qsTr("Recently Added"); symbol: "history" },
                        Segment { text: qsTr("Title"); symbol: "sort_by_alpha" },
                        Segment { text: qsTr("Owner"); symbol: "person" }
                    ]
                    onActivated: (index) => Library.collectionSort = index
                }
            }
        }
        TitleText {
            x: 10
            y: 32 - height / 2
            text: root.local ? qsTr("Local Files") : root.smart ? qsTr("Smart Playlists") : root.pinnedOnly ? qsTr("Pinned Playlists") : qsTr("My Playlists")
            font.pixelSize: Appearance.fontSize.display
            font.weight: Font.Bold
        }
        Row {
            anchors.right: parent.right
            anchors.rightMargin: 10
            y: 32 - height / 2
            visible: root.local && LocalFiles.sources.length > 0
            spacing: 4

            IconButton {
                objectName: "rescanButton"
                anchors.verticalCenter: parent.verticalCenter
                symbol: "refresh"
                tooltip: LocalFiles.scanning ? qsTr("Looking…") : qsTr("Look Again")
                enabled: !LocalFiles.scanning
                onClicked: LocalFiles.rescan()
            }
            TextButton {
                objectName: "addFolderButton"
                anchors.verticalCenter: parent.verticalCenter
                variant: TextButton.Tonal
                symbol: "create_new_folder"
                text: qsTr("Add Folder")
                onClicked: picker.item.pickFolder()
            }
        }
    }

    Loader {
        id: picker
        active: root.local
        sourceComponent: MusicPicker {}
    }

    footer: Item {
        readonly property bool asksForFolder: root.local && LocalFiles.sources.length === 0
        readonly property bool asksForAccount: !root.local && !root.smart && !root.pinnedOnly && Library.youtubeMusic
                                               && !Library.youtubeSignedIn && root.source.count === 0

        width: root.available
        height: prompt.active ? prompt.height + 48 : templates.active ? templates.height + 48 : 0

        Loader {
            id: templates
            x: 10
            y: 12
            width: parent.width - 20
            active: root.smart
            sourceComponent: Column {
                spacing: 16

                SectionHeader {
                    width: parent.width
                    title: qsTr("Make One")
                    symbol: "auto_awesome"
                    iconShape: "sunny"
                }
                SmartTemplates {
                    width: parent.width
                }
            }
        }

        Loader {
            id: prompt
            anchors.horizontalCenter: parent.horizontalCenter
            y: 24
            width: Math.min(420, parent.width)
            active: parent.asksForFolder || parent.asksForAccount
            sourceComponent: EmptyState {
                width: prompt.width
                symbol: root.local ? "folder_open" : "account_circle"
                title: root.local ? qsTr("Add your music") : qsTr("Connect YouTube Music")
                description: root.local ? qsTr("Songs in the folders you add appear here. You can also drop them onto the window.")
                                        : qsTr("Your saved and liked songs, albums, artists and playlists appear here once your account is connected.")
                actionText: root.local ? qsTr("Add Folder") : qsTr("Connect Account")
                actionSymbol: root.local ? "create_new_folder" : "login"
                onActionTriggered: root.local ? picker.item.pickFolder() : UiState.openSettings("account")
            }
        }
    }

    delegate: Item {
        id: cell

        required property int index
        readonly property bool isNewTile: !root.pinnedOnly && index === 0
        readonly property bool isTracksTile: root.local && index === 1
        readonly property playlist playlist: root.source.at(index - root.leading)

        width: root.cellWidth
        height: root.cellHeight

        // every music file of the person's own, as a list
        MediaCard {
            x: 10
            visible: cell.isTracksTile
            artworkSize: root.tile
            placeholderSymbol: "folder_open"
            title: qsTr("Local Tracks")
            subtitle: Format.songCount(LocalFiles.songs.count)
            onClicked: Library.showLocalTracks()
        }

        MediaCard {
            x: 10
            visible: !cell.isNewTile && !cell.isTracksTile
            artworkSize: root.tile
            artworkUrl: cell.playlist.artworkUrl
            fallbackKey: cell.playlist.id.length > 0 ? cell.playlist.id : cell.playlist.name
            placeholderSymbol: "queue_music"
            title: cell.playlist.name
            subtitle: Format.songCount(cell.playlist.songCount)
            onClicked: Library.selectPlaylist(cell.playlist)
            onSecondaryClicked: {
                root.menuPlaylist = cell.playlist
                pinMenu.popupHere()
            }

            Rectangle {
                x: root.tile - width - 8
                y: 8
                Reveal.shown: Library.pinsRevision >= 0 && Library.isPinned(cell.playlist.id)
                width: 28
                height: 28
                radius: 14
                color: Qt.rgba(0, 0, 0, 0.55)

                MaterialSymbol {
                    anchors.centerIn: parent
                    text: "push_pin"
                    iconSize: 15
                    fill: 1
                    color: "white"
                }
            }
        }

        // a dashed tile that starts a new playlist
        RippleButton {
            x: 10
            visible: cell.isNewTile
            width: root.tile
            height: root.tile
            buttonRadius: Appearance.sizes.artworkRadius
            colBackground: Appearance.colors.surfaceContainerHigh
            colBackgroundHover: Appearance.colors.surfaceContainerHighest
            // a local one holds files, and is kept on this computer
            onClicked: root.local ? UiState.createLocalPlaylistRequested(null)
                     : root.smart ? UiState.smartPlaylistRequested("") : UiState.beginCreatePlaylist()

            contentItem: Column {
                spacing: 10

                Item { width: 1; height: (root.tile - 80) / 2 }

                Rectangle {
                    anchors.horizontalCenter: parent.horizontalCenter
                    width: 44
                    height: 44
                    radius: 22
                    color: Appearance.colors.primaryContainer

                    MaterialSymbol {
                        anchors.centerIn: parent
                        text: "add"
                        iconSize: 26
                        color: Appearance.colors.onPrimaryContainer
                    }
                }
                StyledText {
                    anchors.horizontalCenter: parent.horizontalCenter
                    width: Math.min(implicitWidth, root.tile - 16)
                    horizontalAlignment: Text.AlignHCenter
                    wrapMode: Text.Wrap
                    text: root.smart ? qsTr("New Smart Playlist") : qsTr("New Playlist")
                    font.weight: Font.DemiBold
                }
            }
        }
    }


    EmptyState {
        anchors.centerIn: parent
        Reveal.shown: root.pinnedOnly && Library.pinnedPlaylists.count === 0
        symbol: "push_pin"
        title: qsTr("No Pinned Playlists")
        description: qsTr("Right-click a playlist to pin it here.")
    }

    MenuLoader {
        id: pinMenu
        sourceComponent: StyledMenu {
            StyledMenuItem {
                id: pinItem
                readonly property bool pinned: Library.pinsRevision >= 0 && Library.isPinned(root.menuPlaylist.id)
                text: pinned ? qsTr("Unpin Playlist") : qsTr("Pin Playlist")
                symbol: pinned ? "keep_off" : "keep"
                onTriggered: {
                    if (!pinItem.pinned) {
                        UiState.burst(pinItem, "pin")
                    }
                    Library.togglePinned(root.menuPlaylist)
                }
            }
            StyledMenuItem {
                visible: root.menuPlaylist.isSmart
                height: visible ? implicitHeight : 0
                text: qsTr("Edit Rules")
                symbol: "edit"
                onTriggered: UiState.smartPlaylistRequested(root.menuPlaylist.id)
            }
            // spotify's are deleted from their own page, a local one from
            // here too: nothing else lists it
            StyledMenuSeparator {
                visible: root.canDelete
                height: visible ? implicitHeight : 0
            }
            StyledMenuItem {
                visible: root.canDelete
                height: visible ? implicitHeight : 0
                text: qsTr("Delete Playlist")
                symbol: "delete"
                destructive: true
                onTriggered: UiState.deletePlaylistRequested(root.menuPlaylist)
            }
        }
    }
}
