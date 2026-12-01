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
        title: qsTr("Lyrics Unavailable")
        description: Player.lyricsMessage.length > 0 ? qsTranslate("Errors", Player.lyricsMessage) : qsTr("i guess bro")
    }

    ListView {
        id: list
        objectName: "lyricsList"
        anchors.fill: parent
        Reveal.shown: !Player.loadingLyrics && Player.hasLyrics
        model: Player.lyrics
        spacing: 22
        topMargin: 18
        bottomMargin: 18
        leftMargin: 24
        rightMargin: 24
        clip: true
        // dragged past either end, it stretches and springs back
        boundsBehavior: Flickable.DragAndOvershootBounds
        cacheBuffer: 2000
        // a step moves every line at once; each then springs from where it
        // was to its new place, the ones nearest the sung line first, so the
        // column arrives as a wave rather than a block
        signal stepped(real delta)
        property bool manualBrowsing: false

        Timer {
            id: resumeFollowTimer
            interval: 4500
            onTriggered: {
                list.manualBrowsing = false
                list.follow(true)
            }
        }

        onDragStarted: {
            manualBrowsing = true
            resumeFollowTimer.restart()
        }
        onFlickStarted: {
            manualBrowsing = true
            resumeFollowTimer.restart()
        }

        WheelHandler {
            acceptedDevices: PointerDevice.Mouse | PointerDevice.TouchPad
            onWheel: (event) => {
                list.manualBrowsing = true
                resumeFollowTimer.restart()
                event.accepted = false
            }
        }

        ScrollBar.vertical: StyledScrollBar {}

        function alignToActive(animated: bool) {
            const index = Player.activeLyricIndex
            if (root.suspended || list.manualBrowsing || list.height <= 0 || list.count <= 0) {
                return
            }
            if (index < 0) {
                if (Player.lyricsSynchronized) {
                    scroll.stop()
                    list.contentY = list.originY - list.topMargin
                }
                return
            }
            const item = list.itemAtIndex(index)
            if (!item) {
                scroll.stop()
                list.positionViewAtIndex(index, ListView.Center)
                Qt.callLater(() => list.alignToActive(false))
                return
            }
            const maxY = Math.max(list.originY - list.topMargin,
                                  list.contentHeight + list.originY - list.height + list.bottomMargin)
            const target = Math.max(list.originY - list.topMargin,
                                    Math.min(item.y + item.height / 2 - list.height * 0.34, maxY))
            const delta = target - list.contentY
            if (Math.abs(delta) < 0.5) {
                return
            }
            scroll.stop()
            const farJump = Math.abs(delta) > list.height * 1.2
            // with reduced motion or far jumps (seek / late load), scroll smoothly without wave overshoot
            if (animated && (Appearance.reduceMotion || farJump) && !Appearance.performanceMode) {
                scroll.to = target
                scroll.start()
                return
            }
            list.contentY = target
            if (animated && !Appearance.reduceMotion && !farJump) {
                list.stepped(delta)
            }
        }

        function follow(animated: bool) {
            alignToActive(animated)
        }

        NumberAnimation {
            id: scroll
            target: list
            property: "contentY"
            duration: 420
            easing.type: Easing.OutCubic
        }

        onCountChanged: {
            if (visible && count > 0 && !manualBrowsing) {
                Qt.callLater(() => list.follow(false))
            }
        }
        onVisibleChanged: {
            if (visible && count > 0 && !manualBrowsing) {
                Qt.callLater(() => list.follow(false))
            }
        }
        onHeightChanged: {
            if (visible && count > 0 && !manualBrowsing) {
                Qt.callLater(() => list.follow(false))
            }
        }
        Component.onCompleted: Qt.callLater(() => list.follow(false))

        Connections {
            target: Player
            function onCurrentSongChanged() {
                list.manualBrowsing = false
                resumeFollowTimer.stop()
                scroll.stop()
                list.positionViewAtBeginning()
            }
            function onLyricsChanged() {
                list.manualBrowsing = false
                resumeFollowTimer.stop()
                if (!Player.loadingLyrics && Player.hasLyrics) {
                    Qt.callLater(() => list.follow(false))
                }
            }
            function onActiveLyricIndexChanged() { list.follow(true) }
            function onSeeked() {
                list.manualBrowsing = false
                resumeFollowTimer.stop()
                list.follow(true)
            }
        }
        Connections {
            target: root
            function onSuspendedChanged() { if (!root.suspended) Qt.callLater(() => list.follow(false)) }
        }

        delegate: Item {
            id: line

            required property int index
            required property string words
            required property int startTimeMs
            required property bool hasWordTimings
            readonly property bool active: !Player.lyricsSynchronized || Player.activeLyricIndex === index

            width: list.width - list.leftMargin - list.rightMargin
            height: text.implicitHeight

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


            StyledText {
                id: text
                width: parent.width
                transformOrigin: Item.TopLeft
                readonly property bool wordHighlight: Player.lyricsSynchronized && line.active && line.hasWordTimings
                textFormat: wordHighlight ? Text.StyledText : Text.PlainText
                text: wordHighlight
                    ? Player.lyrics.styledWords(line.index,
                                                Math.max(0, Player.livePositionMs - Player.lyricsDelayMs),
                                                root.scheme.onSurface,
                                                Qt.rgba(root.scheme.onSurface.r, root.scheme.onSurface.g,
                                                        root.scheme.onSurface.b, 0.44))
                    : (line.words.length > 0 ? line.words : "♪")
                wrapMode: Text.Wrap
                font.pixelSize: 22
                font.weight: Font.Bold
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

            MouseArea {
                anchors.fill: parent
                enabled: Player.lyricsSynchronized
                cursorShape: enabled ? Qt.PointingHandCursor : Qt.ArrowCursor
                acceptedButtons: Qt.LeftButton
                onClicked: {
                    list.manualBrowsing = false
                    resumeFollowTimer.stop()
                    Player.seekToLyricLine(line.index)
                }
            }
        }

        footer: StyledText {
            topPadding: 18
            text: qsTr("Lyrics provided by ") + qsTranslate("LyricsProvider", Player.lyricsProvider)
                  + (Player.lyricsSynchronized ? "" : " · " + qsTr("Unsynced"))
            Accessible.role: Accessible.StaticText
            Accessible.name: text
            font.pixelSize: Appearance.fontSize.smaller
            color: root.scheme.outline
        }
    }
}
