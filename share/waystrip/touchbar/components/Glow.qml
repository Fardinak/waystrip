import QtQuick
import qs.services

// Light under the finger on a key, `shape`: it follows `at` while `down`, then
// spreads and fades. Put it between the key's face and what is on it. GPU only.
Loader {
    id: glow

    required property Rectangle shape
    property bool down: false
    // Where the finger is. Where it was last, once it has lifted.
    property point at

    property real amount: down ? 1 : 0
    Behavior on amount { NumberAnimation { duration: glow.down ? 60 : 450; easing.type: Easing.OutQuad } }

    anchors.fill: parent
    active: SpotifyCanvas.gpu && amount > 0
    sourceComponent: ShaderEffect {
        readonly property real amount: 0.42 * glow.amount
        readonly property real reach: 60 - 24 * glow.amount
        readonly property point at: glow.at
        readonly property size size: Qt.size(width, height)
        readonly property vector4d radii: Qt.vector4d(glow.shape.topLeftRadius, glow.shape.topRightRadius,
                                                      glow.shape.bottomRightRadius, glow.shape.bottomLeftRadius)

        fragmentShader: Qt.resolvedUrl("../shaders/glow.frag.qsb")
    }
}
