import QtQuick
import QtQuick.Layouts

// Keys joined into one rounded group. `keys` is a list of { name, icon }.
Row {
    id: group

    property var keys: []
    // A key went down or up.
    signal activity()

    Layout.fillHeight: true
    spacing: 3

    Repeater {
        model: group.keys
        Key {
            required property var modelData
            required property int index
            name: modelData.name
            icon: modelData.icon
            height: parent.height
            first: index === 0
            last: index === group.keys.length - 1
            onDownChanged: group.activity()
        }
    }
}
