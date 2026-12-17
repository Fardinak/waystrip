import QtQuick
import QtQuick.Layouts
import qs.components

// The "keys" layout: status, then every system key in groups.
RowLayout {
    spacing: 18

    Status { Layout.fillWidth: true; Layout.fillHeight: true }

    KeyGroup {
        keys: [{ name: "BRIGHTNESSDOWN", icon: "brightness-down" },
               { name: "BRIGHTNESSUP", icon: "brightness-up" }]
    }
    KeyGroup {
        keys: [{ name: "KBDILLUMDOWN", icon: "keyboard-down" },
               { name: "KBDILLUMUP", icon: "keyboard-up" }]
    }
    KeyGroup {
        keys: [{ name: "PREVIOUSSONG", icon: "previous" },
               { name: "PLAYPAUSE", icon: "play-pause" },
               { name: "NEXTSONG", icon: "next" }]
    }
    KeyGroup {
        keys: [{ name: "MUTE", icon: "mute" },
               { name: "VOLUMEDOWN", icon: "volume-down" },
               { name: "VOLUMEUP", icon: "volume-up" }]
    }
}
