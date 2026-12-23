import QtQuick
import qs.services

// The current frame of `sheet`, one of SpotifyCanvas's clips, whose frames are all in
// one image below each other. Moving that image is all it takes for the next
// one, which is cheap to draw on the CPU.
Item {
    id: view

    property var sheet: null
    // How wide the clip is drawn; what doesn't fit is cut off evenly.
    property real span: width
    // All frames, placed so that the current one is in view.
    readonly property alias image: frames

    clip: true
    opacity: SpotifyCanvas.strength

    Binding {
        when: view.sheet !== null
        target: SpotifyCanvas
        property: "loaded"
        value: frames.status === Image.Ready
    }

    Image {
        id: frames
        // The software renderer gets images that need no scaling.
        readonly property real zoom: implicitWidth > 0 ? view.span / implicitWidth : 1
        readonly property real step: implicitHeight * zoom / (view.sheet?.frames ?? 1)

        width: implicitWidth * zoom
        height: implicitHeight * zoom
        x: Math.round((view.width - width) / 2)
        y: (view.height - step) / 2 - SpotifyCanvas.frame * step
        source: view.sheet ? "file://" + view.sheet.path : ""
        asynchronous: true
        // Dozens of MB; don't keep those of earlier tracks.
        cache: false
        smooth: zoom !== 1
    }
}
