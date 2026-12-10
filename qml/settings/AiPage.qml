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

// the models that work on lyrics: which are on this computer, and where they
// run. what is done with them is under Lyrics Tools, beside the lyrics.
SettingsPage {
    id: root

    NoteText {
        visible: LyricsTools.available
        text: qsTr("Models run on this computer: neither songs nor lyrics leave it, and no account is needed. Only the models themselves are downloaded, from Hugging Face.")
    }
    NoteText {
        visible: !LyricsTools.available
        text: qsTr("This build came without the program that runs the models.")
    }

    ContentSection {
        available: LyricsTools.available
        title: qsTr("Lyrics Translation")
        symbol: "translate"

        ModelRow {
            objectName: "modelLightTranslation"
            model: AiModels.translation[0]
            about: qsTr("Fast: a song in a few seconds, without a graphics card too.")
            selectable: true
            selected: AiModels.translator === model
            onPicked: AiModels.choose(model)
        }
        ModelRow {
            objectName: "modelAccurateTranslation"
            model: AiModels.translation[1]
            about: qsTr("More accurate. Wants a graphics card with 6 GB of memory or more.")
            selectable: true
            selected: AiModels.translator === model
            onPicked: AiModels.choose(model)
        }
        ConfigSwitch {
            enabled: AiModels.translator !== null
            text: qsTr("Show a translation")
            note: qsTr("Each song is translated when its lyrics are shown.")
            checked: LyricsTools.translation && AiModels.translator !== null
            onToggledTo: (checked) => LyricsTools.translation = checked
        }
        TranslationLanguageRow {}
        ConfigSelection {
            objectName: "aiDevice"
            text: qsTr("Run on")
            note: qsTr("Automatic takes the graphics card while it has room for the model.")
            currentIndex: ["auto", "gpu", "cpu"].indexOf(AiModels.device)
            segments: [
                Segment { text: qsTr("Automatic") },
                Segment { text: qsTr("Graphics card") },
                Segment { text: qsTr("Processor") }
            ]
            onActivated: (index) => AiModels.device = ["auto", "gpu", "cpu"][index]
        }
    }

    ContentSection {
        available: LyricsTools.available
        title: qsTr("Lyrics Timing")
        symbol: "timer"

        ModelRow {
            objectName: "modelJapaneseTiming"
            model: AiModels.timing[0]
            about: qsTr("For songs in Japanese.")
        }
        ModelRow {
            objectName: "modelAnyTiming"
            model: AiModels.timing[1]
            about: qsTr("For songs in any language. Not for commercial use.")
        }
    }
}
