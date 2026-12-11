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
import QtQuick.Controls.Basic
import Swiftify

ListView {
    id: list

    property bool suspended: false
    property bool manualBrowsing: false
    signal stepped(real delta)

    model: Player.lyrics
    Reveal.shown: !Player.loadingLyrics && Player.hasLyrics
    clip: true
    flickableDirection: Flickable.VerticalFlick
    boundsBehavior: Flickable.DragAndOvershootBounds
    activeFocusOnTab: count > 0
    keyNavigationEnabled: false

    Timer {
        id: resumeFollowTimer
        interval: 4500
        onTriggered: list.resumeFollowing(true)
    }

    function browse() {
        scroll.stop()
        if (Player.lyricsSynchronized) {
            manualBrowsing = true
            resumeFollowTimer.restart()
        }
    }

    onMovementStarted: browse()
    onMovementEnded: if (manualBrowsing) resumeFollowTimer.restart()

    WheelHandler {
        acceptedDevices: PointerDevice.Mouse | PointerDevice.TouchPad
        target: null
        blocking: false
        onWheel: list.browse()
    }

    ScrollBar.vertical: StyledScrollBar {
        id: verticalBar
        objectName: "lyricsScrollBar"
        policy: Player.lyricsSynchronized ? ScrollBar.AsNeeded : ScrollBar.AlwaysOn
        onPressedChanged: {
            if (pressed) list.browse()
            else if (list.manualBrowsing) resumeFollowTimer.restart()
        }
    }

    readonly property real firstY: originY - topMargin
    readonly property real lastY: Math.max(firstY, originY + contentHeight + bottomMargin - height)

    Keys.onPressed: (event) => {
        if (event.key === Qt.Key_Home || event.key === Qt.Key_End) {
            list.browse()
            list.cancelFlick()
            if (event.key === Qt.Key_Home) list.positionViewAtBeginning()
            else list.positionViewAtEnd()
            event.accepted = true
            return
        }
        let target
        switch (event.key) {
        case Qt.Key_PageUp: target = list.contentY - list.height * 0.85; break
        case Qt.Key_PageDown: target = list.contentY + list.height * 0.85; break
        case Qt.Key_Up: target = list.contentY - 44; break
        case Qt.Key_Down: target = list.contentY + 44; break
        default: return
        }
        list.browse()
        list.cancelFlick()
        list.contentY = Math.max(list.firstY, Math.min(list.lastY, target))
        event.accepted = true
    }

    function follow(animated: bool, allowPositioning: bool) {
        if (!Player.lyricsSynchronized || suspended || !visible || manualBrowsing || height <= 0 || count <= 0)
            return
        const index = Player.activeLyricIndex
        if (index < 0) {
            scroll.stop()
            positionViewAtBeginning()
            return
        }
        if (index >= count) return
        const item = itemAtIndex(index)
        if (!item) {
            if (allowPositioning) {
                scroll.stop()
                positionViewAtIndex(index, ListView.Center)
                Qt.callLater(list.realign)
            }
            return
        }
        const target = Math.max(firstY, Math.min(lastY, item.y + item.height / 2 - height * 0.34))
        const delta = target - contentY
        if (Math.abs(delta) < 0.5) return
        scroll.stop()
        const farJump = Math.abs(delta) > height * 1.2
        if (animated && (Appearance.reduceMotion || farJump) && !Appearance.performanceMode) {
            scroll.to = target
            scroll.start()
            return
        }
        contentY = target
        if (animated && !Appearance.reduceMotion && !Appearance.performanceMode && !farJump) stepped(delta)
    }

    function realign() { follow(false, false) }

    function realignAfterLayout() {
        if (Player.lyricsSynchronized && visible && !manualBrowsing)
            Qt.callLater(list.resumeFollowingWithoutMotion)
    }

    function resumeFollowingWithoutMotion() { follow(false, true) }

    function resetFollow() {
        scroll.stop()
        manualBrowsing = false
        resumeFollowTimer.stop()
    }

    function resumeFollowing(animated: bool) {
        // Do not take over a long drag, a wheel gesture or a held scrollbar.
        if (moving || verticalBar.pressed) {
            resumeFollowTimer.restart()
            return
        }
        resetFollow()
        follow(animated, true)
    }

    /// what can be done with a line, at a point of it
    function openMenu(line: LyricLineView, x: real, y: real) {
        menuLine = line.index
        menu.popupAt(line, x, y)
    }

    property int menuLine: -1

    MenuLoader {
        id: menu
        sourceComponent: StyledMenu {
            StyledMenuItem {
                visible: Player.lyricsSynchronized
                height: visible ? implicitHeight : 0
                text: qsTr("Play from this line")
                symbol: "play_arrow"
                onTriggered: list.seekToLine(list.menuLine)
            }
            StyledMenuItem {
                objectName: "editThisLine"
                text: qsTr("Edit this line…")
                symbol: "edit"
                onTriggered: UiState.lyricsEditorRequested(list.menuLine)
            }
            StyledMenuItem {
                text: qsTr("Lyrics Tools")
                symbol: "lyrics"
                onTriggered: UiState.lyricsToolsRequested()
            }
        }
    }

    function seekToLine(index: int) {
        resetFollow()
        Player.seekToLyricLine(index)
    }

    NumberAnimation {
        id: scroll
        target: list
        property: "contentY"
        duration: 420
        easing.type: Easing.OutCubic
    }

    onCountChanged: realignAfterLayout()
    // what is shown with the lyrics is worked out while they are looked at
    onVisibleChanged: {
        LyricsTools.setViewed(list, visible)
        realignAfterLayout()
    }
    onHeightChanged: realignAfterLayout()
    onWidthChanged: realignAfterLayout()
    onSuspendedChanged: if (!suspended) realignAfterLayout()
    Component.onCompleted: {
        LyricsTools.setViewed(list, visible)
        realignAfterLayout()
    }

    Connections {
        target: Player
        function onCurrentSongChanged() {
            list.resetFollow()
            list.positionViewAtBeginning()
        }
        function onLyricsChanged() {
            list.resetFollow()
            list.realignAfterLayout()
        }
        function onActiveLyricIndexChanged() { list.follow(true, true) }
        function onSeeked() {
            if (!Player.lyricsSynchronized) return
            list.cancelFlick()
            list.resetFollow()
            list.follow(true, true)
        }
    }

    readonly property string attribution: qsTr("Lyrics provided by ") + qsTranslate("LyricsProvider", Player.lyricsProvider)
        + (Player.lyricsSynchronized ? "" : " · " + (Player.lyricsOriginalVersion
            ? qsTr("Original version (unsynced)") : qsTr("Unsynced")))
}
