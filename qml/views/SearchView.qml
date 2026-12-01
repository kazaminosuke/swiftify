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

// Search (GlobalSearchView): categories and history when empty, results after.
Flickable {
    id: root

    // pages run up under the top bar, which floats over them with no
    // background of its own; they start below it
    topMargin: Appearance.sizes.topBarHeight

    readonly property real margin: Appearance.sizes.pageMargin
    readonly property real gridGap: Appearance.sizes.shelfGap
    readonly property real gridAvailable: Math.max(140, width - 2 * margin + gridGap)
    readonly property int gridColumns: Math.max(1, Math.floor(gridAvailable / 200))
    readonly property real gridTile: Math.max(110, gridAvailable / gridColumns - gridGap)
    readonly property bool empty: Library.searchQuery.trim().length === 0
    readonly property bool youtubeQuery: Library.youtubeMusic && !empty && !Library.searchIsCatchphrase
        && !Library.searchIsLink

    contentHeight: column.implicitHeight + 24 + Appearance.sizes.playerBarClearance
    boundsBehavior: Flickable.StopAtBounds
    ScrollBar.vertical: StyledScrollBar { topPadding: 3 + Appearance.sizes.topBarHeight }

    /// whether something `top` down the page and `height` tall is in sight,
    /// or within `slack` of it
    function reaches(top: real, height: real, slack: real): bool {
        return top + height > root.contentY - slack && top < root.contentY + root.height + slack
    }

    Genres {
        id: genres
    }

    Stickers {
        width: root.width
        height: 220
        key: "search"
        count: 4
    }

    Column {
        id: column
        y: 24
        width: root.width
        spacing: 0

        // nothing typed: recent searches, what was played from here, and categories
        Column {
            width: root.width
            Reveal.shown: root.empty

            Item {
                x: root.margin
                width: root.width - 2 * root.margin
                height: 48
                Reveal.shown: Library.recentSearches.length > 0

                TitleText {
                    anchors.verticalCenter: parent.verticalCenter
                    text: qsTr("Recent Searches")
                    font.pixelSize: Appearance.fontSize.title
                    font.weight: Font.Bold
                }
                TextButton {
                    anchors.right: parent.right
                    anchors.verticalCenter: parent.verticalCenter
                    variant: TextButton.Text
                    text: qsTr("Clear")
                    onClicked: Library.clearRecentSearches()
                }
            }

            Flow {
                x: root.margin
                width: root.width - 2 * root.margin
                spacing: 8
                bottomPadding: Library.recentSearches.length > 0 ? 18 : 0
                visible: Library.recentSearches.length > 0

                Repeater {
                    model: root.empty ? Library.recentSearches : []

                    Rectangle {
                        id: chip
                        required property string modelData
                        height: 36
                        width: chipLabel.width + 34 + 38
                        radius: 18
                        color: chipArea.containsMouse ? Appearance.colors.surfaceContainerHigh : Appearance.colors.surfaceContainer
                        border.width: 1
                        border.color: Appearance.colors.outlineVariant

                        MouseArea {
                            id: chipArea
                            anchors.fill: parent
                            hoverEnabled: true
                            cursorShape: Qt.PointingHandCursor
                            onClicked: Library.useRecentSearch(chip.modelData)
                        }
                        MaterialSymbol {
                            x: 10
                            anchors.verticalCenter: parent.verticalCenter
                            text: "history"
                            iconSize: 18
                            color: Appearance.colors.onSurfaceVariant
                        }
                        StyledText {
                            id: chipLabel
                            objectName: "recentChipLabel"
                            x: 34
                            anchors.verticalCenter: parent.verticalCenter
                            width: Math.min(implicitWidth, 260)
                            text: chip.modelData
                            elide: Text.ElideRight
                        }
                        IconButton {
                            id: chipClose
                            objectName: "recentChipClose"
                            anchors.right: parent.right
                            anchors.rightMargin: 4
                            anchors.verticalCenter: parent.verticalCenter
                            size: 28
                            symbol: "close"
                            iconSize: 16
                            tooltip: qsTr("Remove from recent searches")
                            onClicked: Library.removeRecentSearch(chip.modelData)
                        }
                    }
                }
            }

            Item {
                x: root.margin
                width: root.width - 2 * root.margin
                height: 48
                Reveal.shown: Library.searchHistory.count > 0

                TitleText {
                    anchors.verticalCenter: parent.verticalCenter
                    text: qsTr("Played from Search")
                    font.pixelSize: Appearance.fontSize.title
                    font.weight: Font.Bold
                }
                TextButton {
                    anchors.right: parent.right
                    anchors.verticalCenter: parent.verticalCenter
                    variant: TextButton.Text
                    text: qsTr("Clear")
                    onClicked: Library.clearSearchHistory()
                }
            }

            Repeater {
                model: root.empty ? Library.searchHistoryPreview : null

                SongRow {
                    x: root.margin
                    width: root.width - 2 * root.margin
                    songs: Library.searchHistoryPreview
                    showsNumber: false
                    fromSearch: true
                }
            }

            StyledText {
                x: root.margin
                topPadding: Library.searchHistory.count > 0 ? 26 : 0
                bottomPadding: 18
                text: qsTr("Browse Categories")
                font.pixelSize: 32
                font.weight: Font.Bold
            }

            Flow {
                x: root.margin
                width: root.width - 2 * root.margin
                spacing: 16

                Repeater {
                    model: genres.featured

                    GenreCard {
                        required property var modelData
                        name: modelData.name
                        symbol: modelData.symbol
                        startColor: modelData.start
                        endColor: modelData.end
                        onClicked: Library.searchQuery = name
                    }
                }
            }
        }

        // the phrase
        Item {
            width: root.width
            height: 360
            Reveal.shown: !root.empty && Library.searchIsCatchphrase

            Column {
                anchors.centerIn: parent
                spacing: 16

                MaterialSymbol {
                    anchors.horizontalCenter: parent.horizontalCenter
                    width: 48
                    height: 48
                    text: "auto_awesome"
                    iconSize: 42
                    fill: 1
                    color: Appearance.colors.primary
                }
                TitleText {
                    anchors.horizontalCenter: parent.horizontalCenter
                    text: UiState.catchphrase
                    font.pixelSize: Appearance.fontSize.headline
                    font.weight: Font.Bold
                }
                StyledText {
                    anchors.horizontalCenter: parent.horizontalCenter
                    text: qsTr("You found it.")
                    color: Appearance.colors.onSurfaceVariant
                }
            }
        }

        Column {
            x: root.margin
            width: root.width - 2 * root.margin
            spacing: 10
            Reveal.shown: root.youtubeQuery

            Flow {
                width: parent.width
                spacing: 8

                Repeater {
                    model: [
                        { title: qsTr("All Results"), filter: Library.SearchFilter.All },
                        { title: qsTr("Songs"), filter: Library.SearchFilter.Songs },
                        { title: qsTr("Albums"), filter: Library.SearchFilter.Albums },
                        { title: qsTr("Artists"), filter: Library.SearchFilter.Artists },
                        { title: qsTr("Playlists"), filter: Library.SearchFilter.Playlists }
                    ]
                    TextButton {
                        required property var modelData
                        text: modelData.title
                        checkable: true
                        autoExclusive: true
                        checked: Library.searchFilter === modelData.filter
                        variant: checked ? TextButton.Tonal : TextButton.Outlined
                        onClicked: Library.searchFilter = modelData.filter
                    }
                }
            }

            Column {
                width: parent.width
                Reveal.shown: Library.searchSuggestions.length > 0

                StyledText {
                    text: qsTr("Search suggestions")
                    color: Appearance.colors.onSurfaceVariant
                }

                Flow {
                    width: parent.width
                    spacing: 6

                    Repeater {
                        model: Library.searchSuggestions

                        TextButton {
                            id: suggestion
                            required property string modelData
                            text: labelMetrics.elidedText
                            symbol: "search"
                            variant: TextButton.Text
                            Accessible.name: modelData
                            onClicked: Library.useSearchSuggestion(modelData)

                            TextMetrics {
                                id: labelMetrics
                                text: suggestion.modelData
                                font.family: Appearance.fontFamily
                                font.pixelSize: Appearance.fontSize.small
                                font.weight: Font.DemiBold
                                elide: Qt.ElideRight
                                elideWidth: Math.max(32, root.width - 2 * root.margin - 70)
                            }
                        }
                    }
                }
            }
        }

        StyledText {
            x: root.margin
            width: root.width - 2 * root.margin
            topPadding: 12
            wrapMode: Text.Wrap
            Reveal.shown: Library.searchIsLink && !Library.hasSearchResults && !Library.searching
            text: qsTr("Press Enter to open a YouTube Music link.")
            color: Appearance.colors.onSurfaceVariant
        }

        Item {
            width: root.width
            height: 280
            Reveal.shown: !root.empty && !Library.searchIsCatchphrase && Library.searching

            Column {
                anchors.centerIn: parent
                spacing: 12
                LoadingSpinner { anchors.horizontalCenter: parent.horizontalCenter }
                StyledText {
                    text: Library.youtubeMusic ? qsTr("Searching YouTube Music…") : qsTr("Searching Spotify…")
                    color: Appearance.colors.onSurfaceVariant
                }
            }
        }

        Item {
            width: root.width
            height: 360
            Reveal.shown: !root.empty && !Library.searchIsCatchphrase && !Library.searching && !Library.hasSearchResults
                && !Library.searchIsLink && !Library.searchFailed && !Library.canLoadMoreSearch

            EmptyState {
                anchors.centerIn: parent
                symbol: "search_off"
                title: qsTr("No Results for “%1”").arg(Library.searchQuery.trim())
                description: qsTr("Check the spelling or try a new search.")
            }
        }

        Column {
            x: root.margin
            width: root.width - 2 * root.margin
            spacing: 10
            Reveal.shown: root.youtubeQuery && Library.searchFailed

            StyledText {
                width: parent.width
                wrapMode: Text.Wrap
                text: qsTr("Could not load search results.")
            }

            TextButton {
                text: qsTr("Retry Search")
                symbol: "refresh"
                onClicked: Library.retrySearch()
            }
        }

        // results
        Column {
            id: results
            width: root.width
            Reveal.shown: !root.empty && !Library.searchIsCatchphrase && !Library.searching && Library.hasSearchResults
            spacing: 0

            TitleText {
                x: root.margin
                Reveal.shown: Library.searchSongs.count > 0
                bottomPadding: 10
                text: qsTr("Songs")
                font.pixelSize: Appearance.fontSize.title
                font.weight: Font.Bold
            }

            Repeater {
                model: Library.searchSongs

                SongRow {
                    x: root.margin
                    width: root.width - 2 * root.margin
                    songs: Library.searchSongs
                    showsNumber: false
                    fromSearch: true
                }
            }

            Column {
                id: albumsSection
                objectName: "searchAlbumsGridSection"
                width: root.width
                topPadding: Library.searchSongs.count > 0 ? 28 : 0
                spacing: 13
                Reveal.shown: Library.searchAlbums.count > 0

                SectionHeader {
                    x: root.margin
                    width: Math.max(0, root.width - 2 * root.margin)
                    title: qsTr("Albums")
                    symbol: "album"
                    iconShape: "sunny"
                }

                Flow {
                    id: albumsGrid
                    objectName: "searchAlbumsGrid"
                    x: root.margin
                    width: Math.max(0, root.width - 2 * root.margin)
                    spacing: root.gridGap

                    Repeater {
                        model: Library.searchAlbums

                        MediaCard {
                            required property album album
                            artworkSize: root.gridTile
                            artworkUrl: album.artworkUrl
                            title: album.name
                            subtitle: album.artists
                            onClicked: Library.selectAlbum(album)
                        }
                    }
                }
            }

            Column {
                id: artistsSection
                objectName: "searchArtistsGridSection"
                width: root.width
                topPadding: (Library.searchSongs.count > 0 || Library.searchAlbums.count > 0) ? 28 : 0
                spacing: 13
                Reveal.shown: Library.searchArtists.count > 0

                SectionHeader {
                    x: root.margin
                    width: Math.max(0, root.width - 2 * root.margin)
                    title: qsTr("Artists")
                    symbol: "person"
                    iconShape: "cookie12"
                }

                Flow {
                    id: artistsGrid
                    objectName: "searchArtistsGrid"
                    x: root.margin
                    width: Math.max(0, root.width - 2 * root.margin)
                    spacing: root.gridGap

                    Repeater {
                        model: Library.searchArtists

                        MediaCard {
                            required property artist artist
                            artworkSize: root.gridTile
                            artworkUrl: artist.artworkUrl
                            title: artist.name
                            circular: true
                            titleLines: 1
                            badgeSymbol: "chevron_right"
                            onClicked: Library.selectArtist(artist)
                        }
                    }
                }
            }

            Column {
                id: playlistsSection
                objectName: "searchPlaylistsGridSection"
                width: root.width
                topPadding: (Library.searchSongs.count > 0 || Library.searchAlbums.count > 0 || Library.searchArtists.count > 0) ? 28 : 0
                spacing: 13
                Reveal.shown: Library.searchPlaylists.count > 0

                SectionHeader {
                    x: root.margin
                    width: Math.max(0, root.width - 2 * root.margin)
                    title: qsTr("Playlists")
                    symbol: "queue_music"
                    iconShape: "bun"
                }

                Flow {
                    id: playlistsGrid
                    objectName: "searchPlaylistsGrid"
                    x: root.margin
                    width: Math.max(0, root.width - 2 * root.margin)
                    spacing: root.gridGap

                    Repeater {
                        model: Library.searchPlaylists

                        MediaCard {
                            required property playlist playlist
                            artworkSize: root.gridTile
                            artworkUrl: playlist.artworkUrl
                            fallbackKey: playlist.id.length > 0 ? playlist.id : playlist.name
                            title: playlist.name
                            subtitle: playlist.ownerDisplayName
                            onClicked: Library.selectPlaylist(playlist)
                        }
                    }
                }
            }
        }

        TextButton {
            x: root.margin
            Reveal.shown: root.youtubeQuery && Library.canLoadMoreSearch
            text: qsTr("Load More Results")
            variant: TextButton.Tonal
            busy: Library.loadingMoreSearch
            enabled: !Library.searching && !busy
            onClicked: Library.loadMoreSearch()
        }
    }
}
