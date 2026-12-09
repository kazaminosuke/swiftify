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
import QtQuick.Layouts
import Swiftify

// when the words come: the playing song's own offset, and one for every song
// that makes up for what the output delays (bluetooth headphones), as SPlayer
// and MusicBeatSP's desktop player keep a global offset beside the song's.
// each press shows the effect at once in the lyrics behind the scrim.
StyledDialog {
    id: root

    headline: qsTr("Lyrics Timing")
    symbol: "lyrics"
    preferredWidth: 460

    component OffsetRow: RowLayout {
        id: row

        property string label
        property string note
        property int value
        signal changed(int value)

        Layout.fillWidth: true
        spacing: 8

        ColumnLayout {
            Layout.fillWidth: true
            spacing: 2

            StyledText {
                Layout.fillWidth: true
                text: row.label
                color: Appearance.colors.onSurface
                font.pixelSize: Appearance.fontSize.normal
                elide: Text.ElideRight
            }
            StyledText {
                Layout.fillWidth: true
                text: row.note
                color: Appearance.colors.onSurfaceVariant
                font.pixelSize: Appearance.fontSize.smaller
                wrapMode: Text.Wrap
            }
        }
        IconButton {
            symbol: "remove"
            tooltip: qsTr("Show lyrics earlier")
            Accessible.name: tooltip
            onClicked: row.changed(row.value - 100)
        }
        StyledText {
            Layout.preferredWidth: 64
            horizontalAlignment: Text.AlignHCenter
            text: (row.value > 0 ? "+" : row.value < 0 ? "−" : "") + (Math.abs(row.value) / 1000).toFixed(1) + qsTr(" s")
            color: Appearance.colors.onSurface
            font.pixelSize: Appearance.fontSize.normal
            font.features: { "tnum": 1 }
        }
        IconButton {
            symbol: "add"
            tooltip: qsTr("Show lyrics later")
            Accessible.name: tooltip
            onClicked: row.changed(row.value + 100)
        }
    }

    ColumnLayout {
        width: parent.width
        spacing: 16

        OffsetRow {
            objectName: "songOffset"
            label: qsTr("This song")
            note: Player.hasSong ? Player.currentSong.name : ""
            value: Player.lyricsDelayMs
            onChanged: (value) => Player.lyricsDelayMs = value
        }
        OffsetRow {
            objectName: "globalOffset"
            label: qsTr("Every song")
            note: qsTr("For audio that reaches you late, such as over Bluetooth")
            value: Settings.lyricsGlobalOffsetMs
            onChanged: (value) => Settings.lyricsGlobalOffsetMs = value
        }
    }

    buttons: [
        TextButton {
            variant: TextButton.Text
            text: qsTr("Reset")
            enabled: Player.lyricsDelayMs !== 0 || Settings.lyricsGlobalOffsetMs !== 0
            onClicked: {
                Player.lyricsDelayMs = 0
                Settings.lyricsGlobalOffsetMs = 0
            }
        },
        TextButton {
            text: qsTr("Done")
            onClicked: root.accept()
        }
    ]
}
