import QtQuick
import Quickshell
import Quickshell.Services.UPower

// The date and time, and the battery when there is one.
Item {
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
                    id: outline
                    width: 36; height: 20; radius: 5
                    color: "transparent"
                    border.color: "#8e8e93"; border.width: 2
                    Rectangle {
                        x: 4; y: 4; height: 12; radius: 2
                        width: Math.max(2, (outline.width - 8) * battery.percentage)
                        color: battery.percentage <= 0.2 && battery.state !== UPowerDeviceState.Charging ? "#ff453a" : "white"
                    }
                }
                Rectangle {
                    anchors.left: outline.right; anchors.leftMargin: 1
                    anchors.verticalCenter: outline.verticalCenter
                    width: 3; height: 8; radius: 1.5
                    color: "#8e8e93"
                }
            }
        }
    }

    SystemClock { id: clock; precision: SystemClock.Minutes }
}
