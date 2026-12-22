#!/usr/bin/env python3
"""power-profiles-daemon for the harness, on the session bus.

fake-power-profiles.py FILE

The profile is what FILE says, "balanced" while it doesn't exist.
"""
import sys

from gi.repository import Gio, GLib

NAME = "org.freedesktop.UPower.PowerProfiles"
PATH = "/org/freedesktop/UPower/PowerProfiles"
V = GLib.Variant
profile = "balanced"

XML = f"""<node><interface name="{NAME}">
<property name="ActiveProfile" type="s" access="readwrite"/>
<property name="PerformanceDegraded" type="s" access="read"/>
<property name="Profiles" type="aa{{sv}}" access="read"/>
<property name="ActiveProfileHolds" type="aa{{sv}}" access="read"/></interface></node>"""


def value(_c, _s, _p, _i, name):
    if name == "Profiles":
        return V("aa{sv}", [{"Profile": V("s", p)} for p in ("power-saver", "balanced", "performance")])
    if name == "ActiveProfileHolds":
        return V("aa{sv}", [])
    return V("s", profile if name == "ActiveProfile" else "")


def follow():
    global profile
    try:
        with open(sys.argv[1]) as file:
            now = file.read().strip()
    except OSError:
        return True
    if now and now != profile:
        profile = now
        bus.emit_signal(None, PATH, "org.freedesktop.DBus.Properties", "PropertiesChanged",
                        V("(sa{sv}as)", (NAME, {"ActiveProfile": V("s", now)}, [])))
    return True


bus = Gio.bus_get_sync(Gio.BusType.SESSION)
bus.register_object(PATH, Gio.DBusNodeInfo.new_for_xml(XML).interfaces[0], None, value, None)
Gio.bus_own_name_on_connection(bus, NAME, Gio.BusNameOwnerFlags.NONE, lambda *_: print("ready", flush=True), None)
GLib.timeout_add(50, follow)
GLib.MainLoop().run()
