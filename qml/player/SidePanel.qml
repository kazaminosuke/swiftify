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
import QtQuick.Controls.Basic
import Swiftify

// what stands beside the pages: the lyrics, the queue, the sleep timer or the
// sound (Player.sidePanel), under the same tabs as the immersive player's.
Rectangle {
    id: root

    readonly property list<string> panels: ["lyrics", "queue", "sleep", "sound"]
    /// the panel shown, or the one last shown while the side slides shut
    property string shown: "lyrics"

    function follow() {
        if (Player.sidePanel.length > 0) {
            shown = Player.sidePanel
        }
    }

    radius: Appearance.rounding.large
    color: Appearance.colors.layer1

    Component.onCompleted: follow()
    Connections {
        target: Player
        function onPanelsChanged() { root.follow() }
    }

    SegmentedControl {
        id: tabs
        objectName: "sidePanelTabs"
        x: 12
        y: 10
        segmentHeight: 32
        iconSize: 19
        horizontalPadding: 0
        segmentWidth: Math.min(56, (root.width - 24 - close.width - 8 - 2 * inset) / root.panels.length)
        currentIndex: root.panels.indexOf(root.shown)
        segments: [
            Segment { symbol: "lyrics"; tooltip: qsTr("Lyrics") },
            Segment { symbol: "queue_music"; tooltip: qsTr("Playing Next") },
            Segment { symbol: "bedtime"; tooltip: qsTr("Sleep Timer") },
            Segment { symbol: "tune"; tooltip: qsTr("Sound") }
        ]
        onActivated: (index) => Player.sidePanel = root.panels[index]
    }
    IconButton {
        id: close
        objectName: "sidePanelClose"
        anchors.right: parent.right
        anchors.rightMargin: 8
        anchors.verticalCenter: tabs.verticalCenter
        size: 36
        iconSize: 20
        symbol: "right_panel_close"
        tooltip: qsTr("Close Panel")
        onClicked: Player.sidePanel = ""
    }

    Item {
        id: place
        anchors.fill: parent
        anchors.topMargin: tabs.y + tabs.height + 2

        LyricsPanel {
            objectName: "mainLyricsPanel"
            anchors.fill: parent
            Reveal.shown: root.shown === "lyrics"
            suspended: UiState.immersiveOpen
        }
        QueuePanel {
            anchors.fill: parent
            Reveal.shown: root.shown === "queue"
        }
        // built when first asked for, and let go with the panel
        Loader {
            id: sleepHost
            anchors.fill: parent
            Reveal.shown: root.shown === "sleep"
            active: visible
            sourceComponent: Flickable {
                id: sleepScroll
                contentHeight: sleepPanel.implicitHeight + 24
                boundsBehavior: Flickable.StopAtBounds
                clip: true
                ScrollBar.vertical: StyledScrollBar {}

                SleepTimerPanel {
                    id: sleepPanel
                    x: 12
                    width: sleepScroll.width - 24
                    scheme: Appearance.colors
                }
            }
        }
        Loader {
            id: soundHost
            anchors.fill: parent
            Reveal.shown: root.shown === "sound"
            active: visible
            sourceComponent: Flickable {
                id: soundScroll
                contentHeight: soundPanel.implicitHeight + 24
                boundsBehavior: Flickable.StopAtBounds
                clip: true
                ScrollBar.vertical: StyledScrollBar {}

                SoundPanel {
                    id: soundPanel
                    x: 12
                    y: 8
                    width: soundScroll.width - 24
                    scheme: Appearance.colors
                    immersive: false
                }
            }
        }
    }
}
