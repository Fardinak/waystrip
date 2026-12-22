import QtQuick
import qs.components
import qs.services

// While in a text field: a key that opens the emoji, and the words that may
// come next or fix the one just typed. Small, it's that key and the likeliest
// word, which opens the rest. The emoji key is always at the right end, the
// words centered in the room beside it. Up to three emoji for the word being
// typed share the box at the right of the words.
Panel {
    id: panel

    property alias emoji: writing.on
    property alias suggestions: writing.suggestions
    property alias languages: writing.languages

    property bool open: false
    readonly property bool grid: open && full

    active: writing.active
    // Comes before what's playing once you type, but not for just being in a
    // field.
    priority: writing.typing || open ? 2 : 0
    miniWidth: writing.suggests ? 104 + gap + 104 : 104
    readonly property int gap: 12
    // Another panel took the space, or the field is gone.
    onFullChanged: if (!full) open = false
    onActiveChanged: if (!active) { open = false; collapse() }

    Writing { id: writing; onTyped: panel.used() }

    // The words. When fixing one, the first is the word as it was typed, to
    // keep it.
    Row {
        id: words
        anchors { top: parent.top; bottom: parent.bottom }
        x: panel.full ? Math.max(0, Math.round((toggle.x - width) / 2)) : 0
        visible: !panel.grid
        spacing: 3

        readonly property bool fixing: writing.mode === "fix"
        readonly property var emoji: writing.suggests && panel.full && !fixing
                                     ? emojiGrid.rank(writing.emoji).slice(0, 3) : []
        readonly property var shown: {
            if (!writing.suggests)
                return []
            if (!panel.full)
                return [writing.items[0] ?? ""]
            // Always three, so the box stays put; unused ones are blank. The
            // likeliest is in the middle.
            const [first = "", second = "", third = ""] = writing.items
            return fixing ? [writing.word, first, second] : emoji.length ? [second, first] : [second, first, third]
        }

        Repeater {
            model: words.shown.length
            TapKey {
                required property int index
                readonly property string word: words.shown[index] ?? ""
                // The word may change under the finger; then the tap is void.
                property string pressed
                readonly property bool kept: words.fixing && panel.full && index === 0

                width: panel.full ? 180 : 104
                height: words.height
                first: index === 0
                last: index === words.shown.length - 1 && !words.emoji.length
                label: kept ? "“" + word + "”" : word
                labelColor: kept ? "#aeaeb2" : words.fixing ? "#ffb340" : "white"
                enabled: word !== "" || !panel.full
                onDownChanged: if (down) pressed = word
                onTapped: {
                    if (!panel.full) {
                        writing.busy()
                        panel.expand()
                        return
                    }
                    if (word !== pressed)
                        return
                    if (kept)
                        writing.keep()
                    else
                        writing.choose(word)
                }
            }
        }

        // The emoji, in the third word's box.
        Row {
            visible: words.emoji.length > 0
            height: words.height
            spacing: 3
            Repeater {
                model: words.emoji.length
                TapKey {
                    required property int index
                    readonly property string emoji: words.emoji[index] ?? ""
                    property string pressed
                    width: (180 - 3 * (words.emoji.length - 1)) / words.emoji.length
                    height: words.height
                    first: false
                    last: index === words.emoji.length - 1
                    label: emoji
                    labelSize: 28
                    labelFamily: emojiGrid.family
                    onDownChanged: if (down) pressed = emoji
                    onTapped: {
                        // Using it may reorder them.
                        const chosen = emoji
                        if (chosen === pressed) {
                            writing.replace(chosen)
                            emojiGrid.use(chosen)
                        }
                    }
                }
            }
        }
    }

    EmojiGrid {
        id: emojiGrid
        anchors { left: parent.left; right: toggle.left; rightMargin: 3; top: parent.top; bottom: parent.bottom }
        visible: panel.grid
        query: writing.query
        found: writing.found
        whole: writing.emoji.length
        onPicked: (emoji, found) => found ? writing.replace(emoji) : writing.insert(emoji)
    }

    TapKey {
        id: toggle
        anchors { right: parent.right; top: parent.top; bottom: parent.bottom }
        width: 104
        first: !panel.grid
        icon: panel.grid ? "close" : ""
        iconSize: 30
        label: panel.grid ? "" : "😀"
        labelSize: 32
        labelFamily: emojiGrid.family
        onTapped: {
            if (panel.grid) {
                panel.open = false
                panel.collapse()
            } else {
                panel.open = true
                panel.expand()
            }
        }
    }
}
