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
import QtQuick.Effects
import Swiftify

// a line of lyrics: what is sung, the backing vocal under it, how it reads
// and what it means, or the dots of a rest. the line being sung is bright and
// at its full size, and the others fade the further they are from it. in the
// immersive player (grand) it is larger, and glows on a scalloped pill.
// a click seeks to it.
Item {
    id: line

    required property int index
    required property string words
    required property int startTimeMs
    required property int endTimeMs
    required property bool hasWordTimings
    required property string background
    required property bool hasBackgroundTimings
    required property bool alternate
    required property bool rest
    required property string translation
    required property string romaji
    required property var ruby

    property bool grand: false
    property real textScale: 1
    /// out of sight: nothing is worth animating
    property bool suspended: false
    property color ink: Appearance.colors.onSurface
    property color glow: "transparent"

    readonly property LyricsList list: ListView.view as LyricsList
    readonly property bool active: !Player.lyricsSynchronized
        || (index >= Player.firstSungLyric && index <= Player.lastSungLyric)
    readonly property bool inViewport: list !== null && !suspended
        && y + height >= list.contentY && y <= list.contentY + list.height
    readonly property real textSize: Math.round((grand ? 30 : 22) * textScale * Settings.lyricsTextScale)
    readonly property real inset: grand ? 24 : 0
    readonly property real padding: grand ? 22 : 0
    /// how bright it is beside the line being sung; lines being browsed are for reading
    readonly property real presence: {
        if (active) return 1
        if (list && list.manualBrowsing) return 0.66
        const away = Math.abs(index - Player.activeLyricIndex)
        return Player.activeLyricIndex < 0 || away > 2 ? (grand ? 0.26 : 0.34) : away === 2 ? (grand ? 0.32 : 0.4) : (grand ? 0.42 : 0.5)
    }
    property bool highlighted: false
    property real glowStrength: active ? 1 : 0

    Behavior on glowStrength {
        NumberAnimation { duration: Appearance.duration(320); easing.type: Easing.InOutQuad }
    }

    component Fade: NumberAnimation { duration: Appearance.duration(300); easing.type: Easing.InOutQuad }

    width: list ? Math.max(0, list.width - list.leftMargin - list.rightMargin) : 0
    height: 2 * padding + (rest ? dots.implicitHeight : label.implicitHeight)
            + (backing.visible ? backing.implicitHeight + 3 : 0)
            + (notes.visible ? notes.implicitHeight + 5 : 0)

    property real lag: 0
    transform: Translate { y: line.lag }

    Connections {
        target: line.list
        function onStepped(delta: real) {
            line.lag += delta
            settle.restart()
        }
    }
    SequentialAnimation {
        id: settle
        // a gentle ripple: a short stagger and a small overshoot
        PauseAnimation { duration: Math.min(Math.abs(line.index - Player.activeLyricIndex), 8) * 16 }
        NumberAnimation { target: line; property: "lag"; to: 0; duration: 560; easing.type: Easing.OutBack; easing.overshoot: 0.6 }
    }

    // the sung line swells on a spring, or with reduced motion on the plain
    // ease out the column scrolls with
    readonly property real restingScale: grand ? 0.96 : 0.9
    property real springing: active ? 1 : restingScale
    property real eased: active ? 1 : restingScale
    scale: Appearance.reduceMotion ? eased : springing
    // a duet's other singer answers from the far side
    transformOrigin: alternate ? Item.Right : Item.Left

    Behavior on springing {
        enabled: !line.suspended && !Appearance.reduceMotion
        Bounce {}
    }
    Behavior on eased {
        enabled: !line.suspended && Appearance.reduceMotion && !Appearance.performanceMode
        NumberAnimation { duration: 420; easing.type: Easing.OutCubic }
    }

    // the sung line sits on a scalloped pill
    Loader {
        active: line.grand
        width: line.rest ? Math.min(parent.width, dots.implicitWidth + 2 * line.inset + 12) : parent.width
        height: parent.height
        sourceComponent: WavyPill {
            objectName: "lyricHighlight"
            cornerRadius: Math.min(32, height / 2)
            color: Qt.rgba(1, 1, 1, line.active && Player.lyricsSynchronized ? 0.07 : 0)

            Behavior on color {
                ColorAnimation { duration: Appearance.duration(320); easing.type: Easing.InOutQuad }
            }
        }
    }

    Rectangle {
        anchors.fill: parent
        anchors.margins: line.grand ? 0 : -8
        radius: line.grand ? 20 : 12
        color: Qt.alpha(line.ink, line.highlighted ? 0.13 : pointer.containsMouse && Player.lyricsSynchronized ? 0.05 : 0)

        Behavior on color {
            ColorAnimation { duration: Appearance.duration(180); easing.type: Easing.OutQuad }
        }
    }

    LyricRest {
        id: dots
        objectName: "lyricRest"
        visible: line.rest
        x: line.inset + (line.grand ? 6 : 1)
        y: line.padding
        size: line.grand ? 13 : 10
        active: line.rest && line.active
        watched: line.inViewport
        startMs: line.startTimeMs
        endMs: line.endTimeMs
        color: line.ink
        opacity: line.presence

        Behavior on opacity {
            enabled: !line.suspended
            Fade {}
        }
    }

    LyricText {
        id: label
        objectName: "lyricText"
        visible: !line.rest
        x: line.inset
        y: line.padding
        width: Math.max(0, parent.width - 2 * line.inset)
        horizontalAlignment: line.alternate ? Qt.AlignRight : Qt.AlignLeft
        text: line.words
        model: wordHighlight ? Player.lyrics : null
        timedRow: Settings.smoothLyrics && Player.lyricsSynchronized && line.active && line.hasWordTimings
                  ? line.index : -1
        inViewport: wordHighlight && line.inViewport
        upcomingColor: Qt.alpha(line.ink, 0.44)
        font.pixelSize: line.textSize
        ruby: LyricsTools.reading === LyricsTools.Furigana ? line.ruby : []
        color: line.ink
        opacity: line.presence

        Behavior on opacity {
            enabled: !line.suspended
            Fade {}
        }

        layer.enabled: line.grand && Player.lyricsSynchronized && line.glowStrength > 0.01
        layer.effect: MultiEffect {
            shadowEnabled: true
            shadowColor: line.glow
            shadowOpacity: line.glowStrength
            shadowBlur: 1
            blurMax: 24
            shadowHorizontalOffset: 0
            shadowVerticalOffset: 0
        }
    }

    // the backing vocal, smaller beneath the lead and swept on its own timing
    LyricText {
        id: backing
        objectName: "lyricBackground"
        visible: !line.rest && line.background.length > 0
        x: label.x
        y: label.y + label.implicitHeight + 3
        width: label.width
        horizontalAlignment: label.horizontalAlignment
        text: line.background
        model: wordHighlight ? Player.lyrics : null
        background: true
        timedRow: Settings.smoothLyrics && Player.lyricsSynchronized && line.active
                  && line.hasBackgroundTimings ? line.index : -1
        inViewport: wordHighlight && line.inViewport
        upcomingColor: label.upcomingColor
        font.pixelSize: Math.round(line.textSize * 0.7)
        font.weight: Font.DemiBold
        color: line.ink
        opacity: line.presence * 0.8

        Behavior on opacity {
            enabled: !line.suspended
            Fade {}
        }
    }

    LyricNotes {
        id: notes
        visible: !line.rest && any
        x: label.x
        y: parent.height - line.padding - height
        width: label.width
        romaji: LyricsTools.reading === LyricsTools.Romaji ? line.romaji : ""
        translation: line.translation
        alignment: label.horizontalAlignment
        size: Math.round(line.textSize * 0.62)
        color: line.ink
        opacity: line.presence * 0.78

        Behavior on opacity {
            enabled: !line.suspended
            Fade {}
        }
    }

    Timer {
        id: flash
        interval: 80
        onTriggered: line.highlighted = false
    }

    MouseArea {
        id: pointer
        anchors.fill: parent
        hoverEnabled: true
        cursorShape: Player.lyricsSynchronized ? Qt.PointingHandCursor : Qt.ArrowCursor
        acceptedButtons: (Player.lyricsSynchronized ? Qt.LeftButton : Qt.NoButton)
                         | (Player.canAttachLyrics ? Qt.RightButton : Qt.NoButton)
        onClicked: (mouse) => {
            if (mouse.button === Qt.RightButton) {
                line.list.openMenu(line, mouse.x, mouse.y)
                return
            }
            line.highlighted = true
            flash.restart()
            line.list.seekToLine(line.index)
        }
    }
}
