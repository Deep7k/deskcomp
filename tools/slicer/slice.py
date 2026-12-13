"""Turn a sprite sheet into cropped, anchored frames and a manifest.json.

    python tools/slicer/slice.py assets/packs/<pack>/sheet.png \
        --layout assets/packs/<pack>/layout.json [--preview <dir>]

The sheet needs a transparent background, which may be faint and soft-edged
(see 'solid_alpha' in the layout), or a light colourless one, such as a painted
checkerboard (see 'light_background'). Frames need not sit on an exact grid, but
each row must hold the same number of them.

A pack can draw some animations from further sheets, listed under 'sheets' with
their own settings. An animation with 'hang' is one the pet is held by: its
anchor is that fraction of the way down the character, instead of at its feet.
"""

import argparse
import json
import sys
from pathlib import Path

from PIL import Image, ImageChops, ImageDraw, ImageFilter, ImageStat

# How far a frame may be shifted sideways to line it up with the first one.
MAX_SHIFT = 30
# Visible pixels in a connected shape: below the first it is noise, from the
# second on it is a character, and in between a mark such as a "z".
MIN_PART = 10
# On a soft-edged sheet, pixels darker than this are outlines or marks, and are
# kept even when they are fainter than the fill.
DARK = 130
DARK_MIN_ALPHA = 100
# The most a painted background's red, green and blue differ from each other.
GREY_SPREAD = 40
# Grey at least this bright beside a keyed-out background is its blur.
GREY_FRINGE = 110
# Background trapped inside a character is at least this bright.
HOLE_BRIGHTNESS = 150
# How deep the light rim left outside an outline may be.
FRINGE_WIDTH = 3
MIN_BODY = 1500


class SliceError(Exception):
    pass


def key_out_light(sheet, lighter_than):
    """Clear a background painted in white or light grey, wherever it shows.

    Coloured pixels are kept however light, as are light specks too small to be
    background, such as a glint in an eye. The grey blur left along the edge of
    the background goes too, at most FRINGE_WIDTH pixels deep.
    """
    red, green, blue = sheet.convert("RGB").split()
    highest = ImageChops.lighter(ImageChops.lighter(red, green), blue)
    lowest = ImageChops.darker(ImageChops.darker(red, green), blue)
    grey = ImageChops.subtract(highest, lowest).point(lambda v: 255 if v < GREY_SPREAD else 0)
    light = sheet.convert("L").point(lambda v: 255 if v >= lighter_than else 0)
    candidates = sheet.copy()
    candidates.putalpha(ImageChops.darker(grey, light))

    alpha = sheet.getchannel("A")
    pixels = alpha.load()
    for part, _ in find_parts(candidates, 0):
        for position in part:
            pixels[position] = 0

    blur = ImageChops.darker(
        grey, sheet.convert("L").point(lambda v: 255 if v >= GREY_FRINGE else 0)
    )
    for _ in range(FRINGE_WIDTH):
        beside_clear = alpha.filter(ImageFilter.MinFilter(3)).point(lambda v: 255 if v == 0 else 0)
        alpha = ImageChops.subtract(alpha, ImageChops.darker(beside_clear, blur))
    result = sheet.copy()
    result.putalpha(alpha)
    return result


def harden_edges(sheet, solid_alpha, fringe_lighter_than, dark_min_alpha=DARK_MIN_ALPHA):
    """Turn soft transparency into hard edges: fully opaque or fully clear.

    Keeps pixels at least `solid_alpha` opaque, plus dark ones at least
    `dark_min_alpha` opaque. Then shaves off the light rim left outside the outline, at most FRINGE_WIDTH pixels deep.
    """
    alpha = sheet.getchannel("A")
    brightness = sheet.convert("L")
    solid = alpha.point(lambda value: 255 if value >= solid_alpha else 0)
    dark = ImageChops.darker(
        brightness.point(lambda value: 255 if value < DARK else 0),
        alpha.point(lambda value: 255 if value >= dark_min_alpha else 0),
    )
    mask = ImageChops.lighter(solid, dark)

    light = brightness.point(lambda value: 255 if value >= fringe_lighter_than else 0)
    for _ in range(FRINGE_WIDTH):
        # White where a neighbouring pixel is already clear.
        beside_clear = ImageChops.invert(mask.filter(ImageFilter.MinFilter(3)))
        mask = ImageChops.subtract(mask, ImageChops.darker(beside_clear, light))

    result = sheet.copy()
    result.putalpha(mask)
    return result


def clear_holes(sheet, points):
    """Erase background trapped inside a character, such as between two legs.

    Each point names one light patch on the sheet; the whole patch is cleared.
    """
    alpha = sheet.getchannel("A")
    light = sheet.convert("L").point(lambda value: 255 if value >= HOLE_BRIGHTNESS else 0)
    mask = ImageChops.darker(light, alpha.point(lambda value: 255 if value == 255 else 0))
    for x, y in points:
        if mask.getpixel((x, y)) != 255:
            raise SliceError(f"'holes' point {x}, {y} is not on a light patch")
        ImageDraw.floodfill(mask, (x, y), 128)
    result = sheet.copy()
    result.putalpha(ImageChops.subtract(alpha, mask.point(lambda v: 255 if v == 128 else 0)))
    return result


def find_parts(sheet, ignore_left):
    """Return every connected shape as (pixels, bounding box).

    Shapes starting left of `ignore_left`, such as row labels, are left out.
    """
    alpha = sheet.getchannel("A").load()
    width, height = sheet.size
    todo = {(x, y) for y in range(height) for x in range(width) if alpha[x, y]}
    parts = []
    while todo:
        stack = [todo.pop()]
        pixels = []
        while stack:
            x, y = stack.pop()
            pixels.append((x, y))
            for neighbour in ((x + i, y + j) for i in (-1, 0, 1) for j in (-1, 0, 1)):
                if neighbour in todo:
                    todo.remove(neighbour)
                    stack.append(neighbour)
        xs, ys = [x for x, _ in pixels], [y for _, y in pixels]
        box = (min(xs), min(ys), max(xs) + 1, max(ys) + 1)
        if len(pixels) >= MIN_PART and box[0] >= ignore_left:
            parts.append((pixels, box))
    return parts


def gap(a, b):
    """Squared distance between two bounding boxes."""
    dx = max(a[0] - b[2], b[0] - a[2], 0)
    dy = max(a[1] - b[3], b[1] - a[3], 0)
    return dx * dx + dy * dy


def extract_cells(sheet, layout):
    """Return rows of equally sized images, one per character, left to right.

    Each character is centred and stood on the same baseline, together with any
    small marks that are closest to it.
    """
    columns, rows = layout["grid"]
    parts = find_parts(sheet, layout.get("ignore_left", 0))
    bodies = [part for part in parts if len(part[0]) >= MIN_BODY]
    if len(bodies) != columns * rows:
        raise SliceError(
            f"expected {columns * rows} characters but found {len(bodies)}; "
            "check 'grid', 'ignore_left' and 'solid_alpha'"
        )

    groups = {body[1]: [body] for body in bodies}
    for part in parts:
        if len(part[0]) < MIN_BODY:
            nearest = min(groups, key=lambda box: gap(box, part[1]))
            groups[nearest].append(part)

    # Big enough for any character with its marks, centred on the body.
    half = max(
        max((box[0] + box[2]) // 2 - p[1][0], p[1][2] - (box[0] + box[2]) // 2)
        for box, group in groups.items()
        for p in group
    )
    above = max(box[3] - p[1][1] for box, group in groups.items() for p in group)
    size = (2 * half + 2, above + 2)

    source = sheet.load()

    def cell(box):
        image = Image.new("RGBA", size, (0, 0, 0, 0))
        target = image.load()
        centre, bottom = (box[0] + box[2]) // 2, box[3]
        for pixels, _ in groups[box]:
            for x, y in pixels:
                position = (x - centre + half + 1, y - bottom + above + 1)
                if 0 <= position[1] < size[1]:
                    target[position] = source[x, y]
        return image

    by_height = sorted(groups, key=lambda box: box[1] + box[3])
    return [
        [cell(box) for box in sorted(by_height[start : start + columns])]
        for start in range(0, len(by_height), columns)
    ]


def best_shift(reference, frame):
    """Return the dx that, added to the frame, best overlaps it with the reference.

    Both are full cells. Bottoms are lined up first, so only the sideways offset
    is searched. The unchanging body parts dominate the score, which keeps them
    still while a paw or tail moves.
    """
    drop = reference.getbbox()[3] - frame.getbbox()[3]
    size = (reference.width + 2 * MAX_SHIFT, reference.height * 2)
    top = reference.height // 2

    def placed(image, dx, dy):
        canvas = Image.new("RGBa", size, (0, 0, 0, 0))
        canvas.paste(image.convert("RGBa"), (MAX_SHIFT + dx, top + dy))
        return canvas

    base = placed(reference, 0, 0)

    def score(dx):
        difference = ImageChops.difference(base, placed(frame, dx, drop))
        return (sum(ImageStat.Stat(difference).sum), abs(dx))

    return min(range(-MAX_SHIFT, MAX_SHIFT + 1), key=score)


def foot_centre(image):
    """Horizontal centre of the lowest third of the visible pixels."""
    left, top, right, bottom = image.getbbox()
    band = image.crop((left, bottom - (bottom - top) // 3, right, bottom))
    band_left, _, band_right, _ = band.getbbox()
    return left + (band_left + band_right) // 2


def resize(cell, scale):
    """Scale a cell, keeping the edges hard."""
    size = (round(cell.width * scale), round(cell.height * scale))
    # Premultiplied, so clear pixels do not darken the edge.
    small = cell.convert("RGBa").resize(size, Image.LANCZOS).convert("RGBA")
    small.putalpha(small.getchannel("A").point(lambda value: 255 if value >= 128 else 0))
    return small


def held_frames(cells, hang):
    """Crop frames whose anchor is where the pet is held.

    It is measured from the top of the body, not of any marks above it, and the
    same distance down in every frame, so the head stays put under the cursor.
    """
    bodies = [max(find_parts(cell, 0), key=lambda part: len(part[0]))[1] for cell in cells]
    drop = round(hang * (bodies[-1][3] - bodies[-1][1]))
    frames = []
    for cell, (left, top, right, bottom) in zip(cells, bodies):
        third = (bottom - top) // 3
        band_left, _, band_right, _ = cell.crop((0, top + third, cell.width, bottom - third)).getbbox()
        box = cell.getbbox()
        anchor = ((band_left + band_right) // 2 - box[0], top + drop - box[1])
        frames.append((cell.crop(box), anchor))
    return frames


def slice_animation(grid, name, spec):
    """Return [(cropped image, anchor)] for one animation.

    The anchor is the point of the cropped frame that stays fixed on screen:
    bottom centre of the character, where its feet touch the ground, unless the
    animation has 'hang'.
    """
    try:
        cells = [grid[spec["row"]][column] for column in spec["columns"]]
    except IndexError:
        raise SliceError(f"animation '{name}' points outside the grid") from None
    if not cells:
        raise SliceError(f"animation '{name}' has no columns")
    # Evens out poses that the artist drew larger or smaller than the others.
    if spec.get("scale", 1) != 1:
        cells = [resize(cell, spec["scale"]) for cell in cells]
    if "hang" in spec:
        return held_frames(cells, spec["hang"])

    centre = foot_centre(cells[0])
    frames = []
    for index, cell in enumerate(cells):
        shift = best_shift(cells[0], cell) if index else 0
        left, top, right, bottom = cell.getbbox()
        anchor = (centre - shift - left, bottom - top)
        frames.append((cell.crop((left, top, right, bottom)), anchor))
    return frames


def check_layout(layout):
    animations = layout["animations"]
    if "idle" not in animations:
        raise SliceError("layout needs an 'idle' animation, the fallback for every state")
    if layout["facing"] not in ("left", "right"):
        raise SliceError("'facing' must be 'left' or 'right'")
    for state, names in layout["states"].items():
        for name in names:
            if name not in animations:
                raise SliceError(f"state '{state}' uses unknown animation '{name}'")
    for name, spec in animations.items():
        if spec.get("sheet") is not None and spec["sheet"] not in layout.get("sheets", {}):
            raise SliceError(f"animation '{name}' uses unknown sheet '{spec['sheet']}'")


def load_grid(path, settings):
    """Return the cells of one sheet, cleaned up as its settings ask."""
    sheet = Image.open(path).convert("RGBA")
    if "light_background" in settings:
        sheet = key_out_light(sheet, settings["light_background"])
    if sheet.getchannel("A").getextrema()[0] == 255:
        raise SliceError("the sheet has no transparency")
    if "solid_alpha" in settings:
        sheet = harden_edges(
            sheet,
            settings["solid_alpha"],
            settings.get("fringe_lighter_than", 256),
            # A dark character on a dark haze needs this raised, or the haze stays.
            settings.get("dark_min_alpha", DARK_MIN_ALPHA),
        )
    if "holes" in settings:
        sheet = clear_holes(sheet, settings["holes"])
    return extract_cells(sheet, settings)


def slice_sheet(sheet_path, layout_path):
    """Write frames/ and manifest.json next to the sheet. Return the manifest."""
    layout = json.loads(Path(layout_path).read_text(encoding="utf-8"))
    check_layout(layout)
    pack = Path(sheet_path).parent
    grids = {None: load_grid(sheet_path, layout)}
    for name, settings in layout.get("sheets", {}).items():
        grids[name] = load_grid(pack / settings["file"], settings)

    # Slice everything before touching the disk, so an error leaves the old output.
    sliced = {
        name: slice_animation(grids[spec.get("sheet")], name, spec)
        for name, spec in layout["animations"].items()
    }

    frames_dir = pack / "frames"
    frames_dir.mkdir(exist_ok=True)
    for old in frames_dir.glob("*.png"):
        old.unlink()

    written = {}  # pixels -> file name, so animations can share a frame
    animations = {}
    for name, frames in sliced.items():
        entries = []
        for index, (image, anchor) in enumerate(frames):
            key = (image.size, anchor, image.tobytes())
            if key not in written:
                written[key] = f"frames/{name}_{index}.png"
                image.save(pack / written[key], optimize=True)
            entries.append({"file": written[key], "anchor": list(anchor)})
        spec = layout["animations"][name]
        animations[name] = {"fps": spec["fps"], "loop": spec["loop"], "frames": entries}
        if "hang" in spec:
            animations[name]["hangs"] = True
        if "loop_from" in spec:
            animations[name]["loop_from"] = spec["loop_from"]

    manifest = {
        "version": 1,
        "name": layout["name"],
        "facing": layout["facing"],
        "states": layout["states"],
        "animations": animations,
    }
    (pack / "manifest.json").write_text(json.dumps(manifest, indent=2) + "\n", encoding="utf-8")
    return manifest


def write_previews(pack, manifest, preview_dir):
    """Write one GIF per animation, drawn the way the engine will place it."""
    preview_dir = Path(preview_dir)
    preview_dir.mkdir(parents=True, exist_ok=True)
    for name, animation in manifest["animations"].items():
        frames = [
            (Image.open(pack / f["file"]).convert("RGBA"), f["anchor"])
            for f in animation["frames"]
        ]
        left = max(anchor[0] for _, anchor in frames)
        right = max(image.width - anchor[0] for image, anchor in frames)
        above = max(anchor[1] for _, anchor in frames)
        size = (left + right + 8, above + 8)

        pictures = []
        for image, (x, y) in frames:
            canvas = Image.new("RGBA", size, (64, 72, 88, 255))
            canvas.alpha_composite(image, (4 + left - x, 4 + above - y))
            pictures.append(canvas.convert("RGB"))
        pictures[0].save(
            preview_dir / f"{name}.gif",
            save_all=True,
            append_images=pictures[1:],
            duration=round(1000 / animation["fps"]),
            loop=0,
        )


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("sheet", type=Path)
    parser.add_argument("--layout", type=Path, required=True)
    parser.add_argument("--preview", type=Path, help="folder for preview GIFs")
    args = parser.parse_args()

    try:
        manifest = slice_sheet(args.sheet, args.layout)
    except (SliceError, KeyError, OSError, json.JSONDecodeError) as error:
        sys.exit(f"error: {type(error).__name__}: {error}")

    if args.preview:
        write_previews(args.sheet.parent, manifest, args.preview)
    for name, animation in manifest["animations"].items():
        print(f"{name}: {len(animation['frames'])} frames at {animation['fps']} fps")


if __name__ == "__main__":
    main()
