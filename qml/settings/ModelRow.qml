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

// a model to have on this computer: what it is for, how large it is and on
// what terms, and how far it has come while it downloads. where one of
// several is used, a press picks it.
SettingRow {
    id: root

    required property AiModel model
    property string about
    property bool selectable: false
    property bool selected: false
    signal picked()

    readonly property bool here: model.state === AiModel.Ready
    readonly property string problem: {
        switch (model.error) {
        case "": return ""
        case "space": return qsTr("There is not enough space for it.")
        case "damaged": return qsTr("The download was damaged. Try again.")
        default: return qsTr("The download was cut off. Try again to go on from there.")
        }
    }

    text: model.name
    note: (problem.length > 0 ? problem : about) + "\n" + Format.joined([Format.fileSize(model.size), model.license], " · ")
    interactive: selectable && here
    onClicked: picked()

    control: [
        MaterialSymbol {
            anchors.verticalCenter: parent?.verticalCenter
            visible: root.selectable && root.here
            text: root.selected ? "radio_button_checked" : "radio_button_unchecked"
            iconSize: 22
            color: root.selected ? Appearance.colors.primary : Appearance.colors.onSurfaceVariant
        },
        IconButton {
            anchors.verticalCenter: parent?.verticalCenter
            size: 36
            iconSize: 20
            symbol: "info"
            tooltip: qsTr("About %1").arg(root.model.name)
            onClicked: App.openUrl(root.model.page)
        },
        ModelAction {
            anchors.verticalCenter: parent?.verticalCenter
            model: root.model
            removable: true
        }
    ]

    Rectangle {
        visible: root.model.state === AiModel.Downloading || root.model.state === AiModel.Checking
        width: parent.width
        height: visible ? 4 : 0
        radius: 2
        color: Appearance.colors.secondaryContainer

        Rectangle {
            width: parent.width * root.model.progress
            height: parent.height
            radius: 2
            color: Appearance.colors.primary
        }
    }
}
