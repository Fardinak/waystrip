import QtQuick
import Quickshell
import Quickshell.Io
import qs.services

// Every emoji in one row to swipe through, in sections: those found for the
// word being typed, the most used, then each category. The key at its right
// shows the section in view, and opens a row of them to jump to.
Item {
    id: grid

    // Emoji picked from the found ones take the place of the word.
    signal picked(string emoji, bool found)

    // The system's default emoji font (`fc-match emoji`). Asked for by name,
    // as Qt may otherwise pick another. It can't draw OpenMoji Color.
    readonly property string family: "emoji"

    // The word being typed, and the emoji found for it, best first: those it
    // is a whole word of first, then those with a word that starts with it.
    property string query
    property var found: []
    property int whole: 0

    property var groups: []
    // How much each emoji was used: a pick adds 1, and each pick shrinks every
    // other score a little, so habits outlast a one-off but fade if dropped.
    property var scores: ({})
    readonly property var used: Object.keys(scores).sort((a, b) => scores[b] - scores[a])
    readonly property real fade: 0.95
    readonly property int keep: 24

    property bool choosing: false
    // The sections as when the grid opened, so nothing moves while picking:
    // [{key, title, icon, start}].
    property var sections: []
    property string current

    onVisibleChanged: if (visible) reset()
    // Typing with it open.
    onQueryChanged: if (visible && query !== "") Qt.callLater(reset)

    // `list`, those used most first, keeping the order of the rest.
    function rank(list) {
        return list.map((e, i) => [e, i])
            .sort((a, b) => (scores[b[0]] ?? 0) - (scores[a[0]] ?? 0) || a[1] - b[1])
            .map(p => p[0])
    }

    function use(emoji) {
        const next = {}
        for (const e in scores)
            next[e] = scores[e] * fade
        next[emoji] = (next[emoji] ?? 0) + 1
        // A new emoji outranks the least used, so it gets a chance to stay.
        const kept = Object.keys(next).sort((a, b) => next[b] - next[a])
        const trimmed = {}
        for (const e of kept.filter(e => e !== emoji).slice(0, keep - 1).concat([emoji]))
            trimmed[e] = next[e]
        scores = trimmed
        store.setText(JSON.stringify(scores))
    }

    function pick(emoji, section) {
        use(emoji)
        picked(emoji, section === "found")
    }

    // Short names and icons for Unicode's categories.
    readonly property var names: ({
        "Smileys & Emotion": ["Smileys", "smileys"], "People & Body": ["People", "people"],
        "Animals & Nature": ["Nature", "nature"], "Food & Drink": ["Food", "food"],
        "Travel & Places": ["Travel", "travel"], "Activities": ["Activities", "activities"],
        "Objects": ["Objects", "objects"], "Symbols": ["Symbols", "symbols"], "Flags": ["Flags", "flags"]
    })

    function reset() {
        const all = [], sections = []
        function add(key, title, icon, list) {
            if (!list.length)
                return
            sections.push({ key: key, title: title, icon: icon, start: all.length })
            for (const e of list)
                all.push({ emoji: e, section: key })
        }
        if (found.length)
            add("found", "“" + query + "”", "emoji-search",
                rank(found.slice(0, whole)).concat(rank(found.slice(whole))))
        add("used", "Most used", "emoji-used", used)
        groups.forEach((g, i) => {
            const [title, icon] = names[g.name] ?? [g.name, "categories"]
            add(String(i), title, "emoji-" + icon, g.emoji)
        })
        grid.sections = sections
        emoji.clear()
        emoji.append(all)
        choosing = false
        current = sections.length ? sections[0].key : ""
        list.positionViewAtBeginning()
    }

    function section(key) {
        return sections.find(s => s.key === key)
    }

    function jump(key) {
        choosing = false
        const target = section(key)
        if (!target)
            return
        current = key
        if (target.start === 0) {
            list.positionViewAtBeginning()
            return
        }
        // With the divider before its first emoji.
        list.positionViewAtIndex(target.start, ListView.Beginning)
    }

    // The section at the left edge, once its first emoji gets there.
    function follow() {
        for (const x of [1, 64, 160, 260]) {
            const index = list.indexAt(list.contentX + x, list.height / 2)
            if (index >= 0) {
                current = emoji.get(index).section
                return
            }
        }
    }

    ListModel { id: emoji }

    FileView {
        path: Quickshell.shellPath("data/emoji.json")
        onLoaded: { grid.groups = JSON.parse(text()); grid.reset() }
    }
    FileView {
        id: store
        path: Quickshell.statePath("recent-emoji.json")
        printErrors: false
        onLoaded: {
            try {
                const saved = JSON.parse(text())
                // Was a list, the last used first.
                if (Array.isArray(saved)) {
                    const scores = {}
                    saved.forEach((e, i) => scores[e] = Math.pow(grid.fade, i))
                    grid.scores = scores
                } else {
                    grid.scores = saved
                }
            } catch (e) {}
            grid.reset()
        }
    }

    Rectangle {
        id: box
        anchors { left: parent.left; right: category.left; rightMargin: 3; top: parent.top; bottom: parent.bottom }
        radius: 10
        // Squared off where the key joins on.
        topRightRadius: 0
        bottomRightRadius: 0
        readonly property color tint: SpotifyCanvas.blend("#1c1c1e", SpotifyCanvas.face)
        color: SpotifyCanvas.frost ? "transparent" : tint

        Glass { shape: box; tint: box.tint }

        component Cell: Item {
            id: cell
            property string emoji
            property string icon
            property bool chosen: false
            signal tapped()
            height: parent?.height ?? 0
            Rectangle {
                anchors { fill: parent; margins: 2 }
                radius: 8
                color: tap.pressed ? "#6e6e73" : "#3a3a3c"
                visible: tap.pressed || cell.chosen
            }
            Text {
                visible: cell.emoji !== ""
                anchors.centerIn: parent
                text: cell.emoji
                font.family: grid.family
                font.pixelSize: 32
            }
            Icon { anchors.centerIn: parent; name: cell.icon; size: 30 }
            TapHandler { id: tap; onTapped: cell.tapped() }
        }

        ListView {
            id: list
            anchors { fill: parent; leftMargin: 6 }
            visible: !grid.choosing
            orientation: ListView.Horizontal
            clip: true
            boundsBehavior: Flickable.StopAtBounds
            model: emoji
            onContentXChanged: grid.follow()
            delegate: Cell {
                required emoji
                required property string section
                width: 64
                onTapped: grid.pick(emoji, section)
            }
            // The section's name before its emoji, with room around it.
            section.property: "section"
            section.delegate: Item {
                id: header
                required property string section
                readonly property var about: grid.section(section)
                readonly property bool first: about?.start === 0
                height: list.height
                width: name.implicitWidth + (first ? 6 : 18) + 10
                Text {
                    id: name
                    x: header.first ? 6 : 18
                    anchors.verticalCenter: parent.verticalCenter
                    text: header.about?.title ?? ""
                    textFormat: Text.PlainText
                    color: "#8e8e93"
                    font.pixelSize: 15
                }
            }
        }

        Row {
            id: picker
            anchors { fill: parent; leftMargin: 6 }
            visible: grid.choosing
            Repeater {
                model: grid.sections
                Cell {
                    required property var modelData
                    width: picker.width / grid.sections.length
                    icon: modelData.icon
                    chosen: modelData.key === grid.current
                    onTapped: grid.jump(modelData.key)
                }
            }
        }
    }

    TapKey {
        id: category
        anchors { right: parent.right; top: parent.top; bottom: parent.bottom }
        width: 84
        first: false; last: false
        icon: grid.section(grid.current)?.icon ?? "categories"
        iconSize: 30
        onTapped: grid.choosing = !grid.choosing
    }
}
