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

// a material outlined text field, with its label as the placeholder, or, for
// one of several in a form, rising to the top of the field to make room.
Rectangle {
    id: root

    property alias text: input.text
    property string placeholder
    property bool labelRises: false
    property int maximumLines: 1
    /// a description field starts this tall, and grows to maximumLines
    property int minimumLines: 1
    property alias inputItem: input
    property bool tabChangesFocus: true
    readonly property bool labelRisen: labelRises && (input.activeFocus || input.text.length > 0 || input.preeditText.length > 0)
    signal accepted()
    signal textEdited()

    implicitWidth: 280
    implicitHeight: (labelRises ? 8 : 0) + Math.max(48, Math.min(Math.max(input.lineCount, minimumLines), maximumLines) * metrics.lineSpacing + 26)
    radius: Appearance.rounding.verySmall
    color: "transparent"
    border.width: input.activeFocus ? 2 : 1
    border.color: input.activeFocus ? Appearance.colors.primary : Appearance.colors.outline

    FontMetrics {
        id: metrics
        font: input.font
    }

    TextEdit {
        id: input
        Accessible.name: root.placeholder
        anchors.fill: parent
        anchors.leftMargin: 16
        anchors.rightMargin: 16
        anchors.topMargin: root.labelRises ? 25 : 13
        anchors.bottomMargin: root.labelRises ? 9 : 13
        wrapMode: root.maximumLines > 1 ? TextEdit.Wrap : TextEdit.NoWrap
        clip: true
        selectByMouse: true
        activeFocusOnTab: true
        Keys.onTabPressed: (event) => {
            if (!root.tabChangesFocus) {
                event.accepted = false
                return
            }
            if (event.modifiers & Qt.ShiftModifier) {
                let prev = root.KeyNavigation.backtab ? root.KeyNavigation.backtab : input.nextItemInFocusChain(false)
                if (prev) {
                    if (prev.inputItem) {
                        prev = prev.inputItem
                    }
                    prev.forceActiveFocus(Qt.BacktabFocusReason)
                    event.accepted = true
                }
                return
            }
            let next = root.KeyNavigation.tab ? root.KeyNavigation.tab : input.nextItemInFocusChain(true)
            if (next) {
                if (next.inputItem) {
                    next = next.inputItem
                }
                next.forceActiveFocus(Qt.TabFocusReason)
                event.accepted = true
            }
        }
        Keys.onBacktabPressed: (event) => {
            if (!root.tabChangesFocus) {
                event.accepted = false
                return
            }
            let prev = root.KeyNavigation.backtab ? root.KeyNavigation.backtab : input.nextItemInFocusChain(false)
            if (prev) {
                if (prev.inputItem) {
                    prev = prev.inputItem
                }
                prev.forceActiveFocus(Qt.BacktabFocusReason)
                event.accepted = true
            }
        }
        color: Appearance.colors.onSurface
        selectionColor: Appearance.colors.primary
        selectedTextColor: Appearance.colors.onPrimary
        font.family: Appearance.fontFamily
        font.pixelSize: Appearance.fontSize.small
        onTextChanged: if (activeFocus) root.textEdited()
        Keys.onReturnPressed: (event) => {
            if (root.maximumLines > 1 && (event.modifiers & Qt.ShiftModifier)) {
                event.accepted = false
            } else {
                root.accepted()
            }
        }
        Keys.onEnterPressed: root.accepted()

    }

    StyledText {
        objectName: "fieldPlaceholder"
        x: input.x
        y: root.labelRisen ? 7 : root.labelRises ? input.y - 8 : input.y
        width: input.width
        Reveal.shown: root.labelRises || (input.text.length === 0 && input.preeditText.length === 0)
        text: root.placeholder
        elide: Text.ElideRight
        color: root.labelRisen && input.activeFocus ? Appearance.colors.primary : Appearance.colors.onSurfaceVariant
        font.pixelSize: root.labelRisen ? Appearance.fontSize.smallest : Appearance.fontSize.small

        Behavior on y {
            NumberAnimation { duration: Appearance.duration(120); easing.type: Easing.OutCubic }
        }
    }

    HoverHandler {
        cursorShape: Qt.IBeamCursor
    }
}
