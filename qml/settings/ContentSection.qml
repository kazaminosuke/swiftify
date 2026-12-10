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

// a titled group of settings: its name in the accent colour over its rows.
Column {
    id: root

    property string title
    property string symbol
    property bool available: true
    readonly property bool settingSection: true
    default property alias content: rows.data

    visible: available
    width: parent ? parent.width : 0
    spacing: 10

    Row {
        visible: root.title.length > 0
        leftPadding: 4
        spacing: 8

        MaterialSymbol {
            anchors.verticalCenter: parent.verticalCenter
            visible: root.symbol.length > 0
            text: root.symbol
            iconSize: 18
            fill: 1
            color: Appearance.colors.primary
        }
        StyledText {
            anchors.verticalCenter: parent.verticalCenter
            text: root.title
            font.pixelSize: Appearance.fontSize.smallie
            font.weight: Font.DemiBold
            color: Appearance.colors.primary
        }
    }

    SettingsGroup {
        id: rows
        width: parent.width
    }
}
