import QtQuick
import Quickshell.Io

// A sysfs backlight or LED as a level for LevelSlider and SliderKey:
// value (0-1), set(value), muted, icon and ready. Read from sysfs; set
// through logind (org.freedesktop.login1.Session.SetBrightness), which
// lets the session's user change it without root.
Item {
    id: level

    // "backlight" (/sys/class/backlight) or "leds" (/sys/class/leds).
    property string subsystem: "backlight"
    // The device's directory name. Left empty, the first one matching
    // `match` is used, skipping the Touch Bar's own appletb_backlight.
    property string device: ""
    property string match: "*"
    property string icon: "brightness-up"
    // The slider stops here, so a screen can't be turned all the way off.
    property real minimum: 0

    readonly property bool muted: false
    readonly property bool ready: device !== "" && max > 0
    readonly property real value: max > 0 ? raw / max : 0

    property int max: 0
    property int raw: 0
    property int pending: -1

    function set(v) {
        if (!ready)
            return
        const r = Math.round(Math.max(minimum, Math.min(1, v)) * max)
        if (r === raw)
            return
        raw = r
        pending = r
        if (!setter.running)
            flush()
    }
    // Rereads the device, which can also change through keys or other tools.
    function refresh() {
        if (!setter.running && pending < 0)
            current.reload()
    }

    // One busctl at a time; the latest value waits for the one running.
    function flush() {
        if (pending < 0)
            return
        setter.command = ["busctl", "call", "org.freedesktop.login1",
                          "/org/freedesktop/login1/session/auto",
                          "org.freedesktop.login1.Session", "SetBrightness",
                          "ssu", subsystem, device, String(pending)]
        pending = -1
        setter.running = true
    }

    readonly property string dir: device ? "/sys/class/" + subsystem + "/" + device + "/" : ""

    Process {
        id: setter
        onExited: (code, status) => {
            if (code !== 0)
                console.warn("BacklightLevel: SetBrightness failed for", level.device)
            level.flush()
        }
    }

    FileView {
        path: level.dir ? level.dir + "max_brightness" : ""
        onLoaded: level.max = parseInt(text()) || 0
    }
    FileView {
        id: current
        path: level.dir ? level.dir + "brightness" : ""
        onLoaded: {
            if (!setter.running && level.pending < 0)
                level.raw = parseInt(text()) || 0
        }
    }

    Process {
        running: level.device === ""
        command: ["sh", "-c",
                  'for d in /sys/class/"$1"/$2; do n=${d##*/}; ' +
                  '[ "$n" = appletb_backlight ] && continue; ' +
                  '[ -e "$d/brightness" ] && { echo "$n"; break; }; done',
                  "sh", level.subsystem, level.match]
        stdout: StdioCollector { onStreamFinished: level.device = text.trim() }
    }
}
