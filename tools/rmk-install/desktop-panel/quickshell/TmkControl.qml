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
    readonly property var themeRoles: model.snapshot.theme && model.snapshot.theme.roles ? model.snapshot.theme.roles : null
    property color surface: themeRoles ? themeRoles.canvas : systemPalette.window
    property color ink: themeRoles ? themeRoles.ink : systemPalette.windowText
    property color accent: themeRoles ? themeRoles.accent : systemPalette.highlight
    readonly property color safeInk: legible(ink, surface, 5.5)
    readonly property color raised: mix(surface,safeInk,0.075)
    readonly property color selectedSurface: mix(surface,safeAccent,0.20)
    readonly property color safeAccent: legible(accent,surface,5.5)
    readonly property color edge: legible(mix(surface,safeInk,0.45),raised,3)
    readonly property color muted: legible(mix(surface,safeInk,0.72),surface,5.5)
    function mix(a,b,t) { return Qt.rgba(a.r+(b.r-a.r)*t,a.g+(b.g-a.g)*t,a.b+(b.b-a.b)*t,1) }
    function linear(v) { return v<=0.04045 ? v/12.92 : Math.pow((v+0.055)/1.055,2.4) }
    function lum(c) { return 0.2126*linear(c.r)+0.7152*linear(c.g)+0.0722*linear(c.b) }
    function ratio(a,b) { let x=lum(a),y=lum(b);return (Math.max(x,y)+0.05)/(Math.min(x,y)+0.05) }
    function legible(wanted,bg,min) {
        if (ratio(wanted,bg)>=min) return wanted
        let black=Qt.rgba(0,0,0,1),white=Qt.rgba(1,1,1,1)
        let end=ratio(black,bg)>ratio(white,bg)?black:white
        for(let i=1;i<=100;i++){let c=mix(wanted,end,i/100);if(ratio(c,bg)>=min)return c}
        return end
    }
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
    SystemPalette { id: systemPalette }
    function value(v, suffix) { return v === null || v === undefined ? "—" : String(v) + (suffix || "") }
    function label(b) {
        if (!b.connected) return "Offline"
        if (b.legacy_text !== undefined) return b.legacy_text
        return (b.layer_name || "L" + value(b.layer)) + " · " + value(b.wpm, " WPM") +
               " · " + (b.bt_name || (b.profile === null ? "BT —" : "BT" + b.profile))
    }
    component ThemedLabel: Label {
        color: root.safeInk
    }
    component ThemedButton: Button {
        id: button
        readonly property color fill: (checked || highlighted) ? root.selectedSurface : root.raised
        readonly property color fg: root.legible(root.safeInk,fill,5.5)
        padding: 8
        background: Rectangle {
            radius: 7
            color: button.fill
            border.width: button.activeFocus || button.checked || button.highlighted ? 2 : 1
            border.color: root.legible(button.activeFocus || button.checked || button.highlighted ? root.safeAccent : root.edge,button.fill,3)
        }
        contentItem: Label {
            text: button.text
            color: button.fg
            horizontalAlignment: Text.AlignHCenter
            verticalAlignment: Text.AlignVCenter
            font: button.font
        }
    }
    component ThemedSwitch: Switch {
        id: sw
        spacing: 8
        padding: 5
        indicator: Rectangle {
            implicitWidth: 36; implicitHeight: 20; radius: 10
            x: sw.leftPadding; y: (sw.height-height)/2
            color: sw.checked ? root.selectedSurface : root.raised
            border.color: root.legible(sw.checked ? root.safeAccent : root.edge,color,3)
            border.width: sw.activeFocus ? 2 : 1
            Rectangle {
                width: 14; height: 14; radius: 7; y: 3
                x: sw.checked ? parent.width-width-3 : 3
                color: root.legible(root.safeInk,parent.color,3)
            }
        }
        contentItem: Label {
            text: sw.text; color: root.safeInk
            leftPadding: sw.indicator.width+sw.spacing
            verticalAlignment: Text.AlignVCenter; font: sw.font
        }
    }
    component ThemedCheckBox: CheckBox {
        id: box
        padding: 5; spacing: 5
        indicator: Rectangle {
            implicitWidth: 18; implicitHeight: 18; radius: 4
            x: box.leftPadding; y: (box.height-height)/2
            color: box.checked ? root.selectedSurface : root.raised
            border.color: root.legible(box.checked ? root.safeAccent : root.edge,color,3)
            border.width: box.activeFocus ? 2 : 1
            Label { anchors.centerIn: parent; text: box.checked ? "✓" : ""; color: root.legible(root.safeInk,parent.color,5.5); font.bold: true }
        }
        contentItem: Label { text: box.text; color: root.safeInk; leftPadding: box.indicator.width+box.spacing; verticalAlignment: Text.AlignVCenter; font: box.font }
    }
    component ThemedTextField: TextField {
        id: input
        color: root.legible(root.safeInk,root.raised,5.5)
        placeholderTextColor: root.legible(root.muted,root.raised,5.5)
        selectByMouse: true
        selectionColor: root.safeAccent
        selectedTextColor: root.legible(root.surface,root.safeAccent,5.5)
        background: Rectangle { radius: 7; color: root.raised; border.width: input.activeFocus?2:1; border.color: root.legible(input.activeFocus?root.safeAccent:root.edge,color,3) }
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
                ThemedLabel { Layout.fillWidth: true; text: "Tickle My Keys"; font.pixelSize: 19; font.bold: true; color: root.safeInk }
                ThemedButton {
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
            ThemedLabel {
                text: root.model.snapshot.boards.filter(b => b.connected).length + " connected / " + root.model.snapshot.boards.length + " enrolled"
                color: root.muted
            }
            ThemedLabel {
                visible: !root.model.snapshot.available || root.model.error !== ""
                text: root.model.error || "Owner registry unavailable"
                wrapMode: Text.Wrap; Layout.fillWidth: true
            }
            Repeater {
                model: root.model.snapshot.boards
                delegate: ThemedButton {
                    required property var modelData
                    Layout.fillWidth: true
                    checkable: true
                    checked: root.model.snapshot.selected === modelData.id
                    onClicked: root.model.action(["select", modelData.id])
                    contentItem: Column {
                        spacing: 4
                        ThemedLabel {
                            width: parent.width
                            text: modelData.name; textFormat: Text.PlainText
                            elide: Text.ElideRight; font.bold: true; color: root.legible(root.safeInk, root.model.snapshot.selected === modelData.id ? root.selectedSurface : root.raised, 5.5)
                        }
                        ThemedLabel {
                            width: parent.width
                            text: root.label(modelData) + (modelData.legacy_text === undefined && modelData.connected ? " · " + root.value(modelData.battery_percent, "%") : "")
                            textFormat: Text.PlainText; elide: Text.ElideRight; color: root.legible(root.safeInk, root.model.snapshot.selected === modelData.id ? root.selectedSurface : root.raised, 5.5)
                        }
                    }
                }
            }
            RowLayout {
                ThemedLabel { text: "Size" }
                Repeater {
                    objectName: "densityChoices"
                    model: ["small", "medium", "large"]
                    delegate: ThemedButton {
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
            ThemedSwitch {
                text: "Follow typing (WPM estimate)"
                visible: root.model.snapshot.controls.follow_activity === true
                checked: root.model.snapshot.follow
                onToggled: root.model.action(["follow", checked ? "on" : "off"])
            }
            ThemedLabel {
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
                    ThemedCheckBox {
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
            ThemedButton {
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
                ThemedLabel {
                    Layout.fillWidth: true
                    text: "Local name for BT " + root.editSlot + " · " + root.editBoard
                    textFormat: Text.PlainText; elide: Text.ElideRight
                }
                ThemedTextField { id: aliasField; objectName: "btAliasField"; Layout.fillWidth: true; maximumLength: 24; placeholderText: "e.g. Steam Deck" }
                ThemedLabel {
                    visible: !root.sameTarget
                    text: "Target changed. Cancel and select the intended keyboard."
                    wrapMode: Text.WordWrap; Layout.fillWidth: true
                }
                RowLayout {
                    ThemedButton {
                        objectName: "saveBtName"
                        text: "Save"
                        enabled: root.model.busy !== true && root.sameTarget && aliasField.text.trim() !== ""
                        onClicked: {
                            root.model.action(["bt-name","--profile",root.editBoard,String(root.editSlot),"--name",aliasField.text])
                            root.editBoard = ""
                        }
                    }
                    ThemedButton {
                        objectName: "clearBtName"
                        text: "Clear"
                        enabled: root.model.busy !== true && root.sameTarget
                        onClicked: {
                            root.model.action(["bt-name","--profile",root.editBoard,String(root.editSlot),"--clear"])
                            root.editBoard = ""
                        }
                    }
                    ThemedButton { text: "Cancel"; onClicked: root.editBoard = "" }
                }
            }
            ThemedLabel {
                Layout.fillWidth: true
                wrapMode: Text.WordWrap
                text: "Layer and Bluetooth controls are read-only on the current owner. Select profiles using the keyboard."
                color: root.muted
            }
            ThemedButton {
                Layout.fillWidth: true
                text: "Open Workbench"
                onClicked: root.model.action(root.model.snapshot.selected ? ["open","--profile",root.model.snapshot.selected] : ["open"])
            }
        }
    }
}
