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

// the music on this computer, and what is looked up about artists.
SettingsPage {
    id: root

    ContentSection {
        title: qsTr("Local Files")
        symbol: "folder_open"

        MusicPicker {
            id: musicPicker
        }

        Repeater {
            model: LocalFiles.sources

            SettingRow {
                id: source

                required property string modelData

                text: modelData
                symbol: modelData.match(/\.[A-Za-z0-9]{2,4}$/) ? "audio_file" : "folder"

                control: IconButton {
                    symbol: "close"
                    size: 32
                    iconSize: 18
                    tooltip: qsTr("Remove")
                    onClicked: LocalFiles.removeSource(source.modelData)
                }
            }
        }

        SettingRow {
            text: qsTr("Add your music")
            note: qsTr("each songs title, artists, album and cover come from its own tags, and a .lrc file ")
                  + qsTr("beside a song gives its lyrics. you can also drop files or folders onto the window")

            Flow {
                width: parent.width
                spacing: 8
                topPadding: 4

                TextButton {
                    variant: TextButton.Tonal
                    symbol: "create_new_folder"
                    text: qsTr("Add Folder")
                    onClicked: musicPicker.pickFolder()
                }
                TextButton {
                    variant: TextButton.Tonal
                    symbol: "audio_file"
                    text: qsTr("Add Files")
                    onClicked: musicPicker.pickFiles()
                }
                TextButton {
                    variant: TextButton.Text
                    symbol: "refresh"
                    text: LocalFiles.scanning ? qsTr("Looking…") : qsTr("Look Again")
                    enabled: LocalFiles.sources.length > 0 && !LocalFiles.scanning
                    onClicked: LocalFiles.rescan()
                }
            }
        }
    }

    ContentSection {
        title: qsTr("Artist Information")
        symbol: "person_book"

        ConfigSwitch {
            objectName: "artistInfoSwitch"
            text: qsTr("Biography, logo and signature from Wikipedia")
            note: qsTr("The artist's name and YouTube channel are sent to Wikidata, Wikipedia and Wikimedia Commons. What they return is kept on this computer for up to 30 days.")
            checked: Settings.artistInfo
            onToggledTo: (checked) => {
                Settings.artistInfoAsked = true
                Settings.artistInfo = checked
            }
        }
        SettingRow {
            text: qsTr("Forget artist information")
            symbol: "delete_sweep"
            interactive: true
            onClicked: {
                ArtistInfo.clearCache()
                UiState.toastRequested(qsTr("Artist information forgotten"))
            }
        }
    }
}
