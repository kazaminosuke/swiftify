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

// Playing Next (QueuePanel): the current song, then what follows. clicking a
// row jumps to it.
Item {
    id: root

    property MaterialScheme scheme: Appearance.colors
    /// what is left of the current song, then everything after it, to the minute
    readonly property real remainingMs: Player.upNext.totalDurationMs
        + (Player.hasSong ? Math.max(0, (Player.durationMs > 0 ? Player.durationMs : Player.currentSong.durationMs) - Player.positionMs) : 0)
    readonly property int remainingMinutes: Math.ceil(remainingMs / 60000)
    readonly property string queueSummary: {
        if (Player.upNext.count === 0) return ""
        const parts = [Format.songCount(Player.upNext.count), Format.totalDuration(remainingMinutes * 60000)]
        // a paused queue has no end to name
        if (Player.playing && remainingMinutes > 0) {
            const end = new Date(Date.now() + remainingMinutes * 60000)
            parts.push(qsTr("ends at %1").arg(end.toLocaleTimeString(Format.locale, Locale.ShortFormat)))
        }
        return Format.joined(parts, "  ·  ")
    }

    StyledText {
        id: header
        x: 18
        y: 16
        text: qsTr("Playing Next")
        font.pixelSize: Appearance.fontSize.normal
        font.weight: Font.DemiBold
        color: root.scheme.onSurfaceVariant
    }

    ListView {
        id: list
        objectName: "queueList"
        anchors.fill: parent
        anchors.topMargin: header.y + header.height + 10
        leftMargin: 12
        rightMargin: 12
        bottomMargin: 20
        clip: true
        model: Player.upNext
        spacing: 2
        boundsBehavior: Flickable.StopAtBounds
        reuseItems: true
        ScrollBar.vertical: StyledScrollBar {}

        header: Column {
            width: list.width - list.leftMargin - list.rightMargin
            spacing: 8

            StyledText {
                Reveal.shown: Player.hasSong
                leftPadding: 6
                text: qsTr("Now Playing")
                font.pixelSize: Appearance.fontSize.smaller
                font.weight: Font.Bold
                color: root.scheme.onSurfaceVariant
            }
            QueueRow {
                width: parent.width
                Reveal.shown: Player.hasSong
                song: Player.currentSong
                current: true
                scheme: root.scheme
            }
            Item {
                width: parent.width
                implicitHeight: upNextLabel.implicitHeight
                Reveal.shown: Player.upNext.count > 0

                StyledText {
                    id: upNextLabel
                    leftPadding: 6
                    topPadding: 8
                    bottomPadding: 2
                    text: qsTr("Up Next")
                    font.pixelSize: Appearance.fontSize.smaller
                    font.weight: Font.Bold
                    color: root.scheme.onSurfaceVariant
                }
                // how long the queue runs, and when it ends while playing
                // (RiMusic's queue total time)
                StyledText {
                    objectName: "queueSummary"
                    anchors.left: upNextLabel.right
                    anchors.leftMargin: 12
                    anchors.right: parent.right
                    anchors.rightMargin: 6
                    anchors.baseline: upNextLabel.baseline
                    horizontalAlignment: Text.AlignRight
                    elide: Text.ElideRight
                    text: root.queueSummary
                    font.pixelSize: Appearance.fontSize.smaller
                    color: root.scheme.onSurfaceVariant
                }
            }
        }

        delegate: QueueRow {
            id: row
            required property int index
            objectName: "queueRow_" + index
            width: list.width - list.leftMargin - list.rightMargin
            song: Player.upNext.at(index)
            scheme: root.scheme
            opacity: dropMarker.from === index ? 0.55 : 1.0
            onClicked: Player.playFromQueue(song)

            DragHandler {
                enabled: Player.upNext.count > 1
                target: null
                yAxis.enabled: true
                xAxis.enabled: false
                dragThreshold: 6
                onActiveChanged: {
                    if (active) {
                        dropMarker.from = row.index
                        dropMarker.fromSong = row.song
                        dropMarker.to = row.index
                        dropMarker.y = row.mapToItem(list, 0, 0).y
                    } else if (dropMarker.from >= 0) {
                        const from = dropMarker.from
                        const to = dropMarker.to
                        const moving = dropMarker.fromSong
                        dropMarker.from = -1
                        dropMarker.to = -1
                        if (to >= 0 && to !== from && to !== from + 1) {
                            const targetIndex = to > from ? to - 1 : to
                            Player.moveQueuedSongTo(moving, targetIndex)
                        }
                    }
                }
                onCentroidChanged: {
                    if (!active) return
                    const point = row.mapToItem(list.contentItem, centroid.position.x, centroid.position.y)
                    const count = Player.upNext.count
                    if (count <= 0) return
                    let target = list.indexAt(list.contentItem.width / 2, point.y)
                    let after = false
                    if (target < 0) {
                        const firstItem = list.itemAtIndex(0)
                        const lastItem = list.itemAtIndex(count - 1)
                        if (firstItem && point.y < firstItem.y) {
                            target = 0
                            after = false
                        } else if (lastItem && point.y > lastItem.y + lastItem.height) {
                            target = count - 1
                            after = true
                        } else {
                            return
                        }
                    }
                    const targetItem = list.itemAtIndex(target)
                    if (!targetItem) return
                    const local = point.y - targetItem.y
                    if (target >= 0 && targetItem) {
                        const pastHalf = after || local > targetItem.height / 2
                        dropMarker.to = pastHalf ? target + 1 : target
                        dropMarker.y = targetItem.mapToItem(list, 0, pastHalf ? targetItem.height : 0).y
                    }
                }
            }
        }

        Rectangle {
            id: dropMarker
            objectName: "queueDropMarker"
            property int from: -1
            property song fromSong
            property int to: -1

            x: list.leftMargin
            width: list.width - list.leftMargin - list.rightMargin
            height: 2
            radius: 1
            color: root.scheme.primary
            visible: from >= 0 && to >= 0
            z: 10
        }
    }

    EmptyState {
        anchors.centerIn: parent
        anchors.verticalCenterOffset: 40
        width: parent.width - 32
        Reveal.shown: Player.upNext.count === 0
        symbol: "queue_music"
        title: qsTr("Queue Empty")
        description: UiState.catchphrase
    }
}
