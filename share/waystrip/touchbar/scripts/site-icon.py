#!/usr/bin/env python3
"""Save a site's icon, as a Firefox-based browser already keeps it, and print where.

  site-icon.py ORIGIN FOLDER     such as https://www.youtube.com; prints nothing if no browser has one
"""
from pathlib import Path
import re
import shutil
import sqlite3
import sys
import tempfile

# Profile folders, below the home directory or a Flatpak's own.
PROFILES = (".zen", ".config/zen", ".mozilla/firefox", ".config/mozilla/firefox", ".librewolf", ".config/librewolf")
# Large enough for a sharp 20 px icon on a scaled screen.
WIDTH = 48


def databases(home):
    roots = [home, *(home / ".var/app").glob("*")]
    found = [path for root in roots for folder in PROFILES for path in (root / folder).glob("*/favicons.sqlite")]
    return sorted(found, key=lambda path: -path.stat().st_mtime)


def icons(database, origin):
    """(width, uses, data) of the icons of the site's pages, or else its favicon.ico."""
    # A running browser locks the file, and its latest changes are in the -wal beside it.
    with tempfile.TemporaryDirectory() as folder:
        for path in (database, database.with_name(database.name + "-wal")):
            if path.exists():
                shutil.copyfile(path, Path(folder, path.name))
        connection = sqlite3.connect(Path(folder, database.name))
        try:
            # "0" follows "/", so this is every address that starts with the origin and a slash.
            site = (origin + "/", origin + "0")
            return connection.execute("""SELECT width, count(*), data FROM moz_icons JOIN moz_icons_to_pages ON icon_id = moz_icons.id
                JOIN moz_pages_w_icons ON page_id = moz_pages_w_icons.id WHERE page_url >= ? AND page_url < ? AND data IS NOT NULL GROUP BY moz_icons.id""", site).fetchall() or connection.execute(
                "SELECT width, 1, data FROM moz_icons WHERE root = 1 AND icon_url >= ? AND icon_url < ? AND data IS NOT NULL", site).fetchall()
        finally:
            connection.close()


def best(found):
    """The smallest that is large enough, else the largest; of equals the one most pages use."""
    return min(found, key=lambda icon: (icon[0] < WIDTH, icon[0] if icon[0] >= WIDTH else -icon[0], -icon[1]))[2]


def save(origin, folder, home):
    for database in databases(home):
        try:
            found = icons(database, origin)
        except (OSError, sqlite3.Error):
            continue
        if found:
            data = best(found)
            kind = ".svg" if b"<svg" in data[:2000] else ".png"
            path = folder / (re.sub(r"[^\w.-]+", "_", origin) + kind)
            folder.mkdir(parents=True, exist_ok=True)
            path.write_bytes(data)
            return path
    return None


if __name__ == "__main__":
    saved = save(sys.argv[1], Path(sys.argv[2]), Path.home())
    if saved:
        print(saved)
