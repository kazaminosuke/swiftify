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
import Swiftify

// the language lyrics are translated into.
SettingRow {
    id: root

    text: qsTr("Translate into")

    control: TextButton {
        id: button
        variant: TextButton.Tonal
        text: LyricsTools.languages.find((language) => language.code === LyricsTools.translationLanguage)?.name ?? ""
        Accessible.name: root.text + ", " + text
        onClicked: menu.popup(button, 0, button.height + 4)

        StyledMenu {
            id: menu
            Instantiator {
                model: LyricsTools.languages
                delegate: StyledMenuItem {
                    required property var modelData
                    text: modelData.name
                    checkmark: true
                    checked: modelData.code === LyricsTools.translationLanguage
                    onTriggered: LyricsTools.translationLanguage = modelData.code
                }
                onObjectAdded: (index, object) => menu.insertItem(index, object as StyledMenuItem)
                onObjectRemoved: (index, object) => menu.removeItem(object as StyledMenuItem)
            }
        }
    }
}
