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

// what can be done with the playback that has no button of its own in the
// player bar, behind the top bar's overflow button.
StyledMenu {
    id: root

    StyledMenuItem {
        text: qsTr("Open Immersive Player")
        symbol: "open_in_full"
        enabled: Player.hasSong
        onTriggered: UiState.immersiveOpen = true
    }
    StyledMenuItem {
        objectName: "soundPanelItem"
        text: qsTr("Equalizer and Tempo")
        symbol: "tune"
        onTriggered: UiState.openPanel("sound")
    }
    StyledMenuItem {
        objectName: "sleepTimerItem"
        text: Player.sleepTimerRunning ? qsTr("Sleep Timer Running…") : qsTr("Sleep Timer…")
        symbol: "bedtime"
        onTriggered: UiState.openPanel("sleep")
    }
    StyledMenuSeparator {}
    StyledMenuItem {
        text: qsTr("Skip Back 10 Seconds")
        symbol: "replay_10"
        enabled: Player.hasSong
        onTriggered: Player.seekBy(-10000)
    }
    StyledMenuItem {
        text: qsTr("Skip Forward 10 Seconds")
        symbol: "forward_10"
        enabled: Player.hasSong
        onTriggered: Player.seekBy(10000)
    }
    StyledMenuItem {
        objectName: "abRepeatItem"
        text: Player.loopActive ? qsTr("Clear A-B Repeat")
                                : (Player.loopStartMs >= 0 ? qsTr("Set A-B Repeat End") : qsTr("Set A-B Repeat Start"))
        symbol: Player.loopActive ? "repeat_on" : "laps"
        enabled: Player.hasSong && Player.durationMs > 0
        onTriggered: Player.markLoopPoint()
    }
    StyledMenuSeparator {}
    StyledMenuItem {
        objectName: "historyPauseItem"
        text: HistoryPause.paused ? qsTr("Resume History") : qsTr("Pause History for an Hour")
        symbol: HistoryPause.paused ? "history" : "history_toggle_off"
        onTriggered: HistoryPause.paused ? HistoryPause.resume() : HistoryPause.pauseFor(60)
    }
    StyledMenuItem {
        text: qsTr("Settings…")
        symbol: "settings"
        onTriggered: UiState.settingsRequested()
    }
}
