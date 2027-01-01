"""Draws designer/icon.ico: the designer's wordmark, G8 over 15, in keycaps.

Every size is drawn for itself, so each keycap is a whole number of pixels.
Needs Pillow. Run from anywhere: python tools/icon.py
"""
import pathlib
from PIL import Image, ImageDraw

LETTERS = ["111100101101111", "111101111101111", "010110010010111", "111100111001111"]  # as in page/data.js
LIME, BLACK = (0xE5, 0xFF, 0x00, 255), (0x16, 0x17, 0x19, 255)
# Icon size: keycap width and height with its gap, and the gap.
SIZES = {16: (2, 1, 0), 20: (2, 1, 0), 24: (3, 2, 0), 32: (4, 2, 0), 40: (5, 3, 0), 48: (6, 4, 0), 64: (8, 5, 1), 128: (16, 10, 2), 256: (32, 20, 3)}


def draw(size, plate=LIME, caps=BLACK):
    w, h, gap = SIZES[size]
    image = Image.new("RGBA", (size, size))
    d = ImageDraw.Draw(image)
    d.rectangle((0, 0, size - 1, size - 1), plate)
    left, top = (size - 7 * w + gap) // 2, (size - 11 * h + gap) // 2
    for n, bits in enumerate(LETTERS):
        for i, bit in enumerate(bits):
            if bit == "1":
                x = left + (i % 3 + n % 2 * 4) * w
                y = top + (i // 3 + n // 2 * 6) * h
                d.rectangle((x, y, x + w - gap - 1, y + h - gap - 1), caps)
    return image


if __name__ == "__main__":
    images = [draw(s) for s in sorted(SIZES, reverse=True)]
    out = pathlib.Path(__file__).parent.parent / "designer" / "icon.ico"
    images[0].save(out, sizes=[i.size for i in images], append_images=images[1:])
