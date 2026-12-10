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

// a card on one of the panels beside the music: an optional title over its
// contents, faintly lit by whatever the panel is written in.
Rectangle {
    id: root

    property MaterialScheme scheme: Appearance.colors
    property string title
    /// at the right of the title
    property alias trailing: trailingSlot.data
    default property alias content: column.data

    width: parent ? parent.width : 0
    implicitHeight: column.implicitHeight + 30
    radius: 20
    color: Qt.alpha(scheme.onSurface, 0.07)

    Column {
        id: column
        x: 16
        y: 15
        width: parent.width - 32
        spacing: 14

        Item {
            width: parent.width
            height: Math.max(titleText.implicitHeight, trailingSlot.implicitHeight)
            visible: root.title.length > 0

            StyledText {
                id: titleText
                anchors.left: parent.left
                anchors.right: trailingSlot.left
                anchors.rightMargin: 8
                anchors.verticalCenter: parent.verticalCenter
                text: root.title
                elide: Text.ElideRight
                font.pixelSize: Appearance.fontSize.small
                font.weight: Font.DemiBold
                color: root.scheme.onSurface
            }
            Row {
                id: trailingSlot
                anchors.right: parent.right
                anchors.verticalCenter: parent.verticalCenter
                spacing: 8
            }
        }
    }
}
