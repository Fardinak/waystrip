import QtQuick
import qs.services

// The play or pause icon. On the GPU, one turns into the other.
Item {
    id: icon

    property bool playing: false
    property int size: 36

    width: size; height: size

    Icon {
        visible: !SpotifyCanvas.gpu
        name: icon.playing ? "pause" : "play"
        size: icon.size
    }
    Loader {
        anchors.fill: parent
        active: SpotifyCanvas.gpu
        sourceComponent: ShaderEffect {
            property real playing: icon.playing ? 1 : 0
            Behavior on playing { NumberAnimation { duration: 220; easing.type: Easing.InOutCubic } }
            readonly property real unit: width / 24

            fragmentShader: Qt.resolvedUrl("../shaders/playpause.frag.qsb")
        }
    }
}
