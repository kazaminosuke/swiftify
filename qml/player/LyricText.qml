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

LyricTextItem {
    id: root

    property bool inViewport: true
    readonly property bool wordHighlight: timedRow >= 0
    readonly property real audioPosition: wordHighlight ? Player.livePositionMs - Player.lyricsOffsetMs : 0
    property real sampledPosition: 0

    font.family: Appearance.fontFamily
    font.weight: Font.Bold
    height: implicitHeight
    positionMs: wordHighlight ? (clock.running ? sampledPosition : audioPosition) : 0
    Accessible.role: Accessible.StaticText
    Accessible.name: text

    // along with everything else that moves as music plays, so the window is
    // not drawn once more for the words
    AmbientClock {
        id: clock
        readonly property bool running: root.wordHighlight && Player.playing && root.visible && root.inViewport
                                        && !Appearance.performanceMode
        fast: true
        speed: running ? 1 : 0
        onRunningChanged: sample()
        onValueChanged: sample()

        function sample(): void {
            if (running) {
                root.sampledPosition = Player.lyricPlayheadMs()
            }
        }
    }
}
