import QtQuick
import QtQuick.Layouts
import qs.components

// Shown while Fn is held: F1-F12 share the row evenly.
RowLayout {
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
