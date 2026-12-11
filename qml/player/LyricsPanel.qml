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

// the lyrics column (LyricsPanel): the current line full size and bright, the
// rest smaller and faded, kept in the middle as the song moves. a line seeks
// when clicked, if the lyrics are synchronised.
Item {
    id: root

    /// under the immersive player: the lines change, nothing scrolls
    property bool suspended: false
    property MaterialScheme scheme: Appearance.colors

    Column {
        anchors.centerIn: parent
        Reveal.shown: Player.loadingLyrics
        spacing: 12
        LoadingSpinner { anchors.horizontalCenter: parent.horizontalCenter }
        StyledText {
            text: qsTr("Loading lyrics…")
            color: root.scheme.onSurfaceVariant
        }
    }

    EmptyState {
        anchors.centerIn: parent
        width: parent.width - 32
        Reveal.shown: !Player.loadingLyrics && !Player.hasLyrics
        symbol: "lyrics"
        actionText: Player.canAttachLyrics && !Player.lyricsAwaitPlay ? qsTr("Look for Lyrics") : ""
        actionSymbol: "manage_search"
        onActionTriggered: UiState.lyricsFinderRequested()
        title: Player.lyricsAwaitPlay || !Player.hasSong ? qsTr("Lyrics") : qsTr("Lyrics Unavailable")
        description: Player.lyricsAwaitPlay ? qsTr("They appear when the song plays.")
            : !Player.hasSong ? qsTr("Play a song to see its lyrics.") : Player.lyricsMessage.length > 0 ? qsTranslate("Errors", Player.lyricsMessage) : qsTr("i guess bro")
    }

    LyricsList {
        id: list
        objectName: "lyricsList"
        anchors.fill: parent
        suspended: root.suspended
        spacing: 22
        topMargin: 30
        bottomMargin: 30
        leftMargin: 24
        rightMargin: 24
        cacheBuffer: 2000

        delegate: LyricLineView {
            suspended: root.suspended
            ink: root.scheme.onSurface
        }

        footer: StyledText {
            width: Math.max(0, list.width - list.leftMargin - list.rightMargin)
            wrapMode: Text.Wrap
            topPadding: 18
            text: list.attribution
            Accessible.role: Accessible.StaticText
            Accessible.name: text
            font.pixelSize: Appearance.fontSize.smaller
            color: root.scheme.outline
        }
    }

    // lines go faint before they meet the edges
    EdgeFade {
        visible: list.visible
        width: parent.width
        height: 26
        topLeftRadius: Appearance.rounding.large
        topRightRadius: Appearance.rounding.large
        ground: root.scheme.layer1
    }
    EdgeFade {
        visible: list.visible
        anchors.bottom: parent.bottom
        width: parent.width
        height: 26
        atBottom: true
        bottomLeftRadius: Appearance.rounding.large
        bottomRightRadius: Appearance.rounding.large
        ground: root.scheme.layer1
    }

    HoverHandler { id: hover }

    LyricsDock {
        toolsShown: hover.hovered
        anchors.left: parent.left
        anchors.right: parent.right
        anchors.bottom: parent.bottom
        scheme: root.scheme
    }
}
