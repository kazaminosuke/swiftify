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
import QtQuick.Templates as T
import Swiftify

// what each lyrics source has of the playing song, to choose from. the song
// can be looked for under another name, as a cover might have to be.
StyledDialog {
    id: root

    headline: qsTr("Look for Lyrics")
    symbol: "manage_search"
    preferredWidth: 600
    padding: 20

    readonly property bool allowed: Settings.externalLyricsEnabled && Settings.externalLyricsEnabledProviders.length > 0

    function search() {
        LyricsFinder.find(titleField.text, artistField.text)
    }

    onAboutToShow: {
        titleField.text = Player.currentSong.name
        artistField.text = Player.currentSong.artists
        search()
    }
    onClosed: LyricsFinder.clear()

    Connections {
        target: Player
        // the results were the last song's
        function onCurrentSongChanged() { root.close() }
    }

    Flow {
        width: parent.width
        visible: root.allowed
        spacing: 8

        readonly property real fieldWidth: width < 460 ? width : (width - searchButton.width - 2 * spacing) / 2

        OutlinedTextField {
            id: titleField
            objectName: "lyricsFinderTitle"
            width: parent.fieldWidth
            labelRises: true
            placeholder: qsTr("Title")
            onAccepted: root.search()
        }
        OutlinedTextField {
            id: artistField
            objectName: "lyricsFinderArtist"
            width: parent.fieldWidth
            labelRises: true
            placeholder: qsTr("Artist")
            onAccepted: root.search()
        }
        IconButton {
            id: searchButton
            objectName: "lyricsFinderSearch"
            size: titleField.height
            iconSize: 22
            variant: IconButton.Tonal
            symbol: "search"
            tooltip: qsTr("Search")
            enabled: !LyricsFinder.searching && titleField.text.trim().length > 0 && artistField.text.trim().length > 0
            onClicked: root.search()
        }
    }

    Item {
        width: parent.width
        height: Math.max(results.count > 0 && !LyricsFinder.searching ? 0 : 220, Math.min(results.contentHeight, (root.parent?.height ?? 800) - 320))

        Column {
            anchors.centerIn: parent
            Reveal.shown: LyricsFinder.searching
            spacing: 12
            LoadingSpinner { anchors.horizontalCenter: parent.horizontalCenter }
            StyledText {
                text: qsTr("Asking the sources…")
                color: Appearance.colors.onSurfaceVariant
            }
        }

        EmptyState {
            anchors.centerIn: parent
            Reveal.shown: !root.allowed || (LyricsFinder.searched && LyricsFinder.results.length === 0)
            symbol: root.allowed ? "search_off" : "travel_explore"
            title: root.allowed ? qsTr("Nothing Found") : qsTr("No Sources")
            description: root.allowed ? qsTr("Try the name of the song alone, or the artist who sang it first.")
                                      : qsTr("Lyrics sources are turned off.")
            actionText: root.allowed ? "" : qsTr("Lyrics Settings")
            onActionTriggered: {
                root.accept()
                UiState.openSettings("lyrics")
            }
        }

        ListView {
            id: results
            objectName: "lyricsFinderResults"
            anchors.fill: parent
            visible: !LyricsFinder.searching
            clip: true
            spacing: 4
            boundsBehavior: Flickable.StopAtBounds
            model: LyricsFinder.results
            T.ScrollBar.vertical: StyledScrollBar {}

            delegate: RippleButton {
                id: row

                required property var modelData
                required property int index

                readonly property string timing: {
                    switch (modelData.sync) {
                    case "word": return qsTr("Timed by the word")
                    case "line": return qsTr("Timed by the line")
                    default: return qsTr("Not timed")
                    }
                }
                readonly property string mark: {
                    switch (modelData.sync) {
                    case "word": return "match_word"
                    case "line": return "view_headline"
                    default: return "notes"
                    }
                }

                width: results.width
                implicitHeight: words.implicitHeight + 24
                bounce: false
                buttonRadius: Appearance.rounding.normal
                colBackground: Appearance.colors.layer1
                Accessible.name: qsTranslate("LyricsProvider", modelData.provider) + ", " + details.text
                Accessible.description: modelData.preview
                onClicked: {
                    if (LyricsFinder.use(index)) {
                        UiState.toastRequested(qsTr("These are now the lyrics of this song"))
                        root.accept()
                    }
                }

                contentItem: Item {
                    Column {
                        id: words
                        anchors.left: parent.left
                        anchors.right: mark.left
                        anchors.leftMargin: 16
                        anchors.rightMargin: 12
                        anchors.verticalCenter: parent.verticalCenter
                        spacing: 2

                        StyledText {
                            width: parent.width
                            text: qsTranslate("LyricsProvider", row.modelData.provider)
                            elide: Text.ElideRight
                            font.weight: Font.Medium
                            color: Appearance.colors.onSurface
                        }
                        StyledText {
                            id: details
                            width: parent.width
                            text: Format.joined([row.timing,
                                                 row.modelData.original ? qsTr("Of the original song") : "",
                                                 row.modelData.different ? qsTr("Words unlike those shown now") : ""], " · ")
                            elide: Text.ElideRight
                            font.pixelSize: Appearance.fontSize.smaller
                            color: row.modelData.different ? Appearance.colors.error : Appearance.colors.primary
                        }
                        StyledText {
                            width: parent.width
                            topPadding: 4
                            text: row.modelData.preview
                            maximumLineCount: 3
                            elide: Text.ElideRight
                            font.pixelSize: Appearance.fontSize.smallie
                            color: Appearance.colors.onSurfaceVariant
                        }
                    }
                    MaterialSymbol {
                        id: mark
                        anchors.right: parent.right
                        anchors.rightMargin: 16
                        anchors.verticalCenter: parent.verticalCenter
                        text: row.mark
                        iconSize: 22
                        color: Appearance.colors.onSurfaceVariant
                    }
                }
            }
        }
    }

    StyledText {
        width: parent.width
        visible: LyricsFinder.searched && LyricsFinder.unreachable.length > 0
        text: qsTr("No answer from %1.").arg(LyricsFinder.unreachable.map(name => qsTranslate("LyricsProvider", name)).join(", "))
        wrapMode: Text.Wrap
        font.pixelSize: Appearance.fontSize.smaller
        color: Appearance.colors.outline
    }

    buttons: [
        TextButton {
            variant: TextButton.Text
            text: qsTr("Cancel")
            onClicked: root.close()
        }
    ]
}
