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
        topMargin: 18
        bottomMargin: 18
        leftMargin: 24
        rightMargin: 24
        cacheBuffer: 2000

        delegate: Item {
            id: line

            required property int index
            required property string words
            required property bool hasWordTimings
            required property string background
            required property bool hasBackgroundTimings
            required property bool alternate
            required property string translation
            required property string romaji
            required property var ruby
            readonly property bool active: !Player.lyricsSynchronized || Player.activeLyricIndex === index

            width: Math.max(0, list.width - list.leftMargin - list.rightMargin)
            height: text.implicitHeight + (backing.visible ? backing.implicitHeight + 2 : 0)
                    + (notes.visible ? notes.implicitHeight + 4 : 0)

            property real lag: 0
            transform: Translate { y: line.lag }

            Connections {
                target: list
                function onStepped(delta: real) {
                    line.lag += delta
                    settle.restart()
                }
            }
            SequentialAnimation {
                id: settle
                // a gentle ripple: a short stagger and a small overshoot
                PauseAnimation { duration: Math.min(Math.abs(line.index - Player.activeLyricIndex), 8) * 16 }
                NumberAnimation { target: line; property: "lag"; to: 0; duration: 560; easing.type: Easing.OutBack; easing.overshoot: 0.6 }
            }


            LyricText {
                id: text
                objectName: "lyricText"
                width: parent.width
                // a duet's other singer answers from the far side
                horizontalAlignment: line.alternate ? Qt.AlignRight : Qt.AlignLeft
                transformOrigin: line.alternate ? Item.TopRight : Item.TopLeft
                text: line.words.length > 0 || !Player.lyricsSynchronized ? line.words : "♪"
                model: wordHighlight ? Player.lyrics : null
                timedRow: Settings.smoothLyrics && Player.lyricsSynchronized && line.active && line.hasWordTimings
                          ? line.index : -1
                inViewport: wordHighlight && !root.suspended && line.y + line.height >= list.contentY
                            && line.y <= list.contentY + list.height
                upcomingColor: Qt.rgba(root.scheme.onSurface.r, root.scheme.onSurface.g, root.scheme.onSurface.b, 0.44)
                font.pixelSize: 22
                ruby: LyricsTools.reading === LyricsTools.Furigana ? line.ruby : []
                color: root.scheme.onSurface
                // the sung line grows on a spring, or with reduced motion on
                // the plain ease out the column scrolls with
                property real springing: line.active ? 1 : 19 / 22
                property real eased: line.active ? 1 : 19 / 22
                scale: Appearance.reduceMotion ? eased : springing
                opacity: line.active ? 1 : 0.34

                Behavior on springing {
                    enabled: !root.suspended && !Appearance.reduceMotion
                    Bounce {}
                }
                Behavior on eased {
                    enabled: !root.suspended && Appearance.reduceMotion && !Appearance.performanceMode
                    NumberAnimation { duration: 420; easing.type: Easing.OutCubic }
                }
                Behavior on opacity {
                    enabled: !root.suspended
                    NumberAnimation { duration: Appearance.duration(280); easing.type: Easing.InOutQuad }
                }
            }

            // the backing vocal, smaller beneath the lead and swept on its own timing
            LyricText {
                id: backing
                objectName: "lyricBackground"
                visible: line.background.length > 0
                width: parent.width
                y: text.implicitHeight + 2
                horizontalAlignment: text.horizontalAlignment
                transformOrigin: text.transformOrigin
                text: line.background
                model: wordHighlight ? Player.lyrics : null
                background: true
                timedRow: Settings.smoothLyrics && Player.lyricsSynchronized && line.active
                          && line.hasBackgroundTimings ? line.index : -1
                inViewport: text.inViewport
                upcomingColor: text.upcomingColor
                font.pixelSize: 16
                font.weight: Font.DemiBold
                color: root.scheme.onSurface
                scale: text.scale
                opacity: line.active ? 0.78 : 0.28

                Behavior on opacity {
                    enabled: !root.suspended
                    NumberAnimation { duration: Appearance.duration(280); easing.type: Easing.InOutQuad }
                }
            }

            LyricNotes {
                id: notes
                width: parent.width
                y: parent.height - height
                romaji: LyricsTools.reading === LyricsTools.Romaji ? line.romaji : ""
                translation: line.translation
                alignment: text.horizontalAlignment
                color: root.scheme.onSurface
                scale: text.scale
                transformOrigin: text.transformOrigin
                opacity: line.active ? 0.74 : 0.3

                Behavior on opacity {
                    enabled: !root.suspended
                    NumberAnimation { duration: Appearance.duration(280); easing.type: Easing.InOutQuad }
                }
            }

            MouseArea {
                anchors.fill: parent
                enabled: Player.lyricsSynchronized
                cursorShape: enabled ? Qt.PointingHandCursor : Qt.ArrowCursor
                acceptedButtons: Qt.LeftButton
                onClicked: {
                    list.seekToLine(line.index)
                }
            }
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

    LyricsDock {
        anchors.left: parent.left
        anchors.right: parent.right
        anchors.bottom: parent.bottom
        scheme: root.scheme
    }
}
