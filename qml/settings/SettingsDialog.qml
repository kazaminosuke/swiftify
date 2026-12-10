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
import QtQuick.Templates as T
import Swiftify

// settings, as a sheet over the window rather than a window of its own: the
// pages down the left, the chosen one beside them, and a search through them
// all. in a narrow window the pages shrink to their symbols. escape, a click
// outside, or the close button put it away.
T.Popup {
    id: root

    property string page: UiState.settingsPage
    readonly property bool narrow: width < 700
    readonly property string query: search.text.trim()
    property var results: []

    /// a page, and a row on it, pointed out
    function reveal(name: string, row: Item) {
        page = name
        search.text = ""
        Qt.callLater(() => {
            if (!row || !row.visible) {
                return
            }
            const top = row.mapToItem(pages, 0, 0).y
            scroller.contentY = Math.max(0, Math.min(scroller.contentHeight - scroller.height, top - scroller.height * 0.3))
            const found = row as SettingRow
            if (found) {
                found.flash()
            }
        })
    }

    parent: T.Overlay.overlay
    anchors.centerIn: parent
    width: Math.min(960, parent ? parent.width - 48 : 960)
    height: Math.min(720, parent ? parent.height - 48 : 720)
    modal: true
    focus: true
    closePolicy: T.Popup.CloseOnEscape | T.Popup.CloseOnPressOutside
    padding: 0
    // drawn in the window: no window, render thread or buffers of its own
    popupType: T.Popup.Item

    onPageChanged: UiState.settingsPage = page
    onQueryChanged: {
        results = pages.find(query)
        scroller.contentY = 0
    }

    Connections {
        target: UiState
        function onPanelRequested(panel: string) { root.close() }
    }

    enter: Transition {
        NumberAnimation { property: "opacity"; from: 0; to: 1; duration: Appearance.duration(150) }
        NumberAnimation { property: "scale"; from: 0.94; to: 1; duration: Appearance.motion(380); easing.type: Easing.BezierSpline; easing.bezierCurve: Appearance.curves.expressiveFastSpatial }
    }
    exit: Transition {
        NumberAnimation { property: "opacity"; to: 0; duration: Appearance.duration(120) }
        NumberAnimation { property: "scale"; to: 0.97; duration: Appearance.duration(120) }
    }

    T.Overlay.modal: Rectangle {
        color: Appearance.colors.scrimOverlay
    }

    background: Rectangle {
        radius: Appearance.rounding.veryLarge
        color: Appearance.colors.layer0
        border.width: 1
        border.color: Appearance.colors.layer0Border
    }

    contentItem: Item {
        // the window's own close shortcut puts the settings away first
        Shortcut {
            sequences: [StandardKey.Close]
            enabled: root.opened
            onActivated: root.close()
        }
        Shortcut {
            sequences: [StandardKey.Find]
            enabled: root.opened
            onActivated: search.focusField()
        }

        // a short window can't fit every page, so the list scrolls
        Flickable {
            id: railScroller
            objectName: "settingsRail"
            x: 16
            y: 16
            width: root.narrow ? 56 : 216
            height: parent.height - 32
            contentHeight: rail.implicitHeight
            boundsBehavior: Flickable.StopAtBounds
            interactive: contentHeight > height
            clip: true

            ScrollBar.vertical: StyledScrollBar {}

            Column {
                id: rail
                width: railScroller.width
                spacing: 4

                TitleText {
                    width: parent.width
                    height: 44
                    visible: !root.narrow
                    leftPadding: 16
                    text: qsTr("Settings")
                    level: "title"
                }

                Repeater {
                    model: pages.pages

                    delegate: NavigationItem {
                        required property var modelData

                        objectName: "settingsPage_" + modelData.name
                        width: rail.width
                        implicitHeight: 48
                        compact: root.narrow
                        text: modelData.title
                        symbol: modelData.symbol
                        iconShape: modelData.shape
                        selected: root.query.length === 0 && root.page === modelData.name
                        onClicked: {
                            search.text = ""
                            root.page = modelData.name
                        }
                    }
                }
            }
        }

        // what page this is, and the search through all of them
        Item {
            id: header
            anchors.left: railScroller.right
            anchors.leftMargin: 24
            anchors.right: parent.right
            anchors.rightMargin: 16
            y: 16
            height: 44

            TitleText {
                anchors.left: parent.left
                anchors.right: search.left
                anchors.rightMargin: 12
                anchors.verticalCenter: parent.verticalCenter
                text: root.query.length > 0 ? qsTr("Search Results") : pages.current.title
                elide: Text.ElideRight
            }
            SearchField {
                id: search
                objectName: "settingsSearch"
                anchors.right: close.left
                anchors.rightMargin: 8
                anchors.verticalCenter: parent.verticalCenter
                width: Math.min(260, header.width * 0.5)
                placeholder: qsTr("Search settings")
                onAccepted: {
                    if (root.results.length > 0) {
                        root.reveal(root.results[0].page, root.results[0].item)
                    }
                }
            }
            IconButton {
                id: close
                anchors.right: parent.right
                anchors.verticalCenter: parent.verticalCenter
                symbol: "close"
                tooltip: qsTr("Close")
                onClicked: root.close()
            }
        }

        Flickable {
            id: scroller
            objectName: "settingsScroller"
            anchors.left: header.left
            anchors.right: parent.right
            anchors.top: header.bottom
            anchors.topMargin: 12
            anchors.bottom: parent.bottom
            anchors.bottomMargin: 1
            contentHeight: (root.query.length > 0 ? found.implicitHeight : pages.implicitHeight) + 32
            boundsBehavior: Flickable.StopAtBounds
            clip: true

            ScrollBar.vertical: StyledScrollBar {}

            SettingsPages {
                id: pages
                width: scroller.width - 24
                visible: root.query.length === 0
                page: root.page

                // a page arrives from a little below, as end4's pages do
                onPageChanged: {
                    scroller.contentY = 0
                    if (!Appearance.performanceMode) {
                        arrive.restart()
                    }
                }

                ParallelAnimation {
                    id: arrive
                    NumberAnimation { target: pages; property: "opacity"; from: 0; to: 1; duration: 220; easing.type: Easing.OutCubic }
                    NumberAnimation { target: pages; property: "y"; from: 16; to: 0; duration: Appearance.motion(380); easing.type: Easing.BezierSpline; easing.bezierCurve: Appearance.curves.emphasizedDecel }
                }
            }

            Column {
                id: found
                objectName: "settingsResults"
                width: scroller.width - 24
                visible: root.query.length > 0
                spacing: 8

                SettingsGroup {
                    width: parent.width

                    Repeater {
                        model: root.results

                        delegate: SettingRow {
                            required property var modelData

                            text: modelData.title
                            note: modelData.place
                            symbol: modelData.symbol
                            interactive: true
                            onClicked: root.reveal(modelData.page, modelData.item)
                        }
                    }
                }
                StyledText {
                    width: parent.width
                    visible: root.results.length === 0
                    topPadding: 32
                    horizontalAlignment: Text.AlignHCenter
                    wrapMode: Text.Wrap
                    text: qsTr("No settings match “%1”.").arg(root.query)
                    color: Appearance.colors.onSurfaceVariant
                }
            }
        }

        // the page slides under the header and the sheet's foot
        Rectangle {
            anchors.left: scroller.left
            anchors.right: scroller.right
            anchors.rightMargin: 16
            anchors.top: scroller.top
            height: 16
            visible: scroller.contentY > 0
            gradient: Gradient {
                GradientStop { position: 0; color: Appearance.colors.layer0 }
                GradientStop { position: 1; color: Qt.alpha(Appearance.colors.layer0, 0) }
            }
        }
    }
}
