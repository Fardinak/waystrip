#!/usr/bin/env python3
"""A playing MPRIS player for the harness, on the session bus.

fake-player.py LOG [KEY=VALUE...]   entry, title, artist, url, art, track, next

Next goes on to the track id `next`, if given.

Appends the controls it receives to LOG, after a "ready" line.
"""
import sys

from gi.repository import Gio, GLib

log_path = sys.argv[1]
given = {"entry": "", "title": "A Track", "artist": "An Artist", "url": "", "art": "", "track": "/track/1", "next": ""}
given.update(argument.split("=", 1) for argument in sys.argv[2:])

PATH = "/org/mpris/MediaPlayer2"
PLAYER = "org.mpris.MediaPlayer2.Player"
LENGTH = 240_000_000
V = GLib.Variant
playing = True
position = 90_000_000

metadata = {"mpris:trackid": V("o", given["track"]), "mpris:length": V("x", LENGTH),
            "xesam:title": V("s", given["title"])}
if given["artist"]:
    metadata["xesam:artist"] = V("as", [given["artist"]])
if given["url"]:
    metadata["xesam:url"] = V("s", given["url"])
if given["art"]:
    metadata["mpris:artUrl"] = V("s", given["art"])


def properties():
    return {
        "CanQuit": V("b", False), "CanRaise": V("b", False), "HasTrackList": V("b", False),
        "Identity": V("s", "Fake Player"), "DesktopEntry": V("s", given["entry"]),
        "SupportedUriSchemes": V("as", []), "SupportedMimeTypes": V("as", []),
        "PlaybackStatus": V("s", "Playing" if playing else "Paused"),
        "Metadata": V("a{sv}", metadata), "Position": V("x", position),
        "Rate": V("d", 1), "MinimumRate": V("d", 1), "MaximumRate": V("d", 1), "Volume": V("d", 1),
        **{name: V("b", True) for name in
           ("CanGoNext", "CanGoPrevious", "CanPlay", "CanPause", "CanSeek", "CanControl")},
    }


ROOT = ("CanQuit", "CanRaise", "HasTrackList", "Identity", "DesktopEntry", "SupportedUriSchemes",
        "SupportedMimeTypes")


def describe(names):
    return "".join(f'<property name="{name}" type="{value.get_type_string()}" access="read"/>'
                   for name, value in properties().items() if name in names)


XML = f"""<node><interface name="org.mpris.MediaPlayer2">{describe(ROOT)}</interface>
<interface name="{PLAYER}">
<method name="PlayPause"/><method name="Play"/><method name="Pause"/><method name="Next"/><method name="Previous"/>
<method name="SetPosition"><arg name="track" type="o" direction="in"/><arg name="position" type="x" direction="in"/></method>
{describe(set(properties()) - set(ROOT))}</interface></node>"""


def log(line):
    with open(log_path, "a") as file:
        file.write(line + "\n")


def call(bus, _sender, _path, _interface, method, params, invocation):
    global playing, position
    log(" ".join([method, *map(str, params.unpack())]))
    if method == "SetPosition":
        position = params.unpack()[1]
    elif method == "Next" and given["next"]:
        metadata["mpris:trackid"] = V("o", given["next"])
        bus.emit_signal(None, PATH, "org.freedesktop.DBus.Properties", "PropertiesChanged",
                        V("(sa{sv}as)", (PLAYER, {"Metadata": V("a{sv}", metadata)}, [])))
    elif method in ("PlayPause", "Play", "Pause"):
        playing = method == "Play" or (method == "PlayPause" and not playing)
        changed = {"PlaybackStatus": properties()["PlaybackStatus"]}
        bus.emit_signal(None, PATH, "org.freedesktop.DBus.Properties", "PropertiesChanged",
                        V("(sa{sv}as)", (PLAYER, changed, [])))
    invocation.return_value(None)


bus = Gio.bus_get_sync(Gio.BusType.SESSION)
for interface in Gio.DBusNodeInfo.new_for_xml(XML).interfaces:
    bus.register_object(PATH, interface, call, lambda _c, _s, _p, _i, name: properties()[name], None)
Gio.bus_own_name_on_connection(bus, "org.mpris.MediaPlayer2.fake", Gio.BusNameOwnerFlags.NONE,
                               lambda *_: log("ready"), None)
GLib.MainLoop().run()
