import QtQuick
import Quickshell.Services.Mpris
import qs

// Where `player` is in the track. Slide on it to seek, if the player allows.
Item {
    id: bar

    property MprisPlayer player
    readonly property real length: player?.length ?? 0
    readonly property bool seekable: (player?.canSeek ?? false) && (player?.positionSupported ?? false)
    // Where the finger is (0-1); the player only seeks once it lifts.
    property real target: 0
    readonly property real progress: area.pressed ? target
        : length > 0 ? Math.max(0, Math.min(1, (player?.position ?? 0) / length)) : 0

    function time(seconds) {
        const s = Math.max(0, Math.floor(seconds))
        const h = Math.floor(s / 3600)
        const m = Math.floor(s / 60) % 60
        return (h > 0 ? h + ":" + String(m).padStart(2, "0") : m) + ":" + String(s % 60).padStart(2, "0")
    }

    // The position moves without notice; ask for it again every second.
    Timer {
        interval: 1000
        repeat: true
        triggeredOnStart: true
        running: bar.visible && Strip.display && (bar.player?.isPlaying ?? false)
        onTriggered: bar.player.positionChanged()
    }

    component Time: Text {
        anchors.verticalCenter: parent.verticalCenter
        // Fixed, so the groove doesn't move as the digits change.
        width: bar.length >= 3600 ? 70 : 48
        color: "#aeaeb2"
        font.pixelSize: 17
        font.weight: Font.Medium
        font.features: ({ "tnum": 1 })
    }

    Time {
        id: elapsed
        anchors.left: parent.left
        horizontalAlignment: Text.AlignRight
        text: bar.time(bar.progress * bar.length)
    }
    Time {
        id: total
        anchors.right: parent.right
        text: bar.time(bar.length)
    }

    Rectangle {
        id: groove
        anchors { left: elapsed.right; leftMargin: 12; right: total.left; rightMargin: 12
                  verticalCenter: parent.verticalCenter }
        height: area.pressed ? 10 : 6
        radius: height / 2
        color: "#48484a"
        Rectangle {
            width: Math.max(height, parent.width * bar.progress)
            height: parent.height; radius: parent.radius
            color: "white"
        }
    }

    MouseArea {
        id: area
        anchors.fill: parent
        enabled: bar.seekable
        preventStealing: true
        function aim(x) { bar.target = Math.max(0, Math.min(1, (x - groove.x) / groove.width)) }
        onPressed: mouse => aim(mouse.x)
        onPositionChanged: mouse => aim(mouse.x)
        onReleased: if (bar.player) bar.player.position = bar.target * bar.length
    }
}
