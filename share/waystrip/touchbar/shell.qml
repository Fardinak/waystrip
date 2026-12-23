// The default Touch Bar shell for waystrip (2008x60, black for the OLED).
//
// Copy this whole directory to ~/.config/quickshell/touchbar/ to make it your
// own. Strip.qml is the helper for talking to waystrip; components/ has the
// keys and the slider, services/ what the sliders control, and modules/ the
// rows of the bar.

import QtQuick
import Quickshell
import Quickshell.Wayland
import qs.components
import qs.modules
import qs.services

ShellRoot {
    id: shell

    // The normal row:
    //   "keys"   status, then every system key in groups (modules/KeysRow.qml)
    //   "strip"  status, then a control strip: a few keys that open into
    //            every key, with sliders for brightness, keyboard backlight
    //            and volume (modules/ControlStrip.qml)
    property string layout: "strip"
    // The time, date and battery, in the "strip" layout.
    property bool showStatus: true
    // In a text field, a key with the emoji ("strip" layout). It takes the
    // place of an input method such as Fcitx or IBus, so don't use it with one.
    property bool emoji: false
    // With `emoji`: fixes for misspelled words, and the words that may come
    // next. Learns from what you type, on this computer only (see
    // scripts/text-input.py).
    property bool suggestions: false
    // Dictionaries to check with, one for each script: "en_US,fa_IR".
    property string languages: "en_US"
    // Spotify's looping clip of the track (services/SpotifyCanvas.qml). Needs
    // the Spotify app, python3 and ffmpeg, and the "strip" layout. Always off in
    // the power saver profile.
    //   "bar"   behind the seek bar
    //   "full"  behind the whole Touch Bar
    //   "off"
    property string canvasMode: "off"
    // Its frames per second, 1 to 30. More is smoother, but takes more CPU.
    property int canvasFps: 15
    Component.onCompleted: {
        SpotifyCanvas.fps = Math.max(1, Math.min(30, canvasFps))
        SpotifyCanvas.mode = canvasMode
    }

    PanelWindow {
        anchors { left: true; right: true; top: true; bottom: true }
        exclusionMode: ExclusionMode.Ignore
        WlrLayershell.namespace: "waystrip-touchbar"
        color: "black"

        CanvasClip {
            id: canvasClip
            anchors.fill: parent
            visible: SpotifyCanvas.behind
            sheet: SpotifyCanvas.fullClip
        }
        Binding {
            target: SpotifyCanvas
            property: "renderer"
            value: canvasClip.GraphicsInfo.api === GraphicsInfo.Unknown ? ""
                   : canvasClip.GraphicsInfo.api === GraphicsInfo.OpenGL ? "gpu" : "software"
        }
        // With `gpu = true` in waystrip's config.toml, keys are frosted glass
        // over it. The software renderer has no shaders.
        Binding {
            target: SpotifyCanvas
            property: "frost"
            value: SpotifyCanvas.gpu && canvasClip.visible && canvasClip.image.status === Image.Ready
                   ? canvasClip.image : null
        }
        // Black corners, so it doesn't shine past those of the outer keys.
        Rectangle {
            visible: SpotifyCanvas.behind
            anchors { fill: parent; margins: -4 }
            color: "transparent"
            radius: 14
            border.color: "black"; border.width: 4
        }

        Item {
            anchors.fill: parent

            // Only on Macs without a physical Esc key.
            Key {
                id: esc
                visible: Strip.needsEsc
                name: "ESC"
                label: "esc"
                anchors { left: parent.left; top: parent.top; bottom: parent.bottom }
                width: visible ? 136 : 0
            }

            // Normal row, in the layout chosen above.
            Loader {
                visible: !Strip.fn
                anchors { left: esc.right; leftMargin: esc.visible ? 8 : 0; right: parent.right; top: parent.top; bottom: parent.bottom }
                sourceComponent: shell.layout === "strip" ? stripRow : keysRow
            }
            Component { id: keysRow; KeysRow {} }
            Component { id: stripRow; StripRow {
                showStatus: shell.showStatus
                emoji: shell.emoji
                suggestions: shell.suggestions
                languages: shell.languages
            } }

            FnRow {
                visible: Strip.fn
                anchors { left: esc.right; leftMargin: esc.visible ? 8 : 0; right: parent.right; top: parent.top; bottom: parent.bottom }
            }
        }
    }
}
