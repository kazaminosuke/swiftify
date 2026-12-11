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

// how one song leads to the next, where the sound goes, and what is said
// when a song starts.
SettingsPage {
    id: root

    ContentSection {
        title: qsTr("Between Songs")
        symbol: "animation"

        ConfigSwitch {
            text: qsTr("Crossfade between songs")
            checked: Settings.crossfadeEnabled
            onToggledTo: (checked) => Settings.crossfadeEnabled = checked
        }
        ConfigSlider {
            text: qsTr("Crossfade duration")
            available: Settings.crossfadeEnabled
            from: 1
            to: 12
            stepSize: 1
            value: Settings.crossfadeDurationSeconds
            valueText: Settings.crossfadeDurationSeconds + qsTr(" s")
            onMoved: (value) => Settings.crossfadeDurationSeconds = Math.round(value)
        }
        ConfigSwitch {
            objectName: "automixSwitch"
            text: qsTr("Automix")
            note: qsTr("When two songs are close in tempo, the next one comes in on the beat, as fast as the one before, and then eases into its own tempo.")
            available: Settings.crossfadeEnabled
            checked: Settings.automix
            onToggledTo: (checked) => Settings.automix = checked
        }
        ConfigSwitch {
            text: qsTr("Crossfade songs of the same album")
            available: Settings.crossfadeEnabled
            checked: Settings.crossfadeWithinAlbums
            onToggledTo: (checked) => Settings.crossfadeWithinAlbums = checked
        }
        ConfigSwitch {
            objectName: "skipSilenceSwitch"
            text: qsTr("Skip silence")
            note: qsTr("Silences over two seconds, before, inside and after a song, are cut to half a second at either side. Albums and playlists can choose otherwise in their playback profile.")
            checked: Settings.skipSilence
            onToggledTo: (checked) => Settings.skipSilence = checked
        }
    }

    ContentSection {
        title: qsTr("Queue")
        symbol: "queue_music"

        ConfigSelection {
            id: shuffleMode
            objectName: "shuffleModeSelection"

            readonly property list<string> modes: ["random", "favourites", "spread"]

            text: qsTr("Shuffle order")
            note: Settings.shuffleMode === "favourites"
                ? qsTr("Songs you have played often, and lately, tend to come sooner. Every song still comes.")
                : Settings.shuffleMode === "spread"
                ? qsTr("Each artist's songs are spread across the queue instead of coming together.")
                : qsTr("Every order is as likely as any other.")
            currentIndex: Math.max(0, modes.indexOf(Settings.shuffleMode))
            segments: [
                Segment { text: qsTr("Random") },
                Segment { text: qsTr("Favourites First") },
                Segment { text: qsTr("Spread Artists") }
            ]
            onActivated: (index) => Settings.shuffleMode = shuffleMode.modes[index]
        }
        ConfigSwitch {
            objectName: "resumeLongSongsSwitch"
            text: qsTr("Continue long songs where you left off")
            note: qsTr("Songs of 15 minutes or more, such as mixes and live sets, start again where they were left. Previous starts one over.")
            checked: Settings.resumeLongSongs
            onToggledTo: (checked) => Settings.resumeLongSongs = checked
        }
    }

    ContentSection {
        available: AudioDevices !== null && AudioDevices.available
        title: qsTr("Output Device")
        symbol: "speaker"

        SettingRow {
            text: qsTr("Play through")
            note: qsTr("Swiftify moves its own playback to the chosen device, and back to it whenever it reconnects. Other apps are not affected.")

            TextButton {
                id: deviceButton
                width: Math.min(implicitWidth, parent.width)
                variant: TextButton.Tonal
                symbol: "speaker_group"
                text: {
                    if (Settings.audioOutputDevice.length === 0)
                        return qsTr("System default")
                    const devices = AudioDevices ? AudioDevices.outputDevices : []
                    for (const device of devices) {
                        if (device.name === Settings.audioOutputDevice)
                            return device.description
                    }
                    return qsTr("%1 (not connected)").arg(Settings.audioOutputDevice)
                }
                onClicked: deviceMenu.popup(deviceButton, 0, deviceButton.height)
            }
            StyledMenu {
                id: deviceMenu
                StyledMenuItem {
                    text: qsTr("System default")
                    symbol: Settings.audioOutputDevice.length === 0 ? "check" : "speaker"
                    onTriggered: Settings.audioOutputDevice = ""
                }
                StyledMenuSeparator {}
                Instantiator {
                    model: AudioDevices ? AudioDevices.outputDevices : []
                    StyledMenuItem {
                        required property var modelData
                        text: modelData.isDefault ? qsTr("%1 (default)").arg(modelData.description) : modelData.description
                        symbol: modelData.name === Settings.audioOutputDevice ? "check" : "speaker"
                        onTriggered: Settings.audioOutputDevice = modelData.name
                    }
                    onObjectAdded: (index, object) => deviceMenu.insertItem(index + 2, object as StyledMenuItem)
                    onObjectRemoved: (index, object) => deviceMenu.removeItem(object as StyledMenuItem)
                }
            }
        }
    }

    ContentSection {
        // freedesktop notifications, on the session bus
        available: !App.macOS && !App.windows
        title: qsTr("Notifications")
        symbol: "notifications"

        ConfigSwitch {
            objectName: "songNotificationsSwitch"
            text: qsTr("Announce each song")
            note: qsTr("A desktop notification with the cover names each song as it starts, while Swiftify is in the background.")
            checked: Settings.songNotifications
            onToggledTo: (checked) => Settings.songNotifications = checked
        }
    }
}
