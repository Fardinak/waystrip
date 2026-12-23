#!/usr/bin/env python3
"""Turns a Spotify track's Canvas, its looping clip, into frames for the bar.

    canvas.py TRACK_ID CACHE_DIR FPS WIDTHxHEIGHT...

Prints JSON: {"WIDTH": {"path", "frames"}} with one image for each size, all
frames below each other, or {} if the track has no clip. Drawing the next
frame is then only a copy: the bar is drawn on the CPU.

The clip's address comes from what the Spotify app keeps on disk (LevelDB, only
read here). That format is Spotify's own and may change; then there is no clip.
"""

import glob
import json
import os
import re
import shutil
import signal
import struct
import subprocess
import sys
import tempfile
import time
import urllib.request

ROOTS = ("~/.var/app/com.spotify.Client/cache/spotify", "~/.cache/spotify")
CLIP = re.compile(rb"https://canvaz\.scdn\.co/[\w./-]+?\.mp4")
KEEP = 60               # images in the cache
WAIT = 20               # seconds for Spotify to save a new track's clip
LONGEST = 8             # seconds of a clip
LARGEST = 40 << 20      # bytes to download
DIM = 0.6               # so that white text reads well on top


def varint(b, i):
    value = shift = 0
    while True:
        byte = b[i]
        i += 1
        value |= (byte & 127) << shift
        shift += 7
        if byte < 128:
            return value, i


def snappy(b):
    _, i = varint(b, 0)
    out = bytearray()
    while i < len(b):
        tag = b[i]
        i += 1
        kind = tag & 3
        if kind == 0:
            size = tag >> 2
            if size >= 60:
                n = size - 59
                size = int.from_bytes(b[i:i + n], "little")
                i += n
            out += b[i:i + size + 1]
            i += size + 1
            continue
        if kind == 1:
            size, back = (tag >> 2 & 7) + 4, (tag >> 5) << 8 | b[i]
            i += 1
        else:
            n = 2 if kind == 2 else 4
            size, back = (tag >> 2) + 1, int.from_bytes(b[i:i + n], "little")
            i += n
        start = len(out) - back
        if back >= size:
            out += out[start:start + size]
        else:
            for j in range(size):
                out.append(out[start + j])
    return bytes(out)


def block(b, offset, size):
    data = b[offset:offset + size]
    if b[offset + size] == 1:
        data = snappy(data)
    end = len(data) - 4 * (struct.unpack("<I", data[-4:])[0] + 1)
    i, key = 0, b""
    while i < end:
        shared, i = varint(data, i)
        own, i = varint(data, i)
        length, i = varint(data, i)
        key = key[:shared] + data[i:i + own]
        i += own
        yield key, data[i:i + length]
        i += length


def in_table(b, wanted):
    """The entries for `wanted` keys: (key, sequence, value or None)."""
    _, i = varint(b[-48:], 0)
    _, i = varint(b[-48:], i)
    offset, i = varint(b[-48:], i)
    size, i = varint(b[-48:], i)
    index = [(key[:-8], handle) for key, handle in block(b, offset, size)]
    for key in wanted:
        # The first block that ends at or after the key, and any that go on with it.
        for last, handle in index:
            if last < key:
                continue
            start, j = varint(handle, 0)
            length, _ = varint(handle, j)
            for k, value in block(b, start, length):
                if k[:-8] == key:
                    tag = struct.unpack("<Q", k[-8:])[0]
                    yield key, tag >> 8, value if tag & 1 else None
            if last > key:
                break


def in_log(b, wanted):
    i, record = 0, b""
    while i + 7 <= len(b):
        left = 32768 - i % 32768
        if left < 7:
            i += left
            continue
        size, kind = struct.unpack_from("<HB", b, i + 4)
        if kind == 0:
            break
        part = b[i + 7:i + 7 + size]
        i += 7 + size
        record = part if kind in (1, 2) else record + part
        if kind not in (1, 4) or not any(key in record for key in wanted):
            continue
        sequence, p = struct.unpack_from("<Q", record)[0], 12
        while p < len(record):
            put = record[p]
            size, p = varint(record, p + 1)
            key, value = record[p:p + size], None
            p += size
            if put:
                size, p = varint(record, p)
                value = record[p:p + size]
                p += size
            if key in wanted:
                yield key, sequence, value
            sequence += 1


def metadata(root, track):
    """The clip from the player's metadata; False if it is known to have none."""
    name = b"#$spotify:track:" + track + b"#"
    clips = [b"!xmeta#cache#" + kind + name for kind in (b"\x010", b"\x01\xd3")]
    asked = b"!xmeta#cinfo#\x010" + name
    wanted = [*clips, asked]
    found = {}
    for folder in glob.glob(root + "/Users/*/primary.ldb"):
        for path in glob.glob(folder + "/*.ldb") + glob.glob(folder + "/*.log"):
            try:
                with open(path, "rb") as f:
                    b = f.read()
                for key, sequence, value in (in_table if path.endswith(".ldb") else in_log)(b, wanted):
                    if key not in found or sequence > found[key][0]:
                        found[key] = sequence, value
            except (OSError, IndexError, struct.error):
                continue    # replaced or being written
    for key in clips:
        match = CLIP.search(found.get(key, (0, None))[1] or b"")
        if match:
            return match[0].decode()
    return False if found.get(asked, (0, None))[1] else None


def interface(root, track):
    """The clip from what the app's window saved, seconds into a track."""
    base = root + "/Browser/IndexedDB/https_xpui.app.spotify.com_0.indexeddb"
    query = re.compile(rb'queryNpvArtist.{0,120}?trackUri"\$spotify:track:' + track, re.S)
    for path in glob.glob(base + ".blob/*/*/*") + glob.glob(base + ".leveldb/*.log"):
        try:
            with open(path, "rb") as f:
                b = f.read()
            if b[:3] == b"\xff\x11\x02":
                b = snappy(b[3:])
        except (OSError, IndexError):
            continue
        match = query.search(b)
        if match:
            # Its own answer comes right before the query it belongs to.
            start = b.rfind(b"queryNpvArtist", 0, match.start())
            clips = CLIP.findall(b, max(0, start), match.start())
            if clips:
                return clips[-1].decode()
    return None


def find(track):
    roots = [r for r in map(os.path.expanduser, ROOTS) if os.path.isdir(r)]
    deadline = time.monotonic() + WAIT
    turn = 0
    while roots:
        for root in roots:
            clip = metadata(root, track)
            if clip is None and turn % 4 == 3:
                clip = interface(root, track)
            if clip is not None:
                return clip
        if time.monotonic() > deadline:
            break
        turn += 1
        time.sleep(0.5)
    return None


def convert(url, targets, fps):
    """Writes {(width, height): path} for the clip at `url`."""
    folder = os.path.dirname(next(iter(targets.values())))
    with tempfile.TemporaryDirectory(dir=folder) as tmp:
        clip = tmp + "/clip.mp4"
        with urllib.request.urlopen(url, timeout=15) as response, open(clip, "wb") as f:
            data = response.read(LARGEST + 1)
            if len(data) > LARGEST:
                raise ValueError("clip too large")
            f.write(data)
        ffmpeg = ["ffmpeg", "-nostdin", "-v", "error", "-y", "-threads", "2"]
        command = [*ffmpeg, "-t", str(LONGEST), "-i", clip]
        for width, height in targets:
            command += ["-an", "-vf",
                        f"fps={fps},crop=iw:min(ih\\,iw*{height}/{width}),scale={width}:{height}:flags=bicubic,"
                        f"colorchannelmixer=rr={DIM}:gg={DIM}:bb={DIM}",
                        "-f", "rawvideo", "-pix_fmt", "rgb24", f"{tmp}/{width}.rgb"]
        subprocess.run(command, check=True)
        for (width, height), path in targets.items():
            raw = f"{tmp}/{width}.rgb"
            frames = os.path.getsize(raw) // (width * height * 3)
            subprocess.run([*ffmpeg, "-f", "rawvideo", "-pix_fmt", "rgb24", "-s", f"{width}x{height * frames}",
                            "-i", raw, "-frames:v", "1", "-q:v", "3", f"{tmp}/{width}.jpg"], check=True)
            os.replace(f"{tmp}/{width}.jpg", path.replace("*", str(frames)))


def main():
    # So that the temporary files go when the track changes meanwhile.
    signal.signal(signal.SIGTERM, lambda *_: sys.exit(1))
    os.nice(10)
    track, cache, fps, *sizes = sys.argv[1:]
    if not re.fullmatch(r"\w{22}", track):
        sys.exit("not a Spotify track: " + track)
    url = find(track.encode())
    if not url:
        print("{}")
        return
    os.makedirs(cache, exist_ok=True)
    name = url.rsplit("/", 1)[1].split(".")[0]
    # The number of frames is part of the name.
    targets = {tuple(map(int, s.split("x"))): f"{cache}/{name}-{s}-{int(fps)}fps-*.jpg" for s in sizes}
    if not all(glob.glob(p) for p in targets.values()):
        convert(url, targets, int(fps))
    result = {}
    for (width, _), pattern in targets.items():
        path = glob.glob(pattern)[0]
        os.utime(path)
        result[width] = {"path": path, "frames": int(path.rsplit("-", 1)[1][:-4])}
    for old in sorted(glob.glob(cache + "/*.jpg"), key=os.path.getmtime)[:-KEEP]:
        os.remove(old)
    # What a conversion that was killed left behind.
    for old in glob.glob(cache + "/tmp*"):
        if time.time() - os.path.getmtime(old) > 3600:
            shutil.rmtree(old, ignore_errors=True)
    print(json.dumps(result))


if __name__ == "__main__":
    main()
