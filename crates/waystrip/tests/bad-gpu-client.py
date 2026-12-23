#!/usr/bin/env python3
"""A shell that offers waystrip a GPU buffer it can't read, for the harness.

bad-gpu-client.py LOG

Appends $QT_QUICK_BACKEND to LOG. If that isn't the software renderer, it makes
a buffer from ordinary memory, waits for the answer and exits. Otherwise it
just stays.
"""
import os
import socket
import struct
import sys
import time

backend = os.environ["QT_QUICK_BACKEND"]
with open(sys.argv[1], "a") as log:
    log.write(backend + "\n")
if backend == "software":
    time.sleep(1000)

wayland = socket.socket(socket.AF_UNIX)
wayland.connect(os.path.join(os.environ["XDG_RUNTIME_DIR"], os.environ["WAYLAND_DISPLAY"]))
wayland.settimeout(5)
REGISTRY, SYNC, DMABUF, PARAMS = 2, 3, 4, 5


def send(target, opcode, body=b"", fds=()):
    message = struct.pack("<II", target, (8 + len(body)) << 16 | opcode) + body
    socket.send_fds(wayland, [message], fds)


def events():
    data = b""
    while True:
        more = wayland.recv(4096)
        if not more:
            return
        data += more
        while len(data) >= 8 and len(data) >= (size := struct.unpack_from("<I", data, 4)[0] >> 16):
            target, opcode = struct.unpack_from("<IH", data)
            yield target, opcode, data[8:size]
            data = data[size:]


send(1, 1, struct.pack("<I", REGISTRY))     # wl_display.get_registry
send(1, 0, struct.pack("<I", SYNC))         # wl_display.sync
name = None
for target, _, body in events():
    if target == SYNC:
        break
    if target == REGISTRY and b"zwp_linux_dmabuf_v1\0" in body:
        name = struct.unpack_from("<I", body)[0]
assert name is not None, "no linux-dmabuf"
interface = b"zwp_linux_dmabuf_v1\0"
send(REGISTRY, 0, struct.pack("<II", name, len(interface)) + interface + struct.pack("<II", 4, DMABUF))
send(DMABUF, 1, struct.pack("<I", PARAMS))  # create_params
memory = os.memfd_create("not a dmabuf")
os.ftruncate(memory, 2008 * 4 * 60)
send(PARAMS, 1, struct.pack("<IIIII", 0, 0, 2008 * 4, 0, 0), [memory])      # add, linear
send(PARAMS, 2, struct.pack("<iiII", 2008, 60, 0x34325258, 0))              # create, XR24
for target, opcode, _ in events():
    if target == PARAMS:
        print("created" if opcode == 0 else "refused", flush=True)
        break
