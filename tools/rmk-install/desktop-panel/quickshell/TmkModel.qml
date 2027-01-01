import QtQuick
import Quickshell
import Quickshell.Io

Item {
    id: root
    visible: false
    property string executable: Quickshell.env("HOME") + "/.local/bin/tmk-panel"
    property var snapshot: ({available:false, mode:"unavailable", controls:{}, boards:[], fields:[], density:"small", follow:false, selected:null})
    readonly property var selectedBoard: snapshot.boards.find(b => b.id === snapshot.selected)
    // The caller can override executable; no shell interpolation.
    property string error: ""
    readonly property bool busy: control.running
    function action(args) {
        if (control.running) return
        control.command = [executable].concat(args)
        control.running = true
    }
    Process {
        id: reader
        command: [root.executable, "watch", "--format", "json"]
        running: true
        stdout: SplitParser {
            onRead: data => {
                try {
                    let s = JSON.parse(data)
                    if (s.schema !== 1 || !Array.isArray(s.boards)) throw Error("Bad frame")
                    root.snapshot = s
                    root.error = ""
                } catch(e) { root.clearStatus(); root.error = "Invalid status" }
            }
        }
        onExited: { root.clearStatus(); root.error = "Status stream ended"; retry.restart() }
    }
    function clearStatus() {
        snapshot = ({available:false,mode:"unavailable",controls:{},boards:[],fields:[],density:"small",follow:false,selected:null})
    }
    Timer { id: retry; interval: 3000; onTriggered: reader.running = true }
    Process {
        id: control
        onExited: (exitCode, exitStatus) => {
            if (exitCode !== 0) root.error = "Action failed; check TMK enrollment"
        }
    }
}
