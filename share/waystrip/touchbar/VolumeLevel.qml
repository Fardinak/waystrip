import QtQuick
import Quickshell.Services.Pipewire

// The default speaker's volume, as a level for LevelSlider and SliderKey:
// value (0-1), set(value), muted, icon and ready.
Item {
    id: level

    readonly property PwNode node: Pipewire.defaultAudioSink
    readonly property bool ready: node?.audio != null
    readonly property real value: Math.max(0, Math.min(1, node?.audio?.volume ?? 0))
    readonly property bool muted: node?.audio?.muted ?? false
    readonly property string icon: muted ? "mute" : value < 0.5 ? "volume-down" : "volume-up"

    // Changing the volume unmutes, like the volume keys do.
    function set(v) {
        if (!ready)
            return
        node.audio.volume = Math.max(0, Math.min(1, v))
        if (muted)
            node.audio.muted = false
    }
    function toggleMute() {
        if (ready)
            node.audio.muted = !muted
    }
    // PipeWire tells us about changes; nothing to poll.
    function refresh() {}

    PwObjectTracker { objects: [level.node] }
}
