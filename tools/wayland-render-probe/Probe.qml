// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick

Rectangle {
    id: root
    width: 800
    height: 550
    focus: true

    property int changes: 0
    color: ["#264d75", "#226344", "#7a4430"][changes % 3]

    function advance() {
        ++changes
        console.info("probe-input epoch_ms=" + Date.now() + " changes=" + changes)
    }

    Keys.onSpacePressed: root.advance()
    TapHandler { onTapped: root.advance() }

    Text {
        anchors.centerIn: parent
        color: "white"
        font.pixelSize: 36
        text: "Qt Quick render probe\nClick or press Space · " + root.changes
    }
}
