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
import QtQuick.Templates as T
import Swiftify

// the line of a song's lyrics that a search found, under the song's row:
// pressed, the song plays from there
T.AbstractButton {
    id: root

    required property int row
    /// {before, hit, after, timed}, escaped for styled text
    required property var line

    implicitWidth: implicitContentWidth + leftPadding + rightPadding
    implicitHeight: 32
    leftPadding: 10
    rightPadding: 14
    hoverEnabled: true
    focusPolicy: Qt.TabFocus
    Accessible.name: qsTr("Play from this line")
    onClicked: LyricsSearch.playLine(row)

    background: Rectangle {
        radius: height / 2
        color: root.down ? Appearance.colors.surfaceContainerHighest
             : root.hovered || root.visualFocus ? Appearance.colors.surfaceContainerHigh
             : Appearance.colors.surfaceContainer

        Behavior on color {
            ColorAnimation { duration: Appearance.duration(120) }
        }
    }

    contentItem: Item {
        implicitWidth: symbol.width + 8 + words.implicitWidth

        MaterialSymbol {
            id: symbol
            anchors.verticalCenter: parent.verticalCenter
            text: root.hovered && root.line.timed ? "play_arrow" : "lyrics"
            iconSize: 16
            fill: 1
            color: Appearance.colors.primary
        }
        StyledText {
            id: words
            anchors.left: symbol.right
            anchors.leftMargin: 8
            anchors.right: parent.right
            anchors.verticalCenter: parent.verticalCenter
            textFormat: Text.StyledText
            text: root.line.before + "<b><font color=\"" + Appearance.colors.primary + "\">"
                + root.line.hit + "</font></b>" + root.line.after
            elide: Text.ElideRight
            font.pixelSize: Appearance.fontSize.smaller
            color: Appearance.colors.onSurfaceVariant
        }
    }

    StyledToolTip {
        text: root.Accessible.name
        visible: root.hovered && root.line.timed
    }
}
