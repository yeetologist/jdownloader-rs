import json
import os
import random

rng = random.Random(int(os.environ["RUST_ANYTHING_SEED"]))
widths = (16, 31, 32, 33, 63, 64)
for i in range(int(os.environ["RUST_ANYTHING_CASES"])):
    limit = 1 << (widths[i % len(widths)] - 1)
    x = rng.randrange(-limit, limit)
    y = rng.randrange(-(1 << 31), 1 << 31)
    print(json.dumps({"fn": "castExactToInt", "args": [x]}))
    print(json.dumps({"fn": "multiplyExact", "args": [x, y]}))
