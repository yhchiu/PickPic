#!/usr/bin/env python3
"""A mouse for Sway without a screen, which has no devices of its own.

Reads commands from standard input, one per line; places are in the whole desktop:
  move X Y | down | up | click | wait SECONDS
It speaks the protocol of Wayland itself: a message is the number of an object, that
of the request with the length, and the arguments, all of them 32 bits wide.
"""
import os
import socket
import struct
import sys
import time

DISPLAY, REGISTRY, SYNC, MANAGER, POINTER = 1, 2, 3, 4, 5
LEFT = 0x110

wayland = socket.socket(socket.AF_UNIX)
wayland.connect(os.path.join(os.environ["XDG_RUNTIME_DIR"], os.environ["WAYLAND_DISPLAY"]))


def text(value):
    data = value.encode() + b"\0"
    return struct.pack("=I", len(data)) + data + b"\0" * (-len(data) % 4)


def send(target, request, *arguments):
    body = b"".join(a if isinstance(a, bytes) else struct.pack("=I", a) for a in arguments)
    wayland.sendall(struct.pack("=II", target, (len(body) + 8) << 16 | request) + body)


def receive():
    def exactly(count):
        data = b""
        while len(data) < count:
            part = wayland.recv(count - len(data))
            if not part:
                sys.exit("the desktop closed the connection")
            data += part
        return data

    source, head = struct.unpack("=II", exactly(8))
    return source, head & 0xFFFF, exactly((head >> 16) - 8)


def manager():
    """The number under which the desktop offers virtual mice."""
    send(DISPLAY, 1, REGISTRY)
    send(DISPLAY, 0, SYNC)
    found = None
    while True:
        source, event, body = receive()
        if source == SYNC:
            return found or sys.exit("no virtual mice here")
        if source == REGISTRY and event == 0:
            name, length = struct.unpack_from("=II", body)
            if body[8 : 8 + length - 1] == b"zwlr_virtual_pointer_manager_v1":
                found = name


def now():
    return int(time.monotonic() * 1000) & 0xFFFFFFFF


def button(pressed):
    send(POINTER, 2, now(), LEFT, pressed)
    send(POINTER, 4)


send(REGISTRY, 0, manager(), text("zwlr_virtual_pointer_manager_v1"), 1, MANAGER)
send(MANAGER, 0, 0, POINTER)
width, height = (int(v) for v in os.environ.get("DESKTOP", "2280x800").split("x"))
for line in sys.stdin:
    command, *values = line.split()
    if command == "move":
        x, y = (int(v) for v in values)
        send(POINTER, 1, now(), x, y, width, height)
        send(POINTER, 4)
    elif command in ("down", "up"):
        button(int(command == "down"))
    elif command == "click":
        button(1)
        time.sleep(0.1)
        button(0)
    elif command == "wait":
        time.sleep(float(values[0]))
    else:
        sys.exit(f"unknown command: {command}")
    time.sleep(0.03)
