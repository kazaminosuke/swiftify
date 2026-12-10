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

// a setting that is one of a few choices, as segmented buttons. where the
// row is too narrow they go under the name and share its width.
SettingRow {
    id: root

    property alias segments: choices.segments
    property alias currentIndex: choices.currentIndex
    property alias segmentPadding: choices.horizontalPadding
    signal activated(int index)

    controlWidth: choices.naturalWidth

    control: SegmentedControl {
        id: choices
        segmentHeight: 32
        enabled: root.enabled
        // too many to fit: an even share each
        segmentWidth: root.stacked && naturalWidth > root.room && count > 0 ? Math.floor((root.room - 2 * inset) / count) : 0
        onActivated: (index) => root.activated(index)
    }
}
