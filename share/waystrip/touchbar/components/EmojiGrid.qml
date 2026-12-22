import QtQuick
import Quickshell
import Quickshell.Io

// Every emoji in one row to swipe through, the ones used last first. The key
// at its right jumps to a category.
Item {
    id: grid

    signal picked(string emoji)

    // The system's default emoji font (`fc-match emoji`). Asked for by name,
    // as Qt may otherwise pick another. It can't draw OpenMoji Color.
    readonly property string family: "emoji"

    property var groups: []
    property var recent: []
    property bool choosing: false
    // As it was when the grid opened, so nothing moves while picking.
    property var before: []
    readonly property var all: before.concat(...groups.map(g => g.emoji))

    onVisibleChanged: if (visible) reset()
    function reset() {
        before = recent
        choosing = false
        list.positionViewAtBeginning()
    }

    function pick(emoji) {
        recent = [emoji].concat(recent.filter(e => e !== emoji)).slice(0, 24)
        store.setText(JSON.stringify(recent))
        picked(emoji)
    }
    function jump(group) {
        choosing = false
        let index = before.length
        for (let i = 0; i < group; i++)
            index += groups[i].emoji.length
        list.positionViewAtIndex(index, ListView.Beginning)
    }

    FileView {
        path: Quickshell.shellPath("data/emoji.json")
        onLoaded: { grid.groups = JSON.parse(text()); grid.reset() }
    }
    FileView {
        id: store
        path: Quickshell.statePath("recent-emoji.json")
        printErrors: false
        onLoaded: {
            try { grid.recent = JSON.parse(text()) } catch (e) {}
            grid.reset()
        }
    }

    Rectangle {
        anchors { left: parent.left; right: category.left; rightMargin: 3; top: parent.top; bottom: parent.bottom }
        radius: 10
        color: "#1c1c1e"

        // Squared off where the key joins on.
        Rectangle {
            anchors { right: parent.right; top: parent.top; bottom: parent.bottom }
            width: parent.radius
            color: parent.color
        }

        component Cell: Item {
            id: cell
            property string emoji
            signal tapped()
            height: parent?.height ?? 0
            Rectangle {
                anchors { fill: parent; margins: 2 }
                radius: 8
                color: "#6e6e73"
                visible: tap.pressed
            }
            Text { anchors.centerIn: parent; text: cell.emoji; font.family: grid.family; font.pixelSize: 32 }
            TapHandler { id: tap; onTapped: cell.tapped() }
        }

        ListView {
            id: list
            anchors { fill: parent; leftMargin: 6 }
            visible: !grid.choosing
            orientation: ListView.Horizontal
            clip: true
            boundsBehavior: Flickable.StopAtBounds
            model: grid.all
            delegate: Cell {
                required property string modelData
                width: 64
                emoji: modelData
                onTapped: grid.pick(modelData)
            }
        }

        Row {
            id: categories
            anchors { fill: parent; leftMargin: 6 }
            visible: grid.choosing
            Repeater {
                model: grid.groups
                Cell {
                    required property var modelData
                    required property int index
                    width: categories.width / grid.groups.length
                    emoji: modelData.emoji[0]
                    onTapped: grid.jump(index)
                }
            }
        }
    }

    TapKey {
        id: category
        anchors { right: parent.right; top: parent.top; bottom: parent.bottom }
        width: 84
        first: false; last: false
        icon: "categories"
        iconSize: 30
        onTapped: grid.choosing = !grid.choosing
    }
}
