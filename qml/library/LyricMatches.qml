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

// the songs whose lyrics have the line that was searched for
Column {
    id: root

    required property real margin
    /// all of them, rather than the first few
    property bool unfolded: false
    readonly property int few: 3

    objectName: "searchLyricsSection"
    topPadding: 18
    bottomPadding: 10
    spacing: 2

    Connections {
        target: LyricsSearch
        function onQueryChanged() {
            root.unfolded = false
        }
    }

    SectionHeader {
        x: root.margin
        width: Math.max(0, root.width - 2 * root.margin)
        title: qsTr("In the Lyrics")
        symbol: "lyrics"
        iconShape: "cookie6"
    }
    Item { width: 1; height: 8 }

    Repeater {
        model: LyricsSearch.songs

        Column {
            id: found
            required property int index
            required property song song
            readonly property var line: LyricsSearch.lines[index]

            x: root.margin
            width: root.width - 2 * root.margin
            bottomPadding: 6
            visible: root.unfolded || index < root.few

            SongRow {
                width: parent.width
                index: found.index
                song: found.song
                songs: LyricsSearch.songs
                showsNumber: false
                fromSearch: true
            }
            LyricMatchRow {
                // under the song's name
                x: 70
                width: Math.min(implicitWidth, parent.width - x - 14)
                row: found.index
                line: found.line ?? { before: "", hit: "", after: "", timed: false }
            }
        }
    }

    TextButton {
        x: root.margin + 56
        visible: !root.unfolded && LyricsSearch.count > root.few
        variant: TextButton.Text
        text: qsTr("Show all %1").arg(LyricsSearch.count)
        onClicked: root.unfolded = true
    }
}
