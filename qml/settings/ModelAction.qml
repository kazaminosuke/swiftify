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

// what can be done about a model now: fetch it, stop fetching it, or let it
// go again.
Row {
    id: root

    required property AiModel model
    /// offer to delete one that is here
    property bool removable: false
    /// a press on the bin asks first: these take long to fetch again
    property bool asking: false
    readonly property bool busy: model.state === AiModel.Downloading || model.state === AiModel.Checking

    spacing: 4

    TextButton {
        anchors.verticalCenter: parent.verticalCenter
        visible: root.model.state === AiModel.Absent
        variant: TextButton.Tonal
        symbol: "download"
        text: qsTr("Download")
        Accessible.name: qsTr("Download %1").arg(root.model.name)
        onClicked: root.model.download()
    }
    StyledText {
        anchors.verticalCenter: parent.verticalCenter
        visible: root.busy
        text: root.model.state === AiModel.Checking ? qsTr("Checking…") : Math.floor(root.model.progress * 100) + "%"
        font.features: { "tnum": 1 }
        color: Appearance.colors.onSurfaceVariant
    }
    IconButton {
        anchors.verticalCenter: parent.verticalCenter
        visible: root.busy
        size: 36
        iconSize: 20
        symbol: "close"
        tooltip: qsTr("Stop Download")
        onClicked: root.model.cancel()
    }
    TextButton {
        anchors.verticalCenter: parent.verticalCenter
        visible: root.asking && root.model.state === AiModel.Ready
        variant: TextButton.Tonal
        symbol: "delete"
        text: qsTr("Delete")
        Accessible.name: qsTr("Delete %1").arg(root.model.name)
        onClicked: {
            root.asking = false
            root.model.remove()
        }
    }
    IconButton {
        anchors.verticalCenter: parent.verticalCenter
        visible: root.removable && !root.asking && root.model.state === AiModel.Ready
        size: 36
        iconSize: 20
        symbol: "delete"
        tooltip: qsTr("Delete %1").arg(root.model.name)
        onClicked: root.asking = true
    }

    Timer {
        running: root.asking
        interval: 5000
        onTriggered: root.asking = false
    }
}
