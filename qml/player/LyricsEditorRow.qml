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

// a line of lyrics being edited: when it is sung, its words, and, while it
// is the one selected, what can be done to it.
Item {
    id: row

    required property int index
    required property string words
    required property int timeMs
    required property bool early

    property bool narrow: false
    property bool selected: false
    /// being sung now
    property bool sung: false
    property string stampText

    /// it was pressed
    signal chosen()
    /// its words are written
    signal done()

    function editWords() {
        field.forceActiveFocus()
        field.selectAll()
    }

    height: selected && narrow ? 92 : 44

    Rectangle {
        anchors.fill: parent
        anchors.bottomMargin: 2
        radius: Appearance.rounding.small
        color: row.selected ? Appearance.colors.secondaryContainer
             : pointer.containsMouse ? Appearance.colors.layer1Hover : "transparent"
    }

    MouseArea {
        id: pointer
        anchors.fill: parent
        hoverEnabled: true
        onClicked: row.chosen()
        onDoubleClicked: row.editWords()
    }

    Rectangle {
        x: 4
        y: 12
        width: 4
        height: 20
        radius: 2
        visible: row.sung
        color: Appearance.colors.primary
    }

    StyledText {
        id: time
        x: 16
        height: 42
        width: 62
        verticalAlignment: Text.AlignVCenter
        text: row.stampText
        font.pixelSize: Appearance.fontSize.smallie
        font.features: { "tnum": 1 }
        color: row.early ? Appearance.colors.error
             : row.selected ? Appearance.colors.onSecondaryContainer : Appearance.colors.onSurfaceVariant
    }

    TextInput {
        id: field
        anchors.left: time.right
        anchors.leftMargin: 8
        anchors.right: parent.right
        anchors.rightMargin: row.selected && !row.narrow ? tools.width + 8 : 12
        height: 42
        verticalAlignment: TextInput.AlignVCenter
        clip: true
        enabled: row.selected
        selectByMouse: true
        Accessible.name: qsTr("Lyrics")
        font.family: Appearance.fontFamily
        font.pixelSize: Appearance.fontSize.normal
        color: row.selected ? Appearance.colors.onSecondaryContainer : Appearance.colors.onSurface
        selectionColor: Appearance.colors.primary
        selectedTextColor: Appearance.colors.onPrimary
        maximumLength: 500
        text: row.words
        onEditingFinished: {
            if (text !== row.words) {
                LyricsEditor.setWords(row.index, text)
            }
            // typing is what unties it from the line
            text = Qt.binding(() => row.words)
        }
        onAccepted: row.done()
        Keys.onEscapePressed: {
            text = Qt.binding(() => row.words)
            row.done()
        }
    }

    Row {
        id: tools
        anchors.right: parent.right
        anchors.rightMargin: 6
        y: row.narrow ? 46 : 3
        visible: row.selected

        IconButton {
            size: 36
            iconSize: 18
            symbol: "remove"
            tooltip: qsTr("A moment earlier")
            enabled: row.timeMs >= 0
            autoRepeat: true
            onClicked: LyricsEditor.nudge(row.index, -50)
        }
        IconButton {
            size: 36
            iconSize: 18
            symbol: "add"
            tooltip: qsTr("A moment later")
            enabled: row.timeMs >= 0
            autoRepeat: true
            onClicked: LyricsEditor.nudge(row.index, 50)
        }
        IconButton {
            size: 36
            iconSize: 20
            symbol: "play_arrow"
            tooltip: qsTr("Play from this line")
            enabled: row.timeMs >= 0 && LyricsEditor.playing
            onClicked: {
                LyricsEditor.playFrom(row.index)
                row.done()
            }
        }
        IconButton {
            size: 36
            iconSize: 18
            symbol: "add_row_below"
            tooltip: qsTr("Add a line below")
            onClicked: {
                LyricsEditor.insertAfter(row.index)
                const list = row.ListView.view
                list.currentIndex = row.index + 1
                const added = list.currentItem as LyricsEditorRow
                added.editWords()
            }
        }
        IconButton {
            size: 36
            iconSize: 18
            symbol: "delete"
            tooltip: qsTr("Remove this line")
            onClicked: LyricsEditor.remove(row.index)
        }
    }
}
