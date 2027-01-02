import QtQuick
import "../quickshell"
Item {
    width: 350; height: 520
    property string fixtureTheme: "olive"
    property var fixtureColors: null
    property var feedTheme: null
    QtObject {
        id: fake
        property bool busy: false
        readonly property var selectedBoard: snapshot.boards[0]
        property string error: ""
        property var snapshot: ({
            schema: 1,theme: feedTheme,available:true,mode:"structured",selected:"default",density:"small",follow:false,fields:["layer","wpm","bt"],
            controls:{structured_fields:true,follow_activity:true},boards:[{id:"default",name:"Fixture keyboard",connected:true,layer:0,layer_name:"BASE",wpm:42,profile:1,bt_name:"Laptop",battery_percent:85,session_generation:1}]
        })
        function action(a) {}
    }
    TmkIndicator { visible: false; tmkModel: fake }
    TmkControl { objectName: "feedPanel"; visible: false; model: fake }
    TmkControl {
        objectName: "themePanel"
        anchors.fill: parent; model: fake; showClose: true
        surface: fixtureColors ? fixtureColors.surface : fixtureTheme==="olive" ? "#454c26" : fixtureTheme==="light" ? "#f4f1e7" : "#1a1b26"
        ink: fixtureColors ? fixtureColors.ink : fixtureTheme==="olive" ? "#181a12" : fixtureTheme==="light" ? "#161810" : "#a9b1d6"
        accent: fixtureColors ? fixtureColors.accent : fixtureTheme==="olive" ? "#778349" : fixtureTheme==="light" ? "#aabb70" : "#7aa2f7"
    }
}