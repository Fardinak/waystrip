import QtQuick
import QtQuick.Shapes

// A battery filled to `level` (0-1), with a bolt while `charging` and a plug
// once `full` on external power. Drawn, not a font glyph, so it follows the
// charge exactly and never goes missing.
Item {
    id: root

    property real level: 1
    property bool charging: false
    property bool full: false
    // Stands on end, filling up from the bottom.
    property bool upright: false
    // Green on external power, yellow below 20%, red at 5% or less.
    property color color: charging || full ? "#30d158"
                        : level <= 0.05 ? "#ff453a"
                        : level < 0.2 ? "#ffd60a" : "white"
    readonly property color frame: Qt.alpha(color, 0.55)

    implicitWidth: upright ? 20 : 40
    implicitHeight: upright ? 40 : 20

    Item {
        id: body
        anchors.centerIn: parent
        width: root.upright ? root.height : root.width
        height: root.upright ? root.width : root.height
        rotation: root.upright ? -90 : 0

        Rectangle {
            id: outline
            width: body.width - 4; height: body.height
            radius: height * 0.3
            color: "transparent"
            border.color: root.frame; border.width: 2

            Rectangle {
                x: 4; y: 4
                width: Math.max(2, (outline.width - 8) * Math.max(0, Math.min(1, root.level)))
                height: outline.height - 8
                radius: Math.min(width / 2, 3)
                color: root.color
            }
        }

        Rectangle {
            anchors.left: outline.right; anchors.leftMargin: 1
            anchors.verticalCenter: outline.verticalCenter
            width: 3; height: body.height * 0.4; radius: 1.5
            color: root.frame
        }

        // White with a dark edge, to read over both the filled and the empty part.
        Shape {
            visible: root.charging || root.full
            anchors.centerIn: outline
            rotation: -body.rotation
            width: 10; height: 14
            scale: body.height / 12
            // The default renderer has no anti-aliasing without multisampling.
            preferredRendererType: Shape.CurveRenderer

            ShapePath {
                fillColor: "white"
                strokeColor: "#b0000000"; strokeWidth: 1
                joinStyle: ShapePath.RoundJoin
                PathSvg {
                    path: root.charging
                        ? "M6 .5 1.5 8H4.7L4 13.5 8.5 6H5.3z"
                        : "M2.6 1.5h1.5v2.7h1.8v-2.7h1.5v2.7h1.2v2.3a3.5 3.5 0 0 1-2.7 3.4V12.8h-1.8V9.9a3.5 3.5 0 0 1-2.7-3.4V4.2h1.2z"
                }
            }
        }
    }
}
