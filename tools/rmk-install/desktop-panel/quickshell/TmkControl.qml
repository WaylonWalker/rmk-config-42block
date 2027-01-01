import QtQuick
import QtQuick.Controls
import QtQuick.Layouts

Rectangle {
    id: root
    required property var model
    property bool showClose: false
    signal closeRequested()
    focus: showClose
    Keys.onEscapePressed: event => {
        if (showClose) { event.accepted = true; closeRequested() }
    }
    property color surface: palette.window
    property color ink: palette.windowText
    property color accent: palette.highlight
    property string editBoard: ""
    property int editSlot: -1
    property var editGeneration: null
    property bool editInvalidated: false
    readonly property var activeBoard: model.snapshot.boards.find(b => b.id === model.snapshot.selected)
    readonly property bool sameTarget: !!activeBoard && activeBoard.connected && activeBoard.id === editBoard && activeBoard.profile === editSlot && activeBoard.session_generation === editGeneration && !editInvalidated && model.snapshot.controls.structured_fields === true
    Connections {
        target: root.model
        function onSnapshotChanged() {
            if (root.editBoard !== "" && !root.sameTarget) root.editInvalidated = true
        }
    }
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
               " · " + (b.bt_name || (b.profile === null ? "BT —" : "BT" + b.profile))
    }
    ScrollView {
        anchors.fill: parent
        anchors.margins: 15
        contentWidth: availableWidth
        ColumnLayout {
            id: content
            width: root.width - 30
            spacing: 10
            RowLayout {
                Layout.fillWidth: true
                Label { Layout.fillWidth: true; text: "Tickle My Keys"; font.pixelSize: 19; font.bold: true; color: root.ink }
                ToolButton {
                    objectName: "closePanel"
                    visible: root.showClose
                    text: "×"
                    font.pixelSize: 22
                    Accessible.name: "Close panel"
                    ToolTip.visible: hovered
                    ToolTip.text: "Close"
                    onClicked: root.closeRequested()
                }
            }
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
                Label { text: "Size" }
                Repeater {
                    objectName: "densityChoices"
                    model: ["small", "medium", "large"]
                    delegate: Button {
                        required property string modelData
                        Layout.fillWidth: true
                        text: modelData.charAt(0).toUpperCase()
                        Accessible.name: modelData.charAt(0).toUpperCase() + modelData.slice(1) + " size"
                        ToolTip.visible: hovered
                        ToolTip.text: Accessible.name
                        // Do not optimistically toggle: the helper snapshot owns selection.
                        highlighted: root.model.snapshot.density === modelData
                        Accessible.checkable: true
                        Accessible.checked: highlighted
                        enabled: root.model.busy !== true
                        onClicked: root.model.action(["density", modelData])
                    }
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
            Button {
                Layout.fillWidth: true
                objectName: "editBtName"
                text: "Name current Bluetooth slot locally"
                visible: root.model.snapshot.controls.structured_fields === true
                enabled: !!root.activeBoard && root.activeBoard.connected && root.activeBoard.profile !== null && root.activeBoard.profile !== undefined
                onClicked: {
                    root.editBoard = root.activeBoard.id
                    root.editSlot = root.activeBoard.profile
                    root.editGeneration = root.activeBoard.session_generation
                    root.editInvalidated = false
                    aliasField.text = root.activeBoard.bt_name || ""
                }
            }
            ColumnLayout {
                Layout.fillWidth: true
                visible: root.editBoard !== ""
                Label {
                    Layout.fillWidth: true
                    text: "Local name for BT " + root.editSlot + " · " + root.editBoard
                    textFormat: Text.PlainText; elide: Text.ElideRight
                }
                TextField { id: aliasField; objectName: "btAliasField"; Layout.fillWidth: true; maximumLength: 24; placeholderText: "e.g. Steam Deck" }
                Label {
                    visible: !root.sameTarget
                    text: "Target changed. Cancel and select the intended keyboard."
                    wrapMode: Text.WordWrap; Layout.fillWidth: true
                }
                RowLayout {
                    Button {
                        objectName: "saveBtName"
                        text: "Save"
                        enabled: root.model.busy !== true && root.sameTarget && aliasField.text.trim() !== ""
                        onClicked: {
                            root.model.action(["bt-name","--profile",root.editBoard,String(root.editSlot),"--name",aliasField.text])
                            root.editBoard = ""
                        }
                    }
                    Button {
                        objectName: "clearBtName"
                        text: "Clear"
                        enabled: root.model.busy !== true && root.sameTarget
                        onClicked: {
                            root.model.action(["bt-name","--profile",root.editBoard,String(root.editSlot),"--clear"])
                            root.editBoard = ""
                        }
                    }
                    Button { text: "Cancel"; onClicked: root.editBoard = "" }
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
