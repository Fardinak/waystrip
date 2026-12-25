#!/usr/bin/env python3
"""Runs the default bar's text-input.py against a pretend desktop."""

from contextlib import contextmanager
import json
import os
from pathlib import Path
import select
import signal
import socket
import struct
import subprocess
import sys
import tempfile
import unittest

HELPER = Path(__file__).parent.parent / "share/waystrip/touchbar/scripts/text-input.py"
SPELLER = """#!/usr/bin/env python3
import sys
print("@(#) pretend hunspell", flush=True)
for line in sys.stdin:
    word = line[1:].strip()
    fixes = {"teh": "tech, the", "dont": "font, don't"}.get(word)
    print(f"& {word} 2 1: {fixes}\\n" if fixes else "# zzz 1\\n" if word == "zzz" else "*\\n", flush=True)
"""


class Desktop:
    """The compositor's side of input-method-unstable-v2, and Hyprland's sockets."""

    def __init__(self, test, *arguments, window=("editor", "Untitled"), languages="en_US", manager=True):
        folder = tempfile.TemporaryDirectory()
        test.addCleanup(folder.cleanup)
        home = self.home = Path(folder.name)
        for path in "bin", "hunspell", "hypr/x":
            (home / path).mkdir(parents=True)
        (home / "bin/hunspell").write_text(SPELLER)
        (home / "bin/hunspell").chmod(0o755)
        for kind in "aff", "dic":
            (home / f"hunspell/en_US.{kind}").touch()
        listener, ask, events = (self.listen(test, home / p) for p in
                                 ("wayland", "hypr/x/.socket.sock", "hypr/x/.socket2.sock"))
        self.helper = subprocess.Popen(
            [sys.executable, HELPER, "wayland", "--languages", languages, *arguments],
            stdin=subprocess.PIPE, stdout=subprocess.PIPE,
            env={"PATH": f"{home}/bin:{os.environ['PATH']}", "XDG_RUNTIME_DIR": str(home), "XDG_DATA_HOME": str(home),
                 "HYPRLAND_INSTANCE_SIGNATURE": "x"})
        self.wayland = listener.accept()[0]
        test.addCleanup(self.wayland.close)
        self.buffer = b""
        self.text, self.cursor = b"", 0
        self.serial = 0
        self.request(1, 1), self.request(1, 0)
        for i, name in enumerate(["wl_seat"] + ["zwp_input_method_manager_v2"] * manager, 1):
            text = name.encode() + b"\0"
            self.event(2, 0, struct.pack("=II", i, len(text)) + text + b"\0" * (-len(text) % 4) + struct.pack("=I", 1))
        self.event(3, 0, b"\0" * 4)
        if manager:
            self.request(5, 0)
            self.events = events.accept()[0]
            test.addCleanup(self.events.close)
            asked = ask.accept()[0]
            asked.recv(100)
            asked.sendall(json.dumps({"class": window[0], "title": window[1]}).encode())
            asked.close()
            # It starts looking with the first event.
            self.done()
            assert not self.read()["active"]
        test.addCleanup(self.stop)

    @staticmethod
    def listen(test, path):
        sock = socket.socket(socket.AF_UNIX)
        test.addCleanup(sock.close)
        sock.settimeout(10)
        sock.bind(str(path))
        sock.listen()
        return sock

    def stop(self):
        self.helper.stdin.close()
        self.helper.wait(10)
        self.helper.stdout.close()

    def event(self, target, opcode, body=b""):
        self.wayland.sendall(struct.pack("=II", target, (8 + len(body)) << 16 | opcode) + body)

    def request(self, target, opcode):
        """The body of the next request, which must be this one."""
        while True:
            if len(self.buffer) >= 8:
                found, word = struct.unpack_from("=II", self.buffer)
                if len(self.buffer) >= word >> 16:
                    body, self.buffer = self.buffer[8 : word >> 16], self.buffer[word >> 16 :]
                    if found == 2:  # binding a global
                        continue
                    assert (found, word & 0xFFFF) == (target, opcode), (found, word & 0xFFFF)
                    return body
            self.wayland.settimeout(10)
            self.buffer += self.wayland.recv(4096)

    def done(self):
        self.serial += 1
        self.event(6, 5)

    def enter(self, hint=0, purpose=0):
        self.text, self.cursor = b"", 0
        self.event(6, 0)
        self.event(6, 4, struct.pack("=II", hint, purpose))
        return self.write("")

    def leave(self):
        self.event(6, 1)
        self.done()
        return self.read()

    def write(self, text, after=""):
        """Sets the field's text around the cursor; what the helper makes of it."""
        self.send(text, after)
        return self.read()

    def send(self, text, after=""):
        self.text, self.cursor = (text + after).encode(), len(text.encode())
        data = self.text + b"\0"
        self.event(6, 2, struct.pack("=I", len(data)) + data + b"\0" * (-len(data) % 4)
                   + struct.pack("=II", self.cursor, self.cursor))
        self.done()

    def type(self, text):
        for i in range(len(text)):
            field = self.write(text[: i + 1])
        return field

    def edited(self):
        """The text after the helper's edit."""
        before = after = 0
        word = struct.unpack_from("=II", self.wayland.recv(8, socket.MSG_PEEK))[1]
        if word & 0xFFFF == 2:
            before, after = struct.unpack("=II", self.request(6, 2))
        body = self.request(6, 0)
        new = body[4 : 3 + struct.unpack_from("=I", body)[0]]
        assert struct.unpack("=I", self.request(6, 3))[0] == self.serial
        return (self.text[: self.cursor - before] + new + self.text[self.cursor + after :]).decode()

    def tell(self, **message):
        self.helper.stdin.write(json.dumps(message).encode() + b"\n")
        self.helper.stdin.flush()

    @contextmanager
    def busy(self):
        """Has the helper find all that is sent meanwhile at once."""
        self.helper.send_signal(signal.SIGSTOP)
        os.waitpid(self.helper.pid, os.WUNTRACED)
        try:
            yield
        finally:
            self.helper.send_signal(signal.SIGCONT)

    def read(self, timeout=3):
        if not select.select([self.helper.stdout], [], [], timeout)[0]:
            return None
        return json.loads(self.helper.stdout.readline())


class TextInputTests(unittest.TestCase):
    def test_only_in_text_fields(self):
        desktop = Desktop(self)
        self.assertTrue(desktop.enter()["active"])
        self.assertFalse(desktop.leave()["active"])
        self.assertTrue(desktop.enter(purpose=5)["active"])  # an address
        self.assertFalse(desktop.enter(purpose=8)["active"])  # a password

    def test_emoji(self):
        desktop = Desktop(self)
        self.assertFalse(desktop.enter()["suggests"])
        desktop.text, desktop.cursor = "añb".encode(), 3
        desktop.tell(type="insert", text="😀")
        self.assertEqual(desktop.edited(), "añ😀b")

    def test_emoji_for_the_word_being_typed(self):
        desktop = Desktop(self)  # without --suggest too
        desktop.enter()
        field = desktop.write("I am thin")
        self.assertEqual((field["query"], field["emoji"]), ("thin", []))
        self.assertIn("🤔", field["found"])
        field = desktop.write("I am thinking")
        self.assertEqual(field["emoji"][0], "🤔")
        self.assertEqual(field["found"][: len(field["emoji"])], field["emoji"])
        desktop.tell(type="emoji", id=field["id"], text="🤔")
        self.assertEqual(desktop.edited(), "I am 🤔 ")
        self.assertEqual(desktop.read()["query"], "")
        # The word changed since: put in at the cursor instead.
        field = desktop.write("You are thinking")
        desktop.tell(type="emoji", id=field["id"] - 1, text="🤔")
        self.assertEqual(desktop.edited(), "You are thinking🤔")
        self.assertEqual(desktop.read()["query"], "")
        for text, after in ("I am thinking ", ""), ("I am thinking.", ""), ("I am think", "ing"):
            self.assertEqual(desktop.write(text, after)["query"], "")

    def test_typing_at_the_same_time_as_a_tap(self):
        for typed_first in True, False:
            with self.subTest(typed_first=typed_first):
                desktop = Desktop(self)
                desktop.enter()
                field = desktop.write("I am think")
                with desktop.busy():
                    if typed_first:
                        desktop.send("I am thinki")
                    desktop.tell(type="emoji", id=field["id"], text="🤔")
                    if not typed_first:
                        desktop.send("I am thinki")
                # Not in place of the word: it isn't the one that was tapped for.
                self.assertEqual(desktop.edited(), "I am thinki🤔")

    def test_emoji_for_words_with_apostrophes_marks_and_joiners(self):
        desktop = Desktop(self)
        desktop.enter()
        for text in "at three o'clock", "at three o’clock":
            self.assertIn("🕒", desktop.write(text)["emoji"])
        for word in "हिन्दी", "آتش‌نشانی", "क्‍ष":
            self.assertEqual(desktop.write("x " + word)["query"], word)
        self.assertEqual(desktop.write("x हिन", "्दी")["query"], "")

    def test_not_in_terminals(self):
        desktop = Desktop(self, "--suggest", window=("kitty", "~"))
        desktop.event(6, 0)
        desktop.done()
        self.assertIsNone(desktop.read(0.5))
        desktop.events.sendall(b"activewindow>>editor,Untitled\n")
        self.assertTrue(desktop.read()["active"])
        desktop.events.sendall(b"activewindow>>kitty,~\n")
        self.assertFalse(desktop.read()["active"])

    def test_next_and_complete(self):
        desktop = Desktop(self, "--suggest")
        field = desktop.enter()
        self.assertEqual((field["mode"], field["typed"]), ("next", False))
        self.assertTrue(field["items"][0][0].isupper())
        field = desktop.write("Thank ")
        self.assertEqual((field["mode"], field["typed"], field["items"][0]), ("next", True, "you"))
        field = desktop.write("Thank yo")
        self.assertEqual((field["mode"], field["word"], field["items"][0]), ("complete", "yo", "you"))
        desktop.tell(type="choose", id=field["id"], text="you")
        self.assertEqual(desktop.edited(), "Thank you ")

    def test_fix(self):
        desktop = Desktop(self, "--suggest")
        desktop.enter()
        field = desktop.write("I dont ", "know")
        self.assertEqual((field["mode"], field["word"], field["items"][0]), ("fix", "dont", "don't"))
        # Not what was shown, so not taken.
        desktop.tell(type="choose", id=field["id"] - 1, text="don't")
        desktop.tell(type="choose", id=field["id"], text="don't")
        self.assertEqual(desktop.edited(), "I don't know")

    def test_keep(self):
        desktop = Desktop(self, "--suggest")
        desktop.enter()
        field = desktop.write("teh ")
        self.assertEqual(field["mode"], "fix")
        desktop.tell(type="keep", id=field["id"])
        self.assertNotEqual(desktop.read()["mode"], "fix")
        self.assertNotEqual(desktop.write("so teh ")["mode"], "fix")

    def learned(self, desktop):
        desktop.stop()
        path = desktop.home / "waystrip/words.json"
        if not path.exists():
            return {}
        self.assertEqual(path.stat().st_mode & 0o777, 0o600)
        return json.loads(path.read_text())["counts"]

    def test_learns_words_but_not_misspellings(self):
        desktop = Desktop(self, "--suggest")
        desktop.enter()
        desktop.type("flurbish teh flurbish ")
        self.assertEqual(desktop.write("flurbish teh flurbish flu")["items"][0], "flurbish")
        self.assertEqual(self.learned(desktop), {"flurbish": 2})

    def test_does_not_learn_in_private_windows(self):
        desktop = Desktop(self, "--suggest", window=("firefox", "Some page — Mozilla Firefox Private Browsing"))
        desktop.enter()
        desktop.type("flurbish ")
        self.assertEqual(self.learned(desktop), {})

    def test_gives_way_to_another_input_method(self):
        desktop = Desktop(self)
        desktop.event(6, 6)
        self.assertEqual(desktop.read(), {"type": "unavailable"})
        self.assertEqual(desktop.helper.wait(10), 0)

    def test_desktop_without_input_methods(self):
        desktop = Desktop(self, manager=False)
        self.assertEqual(desktop.read(), {"type": "unavailable"})


if __name__ == "__main__":
    unittest.main()
