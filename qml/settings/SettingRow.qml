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

// one row of a group of settings (Material 3's expressive list item): an
// optional symbol, the setting's name with what it does beneath, its control
// at the right, and anything wider under them. a control too wide for the
// row drops below the name. with `interactive` the whole row is a button.
Item {
    id: root

    property string text
    property string note
    property string symbol
    /// other words the settings' search finds it by
    property string keywords
    /// whether the setting is there at all, for this account, system or the
    /// settings around it
    property bool available: true
    property bool interactive: false
    /// at the right of the name, or under it where there is no room
    property alias control: controlSlot.data
    /// under the name, as wide as the row
    default property alias content: below.data
    /// what the control would like to be, however narrow the row makes it
    property real controlWidth: controlSlot.implicitWidth
    property alias button: button
    readonly property bool settingRow: true
    signal clicked()

    readonly property var neighbours: (parent as SettingsGroup)?.shownRows ?? []
    readonly property bool leads: neighbours.length === 0 || neighbours[0] === root
    readonly property bool trails: neighbours.length === 0 || neighbours[neighbours.length - 1] === root
    readonly property real topRadius: leads ? Appearance.rounding.normal + 3 : Appearance.rounding.unsharpenMore
    readonly property real bottomRadius: trails ? Appearance.rounding.normal + 3 : Appearance.rounding.unsharpenMore

    readonly property real inset: 16
    readonly property real labelX: inset + (symbol.length > 0 ? 24 + 16 : 0)
    readonly property real room: Math.max(0, width - labelX - inset)
    readonly property bool stacked: text.length === 0
        || (controlWidth > 0 && Math.min(name.implicitWidth, 240) + 16 + controlWidth > room)
    readonly property real headHeight: {
        const label = text.length > 0 ? labels.implicitHeight : 0
        if (controlSlot.implicitHeight <= 0 || controlWidth <= 0) {
            return label
        }
        return stacked ? label + (label > 0 ? 10 : 0) + controlSlot.implicitHeight : Math.max(label, controlSlot.implicitHeight)
    }
    readonly property real belowHeight: below.implicitHeight > 0 ? below.implicitHeight + (headHeight > 0 ? 8 : 0) : 0

    /// a moment's light on the row, to point it out
    function flash() {
        glow.restart()
    }

    visible: available
    width: parent ? parent.width : 0
    implicitHeight: Math.max(56, Math.ceil(headHeight + belowHeight) + 24)
    opacity: enabled ? 1 : 0.38

    Rectangle {
        anchors.fill: parent
        topLeftRadius: root.topRadius
        topRightRadius: root.topRadius
        bottomLeftRadius: root.bottomRadius
        bottomRightRadius: root.bottomRadius
        color: Appearance.colors.layer1
    }

    RippleButton {
        id: button
        anchors.fill: parent
        visible: root.interactive
        enabled: root.interactive
        // the row fades as one
        opacity: 1
        bounce: false
        buttonRadius: Appearance.rounding.unsharpenMore
        rippleTopRadius: root.topRadius
        rippleBottomRadius: root.bottomRadius
        backgroundItem.topLeftRadius: root.topRadius
        backgroundItem.topRightRadius: root.topRadius
        backgroundItem.bottomLeftRadius: root.bottomRadius
        backgroundItem.bottomRightRadius: root.bottomRadius
        Accessible.name: root.text
        Accessible.description: root.note
        onClicked: root.clicked()
    }

    Rectangle {
        id: light
        anchors.fill: parent
        topLeftRadius: root.topRadius
        topRightRadius: root.topRadius
        bottomLeftRadius: root.bottomRadius
        bottomRightRadius: root.bottomRadius
        color: Appearance.colors.secondaryContainer
        opacity: 0
        visible: opacity > 0

        SequentialAnimation {
            id: glow
            NumberAnimation { target: light; property: "opacity"; to: 1; duration: 160; easing.type: Easing.OutCubic }
            PauseAnimation { duration: 700 }
            NumberAnimation { target: light; property: "opacity"; to: 0; duration: 700; easing.type: Easing.InOutQuad }
        }
    }

    Item {
        id: head
        y: 12 + Math.max(0, (root.height - 24 - root.headHeight - root.belowHeight) / 2)
        width: root.width
        height: root.headHeight

        MaterialSymbol {
            x: root.inset
            y: root.stacked && root.headHeight > labels.height ? Math.max(0, (labels.height - height) / 2) : (head.height - height) / 2
            visible: root.symbol.length > 0
            text: root.symbol
            iconSize: 24
            color: Appearance.colors.onSurfaceVariant
        }

        Column {
            id: labels
            x: root.labelX
            y: root.stacked ? 0 : (head.height - height) / 2
            width: root.stacked || root.controlWidth <= 0 ? root.room : Math.max(0, root.room - controlSlot.width - 16)
            visible: root.text.length > 0
            spacing: 2

            StyledText {
                id: name
                objectName: "settingLabel"
                width: parent.width
                text: root.text
                wrapMode: Text.Wrap
            }
            StyledText {
                width: parent.width
                visible: root.note.length > 0
                text: root.note
                wrapMode: Text.Wrap
                font.pixelSize: Appearance.fontSize.smaller
                lineHeight: 1.15
                color: Appearance.colors.onSurfaceVariant
            }
        }

        Row {
            id: controlSlot
            x: root.stacked ? root.labelX : root.width - root.inset - width
            y: root.stacked ? head.height - height : (head.height - height) / 2
            spacing: 8
        }
    }

    Column {
        id: below
        x: root.labelX
        y: head.y + head.height + (root.headHeight > 0 ? 8 : 0)
        width: root.room
        spacing: 8
    }
}
