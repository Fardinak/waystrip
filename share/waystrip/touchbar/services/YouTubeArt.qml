import QtQuick
import Quickshell
import Quickshell.Io

// Artwork for the YouTube video at `url`: its thumbnail, or its channel's image
// for a short or a video without one. See scripts/youtube-art.py. YouTube Music
// is left out: it has album covers. YouTube is sent the video's id as soon as
// `url` is one, so leave it empty to look nothing up.
Item {
    id: root

    property string url: ""

    // The video's id, with " short" after it for a short. In one property, as
    // others that depend on `url` may not have followed yet when it changes.
    readonly property string wanted: {
        const match = /^https?:\/\/(?:www\.|m\.)?youtube\.com\/(watch\/?\?(?:[^#]*&)?v=|shorts\/|live\/)([\w-]{11})(?![\w-])/.exec(url)
        return match ? match[2] + (match[1] === "shorts/" ? " short" : "") : ""
    }
    // An image source, or empty until it is found. The file is named after its
    // video, so one that is found late never shows for the next video.
    readonly property string image: found() ? "file://" + path : ""
    property string path: ""
    // 16:9 rather than square. Already before the thumbnail is found, so that
    // the artwork only changes its shape if there turns out to be none.
    readonly property bool wide: wanted !== "" && !wanted.endsWith(" short") && !path.endsWith("/" + wanted + "-channel.jpg")

    property int failures: 0
    onWantedChanged: { failures = 0; find() }
    Component.onCompleted: find()

    // Not `image`, which may not have followed yet either.
    function found() {
        const [video, short] = wanted.split(" ")
        return video !== "" && (path.endsWith("/" + video + "-channel.jpg") || !short && path.endsWith("/" + video + ".jpg"))
    }

    function find() {
        retry.stop()
        if (finder.running) {
            // Starts again for the new video once it has stopped.
            if (finder.wanted !== wanted) {
                finder.stopped = true
                finder.running = false
            }
        } else if (wanted && !found()) {
            finder.wanted = wanted
            finder.stopped = false
            finder.running = true
        }
    }

    // After 1, 2, 4... minutes, such as when offline.
    Timer { id: retry; interval: 60000 * Math.pow(2, Math.min(root.failures - 1, 6)); onTriggered: root.find() }

    Process {
        id: finder
        property string wanted
        property bool stopped: false
        command: ["python3", Quickshell.shellPath("scripts/youtube-art.py"), wanted.split(" ")[0], Quickshell.cachePath("youtube-art"),
                  ...wanted.split(" ").slice(1)]
        stdout: StdioCollector { onStreamFinished: if (text.trim()) root.path = text.trim() }
        onExited: code => {
            if (stopped) {
                Qt.callLater(root.find)
            } else if (code !== 0) {
                root.failures++
                retry.start()
            }
        }
    }
}
