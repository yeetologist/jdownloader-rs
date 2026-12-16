import json
import os
import random

rng = random.Random(int(os.environ['RUST_ANYTHING_SEED']))


def signed():
    return rng.randrange(-(1 << 31), 1 << 31)


def emit(name, *args):
    print(json.dumps({'fn': name, 'args': args}))


for i in range(int(os.environ['RUST_ANYTHING_CASES'])):
    pixel = signed()
    other = signed() if i % 2 else pixel ^ rng.randrange(256)
    channels = [rng.randrange(256) if i % 2 else signed() for _ in range(3)]
    emit('rgb2lab', *channels)
    emit('rgbToHex', channels)
    for name in ('rgb2hsv', 'rgb2cmyk', 'getRGB', 'hexToRgb', 'getRGBDistance'):
        emit(name, pixel)
    for name in ('getRGBColorDifference1', 'getRGBColorDifference2',
                 'getRGBColorDifference3', 'getCMYKColorDifference1'):
        emit(name, pixel, other)
