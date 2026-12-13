"""Turn a sprite sheet into cropped, anchored frames and a manifest.json.

    python tools/slicer/slice.py assets/packs/<pack>/sheet.png \
        --layout assets/packs/<pack>/layout.json [--preview <dir>]

The sheet must already have a transparent background and a regular grid.
"""

import argparse
import json
import sys
from pathlib import Path

from PIL import Image, ImageChops, ImageStat

# How far a frame may be shifted sideways to line it up with the first one.
MAX_SHIFT = 30


class SliceError(Exception):
    pass


def keep_largest_part(image):
    """Erase everything except the largest connected group of visible pixels."""
    alpha = image.getchannel("A").load()
    width, height = image.size
    todo = {(x, y) for y in range(height) for x in range(width) if alpha[x, y]}
    largest = []
    while todo:
        stack = [todo.pop()]
        part = []
        while stack:
            x, y = stack.pop()
            part.append((x, y))
            for neighbour in ((x + i, y + j) for i in (-1, 0, 1) for j in (-1, 0, 1)):
                if neighbour in todo:
                    todo.remove(neighbour)
                    stack.append(neighbour)
        if len(part) > len(largest):
            largest = part

    mask = Image.new("L", image.size, 0)
    pixels = mask.load()
    for point in largest:
        pixels[point] = 255
    result = Image.new("RGBA", image.size, (0, 0, 0, 0))
    result.paste(image, mask=mask)
    return result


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


def detached_marks(cell):
    """Everything outside the largest part, such as a "z" above a sleeping head."""
    body = keep_largest_part(cell)
    marks = cell.copy()
    marks.paste((0, 0, 0, 0), mask=body.getchannel("A"))
    if marks.getbbox() is None:
        raise SliceError("'float_marks' source cell has no detached marks")
    return body, marks


def add_floating_marks(sheet, layout, spec, cells):
    """Copy the marks of one source cell into some frames, moved by an offset.

    Offsets are relative to where the marks sit above their own body, so [0, -8]
    means 8 pixels higher than drawn, whatever height that frame's body is at.
    """
    floating = spec["float_marks"]
    source = cut_cell(sheet, layout, spec["row"], floating["from_column"])
    body, marks = detached_marks(source)
    result = list(cells)
    for index, (dx, dy) in floating["offsets"].items():
        index = int(index)
        if not 0 <= index < len(cells):
            raise SliceError(f"'float_marks' frame {index} does not exist")
        cell = cells[index]
        x = dx - best_shift(body, cell)
        y = dy + cell.getbbox()[3] - body.getbbox()[3]
        left, top, right, bottom = marks.getbbox()
        if left + x < 0 or top + y < 0 or right + x > cell.width or bottom + y > cell.height:
            raise SliceError(f"'float_marks' offset for frame {index} leaves the cell")
        layer = Image.new("RGBA", cell.size, (0, 0, 0, 0))
        layer.paste(marks, (x, y))
        result[index] = Image.alpha_composite(cell, layer)
    return result


def cut_cell(sheet, layout, row, column):
    width, height = layout["cell_size"]
    if (column + 1) * width > sheet.width or (row + 1) * height > sheet.height:
        raise SliceError(f"row {row}, column {column} is outside the sheet")
    cell = sheet.crop((column * width, row * height, (column + 1) * width, (row + 1) * height))
    if cell.getbbox() is None:
        raise SliceError(f"row {row}, column {column} is empty")
    return cell


def slice_animation(sheet, layout, name, spec):
    """Return [(cropped image, anchor)] for one animation.

    The anchor is the point of the cropped frame that stays fixed on screen:
    bottom centre of the character, where its feet touch the ground.
    """
    cells = []
    for column in spec["columns"]:
        cell = cut_cell(sheet, layout, spec["row"], column)
        if spec.get("largest_part_only"):
            cell = keep_largest_part(cell)
        cells.append(cell)
    if not cells:
        raise SliceError(f"animation '{name}' has no columns")

    # Alignment looks only at the bodies; floating marks are added afterwards.
    centre = foot_centre(cells[0])
    shifts = [0] + [best_shift(cells[0], cell) for cell in cells[1:]]
    if "float_marks" in spec:
        cells = add_floating_marks(sheet, layout, spec, cells)

    frames = []
    for cell, shift in zip(cells, shifts):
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


def slice_sheet(sheet_path, layout_path):
    """Write frames/ and manifest.json next to the sheet. Return the manifest."""
    layout = json.loads(Path(layout_path).read_text(encoding="utf-8"))
    check_layout(layout)
    sheet = Image.open(sheet_path).convert("RGBA")
    if sheet.getchannel("A").getextrema()[0] == 255:
        raise SliceError("the sheet has no transparency; background removal is not supported yet")

    # Slice everything before touching the disk, so an error leaves the old output.
    sliced = {
        name: slice_animation(sheet, layout, name, spec)
        for name, spec in layout["animations"].items()
    }

    pack = Path(sheet_path).parent
    frames_dir = pack / "frames"
    frames_dir.mkdir(exist_ok=True)
    for old in frames_dir.glob("*.png"):
        old.unlink()

    written = {}  # pixels -> file name, so animations can share a frame
    animations = {}
    for name, frames in sliced.items():
        entries = []
        for index, (image, anchor) in enumerate(frames):
            key = (image.size, image.tobytes())
            if key not in written:
                written[key] = f"frames/{name}_{index}.png"
                image.save(pack / written[key], optimize=True)
            entries.append({"file": written[key], "anchor": list(anchor)})
        spec = layout["animations"][name]
        animations[name] = {"fps": spec["fps"], "loop": spec["loop"], "frames": entries}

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
