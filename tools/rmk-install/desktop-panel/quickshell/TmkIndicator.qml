import QtQuick
import QtQuick.Controls

ToolButton {
    id: root
    required property var tmkModel
    signal openRequested()
    readonly property int connected: tmkModel.snapshot.boards.filter(b => b.connected).length
    readonly property var board: tmkModel.selectedBoard
    function status() {
        let snapshot = tmkModel.snapshot
        let small = snapshot.density === "small"
        let result = "⌨ " + (small ? connected : (board ? board.name : "TMK"))
        if (!board || !board.connected) return result + " · offline"
        if (board.legacy_text !== undefined) return small ? result : board.legacy_text
        let fields = snapshot.fields.slice()
        if (snapshot.density === "large") {
            for (let k of ["layer","wpm","bt","battery","transport"])
                if (!fields.includes(k)) fields.push(k)
        }
        let values = {
            layer: board.layer_name || "L" + (board.layer ?? "—"),
            wpm: (board.wpm ?? "—") + (small ? " wpm" : " WPM"),
            bt: board.bt_name || ("BT" + (board.profile ?? "—")),
            battery: (board.battery_percent ?? "—") + "%",
            transport: (board.active_transport || board.transport || "—").toUpperCase()
        }
        return result + (fields.length ? " · " + fields.map(f => values[f]).join(" · ") : "")
    }
    text: status()
    // The embedding shell owns the surrounding bar. Use its palette with a\n    // transparent background; never paint a native white tool-button surface.\n    background: Rectangle { color: "transparent"; border.width: root.activeFocus ? 1 : 0; border.color: root.palette.windowText; radius: 5 }\n    contentItem: Label { text: root.text; textFormat: Text.PlainText; verticalAlignment: Text.AlignVCenter; color: root.palette.windowText }
    onClicked: openRequested()
    WheelHandler {
        onWheel: event => {
            if (event.angleDelta.y) root.tmkModel.action([event.angleDelta.y > 0 ? "next" : "previous"])
        }
    }
    TapHandler {
        acceptedButtons: Qt.MiddleButton
        onTapped: root.tmkModel.action(["density","cycle"])
    }
    ToolTip.text: connected + " connected keyboards"
    ToolTip.visible: hovered
}
