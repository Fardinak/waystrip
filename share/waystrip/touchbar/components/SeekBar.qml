import QtQuick
import Quickshell.Services.Mpris
import qs

// Where `player` is in the track, as a fill over the whole item with the times
// at its right; put other content on top. Slide on it to seek, if the player
// allows.
Item {
    id: bar

    property MprisPlayer player
    // How much of a clip there is underneath, 0 to 1: let it show through.
    property real overClip: 0
    readonly property real length: player?.length ?? 0
    readonly property bool seekable: (player?.canSeek ?? false) && (player?.positionSupported ?? false)
    // How much of the right side the times take.
    readonly property real timesWidth: times.width + times.anchors.rightMargin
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

    Rectangle {
        id: fill
        width: bar.width * bar.progress
        height: parent.height
        color: area.pressed ? "#5c5c60" : "#48484a"
        opacity: 1 - bar.overClip
    }
    // Over a clip, what is left of the track is darker instead.
    Rectangle {
        visible: bar.overClip > 0
        opacity: bar.overClip
        anchors { left: fill.right; right: parent.right; top: parent.top; bottom: parent.bottom }
        color: area.pressed ? "#8c000000" : "#73000000"
    }
    Rectangle {
        x: Math.max(0, Math.min(bar.width - width, fill.width - width / 2))
        width: area.pressed ? 5 : 3
        height: parent.height
        color: "white"
    }

    Text {
        id: times
        anchors { right: parent.right; rightMargin: 18; verticalCenter: parent.verticalCenter }
        text: bar.time(bar.progress * bar.length) + " / " + bar.time(bar.length)
        color: "#d1d1d6"
        font.pixelSize: 17
        font.weight: Font.Medium
        font.features: ({ "tnum": 1 })
    }

    MouseArea {
        id: area
        anchors.fill: parent
        enabled: bar.seekable
        preventStealing: true
        function aim(x) { bar.target = Math.max(0, Math.min(1, x / width)) }
        onPressed: mouse => aim(mouse.x)
        onPositionChanged: mouse => aim(mouse.x)
        onReleased: if (bar.player) bar.player.position = bar.target * bar.length
    }
}
