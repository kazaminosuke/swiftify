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
import QtQuick.Dialogs
import Swiftify

// everything about the playing song's lyrics in one place: what is shown
// with them, when they come, how they are spelled, and the file they come
// from. what takes a while goes on beside the lyrics themselves (LyricsDock).
StyledDialog {
    id: root

    headline: qsTr("Lyrics Tools")
    symbol: "lyrics"
    preferredWidth: 560
    padding: 20

    onOpened: LyricsTools.checkSpelling()

    /// what a press on the model's name or the note beneath offers instead of
    /// a tool whose model isn't here
    function needs(model: AiModel): string {
        return qsTr("Needs a model, %1 (%2).").arg(model.name).arg(Format.fileSize(model.size))
    }

    Flickable {
        id: scroll
        width: parent.width
        height: Math.min(contentHeight, (root.parent?.height ?? 800) - 220)
        contentHeight: sections.implicitHeight
        boundsBehavior: Flickable.StopAtBounds
        clip: true

        Column {
            id: sections
            width: scroll.width
            spacing: 18

            ContentSection {
                available: LyricsTools.available && LyricsTools.hasLyrics
                title: qsTr("Display")
                symbol: "translate"

                ConfigSwitch {
                    objectName: "lyricsTranslationSwitch"
                    available: AiModels.translator !== null
                    text: qsTr("Show a translation")
                    note: LyricsTools.alreadyTranslated ? qsTr("These lyrics are in that language already.")
                                                        : qsTr("Each song is translated when its lyrics are shown.")
                    checked: LyricsTools.translation
                    onToggledTo: (checked) => LyricsTools.translation = checked
                }
                SettingRow {
                    available: AiModels.translator === null
                    text: qsTr("Show a translation")
                    note: root.needs(AiModels.translation[0])

                    control: ModelAction { model: AiModels.translation[0] }
                }
                TranslationLanguageRow {
                    available: AiModels.translator !== null && LyricsTools.translation
                }
                ConfigSelection {
                    objectName: "lyricsReading"
                    available: LyricsTools.japanese
                    text: qsTr("Readings")
                    currentIndex: LyricsTools.reading
                    segments: [
                        Segment { text: qsTr("Off") },
                        Segment { text: qsTr("Furigana") },
                        Segment { text: qsTr("Romaji") }
                    ]
                    onActivated: (index) => LyricsTools.reading = index
                }
            }

            ContentSection {
                available: LyricsTools.hasLyrics
                title: qsTr("Timing")
                symbol: "timer"

                SettingRow {
                    available: Player.lyricsSynchronized
                    text: qsTr("Timing of this song")

                    control: [
                        IconButton {
                            anchors.verticalCenter: parent?.verticalCenter
                            size: 36
                            symbol: "remove"
                            iconSize: 20
                            tooltip: qsTr("Show lyrics earlier")
                            autoRepeat: true
                            onClicked: Player.lyricsDelayMs -= 100
                        },
                        StyledText {
                            anchors.verticalCenter: parent?.verticalCenter
                            width: 56
                            horizontalAlignment: Text.AlignHCenter
                            text: (Player.lyricsDelayMs > 0 ? "+" : Player.lyricsDelayMs < 0 ? "−" : "")
                                  + (Math.abs(Player.lyricsDelayMs) / 1000).toFixed(1) + qsTr(" s")
                            font.features: { "tnum": 1 }
                        },
                        IconButton {
                            anchors.verticalCenter: parent?.verticalCenter
                            size: 36
                            iconSize: 20
                            symbol: "add"
                            tooltip: qsTr("Show lyrics later")
                            autoRepeat: true
                            onClicked: Player.lyricsDelayMs += 100
                        },
                        IconButton {
                            anchors.verticalCenter: parent?.verticalCenter
                            visible: Player.lyricsDelayMs !== 0
                            size: 36
                            iconSize: 20
                            symbol: "restart_alt"
                            tooltip: qsTr("Reset")
                            onClicked: Player.lyricsDelayMs = 0
                        }
                    ]
                }
                SettingRow {
                    available: LyricsTools.canTime
                    text: Player.lyricsSynchronized ? qsTr("Correct the timing by AI") : qsTr("Time the lyrics by AI")
                    note: LyricsTools.ear.state !== AiModel.Ready ? root.needs(LyricsTools.ear)
                        : Player.lyricsSynchronized
                          ? qsTr("Listens to the song, and moves lines that come early or late. What it cannot make out stays as it is.")
                          : qsTr("Listens to the song, and sets each word to where it is sung.")

                    control: [
                        ModelAction {
                            anchors.verticalCenter: parent?.verticalCenter
                            visible: LyricsTools.ear.state !== AiModel.Ready
                            model: LyricsTools.ear
                        },
                        TextButton {
                            objectName: "timeLyricsButton"
                            variant: TextButton.Tonal
                            anchors.verticalCenter: parent?.verticalCenter
                            visible: LyricsTools.ear.state === AiModel.Ready
                            text: qsTr("Start")
                            enabled: LyricsTools.job !== LyricsTools.Timing
                            onClicked: {
                                LyricsTools.timeLyrics()
                                root.accept()
                            }
                        }
                    ]
                }
                SettingRow {
                    available: LyricsTools.canTime && Player.lyricsSynchronized && LyricsTools.ear.state === AiModel.Ready
                    text: qsTr("Time from scratch by AI")
                    note: qsTr("For lyrics timed to another version of the song. Their own times are not used.")

                    control: TextButton {
                        objectName: "timeAnewButton"
                        variant: TextButton.Tonal
                        text: qsTr("Start")
                        enabled: LyricsTools.job !== LyricsTools.Timing
                        onClicked: {
                            LyricsTools.timeAnew()
                            root.accept()
                        }
                    }
                }
                SettingRow {
                    available: LyricsTools.canUndo
                    text: qsTr("Undo the last change")
                    symbol: "undo"
                    interactive: true
                    onClicked: LyricsTools.undo()
                }
            }

            ContentSection {
                available: LyricsTools.corrections.length > 0 && !LyricsTools.previewing
                title: qsTr("Spelling")
                symbol: "spellcheck"

                SettingRow {
                    text: qsTr("Chinese forms of kanji in %n lines", "", LyricsTools.correctionCount)

                    control: TextButton {
                        objectName: "applyCorrections"
                        variant: TextButton.Tonal
                        text: qsTr("Correct")
                        onClicked: LyricsTools.applyCorrections()
                    }

                    Repeater {
                        model: LyricsTools.corrections.slice(0, 5)

                        Column {
                            id: change
                            required property var modelData
                            width: parent.width

                            /// with the letters that differ from `other` in colour
                            function marked(text: string, other: string, colour: color): string {
                                let out = ""
                                for (let index = 0; index < text.length; ++index) {
                                    const letter = text[index].replace(/&/g, "&amp;").replace(/</g, "&lt;")
                                    out += text[index] === other[index] ? letter : "<b><font color=\"" + colour + "\">" + letter + "</font></b>"
                                }
                                return out
                            }

                            StyledText {
                                width: parent.width
                                textFormat: Text.StyledText
                                text: change.marked(change.modelData.before, change.modelData.after, Appearance.colors.error)
                                wrapMode: Text.Wrap
                                font.pixelSize: Appearance.fontSize.smallie
                                color: Appearance.colors.onSurfaceVariant
                            }
                            StyledText {
                                width: parent.width
                                textFormat: Text.StyledText
                                text: change.marked(change.modelData.after, change.modelData.before, Appearance.colors.primary)
                                wrapMode: Text.Wrap
                                font.pixelSize: Appearance.fontSize.smallie
                            }
                        }
                    }
                }
            }

            ContentSection {
                available: Player.canAttachLyrics || Player.hasLocalLyrics
                title: qsTr("Source")
                symbol: "lyrics"

                SettingRow {
                    objectName: "findLyrics"
                    available: Player.canAttachLyrics
                    text: qsTr("Look for other lyrics…")
                    note: qsTr("See what each source has, and choose.")
                    symbol: "manage_search"
                    interactive: true
                    onClicked: {
                        root.accept()
                        UiState.lyricsFinderRequested()
                    }
                }
                SettingRow {
                    objectName: "editLyrics"
                    available: Player.canAttachLyrics
                    text: Player.hasLyrics ? qsTr("Edit the lyrics…") : qsTr("Write the lyrics…")
                    note: qsTr("Change the words, and set when each line is sung.")
                    symbol: "edit"
                    interactive: true
                    onClicked: {
                        root.accept()
                        UiState.lyricsEditorRequested(-1)
                    }
                }
                SettingRow {
                    available: Player.canAttachLyrics
                    text: qsTr("Use a lyrics file for this song…")
                    note: qsTr("LRC or TTML")
                    symbol: "upload_file"
                    interactive: true
                    onClicked: picker.open()
                }
                SettingRow {
                    objectName: "detachLyrics"
                    available: Player.hasLocalLyrics
                    text: qsTr("Stop using the lyrics kept for this song")
                    note: qsTr("Looks for them again. A file, a choice, timing and spelling saved for this song go.")
                    symbol: "link_off"
                    interactive: true
                    onClicked: Player.detachLocalLyrics()
                }
            }
        }
    }

    FileDialog {
        id: picker
        title: qsTr("Choose a Lyrics File")
        fileMode: FileDialog.OpenFile
        nameFilters: [qsTr("Lyrics (%1)").arg("*.lrc *.ttml *.xml"), qsTr("All files (*)")]
        onAccepted: Player.attachLyricsFile(selectedFile)
    }

    buttons: [
        TextButton {
            text: qsTr("Done")
            onClicked: root.accept()
        },
        TextButton {
            visible: LyricsTools.available
            variant: TextButton.Text
            text: qsTr("AI Settings")
            onClicked: {
                root.accept()
                UiState.openSettings("ai")
            }
        }
    ]
}
