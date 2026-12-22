import QtQuick

// Looks like a Key, but runs QML when tapped instead of sending a key.
Rectangle {
    id: key

    property string icon
    property int iconSize: 36
    property string label
    property int labelSize: 21
    property string labelFamily: Qt.application.font.family
    property color labelColor: "white"
    // Rounded corners only on the outer ends of a group.
    property bool first: true
    property bool last: true
    readonly property bool down: touch.pressed

    signal tapped()

    implicitWidth: 104
    implicitHeight: 60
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

    Text {
        visible: text !== ""
        anchors.centerIn: parent
        width: parent.width - 12
        horizontalAlignment: Text.AlignHCenter
        fontSizeMode: Text.HorizontalFit
        minimumPixelSize: 14
        text: key.label
        textFormat: Text.PlainText
        color: key.labelColor
        elide: Text.ElideRight
        font.family: key.labelFamily
        font.pixelSize: key.labelSize
        font.weight: Font.Medium
    }

    TapHandler {
        id: touch
        gesturePolicy: TapHandler.WithinBounds
        onTapped: key.tapped()
    }
}
