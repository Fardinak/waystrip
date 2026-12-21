// The default Touch Bar shell for waystrip (2008x60, black for the OLED).
//
// Copy this whole directory to ~/.config/quickshell/touchbar/ to make it your
// own. Strip.qml is the helper for talking to waystrip; components/ has the
// keys and the slider, services/ what the sliders control, and modules/ the
// rows of the bar.

import QtQuick
import Quickshell
import Quickshell.Wayland
import qs.components
import qs.modules

ShellRoot {
    id: shell

    // The normal row:
    //   "keys"   status, then every system key in groups (modules/KeysRow.qml)
    //   "strip"  status, then a control strip: a few keys that open into
    //            every key, with sliders for brightness, keyboard backlight
    //            and volume (modules/ControlStrip.qml)
    property string layout: "strip"
    // The time, date and battery, in the "strip" layout.
    property bool showStatus: true

    PanelWindow {
        anchors { left: true; right: true; top: true; bottom: true }
        exclusionMode: ExclusionMode.Ignore
        WlrLayershell.namespace: "waystrip-touchbar"
        color: "black"

        Item {
            anchors.fill: parent
            anchors.margins: 4
            anchors.leftMargin: 8
            anchors.rightMargin: 8

            // Only on Macs without a physical Esc key.
            Key {
                id: esc
                visible: Strip.needsEsc
                name: "ESC"
                label: "esc"
                anchors { left: parent.left; top: parent.top; bottom: parent.bottom }
                width: visible ? 136 : 0
            }

            // Normal row, in the layout chosen above.
            Loader {
                visible: !Strip.fn
                anchors { left: esc.right; leftMargin: esc.visible ? 8 : 0; right: parent.right; top: parent.top; bottom: parent.bottom }
                sourceComponent: shell.layout === "strip" ? stripRow : keysRow
            }
            Component { id: keysRow; KeysRow {} }
            Component { id: stripRow; StripRow { showStatus: shell.showStatus } }

            FnRow {
                visible: Strip.fn
                anchors { left: esc.right; leftMargin: esc.visible ? 8 : 0; right: parent.right; top: parent.top; bottom: parent.bottom }
            }
        }
    }
}
