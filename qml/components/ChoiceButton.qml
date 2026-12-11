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

// one choice of a few, as a button that says which it is and opens a menu
// of the others.
RippleButton {
    id: root

    /// {value, text} each
    property var options: []
    property string value

    signal chosen(string value)

    function textOf(value: string): string {
        const option = options.find(option => option.value === value)
        return option !== undefined ? option.text : ""
    }

    implicitWidth: words.implicitWidth + 16 + 36
    implicitHeight: 40
    padding: 0
    buttonRadius: Appearance.rounding.verySmall
    colBackground: scheme.surfaceContainerHighest
    colBackgroundHover: scheme.layer1Hover
    backgroundItem.border.width: visualFocus ? 2 : 0
    backgroundItem.border.color: scheme.secondary
    Accessible.name: words.text
    onClicked: menu.popupAt(root, 0, height + 4)

    contentItem: Item {
        StyledText {
            id: words
            anchors.left: parent.left
            anchors.leftMargin: 14
            anchors.right: arrow.left
            anchors.verticalCenter: parent.verticalCenter
            text: root.textOf(root.value)
            elide: Text.ElideRight
            font.pixelSize: Appearance.fontSize.smallie
        }
        MaterialSymbol {
            id: arrow
            anchors.right: parent.right
            anchors.rightMargin: 8
            anchors.verticalCenter: parent.verticalCenter
            text: "expand_more"
            iconSize: 18
            color: root.scheme.onSurfaceVariant
        }
    }

    MenuLoader {
        id: menu
        sourceComponent: StyledMenu {
            Repeater {
                model: root.options

                StyledMenuItem {
                    required property var modelData
                    text: modelData.text
                    checkmark: true
                    checked: modelData.value === root.value
                    onTriggered: root.chosen(modelData.value)
                }
            }
        }
    }
}
