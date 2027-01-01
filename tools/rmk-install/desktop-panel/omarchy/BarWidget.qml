import QtQuick
import Quickshell
import qs.Ui as Ui

// Omarchy Quattro bar-widget contract; no other plugin or auth service access.
Ui.BarWidget {
    id: root
    moduleName: "com.ticklemykeys.panel"
    readonly property bool opened: popout.item ? popout.item.opened === true : false
    readonly property bool popoutSwitchClosing: popout.item ? popout.item.popoutSwitchClosing === true : false
    implicitWidth: button.implicitWidth
    implicitHeight: button.implicitHeight
    TmkModel { id: status }
    // Reuse the public status formatter. This component is deliberately not
    // drawn in the bar; Omarchy's WidgetButton handles theme and geometry.
    TmkIndicator { id: format; visible: false; tmkModel: status }
    function bindPopup() {
        if (!popout.item) return
        popout.item.bar = root.bar
        popout.item.anchorItem = button
        popout.item.hostWidget = root
        popout.item.tmkModel = status
    }
    function open() { if (popout.item) popout.item.open() }
    function close() { if (popout.item) popout.item.close() }
    function toggle() { if (popout.item) popout.item.toggle() }
    function closeForPopoutSwitch() { if (popout.item) popout.item.closeForPopoutSwitch() }
    onBarChanged: bindPopup()
    Loader {
        id: popout
        source: Qt.resolvedUrl("Panel.qml")
        visible: false
        onLoaded: root.bindPopup()
    }
    Ui.WidgetButton {
        id: button
        anchors.fill: parent
        bar: root.bar
        text: root.vertical ? "⌨ " + format.connected : format.text
        tooltipText: format.connected + " connected keyboards"
        onPressed: function(buttonCode) {
            if (buttonCode === Qt.LeftButton) root.toggle()
            else if (buttonCode === Qt.RightButton) status.action(["open"])
            else if (buttonCode === Qt.MiddleButton) status.action(["density","cycle"])
        }
        WheelHandler {
            onWheel: event => {
                if (event.angleDelta.y) status.action([event.angleDelta.y > 0 ? "next" : "previous"])
            }
        }
    }
}
