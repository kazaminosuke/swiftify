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

// the seek line: a wave while playing, a slim track at rest, thicker with a
// handle while hovered or dragged. a drag commits on release, and only for the
// song that was playing when it began.
Item {
    id: root

    property MaterialScheme scheme: Appearance.colors
    property color activeColor: scheme.primary
    property color trackColor: scheme.secondaryContainer
    property real positionMs: Player.livePositionMs
    property real durationMs: Player.durationMs
    property bool playing: Player.playing
    property bool expanded: hover.hovered || scrub.editing
    /// a tooltip over the line with the time and lyric under the pointer
    property bool showsPreview: true
    property real restThickness: 4
    property real expandedThickness: 6
    /// what the line shows goes on from the last position told of, and moves
    /// along with everything else on the shared tick: told as often, at other
    /// times, the positions had the window drawn once more for each of them
    readonly property bool running: playing && !Appearance.reduceMotion
    property real positionAnchorMs: 0
    property real clockAnchor: 0
    property real runningPositionMs: 0
    readonly property real displayPositionMs: scrub.editing && root.scrubPosition >= 0 ? root.scrubPosition : root.runningPositionMs
    readonly property real fraction: durationMs > 0 ? Math.min(1, Math.max(0, displayPositionMs / durationMs)) : 0
    property real scrubPosition: -1
    readonly property bool scrubbing: scrub.editing
    /// over a crossfade the line eases back from where the last song was
    property bool followsCrossfade: false
    property real handoverFrom: 0
    property real handover: 0
    readonly property real shownFraction: fraction + (handoverFrom - fraction) * handover

    implicitHeight: 24
    enabled: Player.hasSong && durationMs > 0

    Accessible.role: Accessible.Slider
    Accessible.name: qsTr("Playback position")
    Accessible.description: Format.playbackTime(positionMs) + " / " + Format.playbackTime(durationMs)
    Accessible.onIncreaseAction: Player.seekBy(5000)
    Accessible.onDecreaseAction: Player.seekBy(-5000)

    onPositionMsChanged: {
        anchor()
        // a seek shows at once
        if (!running || Math.abs(positionMs - runningPositionMs) > 250) {
            advance()
        }
    }
    onRunningChanged: {
        anchor()
        advance()
    }
    onDurationMsChanged: advance()

    function anchor(): void {
        positionAnchorMs = positionMs
        clockAnchor = progressClock.value
    }

    function advance(): void {
        runningPositionMs = running
            ? Math.min(durationMs, positionAnchorMs + (progressClock.value - clockAnchor) * 1000)
            : positionMs
    }

    AmbientClock {
        id: progressClock
        onValueChanged: root.advance()
        speed: root.playing && root.visible && root.durationMs > 0 && !Appearance.reduceMotion ? 1 : 0
    }

    ScrubSession {
        id: scrub
    }

    Connections {
        target: Player
        function onCurrentSongChanged() {
            scrub.cancel()
            root.scrubPosition = -1
            if (root.followsCrossfade && Player.crossfadeMs > 0 && !Appearance.reduceMotion) {
                root.handoverFrom = line.progress
                handoverAnimation.duration = Player.crossfadeMs
                handoverAnimation.restart()
            } else {
                handoverAnimation.stop()
                root.handover = 0
            }
        }
    }

    NumberAnimation {
        id: handoverAnimation
        target: root
        property: "handover"
        from: 1
        to: 0
        easing.type: Easing.InOutCubic
    }

    ShaderEffect {
        id: line
        anchors.fill: parent
        property size itemSize: Qt.size(width, height)
        readonly property bool waves: amplitude > 0
        // a still line moves on by half a pixel at a time, rather than have
        // the window drawn for less than shows
        readonly property real steps: Math.max(1, width * Screen.devicePixelRatio * 2)
        property real progress: waves ? root.shownFraction : Math.round(root.shownFraction * steps) / steps
        // flat with no shapes, and with reduced motion, as the wave would run
        property real amplitude: root.playing && !Appearance.reduceMotion && !Settings.noShapes
                                 ? (root.expanded ? 2.4 : 1.6) : 0
        property real wavelength: 34
        // flows along at a wavelength every 1.6 s, on the shared 30 hz clock
        // that turns with the music, rather than a frame-rate animation of
        // its own that had the window drawn at the display's rate
        property real phase: root.visible && waves ? -(UiState.spin * 4.36) % (2 * Math.PI) : 0
        property real thickness: root.expanded ? root.expandedThickness : root.restThickness
        property real handleWidth: root.expanded ? 4 : 0
        property real handleHeight: 18
        property real gap: 4
        property color activeColor: root.activeColor
        property color trackColor: root.trackColor
        property color handleColor: root.activeColor
        fragmentShader: "qrc:/shaders/wavy_progress.frag.qsb"
        opacity: Player.hasSong ? 1 : 0.45

        Behavior on amplitude {
            NumberAnimation { duration: Appearance.motion(400); easing.type: Easing.OutCubic }
        }
        Behavior on thickness {
            ElementMoveFast {}
        }
        Behavior on handleWidth {
            ElementMoveFast {}
        }
    }

    // the A-B repeat section over the line: a tint between the marks, or a
    // stronger tick for a start still waiting for its end
    Item {
        id: loopMarks
        anchors.fill: parent
        visible: root.durationMs > 0 && Player.loopStartMs >= 0
        readonly property real startX: width * Math.min(1, Player.loopStartMs / Math.max(1, root.durationMs))
        readonly property real endX: Player.loopEndMs >= 0
                                     ? width * Math.min(1, Player.loopEndMs / Math.max(1, root.durationMs))
                                     : startX

        Rectangle {
            objectName: "loopSection"
            x: Math.round(loopMarks.startX)
            width: Math.max(3, Math.round(loopMarks.endX - loopMarks.startX))
            height: line.thickness + 8
            anchors.verticalCenter: parent.verticalCenter
            radius: height / 2
            color: root.activeColor
            opacity: Player.loopActive ? 0.3 : 0.7
        }
    }

    HoverHandler {
        id: hover
        cursorShape: root.enabled ? Qt.PointingHandCursor : Qt.ArrowCursor
    }

    // where a press would land and the line sung there, as SPlayer shows it:
    // a look ahead or back before seeking. it follows a drag the same way
    StyledToolTip {
        id: preview
        objectName: "seekPreview"
        readonly property real pointerX: scrub.editing && root.scrubPosition >= 0 && root.durationMs > 0
                                         ? root.scrubPosition / root.durationMs * root.width
                                         : hover.point.position.x
        readonly property real atMs: Math.max(0, Math.min(1, pointerX / Math.max(1, root.width))) * root.durationMs
        readonly property string lyric: visible && Player.lyricsSynchronized ? Player.lyricLineTextAt(Math.round(atMs)) : ""
        visible: root.showsPreview && root.enabled && (hover.hovered || scrub.editing)
        delay: 200
        timeout: -1
        width: Math.min(implicitWidth, 420)
        x: Math.round(Math.max(0, Math.min(root.width - width, pointerX - width / 2)))
        text: lyric.length > 0 ? Format.playbackTime(atMs) + "  ·  " + lyric : Format.playbackTime(atMs)
    }

    MouseArea {
        anchors.fill: parent
        enabled: root.enabled
        preventStealing: true

        function positionAt(x: real): real {
            return Math.max(0, Math.min(1, x / width)) * root.durationMs
        }

        onPressed: (mouse) => {
            scrub.begin(Player.currentSong.instanceId)
            root.scrubPosition = positionAt(mouse.x)
        }
        onPositionChanged: (mouse) => {
            if (scrub.acceptsChanges(Player.currentSong.instanceId)) {
                root.scrubPosition = positionAt(mouse.x)
            }
        }
        onReleased: {
            const target = scrub.finish(Player.currentSong.instanceId, root.scrubPosition)
            if (target >= 0) {
                Player.seek(Math.round(target))
            }
            root.scrubPosition = -1
        }
        onCanceled: {
            scrub.finish(0, -1)
            root.scrubPosition = -1
        }
    }
}
