#!/usr/bin/env python3
"""Moves the mouse and presses keys in a GNOME desktop without a screen.

Reads one command per line from its input: "move X Y", "down", "up", "click",
"key NAME" with a name from Gdk, such as Return or Control_L+v, and "wait SECONDS".
"""
import sys
import time

import gi

gi.require_version("Gdk", "4.0")
from gi.repository import Gdk, Gio, GLib  # noqa: E402

SERVICE = "org.gnome.Mutter.RemoteDesktop"
LEFT = 0x110
WIDTH, HEIGHT = 1280, 800

bus = Gio.bus_get_sync(Gio.BusType.SESSION)


def call(path, interface, method, arguments=None):
    return bus.call_sync(SERVICE, path, interface, method, arguments, None, Gio.DBusCallFlags.NONE, -1, None)


session = call("/org/gnome/Mutter/RemoteDesktop", SERVICE, "CreateSession").unpack()[0]


def send(method, kinds="", *values):
    call(session, SERVICE + ".Session", method, GLib.Variant(f"({kinds})", values) if kinds else None)


def move(x, y):
    # Only distances can be given, so into a corner first. The one at the top left
    # would show the overview.
    send("NotifyPointerMotionRelative", "dd", 10000.0, 10000.0)
    send("NotifyPointerMotionRelative", "dd", float(x) - WIDTH + 1, float(y) - HEIGHT + 1)


def key(names):
    values = [Gdk.keyval_from_name(name) for name in names.split("+")]
    for value in values:
        send("NotifyKeyboardKeysym", "ub", value, True)
    for value in reversed(values):
        send("NotifyKeyboardKeysym", "ub", value, False)


send("Start")
# There is no keyboard before the first key, which programs therefore miss, and no
# mouse before it moves.
key("Shift_L")
move(640, 400)
for line in sys.stdin:
    command, *rest = line.split()
    if command == "move":
        move(*rest)
    elif command == "key":
        key(rest[0])
    elif command == "wait":
        time.sleep(float(rest[0]))
    else:
        if command in ("down", "click"):
            send("NotifyPointerButton", "ib", LEFT, True)
        if command == "click":
            time.sleep(0.15)
        if command in ("up", "click"):
            send("NotifyPointerButton", "ib", LEFT, False)
    time.sleep(0.05)
