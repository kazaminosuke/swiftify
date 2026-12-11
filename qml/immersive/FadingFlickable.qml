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

// a scrolling panel with nothing behind it to be cut against: what runs past
// the top or the bottom fades out there.
Flickable {
    id: root

    property real fade: 36

    boundsBehavior: Flickable.StopAtBounds
    clip: true

    ScrollBar.vertical: StyledScrollBar {}

    layer.enabled: contentHeight > height && !Appearance.performanceMode
    layer.textureSize: Qt.size(Math.ceil(width * Math.max(Settings.zoom, 0.1) * Math.max(Screen.devicePixelRatio, 1)),
                               Math.ceil(height * Math.max(Settings.zoom, 0.1) * Math.max(Screen.devicePixelRatio, 1)))
    layer.smooth: true
    layer.effect: ShaderEffect {
        property variant source
        property point edges: Qt.point(Math.min(root.fade, Math.max(0, root.contentY)) / Math.max(1, root.height),
                                       Math.min(root.fade, Math.max(0, root.contentHeight - root.height - root.contentY)) / Math.max(1, root.height))
        fragmentShader: "qrc:/shaders/edge_fade.frag.qsb"
    }
}
