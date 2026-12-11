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

import QtQuick
import QtQuick.Layouts
import Swiftify

// at the foot of the lyrics: a button to the Lyrics Tools, and in its place
// while they are at work, how far they are and what came of it.
Item {
    id: root

    property MaterialScheme scheme: Appearance.colors
    /// over the immersive player's picture rather than a panel
    property bool glass: false
    /// the button to the tools, there while the pointer is over the lyrics
    property bool toolsShown: true

    readonly property bool working: LyricsTools.job !== LyricsTools.None
    readonly property string message: {
        if (LyricsTools.error.length > 0) {
            return LyricsTools.error
        }
        switch (LyricsTools.job) {
        case LyricsTools.Timing:
            return LyricsTools.progress < 0.15 ? qsTr("Reading the song…") : qsTr("Timing the lyrics…")
        case LyricsTools.Translating:
            return qsTr("Translating…")
        }
        if (LyricsTools.previewing) {
            return LyricsTools.outcome.length > 0 ? LyricsTools.outcome : qsTr("This is the new timing. Keep it?")
        }
        return LyricsTools.outcome
    }
    readonly property bool open: message.length > 0
    /// whether to keep the timing being tried out
    readonly property bool asking: LyricsTools.previewing && !working && LyricsTools.error.length === 0

    implicitHeight: bar.height + 20

    Timer {
        running: LyricsTools.outcome.length > 0 && !LyricsTools.previewing && !root.working
        interval: 8000
        onTriggered: LyricsTools.dismiss()
    }

    // while it is on it stays, to be found again
    IconButton {
        objectName: "lyricsKaraokeButton"
        anchors.right: tools.left
        anchors.bottom: parent.bottom
        anchors.margins: 10
        anchors.rightMargin: 4
        Reveal.shown: (root.toolsShown || Sound.karaoke) && !root.open && Player.hasSong && Player.hasLyrics
        scheme: root.scheme
        size: 40
        iconSize: 21
        variant: root.glass ? IconButton.Standard : IconButton.Tonal
        symbol: "mic"
        toggled: Sound.karaoke
        tooltip: Sound.karaoke ? qsTr("Turn Off Karaoke") : qsTr("Karaoke")
        onClicked: Sound.karaoke = !Sound.karaoke
    }

    IconButton {
        id: tools
        objectName: "lyricsToolsButton"
        anchors.right: parent.right
        anchors.bottom: parent.bottom
        anchors.margins: 10
        Reveal.shown: root.toolsShown && !root.open && Player.hasSong && !Player.loadingLyrics
        scheme: root.scheme
        size: 40
        iconSize: 21
        variant: root.glass ? IconButton.Standard : IconButton.Tonal
        symbol: "lyrics"
        tooltip: qsTr("Lyrics Tools")
        onClicked: UiState.lyricsToolsRequested()
    }

    Rectangle {
        id: bar
        objectName: "lyricsDock"
        anchors.horizontalCenter: parent.horizontalCenter
        anchors.bottom: parent.bottom
        anchors.bottomMargin: 10
        width: Math.min(parent.width - 20, 520)
        height: row.implicitHeight + 16
        radius: Math.min(28, height / 2)
        Reveal.shown: root.open
        color: root.glass ? Qt.rgba(0.11, 0.11, 0.12, 0.86) : root.scheme.surfaceContainerHighest
        clip: true

        Rectangle {
            visible: root.working
            width: parent.width * LyricsTools.progress
            height: parent.height
            radius: parent.radius
            color: root.scheme.primary
            opacity: 0.18

            Behavior on width {
                NumberAnimation { duration: Appearance.duration(200); easing.type: Easing.OutCubic }
            }
        }

        // what is under it is for the lyrics
        MouseArea {
            anchors.fill: parent
            hoverEnabled: true
        }

        // the buttons go under the words where they would crowd them
        GridLayout {
            id: row
            anchors.left: parent.left
            anchors.right: parent.right
            anchors.leftMargin: 18
            anchors.rightMargin: 8
            anchors.verticalCenter: parent.verticalCenter
            columns: root.asking && bar.width < 440 ? 1 : 2
            columnSpacing: 4
            rowSpacing: 2

            StyledText {
                Layout.fillWidth: true
                Layout.minimumHeight: row.columns === 1 ? 28 : 40
                Layout.topMargin: row.columns === 1 ? 4 : 0
                verticalAlignment: Text.AlignVCenter
                text: root.message
                wrapMode: Text.Wrap
                font.pixelSize: Appearance.fontSize.smallie
                color: LyricsTools.error.length > 0 ? root.scheme.error : root.scheme.onSurface
                Accessible.role: Accessible.AlertMessage
                Accessible.name: text
            }
            Row {
                Layout.alignment: Qt.AlignRight
                spacing: 4

                TextButton {
                    objectName: "lyricsDiscard"
                    visible: root.asking
                    scheme: root.scheme
                    variant: TextButton.Text
                    text: qsTr("Discard")
                    onClicked: LyricsTools.discard()
                }
                TextButton {
                    objectName: "lyricsKeep"
                    visible: root.asking
                    scheme: root.scheme
                    text: qsTr("Keep")
                    onClicked: LyricsTools.keep()
                }
                TextButton {
                    objectName: "lyricsUndo"
                    visible: LyricsTools.canUndo && !root.working && LyricsTools.error.length === 0
                    scheme: root.scheme
                    variant: TextButton.Text
                    text: qsTr("Undo")
                    onClicked: LyricsTools.undo()
                }
                IconButton {
                    anchors.verticalCenter: parent.verticalCenter
                    visible: !root.asking
                    scheme: root.scheme
                    size: 36
                    iconSize: 20
                    symbol: "close"
                    tooltip: root.working ? qsTr("Cancel") : qsTr("Close")
                    onClicked: root.working ? LyricsTools.cancel() : LyricsTools.dismiss()
                }
            }
        }
    }
}
