import QtQuick
import QtQuick.Layouts
import qs.components
import qs.services

// Like the macOS Control Strip: a few keys that open into every key, sliding
// over the whole row. Press and slide on the brightness, keyboard backlight
// or volume key for a slider; tap the first two to just show theirs, tap the
// volume key to mute. Opened, it closes with the X, or by itself after
// `idleTimeout` ms without a key press (0 keeps it open).
Item {
    id: strip

    property bool expanded: false
    property int idleTimeout: 10000
    // The width to open to: the whole row.
    property real fullWidth
    readonly property real collapsedWidth: preview.width
    // Leaves play/pause out of the collapsed keys, when it's shown elsewhere.
    property bool hidePlayPause: false
    // The slider's own width, whatever the keys add up to, so the distance
    // for a given value doesn't change when keys are added.
    property int sliderWidth: 460
    // How long the slider stays up after the finger lifts.
    property int sliderTimeout: 2000

    readonly property VolumeLevel volume: VolumeLevel {}
    readonly property BacklightLevel display: BacklightLevel {
        icon: "brightness-up"
        minimum: 0.01
    }
    readonly property BacklightLevel keyboard: BacklightLevel {
        subsystem: "leds"
        match: "*kbd_backlight*"
        icon: "keyboard-up"
    }

    // The level the slider shows.
    property var current: null
    property bool sliding: false
    readonly property bool sliderShown: current !== null && !expanded
                                        && (sliding || slider.touched || hideSlider.running)

    function open() { expanded = true; poke() }
    function close() { expanded = false; idle.stop() }
    function poke() { if (expanded && idleTimeout > 0) idle.restart() }

    function hideSliderNow() {
        sliding = false
        hideSlider.stop()
    }

    function showSlider(level) {
        current = level
        level.refresh()
        hideSlider.restart()
    }

    // Sliding on a key starts from the level's value: reaching the slider's
    // left end gives 0, the strip's right edge 1, wherever the finger began.
    property real startValue: 0
    property real roomLeft: 1
    property real roomRight: 1
    function beginSlide(level, x) {
        current = level
        startValue = level.value
        roomLeft = Math.max(1, x - slider.x - 20)
        roomRight = Math.max(1, width - x - 6)
        sliding = true
    }
    function slideBy(dx) {
        if (!sliding || !current)
            return
        current.set(dx >= 0 ? startValue + (1 - startValue) * dx / roomRight
                            : startValue + startValue * dx / roomLeft)
    }
    function endSlide() {
        sliding = false
        hideSlider.restart()
    }

    // Only as wide as the keys: the slider may hang out over whatever is to
    // the left while it's up, so the row never keeps room for it.
    width: expanded ? fullWidth : preview.width
    Behavior on width { NumberAnimation { duration: 280; easing.type: Easing.OutCubic } }
    // Clip only while open or sliding open/shut, so the slider isn't cut off.
    clip: expanded || width > preview.width + 0.5
    // Above its neighbours while the slider is up, so the part hanging out
    // over them takes the touches, whatever order they're declared in.
    z: sliderShown ? 1 : 0

    Timer { id: idle; interval: strip.idleTimeout; onTriggered: strip.close() }
    Timer { id: hideSlider; interval: strip.sliderTimeout }
    // Brightness can change from elsewhere too; PipeWire tells us, sysfs doesn't.
    Timer {
        interval: 500
        repeat: true
        running: strip.sliderShown && !strip.sliding && !slider.touched
        onTriggered: strip.current?.refresh()
    }

    component Spacer: Item { Layout.fillWidth: true; Layout.minimumWidth: 18 }

    // Collapsed.
    Row {
        id: preview
        anchors { right: parent.right; top: parent.top; bottom: parent.bottom }
        spacing: 3
        enabled: !strip.expanded
        // Gone while the slider is up, so wider strips never show past it.
        opacity: strip.expanded || strip.sliderShown ? 0 : 1
        visible: opacity > 0
        Behavior on opacity { NumberAnimation { duration: 140 } }

        TapKey {
            icon: "chevron-left"
            iconSize: 30
            width: 73; height: preview.height
            last: false
            enabled: !strip.sliderShown
            onTapped: strip.open()
        }
        SliderKey {
            level: strip.display
            host: strip
            height: preview.height
            first: false; last: false
            onTapped: if (!strip.sliderShown) strip.showSlider(level)
        }
        SliderKey {
            level: strip.keyboard
            host: strip
            height: preview.height
            first: false; last: false
            onTapped: if (!strip.sliderShown) strip.showSlider(level)
        }
        Key {
            name: "PLAYPAUSE"
            icon: "play-pause"
            // Not while held: it has to see the finger lift to release.
            visible: !strip.hidePlayPause || down
            height: preview.height
            first: false; last: false
            enabled: !strip.sliderShown
        }
        SliderKey {
            level: strip.volume
            host: strip
            height: preview.height
            first: false
            onTapped: if (!strip.sliderShown) strip.volume.toggleMute()
        }
    }

    // Takes the keys' place while sliding on one of them, and stays up a
    // little after, to keep adjusting by touching it.
    LevelSlider {
        id: slider
        anchors { right: parent.right; top: parent.top; bottom: parent.bottom }
        width: strip.sliderWidth
        visible: strip.sliderShown
        value: strip.current?.value ?? 0
        icon: strip.current?.icon ?? ""
        muted: strip.current?.muted ?? false
        ready: strip.current?.ready ?? false
        active: strip.sliding
        onMoved: v => strip.current?.set(v)
        onReleased: hideSlider.restart()
    }

    // While the slider waits to hide, a tap anywhere else on the bar closes it
    // (and does nothing else). It covers the whole window, above everything;
    // presses on the slider itself are passed on to it.
    MouseArea {
        parent: strip.Window.window?.contentItem ?? strip
        anchors.fill: parent
        z: 10000
        enabled: strip.sliderShown && !strip.sliding && !slider.touched
        onPressed: mouse => {
            const p = mapToItem(slider, mouse.x, mouse.y)
            if (slider.contains(p)) {
                mouse.accepted = false
                return
            }
            strip.hideSliderNow()
        }
    }

    // Expanded: every key, spread over the row.
    RowLayout {
        anchors { right: parent.right; top: parent.top; bottom: parent.bottom }
        width: strip.fullWidth
        spacing: 0
        enabled: strip.expanded
        opacity: strip.expanded ? 1 : 0
        visible: opacity > 0
        Behavior on opacity { NumberAnimation { duration: 220 } }

        TapKey {
            icon: "close"
            iconSize: 30
            implicitWidth: 80
            Layout.fillHeight: true
            onTapped: strip.close()
        }
        Spacer {}
        // KEY_PRINT, which keymaps give the same Print keysym as the Print
        // Screen key; the desktop takes the screenshot. (KEY_SYSRQ itself is
        // refused: it is also the kernel's magic SysRq key.)
        KeyGroup {
            keys: [{ name: "PRINT", icon: "screenshot" }]
            onActivity: strip.poke()
        }
        Spacer {}
        KeyGroup {
            keys: [{ name: "BRIGHTNESSDOWN", icon: "brightness-down" },
                   { name: "BRIGHTNESSUP", icon: "brightness-up" }]
            onActivity: strip.poke()
        }
        Spacer {}
        KeyGroup {
            keys: [{ name: "KBDILLUMDOWN", icon: "keyboard-down" },
                   { name: "KBDILLUMUP", icon: "keyboard-up" }]
            onActivity: strip.poke()
        }
        Spacer {}
        KeyGroup {
            keys: [{ name: "PREVIOUSSONG", icon: "previous" },
                   { name: "PLAYPAUSE", icon: "play-pause" },
                   { name: "NEXTSONG", icon: "next" }]
            onActivity: strip.poke()
        }
        Spacer {}
        KeyGroup {
            keys: [{ name: "MUTE", icon: "mute" },
                   { name: "VOLUMEDOWN", icon: "volume-down" },
                   { name: "VOLUMEUP", icon: "volume-up" }]
            onActivity: strip.poke()
        }
    }
}
