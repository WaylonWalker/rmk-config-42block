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
                {id:"default",name:"Shortblock (fixture)",connected:true,session_generation:1,profile:0,wpm:42,layer:2,layer_name:"NAV",bt_name:"Desktop",battery_percent:86,active_transport:"usb"},
                {id:"board-0123456789ab",name:"SAM (fixture)",connected:true,session_generation:1,profile:0,wpm:99,layer:3,bt_name:"Deck",battery_percent:90,active_transport:"ble"}
            ], selected:id,density:"small",fields:["layer","wpm","bt"],follow:false,mode:"structured",controls:{structured_fields:true,follow_activity:true}}
        }
    }
    Panel.TmkIndicator { id: indicator; tmkModel: mock }
    Panel.TmkControl { id: control; model: mock; y: 70; width:350; height:600 }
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
        function test_indicator() {
            verify(indicator.text.includes("42W"))
            verify(indicator.text.includes("BT0 Desktop"))
            mock.select("board-0123456789ab")
            verify(indicator.text.includes("99W"))
            verify(indicator.text.includes("BT0 Deck"))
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
        function test_guide_captures() {
            mock.select("default")
            for (let density of ["small","medium","large"]) {
                mock.snapshot = Object.assign({}, mock.snapshot, {density:density})
                wait(120)
                verify(indicator.text.includes("42"))
                if (density === "large") verify(indicator.text.includes("86%") && indicator.text.includes("USB"))
                let img=grabImage(indicator)
                verify(img.width>20 && img.height>15)
                img.save("guide-indicator-"+density+".png")
            }
            mock.snapshot = Object.assign({},mock.snapshot,{density:"medium"})
            wait(120)
            grabImage(control).save("guide-control-shortblock.png")
            mock.select("board-0123456789ab")
            mock.snapshot = Object.assign({},mock.snapshot,{density:"medium"})
            wait(120)
            verify(indicator.text.includes("99 WPM") && indicator.text.includes("Deck"))
            grabImage(control).save("guide-control-sam.png")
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
