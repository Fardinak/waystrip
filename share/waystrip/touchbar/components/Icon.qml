import QtQuick

// An icon from icons/, by name.
Image {
    property string name
    property int size: 36

    width: size; height: size
    sourceSize: Qt.size(size, size)
    source: name ? Qt.resolvedUrl("../icons/" + name + ".svg") : ""
    smooth: true
}
