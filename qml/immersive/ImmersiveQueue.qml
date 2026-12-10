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

// Playing Next in the immersive player (FullscreenQueue): the playing song,
// then the rest. when the queue steps on, the rows follow one after another
// (StaggeredListMotion): each starts a little later than the one above, up to
// the twelfth, so the column arrives as a wave rather than a block.
Item {
    id: root

    property MaterialScheme scheme: PlayerStyle.darkScheme

    // StaggeredListMotion's numbers
    readonly property int settleMs: 420
    readonly property int stepMs: 30
    readonly property int depth: 12

    EmptyState {
        anchors.horizontalCenter: parent.horizontalCenter
        y: 80
        Reveal.shown: !Player.hasSong && Player.upNext.count === 0
        scheme: root.scheme
        symbol: "queue_music"
        title: qsTr("Queue Empty")
        description: UiState.catchphrase
    }

    ListView {
        id: list
        anchors.fill: parent
        Reveal.shown: Player.hasSong || Player.upNext.count > 0
        model: Player.upNext
        spacing: 10
        topMargin: 30
        bottomMargin: 30
        leftMargin: 8
        rightMargin: 8
        boundsBehavior: Flickable.StopAtBounds
        // the fade hides lines scrolled past the edge, the clip keeps them
        // from taking clicks meant for the top bar
        clip: true

        layer.enabled: true
        layer.textureSize: Qt.size(Math.ceil(width * (Settings.zoom > 0 ? Settings.zoom : 1) * (Screen.devicePixelRatio > 0 ? Screen.devicePixelRatio : 1)),
                                   Math.ceil(height * (Settings.zoom > 0 ? Settings.zoom : 1) * (Screen.devicePixelRatio > 0 ? Screen.devicePixelRatio : 1)))
        layer.smooth: true
        layer.effect: ShaderEffect {
            property variant source
            property point edges: Qt.point(0.08, 0.08)
            fragmentShader: "qrc:/shaders/edge_fade.frag.qsb"
        }

        header: Item {
            width: list.width - list.leftMargin - list.rightMargin
            height: Player.hasSong ? current.implicitHeight + list.spacing : 0

            ImmersiveQueueRow {
                id: current
                width: parent.width
                Reveal.shown: Player.hasSong
                song: Player.currentSong
                current: true
                scheme: root.scheme
            }
        }

        delegate: ImmersiveQueueRow {
            id: row
            required property int index
            objectName: "immersiveQueueRow_" + index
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
                    const pastHalf = after || local > targetItem.height / 2
                    dropMarker.to = pastHalf ? target + 1 : target
                    dropMarker.y = targetItem.mapToItem(list, 0, pastHalf ? targetItem.height : 0).y
                }
            }
        }

        Rectangle {
            id: dropMarker
            objectName: "immersiveQueueDropMarker"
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

        displaced: Transition {
            enabled: !Appearance.performanceMode
            SequentialAnimation {
                PauseAnimation { duration: Math.min(Math.max(ViewTransition.index, 0), root.depth) * root.stepMs }
                NumberAnimation {
                    property: "y"
                    duration: root.settleMs
                    easing.type: Easing.BezierSpline
                    easing.bezierCurve: Appearance.curves.expressiveDefaultSpatial
                }
            }
        }
        add: Transition {
            enabled: !Appearance.performanceMode
            SequentialAnimation {
                PauseAnimation { duration: Math.min(Math.max(ViewTransition.index, 0), root.depth) * root.stepMs }
                NumberAnimation { property: "opacity"; from: 0; to: 1; duration: root.settleMs; easing.type: Easing.OutCubic }
            }
        }
        remove: Transition {
            enabled: !Appearance.performanceMode
            NumberAnimation { property: "opacity"; to: 0; duration: 180; easing.type: Easing.OutCubic }
        }
    }
}
