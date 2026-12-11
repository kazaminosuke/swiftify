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

// how lyrics are shown and timed, and where they are looked for.
SettingsPage {
    id: root

    readonly property var providerMeta: ({
        petitlyrics: { label: "PetitLyrics", wordSync: true },
        lyricsplus: { label: "LyricsPlus", wordSync: true },
        lrclib: { label: "LRCLIB", wordSync: false },
        netease: { label: "NetEase", wordSync: true },
        qqmusic: { label: "QQ Music", wordSync: false },
        kugou: { label: "Kugou", wordSync: true },
        paxsenix: { label: "PaxSenix", wordSync: true },
        binilyrics: { label: "BiniLyrics", wordSync: true },
        lrcred: { label: "lrc.red", wordSync: true },
        betterlyrics: { label: "BetterLyrics", wordSync: true },
        unison: { label: "Unison", wordSync: true },
        youtube_captions: { label: "YouTube Captions", wordSync: false },
        followlyrics: { label: "FollowLyrics", wordSync: false },
        amll: { label: "AMLL TTML Database", wordSync: true },
        vocadb: { label: "VocaDB", wordSync: false, plain: true }
    })

    ContentSection {
        title: qsTr("Display")
        symbol: "lyrics"

        ConfigSelection {
            objectName: "lyricsDisplayMode"
            text: qsTr("Highlighting")
            currentIndex: Settings.smoothLyrics ? 0 : 1
            segments: [
                Segment { text: qsTr("Karaoke") },
                Segment { text: qsTr("Whole line") }
            ]
            onActivated: (index) => Settings.smoothLyrics = index === 0
        }
        ConfigSelection {
            objectName: "lyricsTextSize"
            readonly property list<real> sizes: [0.85, 1, 1.2, 1.4]
            text: qsTr("Text size")
            currentIndex: sizes.reduce((best, size, index) => Math.abs(size - Settings.lyricsTextScale)
                < Math.abs(sizes[best] - Settings.lyricsTextScale) ? index : best, 0)
            segments: [
                Segment { text: qsTr("Small") },
                Segment { text: qsTr("Normal") },
                Segment { text: qsTr("Large") },
                Segment { text: qsTr("Larger") }
            ]
            onActivated: (index) => Settings.lyricsTextScale = sizes[index]
        }
        ConfigSelection {
            available: LyricsTools.available
            text: qsTr("Readings of Japanese lyrics")
            currentIndex: LyricsTools.reading
            segments: [
                Segment { text: qsTr("Off") },
                Segment { text: qsTr("Furigana") },
                Segment { text: qsTr("Romaji") }
            ]
            onActivated: (index) => LyricsTools.reading = index
        }
        ConfigSlider {
            objectName: "lyricsGlobalOffset"
            text: qsTr("Timing for every song")
            note: qsTr("Later values make up for audio that reaches you late, such as over Bluetooth. Each song's own timing is under Lyrics Tools, beside its lyrics.")
            from: -2000
            to: 2000
            stepSize: 50
            value: Settings.lyricsGlobalOffsetMs
            valueText: (Settings.lyricsGlobalOffsetMs > 0 ? "+" : "") + (Settings.lyricsGlobalOffsetMs / 1000).toFixed(2) + qsTr(" s")
            onMoved: (value) => Settings.lyricsGlobalOffsetMs = Math.round(value)
        }
    }

    ContentSection {
        available: Library.youtubeMusic
        title: qsTr("Sources")
        symbol: "travel_explore"

        ConfigSwitch {
            objectName: "externalLyricsMasterSwitch"
            text: qsTr("Use external lyrics sources")
            note: qsTr("Sources turned on below can receive the song's title, artist, album, duration and YouTube address when YouTube Music has no lyrics that keep time with it. Swiftify asks several at a time, and checks that what they have is of the same recording.")
            checked: Settings.externalLyricsEnabled
            onToggledTo: (checked) => Settings.externalLyricsEnabled = checked
        }
        ConfigSwitch {
            objectName: "wordLyricsSwitch"
            available: Settings.externalLyricsEnabled
            text: qsTr("Look for lyrics timed word by word")
            note: qsTr("Also asks when YouTube Music's lyrics are timed by the line, and shows those of another source when the words are the same and timed more finely.")
            checked: Settings.wordLyrics
            onToggledTo: (checked) => Settings.wordLyrics = checked
        }
        ConfigSwitch {
            objectName: "externalLyricsForFilesSwitch"
            available: Settings.externalLyricsEnabled
            text: qsTr("For local files too")
            note: qsTr("Asks for lyrics of music files that have none beside them, by the title and artist in their tags.")
            checked: Settings.externalLyricsForFiles
            onToggledTo: (checked) => Settings.externalLyricsForFiles = checked
        }

        Repeater {
            model: Library.youtubeMusic ? Settings.externalLyricsOrder : []

            SettingRow {
                id: providerRow

                required property string modelData
                required property int index
                readonly property var meta: root.providerMeta[modelData] || ({ label: modelData, wordSync: false })

                objectName: "lyricsProviderRow_" + modelData
                available: Settings.externalLyricsEnabled
                text: (index + 1) + ".  " + qsTranslate("LyricsProvider", meta.label)
                note: meta.plain ? qsTr("Words only: vocal synthesizer songs") : meta.wordSync ? qsTr("Word & line sync") : qsTr("Line sync")

                control: [
                    IconButton {
                        objectName: "lyricsProviderUp_" + providerRow.modelData
                        anchors.verticalCenter: parent?.verticalCenter
                        size: 32
                        iconSize: 18
                        symbol: "arrow_upward"
                        enabled: providerRow.index > 0
                        tooltip: qsTr("Move up")
                        onClicked: Settings.moveExternalLyricsProvider(providerRow.modelData, -1)
                    },
                    IconButton {
                        objectName: "lyricsProviderDown_" + providerRow.modelData
                        anchors.verticalCenter: parent?.verticalCenter
                        size: 32
                        iconSize: 18
                        symbol: "arrow_downward"
                        enabled: providerRow.index < Settings.externalLyricsOrder.length - 1
                        tooltip: qsTr("Move down")
                        onClicked: Settings.moveExternalLyricsProvider(providerRow.modelData, 1)
                    },
                    StyledSwitch {
                        objectName: "lyricsProviderSwitch_" + providerRow.modelData
                        Accessible.name: providerRow.meta.label
                        checked: Settings.externalLyricsEnabledProviders.indexOf(providerRow.modelData) >= 0
                        onToggled: Settings.setExternalLyricsProviderEnabled(providerRow.modelData, checked)
                    }
                ]
            }
        }

        SettingRow {
            available: Settings.externalLyricsEnabled
            text: qsTr("Reset provider order")
            symbol: "restart_alt"
            interactive: true
            onClicked: Settings.resetExternalLyricsProviders()
        }
    }
}
