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
import QtQuick.Templates as T
import Swiftify

// the lyrics of the song playing, to be written, put right and timed: as
// lines, each marked with a key as it is sung, or all together as text.
StyledDialog {
    id: root

    /// the lyrics as text, rather than line by line
    property bool asText: false
    property string problem
    readonly property bool narrow: width < 560
    /// where the song is, on the clock the lyrics are on
    property real playhead: 0
    readonly property int sungRow: LyricsEditor.playing ? LyricsEditor.rowAt(playhead) : -1

    /// starts on the line `line` of the lyrics shown, or the first
    function openAt(line: int) {
        problem = ""
        const row = LyricsEditor.begin(line)
        asText = LyricsEditor.count === 0
        area.text = LyricsEditor.text()
        playhead = Player.lyricPlayheadMs()
        open()
        list.currentIndex = Math.max(0, row)
        list.positionViewAtIndex(list.currentIndex, ListView.Center)
        if (asText) {
            area.forceActiveFocus()
        } else {
            list.forceActiveFocus()
        }
    }

    /// m:ss.t
    function stamp(ms: int): string {
        return ms < 0 ? "–:––" : Format.playbackTime(ms) + "." + Math.floor(ms % 1000 / 100)
    }

    function showText(text: bool) {
        if (asText === text) {
            return
        }
        if (text) {
            area.text = LyricsEditor.text()
        } else {
            LyricsEditor.setText(area.text)
            list.currentIndex = 0
        }
        asText = text
        if (text) {
            area.forceActiveFocus()
        } else {
            list.forceActiveFocus()
        }
    }

    function mark() {
        if (!LyricsEditor.playing || list.currentIndex < 0) {
            return
        }
        LyricsEditor.mark(list.currentIndex)
        list.step(1)
    }

    function save() {
        if (asText) {
            LyricsEditor.setText(area.text)
        }
        if (LyricsEditor.save()) {
            accept()
        } else {
            problem = qsTr("The lyrics could not be saved.")
        }
    }

    headline: qsTr("Edit Lyrics")
    symbol: "lyrics"
    preferredWidth: 760
    padding: 20

    Timer {
        interval: 100
        repeat: true
        running: root.visible && LyricsEditor.playing
        onTriggered: root.playhead = Player.lyricPlayheadMs()
    }

    SegmentedControl {
        objectName: "lyricsEditorMode"
        currentIndex: root.asText ? 1 : 0
        segments: [
            Segment { text: qsTr("Line by Line") },
            Segment { text: qsTr("As Text") }
        ]
        onActivated: (index) => root.showText(index === 1)
    }

    Rectangle {
        width: parent.width
        height: Math.max(160, (root.parent?.height ?? 800) - (root.narrow ? 430 : 370))
        radius: Appearance.rounding.large
        color: Appearance.colors.surfaceContainerLow
        clip: true

        EmptyState {
            anchors.centerIn: parent
            Reveal.shown: !root.asText && LyricsEditor.count === 0
            symbol: "lyrics"
            title: qsTr("No Lyrics Yet")
            description: qsTr("Write or paste them as text first.")
            actionText: qsTr("As Text")
            onActionTriggered: root.showText(true)
        }

        ListView {
            id: list
            objectName: "lyricsEditorList"

            /// selects the next line, or the one before
            function step(by: int) {
                currentIndex = Math.max(0, Math.min(count - 1, currentIndex + by))
                positionViewAtIndex(currentIndex, ListView.Contain)
                // a few lines on are in sight
                positionViewAtIndex(Math.min(count - 1, currentIndex + 3), ListView.Contain)
                positionViewAtIndex(currentIndex, ListView.Contain)
            }

            anchors.fill: parent
            anchors.margins: 6
            visible: !root.asText
            model: LyricsEditor
            clip: true
            boundsBehavior: Flickable.StopAtBounds
            highlightMoveDuration: 0
            activeFocusOnTab: true
            ScrollBar.vertical: StyledScrollBar {}

            // space plays and pauses everywhere else
            Keys.onShortcutOverride: (event) => event.accepted = event.key === Qt.Key_Space
            Keys.onPressed: (event) => {
                event.accepted = true
                switch (event.key) {
                case Qt.Key_Space:
                    if (event.modifiers & Qt.ControlModifier) Player.togglePlayback()
                    else if (!event.isAutoRepeat) root.mark()
                    break
                case Qt.Key_Up: step(-1); break
                case Qt.Key_Down: step(1); break
                case Qt.Key_Left: LyricsEditor.nudge(currentIndex, -50); break
                case Qt.Key_Right: LyricsEditor.nudge(currentIndex, 50); break
                case Qt.Key_Return:
                case Qt.Key_Enter: LyricsEditor.playFrom(currentIndex); break
                case Qt.Key_F2: if (currentItem) (currentItem as LyricsEditorRow).editWords(); break
                default: event.accepted = false
                }
            }

            delegate: LyricsEditorRow {
                width: list.width - 8
                narrow: root.narrow
                selected: ListView.isCurrentItem
                sung: index === root.sungRow
                stampText: root.stamp(timeMs)
                onChosen: {
                    list.currentIndex = index
                    list.forceActiveFocus()
                }
                onDone: list.forceActiveFocus()
            }
        }

        Flickable {
            id: textFlick
            anchors.fill: parent
            visible: root.asText
            clip: true
            boundsBehavior: Flickable.StopAtBounds
            ScrollBar.vertical: StyledScrollBar {}

            TextArea.flickable: TextArea {
                id: area
                objectName: "lyricsEditorText"
                padding: 16
                wrapMode: TextEdit.Wrap
                selectByMouse: true
                placeholderText: qsTr("Write or paste the lyrics here, a line to each line. LRC with times works, too.")
                placeholderTextColor: Appearance.colors.onSurfaceVariant
                color: Appearance.colors.onSurface
                selectionColor: Appearance.colors.primary
                selectedTextColor: Appearance.colors.onPrimary
                font.family: Appearance.fontFamily
                font.pixelSize: Appearance.fontSize.normal
                background: null
            }
        }
    }

    // the song, and the button that marks where its lines are
    Flow {
        width: parent.width
        visible: !root.asText
        spacing: 8

        IconButton {
            size: 40
            symbol: "replay_5"
            tooltip: qsTr("Back 5 seconds")
            enabled: LyricsEditor.playing
            onClicked: Player.seekBy(-5000)
        }
        IconButton {
            size: 40
            symbol: Player.playing ? "pause" : "play_arrow"
            variant: IconButton.Tonal
            alwaysFilled: true
            tooltip: Player.playing ? qsTr("Pause") : qsTr("Play")
            enabled: LyricsEditor.playing
            onClicked: Player.togglePlayback()
        }
        StyledText {
            height: 40
            width: 72
            verticalAlignment: Text.AlignVCenter
            horizontalAlignment: Text.AlignHCenter
            text: LyricsEditor.playing ? root.stamp(Math.max(0, root.playhead)) : root.stamp(-1)
            font.features: { "tnum": 1 }
        }
        TextButton {
            objectName: "lyricsEditorMark"
            symbol: "touch_app"
            text: qsTr("This Line Is Sung Now")
            enabled: LyricsEditor.playing && LyricsEditor.count > 0
            onClicked: root.mark()
        }
    }

    StyledText {
        objectName: "lyricsEditorNote"
        width: parent.width
        wrapMode: Text.Wrap
        text: root.problem.length > 0 ? root.problem
            : root.asText ? qsTr("Lines that stay as they are keep their times.")
            : !LyricsEditor.playing ? qsTr("Another song is playing. Times can be set again when this one does.")
            : LyricsEditor.untimed > 0 && LyricsEditor.untimed < LyricsEditor.count
              ? qsTr("%n lines have no time yet. Saved now, they would be spread between the others.", "", LyricsEditor.untimed)
            : qsTr("Press Space as each line begins. ← → moves its time, Enter plays from it.")
        font.pixelSize: Appearance.fontSize.smaller
        color: root.problem.length > 0 ? Appearance.colors.error : Appearance.colors.onSurfaceVariant
    }

    buttons: [
        TextButton {
            objectName: "lyricsEditorSave"
            text: qsTr("Save")
            enabled: root.asText ? area.text.trim().length > 0 : LyricsEditor.changed && LyricsEditor.count > 0
            onClicked: root.save()
        },
        TextButton {
            variant: TextButton.Text
            text: qsTr("Cancel")
            onClicked: root.close()
        }
    ]
}
