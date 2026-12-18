import itertools
import json
import os
import random

rng = random.Random(int(os.environ["RUST_ANYTHING_SEED"]))
prefixes = ["A", "AΣ", "A1", "AΣ1", "Σ", "Α-", "aΣ-"]
middles = [
    "", "\u0300", "\u200c", "\u200d", "\u00ad", "_", "-", "\u2010", "\u2019", "'",
    "1", "2-", "中", "漢", "か", "ア", "ب", "ا", "β", "🦀", "😀", "é", "א", "Γ", "!",
    "한", "\u00b7", "Ⅲ", "θ", "Ｚ",
]
suffixes = ["Σ", "ΣA", "Σ1", "A", "1Σ"]
contexts = list(itertools.product(prefixes, middles, suffixes))
rng.shuffle(contexts)
labels = ["", "EXAMPLE", "K", "ſ", "A\u030a", "BU\u0308CHER", "ẞ", "İ", "ß", "한", "😀"]
for i in range(int(os.environ["RUST_ANYTHING_CASES"])):
    parts = ["".join(contexts[i % len(contexts)]), *rng.choices(labels, k=3)]
    domain = rng.choice(".。．｡").join(parts)
    for name in ("toASCII", "isAscii"):
        print(json.dumps({"fn": name, "args": [domain]}))
