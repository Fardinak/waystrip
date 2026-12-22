import QtQuick
import Quickshell
import Quickshell.Io

// The desktop's focused text field, through scripts/text-input.py, which
// explains the fields.
Item {
    id: root

    property bool on: false
    property bool suggestions: false
    // Dictionaries to check with: one for each script is used.
    property string languages: "en_US"

    // In a text field other than a password or a terminal.
    readonly property bool active: field.active || linger.running
    // Typing there, or was less than `pause` ms ago.
    property bool typing: false
    signal typed()
    property int pause: 15000
    readonly property bool suggests: field.suggests
    readonly property string mode: field.mode
    readonly property string word: field.word
    readonly property var items: field.items
    // The word being typed, and the emoji it is a whole word of the name or
    // keywords of; then `found` adds those with a word that starts with it.
    readonly property string query: field.query ?? ""
    readonly property var emoji: field.emoji ?? []
    readonly property var found: field.found ?? []

    readonly property var nothing: ({ id: 0, active: false, suggests: false, mode: "", word: "", items: [],
                                     query: "", emoji: [], found: [] })
    property var field: nothing

    // As if something was typed.
    function busy() {
        typing = true
        recent.restart()
    }
    function insert(text) { send({ type: "insert", text: text }) }
    function choose(text) { send({ type: "choose", id: field.id, text: text }) }
    function keep() { send({ type: "keep", id: field.id }) }
    // In place of `query`.
    function replace(emoji) { send({ type: "emoji", id: field.id, text: emoji }) }
    function send(message) { if (helper.running) helper.write(JSON.stringify(message) + "\n") }

    // Apps leave a field for a moment when moving to another.
    Timer { id: linger; interval: 400 }
    Timer { id: recent; interval: root.pause; onTriggered: root.typing = false }
    onActiveChanged: if (!active) typing = false

    readonly property string display: Quickshell.env("WAYSTRIP_DESKTOP_WAYLAND_DISPLAY") ?? ""
    property int failures: 0

    Process {
        id: helper
        running: root.on && root.display !== ""
        stdinEnabled: true
        command: ["python3", Quickshell.shellPath("scripts/text-input.py"), root.display,
                  "--languages", root.languages].concat(root.suggestions ? ["--suggest"] : [])
        stdout: SplitParser {
            onRead: line => {
                const message = JSON.parse(line)
                if (message.type !== "field")
                    return
                root.failures = 0
                if (root.field.active && !message.active)
                    linger.restart()
                root.field = message
                if (message.typed) {
                    root.busy()
                    root.typed()
                }
            }
        }
        // Another input method may be running, or this one from before a reload.
        onExited: {
            root.field = root.nothing
            root.failures++
            retry.start()
        }
    }
    Timer {
        id: retry
        interval: Math.min(60000, 1000 * Math.pow(2, root.failures))
        onTriggered: helper.running = Qt.binding(() => root.on && root.display !== "")
    }
}
