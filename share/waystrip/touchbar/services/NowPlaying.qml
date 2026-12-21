import QtQuick
import Quickshell.Services.Mpris

// The media player to show: whichever is playing. It sticks to one player
// while that one plays, and holds on to it for `linger` ms after it pauses,
// so it can be resumed and doesn't flicker between tracks. Null otherwise.
Item {
    id: root

    property int linger: 8000
    property MprisPlayer player: null

    // playerctld only mirrors the other players.
    readonly property var playing: Mpris.players.values.filter(
        p => p.isPlaying && !p.dbusName.endsWith(".playerctld"))

    onPlayingChanged: update()
    Component.onCompleted: update()

    function update() {
        if (playing.length > 0) {
            forget.stop()
            if (!playing.includes(player))
                player = playing[0]
        } else if (!Mpris.players.values.includes(player)) {
            forget.stop()
            player = null
        } else if (!forget.running) {
            forget.start()
        }
    }

    Timer { id: forget; interval: root.linger; onTriggered: root.player = null }
}
