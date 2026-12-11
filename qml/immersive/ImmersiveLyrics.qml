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

// the immersive lyrics (FullscreenLyrics): large bold lines, the sung one
// bright and glowing in the cover's first colour, kept in the middle, the
// column fading out at its edges. clicking a synchronised line flashes it and
// seeks there.
Item {
    id: root

    /// of the words, beside what the person set
    property real textScale: 1

    property MaterialScheme scheme: PlayerStyle.darkScheme
    readonly property color glow: Qt.rgba(PlayerStyle.primary.r, PlayerStyle.primary.g, PlayerStyle.primary.b, 0.5)

    Column {
        anchors.centerIn: parent
        Reveal.shown: Player.loadingLyrics
        spacing: 14

        LoadingSpinner {
            anchors.horizontalCenter: parent.horizontalCenter
            width: 36
            height: 36
            color: root.scheme.primary
            trackColor: Qt.rgba(1, 1, 1, 0.12)
        }
        StyledText {
            text: qsTr("Loading lyrics…")
            color: Qt.rgba(1, 1, 1, 0.7)
        }
    }

    EmptyState {
        anchors.centerIn: parent
        Reveal.shown: !Player.loadingLyrics && !Player.hasLyrics
        scheme: root.scheme
        symbol: "lyrics"
        actionText: Player.canAttachLyrics && !Player.lyricsAwaitPlay ? qsTr("Look for Lyrics") : ""
        actionSymbol: "manage_search"
        onActionTriggered: UiState.lyricsFinderRequested()
        title: Player.lyricsAwaitPlay || !Player.hasSong ? qsTr("Lyrics") : qsTr("Lyrics Unavailable")
        description: Player.lyricsAwaitPlay ? qsTr("They appear when the song plays.")
            : !Player.hasSong ? qsTr("Play a song to see its lyrics.") : Player.lyricsMessage.length > 0 ? qsTranslate("Errors", Player.lyricsMessage) : UiState.catchphrase
    }

    LyricsList {
        id: list
        objectName: "immersiveLyricsList"
        anchors.fill: parent
        spacing: 26
        topMargin: 30
        bottomMargin: 30
        leftMargin: 8
        rightMargin: 8
        cacheBuffer: 1200
        layer.enabled: true
        layer.textureSize: Qt.size(Math.ceil(width * (Settings.zoom > 0 ? Settings.zoom : 1) * (Screen.devicePixelRatio > 0 ? Screen.devicePixelRatio : 1)),
                                   Math.ceil(height * (Settings.zoom > 0 ? Settings.zoom : 1) * (Screen.devicePixelRatio > 0 ? Screen.devicePixelRatio : 1)))
        layer.smooth: true
        layer.effect: ShaderEffect {
            property variant source
            property point edges: Qt.point(0.08, 0.08)
            fragmentShader: "qrc:/shaders/edge_fade.frag.qsb"
        }


        delegate: LyricLineView {
            grand: true
            textScale: root.textScale
            ink: "white"
            glow: root.glow
        }

        footer: StyledText {
            width: Math.max(0, list.width - list.leftMargin - list.rightMargin)
            wrapMode: Text.Wrap
            leftPadding: 18
            topPadding: 46
            text: list.attribution
            Accessible.role: Accessible.StaticText
            Accessible.name: text
            font.pixelSize: Appearance.fontSize.smaller
            color: Qt.rgba(1, 1, 1, 0.4)
        }
    }

    HoverHandler { id: hover }

    LyricsDock {
        toolsShown: hover.hovered
        anchors.left: parent.left
        anchors.right: parent.right
        anchors.bottom: parent.bottom
        scheme: root.scheme
        glass: true
    }
}
