#!/usr/bin/env python3
from importlib.util import module_from_spec, spec_from_file_location
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from unittest import mock
from urllib.error import HTTPError, URLError

SCRIPT = Path(__file__).parent.parent / "share/waystrip/touchbar/scripts/youtube-art.py"
spec = spec_from_file_location("youtube_art", SCRIPT)
youtube_art = module_from_spec(spec)
spec.loader.exec_module(youtube_art)

VIDEO = "-a_bcdefghi"
JPEG = b"\xff\xd8\xff..."
NO_THUMBNAIL = HTTPError("", 404, "Not Found", {}, None)


def address(name):
    return f"https://yt3.ggpht.com/{name}=s88-c-k-c0x00ffffff-no-rj"


def answer(owner):
    """What YouTube sends back: the parts not asked for are empty."""
    contents = [{}, {"videoSecondaryInfoRenderer": {"owner": {"videoOwnerRenderer": owner}}}, {}]
    return {"contents": {"twoColumnWatchNextResults": {"results": {"results": {"contents": contents}}}}}


def one(*widths):
    return answer({"thumbnail": {"thumbnails": [{"url": address(w), "width": w, "height": w} for w in widths]}})


class YouTubeArtTests(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.folder = Path(folder.name) / "images"

    def save(self, *answers, short=False):
        with mock.patch.object(youtube_art, "download", side_effect=answers) as self.download:
            return youtube_art.save(VIDEO, self.folder, short)

    def test_smallest_that_is_large_enough(self):
        self.assertEqual(youtube_art.channel(one(48, 88, 176)), address(88))
        self.assertEqual(youtube_art.channel(one(24, 48)), address(48))

    def test_first_of_several_channels(self):
        avatars = [{"avatarViewModel": {"image": {"sources": [{"url": address(name)}]}}} for name in ("first", "second")]
        self.assertEqual(youtube_art.channel(answer({"avatarStack": {"avatarStackViewModel": {"avatars": avatars}}})), address("first"))

    def test_no_image(self):
        unknown = {"contents": {"twoColumnWatchNextResults": {"results": {"results": {}}}}}
        for other in (unknown, {}, [], None, answer({}), answer([]), one(), answer({"thumbnail": {"thumbnails": [{"url": None}]}})):
            self.assertIsNone(youtube_art.channel(other), other)
        for url in ("http://yt3.ggpht.com/a", "https://example.org/a", "https://example.org/.ggpht.com/a", "file:///etc/passwd"):
            self.assertIsNone(youtube_art.channel(answer({"thumbnail": {"thumbnails": [{"url": url}]}})), url)

    def test_only_the_video_is_sent(self):
        request = youtube_art.question(VIDEO)
        self.assertEqual(json.loads(request.data), {"context": {"client": youtube_art.CLIENT}, "videoId": VIDEO})
        self.assertEqual(sorted(request.headers), ["Content-type", "X-goog-fieldmask"])

    def test_thumbnail(self):
        path = self.save(JPEG)
        self.assertEqual((path, path.read_bytes()), (self.folder / (VIDEO + ".jpg"), JPEG))
        self.assertEqual(self.download.call_args.args, (f"https://i.ytimg.com/vi/{VIDEO}/mqdefault.jpg",))
        self.assertEqual(self.save(), path)     # not looked up again

    def test_channel_without_a_thumbnail(self):
        path = self.save(NO_THUMBNAIL, json.dumps(one(88)), JPEG)
        self.assertEqual((path, path.read_bytes()), (self.folder / (VIDEO + "-channel.jpg"), JPEG))
        self.assertEqual(self.download.call_args.args, (address(88),))
        self.assertEqual(self.save(), path)

    def test_channel_of_a_short(self):
        self.save(JPEG)
        path = self.save(json.dumps(one(88)), JPEG, short=True)
        self.assertEqual(path, self.folder / (VIDEO + "-channel.jpg"))
        self.assertEqual(self.save(short=True), path)

    def test_failures_leave_nothing(self):
        self.assertIsNone(self.save(NO_THUMBNAIL, json.dumps(answer({}))))
        found = json.dumps(one(88))
        # Only a missing thumbnail leads to the channel; other failures are tried again later.
        for answers in ([URLError("offline")], [HTTPError("", 503, "Busy", {}, None)], [b"<html>"], [NO_THUMBNAIL, URLError("offline")],
                        [NO_THUMBNAIL, b"<html>"], [NO_THUMBNAIL, found, URLError("offline")], [NO_THUMBNAIL, found, b"<html>"]):
            with self.assertRaises((OSError, ValueError)):
                self.save(*answers)
        self.assertFalse(self.folder.exists())

    def test_oldest_are_removed(self):
        self.folder.mkdir()
        for age, name in enumerate(("newer", "older", "oldest")):
            (self.folder / (name + ".jpg")).touch()
            os.utime(self.folder / (name + ".jpg"), (1000 - age, 1000 - age))
        with mock.patch.object(youtube_art, "KEEP", 2):
            self.save(JPEG)
        self.assertEqual({p.name for p in self.folder.iterdir()}, {VIDEO + ".jpg", "newer.jpg"})

    def test_command(self):
        def run(video):
            # Nothing listens there, so that this never gets to YouTube.
            return subprocess.run([sys.executable, SCRIPT, video, self.folder], capture_output=True, text=True,
                                  env={**os.environ, "https_proxy": "http://127.0.0.1:9", "no_proxy": ""})
        for video in ("", "short", VIDEO + "x", "../../../ab", VIDEO + "\n"):
            self.assertIn("not a YouTube video", run(video).stderr)
        offline = run(VIDEO)
        self.assertEqual((offline.returncode, offline.stdout), (1, ""))
        self.assertNotIn("Traceback", offline.stderr)
        self.folder.mkdir()
        (self.folder / (VIDEO + ".jpg")).touch()
        self.assertEqual(run(VIDEO).stdout, f"{self.folder}/{VIDEO}.jpg\n")


if __name__ == "__main__":
    unittest.main()
