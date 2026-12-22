#!/usr/bin/env python3
"""Stands in for the default bar's scripts/text-input.py in the harness.

fake-text-input.py FILE [...]

Prints FILE's contents whenever they change, and appends what it is told to
FILE.log.
"""
import select
import sys

path = sys.argv[1]
shown = None
while True:
    with open(path) as file:
        text = file.read()
    if text != shown:
        shown = text
        print(text, end="", flush=True)
    if select.select([sys.stdin], [], [], 0.02)[0]:
        line = sys.stdin.readline()
        if not line:
            break
        with open(path + ".log", "a") as file:
            file.write(line)
