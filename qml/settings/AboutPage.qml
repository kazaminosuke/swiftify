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

// what this is, and what helps when it misbehaves.
SettingsPage {
    id: root

    ContentSection {
        id: about

        property bool revealed: false

        title: qsTr("About")
        symbol: "info"

        SettingRow {
            Item {
                width: parent.width
                height: 72

                Image {
                    id: icon
                    anchors.verticalCenter: parent.verticalCenter
                    width: 56
                    height: 56
                    source: "qrc:/qt/qml/Swiftify/resources/swiftify-icon.png"
                    sourceSize: Qt.size(112, 112)
                    smooth: true
                    mipmap: true
                }

                Column {
                    anchors.left: icon.right
                    anchors.leftMargin: 16
                    anchors.right: parent.right
                    anchors.verticalCenter: parent.verticalCenter
                    spacing: 2

                    StyledText {
                        text: "Swiftify " + App.version
                        font.pixelSize: Appearance.fontSize.larger
                        font.weight: Font.DemiBold

                        TapHandler {
                            onTapped: about.revealed = true
                        }
                    }
                    StyledText {
                        width: parent.width
                        text: about.revealed ? qsTr("no secret dev options here...")
                                             : qsTr("developed by addenator, the best programmer on earth")
                        wrapMode: Text.Wrap
                        animateChange: true
                        font.pixelSize: Appearance.fontSize.smaller
                        color: about.revealed ? Appearance.colors.primary : Appearance.colors.onSurfaceVariant
                    }
                }
            }
        }
    }

    ContentSection {
        title: qsTr("Debugging")
        symbol: "bug_report"

        ConfigSwitch {
            text: qsTr("Enable logging for next launch")
            note: Settings.loggingActive
                ? qsTr("Logging is active for this session. Logs are saved to %1").arg(Settings.logFilePath)
                : qsTr("Sets the OS logging variables and writes logs to %1 on the next launch").arg(Settings.logFilePath)
            checked: Settings.loggingEnabled
            onToggledTo: (checked) => Settings.loggingEnabled = checked
        }
        SettingRow {
            text: qsTr("Open Logs Folder")
            symbol: "folder_open"
            interactive: true
            onClicked: Settings.openLogsFolder()
        }
        ConfigSwitch {
            text: qsTr("Debugging shortcuts")
            note: qsTr("Adds a seconds dial to the sleep timer, and a song that never finishes loading.")
            checked: Settings.debuggingEnabled
            onToggledTo: (checked) => Settings.debuggingEnabled = checked
        }
        SettingRow {
            available: Settings.debuggingEnabled
            text: qsTr("Play Loading Test")
            note: qsTr("plays a song that never finishes loading, so the visualizers loading animation can be watched")
            symbol: "hourglass_empty"
            interactive: true
            onClicked: Player.playLoadingTest()
        }
    }
}
