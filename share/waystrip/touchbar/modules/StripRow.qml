import QtQuick

// The "strip" layout: status, what's playing, then the control strip, which
// slides open over the other two.
Item {
    Status {
        id: status
        anchors { left: parent.left; top: parent.top; bottom: parent.bottom }
        width: implicitWidth
        opacity: controls.expanded ? 0 : 1
        Behavior on opacity { NumberAnimation { duration: 160 } }
    }

    // Fills the room between them. Measured from the collapsed strip, so it
    // fades out in place instead of being squeezed as the strip opens.
    MediaPanel {
        id: media
        shown: !controls.expanded
        anchors { left: status.right; leftMargin: 34; top: parent.top; bottom: parent.bottom
                  right: parent.right; rightMargin: controls.collapsedWidth + 28 }
    }

    ControlStrip {
        id: controls
        fullWidth: parent.width
        hidePlayPause: media.player !== null
        anchors { right: parent.right; top: parent.top; bottom: parent.bottom }
    }
}
