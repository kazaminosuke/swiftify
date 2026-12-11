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

// playlists that fill themselves, ready to be made with a press
Flow {
    id: root

    readonly property list<var> templates: [
        { symbol: "local_fire_department",
          shape: "softBurst", name: qsTr("On Repeat"),
          about: qsTr("What you've played most these 30 days"),
          rules: [{ field: "recentPlays", op: "atLeast", value: 2 }], sort: "recentPlays", limit: 50 },
        { symbol: "history",
          shape: "cookie9", name: qsTr("Forgotten Favourites"),
          about: qsTr("Played often, but not in two months"),
          rules: [{ field: "plays", op: "atLeast", value: 5 }, { field: "lastPlayed", op: "before", value: 60 }],
          sort: "plays", limit: 50 },
        { symbol: "explore",
          shape: "clover4", name: qsTr("New Discoveries"),
          about: qsTr("First heard in the last two weeks"),
          rules: [{ field: "firstPlayed", op: "within", value: 14 }], sort: "added", limit: 100 },
        { symbol: "favorite",
          shape: "heart", name: qsTr("All-Time Top 100"),
          about: qsTr("The hundred songs you've played most"),
          rules: [{ field: "plays", op: "atLeast", value: 1 }], sort: "plays", limit: 100 },
        { symbol: "directions_run",
          shape: "sunny", name: qsTr("Up-Tempo"),
          about: qsTr("Songs of 120 to 180 beats a minute"),
          rules: [{ field: "tempo", op: "atLeast", value: 120 }, { field: "tempo", op: "atMost", value: 180 }],
          sort: "random", limit: 50 },
        { symbol: "folder_open",
          shape: "puffy", name: qsTr("Unheard Files"),
          about: qsTr("Music files you haven't played yet"),
          rules: [{ field: "source", op: "is", value: "file" }, { field: "plays", op: "atMost", value: 0 }],
          sort: "random", limit: 50 }
    ]

    /// as many side by side as there is room for
    readonly property int columns: Math.max(1, Math.floor((width + spacing) / (260 + spacing)))

    spacing: 12

    Repeater {
        model: root.templates

        RippleButton {
            id: card

            required property var modelData

            objectName: "smartTemplate"
            width: Math.floor((root.width - (root.columns - 1) * root.spacing) / root.columns)
            height: 72
            padding: 0
            buttonRadius: Appearance.rounding.large
            colBackground: Appearance.colors.surfaceContainer
            colBackgroundHover: Appearance.colors.surfaceContainerHigh
            Accessible.name: Format.joined([modelData.name, modelData.about], ", ")
            onClicked: {
                const id = SmartPlaylists.save("", Object.assign({ match: "all" }, modelData))
                if (id.length > 0) {
                    Library.selectPlaylistById(id)
                }
            }

            contentItem: Item {
                ShapeIcon {
                    id: icon
                    x: 14
                    anchors.verticalCenter: parent.verticalCenter
                    size: 40
                    iconSize: 20
                    shape: card.modelData.shape
                    symbol: card.modelData.symbol
                    hovered: card.hovered
                }
                Column {
                    anchors.left: icon.right
                    anchors.leftMargin: 14
                    anchors.right: parent.right
                    anchors.rightMargin: 14
                    anchors.verticalCenter: parent.verticalCenter
                    spacing: 2

                    StyledText {
                        width: parent.width
                        text: card.modelData.name
                        elide: Text.ElideRight
                        font.weight: Font.DemiBold
                    }
                    StyledText {
                        width: parent.width
                        text: card.modelData.about
                        elide: Text.ElideRight
                        font.pixelSize: Appearance.fontSize.smaller
                        color: Appearance.colors.onSurfaceVariant
                    }
                }
            }
        }
    }
}
