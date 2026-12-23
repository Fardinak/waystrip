import QtQuick

// Draws `source`, an Image that may be hidden, cropped to fill this item and
// with rounded corners. GPU only.
ShaderEffect {
    property Image source
    property real topLeftRadius: 0
    property real topRightRadius: 0
    property real bottomRightRadius: 0
    property real bottomLeftRadius: 0

    readonly property size size: Qt.size(width, height)
    readonly property vector4d radii: Qt.vector4d(topLeftRadius, topRightRadius, bottomRightRadius, bottomLeftRadius)
    // The part of the image that shows, as a fraction of its sides.
    readonly property size part: {
        const image = source.implicitWidth / source.implicitHeight, item = width / height
        return image > item ? Qt.size(item / image, 1) : Qt.size(1, image / item)
    }

    fragmentShader: Qt.resolvedUrl("../shaders/rounded.frag.qsb")
}
