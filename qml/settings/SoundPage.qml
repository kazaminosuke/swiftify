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

// how good the sound is asked for, and how loud it comes out. what shapes it
// (the equalizer, tempo and pitch) is in the sound panel, beside the music.
SettingsPage {
    id: root

    readonly property list<string> replayGainModes: ["auto", "album", "track"]
    readonly property list<int> qualities: [96, 160, 320]
    readonly property list<int> cacheSizes: [500, 1000, 2000]
    readonly property list<string> youtubeQualities: ["auto", "aac", "low"]

    ContentSection {
        title: qsTr("Audio Quality")
        symbol: "high_quality"

        ConfigSelection {
            available: Library.youtubeMusic
            text: qsTr("YouTube Music")
            note: qsTr("Highest prefers Opus 774 (Premium) when offered, AAC prefers AAC 256/128 kbps, and Data Saver picks the smallest stream. The choice applies from the next song; the format actually streamed shows in the sound panel.")
            currentIndex: Math.max(0, root.youtubeQualities.indexOf(Settings.youtubeAudioQuality))
            segments: [
                Segment { text: qsTr("Highest") },
                Segment { text: qsTr("AAC") },
                Segment { text: qsTr("Data Saver") }
            ]
            onActivated: (index) => Settings.youtubeAudioQuality = root.youtubeQualities[index]
        }
        StatusRow {
            available: Library.youtubeMusic && Player.hasSong
            text: qsTr("Now streaming")
            value: Player.streamFormat.length > 0 ? Player.streamFormat : qsTr("Not a YouTube Music stream")
            good: Player.streamFormat.length > 0
        }
        ConfigSelection {
            available: Session.enabled
            text: qsTr("Streaming")
            note: qsTr("both cache and quality apply the next time playback connects")
            currentIndex: Math.max(0, root.qualities.indexOf(Settings.streamingQuality))
            segments: [
                Segment { text: qsTr("96 kbps") },
                Segment { text: qsTr("160 kbps") },
                Segment { text: qsTr("320 kbps") }
            ]
            onActivated: (index) => Settings.streamingQuality = root.qualities[index]
        }
        ConfigSelection {
            available: Session.enabled
            text: qsTr("Song cache")
            currentIndex: Math.max(0, root.cacheSizes.indexOf(Settings.songCacheMegabytes))
            segments: [
                Segment { text: qsTr("500 MB") },
                Segment { text: qsTr("1 GB") },
                Segment { text: qsTr("2 GB") }
            ]
            onActivated: (index) => Settings.songCacheMegabytes = root.cacheSizes[index]
        }
    }

    ContentSection {
        title: qsTr("Loudness")
        symbol: "volume_up"

        ConfigSwitch {
            text: qsTr("Normalize volume")
            note: qsTr("Plays every song about as loud as the others.")
            checked: Settings.normalizeVolume
            onToggledTo: (checked) => Settings.normalizeVolume = checked
        }
        ConfigSelection {
            objectName: "replayGainMode"
            text: qsTr("ReplayGain for music files")
            note: qsTr("Auto uses the album's gain while a whole album plays in order, and each track's otherwise. A pre-amp never raises a file past its peak. Changes apply from the next song.")
            available: Settings.normalizeVolume
            currentIndex: Math.max(0, root.replayGainModes.indexOf(Settings.replayGainMode))
            segments: [
                Segment { text: qsTr("Auto") },
                Segment { text: qsTr("Album") },
                Segment { text: qsTr("Track") }
            ]
            onActivated: (index) => Settings.replayGainMode = root.replayGainModes[index]
        }
        ConfigSlider {
            objectName: "replayGainPreamp"
            text: qsTr("Pre-amp for tagged files")
            available: Settings.normalizeVolume
            from: -15
            to: 15
            stepSize: 0.5
            value: Settings.replayGainPreampDb
            valueText: (Settings.replayGainPreampDb > 0 ? "+" : "") + Settings.replayGainPreampDb.toFixed(1) + qsTr(" dB")
            onMoved: (value) => Settings.replayGainPreampDb = value
        }
        ConfigSlider {
            objectName: "replayGainUntagged"
            text: qsTr("Files without tags")
            available: Settings.normalizeVolume
            from: -15
            to: 15
            stepSize: 0.5
            value: Settings.replayGainUntaggedDb
            valueText: (Settings.replayGainUntaggedDb > 0 ? "+" : "") + Settings.replayGainUntaggedDb.toFixed(1) + qsTr(" dB")
            onMoved: (value) => Settings.replayGainUntaggedDb = value
        }
    }

    ContentSection {
        title: qsTr("Equalizer and Effects")
        symbol: "equalizer"

        SettingRow {
            text: qsTr("Open the sound panel")
            note: qsTr("The equalizer, tempo and pitch, balance and AutoEq profiles, beside the music as it plays.")
            keywords: qsTr("equalizer tempo pitch balance mono crossfeed AutoEq parametric")
            interactive: true
            control: MaterialSymbol {
                text: "chevron_right"
                iconSize: 24
                color: Appearance.colors.onSurfaceVariant
            }
            onClicked: UiState.openPanel("sound")
        }
    }
}
