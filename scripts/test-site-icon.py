#!/usr/bin/env python3
from importlib.util import module_from_spec, spec_from_file_location
from pathlib import Path
import sqlite3
import tempfile
import unittest

spec = spec_from_file_location("site_icon", Path(__file__).parent.parent / "share/waystrip/touchbar/scripts/site-icon.py")
site_icon = module_from_spec(spec)
spec.loader.exec_module(site_icon)


class SiteIconTests(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.home = Path(folder.name)
        profile = self.home / ".var/app/app.example.zen/.zen/a.Default (release)"
        profile.mkdir(parents=True)
        # Left open and locked, with everything still in the write-ahead log, as in a running browser.
        browser = sqlite3.connect(profile / "favicons.sqlite", isolation_level=None)
        self.addCleanup(browser.close)
        browser.executescript("""PRAGMA locking_mode = EXCLUSIVE; PRAGMA journal_mode = WAL;
            CREATE TABLE moz_icons (id INTEGER PRIMARY KEY, icon_url TEXT, width INTEGER, root INTEGER DEFAULT 0, data BLOB);
            CREATE TABLE moz_pages_w_icons (id INTEGER PRIMARY KEY, page_url TEXT);
            CREATE TABLE moz_icons_to_pages (page_id INTEGER, icon_id INTEGER);
            INSERT INTO moz_icons VALUES (1, 'https://cdn.example/16', 16, 0, CAST('small' AS BLOB)), (2, 'https://cdn.example/48', 48, 0, CAST('rare' AS BLOB)), (3, 'https://cdn.example/48b', 48, 0, CAST('right' AS BLOB)),
                (4, 'https://cdn.example/144', 144, 0, CAST('big' AS BLOB)), (5, 'https://root.example/favicon.ico', 32, 1, CAST('<svg/>' AS BLOB)), (6, 'https://cdn.example/other', 48, 0, CAST('other' AS BLOB));
            INSERT INTO moz_pages_w_icons VALUES (1, 'https://video.example/a'), (2, 'https://video.example/b'), (3, 'https://video.example.org/');
            INSERT INTO moz_icons_to_pages VALUES (1, 1), (1, 2), (1, 3), (2, 3), (1, 4), (3, 6);""")

    def saved(self, origin):
        path = site_icon.save(origin, self.home / "cache", self.home)
        return path and (path.name, path.read_bytes())

    def test_icon_of_the_site_only(self):
        self.assertEqual(self.saved("https://video.example"), ("https_video.example.png", b"right"))
        self.assertEqual(self.saved("https://root.example"), ("https_root.example.svg", b"<svg/>"))
        self.assertIsNone(self.saved("https://unknown.example"))

    def test_largest_when_all_are_small(self):
        self.assertEqual(site_icon.best([(16, 9, b"a"), (32, 1, b"b")]), b"b")


if __name__ == "__main__":
    unittest.main()
