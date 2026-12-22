import QtQuick
import Quickshell.Services.Mpris

// The media player to show: whichever is playing. It sticks to one player
// while that one plays, and holds on to it for `keep` ms after it pauses, so
// it can be resumed. Null otherwise.
Item {
    id: root

    property int keep: 600000
    // Playing, or paused less than `linger` ms ago.
    property int linger: 8000
    readonly property bool current: player !== null && (playing.includes(player) || recent.running)
    property MprisPlayer player: null

    // playerctld only mirrors the other players.
    readonly property var playing: Mpris.players.values.filter(
        p => p.isPlaying && !p.dbusName.endsWith(".playerctld"))

    onPlayingChanged: update()
    Component.onCompleted: update()

    function update() {
        if (playing.length > 0) {
            forget.stop()
            recent.stop()
            if (!playing.includes(player))
                player = playing[0]
        } else if (!Mpris.players.values.includes(player)) {
            forget.stop()
            player = null
        } else if (!forget.running) {
            forget.start()
            recent.start()
        }
    }

    Timer { id: recent; interval: root.linger }
    Timer { id: forget; interval: root.keep; onTriggered: root.player = null }
}
