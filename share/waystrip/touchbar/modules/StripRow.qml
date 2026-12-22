import QtQuick
import qs.components

// The "strip" layout: status, the panels, then the control strip, which slides
// open over the other two.
Item {
    id: row

    property bool showStatus: true
    property bool emoji: false
    property bool suggestions: false
    property string languages: "en_US"

    Status {
        id: status
        visible: row.showStatus
        anchors { left: parent.left; top: parent.top; bottom: parent.bottom }
        width: visible ? implicitWidth : 0
        opacity: controls.expanded ? 0 : 1
        Behavior on opacity { NumberAnimation { duration: 160 } }
    }

    // Fills the room between them. Measured from the collapsed strip, so it
    // fades out in place instead of being squeezed as the strip opens.
    PanelHost {
        enabled: !controls.expanded
        opacity: enabled ? 1 : 0
        visible: opacity > 0
        Behavior on opacity { NumberAnimation { duration: 160 } }
        anchors { left: status.right; leftMargin: row.showStatus ? 34 : 0; top: parent.top; bottom: parent.bottom
                  right: parent.right; rightMargin: controls.collapsedWidth + 28 }

        MediaPanel { priority: 1 }
        WritingPanel { emoji: row.emoji; suggestions: row.suggestions; languages: row.languages }
    }

    ControlStrip {
        id: controls
        fullWidth: parent.width
        anchors { right: parent.right; top: parent.top; bottom: parent.bottom }
    }
}
