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

// how one album or playlist plays: its own speed, equalizer curve, crossfade
// and silence skipping, over the settings while it plays. each choice can be
// left to the settings. MusicBeatSP keeps the same per collection.
StyledDialog {
    id: root

    property string collection
    property string name

    property bool ownTempo: false
    property real tempo: 1
    property bool ownCurve: false
    property var gains: []
    property string curveName
    /// -1 the settings, 0 off, more the seconds
    property int crossfade: -1
    property int skipSilence: -1
    property bool kept: false

    headline: qsTr("Playback Profile")
    symbol: "tune"
    body: qsTr("How “%1” plays. What is left to the settings follows them.").arg(root.name)
    preferredWidth: 480

    function load() {
        const profile = Profiles.profile(root.collection)
        root.ownTempo = profile.tempo !== undefined
        root.tempo = root.ownTempo ? profile.tempo : Sound.tempo
        root.ownCurve = profile.gains !== undefined
        root.gains = root.ownCurve ? profile.gains : Sound.gains
        root.curveName = root.ownCurve ? "" : Sound.activePresetName
        root.crossfade = profile.crossfade
        root.skipSilence = profile.skipSilence
        root.kept = Profiles.hasProfile(root.collection)
    }

    function save() {
        const values = {}
        if (root.ownTempo) values.tempo = root.tempo
        if (root.ownCurve) values.gains = root.gains
        values.crossfade = root.crossfade
        values.skipSilence = root.skipSilence
        Profiles.setProfile(root.collection, root.name, values)
    }

    onAboutToShow: load()

    component Choice: Column {
        id: choice

        property string label
        property alias segments: picker.segments
        property alias currentIndex: picker.currentIndex
        signal activated(int index)

        width: parent ? parent.width : 0
        spacing: 6

        StyledText {
            text: choice.label
            color: Appearance.colors.onSurface
            font.pixelSize: Appearance.fontSize.normal
        }
        SegmentedControl {
            id: picker
            width: parent.width
            segmentWidth: (width - 2 * inset) / Math.max(1, picker.segments.length)
            segmentHeight: 32
            horizontalPadding: 6
            onActivated: (index) => choice.activated(index)
        }
    }

    Choice {
        objectName: "profileTempo"
        label: qsTr("Speed")
        currentIndex: root.ownTempo ? 1 : 0
        segments: [
            Segment { text: qsTr("Settings") },
            Segment { text: qsTr("Its own") }
        ]
        onActivated: (index) => root.ownTempo = index === 1
    }
    Row {
        width: parent.width
        visible: root.ownTempo
        spacing: 12
        StyledSlider {
            id: tempoSlider
            width: parent.width - tempoLabel.width - parent.spacing
            anchors.verticalCenter: parent.verticalCenter
            from: 0.5
            to: 2
            stepSize: 0.05
            value: root.tempo
            valueText: root.tempo.toFixed(2) + "×"
            onMoved: root.tempo = Math.round(value * 100) / 100
        }
        StyledText {
            id: tempoLabel
            width: 48
            anchors.verticalCenter: parent.verticalCenter
            horizontalAlignment: Text.AlignRight
            text: root.tempo.toFixed(2) + "×"
            font.features: { "tnum": 1 }
            color: Appearance.colors.onSurfaceVariant
        }
    }

    Choice {
        objectName: "profileCurve"
        label: qsTr("Equalizer")
        currentIndex: root.ownCurve ? 1 : 0
        segments: [
            Segment { text: qsTr("Settings") },
            Segment { text: qsTr("Its own") }
        ]
        onActivated: (index) => root.ownCurve = index === 1
    }
    Item {
        width: parent.width
        height: curveButton.implicitHeight
        visible: root.ownCurve

        TextButton {
            id: curveButton
            variant: TextButton.Tonal
            symbol: "equalizer"
            text: root.curveName.length === 0 ? qsTr("Current curve")
                : Sound.isSavedPreset(root.curveName) ? root.curveName : qsTranslate("Presets", root.curveName)
            onClicked: curveMenu.popup(curveButton, 0, curveButton.height + 4)
        }
        StyledMenu {
            id: curveMenu
            // nothing else is in it, so a place in the list is its place here
            Instantiator {
                model: Sound.presetNames
                delegate: StyledMenuItem {
                    required property string modelData
                    text: Sound.isSavedPreset(modelData) ? modelData : qsTranslate("Presets", modelData)
                    checkmark: true
                    checked: modelData === root.curveName
                    onTriggered: {
                        root.curveName = modelData
                        root.gains = Sound.presetGains(modelData)
                    }
                }
                onObjectAdded: (index, object) => curveMenu.insertItem(index, object as StyledMenuItem)
                onObjectRemoved: (index, object) => curveMenu.removeItem(object as StyledMenuItem)
            }
        }
    }
    StyledText {
        width: parent.width
        visible: root.ownCurve
        text: qsTr("While it plays, the equalizer in the sound panel changes this curve.")
        wrapMode: Text.Wrap
        font.pixelSize: Appearance.fontSize.smaller
        color: Appearance.colors.onSurfaceVariant
    }

    Choice {
        objectName: "profileCrossfade"
        label: qsTr("Crossfade")
        currentIndex: root.crossfade < 0 ? 0 : root.crossfade === 0 ? 1 : 2
        segments: [
            Segment { text: qsTr("Settings") },
            Segment { text: qsTr("Off") },
            Segment { text: qsTr("On") }
        ]
        onActivated: (index) => root.crossfade = index === 0 ? -1 : index === 1 ? 0 : Math.max(1, Settings.crossfadeDurationSeconds)
    }
    Row {
        width: parent.width
        visible: root.crossfade > 0
        spacing: 12
        StyledSlider {
            width: parent.width - crossfadeLabel.width - parent.spacing
            anchors.verticalCenter: parent.verticalCenter
            from: 1
            to: 12
            stepSize: 1
            value: Math.max(1, root.crossfade)
            valueText: Math.round(value) + qsTr(" s")
            onMoved: root.crossfade = Math.round(value)
        }
        StyledText {
            id: crossfadeLabel
            width: 48
            anchors.verticalCenter: parent.verticalCenter
            horizontalAlignment: Text.AlignRight
            text: root.crossfade + qsTr(" s")
            font.features: { "tnum": 1 }
            color: Appearance.colors.onSurfaceVariant
        }
    }

    Choice {
        objectName: "profileSkipSilence"
        label: qsTr("Skip silence")
        currentIndex: root.skipSilence + 1
        segments: [
            Segment { text: qsTr("Settings") },
            Segment { text: qsTr("Off") },
            Segment { text: qsTr("On") }
        ]
        onActivated: (index) => root.skipSilence = index - 1
    }

    buttons: [
        TextButton {
            objectName: "profileSave"
            text: qsTr("Save")
            onClicked: {
                root.save()
                root.accept()
            }
        },
        TextButton {
            variant: TextButton.Text
            text: qsTr("Cancel")
            onClicked: root.close()
        },
        TextButton {
            objectName: "profileRemove"
            variant: TextButton.Text
            visible: root.kept
            text: qsTr("Remove Profile")
            onClicked: {
                Profiles.clearProfile(root.collection)
                root.accept()
            }
        }
    ]
}
