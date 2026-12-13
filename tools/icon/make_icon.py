"""Draw the DeskComp logo, a cat's face, and write it as the app and tray icon.

    python tools/icon/make_icon.py

Writes to assets/icon: deskcomp.ico, which the manager uses and which serves as
a favicon; deskcomp.res, the same images in the form the linker puts into the
engine; and deskcomp.png.
"""

import io
import struct
from pathlib import Path

from PIL import Image, ImageDraw

ROOT = Path(__file__).resolve().parents[2]
SIZES = [16, 20, 24, 32, 40, 48, 64, 256]
# Drawn this many times larger, then shrunk, for smooth edges.
SUPER = 8

OUTLINE = (74, 46, 32)
FUR = (244, 176, 102)
STRIPE = (214, 134, 66)
CREAM = (255, 240, 219)
PINK = (240, 128, 128)
EYE = (44, 28, 20)
WHITE = (255, 255, 255)

# In a 100 x 100 square.
EARS = [[(8, 47), (12, 6), (45, 25)], [(92, 47), (88, 6), (55, 25)]]
INNER_EARS = [[(15, 34), (17, 16), (32, 25)], [(85, 34), (83, 16), (68, 25)]]
HEAD = (6, 20, 94, 95)


def logo(size):
    """The logo at one size. Small ones have thicker lines and less detail."""
    canvas = Image.new("RGBA", (size * SUPER, size * SUPER), (0, 0, 0, 0))
    draw = ImageDraw.Draw(canvas)
    unit = size * SUPER / 100

    def points(shape):
        return [(x * unit, y * unit) for x, y in shape]

    def oval(box, colour):
        draw.ellipse([value * unit for value in box], fill=colour)

    # The outline is at least a pixel wide at every size.
    line = max(3.5, 100 / size)
    left, top, right, bottom = HEAD
    for ear in EARS:
        closed = points(ear + ear[:2])
        draw.line(closed, fill=OUTLINE, width=round(2 * line * unit), joint="curve")
    oval((left - line, top - line, right + line, bottom + line), OUTLINE)
    for ear in EARS:
        draw.polygon(points(ear), fill=FUR)
    oval(HEAD, FUR)
    for ear in INNER_EARS:
        draw.polygon(points(ear), fill=PINK)

    if size >= 32:
        for x, height in ((37, 12), (50, 16), (63, 12)):
            oval((x - 3, 22, x + 3, 22 + height), STRIPE)
    oval((27, 62, 73, 93), CREAM)

    wide, tall = (10, 12) if size >= 32 else (11, 13)
    for x in (30, 70):
        oval((x - wide, 55 - tall, x + wide, 55 + tall), EYE)
        if size >= 24:
            oval((x - 1, 45, x + 7, 53), WHITE)
    draw.polygon(points([(42, 67), (58, 67), (50, 76)]), fill=PINK)

    if size >= 48:
        width = round(2.2 * unit)
        for x in (43, 57):
            draw.arc([v * unit for v in (x - 7, 70, x + 7, 84)], 0, 180, fill=OUTLINE, width=width)
        for side in (-1, 1):
            for start, end in (((26, 72), (3, 68)), ((26, 79), (5, 83))):
                mirrored = [(50 + side * (50 - x), y) for x, y in (start, end)]
                draw.line(points(mirrored), fill=OUTLINE, width=width)

    return canvas.resize((size, size), Image.LANCZOS)


def image_data(size):
    """One icon image, without the file header an .ico puts before it."""
    small = logo(size)
    buffer = io.BytesIO()
    # Windows reads PNG at 256, and expects plain bitmaps below that.
    small.save(buffer, "ICO", sizes=[(size, size)], bitmap_format="png" if size == 256 else "bmp")
    length, offset = struct.unpack_from("<II", buffer.getvalue(), 6 + 8)
    return buffer.getvalue()[offset : offset + length]


def directory(images, last_field):
    """The list of images, which an .ico and a resource file end differently."""
    parts = [struct.pack("<HHH", 0, 1, len(images))]
    for index, (size, data) in enumerate(images):
        byte = size % 256  # 256 is written as 0
        parts.append(struct.pack("<BBBBHHI", byte, byte, 0, 0, 1, 32, len(data)))
        parts.append(last_field(index))
    return b"".join(parts)


def write_ico(path, images):
    start = 6 + 16 * len(images)
    offsets = [start + sum(len(d) for _, d in images[:i]) for i in range(len(images))]
    listing = directory(images, lambda i: struct.pack("<I", offsets[i]))
    path.write_bytes(listing + b"".join(data for _, data in images))


def resource(kind, number, data):
    header = struct.pack(
        "<IIHHHHIHHII", len(data), 32, 0xFFFF, kind, 0xFFFF, number, 0, 0x1030, 0x0409, 0, 0
    )
    return header + data + b"\0" * (-len(data) % 4)


def write_res(path, images):
    icon, group = 3, 14
    empty = struct.pack("<IIHHHHIHHII", 0, 32, 0xFFFF, 0, 0xFFFF, 0, 0, 0, 0, 0, 0)
    entries = [resource(icon, i + 1, data) for i, (_, data) in enumerate(images)]
    listing = directory(images, lambda i: struct.pack("<H", i + 1))
    path.write_bytes(empty + b"".join(entries) + resource(group, 1, listing))


def main():
    out = ROOT / "assets" / "icon"
    out.mkdir(exist_ok=True)
    images = [(size, image_data(size)) for size in SIZES]
    write_ico(out / "deskcomp.ico", images)
    write_res(out / "deskcomp.res", images)
    logo(256).save(out / "deskcomp.png", optimize=True)
    print(f"wrote {out}")


if __name__ == "__main__":
    main()
