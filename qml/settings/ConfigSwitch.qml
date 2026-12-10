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

// a setting that is on or off: the whole row toggles it.
SettingRow {
    id: root

    /// follows its binding: the row never flips it itself
    property bool checked: false
    signal toggledTo(bool checked)

    interactive: true
    button.Accessible.role: Accessible.CheckBox
    button.Accessible.checkable: true
    button.Accessible.checked: checked
    onClicked: toggledTo(!checked)

    control: StyledSwitch {
        id: toggle
        // the row is what the keyboard reaches
        focusPolicy: Qt.NoFocus
        Accessible.ignored: true
        checked: root.checked
        enabled: root.enabled
        opacity: 1
        onToggled: root.toggledTo(checked)
    }
}
