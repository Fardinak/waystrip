import QtQuick

// The "strip" layout: status, then the control strip, which slides open over
// the status.
Item {
    Status {
        anchors { left: parent.left; top: parent.top; bottom: parent.bottom
                  right: controls.left; rightMargin: 18 }
        opacity: controls.expanded ? 0 : 1
        Behavior on opacity { NumberAnimation { duration: 160 } }
    }

    ControlStrip {
        id: controls
        fullWidth: parent.width
        anchors { right: parent.right; top: parent.top; bottom: parent.bottom }
    }
}
