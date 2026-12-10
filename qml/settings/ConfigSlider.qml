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
import QtQuick.Templates as T
import Swiftify

// a setting with a range: its name and value, and the slider under them.
SettingRow {
    id: root

    property real value
    property real from: 0
    property real to: 1
    property real stepSize: 0
    property string valueText: String(Math.round(value))
    signal moved(real value)

    control: StyledText {
        text: root.valueText
        tabularNumbers: true
        font.pixelSize: Appearance.fontSize.smallie
        font.weight: Font.Medium
        color: Appearance.colors.primary
    }

    StyledSlider {
        width: parent.width
        from: root.from
        to: root.to
        stepSize: root.stepSize
        snapMode: T.Slider.SnapAlways
        value: root.value
        trackThickness: 12
        Accessible.name: root.text
        onMoved: root.moved(value)
    }
}
