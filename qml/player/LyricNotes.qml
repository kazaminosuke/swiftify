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
import Swiftify

// what goes under a line of lyrics: how it is read, in romaji, and what it
// means in another language (LyricsTools).
Column {
    id: root

    property string romaji
    property string translation
    property real size: 14
    property color color: Appearance.colors.onSurface
    property int alignment: Qt.AlignLeft
    readonly property bool any: romaji.length > 0 || translation.length > 0

    visible: any
    spacing: 2

    StyledText {
        width: root.width
        visible: root.romaji.length > 0
        text: root.romaji
        wrapMode: Text.Wrap
        horizontalAlignment: root.alignment
        font.pixelSize: root.size
        font.weight: Font.Medium
        color: root.color
        opacity: 0.8
    }
    StyledText {
        objectName: "lyricTranslation"
        width: root.width
        visible: root.translation.length > 0
        text: root.translation
        wrapMode: Text.Wrap
        horizontalAlignment: root.alignment
        font.pixelSize: root.size
        font.weight: Font.Medium
        color: root.color
    }
}
