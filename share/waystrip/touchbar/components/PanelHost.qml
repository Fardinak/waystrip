import QtQuick

// Shares the strip's empty space between Panels: one gets it, the others
// shrink to a few keys beside it, in the order they're declared, so each is
// always found in the same place. A panel asked for with a tap comes before
// all others. Nothing moves while a finger is on the panels.
Item {
    id: host

    property int spacing: 20
    // How long a tapped panel keeps the space if it has no use for it itself.
    property int pinTimeout: 10000

    property Item pinned: null
    readonly property var list: children.filter(c => c.wantsFull !== undefined)
    readonly property Item best: list.filter(p => p.active && p.wantsFull)
        .reduce((a, b) => a && a.priority >= b.priority ? a : b, null)
    readonly property Item wanted: pinned?.active ? pinned : best
    // Everything the layout depends on.
    readonly property string layout: width + " " + list.indexOf(wanted) + " "
        + list.map(p => p.active ? p.miniWidth : "-").join()

    // Lets short changes pass, such as going from one window to the next.
    onLayoutChanged: settle.restart()
    Timer { id: settle; interval: 150; onTriggered: if (!touch.active) host.arrange() }
    PointHandler {
        id: touch
        acceptedDevices: PointerDevice.AllDevices
        onActiveChanged: {
            settle.restart()
            if (unpin.running) unpin.restart()
        }
    }
    Timer { id: unpin; interval: host.pinTimeout; onTriggered: touch.active ? restart() : host.pinned = null }

    // It would get the space anyway: back to the priorities from here on.
    onBestChanged: if (best === pinned) pinned = null

    function pin(panel) {
        pinned = panel === best ? null : panel
        unpin.running = pinned !== null && !pinned.wantsFull
        settle.stop()
        arrange()
    }

    function arrange() {
        const active = list.filter(p => p.active)
        const minis = active.filter(p => p !== wanted)
        let x = 0
        for (const p of active) {
            const w = p === wanted
                ? width - minis.reduce((sum, m) => sum + m.miniWidth + spacing, 0) : p.miniWidth
            p.x = x
            p.width = w
            x += w + spacing
        }
        for (const p of list) {
            p.full = p === wanted
            p.shown = p.active
        }
    }

    Component.onCompleted: {
        for (const p of list) {
            p.expand.connect(() => pin(p))
            p.used.connect(() => { if (pinned !== p) pinned = null })
            p.collapse.connect(() => { if (pinned === p) pin(null) })
        }
        arrange()
    }
}
