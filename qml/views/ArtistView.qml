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

// Music artists and channels share the artist page and native player.
Flickable {
    id: root

    /// a section's heading, with room above and below
    component Heading: Item {
        id: heading

        property real margin
        property alias title: header.title
        property alias symbol: header.symbol
        property alias iconShape: header.iconShape
        property alias showsSeeAll: header.showsSeeAll
        signal seeAll()

        width: parent?.width ?? 0
        height: 24 + header.height + 10

        SectionHeader {
            id: header
            x: heading.margin
            y: 24
            width: Math.max(0, heading.width - 2 * heading.margin)
            onSeeAll: heading.seeAll()
        }
    }

    // pages run up under the top bar, which floats over them with no
    // background of its own; they start below it
    topMargin: Appearance.sizes.topBarHeight

    /// the artist it opened on. a page kept behind a newer one (PageHost)
    /// holds on to its own rather than following the library elsewhere
    property artist artist

    Binding {
        target: root
        property: "artist"
        value: Library.currentArtist
        when: root.visible
        restoreMode: Binding.RestoreNone
    }
    readonly property real margin: Appearance.sizes.pageMargin
    readonly property bool hasVideos: Library.artistVideos.count > 0
    readonly property bool showAlbums: Library.artistAlbums.count > 0 || !hasVideos || Library.currentArtistHasMoreReleases

    /// whether something `top` down the page and `height` tall is in sight,
    /// or within `slack` of it (HomeView.reaches)
    function reaches(top: real, height: real, slack: real): bool {
        return top + height > root.contentY - slack && top < root.contentY + root.height + slack;
    }

    contentHeight: column.implicitHeight + Appearance.sizes.playerBarClearance
    boundsBehavior: Flickable.StopAtBounds
    ScrollBar.vertical: StyledScrollBar {
        topPadding: 3 + Appearance.sizes.topBarHeight
    }

    Column {
        id: column
        width: root.width

        CollectionHero {
            width: root.width
            artworkUrl: root.artist.artworkUrl
            circular: true
            kind: "ARTIST"
            title: root.artist.name
            titleSize: 38

            actions: [
                TextButton {
                    iconOnly: parent ? parent.compactActions : false
                    compactSize: parent ? parent.actionSize : 48
                    implicitHeight: iconOnly ? compactSize : 48
                    wavy: true
                    symbol: "play_arrow"
                    burst: "play"
                    text: qsTr("Play")
                    enabled: Library.artistTopSongs.count > 0 || root.hasVideos
                    onClicked: Player.playFromModel(Library.artistTopSongs.count > 0 ? Library.artistTopSongs : Library.artistVideos, 0)
                },
                TextButton {
                    visible: Library.youtubeSignedIn && Library.currentArtistSubscribeKnown
                    iconOnly: parent ? parent.compactActions : false
                    compactSize: parent ? parent.actionSize : 48
                    implicitHeight: iconOnly ? compactSize : 48
                    variant: Library.currentArtistSubscribed ? TextButton.Outlined : TextButton.Tonal
                    symbol: Library.currentArtistSubscribed ? "how_to_reg" : "person_add"
                    text: Library.currentArtistSubscribed ? qsTr("Subscribed") : qsTr("Subscribe")
                    busy: Library.collectionBusy
                    enabled: !Library.collectionBusy
                    onClicked: Library.toggleCurrentArtistSubscribed()
                }
            ]
        }

        Item {
            width: root.width
            height: 240
            Reveal.shown: Library.loadingArtist

            Column {
                anchors.centerIn: parent
                spacing: 12
                LoadingSpinner {
                    anchors.horizontalCenter: parent.horizontalCenter
                }
                StyledText {
                    text: qsTr("Loading albums…")
                    color: Appearance.colors.onSurfaceVariant
                }
            }
        }

        Heading {
            margin: root.margin
            Reveal.shown: Library.artistTopSongs.count > 0
            title: qsTr("Top Songs")
            symbol: "music_note"
            iconShape: "pill"
            showsSeeAll: Library.currentArtistHasAllSongs
            onSeeAll: Library.showArtistAllSongs()
        }

        Repeater {
            model: Library.artistTopSongs

            SongRow {
                x: root.margin
                width: root.width - 2 * root.margin
                songs: Library.artistTopSongs
            }
        }

        Heading {
            margin: root.margin
            Reveal.shown: root.hasVideos
            title: qsTr("Videos")
            symbol: "smart_display"
            iconShape: "clamShell"
            showsSeeAll: Library.currentArtistHasAllVideos
            onSeeAll: Library.showArtistAllVideos()
        }

        Repeater {
            model: Library.artistVideos

            SongRow {
                x: root.margin
                width: root.width - 2 * root.margin
                songs: Library.artistVideos
            }
        }

        Heading {
            margin: root.margin
            Reveal.shown: !Library.loadingArtist && root.showAlbums
            title: qsTr("Albums & Singles")
            symbol: "album"
            iconShape: "sunny"
        }

        EmptyState {
            anchors.horizontalCenter: parent.horizontalCenter
            Reveal.shown: !Library.loadingArtist && root.showAlbums && Library.artistAlbums.count === 0
            symbol: "album"
            title: qsTr("No Albums Found")
        }

        Flow {
            id: albums
            x: root.margin
            width: root.width - 2 * root.margin
            spacing: Appearance.sizes.shelfGap

            Repeater {
                model: Library.artistAlbums

                // a card's place, kept whether the card is there or not: out
                // of sight it is let go of, and its cover with it. a long
                // discography had every cover decoded at once, most of them
                // never drawn and so never handed to the gpu
                Item {
                    id: place

                    required property album album

                    width: Appearance.sizes.cardSize
                    height: Appearance.sizes.cardSize + 64

                    // built half a screen ahead, drawn only in sight; the
                    // place itself stays, as the flow lays out only what shows
                    Loader {
                        active: root.reaches(column.y + albums.y + place.y, place.height, root.height / 2)
                        visible: root.reaches(column.y + albums.y + place.y, place.height, 0)
                        asynchronous: true
                        sourceComponent: MediaCard {
                            artworkUrl: place.album.artworkUrl
                            title: place.album.name
                            subtitle: place.album.releaseDate.slice(0, 4)
                            onClicked: Library.selectAlbum(place.album)
                        }
                    }
                }
            }
        }
        Item {
            width: root.width
            height: 64
            visible: Library.currentArtistHasMoreReleases || Library.loadingArtistReleases
            TextButton {
                anchors.centerIn: parent
                variant: TextButton.Tonal
                symbol: "unfold_more"
                text: qsTr("Show All Releases")
                busy: Library.loadingArtistReleases
                enabled: !Library.loadingArtistReleases
                onClicked: Library.loadAllArtistReleases()
            }
        }

        // Wikipedia, Wikidata and Commons, once the user has asked for them
        ArtistAbout {
            objectName: "artistAbout"
            width: root.width
            artist: root.artist
            margin: root.margin
        }
    }
}
