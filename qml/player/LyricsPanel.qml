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
import QtQuick.Dialogs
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

    Flow {
        id: timingControls
        anchors.left: parent.left
        anchors.leftMargin: 24
        anchors.right: parent.right
        anchors.rightMargin: 24
        anchors.top: parent.top
        visible: Player.hasLyrics && Player.lyricsSynchronized && !Player.loadingLyrics
        spacing: 4

        IconButton {
            scheme: root.scheme
            size: 32
            iconSize: 18
            symbol: "remove"
            text: qsTr("Show lyrics earlier")
            Accessible.name: text
            enabled: Player.lyricsDelayMs > -10000
            autoRepeat: true
            onClicked: Player.lyricsDelayMs -= 25
        }
        StyledText {
            height: 32
            text: qsTr("Lyrics delay %1 ms").arg(Player.lyricsDelayMs)
            font.pixelSize: Appearance.fontSize.smaller
            color: root.scheme.onSurfaceVariant
        }
        IconButton {
            scheme: root.scheme
            size: 32
            iconSize: 18
            symbol: "add"
            text: qsTr("Show lyrics later")
            Accessible.name: text
            enabled: Player.lyricsDelayMs < 10000
            autoRepeat: true
            onClicked: Player.lyricsDelayMs += 25
        }
        IconButton {
            scheme: root.scheme
            size: 32
            iconSize: 18
            symbol: "restart_alt"
            text: qsTr("Reset lyrics delay")
            Accessible.name: text
            enabled: Player.lyricsDelayMs !== 0
            onClicked: Player.lyricsDelayMs = 0
        }
        IconButton {
            scheme: root.scheme
            size: 32
            iconSize: 18
            symbol: "edit"
            text: qsTr("Edit current lyric line")
            Accessible.name: text
            visible: Player.canEditLyrics
            onClicked: editLyrics.openFor(Math.max(0, Player.activeLyricIndex))
        }
        IconButton {
            scheme: root.scheme
            size: 32
            iconSize: 18
            symbol: "upload_file"
            text: qsTr("Use a lyrics file for this song…")
            Accessible.name: text
            visible: Player.canAttachLyrics
            onClicked: lyricsFileDialog.open()
        }
        IconButton {
            scheme: root.scheme
            size: 32
            iconSize: 18
            symbol: "link_off"
            text: qsTr("Stop using this song's lyrics file")
            Accessible.name: text
            visible: Player.hasLocalLyrics
            onClicked: Player.detachLocalLyrics()
        }

    }

    // songs without lyrics, or with the wrong ones, can take a file of the person's own
    Row {
        anchors.horizontalCenter: parent.horizontalCenter
        anchors.bottom: parent.bottom
        anchors.bottomMargin: 24
        spacing: 8
        visible: Player.canAttachLyrics && !Player.loadingLyrics && (!Player.hasLyrics || !Player.lyricsSynchronized)
        TextButton {
            variant: TextButton.Tonal
            symbol: "upload_file"
            text: qsTr("Use Lyrics File…")
            onClicked: lyricsFileDialog.open()
        }
        TextButton {
            visible: Player.hasLocalLyrics
            variant: TextButton.Text
            symbol: "link_off"
            text: qsTr("Remove File")
            onClicked: Player.detachLocalLyrics()
        }
    }

    FileDialog {
        id: lyricsFileDialog
        title: qsTr("Choose a Lyrics File")
        fileMode: FileDialog.OpenFile
        nameFilters: [qsTr("Lyrics (%1)").arg("*.lrc *.ttml *.xml"), qsTr("All files (*)")]
        onAccepted: Player.attachLyricsFile(selectedFile)
    }

    Dialog {
        id: editLyrics
        property int row: -1
        property string track: ""
        anchors.centerIn: Overlay.overlay
        width: Math.min(420, Overlay.overlay ? Overlay.overlay.width - 24 : 420)
        title: qsTr("Edit lyric line")
        modal: true
        standardButtons: Dialog.Cancel
        contentItem: Column {
            spacing: 8
            Label { text: qsTr("Start time (ms)") }
            TextField {
                id: editTime
                width: parent.width
                inputMethodHints: Qt.ImhDigitsOnly
                validator: RegularExpressionValidator { regularExpression: /[0-9]{1,10}/ }
            }
            Label { text: qsTr("Lyrics") }
            TextField { id: editText; width: parent.width }
            Label {
                width: parent.width
                text: qsTr("Editing the text clears this line's word timings.")
                wrapMode: Text.Wrap
            }
            Button {
                text: qsTr("Save")
                enabled: editTime.acceptableInput && editText.text.trim().length > 0
                         && Player.canEditLyrics && Player.lyricLineForEditing(editLyrics.row).track === editLyrics.track
                onClicked: {
                    if (Player.saveLyricLine(editLyrics.row, editTime.text, editText.text))
                        editLyrics.close()
                }
            }
        }

        function openFor(row) {
            const cue = Player.lyricLineForEditing(row)
            if (cue.track === undefined)
                return
            editLyrics.row = row
            editLyrics.track = cue.track
            editTime.text = cue.time
            editText.text = cue.text
            editLyrics.open()
        }
    }

    ListView {
        id: list
        anchors.fill: parent
        anchors.topMargin: timingControls.visible ? timingControls.height : 0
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

        ScrollBar.vertical: StyledScrollBar {}

        function follow(animated: bool) {
            const index = Player.activeLyricIndex
            if (index < 0 || root.suspended) {
                return
            }
            const item = list.itemAtIndex(index)
            if (!item) {
                scroll.stop()
                list.positionViewAtIndex(index, ListView.Center)
                return
            }
            const target = Math.max(list.originY - list.topMargin,
                                    Math.min(item.y + item.height / 2 - list.height / 2,
                                             list.contentHeight + list.originY - list.height + list.bottomMargin))
            const delta = target - list.contentY
            scroll.stop()
            // with reduced motion the column scrolls there on a plain ease
            // out, every line together, rather than as a wave
            if (animated && Appearance.reduceMotion && !Appearance.performanceMode) {
                scroll.to = target
                scroll.start()
                return
            }
            list.contentY = target
            if (animated && !Appearance.reduceMotion) {
                list.stepped(delta)
            }
        }

        NumberAnimation {
            id: scroll
            target: list
            property: "contentY"
            duration: 420
            easing.type: Easing.OutCubic
        }

        Connections {
            target: Player
            function onActiveLyricIndexChanged() { list.follow(true) }
        }
        Connections {
            target: root
            function onSuspendedChanged() { if (!root.suspended) list.follow(false) }
        }

        delegate: Item {
            id: line

            required property int index
            required property string words
            required property int startTimeMs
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
                readonly property bool wordHighlight: line.active && Player.activeLyricWord >= 0
                textFormat: wordHighlight ? Text.StyledText : Text.PlainText
                text: wordHighlight ? Player.lyrics.highlightedWords(line.index, Player.activeLyricWord)
                                    : line.words.length > 0 ? line.words : "♪"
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
                acceptedButtons: Qt.LeftButton | Qt.RightButton
                onClicked: mouse => {
                    if (mouse.button === Qt.RightButton && Player.canEditLyrics)
                        editLyrics.openFor(line.index)
                    else if (mouse.button === Qt.LeftButton)
                        Player.seekToLyricLine(line.index)
                }
            }
        }

        footer: StyledText {
            topPadding: 18
            text: qsTr("Lyrics provided by ") + qsTranslate("LyricsProvider", Player.lyricsProvider)
            Accessible.role: Accessible.StaticText
            Accessible.name: text
            font.pixelSize: Appearance.fontSize.smaller
            color: root.scheme.outline
        }
    }
}
