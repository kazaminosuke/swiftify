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

// the immersive player's song and controls in one strip, for a window where
// a panel leaves no room beside it for the cover.
Item {
    id: root

    property MaterialScheme scheme: PlayerStyle.darkScheme
    /// the cover was pressed: it is wanted back
    signal artworkRequested()

    implicitHeight: 80

    component Control: TransportButton {
        anchors.verticalCenter: parent ? parent.verticalCenter : undefined
        scheme: root.scheme
        size: 40
        iconSize: 28
        alwaysFilled: true
        iconColor: "white"
        colBackgroundHover: Qt.rgba(1, 1, 1, 0.1)
    }

    SeekBar {
        id: seek
        objectName: "immersiveMiniSeek"
        anchors.left: parent.left
        anchors.right: parent.right
        height: 18
        scheme: root.scheme
        followsCrossfade: true
        activeColor: PlayerStyle.primary
        trackColor: Qt.rgba(1, 1, 1, 0.2)
    }

    ArtworkImage {
        id: cover
        anchors.left: parent.left
        anchors.top: seek.bottom
        anchors.topMargin: 10
        width: 48
        height: 48
        radius: 12
        source: Player.currentArtworkUrl
        crossfade: true

        MouseArea {
            anchors.fill: parent
            cursorShape: Qt.PointingHandCursor
            Accessible.role: Accessible.Button
            Accessible.name: qsTr("Artwork")
            Accessible.onPressAction: root.artworkRequested()
            onClicked: root.artworkRequested()
        }
    }

    Column {
        anchors.left: cover.right
        anchors.leftMargin: 14
        anchors.right: transport.left
        anchors.rightMargin: 14
        anchors.verticalCenter: cover.verticalCenter
        spacing: 2

        ScrollingText {
            width: parent.width
            text: Player.currentSong.name
            horizontalAlignment: Text.AlignLeft
            font.pixelSize: Appearance.fontSize.normal
            font.weight: Font.Bold
            color: "white"
        }
        ScrollingText {
            width: parent.width
            text: Player.currentSong.artists
            horizontalAlignment: Text.AlignLeft
            font.pixelSize: Appearance.fontSize.smallie
            color: Qt.rgba(1, 1, 1, 0.62)
        }
    }

    Row {
        id: transport
        objectName: "immersiveMiniTransport"
        anchors.right: parent.right
        anchors.verticalCenter: cover.verticalCenter
        spacing: 8

        Control {
            effect: TransportButton.NudgeLeft
            symbol: "skip_previous"
            enabled: Player.canSkipBackward
            tooltip: qsTr("Previous song")
            onClicked: Player.skipBackward()
        }
        PlayButton {
            anchors.verticalCenter: parent.verticalCenter
            width: 48
            height: 48
            color: "white"
            hoverColor: "#ececec"
            iconColor: "black"
            onClicked: Player.togglePlayback()
        }
        Control {
            effect: TransportButton.NudgeRight
            symbol: "skip_next"
            enabled: Player.canSkipForward
            tooltip: qsTr("Next song")
            onClicked: Player.skipForward()
        }
    }
}
