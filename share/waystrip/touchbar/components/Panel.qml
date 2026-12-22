import QtQuick

// Something to show in the strip's empty space, laid out by a PanelHost. It
// either has the space (`full`) or is down to `miniWidth`, one or two keys.
Item {
    id: panel

    // Has something to show.
    property bool active: false
    // Would use the whole space now; otherwise it stays small.
    property bool wantsFull: true
    // The highest that wants the space gets it.
    property int priority: 0
    property real miniWidth: 104

    // Set by the host.
    property bool shown: false
    property bool full: false

    // Asks for the space whatever the priorities, and gives it back.
    signal expand()
    signal collapse()
    // In use again: another panel no longer keeps the space it was tapped for.
    signal used()

    height: parent?.height ?? 0
    enabled: shown
    opacity: shown ? 1 : 0
    visible: opacity > 0
    Behavior on opacity { NumberAnimation { duration: 160 } }
    // A panel that appears does so in place.
    Behavior on x { enabled: panel.visible; NumberAnimation { duration: 220; easing.type: Easing.OutCubic } }
    Behavior on width { enabled: panel.visible; NumberAnimation { duration: 220; easing.type: Easing.OutCubic } }
}
