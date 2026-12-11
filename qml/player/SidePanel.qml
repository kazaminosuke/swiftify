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
// sound (Player.sidePanel). the player bar opens, changes and closes it.
Rectangle {
    id: root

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

    Item {
        id: place
        anchors.fill: parent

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
                    y: 12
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
                    y: 12
                    width: soundScroll.width - 24
                    scheme: Appearance.colors
                    immersive: false
                }
            }
        }
    }
}
