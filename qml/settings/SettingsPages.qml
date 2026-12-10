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

// the settings themselves, one page at a time, each built when first asked
// for. every change applies at once.
Item {
    id: root

    property string page: "playback"
    /// the pages there are, in order
    readonly property var pages: [
        {
            name: "account", title: qsTr("Account"), shape: "cookie12",
            symbol: "account_circle"
        },
        {
            name: "playback", title: qsTr("Playback"), shape: "cookie9",
            symbol: "play_circle"
        },
        {
            name: "sound", title: qsTr("Sound"), shape: "sunny",
            symbol: "equalizer"
        },
        {
            name: "lyrics", title: qsTr("Lyrics"), shape: "clover4",
            symbol: "lyrics"
        },
        {
            name: "ai", title: qsTr("AI"), shape: "burst",
            symbol: "auto_awesome"
        },
        {
            name: "player", title: qsTr("Player Screen"), shape: "flower",
            symbol: "graphic_eq"
        },
        {
            name: "appearance", title: qsTr("Appearance"), shape: "softBoom",
            symbol: "palette"
        },
        {
            name: "library", title: qsTr("Library"), shape: "gem",
            symbol: "folder"
        },
        {
            name: "privacy", title: qsTr("History and Privacy"), shape: "puffy",
            symbol: "shield_person"
        },
        {
            name: "about", title: qsTr("About"), shape: "heart",
            symbol: "info"
        }
    ]
    readonly property var current: pages.find((entry) => entry.name === page) ?? pages[0]

    implicitHeight: column.implicitHeight

    component Slot: Loader {
        id: slot

        required property string name
        required property Component body
        // built when first shown, or looked through by the search
        property bool wanted: false

        width: parent.width
        visible: root.page === name
        active: wanted
        sourceComponent: body

        function look() {
            if (visible) {
                wanted = true
            }
        }
        Component.onCompleted: look()
        onVisibleChanged: look()
    }

    /// a name as it is looked up: no case, no width, katakana as hiragana
    function folded(text: string): string {
        return text.normalize("NFKC").toLowerCase()
            .replace(/[\u30a1-\u30f6]/g, (letter) => String.fromCharCode(letter.charCodeAt(0) - 0x60))
    }

    /// every setting that has all of the query's words, with where it is
    function find(query: string): var {
        const words = folded(query).split(/\s+/).filter((word) => word.length > 0)
        if (words.length === 0) {
            return []
        }
        const found = []
        for (const child of column.children) {
            const slot = child as Slot
            if (!slot) {
                continue
            }
            slot.wanted = true
            const page = root.pages.find((entry) => entry.name === slot.name)
            if (!page || !slot.item) {
                continue
            }
            const walk = (item, section) => {
                for (const inner of item.children) {
                    if (inner["available"] === false) {
                        continue
                    }
                    const name = inner["settingSection"] === true ? inner.title : section
                    if (inner["settingRow"] === true) {
                        const where = folded([page.title, name, inner.text, inner.note, inner.keywords].join(" "))
                        if (inner.text.length > 0 && words.every((word) => where.includes(word))) {
                            const title = folded(inner.text)
                            found.push({ page: page.name, title: inner.text,
                                         symbol: page.symbol,
                                         place: name.length > 0 && name !== page.title ? page.title + "  ›  " + name : page.title,
                                         item: inner, rank: words.every((word) => title.includes(word)) ? 0 : 1 })
                        }
                        continue
                    }
                    walk(inner, name)
                }
            }
            walk(slot.item, "")
        }
        return found.sort((a, b) => a.rank - b.rank)
    }

    Column {
        id: column
        width: parent.width

        Slot { name: "account"; body: Component { AccountPage {} } }
        Slot { name: "playback"; body: Component { PlaybackPage {} } }
        Slot { name: "sound"; body: Component { SoundPage {} } }
        Slot { name: "lyrics"; body: Component { LyricsPage {} } }
        Slot { name: "ai"; body: Component { AiPage {} } }
        Slot { name: "player"; body: Component { PlayerPage {} } }
        Slot { name: "appearance"; body: Component { AppearancePage {} } }
        Slot { name: "library"; body: Component { LibraryPage {} } }
        Slot { name: "privacy"; body: Component { PrivacyPage {} } }
        Slot { name: "about"; body: Component { AboutPage {} } }
    }
}
