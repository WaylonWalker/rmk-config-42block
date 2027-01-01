import QtQuick
import QtQuick.Controls
import QtQuick.Layouts

Rectangle {
    id: root
    required property var model
    property color surface: palette.window
    property color ink: palette.windowText
    property color accent: palette.highlight
    color: surface
    radius: 16
    implicitWidth: 350
    implicitHeight: Math.min(520, content.implicitHeight + 30)
    SystemPalette { id: palette }
    function value(v, suffix) { return v === null || v === undefined ? "—" : String(v) + (suffix || "") }
    function label(b) {
        if (!b.connected) return "Offline"
        if (b.legacy_text !== undefined) return b.legacy_text
        return (b.layer_name || "L" + value(b.layer)) + " · " + value(b.wpm, " WPM") +
               " · " + (b.profile === null ? "BT —" : "BT " + b.profile)
    }
    ScrollView {
        anchors.fill: parent
        anchors.margins: 15
        contentWidth: availableWidth
        ColumnLayout {
            id: content
            width: root.width - 30
            spacing: 10
            Label { text: "Tickle My Keys"; font.pixelSize: 19; font.bold: true; color: root.ink }
            Label {
                text: root.model.snapshot.boards.filter(b => b.connected).length + " connected / " + root.model.snapshot.boards.length + " enrolled"
                color: root.ink; opacity: 0.75
            }
            Label {
                visible: !root.model.snapshot.available || root.model.error !== ""
                text: root.model.error || "Owner registry unavailable"
                wrapMode: Text.Wrap; Layout.fillWidth: true
            }
            Repeater {
                model: root.model.snapshot.boards
                delegate: Button {
                    required property var modelData
                    Layout.fillWidth: true
                    checkable: true
                    checked: root.model.snapshot.selected === modelData.id
                    onClicked: root.model.action(["select", modelData.id])
                    contentItem: Column {
                        spacing: 4
                        Label {
                            width: parent.width
                            text: modelData.name; textFormat: Text.PlainText
                            elide: Text.ElideRight; font.bold: true
                        }
                        Label {
                            width: parent.width
                            text: root.label(modelData) + (modelData.legacy_text === undefined && modelData.connected ? " · " + root.value(modelData.battery_percent, "%") : "")
                            textFormat: Text.PlainText; elide: Text.ElideRight
                        }
                    }
                }
            }
            RowLayout {
                Label { text: "Density" }
                ComboBox {
                    Layout.fillWidth: true
                    model: ["small","medium","large"]
                    currentIndex: model.indexOf(root.model.snapshot.density)
                    onActivated: root.model.action(["density", currentText])
                }
            }
            Switch {
                text: "Follow typing (WPM estimate)"
                visible: root.model.snapshot.controls.follow_activity === true
                checked: root.model.snapshot.follow
                onToggled: root.model.action(["follow", checked ? "on" : "off"])
            }
            Label {
                visible: root.model.snapshot.mode === "legacy-display"
                text: "Legacy status: field selection and typing follow require a newer TMK helper."
                wrapMode: Text.WordWrap
                Layout.fillWidth: true
            }
            Flow {
                visible: root.model.snapshot.controls.structured_fields === true
                Layout.fillWidth: true
                spacing: 5
                Repeater {
                    model: ["layer","wpm","bt","battery","transport"]
                    CheckBox {
                        required property string modelData
                        text: modelData === "wpm" ? "WPM" : modelData === "bt" ? "BT profile" : modelData
                        checked: root.model.snapshot.fields.indexOf(modelData) >= 0
                        onToggled: {
                            let fields = root.model.snapshot.fields.filter(f => f !== modelData)
                            if (checked) fields.push(modelData)
                            root.model.action(["fields"].concat(fields))
                        }
                    }
                }
            }
            Label {
                Layout.fillWidth: true
                wrapMode: Text.WordWrap
                text: "Layer and Bluetooth controls are read-only on the current owner. Select profiles using the keyboard."
                opacity: 0.75
            }
            Button {
                Layout.fillWidth: true
                text: "Open Workbench"
                onClicked: root.model.action(root.model.snapshot.selected ? ["open","--profile",root.model.snapshot.selected] : ["open"])
            }
        }
    }
}
