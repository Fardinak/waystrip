#!/usr/bin/env python3
"""Prints the licences of the Rust crates linked into waystrip and waystripd.

They ask to be included with the binaries, so the package installs this. The
texts are those in each crate, in cargo's cache; run `cargo fetch --locked`
first. Of a crate that can be used under several licences, one of which is the
MIT licence, it takes that one.

crate-licenses/ has the texts for crates that come without:
  drm-fourcc, profiling  from their repositories
  pixman                 its repository has none either; it only names the MIT
                         licence and the author
  std                    Rust's standard library, from Rust's repository
"""
import json
from pathlib import Path
import re
import subprocess
import sys

HERE = Path(__file__).resolve().parent
MISSING = HERE / "crate-licenses"
FILE = re.compile(r"(licen[sc]e|copying|copyright|notice|unlicense)", re.I)
OTHERS = re.compile(r"apache|zlib|bsd|unlicense", re.I)
SAME_REPOSITORY = {"pixman-sys": "pixman"}


def linked():
    """The crates in the binaries: no build scripts, macros or tests."""
    host = re.search(r"^host: (.+)$", subprocess.check_output(["rustc", "-vV"], text=True), re.M)[1]
    metadata = json.loads(subprocess.check_output(
        ["cargo", "metadata", "--frozen", "--format-version", "1", "--filter-platform", host,
         "--manifest-path", HERE.parent / "Cargo.toml"]))
    packages = {p["id"]: p for p in metadata["packages"]}
    nodes = {n["id"]: n for n in metadata["resolve"]["nodes"]}
    found, todo = set(), list(metadata["workspace_members"])
    while todo:
        crate = todo.pop()
        if crate in found:
            continue
        found.add(crate)
        for dependency in nodes[crate]["deps"]:
            macro = any("proc-macro" in t["kind"] for t in packages[dependency["pkg"]]["targets"])
            if not macro and any(k["kind"] is None for k in dependency["dep_kinds"]):
                todo.append(dependency["pkg"])
    return sorted((packages[c] for c in found if packages[c]["source"]), key=lambda p: (p["name"], p["version"]))


def texts(package):
    root = Path(package["manifest_path"]).parent
    files = sorted(p for p in root.rglob("*") if p.is_file() and FILE.match(p.name))
    if "MIT" in re.split(r" OR |/", package["license"] or ""):
        files = [p for p in files if not OTHERS.search(p.name)]
    if not files:
        files = [MISSING / (SAME_REPOSITORY.get(package["name"], package["name"]) + ".txt")]
        if not files[0].exists():
            sys.exit(f"crate-licenses: {package['name']} {package['version']} has no licence text; add {files[0]}")
    return [p.read_text(encoding="utf-8").strip("\n") for p in files]


def main():
    by_text = {(MISSING / "std.txt").read_text().strip("\n"): ["Rust's standard library (MIT OR Apache-2.0)"]}
    for package in linked():
        for text in texts(package):
            by_text.setdefault(text, []).append(f"{package['name']} {package['version']} ({package['license']})")
    print("waystrip and waystripd contain these Rust crates, each under the licence below it.")
    for text, names in by_text.items():
        print("\n" + "=" * 80 + "\n" + "\n".join(names) + "\n" + "-" * 80 + "\n\n" + text)


if __name__ == "__main__":
    main()
