pragma Singleton

import QtQuick
import Quickshell
import Quickshell.Io
import Quickshell.Services.Mpris
import Quickshell.Services.UPower
import qs

// Spotify's Canvas, the looping clip of the track that plays, as frames to show
// behind the bar (see components/CanvasClip.qml, scripts/canvas.py). To switch:
//
//   qs -p ~/.config/quickshell/touchbar ipc --any-display call canvas set full
Singleton {
    id: root

    // "bar"   behind the seek bar
    // "full"  behind the whole Touch Bar, whose keys then let a little of it through
    // "off"
    property string mode: "off"
    property int fps: 15
    // Off in the power saver profile, whatever the mode; nothing is downloaded then either.
    readonly property bool saving: PowerProfiles.profile === PowerProfile.PowerSaver

    // Set by the MediaPanel: what it shows, and whether the clip is on screen there.
    property MprisPlayer player: null
    property bool inBar: false

    // The id is an object path in a wrapper, or a string as Spotify sends it.
    readonly property string track:
        /\/com\/spotify\/track\/(\w{22})\b/.exec(String(player?.metadata["mpris:trackid"] ?? ""))?.[1] ?? ""
    // By width: { path, frames }. Empty until there is a clip for the track.
    property var clips: ({})
    // Covers the seek bar at its widest, without the status.
    readonly property int barSpan: 1280
    readonly property var barClip: mode === "bar" ? clips[gpu ? 1080 : barSpan] ?? null : null
    readonly property var fullClip: mode === "full" ? clips[gpu ? 1080 : 2008] ?? null : null

    // Set by the window, once it knows what draws it: "gpu" or "software".
    property string renderer: ""
    readonly property bool gpu: renderer === "gpu"
    // The GPU scales the clip, as wide as Spotify has it and just high enough
    // for the seek bar. The software renderer needs an image for each width.
    readonly property var sizes: gpu ? ["1080x52"] : [barSpan + "x60", "2008x60"]
    // The clip is behind everything: leave out other backgrounds.
    readonly property bool behind: fullClip !== null

    // The image behind the bar, while keys are frosted glass over it
    // (components/Glass.qml). Set by the window.
    property Image frost: null

    // Keys let some of it through then. Blurred, it can be more without
    // getting in the way of what is on them.
    readonly property color face: frost ? "#a62c2c2e" : behind ? "#d92c2c2e" : "#2c2c2e"

    property int frame: 0
    readonly property int frames: (barClip ?? fullClip)?.frames ?? 0
    Timer {
        interval: 1000 / root.fps
        repeat: true
        running: root.frames > 1 && Strip.display && (root.player?.isPlaying ?? false) && (root.behind || root.inBar)
        onTriggered: root.frame = (root.frame + 1) % root.frames
    }

    readonly property string wanted: mode !== "off" && !saving && track && renderer ? track + " " + fps + " " + renderer : ""
    onWantedChanged: find()
    Component.onCompleted: find()

    function find() {
        clips = {}
        frame = 0
        if (finder.running) {
            // Starts again for the new track once it has stopped.
            finder.running = false
        } else if (wanted) {
            finder.wanted = wanted
            finder.running = true
        }
    }

    Process {
        id: finder
        property string wanted
        command: ["python3", Quickshell.shellPath("scripts/canvas.py"), root.track, Quickshell.cachePath("canvas"),
                  String(root.fps), ...root.sizes]
        stdout: StdioCollector {
            onStreamFinished: {
                if (finder.wanted !== root.wanted || !text.trim())
                    return
                try {
                    root.clips = JSON.parse(text)
                } catch (e) {
                    console.warn("canvas:", e)
                }
            }
        }
        onExited: if (wanted !== root.wanted) Qt.callLater(root.find)
    }

    IpcHandler {
        target: "canvas"
        function set(mode: string): string {
            if (!["bar", "full", "off"].includes(mode))
                return "one of: bar, full, off"
            root.mode = mode
            return mode
        }
        function rate(fps: int): string {
            root.fps = Math.max(1, Math.min(30, fps))
            return String(root.fps)
        }
        function status(): string {
            return JSON.stringify({ mode: root.mode, saving: root.saving, fps: root.fps, track: root.track, frame: root.frame,
                                    frames: root.frames, clips: root.clips, inBar: root.inBar, display: Strip.display })
        }
    }
}
