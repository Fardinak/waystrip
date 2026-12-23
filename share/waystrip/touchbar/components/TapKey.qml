import QtQuick
import qs.services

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
    property real lit: key.down ? 1 : 0
    Behavior on lit { NumberAnimation { duration: key.down ? 0 : 160 } }
    readonly property color tint: SpotifyCanvas.mix(SpotifyCanvas.face, "#6e6e73", lit)
    color: SpotifyCanvas.frost ? "transparent" : tint

    // Square inner corners in a group.
    topLeftRadius: first ? radius : 0
    bottomLeftRadius: topLeftRadius
    topRightRadius: last ? radius : 0
    bottomRightRadius: topRightRadius

    Glass { shape: key; tint: key.tint }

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
