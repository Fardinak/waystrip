#!/usr/bin/env python3
"""Save a YouTube video's thumbnail, or else its channel's image, and print where.

    youtube-art.py VIDEO_ID FOLDER [short]

The thumbnail is VIDEO_ID.jpg, 16:9; the channel's image is VIDEO_ID-channel.jpg,
square. A short gets the channel's: its thumbnail is a tall picture between
blurred sides. Prints nothing if YouTube has neither, and fails if it can't be
asked. An image saved before is only printed.

For the channel this asks what YouTube's own pages ask, without an account or
cookies. It is undocumented and may change; then there is no image.
"""
from http.client import HTTPException
import json
import os
from pathlib import Path
import re
import signal
import sys
from urllib.error import HTTPError
import urllib.request

THUMBNAIL = "https://i.ytimg.com/vi/%s/mqdefault.jpg"     # 320x180
ADDRESS = "https://www.youtube.com/youtubei/v1/next?prettyPrint=false"
CLIENT = {"clientName": "WEB", "clientVersion": "2.20261201.00.00"}
OWNER = "contents.twoColumnWatchNextResults.results.results.contents.videoSecondaryInfoRenderer.owner.videoOwnerRenderer."
# Only these fields are sent back. A video by several channels has a stack of images instead.
FIELDS = OWNER + "thumbnail.thumbnails," + OWNER + "avatarStack.avatarStackViewModel.avatars.avatarViewModel.image.sources"
IMAGE = re.compile(r"https://[\w-]+\.(ggpht|googleusercontent)\.com/[!-~]+")
WIDTH = 84              # of the channel's image at its widest
KEEP = 500              # images in the folder
LARGEST = 2 << 20       # bytes to download
TIMEOUT = 20            # seconds without an answer
LONGEST = 60            # seconds in all


def download(request):
    with urllib.request.urlopen(request, timeout=TIMEOUT) as response:
        data = response.read(LARGEST + 1)
    if len(data) > LARGEST:
        raise ValueError("answer too large")
    return data


def question(video):
    body = {"context": {"client": CLIENT}, "videoId": video}
    return urllib.request.Request(ADDRESS, json.dumps(body).encode(),
                                  {"Content-Type": "application/json", "X-Goog-FieldMask": FIELDS})


def channel(answer):
    """The address of the channel's image, the first one's if there are several; None if there is none."""
    try:
        contents = answer["contents"]["twoColumnWatchNextResults"]["results"]["results"]["contents"]
        owner = next(c["videoSecondaryInfoRenderer"] for c in contents if "videoSecondaryInfoRenderer" in c)["owner"]["videoOwnerRenderer"]
        if "thumbnail" in owner:
            sizes = owner["thumbnail"]["thumbnails"]
        else:
            sizes = owner["avatarStack"]["avatarStackViewModel"]["avatars"][0]["avatarViewModel"]["image"]["sources"]
        # The smallest that is large enough, else the largest.
        width = lambda size: size.get("width", 0)
        url = min(sizes, key=lambda size: (width(size) < WIDTH, abs(width(size) - WIDTH)))["url"]
        return url if IMAGE.fullmatch(url) else None
    except (AttributeError, IndexError, KeyError, StopIteration, TypeError, ValueError):
        return None


def find(video, short):
    """The image and the end of its name, or None."""
    if not short:
        try:
            return download(THUMBNAIL % video), ".jpg"
        except HTTPError as e:
            if e.code != 404:
                raise
    url = channel(json.loads(download(question(video))))
    return (download(url), "-channel.jpg") if url else None


def save(video, folder, short=False):
    for end in ("-channel.jpg",) if short else (".jpg", "-channel.jpg"):
        path = folder / (video + end)
        if path.exists():
            path.touch()    # used last
            return path
    found = find(video, short)
    if not found:
        return None
    data, end = found
    path = folder / (video + end)
    if not data.startswith((b"\xff\xd8\xff", b"\x89PNG")):
        raise ValueError("not an image")
    folder.mkdir(parents=True, exist_ok=True)
    # Never seen half written.
    part = path.with_suffix(".part")
    part.write_bytes(data)
    os.replace(part, path)
    for old in sorted(folder.glob("*.jpg"), key=lambda p: p.stat().st_mtime)[:-KEEP]:
        old.unlink()
    return path


def main():
    video, folder, *short = sys.argv[1:]
    if not re.fullmatch(r"[A-Za-z0-9_-]{11}", video):
        sys.exit("not a YouTube video: " + video)
    # The timeout starts over with every bit received; this doesn't.
    signal.alarm(LONGEST)
    try:
        saved = save(video, Path(folder), short == ["short"])
    except (OSError, HTTPException, ValueError) as e:
        sys.exit(f"YouTube artwork: {e}")
    if saved:
        print(saved)


if __name__ == "__main__":
    main()
