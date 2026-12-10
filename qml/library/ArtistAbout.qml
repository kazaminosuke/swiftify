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

// the artist page's About section: the logo, what Wikipedia says, when and
// where they started, the signature, and where to read more, each picture
// with its credit. asked of Wikimedia only once the user has turned it on;
// until then a card offers it, and can be put away.
Column {
    id: root

    property artist artist
    property real margin: Appearance.sizes.pageMargin
    property bool expanded: false

    readonly property bool asking: !Settings.artistInfo && !Settings.artistInfoAsked
    readonly property bool showing: Settings.artistInfo && ArtistInfo.found && ArtistInfo.artistId === root.artist.id

    spacing: 14
    visible: asking || showing

    onArtistChanged: {
        root.expanded = false
        ArtistInfo.lookUp(root.artist)
    }
    Component.onCompleted: ArtistInfo.lookUp(root.artist)

    component Plate: Rectangle {
        id: plate
        property url source
        property string credit
        property url page
        property real pictureHeight: 72
        readonly property bool ready: picture.status === Image.Ready
        /// as wide as the picture at its height, from the size it loaded at
        readonly property real pictureWidth: picture.implicitHeight > 0
            ? pictureHeight * picture.implicitWidth / picture.implicitHeight : pictureHeight

        width: Math.min(parent ? parent.width : 0, Math.max(160, pictureWidth + 40))
        height: pictureHeight + 24 + (creditText.visible ? creditText.implicitHeight + 6 : 0)
        visible: source.toString().length > 0 && picture.status !== Image.Error
        radius: 16
        // pictures of ink and logos are made for paper
        color: "#f4f1ea"

        Image {
            id: picture
            x: 20
            y: 12
            width: parent.width - 40
            height: plate.pictureHeight
            fillMode: Image.PreserveAspectFit
            horizontalAlignment: Image.AlignHCenter
            asynchronous: true
            sourceSize.height: plate.pictureHeight * 2
            source: plate.source.toString().length > 0 ? "image://art/" + encodeURIComponent(plate.source.toString()) : ""
        }
        StyledText {
            id: creditText
            anchors.horizontalCenter: parent.horizontalCenter
            anchors.bottom: parent.bottom
            anchors.bottomMargin: 8
            width: parent.width - 20
            visible: plate.credit.length > 0
            horizontalAlignment: Text.AlignHCenter
            text: plate.credit
            elide: Text.ElideRight
            font.pixelSize: Appearance.fontSize.smallest
            color: "#5b574f"
        }
        MouseArea {
            anchors.fill: parent
            enabled: plate.page.toString().length > 0
            cursorShape: Qt.PointingHandCursor
            onClicked: App.openUrl(plate.page.toString())
        }
    }

    component LinkButton: TextButton {
        property url link
        visible: link.toString().length > 0
        variant: TextButton.Tonal
        implicitHeight: 36
        onClicked: App.openUrl(link.toString())
    }

    TitleText {
        x: root.margin
        topPadding: 18
        text: qsTr("About the Artist")
        font.pixelSize: Appearance.fontSize.title
        font.weight: Font.Bold
    }

    // offered once: what turning it on sends, and to whom
    Rectangle {
        objectName: "artistInfoOffer"
        x: root.margin
        width: parent.width - 2 * root.margin
        visible: root.asking
        height: offer.implicitHeight + 32
        radius: 20
        color: Appearance.colors.surfaceContainer

        Column {
            id: offer
            x: 16
            y: 16
            width: parent.width - 32
            spacing: 12
            StyledText {
                width: parent.width
                text: qsTr("Show the artist's biography, logo and signature from Wikipedia and Wikidata?")
                wrapMode: Text.Wrap
                font.weight: Font.DemiBold
                color: Appearance.colors.onSurface
            }
            StyledText {
                width: parent.width
                text: qsTr("The artist's name and YouTube channel are sent to Wikimedia. Nothing about you is sent, and you can turn it off in Settings.")
                wrapMode: Text.Wrap
                font.pixelSize: Appearance.fontSize.small
                color: Appearance.colors.onSurfaceVariant
            }
            Row {
                spacing: 8
                TextButton {
                    objectName: "artistInfoTurnOn"
                    text: qsTr("Turn On")
                    onClicked: {
                        Settings.artistInfoAsked = true
                        Settings.artistInfo = true
                    }
                }
                TextButton {
                    variant: TextButton.Text
                    text: qsTr("Not Now")
                    onClicked: Settings.artistInfoAsked = true
                }
            }
        }
    }

    Plate {
        objectName: "artistLogo"
        x: root.margin
        source: root.showing ? ArtistInfo.logoUrl : ""
        credit: ArtistInfo.logoCredit
        page: ArtistInfo.logoPage
        pictureHeight: 80
    }

    StyledText {
        x: root.margin
        width: Math.min(parent.width - 2 * root.margin, 820)
        visible: root.showing && ArtistInfo.description.length > 0
        text: ArtistInfo.description
        wrapMode: Text.Wrap
        font.weight: Font.DemiBold
        color: Appearance.colors.onSurface
    }

    StyledText {
        x: root.margin
        width: Math.min(parent.width - 2 * root.margin, 820)
        visible: root.showing && ArtistInfo.facts.length > 0
        text: ArtistInfo.facts
        wrapMode: Text.Wrap
        font.pixelSize: Appearance.fontSize.small
        color: Appearance.colors.onSurfaceVariant
    }

    Column {
        x: root.margin
        width: Math.min(parent.width - 2 * root.margin, 820)
        visible: root.showing && ArtistInfo.summary.length > 0
        spacing: 6

        StyledText {
            id: summary
            objectName: "artistSummary"
            width: parent.width
            text: ArtistInfo.summary
            wrapMode: Text.Wrap
            maximumLineCount: root.expanded ? 1000 : 5
            elide: Text.ElideRight
            lineHeight: 1.15
            color: Appearance.colors.onSurface
        }
        TextButton {
            visible: summary.truncated || root.expanded
            variant: TextButton.Text
            text: root.expanded ? qsTr("Show Less") : qsTr("Read More")
            onClicked: root.expanded = !root.expanded
        }
        StyledText {
            width: parent.width
            text: qsTr("From Wikipedia, under CC BY-SA 4.0")
            font.pixelSize: Appearance.fontSize.smaller
            color: Appearance.colors.onSurfaceVariant
        }
    }

    Flow {
        x: root.margin
        width: parent.width - 2 * root.margin
        visible: root.showing
        spacing: 12

        Plate {
            objectName: "artistSignature"
            source: root.showing ? ArtistInfo.signatureUrl : ""
            credit: ArtistInfo.signatureCredit
            page: ArtistInfo.signaturePage
            pictureHeight: 64
        }
        // a picture of them where the service has none
        Plate {
            source: root.showing && root.artist.artworkUrl.toString().length === 0 ? ArtistInfo.imageUrl : ""
            credit: ArtistInfo.imageCredit
            page: ArtistInfo.imagePage
            pictureHeight: 160
        }
    }

    Flow {
        x: root.margin
        width: parent.width - 2 * root.margin
        visible: root.showing
        spacing: 8

        LinkButton {
            symbol: "menu_book"
            text: qsTr("Wikipedia")
            link: ArtistInfo.articleUrl
        }
        LinkButton {
            symbol: "language"
            text: qsTr("Website")
            link: ArtistInfo.website
        }
        LinkButton {
            symbol: "database"
            text: qsTr("Wikidata")
            link: ArtistInfo.wikidataUrl
        }
        LinkButton {
            symbol: "album"
            text: qsTr("MusicBrainz")
            link: ArtistInfo.musicBrainzUrl
        }
    }
}
