import QtQuick
import Quickshell
import Quickshell.Services.UPower
import qs.components

// The date and time, and the battery when there is one.
Item {
    readonly property var battery: UPower.displayDevice

    implicitWidth: content.implicitWidth

    Row {
        id: content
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

            BatteryIcon {
                anchors.verticalCenter: parent.verticalCenter
                // Rounded like the text, so the colours change with it.
                // Batteries report full a few percent early.
                level: full ? 1 : Math.round(battery.percentage * 100) / 100
                charging: battery.state === UPowerDeviceState.Charging
                full: battery.state === UPowerDeviceState.FullyCharged && !UPower.onBattery
            }
        }
    }

    SystemClock { id: clock; precision: SystemClock.Minutes }
}
