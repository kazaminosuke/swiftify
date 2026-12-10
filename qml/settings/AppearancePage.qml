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

// the app's language, colours and window, and how much of it moves.
SettingsPage {
    id: root

    ContentSection {
        title: qsTr("Language")
        symbol: "language"

        ConfigSelection {
            id: languageSelection

            readonly property list<string> languages: ["system", "en", "ru", "de", "ja"]

            text: qsTr("Interface language")
            objectName: "languageSelection"
            currentIndex: languages.indexOf(Settings.language)
            segmentPadding: width < 360 ? 2 : 8
            segments: [
                Segment { text: qsTr("System") },
                Segment { text: "English" },
                Segment {
                    text: "Русский"
                    enabled: Settings.russianEnabled
                    tooltip: Settings.russianEnabled ? "" : qsTranslate("Settings", Settings.disabledLanguageMessage)
                },
                Segment {
                    text: "Deutsch"
                    enabled: Settings.germanEnabled
                    tooltip: Settings.germanEnabled ? "" : qsTranslate("Settings", Settings.disabledLanguageMessage)
                },
                Segment { text: Qt.locale("ja_JP").nativeLanguageName }
            ]
            onActivated: (index) => Settings.language = languageSelection.languages[index]
        }
    }

    ContentSection {
        title: qsTr("Colours")
        symbol: "palette"

        ConfigSelection {
            text: qsTr("Light or dark")
            // Matugen exports can contain both light and dark variants.
            currentIndex: Math.max(0, ["system", "light", "dark"].indexOf(Settings.themeMode))
            segments: [
                Segment { text: qsTr("System"); symbol: "brightness_auto" },
                Segment { text: qsTr("Light"); symbol: "light_mode" },
                Segment { text: qsTr("Dark"); symbol: "dark_mode" }
            ]
            onActivated: (index) => Settings.themeMode = ["system", "light", "dark"][index]
        }

        SettingRow {
            text: qsTr("Colour theme")
            note: Settings.themeSource !== "system"
                ? ""
                : (Theme.usingSystemScheme
                    ? qsTr("following ") + Theme.systemSchemePath + qsTr("; updates when the file changes.")
                    : Settings.matugenColorsPath.length > 0
                      ? qsTr("no valid Matugen scheme found at ") + Theme.systemSchemePath
                      : qsTr("automatically looks for Matugen JSON in common config and cache folders. an optional path overrides discovery."))

            Flow {
                width: parent.width
                spacing: 10
                topPadding: 4

                Repeater {
                    model: Theme.themeOptions(Theme.dark)

                    delegate: ThemeSwatch {
                        required property themeOption modelData
                        option: modelData
                        selected: modelData.id === Settings.themeSource
                        onClicked: Settings.themeSource = modelData.id
                    }
                }
            }

            Row {
                width: parent.width
                visible: Settings.themeSource === "system"
                spacing: 8
                topPadding: 4

                OutlinedTextField {
                    id: path
                    width: Math.max(120, parent.width - automatic.width - 8)
                    placeholder: qsTr("Automatic (optional JSON file path)")
                    text: Settings.matugenColorsPath
                    onAccepted: Settings.matugenColorsPath = text
                }
                TextButton {
                    id: automatic
                    anchors.verticalCenter: path.verticalCenter
                    variant: TextButton.Tonal
                    symbol: "refresh"
                    text: qsTr("Auto-detect")
                    onClicked: {
                        path.text = ""
                        Settings.matugenColorsPath = ""
                        Theme.refreshSystemScheme()
                    }
                }
                Connections {
                    target: path.inputItem
                    function onActiveFocusChanged() {
                        if (!path.inputItem.activeFocus) {
                            Settings.matugenColorsPath = path.text
                        }
                    }
                }
            }
        }
    }

    ContentSection {
        // a mac window keeps its traffic lights, and has no tray
        available: !App.macOS
        title: qsTr("Window")
        symbol: "web_asset"

        ConfigSelection {
            objectName: "windowControlsMode"
            available: App.windows
            text: qsTr("Window controls")
            currentIndex: Settings.nativeTitleBar ? 0 : 1
            segments: [
                Segment { text: qsTr("Native title bar") },
                Segment { text: qsTr("In-app") }
            ]
            onActivated: (index) => Settings.nativeTitleBar = index === 0
        }
        ConfigSwitch {
            text: qsTr("Window buttons")
            note: qsTr("window buttons are for desktops that draw none of their own, Hyprland closes and moves windows itself")
            available: !App.windows
            checked: Settings.showWindowControls
            onToggledTo: (checked) => Settings.showWindowControls = checked
        }
        ConfigSwitch {
            objectName: "windowControlsOnRightSwitch"
            text: App.windows ? qsTr("Window controls on right") : qsTr("Window buttons on right")
            checked: Settings.windowControlsOnRight
            enabled: App.windows ? !Settings.nativeTitleBar : Settings.showWindowControls
            onToggledTo: (checked) => Settings.windowControlsOnRight = checked
        }
        ConfigSwitch {
            text: App.windows ? qsTr("Always show tray icon") : qsTr("Tray icon")
            note: App.windows ? qsTr("closing the window keeps Swiftify running in the tray. choose Quit Swiftify from the tray menu to exit.") : ""
            checked: Settings.trayIcon
            onToggledTo: (checked) => Settings.trayIcon = checked
        }
    }

    ContentSection {
        title: qsTr("Motion")
        symbol: "animation"

        ConfigSwitch {
            text: qsTr("Reduce motion")
            note: qsTr("Nothing moves on its own; what you touch still does.")
            checked: Settings.reduceMotion || Settings.performanceMode
            enabled: !Settings.performanceMode
            onToggledTo: (checked) => Settings.reduceMotion = checked
        }
        ConfigSwitch {
            text: qsTr("Performance mode")
            note: qsTr("Nothing animates at all, for the least work on the graphics.")
            checked: Settings.performanceMode
            onToggledTo: (checked) => Settings.performanceMode = checked
        }
        ConfigSwitch {
            text: qsTr("No shapes")
            note: qsTr("Plain outlines in place of the decorative shapes.")
            checked: Settings.noShapes
            onToggledTo: (checked) => Settings.noShapes = checked
        }
    }
}
