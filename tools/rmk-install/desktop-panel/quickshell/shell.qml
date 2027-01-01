import QtQuick
import Quickshell
import Quickshell.Io
import Quickshell.Wayland

ShellRoot {
    id: root
    property bool expanded: Quickshell.env("TMK_PANEL_SHOW") === "1"
    TmkModel { id: tmkModel }
    IpcHandler {
        target: "tmk"
        function toggle(): void { root.expanded = !root.expanded }
        function show(): void { root.expanded = true }
        function close(): void { root.expanded = false }
    }
    PanelWindow {
        id: window
        anchors { top: true; right: true }
        margins { top: 40; right: 12 }
        exclusionMode: ExclusionMode.Ignore
        WlrLayershell.keyboardFocus: root.expanded ? WlrKeyboardFocus.OnDemand : WlrKeyboardFocus.None
        color: "transparent"
        implicitWidth: control.implicitWidth
        implicitHeight: control.implicitHeight
        visible: root.expanded || control.opacity > 0
        TmkControl {
            id: control
            anchors.fill: parent
            model: tmkModel
            showClose: true
            onCloseRequested: root.expanded = false
            opacity: root.expanded ? 1 : 0
            enabled: root.expanded
            Behavior on opacity { NumberAnimation { duration: 150; easing.type: Easing.OutCubic } }
        }
    }
}
