import QtQuick
import qs.services

// The current frame of `sheet`, one of SpotifyCanvas's clips, whose frames are all in
// one image below each other. Moving that image is all it takes for the next
// one, which is cheap to draw on the CPU.
Item {
    id: view

    property var sheet: null
    // All frames, placed so that the current one is in view.
    readonly property alias image: frames

    clip: true

    Image {
        id: frames
        x: Math.round((view.width - width) / 2)
        y: -SpotifyCanvas.frame * view.height
        source: view.sheet ? "file://" + view.sheet.path : ""
        asynchronous: true
        // Dozens of MB; don't keep those of earlier tracks.
        cache: false
        smooth: false
    }
}
