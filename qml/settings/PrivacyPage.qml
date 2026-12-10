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

// what is remembered about listening and searching, and where.
SettingsPage {
    id: root

    ContentSection {
        title: qsTr("Pause History")
        symbol: "history_toggle_off"

        SettingRow {
            objectName: "historyPauseState"
            readonly property string state: !HistoryPause.paused
                ? qsTr("While history is paused, what you play isn't counted in your stats or added to your YouTube Music history, and searches aren't remembered.")
                : HistoryPause.until.getTime() > 0
                ? qsTr("History is paused until %1.").arg(HistoryPause.until.toLocaleTimeString(Qt.locale(), Locale.ShortFormat))
                : qsTr("History is paused until you resume it.")
            text: HistoryPause.paused ? qsTr("History is paused") : qsTr("History is on")
            note: state

            Flow {
                width: parent.width
                spacing: 8
                topPadding: 4

                TextButton {
                    objectName: "pauseHistoryHourButton"
                    visible: !HistoryPause.paused
                    variant: TextButton.Tonal
                    symbol: "timer"
                    text: qsTr("Pause for an Hour")
                    onClicked: HistoryPause.pauseFor(60)
                }
                TextButton {
                    objectName: "pauseHistoryButton"
                    visible: !HistoryPause.paused
                    variant: TextButton.Tonal
                    symbol: "pause"
                    text: qsTr("Pause Until I Resume")
                    onClicked: HistoryPause.pauseFor(0)
                }
                TextButton {
                    objectName: "resumeHistoryButton"
                    visible: HistoryPause.paused
                    symbol: "play_arrow"
                    text: qsTr("Resume History")
                    onClicked: HistoryPause.resume()
                }
            }
        }
    }

    ContentSection {
        title: qsTr("What Is Remembered")
        symbol: "history"

        ConfigSwitch {
            objectName: "statsTrackingSwitch"
            text: qsTr("Keep track of what I listen to")
            note: qsTr("Songs count after 30 seconds (%1 so far) and stay on this computer.").arg(Stats.historyCount)
            checked: Stats.tracking
            onToggledTo: (checked) => Stats.tracking = checked
        }
        ConfigSwitch {
            objectName: "youtubeHistorySwitch"
            available: Library.youtubeMusic
            text: qsTr("Add songs I play to my YouTube Music history")
            checked: Settings.youtubeHistory
            onToggledTo: (checked) => Settings.youtubeHistory = checked
        }
        ConfigSwitch {
            available: Library.youtubeMusic
            text: qsTr("Remember searches")
            note: qsTr("Searches you confirm with Enter, or play a result from, are kept on this computer only. Turning this off forgets them.")
            checked: Settings.saveSearchHistory
            onToggledTo: (checked) => Settings.saveSearchHistory = checked
        }
        SettingRow {
            text: qsTr("Export History")
            symbol: "download"
            interactive: true
            enabled: Stats.historyCount > 0
            onClicked: {
                const path = Stats.exportHistory()
                UiState.toastRequested(path.length > 0 ? qsTr("Saved to %1").arg(path) : qsTr("Could not export the history"))
            }
        }
    }

    ContentSection {
        // what stats.fm keeps comes from spotify
        available: Session.enabled
        title: qsTr("Listening Stats")
        symbol: "insights"

        ConfigSelection {
            text: qsTr("Stats from")
            currentIndex: Stats.source === "statsfm" ? 0 : 1
            segments: [
                Segment { text: "stats.fm" },
                Segment { text: qsTr("This computer") }
            ]
            onActivated: (index) => Stats.source = index === 0 ? "statsfm" : "local"
        }
        SettingRow {
            available: Stats.source === "statsfm"
            text: qsTr("stats.fm username")

            OutlinedTextField {
                id: statsFmUsername
                width: Math.min(460, parent.width)
                placeholder: qsTr("stats.fm username")
                text: Stats.username
                onAccepted: Stats.username = text

                // kept on leaving the field too, not on every key
                Connections {
                    target: statsFmUsername.inputItem
                    function onActiveFocusChanged() {
                        if (!statsFmUsername.inputItem.activeFocus) {
                            Stats.username = statsFmUsername.text
                        }
                    }
                }
            }
        }
    }
}
