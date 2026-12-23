import QtQuick
import qs.services

// A slider for one level, such as volume or brightness. It only shows
// `value` and reports where it is touched through `moved`, so what it
// controls is up to whoever uses it. Touches on it never reach what's
// underneath.
Rectangle {
    id: slider

    property real value: 0
    property string icon
    // Greys the slider out, as when the sound is muted.
    property bool muted: false
    property bool ready: true
    // Shows the knob as held; also true while it is touched directly.
    property bool active: false
    readonly property bool touched: area.pressed

    // Touched at, or dragged to, `value` (0-1).
    signal moved(real value)
    signal released()

    function valueAt(x) {
        return Math.max(0, Math.min(1, (x - track.x - 13) / (track.width - 26)))
    }

    implicitWidth: 460
    implicitHeight: 60
    radius: 10
    readonly property bool frosted: SpotifyCanvas.frost !== null
    color: frosted ? "transparent" : "#1c1c1e"
    border.color: "#3a3a3c"
    border.width: frosted ? 0 : 1
    opacity: ready ? 1 : 0.4

    Glass { shape: slider; tint: SpotifyCanvas.blend("#1c1c1e", "#b31c1c1e") }

    Icon {
        id: symbol
        anchors { left: parent.left; leftMargin: 16; verticalCenter: parent.verticalCenter }
        name: slider.icon
        size: 28
        opacity: 0.85
    }

    Text {
        id: readout
        anchors { right: parent.right; rightMargin: 16; verticalCenter: parent.verticalCenter }
        width: 40
        horizontalAlignment: Text.AlignRight
        text: Math.round(slider.value * 100)
        color: slider.muted ? "#636366" : "#d1d1d6"
        font.pixelSize: 19
        font.weight: Font.Medium
        font.features: ({ "tnum": 1 })
    }

    Item {
        id: track
        anchors { left: symbol.right; leftMargin: 16; right: readout.left; rightMargin: 16
                  verticalCenter: parent.verticalCenter }
        height: 26

        // The groove, filled up to the knob's centre.
        Rectangle {
            anchors.verticalCenter: parent.verticalCenter
            width: parent.width; height: 6; radius: 3
            color: "#48484a"
            Rectangle {
                width: knob.x + knob.width / 2
                height: parent.height; radius: parent.radius
                color: slider.muted ? "#8e8e93" : "white"
            }
        }

        Rectangle {
            id: knob
            anchors.verticalCenter: parent.verticalCenter
            width: slider.active || slider.touched ? 30 : 26
            Behavior on width { enabled: SpotifyCanvas.gpu; NumberAnimation { duration: 140; easing.type: Easing.OutBack } }
            height: width; radius: width / 2
            x: slider.value * (track.width - 26) + 13 - width / 2
            color: slider.muted ? "#aeaeb2" : "white"
            border.color: "#1c1c1e"; border.width: 3
        }
    }

    // A MouseArea rather than pointer handlers: it accepts the touch, so
    // nothing underneath sees it.
    MouseArea {
        id: area
        anchors.fill: parent
        preventStealing: true
        onPressed: mouse => slider.moved(slider.valueAt(mouse.x))
        onPositionChanged: mouse => slider.moved(slider.valueAt(mouse.x))
        onReleased: slider.released()
        onCanceled: slider.released()
    }
}
