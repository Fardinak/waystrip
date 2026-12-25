# Licences of the data

The files in `data/` were made from these, and changed: selected, counted and
rewritten into other formats.

| File | Made from | Licence |
|---|---|---|
| `emoji.json` | [Unicode](https://unicode.org/Public/emoji/)'s emoji-test.txt, © Unicode, Inc. | [Unicode License v3](Unicode-3.0.txt) |
| `emoji-words/` | The emoji annotations of [Unicode CLDR](https://github.com/unicode-org/cldr-json), © Unicode, Inc. | [Unicode License v3](Unicode-3.0.txt) |
| `emoji-words/en.tsv` | Also the keywords of [emojilib](https://github.com/muan/emojilib), © Mu-An Chiou | [MIT](emojilib-MIT.txt) |
| `words.txt`, `next.txt` | The English sentences of [Tatoeba](https://tatoeba.org), by its contributors | [CC BY 2.0 FR](CC-BY-2.0-FR.txt), <https://creativecommons.org/licenses/by/2.0/fr/> |

`words.txt` and `next.txt` hold how often words, and words after one another,
occur in the sentences, not the sentences. `scripts/build-word-data.py` in
Waystrip's source made them, `scripts/emoji-data.py` in the bar the others.
