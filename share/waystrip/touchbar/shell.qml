// The default Touch Bar shell for waystrip (2008x60, black for the OLED).
//
// Copy this whole directory to ~/.config/quickshell/touchbar/ to make it your
// own; this file needs the other .qml files and icons/ next to it.

import QtQuick
import QtQuick.Layouts
import Quickshell
import Quickshell.Wayland
import Quickshell.Services.UPower

ShellRoot {
    id: shell

    // The normal row:
    //   "keys"   status, then every system key in groups
    //   "strip"  status, then a control strip: a few keys that open into
    //            every key, with sliders for brightness, keyboard backlight
    //            and volume (see ControlStrip.qml)
    property string layout: "strip"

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

            Component {
                id: keysRow
                RowLayout {
                    spacing: 18

                    Status { Layout.fillWidth: true; Layout.fillHeight: true }

                    KeyGroup {
                        keys: [{ name: "BRIGHTNESSDOWN", icon: "brightness-down" },
                               { name: "BRIGHTNESSUP", icon: "brightness-up" }]
                    }
                    KeyGroup {
                        keys: [{ name: "KBDILLUMDOWN", icon: "keyboard-down" },
                               { name: "KBDILLUMUP", icon: "keyboard-up" }]
                    }
                    KeyGroup {
                        keys: [{ name: "PREVIOUSSONG", icon: "previous" },
                               { name: "PLAYPAUSE", icon: "play-pause" },
                               { name: "NEXTSONG", icon: "next" }]
                    }
                    KeyGroup {
                        keys: [{ name: "MUTE", icon: "mute" },
                               { name: "VOLUMEDOWN", icon: "volume-down" },
                               { name: "VOLUMEUP", icon: "volume-up" }]
                    }
                }
            }

            Component {
                id: stripRow
                Item {
                    Status {
                        anchors { left: parent.left; top: parent.top; bottom: parent.bottom
                                  right: controls.left; rightMargin: 18 }
                        opacity: controls.expanded ? 0 : 1
                        Behavior on opacity { NumberAnimation { duration: 160 } }
                    }

                    ControlStrip {
                        id: controls
                        fullWidth: parent.width
                        anchors { right: parent.right; top: parent.top; bottom: parent.bottom }
                    }
                }
            }

            // Fn row: F1-F12 share the row evenly.
            RowLayout {
                visible: Strip.fn
                anchors { left: esc.right; leftMargin: esc.visible ? 8 : 0; right: parent.right; top: parent.top; bottom: parent.bottom }
                spacing: 8

                Repeater {
                    model: 12
                    Key {
                        required property int index
                        name: "F" + (index + 1)
                        label: "F" + (index + 1)
                        Layout.fillWidth: true
                        Layout.fillHeight: true
                        Layout.preferredWidth: 100
                    }
                }
            }
        }
    }

    component Status: Item {
        readonly property var battery: UPower.displayDevice

        Row {
            anchors.verticalCenter: parent.verticalCenter
            spacing: 22

            Text {
                anchors.verticalCenter: parent.verticalCenter
                text: Qt.formatDateTime(clock.date, "ddd d MMM  HH:mm")
                color: "white"
                font.pixelSize: 22
                font.weight: Font.Medium
            }

            Row {
                visible: battery.ready && battery.isLaptopBattery
                anchors.verticalCenter: parent.verticalCenter
                spacing: 8

                Text {
                    anchors.verticalCenter: parent.verticalCenter
                    text: Math.round(battery.percentage * 100) + "%"
                    color: "#d1d1d6"
                    font.pixelSize: 20
                }

                // Drawn, not a font glyph, so it never goes missing.
                Item {
                    anchors.verticalCenter: parent.verticalCenter
                    width: 40; height: 20
                    Rectangle {
                        id: shell
                        width: 36; height: 20; radius: 5
                        color: "transparent"
                        border.color: "#8e8e93"; border.width: 2
                        Rectangle {
                            x: 4; y: 4; height: 12; radius: 2
                            width: Math.max(2, (shell.width - 8) * battery.percentage)
                            color: battery.percentage <= 0.2 && battery.state !== UPowerDeviceState.Charging ? "#ff453a" : "white"
                        }
                    }
                    Rectangle {
                        anchors.left: shell.right; anchors.leftMargin: 1
                        anchors.verticalCenter: shell.verticalCenter
                        width: 3; height: 8; radius: 1.5
                        color: "#8e8e93"
                    }
                }
            }
        }

        SystemClock { id: clock; precision: SystemClock.Minutes }
    }
}
