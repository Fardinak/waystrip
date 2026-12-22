#!/usr/bin/env python3
"""Downloads the emoji, and their names and keywords, into this bar's data/.

emoji-data.py update      the newest emoji, and every language already here
emoji-data.py add LANG    the names and keywords in another language, such as
                          fa, de or pt_BR; only in your own copy of the bar

It changes the copy of the bar it is in. The bar reloads by itself.

emoji.json          the emoji, without skin tones, by category
emoji-words/LANG.tsv
                    EMOJI <tab> NAME <tab> KEYWORDS <tab> MORE KEYWORDS, in
                    lower case, words separated by spaces, with ' for
                    apostrophes. The name and keywords are from Unicode's
                    CLDR annotations, the others (English only) from
                    muan/emojilib.
"""

import json
import re
import sys
import unicodedata
import urllib.error
import urllib.request
from pathlib import Path

SHELL = Path(__file__).resolve().parent.parent
DATA = SHELL / "data"
WORDS = DATA / "emoji-words"
NEWEST_EMOJI = 16.0  # fonts lag behind the standard

EMOJI_TEST = "https://unicode.org/Public/emoji/latest/emoji-test.txt"
CLDR = "https://raw.githubusercontent.com/unicode-org/cldr-json/main/cldr-json"
ANNOTATIONS = CLDR + "/cldr-annotations-full/annotations/{}/annotations.json"
DERIVED = CLDR + "/cldr-annotations-derived-full/annotationsDerived/{}/annotations.json"
EMOJILIB = "https://raw.githubusercontent.com/muan/emojilib/main/dist/emoji-en-US.json"


def fetch(url, missing_ok=False):
    try:
        with urllib.request.urlopen(url, timeout=60) as response:
            return response.read().decode("utf-8")
    except urllib.error.HTTPError as error:
        if missing_ok and error.code == 404:
            return None
        sys.exit(f"emoji-data: {url}: {error}")
    except OSError as error:
        sys.exit(f"emoji-data: {url}: {error}")


def plain(emoji):
    """Without variation selectors, as CLDR and emojilib may write it."""
    return emoji.replace("\ufe0f", "")


def emoji_groups(text):
    groups = []
    for line in text.splitlines():
        if line.startswith("# group: "):
            groups.append({"name": line[9:].strip(), "emoji": []})
        match = re.match(r"([0-9A-F ]+?)\s*; fully-qualified\s*# (\S+) E([\d.]+) ", line)
        if match and not re.search("1F3F[B-F]", match[1]) and float(match[3]) <= NEWEST_EMOJI:
            groups[-1]["emoji"].append(match[2])
    return [g for g in groups if g["emoji"]]


# Kept inside a word, though not at its ends: apostrophes, and the joiners
# Persian and Indic scripts write within words.
JOINERS = "'\u200c\u200d"


def word_character(c):
    """Letters, digits and the marks Python's \\w leaves out, such as Hindi's
    vowel signs."""
    return c.isalnum() or c in JOINERS or unicodedata.category(c).startswith("M")


def words_of(phrases):
    """Their words, once each, with one kind of apostrophe, as typed words
    are looked up."""
    seen = {}
    for phrase in phrases:
        text = "".join(c if word_character(c) else " " for c in phrase.lower().replace("’", "'"))
        for word in text.split():
            word = word.strip(JOINERS)
            if word:
                seen[word] = True
    return list(seen)


def annotations(language):
    """{plain emoji: (name, keywords)} in `language`, from CLDR."""
    found = {}
    for url, key in (DERIVED, "annotationsDerived"), (ANNOTATIONS, "annotations"):
        text = fetch(url.format(language.replace("_", "-")), missing_ok=True)
        if text is None:
            continue
        for emoji, entry in json.loads(text)[key]["annotations"].items():
            found[plain(emoji)] = (entry.get("tts", [""])[0], entry.get("default", []))
    return found


def write_language(language, groups):
    found = annotations(language)
    if not found:
        sys.exit(f"emoji-data: CLDR has no emoji names in {language!r}")
    extra = {}
    if language == "en":
        for emoji, keywords in json.loads(fetch(EMOJILIB)).items():
            extra[plain(emoji)] = [k.replace("_", " ") for k in keywords[1:]]
    lines = []
    for group in groups:
        for emoji in group["emoji"]:
            name, keywords = found.get(plain(emoji), ("", []))
            if not name:
                continue
            name_words = words_of([name])
            keyword_words = [w for w in words_of(keywords) if w not in name_words]
            more = [w for w in words_of(extra.get(plain(emoji), [])) if w not in name_words + keyword_words]
            lines.append(f"{emoji}\t{' '.join(name_words)}\t{' '.join(keyword_words)}\t{' '.join(more)}\n")
    WORDS.mkdir(parents=True, exist_ok=True)
    rewrite(WORDS / f"{language}.tsv", "".join(lines))
    print(f"emoji-data: {language}: {len(lines)} emoji")


def rewrite(path, text):
    """In place, so a running bar notices."""
    with open(path, "a+", encoding="utf-8") as file:
        file.seek(0)
        file.truncate()
        file.write(text)


def in_source():
    root = SHELL.parent.parent.parent
    return (root / "Cargo.toml").exists() and (root / "crates/waystrip").is_dir()


def main():
    command = sys.argv[1:2]
    if command == ["update"] and len(sys.argv) == 2:
        groups = emoji_groups(fetch(EMOJI_TEST))
        DATA.mkdir(exist_ok=True)
        rewrite(DATA / "emoji.json", json.dumps(groups, ensure_ascii=False, separators=(",", ":")) + "\n")
        print(f"emoji-data: {sum(len(g['emoji']) for g in groups)} emoji")
        for language in sorted({p.stem for p in WORDS.glob("*.tsv")} | {"en"}):
            write_language(language, groups)
    elif command == ["add"] and len(sys.argv) == 3:
        language = sys.argv[2]
        if not re.fullmatch(r"[a-z]{2,3}(_[A-Z][a-z]{3})?(_[A-Z]{2}|_\d{3})?", language):
            sys.exit(f"emoji-data: {language!r} isn't a language code such as fa, de or pt_BR")
        if in_source():
            sys.exit("emoji-data: this is waystrip's source, which ships English only. Run the copy in your own bar.")
        groups = json.loads((DATA / "emoji.json").read_text(encoding="utf-8"))
        write_language(language, groups)
    else:
        sys.exit(__doc__)


if __name__ == "__main__":
    main()
