#!/usr/bin/env python3
from importlib.util import module_from_spec, spec_from_file_location
from pathlib import Path
import shutil
import struct
import subprocess
import tempfile
import unittest

spec = spec_from_file_location("canvas", Path(__file__).parent.parent / "share/waystrip/touchbar/scripts/canvas.py")
canvas = module_from_spec(spec)
spec.loader.exec_module(canvas)

TRACK, OTHER, NEVER = b"a" * 22, b"b" * 22, b"c" * 22
CLIP = b"https://canvaz.scdn.co/upload/artist/x/video/%s.cnvs.mp4"


def varint(n):
    out = b""
    while n > 127:
        out, n = out + bytes([n & 127 | 128]), n >> 7
    return out + bytes([n])


def text(b):
    return varint(len(b)) + b


def cached(track):
    return b"!xmeta#cache#\x010#$spotify:track:" + track + b"#"


def asked(track):
    return b"!xmeta#cinfo#\x010#$spotify:track:" + track + b"#"


def log(sequence, *entries):
    """A LevelDB log with one batch, in as many records as it takes."""
    batch = struct.pack("<QI", sequence, len(entries))
    for key, value in entries:
        batch += b"\0" + text(key) if value is None else b"\1" + text(key) + text(value)
    out, first = b"", True
    while first or batch:
        room = 32768 - len(out) % 32768 - 7
        part, batch = batch[:room], batch[room:]
        kind = {(True, True): 1, (True, False): 2, (False, False): 3, (False, True): 4}[first, not batch]
        out, first = out + struct.pack("<IHB", 0, len(part), kind) + part, False
    return out


def squeeze(b):
    """Snappy: literals, and a copy wherever 4 or more bytes repeat the last one."""
    out, i = varint(len(b)), 0
    while i < len(b):
        run = len(b[i:i + 61]) - len(b[i:i + 61].lstrip(b[i:i + 1]))
        out += b"\0" + b[i:i + 1]
        if run > 4:
            out += bytes([(run - 2) << 2 | 2, 1, 0])
            i += run
        else:
            i += 1
    return out


def table(*entries, sequence):
    """A LevelDB table with a block for each entry."""
    def block(pairs):
        body = b"".join(b"\0" + varint(len(k)) + varint(len(v)) + k + v for k, v in pairs)
        return squeeze(body + struct.pack("<II", 0, 1))
    out, index = b"", []
    for key, value in sorted(entries):
        key += struct.pack("<Q", sequence << 8 | (value is not None))
        data = block([(key, value or b"")])
        index.append((key, varint(len(out)) + varint(len(data))))
        out += data + b"\1" + bytes(4)
    data = block(index)
    footer = varint(0) + varint(0) + varint(len(out)) + varint(len(data))
    return out + data + b"\1" + bytes(4) + footer.ljust(48, b"\0")


class CanvasTests(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.root = Path(folder.name)
        self.db = self.root / "Users/someone-user/primary.ldb"
        self.db.mkdir(parents=True)

    def found(self, track=TRACK):
        return canvas.metadata(str(self.root), track)

    def test_clip_from_the_log(self):
        # The padding spreads the batch over several records.
        (self.db / "1.log").write_bytes(log(5, (b"padding", bytes(70000)), (cached(TRACK), b"..." + CLIP % b"one" + b"\x12"),
                                                (asked(OTHER), b"yes")))
        self.assertEqual(self.found(), (CLIP % b"one").decode())
        self.assertIs(self.found(OTHER), False)     # asked, and there is none
        self.assertIsNone(self.found(NEVER))        # may still come

    def test_clip_from_a_table(self):
        (self.db / "1.ldb").write_bytes(table((cached(TRACK), bytes(40) + CLIP % b"one"), (cached(OTHER), b"-"),
                                              (asked(OTHER), b"yes"), sequence=5))
        self.assertEqual(self.found(), (CLIP % b"one").decode())
        self.assertIs(self.found(OTHER), False)
        self.assertIsNone(self.found(NEVER))

    def test_newest_wins(self):
        (self.db / "1.ldb").write_bytes(table((cached(TRACK), CLIP % b"old"), sequence=5))
        (self.db / "2.log").write_bytes(log(9, (cached(TRACK), CLIP % b"new")))
        self.assertEqual(self.found(), (CLIP % b"new").decode())
        (self.db / "3.log").write_bytes(log(12, (cached(TRACK), None)))
        self.assertIsNone(self.found())

    def test_damaged_files_are_skipped(self):
        (self.db / "1.ldb").write_bytes(b"\xff" * 100)
        (self.db / "2.ldb").write_bytes(b"")
        (self.db / "3.log").write_bytes(log(1, (cached(TRACK), CLIP % b"one")) + b"\0\0\0")
        self.assertEqual(self.found(), (CLIP % b"one").decode())

    @unittest.skipUnless(shutil.which("ffmpeg"), "needs ffmpeg")
    def test_frames_below_each_other(self):
        clip = self.root / "clip.mp4"
        # Red for a second, then blue.
        subprocess.run(["ffmpeg", "-v", "error", "-f", "lavfi", "-i", "color=red:s=72x128:d=1:r=30", "-f", "lavfi",
                        "-i", "color=blue:s=72x128:d=1:r=30", "-filter_complex", "concat", clip], check=True)
        canvas.convert(clip.as_uri(), {(200, 6): f"{self.root}/x-*.jpg", (96, 6): f"{self.root}/y-*.jpg"}, 10)
        self.assertTrue((self.root / "y-20.jpg").exists())
        raw = subprocess.run(["ffmpeg", "-v", "error", "-i", self.root / "x-20.jpg", "-f", "rawvideo", "-pix_fmt", "rgb24",
                              "-"], check=True, capture_output=True).stdout
        self.assertEqual(len(raw), 200 * 6 * 20 * 3)
        first, last = raw[:3], raw[-3:]
        self.assertGreater(first[0], 100)
        self.assertLess(first[0], 200)              # darkened
        self.assertLess(first[2], 40)
        self.assertGreater(last[2], 100)


if __name__ == "__main__":
    unittest.main()
