import QtQuick

// Looks like a Key, but runs QML when tapped instead of sending a key.
Rectangle {
    id: key

    property string icon
    property int iconSize: 36
    // Rounded corners only on the outer ends of a group.
    property bool first: true
    property bool last: true
    readonly property bool down: touch.pressed

    signal tapped()

    implicitWidth: 104
    implicitHeight: 52
    radius: 10
    color: key.down ? "#6e6e73" : "#2c2c2e"
    Behavior on color { ColorAnimation { duration: key.down ? 0 : 160 } }

    Rectangle {
        visible: !key.first
        color: key.color
        width: key.radius; height: key.height
        anchors.left: parent.left
    }
    Rectangle {
        visible: !key.last
        color: key.color
        width: key.radius; height: key.height
        anchors.right: parent.right
    }

    Icon { anchors.centerIn: parent; name: key.icon; size: key.iconSize }

    TapHandler {
        id: touch
        gesturePolicy: TapHandler.WithinBounds
        onTapped: key.tapped()
    }
}
