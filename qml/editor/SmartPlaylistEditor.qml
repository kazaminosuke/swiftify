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

// the rules of a playlist that fills itself, with what they come to as they
// are changed.
StyledDialog {
    id: root

    /// the playlist's id; empty for a new one
    property string playlistId
    property string match: "all"
    property string sort: "plays"
    property var found: ({ count: 0, names: [] })
    property string problem

    readonly property bool creating: playlistId.length === 0
    readonly property bool nameIsEmpty: nameField.text.trim().length === 0

    /// what a rule can be about, and what it starts out as
    readonly property list<var> fields: [
        { value: "plays", text: qsTr("Times played"), kind: "number", start: "5" },
        { value: "recentPlays", text: qsTr("Times played in 30 days"), kind: "number", start: "3" },
        { value: "lastPlayed", text: qsTr("Last played"), kind: "days", start: "30" },
        { value: "firstPlayed", text: qsTr("First played"), kind: "days", start: "14" },
        { value: "artist", text: qsTr("Artist"), kind: "text", start: "" },
        { value: "title", text: qsTr("Title"), kind: "text", start: "" },
        { value: "album", text: qsTr("Album"), kind: "text", start: "" },
        { value: "minutes", text: qsTr("Minutes long"), kind: "number", start: "4" },
        { value: "tempo", text: qsTr("Tempo (BPM)"), kind: "number", start: "120" },
        { value: "source", text: qsTr("Plays from"), kind: "source", start: "online" },
        { value: "genre", text: qsTr("Genre (music files)"), kind: "text", start: "" },
        { value: "year", text: qsTr("Year (music files)"), kind: "number", start: "2020" }
    ]
    readonly property var ops: ({
        text: [
            { value: "contains", text: qsTr("contains") },
            { value: "lacks", text: qsTr("doesn't contain") },
            { value: "is", text: qsTr("is exactly") }
        ],
        number: [
            { value: "atLeast", text: qsTr("at least") },
            { value: "atMost", text: qsTr("at most") }
        ],
        days: [
            { value: "within", text: qsTr("in the last (days)") },
            { value: "before", text: qsTr("not in the last (days)") }
        ],
        source: [
            { value: "is", text: qsTr("is exactly") }
        ]
    })
    readonly property list<var> sorts: [
        { value: "plays", text: qsTr("Most played") },
        { value: "recentPlays", text: qsTr("Most played in 30 days") },
        { value: "recent", text: qsTr("Last played first") },
        { value: "oldest", text: qsTr("Longest unplayed first") },
        { value: "added", text: qsTr("Newly discovered first") },
        { value: "title", text: qsTr("Title") },
        { value: "artist", text: qsTr("Artist") },
        { value: "length", text: qsTr("Shortest first") },
        { value: "tempo", text: qsTr("Slowest first") },
        { value: "random", text: qsTr("Mixed up every day") }
    ]

    function fieldOf(value: string): var {
        return fields.find(field => field.value === value) ?? fields[0]
    }

    /// edits a playlist, or makes one when `id` is empty
    function openFor(id: string) {
        playlistId = id
        const kept = id.length > 0 ? SmartPlaylists.definition(id)
                                   : { name: "", match: "all", sort: "plays", limit: 50,
                                       rules: [{ field: "plays", op: "atLeast", value: 3 }] }
        nameField.text = kept.name ?? ""
        match = kept.match ?? "all"
        sort = kept.sort ?? "plays"
        limitField.text = kept.limit > 0 ? String(kept.limit) : ""
        rules.clear()
        for (const rule of kept.rules ?? []) {
            rules.append({ field: rule.field, op: rule.op, value: String(rule.value) })
        }
        problem = ""
        look()
        open()
        if (creating) {
            nameField.inputItem.forceActiveFocus()
        }
    }

    function definition(): var {
        const kept = []
        for (let index = 0; index < rules.count; ++index) {
            const rule = rules.get(index)
            const isNumber = ["number", "days"].includes(fieldOf(rule.field).kind)
            kept.push({ field: rule.field, op: rule.op, value: isNumber ? Number(rule.value.trim() || NaN) : rule.value })
        }
        return { name: nameField.text, match: match, rules: kept, sort: sort,
                 limit: parseInt(limitField.text) || 0 }
    }

    function look() {
        found = SmartPlaylists.preview(definition())
    }

    function addRule() {
        const field = fields[0]
        rules.append({ field: field.value, op: ops[field.kind][0].value, value: field.start })
        look()
    }

    function changeField(index: int, value: string) {
        const field = fieldOf(value)
        rules.set(index, { field: value, op: ops[field.kind][0].value, value: field.start })
        look()
    }

    function save() {
        if (nameIsEmpty) {
            return
        }
        const made = creating
        const id = SmartPlaylists.save(playlistId, definition())
        if (id.length === 0) {
            problem = qsTr("The playlist could not be saved.")
            return
        }
        accept()
        if (made) {
            Library.selectPlaylistById(id)
        }
    }

    headline: creating ? qsTr("New Smart Playlist") : qsTr("Edit Smart Playlist")
    symbol: "auto_awesome"
    iconShape: "sunny"
    preferredWidth: 620

    ListModel {
        id: rules
    }

    // typing settles before the songs are gone through again
    Timer {
        id: settle
        interval: 250
        onTriggered: root.look()
    }

    OutlinedTextField {
        id: nameField
        objectName: "smartNameField"
        labelRises: true
        width: parent.width
        placeholder: qsTr("Name")
        onAccepted: root.save()
    }

    Flow {
        width: parent.width
        spacing: 12

        SegmentedControl {
            objectName: "smartMatch"
            currentIndex: root.match === "any" ? 1 : 0
            segments: [
                Segment { text: qsTr("Meets every rule") },
                Segment { text: qsTr("Meets any rule") }
            ]
            onActivated: (index) => {
                root.match = index === 1 ? "any" : "all"
                root.look()
            }
        }
    }

    Flickable {
        id: scroller
        width: parent.width
        height: Math.min(contentHeight, Math.max(120, (root.parent?.height ?? 700) - 480))
        contentHeight: list.implicitHeight
        clip: contentHeight > height
        boundsBehavior: Flickable.StopAtBounds
        ScrollBar.vertical: StyledScrollBar {}

        Column {
            id: list
            width: scroller.width
            spacing: 8

            Repeater {
                model: rules

                Item {
                    id: row

                    required property int index
                    required property string field
                    required property string op
                    required property string value
                    readonly property var about: root.fieldOf(field)
                    readonly property bool narrow: width < 480

                    // another field starts with a value of its own
                    onValueChanged: {
                        if (valueField.text !== value) {
                            valueField.text = value
                        }
                    }

                    objectName: "smartRule"
                    width: list.width
                    height: narrow ? 88 : 40

                    ChoiceButton {
                        id: fieldChoice
                        width: row.narrow ? parent.width - 48 : 190
                        options: root.fields
                        value: row.field
                        onChosen: (value) => root.changeField(row.index, value)
                    }
                    ChoiceButton {
                        id: opChoice
                        x: row.narrow ? 0 : fieldChoice.width + 8
                        y: row.narrow ? 48 : 0
                        width: 170
                        options: root.ops[row.about.kind]
                        value: row.op
                        onChosen: (value) => {
                            rules.setProperty(row.index, "op", value)
                            root.look()
                        }
                    }
                    ChoiceButton {
                        x: opChoice.x + opChoice.width + 8
                        y: opChoice.y
                        width: Math.max(80, parent.width - x - (row.narrow ? 0 : 48))
                        visible: row.about.kind === "source"
                        options: [
                            { value: "online", text: qsTr("Streaming") },
                            { value: "file", text: qsTr("Music files") }
                        ]
                        value: row.value === "file" ? "file" : "online"
                        onChosen: (value) => {
                            rules.setProperty(row.index, "value", value)
                            root.look()
                        }
                    }
                    OutlinedTextField {
                        id: valueField
                        x: opChoice.x + opChoice.width + 8
                        y: opChoice.y
                        width: Math.max(80, parent.width - x - (row.narrow ? 0 : 48))
                        height: 40
                        inputItem.anchors.topMargin: 10
                        inputItem.anchors.bottomMargin: 8
                        visible: row.about.kind !== "source"
                        placeholder: row.about.kind === "text" ? qsTr("Text") : qsTr("Number")
                        Component.onCompleted: text = row.value
                        onTextEdited: {
                            rules.setProperty(row.index, "value", text)
                            settle.restart()
                        }
                        onAccepted: root.save()
                    }
                    IconButton {
                        x: parent.width - width
                        size: 40
                        iconSize: 20
                        symbol: "close"
                        tooltip: qsTr("Remove rule")
                        onClicked: {
                            rules.remove(row.index)
                            root.look()
                        }
                    }
                }
            }
        }
    }

    TextButton {
        objectName: "smartAddRule"
        variant: TextButton.Text
        symbol: "add"
        text: qsTr("Add Rule")
        enabled: rules.count < 12
        onClicked: root.addRule()
    }

    Row {
        width: parent.width
        spacing: 12

        StyledText {
            anchors.verticalCenter: parent.verticalCenter
            text: qsTr("Order")
            color: Appearance.colors.onSurfaceVariant
        }
        ChoiceButton {
            anchors.verticalCenter: parent.verticalCenter
            width: 210
            options: root.sorts
            value: root.sort
            onChosen: (value) => {
                root.sort = value
                root.look()
            }
        }
        StyledText {
            anchors.verticalCenter: parent.verticalCenter
            text: qsTr("At most")
            color: Appearance.colors.onSurfaceVariant
        }
        OutlinedTextField {
            id: limitField
            anchors.verticalCenter: parent.verticalCenter
            width: 110
            height: 40
            inputItem.anchors.topMargin: 10
            inputItem.anchors.bottomMargin: 8
            placeholder: qsTr("No limit")
            onTextEdited: settle.restart()
            onAccepted: root.save()
        }
    }

    StyledText {
        objectName: "smartPreview"
        width: parent.width
        wrapMode: Text.Wrap
        text: root.problem.length > 0 ? root.problem
            : root.found.count === 0 ? qsTr("No songs meet these rules yet. Songs you play here are added as you listen.")
            : Format.joined([Format.songCount(root.found.count), root.found.names.join(", ")], "  •  ")
        font.pixelSize: Appearance.fontSize.smaller
        color: root.problem.length > 0 ? Appearance.colors.error : Appearance.colors.onSurfaceVariant
    }

    buttons: [
        TextButton {
            objectName: "smartSave"
            text: root.creating ? qsTr("Create") : qsTr("Save")
            enabled: !root.nameIsEmpty
            onClicked: root.save()
        },
        TextButton {
            variant: TextButton.Text
            text: qsTr("Cancel")
            onClicked: root.close()
        }
    ]
}
