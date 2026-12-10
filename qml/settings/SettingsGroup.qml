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

// the rows of one group of settings, drawn as a connected list: a hair of
// space between them, and round only at the group's own ends. a row finds its
// place in the list here (SettingRow).
Column {
    id: root

    /// the rows shown now, in order; notes and the like are not rows. read
    /// once they are in their places: a repeater's are not among the others
    /// where they show
    property var shownRows: []

    spacing: 2

    onPositioningComplete: {
        const shown = []
        for (let index = 0; index < visibleChildren.length; ++index) {
            const child = visibleChildren[index]
            if (child["settingRow"] === true) {
                shown.push(child)
            }
        }
        shown.sort((a, b) => a.y - b.y)
        if (shown.length !== shownRows.length || shown.some((row, index) => row !== shownRows[index])) {
            shownRows = shown
        }
    }
}
