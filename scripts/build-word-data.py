#!/usr/bin/env python3
"""Builds share/waystrip/touchbar/data/, for the emoji and word suggestions.

build-word-data.py SENTENCES EMOJI

SENTENCES  Tatoeba's English sentences, eng_sentences.tsv.bz2 from
           https://downloads.tatoeba.org/exports/per_language/eng/
EMOJI      https://unicode.org/Public/emoji/latest/emoji-test.txt

Needs hunspell with an en_US dictionary (in $DICPATH, if not system-wide), and
2 GB of memory. Takes about a minute.

emoji.json  the emoji, without skin tones, by category
words.txt   WORD COUNT, most frequent first
next.txt    CONTEXT <tab> TOTAL KINDS <tab> WORD COUNT WORD COUNT...
            what followed one or two words, or <s>, the start of a sentence:
            how often anything did, how many different words, and the likeliest
"""

import bz2
import json
import re
import subprocess
import sys
from collections import Counter, defaultdict
from pathlib import Path

DATA = Path(__file__).resolve().parent.parent / "share/waystrip/touchbar/data"
NEWEST_EMOJI = 16.0  # fonts lag behind the standard
MIN_COUNT, MIN_PAIR, MIN_TRIPLE = 3, 2, 4
MAX_AFTER_ONE, MAX_AFTER_TWO = 40, 8

TOKEN = re.compile(r"[A-Za-z]+(?:'[A-Za-z]+)*|[.!?]+(?=\s|$)|[^\s,\"“”()]")
# Most other capitalised words are the few names Tatoeba's sentences are about.
CAPITALS = set("""I I'm I'll I've I'd God Christmas Easter Halloween Internet
Monday Tuesday Wednesday Thursday Friday Saturday Sunday January February March April May June July
August September October November December English French German Spanish Italian Portuguese Dutch
Russian Chinese Japanese Korean Arabic Persian Turkish Greek Latin American British Canadian
Australian European African Asian Indian Mexican America Europe Africa Asia Australia Canada
England Britain France Germany Italy Spain Japan China India Russia Mexico Brazil
London Paris Berlin Tokyo York New""".split())
# Never suggested, though not marked as misspelled either.
UNWANTED = re.compile(r"(sex|porn|xxx|nud[ei]|fuck|shit|cunt|bitch|cock|pussy|whore|slut|tits|boob|nigg|fag"
                      r"|penis|vagina|dildo|cum$|orgasm|masturb|blowjob|rap(e|es|ed|ist|ists)$|horny|erotic|incest)", re.I)


def emoji(path):
    groups = []
    for line in open(path, encoding="utf-8"):
        if line.startswith("# group: "):
            groups.append({"name": line[9:].strip(), "emoji": []})
        match = re.match(r"([0-9A-F ]+?)\s*; fully-qualified\s*# (\S+) E([\d.]+) ", line)
        if match and not re.search("1F3F[B-F]", match[1]) and float(match[3]) <= NEWEST_EMOJI:
            groups[-1]["emoji"].append(match[2])
    return [g for g in groups if g["emoji"]]


def sentences(path):
    """Lists of words; None for what isn't one."""
    for line in bz2.open(path, "rt", encoding="utf-8"):
        words = []
        for token in TOKEN.findall(line.rstrip("\n").split("\t", 2)[2].replace("’", "'")):
            if token[0] in ".!?":
                yield words
                words = []
            elif not token[0].isalpha() or (words and token[0].isupper() and token not in CAPITALS):
                words.append(None)
            else:
                words.append(token)
        yield words


def spelled_right(words):
    return set(subprocess.run(["hunspell", "-G", "-i", "utf-8", "-d", "en_US"], input="\n".join(words),
                              text=True, capture_output=True, check=True).stdout.split("\n"))


def main():
    DATA.mkdir(exist_ok=True)
    (DATA / "emoji.json").write_text(json.dumps(emoji(sys.argv[2]), ensure_ascii=False, separators=(",", ":")) + "\n")

    everything = [s for s in sentences(sys.argv[1]) if s]
    counts, forms = Counter(), defaultdict(Counter)
    for sentence in everything:
        for i, word in enumerate(sentence):
            if word:
                counts[word.lower()] += 1
                if i:  # the first one's capital says nothing
                    forms[word.lower()][word] += 1
    written = {}
    for word, count in counts.items():
        if count >= MIN_COUNT and not UNWANTED.match(word) and (len(word) > 1 or word in "ai"):
            written[word] = forms[word].most_common(1)[0][0] if forms[word] else word
    right = spelled_right(sorted(written.values()))
    written = {word: form for word, form in written.items() if form in right}

    pairs, triples = defaultdict(Counter), defaultdict(Counter)
    for sentence in everything:
        words = ["<s>"] + [w.lower() if w and w.lower() in written else None for w in sentence]
        for i in range(1, len(words)):
            if words[i] and words[i - 1]:
                pairs[words[i - 1]][words[i]] += 1
                if i > 1 and words[i - 2]:
                    triples[words[i - 2] + " " + words[i - 1]][words[i]] += 1

    with open(DATA / "words.txt", "w") as file:
        for word in sorted(written, key=lambda w: (-counts[w], w)):
            file.write(f"{written[word]} {counts[word]}\n")
    rows = []
    for table, least, most in (pairs, MIN_PAIR, MAX_AFTER_ONE), (triples, MIN_TRIPLE, MAX_AFTER_TWO):
        for context, after in table.items():
            kept = [(w, n) for w, n in sorted(after.items(), key=lambda p: (-p[1], p[0])) if n >= least][:most]
            if kept:
                listed = " ".join(f"{written[w]} {n}" for w, n in kept)
                rows.append(f"{context}\t{sum(after.values())} {len(after)}\t{listed}\n")
    (DATA / "next.txt").write_text("".join(sorted(rows)))
    print(f"{len(written)} words, {len(rows)} contexts")


if __name__ == "__main__":
    main()
