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

// a material 3 suggestion chip: an outline around a symbol and a few words.
RippleButton {
    id: root

    property string symbol
    /// how wide it may grow before its words are cut short
    property real maximumWidth: 320

    implicitWidth: Math.min(maximumWidth, words.implicitWidth + (symbol.length > 0 ? 40 : 16) + 16)
    implicitHeight: 32
    padding: 0
    buttonRadius: Appearance.rounding.full
    colBackground: "transparent"
    colBackgroundHover: scheme.layer1Hover
    backgroundItem.border.width: visualFocus ? 2 : 1
    backgroundItem.border.color: visualFocus ? scheme.secondary : scheme.outlineVariant
    Accessible.name: text

    contentItem: Item {
        MaterialSymbol {
            x: 12
            anchors.verticalCenter: parent.verticalCenter
            visible: root.symbol.length > 0
            text: root.symbol
            iconSize: 18
            color: root.scheme.onSurfaceVariant
        }
        StyledText {
            id: words
            anchors.left: parent.left
            anchors.leftMargin: root.symbol.length > 0 ? 38 : 16
            anchors.right: parent.right
            anchors.rightMargin: 14
            anchors.verticalCenter: parent.verticalCenter
            text: root.text
            elide: Text.ElideRight
            font.pixelSize: Appearance.fontSize.smallie
            font.weight: Font.Medium
            color: root.scheme.onSurface
        }
    }
}
