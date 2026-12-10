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

// the settings themselves (SwiftifySettingsView), one page per rail
// destination: what the visualizers and the backdrop cost, the sleep fade and
// audio quality, the folders of music of the person's own, how the app fits
// the desktop, how much it moves and draws, the
// spotify logins, and about. every change applies at once.
Item {
    id: root

    property int page: 0
    readonly property list<string> fades: ["none", "finalSeconds", "entire"]
    readonly property list<string> replayGainModes: ["auto", "album", "track"]
    readonly property list<int> qualities: [96, 160, 320]
    readonly property list<int> cacheSizes: [500, 1000, 2000]
    readonly property list<string> youtubeQualities: ["auto", "aac", "low"]

    component Page: Column {
        width: parent ? parent.width : 0
        spacing: 24
    }

    /// a login's state: a label, and the state beside a dot that says
    /// whether all is well
    component StatusRow: Item {
        id: status

        property string label
        property string value
        property bool good: false

        width: parent ? parent.width : 0
        height: 40

        StyledText {
            x: 12
            anchors.verticalCenter: parent.verticalCenter
            text: status.label
        }
        Row {
            anchors.right: parent.right
            anchors.rightMargin: 12
            anchors.verticalCenter: parent.verticalCenter
            spacing: 8

            Rectangle {
                anchors.verticalCenter: parent.verticalCenter
                width: 8
                height: 8
                radius: 4
                color: status.good ? Appearance.colors.primary : Appearance.colors.error
            }
            StyledText {
                anchors.verticalCenter: parent.verticalCenter
                text: status.value
                color: Appearance.colors.onSurfaceVariant
            }
        }
    }

    implicitHeight: pages.implicitHeight

    // only the chosen page is visible, and a column leaves the rest no room
    Column {
        id: pages
        width: parent.width

        Page {
            visible: root.page === 0

            ContentSection {
                title: qsTr("Visualizer")
                symbol: "graphic_eq"

                ConfigSwitch {
                    text: qsTr("Show audio visualizers")
                    checked: Settings.visualizersEnabled
                    onToggledTo: (checked) => Settings.visualizersEnabled = checked
                }
                ConfigSwitch {
                    text: qsTr("Player bar visualizer")
                    enabled: Settings.visualizersEnabled
                    checked: Settings.playerBarVisualizer
                    onToggledTo: (checked) => Settings.playerBarVisualizer = checked
                }
                ConfigSwitch {
                    text: qsTr("Track list visualizer")
                    enabled: Settings.visualizersEnabled
                    checked: Settings.trackListVisualizer
                    onToggledTo: (checked) => Settings.trackListVisualizer = checked
                }
                ConfigSwitch {
                    objectName: "immersiveVisualizerSwitch"
                    text: qsTr("Full-screen player visualizer")
                    enabled: Settings.visualizersEnabled
                    checked: Settings.immersiveVisualizer
                    onToggledTo: (checked) => Settings.immersiveVisualizer = checked
                }
                ConfigSelection {
                    text: qsTr("Style")
                    enabled: Settings.visualizersEnabled && Settings.immersiveVisualizer
                    currentIndex: Settings.circularVisualizer ? 1 : 0
                    segments: [
                        Segment { text: qsTr("Normal") },
                        Segment { text: qsTr("Circular") }
                    ]
                    onActivated: (index) => Settings.circularVisualizer = index === 1
                }
                ConfigSelection {
                    text: qsTr("Layout")
                    // the ring stays mirrored
                    enabled: Settings.visualizersEnabled && Settings.immersiveVisualizer && !Settings.circularVisualizer
                    currentIndex: Settings.continuousVisualizer ? 1 : 0
                    segments: [
                        Segment { text: qsTr("Mirrored") },
                        Segment { text: qsTr("Continuous") }
                    ]
                    onActivated: (index) => Settings.continuousVisualizer = index === 1
                }
                ConfigSelection {
                    text: qsTr("Shape")
                    enabled: Settings.visualizersEnabled && Settings.immersiveVisualizer
                    currentIndex: Settings.visualizerShape === "wave" ? 1 : 0
                    segments: [
                        Segment { text: qsTr("Bars") },
                        Segment { text: qsTr("Wave") }
                    ]
                    onActivated: (index) => Settings.visualizerShape = index === 1 ? "wave" : "bars"
                }
                ConfigSwitch {
                    text: qsTr("Round artwork")
                    // with visualizers on, the circular style rounds the
                    // cover inside its ring
                    enabled: !Settings.visualizersEnabled || !Settings.immersiveVisualizer
                    checked: Settings.roundArtwork || (Settings.visualizersEnabled && Settings.immersiveVisualizer && Settings.circularVisualizer)
                    onToggledTo: (checked) => Settings.roundArtwork = checked
                }
                ConfigSlider {
                    text: qsTr("Sensitivity")
                    enabled: Settings.visualizersEnabled && (Settings.playerBarVisualizer || Settings.trackListVisualizer || Settings.immersiveVisualizer)
                    from: 0.6
                    to: 1.8
                    stepSize: 0.05
                    value: Settings.visualizerSensitivity
                    valueText: Math.round(Settings.visualizerSensitivity * 100) + "%"
                    onMoved: (value) => Settings.visualizerSensitivity = value
                }
                NoteText {
                    text: qsTr("turn this off if u want lower cpu cost")
                }
            }
        }

        Page {
            visible: root.page === 1

            ContentSection {
                title: qsTr("Background")
                symbol: "wallpaper"

                ConfigSwitch {
                    text: qsTr("Live background")
                    checked: Settings.livingBackdrop
                    onToggledTo: (checked) => Settings.livingBackdrop = checked
                }
                ConfigSlider {
                    text: qsTr("Blur")
                    from: 0
                    to: 60
                    stepSize: 1
                    value: Settings.backdropBlur
                    onMoved: (value) => Settings.backdropBlur = value
                }
                ConfigSlider {
                    text: qsTr("Reactivity")
                    enabled: Settings.livingBackdrop
                    from: 0
                    to: 3
                    stepSize: 0.1
                    value: Settings.backdropReactivity
                    valueText: Math.round(Settings.backdropReactivity * 100) + "%"
                    onMoved: (value) => Settings.backdropReactivity = value
                }
                NoteText {
                    text: qsTr("turn this off if u want lower cpu cost")
                }
            }
        }

        Page {
            visible: root.page === 2

            ContentSection {
                title: qsTr("Crossfade")
                symbol: "play_circle"

                ConfigSwitch {
                    text: qsTr("Crossfade between songs")
                    checked: Settings.crossfadeEnabled
                    onToggledTo: (checked) => Settings.crossfadeEnabled = checked
                }
                ConfigSlider {
                    text: qsTr("Crossfade duration")
                    enabled: Settings.crossfadeEnabled
                    from: 1
                    to: 12
                    stepSize: 1
                    value: Settings.crossfadeDurationSeconds
                    valueText: Settings.crossfadeDurationSeconds + qsTr(" s")
                    onMoved: (value) => Settings.crossfadeDurationSeconds = Math.round(value)
                }
                ConfigSwitch {
                    text: qsTr("Crossfade songs of the same album")
                    enabled: Settings.crossfadeEnabled
                    checked: Settings.crossfadeWithinAlbums
                    onToggledTo: (checked) => Settings.crossfadeWithinAlbums = checked
                }
                ConfigSwitch {
                    objectName: "skipSilenceSwitch"
                    text: qsTr("Skip silence")
                    checked: Settings.skipSilence
                    onToggledTo: (checked) => Settings.skipSilence = checked
                }
                NoteText {
                    text: qsTr("Silences over two seconds, before, inside and after a song, are cut to half a second at either side. Albums and playlists can choose otherwise in their playback profile.")
                }
                ConfigSwitch {
                    objectName: "songAnalysisSwitch"
                    text: qsTr("Waveform and tempo")
                    checked: Settings.songAnalysis
                    onToggledTo: (checked) => Settings.songAnalysis = checked
                }
                NoteText {
                    text: qsTr("The immersive player shows the song's waveform above the progress line, and the sound panel its tempo. Files are read through as they start; YouTube Music songs fill in as they play and are kept once heard to the end.")
                }
            }

            ContentSection {
                title: qsTr("Shuffle")
                symbol: "shuffle"

                ConfigSelection {
                    objectName: "shuffleModeSelection"
                    text: qsTr("Order")
                    stackWhenNarrow: true
                    readonly property var modes: ["random", "favourites", "spread"]
                    currentIndex: Math.max(0, modes.indexOf(Settings.shuffleMode))
                    segments: [
                        Segment { text: qsTr("Random") },
                        Segment { text: qsTr("Favourites First") },
                        Segment { text: qsTr("Spread Artists") }
                    ]
                    onActivated: (index) => Settings.shuffleMode = modes[index]
                }
                NoteText {
                    text: Settings.shuffleMode === "favourites"
                        ? qsTr("Songs you have played often, and lately, tend to come sooner. Every song still comes.")
                        : Settings.shuffleMode === "spread"
                        ? qsTr("Each artist's songs are spread across the queue instead of coming together.")
                        : qsTr("Every order is as likely as any other.")
                }
            }

            ContentSection {
                title: qsTr("Sleep Timer")
                symbol: "bedtime"

                ConfigSelection {
                    text: qsTr("Fade Out")
                    currentIndex: Math.max(0, root.fades.indexOf(Settings.sleepTimerFade))
                    segments: [
                        Segment { text: qsTr("None") },
                        Segment { text: qsTr("Last 10 Seconds") },
                        Segment { text: qsTr("Whole Timer") }
                    ]
                    onActivated: (index) => Settings.sleepTimerFade = root.fades[index]
                }
                NoteText {
                    text: qsTr("fading lowers the volume as the timer runs down and restores it once playback stops.")
                }
            }

            ContentSection {
                title: qsTr("Long Songs")
                symbol: "resume"

                ConfigSwitch {
                    objectName: "resumeLongSongsSwitch"
                    text: qsTr("Continue where you left off")
                    checked: Settings.resumeLongSongs
                    onToggledTo: (checked) => Settings.resumeLongSongs = checked
                }
                NoteText {
                    text: qsTr("Songs of 15 minutes or more, such as mixes and live sets, start again where they were left. Previous starts one over.")
                }
            }

            ContentSection {
                // freedesktop notifications, on the session bus
                visible: !App.macOS && !App.windows
                title: qsTr("Notifications")
                symbol: "notifications"

                ConfigSwitch {
                    objectName: "songNotificationsSwitch"
                    text: qsTr("Announce each song")
                    checked: Settings.songNotifications
                    onToggledTo: (checked) => Settings.songNotifications = checked
                }
                NoteText {
                    text: qsTr("A desktop notification with the cover names each song as it starts, while Swiftify is in the background.")
                }
            }

            ContentSection {
                title: qsTr("Audio Quality")
                symbol: "high_quality"

                ConfigSelection {
                    visible: Session.enabled
                    text: qsTr("Streaming")
                    currentIndex: Math.max(0, root.qualities.indexOf(Settings.streamingQuality))
                    segments: [
                        Segment { text: qsTr("96 kbps") },
                        Segment { text: qsTr("160 kbps") },
                        Segment { text: qsTr("320 kbps") }
                    ]
                    onActivated: (index) => Settings.streamingQuality = root.qualities[index]
                }
                ConfigSelection {
                    visible: Session.enabled
                    text: qsTr("Song cache")
                    currentIndex: Math.max(0, root.cacheSizes.indexOf(Settings.songCacheMegabytes))
                    segments: [
                        Segment { text: qsTr("500 MB") },
                        Segment { text: qsTr("1 GB") },
                        Segment { text: qsTr("2 GB") }
                    ]
                    onActivated: (index) => Settings.songCacheMegabytes = root.cacheSizes[index]
                }
                ConfigSelection {
                    visible: Library.youtubeMusic
                    text: qsTr("YouTube Music")
                    stackWhenNarrow: true
                    currentIndex: Math.max(0, root.youtubeQualities.indexOf(Settings.youtubeAudioQuality))
                    segments: [
                        Segment { text: qsTr("Highest") },
                        Segment { text: qsTr("AAC") },
                        Segment { text: qsTr("Data Saver") }
                    ]
                    onActivated: (index) => Settings.youtubeAudioQuality = root.youtubeQualities[index]
                }
                NoteText {
                    visible: Library.youtubeMusic
                    text: qsTr("Highest prefers Opus 774 (Premium) when offered, AAC prefers AAC 256/128 kbps, and Data Saver picks the smallest stream. The choice applies from the next song; the format actually streamed shows in the sound panel.")
                }
                StatusRow {
                    visible: Library.youtubeMusic && Player.hasSong
                    label: qsTr("Now streaming")
                    value: Player.streamFormat.length > 0 ? Player.streamFormat : qsTr("Not a YouTube Music stream")
                    good: Player.streamFormat.length > 0
                }
                ConfigSwitch {
                    text: qsTr("Normalize volume")
                    checked: Settings.normalizeVolume
                    onToggledTo: (checked) => Settings.normalizeVolume = checked
                }
                ConfigSelection {
                    objectName: "replayGainMode"
                    text: qsTr("ReplayGain for music files")
                    enabled: Settings.normalizeVolume
                    stackWhenNarrow: true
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
                    enabled: Settings.normalizeVolume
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
                    enabled: Settings.normalizeVolume
                    from: -15
                    to: 15
                    stepSize: 0.5
                    value: Settings.replayGainUntaggedDb
                    valueText: (Settings.replayGainUntaggedDb > 0 ? "+" : "") + Settings.replayGainUntaggedDb.toFixed(1) + qsTr(" dB")
                    onMoved: (value) => Settings.replayGainUntaggedDb = value
                }
                NoteText {
                    text: qsTr("Auto uses the album's gain while a whole album plays in order, and each track's otherwise. A pre-amp never raises a file past its peak. Changes apply from the next song.")
                }
                NoteText {
                    visible: Session.enabled
                    text: qsTr("both cache and quality apply the next time playback connects")
                }
            }

            ContentSection {
                visible: AudioDevices !== null && AudioDevices.available
                title: qsTr("Output Device")
                symbol: "speaker"

                Item {
                    width: parent.width
                    height: 52

                    StyledText {
                        x: 12
                        anchors.verticalCenter: parent.verticalCenter
                        text: qsTr("Play through")
                    }
                    TextButton {
                        id: deviceButton
                        anchors.right: parent.right
                        anchors.rightMargin: 8
                        anchors.verticalCenter: parent.verticalCenter
                        width: Math.min(implicitWidth, parent.width * 0.62)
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
                NoteText {
                    text: qsTr("Swiftify moves its own playback to the chosen device, and back to it whenever it reconnects. Other apps are not affected.")
                }
            }

            ContentSection {
                id: lyricsSection
                title: qsTr("Lyrics")
                symbol: "lyrics"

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
                    followlyrics: { label: "FollowLyrics", wordSync: false }
                })

                ConfigSelection {
                    objectName: "lyricsDisplayMode"
                    text: qsTr("Highlighting")
                    stackWhenNarrow: true
                    currentIndex: Settings.smoothLyrics ? 0 : 1
                    segments: [
                        Segment { text: qsTr("Karaoke") },
                        Segment { text: qsTr("Whole line") }
                    ]
                    onActivated: (index) => Settings.smoothLyrics = index === 0
                }

                ConfigSlider {
                    objectName: "lyricsGlobalOffset"
                    text: qsTr("Timing for every song")
                    from: -2000
                    to: 2000
                    stepSize: 50
                    value: Settings.lyricsGlobalOffsetMs
                    valueText: (Settings.lyricsGlobalOffsetMs > 0 ? "+" : "") + (Settings.lyricsGlobalOffsetMs / 1000).toFixed(2) + qsTr(" s")
                    onMoved: (value) => Settings.lyricsGlobalOffsetMs = Math.round(value)
                }
                NoteText {
                    text: qsTr("Later values make up for audio that reaches you late, such as over Bluetooth. Each song's own timing is under Lyrics Timing in the playing song's menu.")
                }

                ConfigSwitch {
                    objectName: "externalLyricsMasterSwitch"
                    visible: Library.youtubeMusic
                    text: qsTr("Use external lyrics sources")
                    checked: Settings.externalLyricsEnabled
                    onToggledTo: (checked) => Settings.externalLyricsEnabled = checked
                }

                Repeater {
                    model: Library.youtubeMusic ? Settings.externalLyricsOrder : []

                    Item {
                        id: providerRow
                        required property string modelData
                        required property int index
                        readonly property var meta: lyricsSection.providerMeta[modelData] || ({ label: modelData, wordSync: false })
                        readonly property bool isEnabled: Settings.externalLyricsEnabledProviders.indexOf(modelData) >= 0

                        objectName: "lyricsProviderRow_" + modelData
                        width: parent ? parent.width : 0
                        height: 48
                        opacity: Settings.externalLyricsEnabled ? 1 : 0.45

                        StyledText {
                            id: rankBadge
                            x: 12
                            width: 24
                            anchors.verticalCenter: parent.verticalCenter
                            text: (providerRow.index + 1) + "."
                            color: Appearance.colors.onSurfaceVariant
                            font.pixelSize: Appearance.fontSize.smaller
                            tabularNumbers: true
                        }
                        Column {
                            anchors.left: rankBadge.right
                            anchors.leftMargin: 6
                            anchors.right: moveUpBtn.left
                            anchors.rightMargin: 8
                            anchors.verticalCenter: parent.verticalCenter
                            spacing: 1

                            StyledText {
                                width: parent.width
                                text: qsTranslate("LyricsProvider", providerRow.meta.label)
                                elide: Text.ElideRight
                            }
                            StyledText {
                                width: parent.width
                                text: providerRow.meta.wordSync ? qsTr("Word & line sync") : qsTr("Line sync")
                                font.pixelSize: Appearance.fontSize.smaller
                                color: Appearance.colors.onSurfaceVariant
                                elide: Text.ElideRight
                            }
                        }
                        IconButton {
                            id: moveUpBtn
                            objectName: "lyricsProviderUp_" + providerRow.modelData
                            anchors.right: moveDownBtn.left
                            anchors.rightMargin: 2
                            anchors.verticalCenter: parent.verticalCenter
                            size: 32
                            iconSize: 18
                            symbol: "arrow_upward"
                            enabled: Settings.externalLyricsEnabled && providerRow.index > 0
                            tooltip: qsTr("Move up")
                            onClicked: Settings.moveExternalLyricsProvider(providerRow.modelData, -1)
                        }
                        IconButton {
                            id: moveDownBtn
                            objectName: "lyricsProviderDown_" + providerRow.modelData
                            anchors.right: providerSwitch.left
                            anchors.rightMargin: 8
                            anchors.verticalCenter: parent.verticalCenter
                            size: 32
                            iconSize: 18
                            symbol: "arrow_downward"
                            enabled: Settings.externalLyricsEnabled && providerRow.index < Settings.externalLyricsOrder.length - 1
                            tooltip: qsTr("Move down")
                            onClicked: Settings.moveExternalLyricsProvider(providerRow.modelData, 1)
                        }
                        StyledSwitch {
                            id: providerSwitch
                            objectName: "lyricsProviderSwitch_" + providerRow.modelData
                            anchors.right: parent.right
                            anchors.rightMargin: 12
                            anchors.verticalCenter: parent.verticalCenter
                            enabled: Settings.externalLyricsEnabled
                            checked: providerRow.isEnabled
                            onToggled: Settings.setExternalLyricsProviderEnabled(providerRow.modelData, checked)
                        }
                    }
                }

                Item {
                    visible: Library.youtubeMusic
                    width: parent.width
                    height: 44

                    TextButton {
                        x: 8
                        anchors.verticalCenter: parent.verticalCenter
                        variant: TextButton.Text
                        symbol: "restart_alt"
                        text: qsTr("Reset provider order")
                        enabled: Settings.externalLyricsEnabled
                        onClicked: Settings.resetExternalLyricsProviders()
                    }
                }

                NoteText {
                    visible: Library.youtubeMusic
                    text: qsTr("When YouTube Music has no synced lyrics, enabled sources can receive the song title, artist, album, and duration. Swiftify searches several at a time and checks the match and timing quality.")
                }
            }

            ContentSection {
                title: qsTr("Pause History")
                symbol: "history_toggle_off"

                NoteText {
                    objectName: "historyPauseState"
                    text: !HistoryPause.paused
                        ? qsTr("While history is paused, what you play isn't counted in your stats or added to your YouTube Music history, and searches aren't remembered.")
                        : HistoryPause.until.getTime() > 0
                        ? qsTr("History is paused until %1.").arg(HistoryPause.until.toLocaleTimeString(Qt.locale(), Locale.ShortFormat))
                        : qsTr("History is paused until you resume it.")
                }
                Flow {
                    x: 8
                    width: parent.width - 16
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
                ConfigSwitch {
                    objectName: "youtubeHistorySwitch"
                    visible: Library.youtubeMusic
                    text: qsTr("Add songs I play to my YouTube Music history")
                    checked: Settings.youtubeHistory
                    onToggledTo: (checked) => Settings.youtubeHistory = checked
                }
            }

            ContentSection {
                visible: Library.youtubeMusic
                title: qsTr("Search History")
                symbol: "manage_search"

                ConfigSwitch {
                    text: qsTr("Remember searches")
                    checked: Settings.saveSearchHistory
                    onToggledTo: (checked) => Settings.saveSearchHistory = checked
                }
                NoteText {
                    text: qsTr("Searches you confirm with Enter, or play a result from, are kept on this computer only. Turning this off forgets them.")
                }
            }

            ContentSection {
                title: qsTr("Artist Information")
                symbol: "person_book"

                ConfigSwitch {
                    objectName: "artistInfoSwitch"
                    text: qsTr("Biography, logo and signature from Wikipedia")
                    checked: Settings.artistInfo
                    onToggledTo: (checked) => {
                        Settings.artistInfoAsked = true
                        Settings.artistInfo = checked
                    }
                }
                NoteText {
                    text: qsTr("The artist's name and YouTube channel are sent to Wikidata, Wikipedia and Wikimedia Commons. What they return is kept on this computer for up to 30 days.")
                }
                Item {
                    width: parent.width
                    height: 44
                    TextButton {
                        x: 8
                        anchors.verticalCenter: parent.verticalCenter
                        variant: TextButton.Text
                        symbol: "delete_sweep"
                        text: qsTr("Forget artist information")
                        onClicked: {
                            ArtistInfo.clearCache()
                            UiState.toastRequested(qsTr("Artist information forgotten"))
                        }
                    }
                }
            }
        }

        Page {
            visible: root.page === 3

            ContentSection {
                title: qsTr("Local Files")
                symbol: "folder_open"

                MusicPicker {
                    id: musicPicker
                }

                Repeater {
                    model: LocalFiles.sources

                    Item {
                        id: source

                        required property string modelData

                        width: parent ? parent.width : 0
                        height: 48

                        MaterialSymbol {
                            id: sourceSymbol
                            x: 12
                            anchors.verticalCenter: parent.verticalCenter
                            text: source.modelData.match(/\.[A-Za-z0-9]{2,4}$/) ? "audio_file" : "folder"
                            iconSize: 20
                            color: Appearance.colors.onSurfaceVariant
                        }
                        StyledText {
                            anchors.left: sourceSymbol.right
                            anchors.leftMargin: 12
                            anchors.right: removeSource.left
                            anchors.rightMargin: 8
                            anchors.verticalCenter: parent.verticalCenter
                            text: source.modelData
                            elide: Text.ElideMiddle
                        }
                        IconButton {
                            id: removeSource
                            anchors.right: parent.right
                            anchors.rightMargin: 4
                            anchors.verticalCenter: parent.verticalCenter
                            symbol: "close"
                            size: 32
                            iconSize: 18
                            tooltip: qsTr("Remove")
                            onClicked: LocalFiles.removeSource(source.modelData)
                        }
                    }
                }

                Flow {
                    x: 8
                    width: parent.width - 16
                    spacing: 8
                    topPadding: LocalFiles.sources.length > 0 ? 4 : 0
                    bottomPadding: 8

                    TextButton {
                        variant: TextButton.Tonal
                        symbol: "create_new_folder"
                        text: qsTr("Add Folder")
                        onClicked: musicPicker.pickFolder()
                    }
                    TextButton {
                        variant: TextButton.Text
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

                NoteText {
                    text: qsTr("each songs title, artists, album and cover come from its own tags, and a .lrc file ")
                          + qsTr("beside a song gives its lyrics. you can also drop files or folders onto the window")
                }
            }
        }

        Page {
            visible: root.page === 4

            ContentSection {
                title: qsTr("Language")
                symbol: "language"

                ConfigSelection {
                    id: languageSelection

                    readonly property list<string> languages: ["system", "en", "ru", "de", "ja"]

                    text: qsTr("Interface language")
                    objectName: "languageSelection"
                    currentIndex: languages.indexOf(Settings.language)
                    stackWhenNarrow: true
                    segmentPadding: width < 330 ? 2 : 6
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

                Flow {
                    x: 8
                    width: parent.width - 16
                    spacing: 10
                    topPadding: 6
                    bottomPadding: 10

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

                Item {
                    width: parent.width
                    height: path.implicitHeight + automatic.implicitHeight + 24
                    visible: Settings.themeSource === "system"

                    OutlinedTextField {
                        id: path
                        x: 8
                        y: 8
                        width: parent.width - 16
                        placeholder: qsTr("Automatic (optional JSON file path)")
                        text: Settings.matugenColorsPath
                        onAccepted: Settings.matugenColorsPath = text
                    }
                    TextButton {
                        id: automatic
                        x: 8
                        y: path.y + path.height + 8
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
                NoteText {
                    text: Settings.themeSource !== "system"
                        ? qsTr("these are hardcoded themes")
                        : (Theme.usingSystemScheme
                            ? qsTr("following ") + Theme.systemSchemePath + qsTr("; updates when the file changes.")
                            : Settings.matugenColorsPath.length > 0
                              ? qsTr("no valid Matugen scheme found at ") + Theme.systemSchemePath
                              : qsTr("automatically looks for Matugen JSON in common config and cache folders. an optional path overrides discovery."))
                }
            }

            ContentSection {
                // a mac window keeps its traffic lights, and has no tray
                visible: !App.macOS
                title: qsTr("Window")
                symbol: "web_asset"

                ConfigSelection {
                    objectName: "windowControlsMode"
                    visible: App.windows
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
                    visible: !App.windows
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
                    checked: Settings.trayIcon
                    onToggledTo: (checked) => Settings.trayIcon = checked
                }
                NoteText {
                    text: App.windows
                        ? qsTr("closing the window keeps Swiftify running in the tray. choose Quit Swiftify from the tray menu to exit.")
                        : qsTr("window buttons are for desktops that draw none of their own, Hyprland closes and moves windows itself")
                }
            }
        }

        Page {
            visible: root.page === 5

            ContentSection {
                title: qsTr("Motion")
                symbol: "animation"

                ConfigSwitch {
                    text: qsTr("Reduce motion")
                    checked: Settings.reduceMotion || Settings.performanceMode
                    enabled: !Settings.performanceMode
                    onToggledTo: (checked) => Settings.reduceMotion = checked
                }
                ConfigSwitch {
                    text: qsTr("Performance mode")
                    checked: Settings.performanceMode
                    onToggledTo: (checked) => Settings.performanceMode = checked
                }
                NoteText {
                    text: qsTr("reduced motion stops anything from constantly animating on its own, interactions still animate tho. ")
                        + qsTr("performance mode goes way further, NOTHING animates! drastically improves performance but looks ugly imo")
                }
            }

            ContentSection {
                title: qsTr("Shapes")
                symbol: "category"

                ConfigSwitch {
                    text: qsTr("No shapes")
                    checked: Settings.noShapes
                    onToggledTo: (checked) => Settings.noShapes = checked
                }
                NoteText {
                    text: qsTr("less shapes if you prefer minimalistic look")
                }
            }
        }

        Loader {
            visible: root.page === 6 && Library.youtubeMusic
            width: parent.width
            active: visible
            sourceComponent: Page {
                ContentSection {
                    title: qsTr("YouTube Music")
                    symbol: "account_circle"

                    Item {
                        width: parent.width
                        height: 64
                        visible: YouTubeMusic.connected && Library.profileName.length > 0

                        ArtworkImage {
                            id: youtubeAvatar
                            x: 12
                            anchors.verticalCenter: parent.verticalCenter
                            width: 44
                            height: 44
                            circular: true
                            source: Library.profileArtworkUrl
                            placeholderSymbol: "person"
                        }
                        Column {
                            anchors.left: youtubeAvatar.right
                            anchors.leftMargin: 16
                            anchors.right: parent.right
                            anchors.verticalCenter: parent.verticalCenter
                            spacing: 2
                            StyledText {
                                width: parent.width
                                text: Library.profileName
                                elide: Text.ElideRight
                                font.pixelSize: Appearance.fontSize.larger
                                font.weight: Font.DemiBold
                            }
                            StyledText {
                                width: parent.width
                                visible: Library.accountHandle.length > 0
                                text: Library.accountHandle
                                elide: Text.ElideRight
                                color: Appearance.colors.onSurfaceVariant
                            }
                        }
                    }

                    StatusRow {
                        label: qsTr("Account")
                        value: YouTubeMusic.connected ? qsTr("Connected") : qsTr("Not signed in")
                        good: YouTubeMusic.connected
                    }

                    NoteText {
                        text: qsTr("Connect your account for Premium playback and your YouTube Music library.")
                    }

                    NoteText {
                        visible: !YouTubeMusic.available
                        text: qsTr("Account connection requires Firefox and a desktop keyring.")
                    }

                    Row {
                        x: 8
                        spacing: 8

                        TextButton {
                            text: YouTubeMusic.connected ? qsTr("Switch account") : qsTr("Connect with Firefox")
                            enabled: YouTubeMusic.available && !YouTubeMusic.busy && !YouTubeMusic.connecting
                            onClicked: YouTubeMusic.connectAccount()
                        }
                        TextButton {
                            text: qsTr("Disconnect")
                            enabled: !YouTubeMusic.busy && !YouTubeMusic.connecting
                            visible: YouTubeMusic.canDisconnect
                            onClicked: YouTubeMusic.disconnectAccount()
                        }
                    }

                    NoteText {
                        visible: YouTubeMusic.extensionManifestPath.length > 0
                        text: qsTr("In the Firefox window opened for Swiftify, sign in to YouTube Music. In about:debugging, choose This Firefox and Load Temporary Add-on. Copy the manifest path and select it in Firefox. Open the Swiftify add-on and paste the pairing code to approve the connection.")
                    }

                    Row {
                        x: 8
                        spacing: 8
                        visible: YouTubeMusic.extensionManifestPath.length > 0

                        TextButton {
                            text: qsTr("Copy manifest path")
                            onClicked: YouTubeMusic.copyExtensionManifestPath()
                        }
                        TextButton {
                            text: qsTr("Copy pairing code")
                            onClicked: YouTubeMusic.copyPairingCode()
                        }
                    }

                    TextButton {
                        x: 8
                        text: qsTr("Cancel connection")
                        visible: YouTubeMusic.extensionManifestPath.length > 0
                        onClicked: YouTubeMusic.cancelConnection()
                    }

                    NoteText {
                        visible: YouTubeMusic.error.length > 0
                        text: YouTubeMusic.error
                    }
                }
            }
        }

        // the logins: who is signed in, the library's and playback's state,
        // connecting them again, and logging out
        Page {
            visible: root.page === 6 && Session.enabled

            ContentSection {
                title: qsTr("Account")
                symbol: "account_circle"

                Item {
                    width: parent.width
                    height: 72

                    Item {
                        id: avatar
                        x: 12
                        anchors.verticalCenter: parent.verticalCenter
                        width: 48
                        height: 48

                        ArtworkImage {
                            anchors.fill: parent
                            Reveal.shown: Library.profileArtworkUrl.toString().length > 0
                            circular: true
                            source: Library.profileArtworkUrl
                            placeholderSymbol: "person"
                        }
                        MaterialSymbol {
                            anchors.centerIn: parent
                            Reveal.shown: Library.profileArtworkUrl.toString().length === 0
                            text: "account_circle"
                            iconSize: 48
                            fill: 1
                            color: Appearance.colors.onSurfaceVariant
                        }
                    }

                    Column {
                        anchors.left: avatar.right
                        anchors.leftMargin: 18
                        anchors.right: parent.right
                        anchors.verticalCenter: parent.verticalCenter
                        spacing: 2

                        StyledText {
                            width: parent.width
                            text: Library.profileName.length > 0 ? Library.profileName : "Spotify"
                            elide: Text.ElideRight
                            font.pixelSize: Appearance.fontSize.larger
                            font.weight: Font.DemiBold
                        }
                        StyledText {
                            width: parent.width
                            text: Session.libraryConnected && Session.connected ? qsTr("Library and playback connected")
                                : Session.libraryConnected ? qsTr("Library connected")
                                : Session.connected ? qsTr("Playback connected") : qsTr("Not signed in")
                            elide: Text.ElideRight
                            color: Appearance.colors.onSurfaceVariant
                        }
                    }
                }

                Flow {
                    x: 8
                    width: parent.width - 16
                    spacing: 8

                    TextButton {
                        symbol: "logout"
                        text: qsTr("Log Out")
                        colBackground: Appearance.colors.error
                        colBackgroundHover: Appearance.colors.errorHover
                        labelColor: Appearance.colors.onError
                        enabled: Session.libraryConnected || Session.connected
                        onClicked: logOutDialog.open()
                    }
                }
                NoteText {
                    text: qsTr("forgets both logins on this computer, local files stay of course")
                }

                StyledDialog {
                    id: logOutDialog
                    headline: qsTr("Log Out of Spotify?")
                    symbol: "logout"
                    iconShape: "ghostish"
                    body: qsTr("swiftify forgets your library and playback logins on this computer. you can connect again any time.")

                    buttons: [
                        TextButton {
                            text: qsTr("Log Out")
                            colBackground: Appearance.colors.error
                            colBackgroundHover: Appearance.colors.errorHover
                            labelColor: Appearance.colors.onError
                            onClicked: {
                                Session.logOut()
                                logOutDialog.accept()
                            }
                        },
                        TextButton {
                            variant: TextButton.Text
                            text: qsTr("Cancel")
                            onClicked: logOutDialog.close()
                        }
                    ]
                }
            }

            ContentSection {
                title: qsTr("Playback")
                symbol: "play_circle"

                StatusRow {
                    label: qsTr("Status")
                    value: Session.connected ? qsTr("Connected") : qsTr("Not connected")
                    good: Session.connected
                }
                Flow {
                    x: 8
                    width: parent.width - 16
                    spacing: 8
                    topPadding: 4

                    TextButton {
                        variant: TextButton.Tonal
                        symbol: "play_circle"
                        text: Session.connected ? qsTr("Reconnect Playback") : qsTr("Connect Playback")
                        enabled: !Session.loginInProgress
                        onClicked: Session.beginPlaybackLogin()
                    }
                }
                NoteText {
                    text: qsTr("playing music needs a Spotify Premium login of its own, separate from the librarys")
                }
            }

            ContentSection {
                title: qsTr("Library")
                symbol: "library_music"

                StatusRow {
                    label: qsTr("Status")
                    value: qsTranslate("SpotifySession", Session.libraryStatus)
                    good: Session.libraryConnected && !Session.libraryNeedsAuthorizationUpgrade
                }
                OutlinedTextField {
                    x: 8
                    width: Math.min(460, parent.width - 16)
                    placeholder: qsTr("Spotify Client ID")
                    text: Session.libraryClientId
                    onTextEdited: Session.libraryClientId = text
                }
                Flow {
                    x: 8
                    width: parent.width - 16
                    spacing: 8
                    topPadding: 4

                    TextButton {
                        variant: TextButton.Tonal
                        symbol: "library_music"
                        text: Session.libraryConnected ? qsTr("Reconnect Library") : qsTr("Connect Library")
                        enabled: Session.libraryClientId.trim().length > 0 && !Session.loginInProgress
                        onClicked: Session.beginLibraryLogin()
                    }
                }
                NoteText {
                    text: Session.libraryNeedsAuthorizationUpgrade
                          ? qsTr("reconnect once to let Swiftify edit playlists and save songs")
                          : qsTr("your playlists, saved songs and search come through the Spotify app whose Client ID is above.")
                }
            }

            ContentSection {
                title: "Discord Rich Presence"
                symbol: "share"

                ConfigSwitch {
                    text: qsTr("Share listening activity")
                    checked: Settings.discordEnabled
                    onToggledTo: (checked) => Settings.discordEnabled = checked
                }
                OutlinedTextField {
                    id: discordId
                    x: 8
                    width: Math.min(460, parent.width - 16)
                    placeholder: qsTr("Discord Application ID")
                    text: Settings.discordApplicationId
                    onAccepted: Settings.discordApplicationId = text
                    Connections {
                        target: discordId.inputItem
                        function onActiveFocusChanged() {
                            if (!discordId.inputItem.activeFocus) Settings.discordApplicationId = discordId.text
                        }
                    }
                }
                NoteText {
                    text: discordId.text.length > 0 && !/^[0-9]{17,20}$/.test(discordId.text.trim())
                        ? qsTr("Enter a valid numeric Application ID (17–20 digits).")
                        : !Settings.discordEnabled ? qsTr("Listening activity is private. Enable to share track, artist and progress with Discord.")
                            : Settings.discordApplicationId.length === 0 ? qsTr("Create an application in the Discord Developer Portal and paste its Application ID above. No token or secret is needed.")
                                : Discord.status
                }
                TextButton {
                    x: 8
                    text: qsTr("Open Discord Developer Portal")
                    variant: TextButton.Text
                    onClicked: Qt.openUrlExternally("https://discord.com/developers/applications")
                }
            }

            ContentSection {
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
                OutlinedTextField {
                    id: statsFmUsername
                    x: 8
                    width: Math.min(460, parent.width - 16)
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
                ConfigSwitch {
                    text: qsTr("Keep track of what I listen to")
                    checked: Stats.tracking
                    onToggledTo: (checked) => Stats.tracking = checked
                }
                Flow {
                    x: 8
                    width: parent.width - 16
                    spacing: 8
                    topPadding: 4

                    TextButton {
                        variant: TextButton.Tonal
                        symbol: "download"
                        text: qsTr("Export History")
                        enabled: Stats.historyCount > 0
                        onClicked: {
                            const path = Stats.exportHistory()
                            UiState.toastRequested(path.length > 0 ? qsTr("Saved to %1").arg(path) : qsTr("Could not export the history"))
                        }
                    }
                }
                NoteText {
                    text: qsTr("stats.fm only needs a public username. songs count here after 30 seconds (%1 so far) and are local only").arg(Stats.historyCount)
                }
            }
        }

        Page {
            visible: root.page === 7

            ContentSection {
                title: qsTr("Debugging")
                symbol: "bug_report"

                ConfigSwitch {
                    text: qsTr("Debugging shortcuts")
                    checked: Settings.debuggingEnabled
                    onToggledTo: (checked) => Settings.debuggingEnabled = checked
                }
                NoteText {
                    text: qsTr("Adds a seconds dial to the sleep timer, so a fade can be watched without waiting out a long ass timer")
                }

                ConfigSwitch {
                    text: qsTr("Enable logging for next launch")
                    checked: Settings.loggingEnabled
                    onToggledTo: (checked) => Settings.loggingEnabled = checked
                }
                NoteText {
                    text: Settings.loggingActive
                        ? qsTr("Logging is active for this session. Logs are saved to %1").arg(Settings.logFilePath)
                        : qsTr("Sets the OS logging variables and writes logs to %1 on the next launch").arg(Settings.logFilePath)
                }

                Flow {
                    x: 8
                    width: parent.width - 16
                    spacing: 8
                    topPadding: 4

                    TextButton {
                        variant: TextButton.Tonal
                        symbol: "folder_open"
                        text: qsTr("Open Logs Folder")
                        onClicked: Settings.openLogsFolder()
                    }

                    TextButton {
                        variant: TextButton.Tonal
                        symbol: "hourglass_empty"
                        text: qsTr("Play Loading Test")
                        onClicked: Player.playLoadingTest()
                    }
                }
                NoteText {
                    text: qsTr("plays a song that never finishes loading, so the visualizers loading animation can be watched")
                }
            }

            ContentSection {
                id: about

                property bool revealed: false

                title: qsTr("About")
                symbol: "info"

                Row {
                    x: 12
                    width: parent.width - 24
                    topPadding: 8
                    bottomPadding: 8
                    spacing: 16

                    // the app's icon
                    Item {
                        anchors.verticalCenter: parent.verticalCenter
                        width: 72
                        height: 72

                        Image {
                            anchors.centerIn: parent
                            width: 46
                            height: 46
                            source: "qrc:/qt/qml/Swiftify/resources/swiftify-icon.png"
                            sourceSize: Qt.size(96, 96)
                            smooth: true
                            mipmap: true
                        }
                    }

                    Column {
                        anchors.verticalCenter: parent.verticalCenter
                        spacing: 2

                        StyledText {
                            text: "Swiftify " + App.version
                            font.weight: Font.Medium

                            TapHandler {
                                onTapped: about.revealed = true
                            }
                            HoverHandler {
                                cursorShape: Qt.PointingHandCursor
                            }
                        }
                        StyledText {
                            text: qsTr("developed by addenator, the best programmer on earth")
                            font.pixelSize: Appearance.fontSize.smaller
                            color: Appearance.colors.onSurfaceVariant
                        }
                        StyledText {
                            topPadding: 8
                            visible: opacity > 0
                            opacity: about.revealed ? 1 : 0
                            scale: about.revealed ? 1 : 0.92
                            transformOrigin: Item.Left
                            text: qsTr("no secret dev options here...")
                            font.weight: Font.DemiBold
                            color: Appearance.colors.primary

                            Behavior on opacity {
                                NumberAnimation { duration: Appearance.duration(250); easing.type: Easing.OutCubic }
                            }
                            Behavior on scale {
                                ElementMoveSmall {}
                            }
                        }
                    }
                }
            }
        }
    }
}
