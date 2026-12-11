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

// where nothing is sung, an intro, a break or an outro: three dots that fill
// one after another as it passes, breathing, and draw in as the singing nears.
Item {
    id: root

    property bool active: false
    /// whether it can be seen, and so is worth moving
    property bool watched: true
    property int startMs: 0
    property int endMs: 0
    property real size: 10
    property color color: Appearance.colors.onSurface

    readonly property real heardMs: active ? Player.livePositionMs - Player.lyricsOffsetMs : startMs
    readonly property real progress: endMs > startMs ? Math.max(0, Math.min(1, (heardMs - startMs) / (endMs - startMs))) : 0
    readonly property bool ending: active && endMs - heardMs < 700

    property real breath: 1

    implicitWidth: dots.implicitWidth
    implicitHeight: size * 2
    Accessible.role: Accessible.StaticText
    Accessible.name: qsTr("Instrumental")

    SequentialAnimation {
        running: root.active && root.watched && Player.playing && !root.ending
                 && !Appearance.reduceMotion && !Appearance.performanceMode
        loops: Animation.Infinite
        onRunningChanged: if (!running) root.breath = 1
        NumberAnimation { target: root; property: "breath"; to: 1.14; duration: 1500; easing.type: Easing.InOutSine }
        NumberAnimation { target: root; property: "breath"; to: 1; duration: 1500; easing.type: Easing.InOutSine }
    }

    Row {
        id: dots
        objectName: "lyricRestDots"
        anchors.verticalCenter: parent.verticalCenter
        spacing: root.size * 0.7
        scale: root.ending ? 0.6 : root.breath
        transformOrigin: Item.Left

        Behavior on scale {
            enabled: root.ending && !Appearance.performanceMode
            NumberAnimation { duration: Appearance.duration(420); easing.type: Easing.InOutCubic }
        }

        Repeater {
            model: 3

            Rectangle {
                required property int index
                readonly property real filled: root.active ? Math.max(0, Math.min(1, root.progress * 3 - index)) : 0
                width: root.size
                height: width
                radius: width / 2
                color: root.color
                opacity: root.active ? 0.3 + 0.7 * filled : 1

                Behavior on opacity {
                    enabled: !Appearance.performanceMode
                    NumberAnimation { duration: Appearance.duration(220) }
                }
            }
        }
    }
}
