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
import QtQuick.Effects
import Swiftify

// the immersive lyrics (FullscreenLyrics): large bold lines, the sung one
// bright and glowing in the cover's first colour, kept in the middle, the
// column fading out at its edges. clicking a synchronised line flashes it and
// seeks there.
Item {
    id: root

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
            property bool highlighted: false
            property real glowStrength: active ? 1 : 0

            Behavior on glowStrength {
                NumberAnimation { duration: Appearance.duration(320); easing.type: Easing.InOutQuad }
            }

            width: Math.max(0, list.width - list.leftMargin - list.rightMargin)
            height: label.implicitHeight + 44 + (backing.visible ? backing.implicitHeight + 4 : 0)
                    + (notes.visible ? notes.implicitHeight + 6 : 0)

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

            // the sung line swells a touch, on a spring, or with reduced
            // motion on the plain ease out the column scrolls with
            property real springing: active ? 1 : 0.96
            property real eased: active ? 1 : 0.96
            scale: Appearance.reduceMotion ? eased : springing
            // a duet's other singer answers from the far side
            transformOrigin: alternate ? Item.Right : Item.Left

            Behavior on springing {
                enabled: !Appearance.reduceMotion
                Bounce {}
            }
            Behavior on eased {
                enabled: Appearance.reduceMotion && !Appearance.performanceMode
                NumberAnimation { duration: 420; easing.type: Easing.OutCubic }
            }


            // the sung line sits on a scalloped pill
            WavyPill {
                objectName: "lyricHighlight"
                anchors.fill: parent
                cornerRadius: 32
                color: Qt.rgba(1, 1, 1, line.active && Player.lyricsSynchronized ? 0.07 : 0)

                Behavior on color {
                    ColorAnimation { duration: Appearance.duration(320); easing.type: Easing.InOutQuad }
                }
            }

            Rectangle {
                anchors.fill: parent
                radius: 20
                color: Qt.rgba(1, 1, 1, line.highlighted ? 0.13 : 0)

                Behavior on color {
                    ColorAnimation { duration: Appearance.duration(180); easing.type: Easing.OutQuad }
                }
            }

            LyricText {
                id: label
                objectName: "lyricText"
                width: Math.max(0, parent.width - 48)
                x: 24
                y: 22
                horizontalAlignment: line.alternate ? Qt.AlignRight : Qt.AlignLeft
                text: line.words.length > 0 || !Player.lyricsSynchronized ? line.words : "♪"
                model: wordHighlight ? Player.lyrics : null
                timedRow: Settings.smoothLyrics && Player.lyricsSynchronized && line.active && line.hasWordTimings
                          ? line.index : -1
                inViewport: wordHighlight && line.y + line.height >= list.contentY && line.y <= list.contentY + list.height
                upcomingColor: Qt.rgba(1, 1, 1, 0.45)
                font.pixelSize: 30
                ruby: LyricsTools.reading === LyricsTools.Furigana ? line.ruby : []
                color: "white"
                opacity: line.active ? 1 : 0.28

                Behavior on opacity {
                    NumberAnimation { duration: Appearance.duration(320); easing.type: Easing.InOutQuad }
                }

                layer.enabled: Player.lyricsSynchronized && line.glowStrength > 0.01
                layer.effect: MultiEffect {
                    shadowEnabled: true
                    shadowColor: root.glow
                    shadowOpacity: line.glowStrength
                    shadowBlur: 1
                    blurMax: 24
                    shadowHorizontalOffset: 0
                    shadowVerticalOffset: 0
                }
            }

            // the backing vocal, smaller beneath the lead and swept on its own timing
            LyricText {
                id: backing
                objectName: "lyricBackground"
                visible: line.background.length > 0
                width: label.width
                x: label.x
                y: label.y + label.implicitHeight + 4
                horizontalAlignment: label.horizontalAlignment
                text: line.background
                model: wordHighlight ? Player.lyrics : null
                background: true
                timedRow: Settings.smoothLyrics && Player.lyricsSynchronized && line.active
                          && line.hasBackgroundTimings ? line.index : -1
                inViewport: label.inViewport
                upcomingColor: label.upcomingColor
                font.pixelSize: 21
                font.weight: Font.DemiBold
                color: "white"
                opacity: line.active ? 0.8 : 0.24

                Behavior on opacity {
                    NumberAnimation { duration: Appearance.duration(320); easing.type: Easing.InOutQuad }
                }
            }

            LyricNotes {
                id: notes
                width: label.width
                x: label.x
                y: parent.height - 22 - height
                romaji: LyricsTools.reading === LyricsTools.Romaji ? line.romaji : ""
                translation: line.translation
                alignment: label.horizontalAlignment
                size: 18
                color: "white"
                opacity: line.active ? 0.8 : 0.26

                Behavior on opacity {
                    NumberAnimation { duration: Appearance.duration(320); easing.type: Easing.InOutQuad }
                }
            }

            Timer {
                id: flash
                interval: 80
                onTriggered: line.highlighted = false
            }

            MouseArea {
                anchors.fill: parent
                enabled: Player.lyricsSynchronized
                cursorShape: enabled ? Qt.PointingHandCursor : Qt.ArrowCursor
                onClicked: {
                    line.highlighted = true
                    flash.restart()
                    list.seekToLine(line.index)
                }
            }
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

    LyricsDock {
        anchors.left: parent.left
        anchors.right: parent.right
        anchors.bottom: parent.bottom
        scheme: root.scheme
        glass: true
    }
}
