import QtQuick
import QtTest
import "../quickshell" as Panel

Item {
    width: 800; height: 700
    QtObject {
        id: mock
        property var snapshot: ({available:true,boards:[],selected:null,density:"small",fields:["layer","wpm","bt"],follow:false,mode:"structured",controls:{structured_fields:true,follow_activity:true}})
        property string error: ""
        property bool busy: false
        property var actions: []
        readonly property var selectedBoard: snapshot.boards.find(b => b.id === snapshot.selected)
        function action(args) { actions = actions.concat([args]) }
        function select(id) {
            snapshot = {available:true,boards:[
                {id:"default",name:"One",connected:true,session_generation:1,profile:0,wpm:42,layer:2,layer_name:"NAV",bt_name:"Desktop",battery_percent:86},
                {id:"board-0123456789ab",name:"Two",connected:true,session_generation:1,profile:0,wpm:99,layer:3,bt_name:"Deck",battery_percent:90}
            ], selected:id,density:"small",fields:["layer","wpm","bt"],follow:false,mode:"structured",controls:{structured_fields:true,follow_activity:true}}
        }
    }
    Panel.TmkIndicator { id: indicator; tmkModel: mock }
    Panel.TmkControl { id: control; model: mock; showClose: true; y: 70; width:350; height:600 }
    TestCase {
        name: "PanelComponents"
        when: windowShown
        function init() {
            mock.select("default")
            mock.actions = []
            mock.busy = false
            control.editBoard = ""
            wait(0)
        }
        function test_close_actions() {
            let count=0
            function closed() { count++ }
            control.closeRequested.connect(closed)
            let close=findChild(control,"closePanel")
            verify(close.visible && close.enabled)
            close.clicked()
            compare(count,1)
            control.forceActiveFocus()
            keyClick(Qt.Key_Escape)
            compare(count,2)
            control.closeRequested.disconnect(closed)
        }
        function test_indicator() {
            verify(indicator.text.includes("42 wpm"))
            verify(indicator.text.includes("Desktop"))
            verify(!indicator.text.includes("BT0"))
            mock.select("board-0123456789ab")
            verify(indicator.text.includes("99 wpm"))
            verify(indicator.text.includes("Deck"))
            let s = Object.assign({}, mock.snapshot)
            s.boards = s.boards.map(b => b.id === s.selected ? Object.assign({}, b, {bt_name:null,wpm:null}) : b)
            mock.snapshot = s
            verify(indicator.text.includes("BT0"))
            verify(indicator.text.includes("— wpm"))
        }
        function test_density_choices_wait_for_snapshot() {
            let choices = findChild(control, "densityChoices")
            verify(choices)
            const sizes = ["small", "medium", "large"]
            verify(choices.itemAt(0).highlighted)
            for (let index of [1,2,0]) {
                let button = choices.itemAt(index)
                verify(button.enabled)
                button.clicked()
                compare(mock.actions[mock.actions.length-1].join("|"),"density|" + sizes[index])
                verify(!button.highlighted)
                mock.snapshot = Object.assign({}, mock.snapshot, {density:sizes[index]})
                verify(button.highlighted)
                for (let i=0;i<3;++i) compare(choices.itemAt(i).highlighted,i===index)
            }
            mock.busy=true
            verify(!choices.itemAt(0).enabled)
        }
        function test_render_capture() {
            wait(100)
            let img=grabImage(control)
            compare(img.width,350)
            compare(img.height,600)
            img.save("panel-proof.png")
            mock.select("board-0123456789ab")
            wait(100)
            grabImage(indicator).save("indicator-proof.png")
        }
        function test_explicit_alias_target() {
            let edit = findChild(control,"editBtName")
            let save = findChild(control,"saveBtName")
            let field = findChild(control,"btAliasField")
            verify(edit.enabled)
            edit.clicked()
            compare(control.editBoard,"default")
            compare(field.text,"Desktop")
            field.text = "Laptop"
            mock.select("board-0123456789ab")
            verify(!save.enabled)
            mock.select("default")
            verify(!save.enabled) // a target change invalidates the original draft
            edit.clicked()
            field.text = "Laptop"
            mock.busy = true
            verify(!save.enabled)
            mock.busy = false
            verify(save.enabled)
            save.clicked()
            compare(mock.actions.length,1)
            compare(mock.actions[0].join("|"), "bt-name|--profile|default|0|--name|Laptop")
        }
    }
}
