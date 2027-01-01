import QtQuick
import Quickshell
import qs.Ui as Ui

// Native Omarchy popout (coordinated focus, dismissal and anchoring).
Ui.Panel {
    id: root
    moduleName: "com.ticklemykeys.panel"
    manageIpc: false
    property var anchorItem: null
    property var hostWidget: null
    property var tmkModel: null
    function open() { if (tmkModel) controller.show() }
    function close() { controller.hide() }
    function switchPanel(direction) {
        return bar && typeof bar.switchPanelFrom === "function"
            ? bar.switchPanelFrom(hostWidget || root, direction) : false
    }
    Ui.KeyboardPanel {
        id: surface
        anchorItem: root.anchorItem
        owner: root.hostWidget || root
        bar: root.bar
        open: root.opened
        focusTarget: catcher
        contentWidth: surface.fittedContentWidth(350)
        contentHeight: surface.fittedContentHeight(control.item ? control.item.implicitHeight : 350)
        Ui.PanelKeyCatcher {
            id: catcher
            anchors.fill: parent
            onCloseRequested: root.close()
            onTabRequested: direction => root.switchPanel(direction)
            Loader {
                id: control
                anchors.fill: parent
                active: root.tmkModel !== null
                sourceComponent: Component {
                    TmkControl {
                        model: root.tmkModel
                        showClose: true
                        onCloseRequested: root.close()
                    }
                }
            }
        }
    }
}
