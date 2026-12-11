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

// what the player shows behind and beside the music: its backdrop, its
// visualizers and the song's waveform.
SettingsPage {
    id: root

    ContentSection {
        title: qsTr("Background")
        symbol: "wallpaper"

        ConfigSwitch {
            text: qsTr("Live background")
            note: qsTr("Moves with the music. Turning it off saves processor and graphics time.")
            checked: Settings.livingBackdrop
            onToggledTo: (checked) => Settings.livingBackdrop = checked
        }
        ConfigSlider {
            text: qsTr("Reactivity")
            available: Settings.livingBackdrop
            from: 0
            to: 3
            stepSize: 0.1
            value: Settings.backdropReactivity
            valueText: Math.round(Settings.backdropReactivity * 100) + "%"
            onMoved: (value) => Settings.backdropReactivity = value
        }
        ConfigSlider {
            text: qsTr("Blur")
            from: 0
            to: 60
            stepSize: 1
            value: Settings.backdropBlur
            onMoved: (value) => Settings.backdropBlur = value
        }
    }

    ContentSection {
        title: qsTr("Visualizer")
        symbol: "graphic_eq"

        ConfigSwitch {
            text: qsTr("Show audio visualizers")
            note: qsTr("Turning them off saves processor and graphics time.")
            checked: Settings.visualizersEnabled
            onToggledTo: (checked) => Settings.visualizersEnabled = checked
        }
        ConfigSwitch {
            text: qsTr("Player bar visualizer")
            available: Settings.visualizersEnabled
            checked: Settings.playerBarVisualizer
            onToggledTo: (checked) => Settings.playerBarVisualizer = checked
        }
        ConfigSwitch {
            text: qsTr("Track list visualizer")
            available: Settings.visualizersEnabled
            checked: Settings.trackListVisualizer
            onToggledTo: (checked) => Settings.trackListVisualizer = checked
        }
        ConfigSwitch {
            objectName: "immersiveVisualizerSwitch"
            text: qsTr("Full-screen player visualizer")
            available: Settings.visualizersEnabled
            checked: Settings.immersiveVisualizer
            onToggledTo: (checked) => Settings.immersiveVisualizer = checked
        }
        ConfigSelection {
            text: qsTr("Style")
            available: Settings.visualizersEnabled && Settings.immersiveVisualizer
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
            available: Settings.visualizersEnabled && Settings.immersiveVisualizer && !Settings.circularVisualizer
            currentIndex: Settings.continuousVisualizer ? 1 : 0
            segments: [
                Segment { text: qsTr("Mirrored") },
                Segment { text: qsTr("Continuous") }
            ]
            onActivated: (index) => Settings.continuousVisualizer = index === 1
        }
        ConfigSelection {
            text: qsTr("Shape")
            available: Settings.visualizersEnabled && Settings.immersiveVisualizer
            currentIndex: Settings.visualizerShape === "wave" ? 1 : 0
            segments: [
                Segment { text: qsTr("Bars") },
                Segment { text: qsTr("Wave") }
            ]
            onActivated: (index) => Settings.visualizerShape = index === 1 ? "wave" : "bars"
        }
        ConfigSlider {
            text: qsTr("Sensitivity")
            available: Settings.visualizersEnabled && (Settings.playerBarVisualizer || Settings.trackListVisualizer || Settings.immersiveVisualizer)
            from: 0.6
            to: 1.8
            stepSize: 0.05
            value: Settings.visualizerSensitivity
            valueText: Math.round(Settings.visualizerSensitivity * 100) + "%"
            onMoved: (value) => Settings.visualizerSensitivity = value
        }
    }

    ContentSection {
        title: qsTr("Now Playing")
        symbol: "album"

        ConfigSwitch {
            text: qsTr("Round artwork")
            // with visualizers on, the circular style rounds the
            // cover inside its ring
            enabled: !Settings.visualizersEnabled || !Settings.immersiveVisualizer
            checked: Settings.roundArtwork || (Settings.visualizersEnabled && Settings.immersiveVisualizer && Settings.circularVisualizer)
            onToggledTo: (checked) => Settings.roundArtwork = checked
        }
        ConfigSwitch {
            objectName: "waveformSwitch"
            text: qsTr("Waveform over the progress line")
            note: qsTr("In the immersive player. Files show theirs at once; YouTube Music songs fill in as they play, and show whole once heard to the end.")
            checked: Settings.waveform
            onToggledTo: (checked) => Settings.waveform = checked
        }
        ConfigSwitch {
            objectName: "tempoSwitch"
            text: qsTr("Work out the tempo (BPM)")
            note: qsTr("Shown in the sound panel.")
            keywords: qsTr("beats per minute")
            checked: Settings.tempoAnalysis
            onToggledTo: (checked) => Settings.tempoAnalysis = checked
        }
    }
}
