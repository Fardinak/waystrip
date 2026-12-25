#!/usr/bin/env python3
"""Follows the desktop's focused text field for the Touch Bar.

Registers as the desktop's input method (input-method-unstable-v2). It never
grabs the keyboard: typing goes straight to the app, as without it.

Prints a JSON object per line:
  {"type": "field", "id": 7, "active": true, "suggests": true,
   "typed": true,
   "mode": "fix" | "complete" | "next" | "", "word": "teh", "items": ["the"],
   "query": "think", "emoji": ["🤔"], "found": ["🤔", "💭"]}
      `active` is false without a text field, and in passwords, number fields
      and terminals. `suggests` is whether words can be suggested here,
      `typed` whether the field's text just changed. `query` is the word
      being typed, `emoji` those it is a whole word of the name or keywords
      of, and `found` those too that have a word starting with it.
  {"type": "unavailable"}   another input method is running; it then exits

Reads them, too:
  {"type": "insert", "text": "x"}
  {"type": "choose", "id": 7, "text": "the"}   take a suggestion
  {"type": "keep", "id": 7}                    `word` is spelled right
  {"type": "emoji", "id": 7, "text": "🤔"}      in place of `query`, if it's
                                               still there; else inserted

With --suggest it checks spelling with hunspell, and learns which words you
type after which, kept in $XDG_DATA_HOME/waystrip/words.json and nowhere else.
Misspellings aren't learned, nor is anything in private browser windows.
"""

import argparse
import bisect
import glob
import heapq
import json
import math
import os
import re
import selectors
import shutil
import signal
import socket
import struct
import subprocess
import sys
import time
import unicodedata

DATA = os.path.join(os.path.dirname(os.path.realpath(__file__)), "..", "data")
DATA_HOME = os.environ.get("XDG_DATA_HOME") or os.path.expanduser("~/.local/share")

# zwp_text_input_v3 content hints and purposes.
HIDDEN, SENSITIVE = 0x40, 0x80
NORMAL, ALPHA, URL, EMAIL, NAME = 0, 1, 5, 6, 7


def marks():
    """A class of the combining marks, such as Hindi's vowel signs, which
    Python's \\w leaves out."""
    ranges, start = [], None
    for code in range(0x30000):  # above, only variation selectors
        if unicodedata.category(chr(code))[0] == "M":
            start = code if start is None else start
        elif start is not None:
            ranges.append(f"\\U{start:08x}-\\U{code - 1:08x}")
            start = None
    return "[" + "".join(ranges) + "]"


MARK = marks()
LETTER = r"(?:[^\W\d_]" + MARK + "*)"
# Within a word: apostrophes, and the joiners Persian and Indic scripts use.
JOINER = "['’\u200c\u200d]"
LETTERS = LETTER + "+(?:" + JOINER + LETTER + "+)*"
WORD = re.compile(LETTERS)
# A plain word, with punctuation around it: not a path, address or identifier.
TOKEN = re.compile(r"[\"'“‘«(\[]*(" + LETTERS + r")(['’]?)([.,!?;:…)\]\"'”’»،؛؟]*)")
MAX_ITEMS = 8
MAX_EMOJI, MAX_FOUND = 12, 80
START = "<s>"
# How much the statistics count against what you typed yourself: as if you had
# typed this many words, and this many after the same one.
OWN_WORDS, OWN_PAIRS = 3000, 4
CLOSENESS = 1.5


def say(message):
    print(json.dumps(message, ensure_ascii=False), flush=True)


# --- Wayland ---------------------------------------------------------------


class Unavailable(Exception):
    pass


class InputMethod:
    """The few requests and events of input-method-unstable-v2 needed."""

    def __init__(self, display):
        path = display if display.startswith("/") else os.path.join(os.environ["XDG_RUNTIME_DIR"], display)
        self.sock = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
        self.sock.connect(path)
        self.buffer = b""
        self.serial = 0  # the number of done events, as the protocol wants
        self.pending = self.blank()
        self.current = self.blank()
        self.replaced, self.replaced_until = None, 0
        self.fields = 0  # how many fields were entered
        self.globals = {}
        self.sync_done = False
        self.request(1, 1, struct.pack("=I", 2))  # wl_display.get_registry
        self.request(1, 0, struct.pack("=I", 3))  # wl_display.sync
        while not self.sync_done:
            self.read()
        seat = self.globals.get("wl_seat")
        manager = self.globals.get("zwp_input_method_manager_v2")
        if not seat or not manager:
            raise Unavailable
        self.bind(seat, "wl_seat", 4)
        self.bind(manager, "zwp_input_method_manager_v2", 5)
        self.request(5, 0, struct.pack("=II", 4, 6))  # get_input_method

    @staticmethod
    def blank():
        return {"active": False, "text": None, "cursor": 0, "anchor": 0, "hint": 0, "purpose": 0}

    @staticmethod
    def string(text):
        data = text.encode() + b"\0"
        return struct.pack("=I", len(data)) + data + b"\0" * (-len(data) % 4)

    def request(self, target, opcode, body=b""):
        self.sock.sendall(struct.pack("=II", target, (8 + len(body)) << 16 | opcode) + body)

    def bind(self, name, interface, new_id):
        self.request(2, 0, struct.pack("=I", name) + self.string(interface) + struct.pack("=II", 1, new_id))

    def read(self):
        """Handles what has arrived; True if the field's state changed."""
        data = self.sock.recv(65536)
        if not data:
            raise ConnectionError("the desktop closed the connection")
        self.buffer += data
        changed = False
        while len(self.buffer) >= 8:
            target, word = struct.unpack_from("=II", self.buffer)
            size = word >> 16
            if len(self.buffer) < size:
                break
            body, self.buffer = self.buffer[8:size], self.buffer[size:]
            changed |= self.event(target, word & 0xFFFF, body)
        return changed

    def event(self, target, opcode, body):
        def text_at(offset):
            size = struct.unpack_from("=I", body, offset)[0]
            return body[offset + 4 : offset + 3 + size], offset + 4 + size + (-size % 4)

        if target == 1 and opcode == 0:
            raise ConnectionError("wayland error: " + text_at(8)[0].decode(errors="replace"))
        if target == 2 and opcode == 0:
            interface, _ = text_at(4)
            self.globals.setdefault(interface.decode(), struct.unpack_from("=I", body)[0])
        elif target == 3:
            self.sync_done = True
        elif target == 6:
            if opcode == 0:  # activate: everything starts over
                self.pending = {**self.blank(), "active": True}
                self.fields += 1
            elif opcode == 1:
                self.pending = self.blank()
            elif opcode == 2:
                text, offset = text_at(0)
                cursor, anchor = struct.unpack_from("=II", body, offset)
                self.pending.update(text=text, cursor=cursor, anchor=anchor)
            elif opcode == 4:
                hint, purpose = struct.unpack("=II", body)
                self.pending.update(hint=hint, purpose=purpose)
            elif opcode == 5:
                self.serial += 1
                if self.replaced and time.monotonic() < self.replaced_until and self.replaced == tuple(
                        self.pending[k] for k in ("text", "cursor", "anchor")):
                    for k in ("text", "cursor", "anchor"):
                        self.pending[k] = self.current[k]
                self.current = dict(self.pending)
                return True
            elif opcode == 6:
                raise Unavailable
        return False

    def edit(self, text, before=0, after=0):
        """Replaces the bytes around the cursor with `text`."""
        if before or after:
            self.request(6, 2, struct.pack("=II", before, after))
        self.request(6, 0, self.string(text))
        self.request(6, 3, struct.pack("=I", self.serial))
        # Assume it was made, until the app reports otherwise. Firefox first
        # reports the old text again, and after a change that keeps the length
        # it leaves it at that.
        field = self.current
        if field["text"] is not None:
            self.replaced = (field["text"], field["cursor"], field["anchor"])
            self.replaced_until = time.monotonic() + 1
            start, end = sorted((field["cursor"], field["anchor"]))
            left = field["text"][: start - before] + text.encode()
            field.update(text=left + field["text"][end + after :], cursor=len(left), anchor=len(left))
            self.pending = dict(field)


# --- The focused window ----------------------------------------------------


def terminals():
    """The window classes of the installed terminals."""
    names = {"foot", "kitty", "alacritty", "xterm"}
    dirs = [DATA_HOME] + (os.environ.get("XDG_DATA_DIRS") or "/usr/local/share:/usr/share").split(":")
    for path in {f for d in dirs for f in glob.glob(os.path.join(d, "applications", "*.desktop"))}:
        try:
            with open(path, encoding="utf-8", errors="replace") as file:
                entry = file.read()
        except OSError:
            continue
        if re.search(r"^Categories=.*\bTerminalEmulator\b", entry, re.M):
            names.add(os.path.basename(path)[: -len(".desktop")].lower())
            names.update(c.strip().lower() for c in re.findall(r"^StartupWMClass=(.+)", entry, re.M))
    return names


class Window:
    """The focused window's class and title, on Hyprland; elsewhere empty."""

    def __init__(self):
        self.name = self.title = ""
        self.sock = None
        self.buffer = b""
        self.terminals = terminals()
        signature = os.environ.get("HYPRLAND_INSTANCE_SIGNATURE")
        if not signature:
            return
        base = os.path.join(os.environ["XDG_RUNTIME_DIR"], "hypr", signature)
        try:
            self.sock = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
            self.sock.connect(os.path.join(base, ".socket2.sock"))
            with socket.socket(socket.AF_UNIX, socket.SOCK_STREAM) as ask:
                ask.settimeout(2)
                ask.connect(os.path.join(base, ".socket.sock"))
                ask.sendall(b"j/activewindow")
                answer = b""
                while chunk := ask.recv(65536):
                    answer += chunk
            window = json.loads(answer)
            self.name, self.title = window.get("class", ""), window.get("title", "")
        except (OSError, ValueError):
            pass

    def read(self):
        data = self.sock.recv(65536)
        if not data:
            return False
        *lines, self.buffer = (self.buffer + data).split(b"\n")
        for line in lines:
            event, _, value = line.decode(errors="replace").partition(">>")
            if event == "activewindow":
                self.name, _, self.title = value.partition(",")
        return True

    @property
    def terminal(self):
        return self.name.lower() in self.terminals

    @property
    def private(self):
        return bool(re.search(r"private browsing|incognito|inprivate", self.title, re.I))


# --- Words -----------------------------------------------------------------


class Speller:
    """One hunspell process per dictionary, for the words in its script."""

    def __init__(self, dictionary):
        self.command = ["hunspell", "-a", "-i", "utf-8", "-d", dictionary]
        self.process = None
        self.cache = {}

    def check(self, word):
        """None if spelled right, else the suggestions."""
        word = word.replace("’", "'")
        if word not in self.cache:
            if len(self.cache) > 5000:
                self.cache.clear()
            self.cache[word] = self.ask(word)
        return self.cache[word]

    def ask(self, word):
        try:
            if self.process is None or self.process.poll() is not None:
                self.process = subprocess.Popen(
                    self.command, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                    stderr=subprocess.DEVNULL, encoding="utf-8")
                self.process.stdout.readline()
            self.process.stdin.write("^" + word + "\n")
            self.process.stdin.flush()
            answers = []
            while (line := self.process.stdout.readline()).strip():
                answers.append(line.strip())
        except OSError:
            return None
        for line in answers:
            if line[0] == "&":
                found = line.split(": ", 1)[1].split(", ")
                # "dont" is "don't" before it is "font".
                return sorted(found, key=lambda s: s.replace("'", "").lower() != word.lower())
            if line[0] == "#":
                return []
        return None


def find_dictionary(language):
    dirs = [os.path.join(DATA_HOME, "hunspell"), "/usr/share/hunspell", "/usr/share/myspell"]
    for path in (os.path.join(d, language) for d in dirs):
        if os.path.exists(path + ".dic") and os.path.exists(path + ".aff"):
            return path
    return None


class Words:
    def __init__(self, languages):
        self.latin = self.arabic = None
        for language in languages if shutil.which("hunspell") else []:
            dictionary = find_dictionary(language)
            if not dictionary:
                print("text-input: no dictionary for " + language, file=sys.stderr)
            elif language[:2] in ("fa", "ar", "ur"):
                self.arabic = self.arabic or Speller(dictionary)
            else:
                self.latin = self.latin or Speller(dictionary)
        # How often each word and what follows one or two others was seen.
        self.seen, self.total, self.sorted, self.follow = {}, 1, [], {}
        if any(l.startswith("en") for l in languages):
            self.load()
        self.path = os.path.join(DATA_HOME, "waystrip", "words.json")
        self.counts, self.pairs, self.kept = {}, {}, []
        try:
            with open(self.path, encoding="utf-8") as file:
                saved = json.load(file)
            self.counts, self.pairs, self.kept = saved["counts"], saved["pairs"], saved["kept"]
        except (OSError, ValueError, KeyError):
            pass
        self.dirty = False

    def load(self):
        try:
            with open(os.path.join(DATA, "words.txt"), encoding="utf-8") as file:
                for line in file:
                    word, count = line.split()
                    self.seen[word] = int(count)
            with open(os.path.join(DATA, "next.txt"), encoding="utf-8") as file:
                for line in file:
                    first, _, rest = line.partition("\t")
                    self.follow[first] = rest
        except (OSError, ValueError) as error:
            print("text-input:", error, file=sys.stderr)
        self.total = sum(self.seen.values()) or 1
        self.sorted = sorted((w.lower(), w) for w in self.seen)

    def save(self):
        if not self.dirty:
            return
        self.dirty = False
        # Forget what was only seen once when it grows large.
        if len(self.counts) > 20000:
            self.counts = {w: n for w, n in self.counts.items() if n > 1}
        if len(self.pairs) > 20000:
            self.pairs = {a: b for a, b in self.pairs.items() if sum(b.values()) > 1}
        os.makedirs(os.path.dirname(self.path), mode=0o700, exist_ok=True)
        temporary = self.path + ".new"
        descriptor = os.open(temporary, os.O_WRONLY | os.O_CREAT | os.O_TRUNC, 0o600)
        with os.fdopen(descriptor, "w", encoding="utf-8") as file:
            json.dump({"counts": self.counts, "pairs": self.pairs, "kept": self.kept}, file, ensure_ascii=False)
        os.replace(temporary, self.path)

    def fixes(self, word):
        """None if `word` is fine, else what it may be."""
        if len(word) < 2 or word in self.kept or word.lower() in self.kept or (word.isupper() and len(word) <= 5):
            return None
        speller = self.arabic if "\u0600" <= word[0] <= "\u06ff" else self.latin if word[0] < "\u0250" else None
        return speller.check(word) if speller else None

    def likely(self, context, prefix="", among=None):
        """The words that may come after `context`, likeliest first: those
        that start with `prefix`, or those `among` a speller's."""
        low = prefix.lower().replace("’", "'")

        def fits(word):
            return len(word) > len(low) and word.lower().startswith(low)

        # What followed the last word, then the last two: the more specific,
        # the more it counts, as far as it has been seen often enough.
        keys = [context[-1], " ".join(context)] if len(context) > 1 else list(context)
        levels = []
        for key in keys:
            if row := self.follow.get(key):
                numbers, _, rest = row.partition("\t")
                total, kinds = map(int, numbers.split())
                rest = rest.split()
                levels.append((dict(zip(rest[::2], map(int, rest[1::2]))), total, kinds))
        for key in keys:
            if mine := self.pairs.get(key):
                levels.append((mine, sum(mine.values()), OWN_PAIRS))

        found = {w for counts, _, _ in levels for w in counts if fits(w)}
        found.update(w for w in self.counts if fits(w))
        if low:
            start = bisect.bisect_left(self.sorted, (low, ""))
            end = bisect.bisect_left(self.sorted, (low + "\uffff", ""))
            found.update(w for _, w in heapq.nlargest(
                MAX_ITEMS, (p for p in self.sorted[start:end] if fits(p[1])), key=lambda p: self.seen[p[1]]))
        mine = sum(self.counts.values())

        def chance(word):
            p = (self.counts.get(word, 0) + OWN_WORDS * self.seen.get(word, 0) / self.total) / (mine + OWN_WORDS)
            for counts, total, others in levels:
                p = (counts.get(word, 0) + others * p) / (total + others)
            return p

        if among is not None:
            # The speller lists the closest first; only a much likelier word
            # comes before those.
            order = {w: math.log(chance(w) + 1e-9) - CLOSENESS * i for i, w in enumerate(among)}
            return sorted(among, key=lambda w: -order[w])
        return heapq.nlargest(MAX_ITEMS, found, key=chance)

    def learn(self, word, context):
        if len(word) > 30 or (len(word) == 1 and word.lower() not in "ai" and word.isascii()):
            return
        # A capital that only starts the sentence isn't part of the word.
        if context == (START,) and word[1:].islower() and word.lower() in self.seen:
            word = word.lower()
        if self.fixes(word) is not None:
            return  # a misspelling, unless it's kept
        self.counts[word] = self.counts.get(word, 0) + 1
        for key in {context[-1], " ".join(context)} if context else ():
            following = self.pairs.setdefault(key, {})
            following[word] = following.get(word, 0) + 1
        self.dirty = True

    def keep(self, word):
        self.kept.append(word)
        self.dirty = True


class Emoji:
    """The emoji's names and keywords, from data/emoji-words/, in every
    language there."""

    def __init__(self):
        # word: {emoji: (rank, order)}. First the emoji named only that, then
        # those with it in their name or keywords, in Unicode's order, which
        # has the common ones first; then those with it in the other keywords.
        self.index = {}
        for path in sorted(glob.glob(os.path.join(DATA, "emoji-words", "*.tsv"))):
            try:
                with open(path, encoding="utf-8") as file:
                    for order, line in enumerate(file):
                        emoji, name, keywords, more = line.rstrip("\n").split("\t")
                        name = name.split()
                        ranks = (0 if len(name) == 1 else 1, name), (1, keywords.split()), (2, more.split())
                        for rank, words in ranks:
                            for word in words:
                                found = self.index.setdefault(word, {})
                                found[emoji] = min(found.get(emoji, (3,)), (rank, order))
            except (OSError, ValueError) as error:
                print("text-input:", path, error, file=sys.stderr)
        self.words = sorted(self.index)

    def match(self, query):
        """Those `query` is a word of, best first; then those with a word that
        starts with it."""
        query = query.lower().replace("’", "'")
        whole = self.index.get(query, {})
        prefixed = {}
        if len(query) > 1:
            start = bisect.bisect_left(self.words, query)
            end = bisect.bisect_left(self.words, query + "\uffff")
            for word in self.words[start:end]:
                for emoji, rank in self.index[word].items():
                    if emoji not in whole:
                        prefixed[emoji] = min(prefixed.get(emoji, (3,)), rank)
        whole = sorted(whole, key=whole.get)
        return whole[:MAX_EMOJI], (whole + sorted(prefixed, key=prefixed.get))[:MAX_FOUND]


def typing_word(left, right):
    """The word that ends at the cursor, if it's a plain word."""
    token = left[max(left.rfind(c) for c in " \n\t\xa0") + 1 :]
    match = TOKEN.fullmatch(token) if token else None
    if not match or match[2] or match[3] or re.match(r"[\w@/\\-]|" + MARK, right):
        return ""
    return match[1]


# --- Putting them together -------------------------------------------------


class Suggestions:
    """What to offer at the cursor, and what taking it replaces."""

    def __init__(self, mode="", word="", items=(), before="", after="", ending="", context=()):
        self.mode, self.word, self.items = mode, word, list(items)
        self.before, self.after = before, after  # the text taken out around the cursor
        self.ending = ending  # put in after the word
        self.context = context


def context_of(text):
    """The last one or two words of the sentence `text` ends in, START where
    it starts, and nothing if it isn't words, such as after a number."""
    sentence = re.split(r"[.!?…؟][\"'”’)]*\s+|\n", text)[-1]
    context = [START]
    for token in sentence.split()[-2:]:
        match = TOKEN.fullmatch(token)
        context.append(match[1].lower().replace("’", "'") if match else None)
    if len(sentence.split()) > 1:
        context = context[1:]
    context = context[-2:]
    if context[-1] is None:
        return ()
    return tuple(context if context[0] is not None else context[1:])


def like(word, model):
    """`word`, capitalised as `model` is."""
    if len(model) > 1 and model.isupper():
        return word.upper()
    return word[0].upper() + word[1:] if model[:1].isupper() else word


def suggest(words, left, right):
    start = max(left.rfind(c) for c in " \n\t\xa0") + 1
    token = left[start:]
    if token:
        match = TOKEN.fullmatch(token)
        if not match:
            return Suggestions()
        word, apostrophe, tail = match.groups()
        left_of_word = left[: start + match.start(1)]
        if apostrophe or tail:
            return Suggestions()
        rest = re.match("(?:[^\\W\\d_]|" + MARK + ")*(?:" + JOINER + LETTER + "+)*", right)[0]
        if re.match(r"[\w@/\\-]|[.:]\w", right[len(rest):]):
            return Suggestions()
        context = context_of(left_of_word)
        whole = word + rest
        fixes = words.fixes(whole)
        if fixes:
            fixes = words.likely(context, among=fixes)
        if not rest:
            found = words.likely(context, word)
            if found or fixes is None:
                if fixes and len(word) > 2 and word.islower():
                    # It may be done and misspelled; likelier than a name.
                    found.sort(key=lambda w: w[0].isupper())
                    names = sum(w[0].isupper() for w in found)
                    found[len(found) - names : len(found) - names] = fixes[:2]
                found = [like(w, word) for w in found]
                return Suggestions("complete" if found else "", word, found, word, "",
                                   "" if right[:1].isspace() else " ", context)
        if fixes is None:
            return Suggestions()
        return Suggestions("fix", whole, fixes, word, rest, "", context)

    # After a space: the word before it if it's misspelled, else the next one.
    match = re.search(r"(\S+)([ \xa0])$", left)
    if match and (token := TOKEN.fullmatch(match[1])):
        fixes = words.fixes(token[1])
        if fixes is not None:
            tail = token[2] + token[3] + match[2]
            context = context_of(left[: match.start(1) + token.start(1)])
            fixes = words.likely(context, among=fixes)
            return Suggestions("fix", token[1], fixes, token[1] + tail, "", tail, context)
    if right[:1].isalnum():
        return Suggestions()
    context = context_of(left)
    if not context or (left and not left[-1].isspace()):
        return Suggestions()
    found = words.likely(context)
    if context == (START,):
        found = [w[0].upper() + w[1:] for w in found]
    return Suggestions("next" if found else "", "", found, "", "", "" if right[:1].isspace() else " ", context)


class Helper:
    def __init__(self, arguments):
        self.method = InputMethod(arguments.display)
        self.window = Window()
        self.words = Words(arguments.languages.split(",")) if arguments.suggest else None
        self.emoji = Emoji()
        self.query = ""
        self.id = 0
        self.last = None
        self.offer = Suggestions()
        self.content = None  # which field, and its text
        self.seen = None  # the text left of the cursor, to notice typing
        self.commands = b""

    def split(self):
        """The text on either side of the cursor, or None with a selection."""
        field = self.method.current
        if field["text"] is None or field["cursor"] != field["anchor"]:
            return None
        return (field["text"][: field["cursor"]].decode(errors="ignore"),
                field["text"][field["cursor"] :].decode(errors="ignore"))

    def update(self):
        field = self.method.current
        active = (field["active"] and not self.window.terminal and not field["hint"] & HIDDEN
                  and field["purpose"] in (NORMAL, ALPHA, URL, EMAIL, NAME))
        readable = bool(active and field["text"] is not None
                        and not field["hint"] & SENSITIVE and field["purpose"] in (NORMAL, ALPHA))
        suggests = bool(readable and self.words)
        sides = self.split() if readable else None
        if sides and suggests:
            self.notice(sides[0])
            self.offer = suggest(self.words, *sides)
        else:
            self.offer = Suggestions()
        self.seen = sides[0] if sides else None
        offer = self.offer
        offer.items = [i for i in dict.fromkeys(offer.items) if i != offer.word][:MAX_ITEMS]
        self.query = typing_word(*sides) if sides else ""
        emoji, found = self.emoji.match(self.query) if self.query else ([], [])
        state = {"active": active, "suggests": suggests, "mode": offer.mode, "word": offer.word, "items": offer.items,
                 "query": self.query, "emoji": emoji, "found": found}
        content = (self.method.fields, field["text"]) if readable else None
        typed = bool(content and self.content and content[0] == self.content[0] and content != self.content)
        self.content = content
        # A new id even if it looks the same: the text around it changed.
        self.id += 1
        if state != self.last or offer.mode or typed:
            self.last = state
            say({"type": "field", "id": self.id, "typed": typed, **state})

    def notice(self, left):
        """Learns a word once the space or punctuation after it is typed."""
        if self.seen is None or self.window.private or left[:-1] != self.seen or not left:
            return
        if left[-1].isspace() or left[-1] in ".,!?;:؟،":
            token = TOKEN.fullmatch(re.split(r"\s", self.seen)[-1])
            if token and not token[2] and not token[3]:
                start = len(self.seen) - len(token[0]) + token.start(1)
                self.words.learn(token[1], context_of(self.seen[:start]))

    def command(self, message):
        kind = message.get("type")
        if not (self.last and self.last["active"]):
            return
        if kind == "emoji" and message.get("id") == self.id and self.query and (sides := self.split()):
            ending = "" if sides[1][:1].isspace() else " "
            self.method.edit(str(message["text"]) + ending, len(self.query.encode()))
            self.update()
        elif kind in ("insert", "emoji"):  # an emoji when the word has changed
            self.method.edit(str(message["text"]))
            self.update()
        elif message.get("id") != self.id:
            return  # the text has changed since it was shown
        elif kind == "choose":
            offer, text = self.offer, str(message["text"])
            if text in offer.items:
                self.method.edit(text + offer.ending, len(offer.before.encode()), len(offer.after.encode()))
                if not self.window.private:
                    self.words.learn(text, offer.context)
                self.update()
        elif kind == "keep" and self.offer.mode == "fix":
            self.words.keep(self.offer.word)
            self.update()

    def run(self):
        selector = selectors.DefaultSelector()
        selector.register(self.method.sock, selectors.EVENT_READ, "field")
        selector.register(sys.stdin.fileno(), selectors.EVENT_READ, "command")
        if self.window.sock:
            selector.register(self.window.sock, selectors.EVENT_READ, "window")
        saved = time.monotonic()
        self.method.read()
        self.update()
        while True:
            dirty = self.words and self.words.dirty
            ready = {key.data for key, _ in selector.select(20 if dirty else None)}
            # What the field says comes before the commands, whichever was
            # first: they are checked against, and edit, the text as it is now.
            changed = "field" in ready and self.method.read()
            if "window" in ready:
                if not self.window.read():
                    selector.unregister(self.window.sock)
                changed = True
            if changed:
                self.update()
            if "command" in ready:
                data = os.read(sys.stdin.fileno(), 65536)
                if not data:
                    return
                *lines, self.commands = (self.commands + data).split(b"\n")
                for line in lines:
                    try:
                        self.command(json.loads(line))
                    except (ValueError, KeyError, AttributeError) as error:
                        print("text-input: bad command:", error, file=sys.stderr)
            if dirty and time.monotonic() - saved > 20:
                self.words.save()
                saved = time.monotonic()


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("display", help="the desktop's WAYLAND_DISPLAY")
    parser.add_argument("--suggest", action="store_true")
    parser.add_argument("--languages", default="en_US")
    arguments = parser.parse_args()
    signal.signal(signal.SIGTERM, lambda *_: sys.exit(0))
    # waystrip starts the shell, and so this, with it blocked.
    signal.pthread_sigmask(signal.SIG_UNBLOCK, {signal.SIGTERM, signal.SIGINT})
    helper = None
    try:
        helper = Helper(arguments)
        helper.run()
    except Unavailable:
        say({"type": "unavailable"})
    except (OSError, KeyboardInterrupt) as error:
        print("text-input:", error, file=sys.stderr)
        sys.exit(1)
    finally:
        if helper and helper.words:
            helper.words.save()


if __name__ == "__main__":
    main()
