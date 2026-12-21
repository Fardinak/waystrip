import QtQuick
import Quickshell
import Quickshell.Services.UPower
import qs.components

// The time, the weekday over the date, and the battery when there is one.
Item {
    readonly property var battery: UPower.displayDevice

    implicitWidth: content.implicitWidth

    Row {
        id: content
        anchors.verticalCenter: parent.verticalCenter
        spacing: 14

        Text {
            anchors.verticalCenter: parent.verticalCenter
            text: Qt.formatDateTime(clock.date, "HH:mm")
            color: "white"
            font.pixelSize: 32
            font.weight: Font.Medium
            font.features: ({ "tnum": 1 })
        }

        Column {
            anchors.verticalCenter: parent.verticalCenter
            spacing: -2

            Text {
                text: Qt.formatDateTime(clock.date, "dddd")
                color: "white"
                font.pixelSize: 16
                font.weight: Font.Medium
            }
            Text {
                text: Qt.formatDateTime(clock.date, "d MMMM")
                color: "#aeaeb2"
                font.pixelSize: 16
            }
        }

        BatteryIcon {
            visible: battery.ready && battery.isLaptopBattery
            anchors.verticalCenter: parent.verticalCenter
            upright: true
            // In whole percents. Batteries report full a few percent early.
            level: full ? 1 : Math.round(battery.percentage * 100) / 100
            charging: battery.state === UPowerDeviceState.Charging
            full: battery.state === UPowerDeviceState.FullyCharged && !UPower.onBattery
        }
    }

    SystemClock { id: clock; precision: SystemClock.Minutes }
}
