import QtQuick
import qs.services

// Frosted glass: the clip behind the whole bar, blurred, with `tint` over it.
// Put it first in the Rectangle it stands in for, `shape`, whose corners it
// takes, and make that see-through while SpotifyCanvas.frost is set; without
// it there is no glass. It hides what else is behind it.
//
// It blurs straight from the image with all frames. A blurred copy to share
// (ShaderEffectSource, MultiEffect) makes Qt draw the bar twice for each frame.
Loader {
    id: glass

    required property Rectangle shape
    property color tint: SpotifyCanvas.face

    anchors.fill: parent
    active: SpotifyCanvas.frost !== null
    sourceComponent: ShaderEffect {
        readonly property Image frames: SpotifyCanvas.frost
        readonly property size sheet: Qt.size(frames?.width ?? 1, frames?.height ?? 1)
        readonly property point origin: Qt.point(-(frames?.x ?? 0), -(frames?.y ?? 0))
        readonly property size bar: Qt.size(frames?.parent.width ?? 1, frames?.parent.height ?? 1)

        readonly property real strength: SpotifyCanvas.strength
        readonly property color tint: glass.tint
        readonly property size size: Qt.size(width, height)
        readonly property vector4d radii: Qt.vector4d(glass.shape.topLeftRadius, glass.shape.topRightRadius,
                                                      glass.shape.bottomRightRadius, glass.shape.bottomLeftRadius)

        vertexShader: Qt.resolvedUrl("../shaders/glass.vert.qsb")
        fragmentShader: Qt.resolvedUrl("../shaders/glass.frag.qsb")
    }
}
