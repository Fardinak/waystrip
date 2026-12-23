// Effects that Qt's software renderer leaves out: a square, masked to a circle.
import QtQuick
import QtQuick.Effects
import Quickshell

PanelWindow {
    anchors { left: true; right: true; top: true; bottom: true }
    color: "black"
    Rectangle { id: square; width: 60; height: 60; color: "#e05a9c"; visible: false; layer.enabled: true }
    Rectangle { id: circle; width: 60; height: 60; radius: 30; visible: false; layer.enabled: true }
    MultiEffect { x: 100; width: 60; height: 60; source: square; maskEnabled: true; maskSource: circle }
}
