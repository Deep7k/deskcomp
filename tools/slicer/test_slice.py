import json
import tempfile
import unittest
from pathlib import Path

from PIL import Image, ImageDraw

from slice import SliceError, slice_sheet

CELL = 100


def make_pack(folder, shapes, **animation):
    """One row of cells; shapes[i] is a list of rectangles drawn in cell i."""
    sheet = Image.new("RGBA", (CELL * len(shapes), CELL), (0, 0, 0, 0))
    draw = ImageDraw.Draw(sheet)
    for column, rectangles in enumerate(shapes):
        for x0, y0, x1, y1 in rectangles:
            draw.rectangle((column * CELL + x0, y0, column * CELL + x1 - 1, y1 - 1), "orange")
    sheet.save(folder / "sheet.png")

    layout = {
        "name": "test",
        "facing": "left",
        "cell_size": [CELL, CELL],
        "states": {"idle": ["idle"]},
        "animations": {
            "idle": {"row": 0, "columns": list(range(len(shapes))), "fps": 8, "loop": True, **animation}
        },
    }
    (folder / "layout.json").write_text(json.dumps(layout), encoding="utf-8")
    return folder / "sheet.png", folder / "layout.json"


class SliceTests(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.folder = Path(temp.name)

    def frames(self, shapes, **animation):
        manifest = slice_sheet(*make_pack(self.folder, shapes, **animation))
        return manifest["animations"]["idle"]["frames"]

    def size(self, frame):
        with Image.open(self.folder / frame["file"]) as image:
            return image.size

    def test_crops_to_the_bounding_box_and_anchors_at_the_feet(self):
        frame, = self.frames([[(20, 30, 60, 90)]])
        self.assertEqual(self.size(frame), (40, 60))
        self.assertEqual(frame["anchor"], [20, 60])

    def test_anchor_follows_a_body_that_drifts_in_its_cell(self):
        first, second = self.frames([[(20, 30, 60, 90)], [(27, 26, 67, 86)]])
        self.assertEqual(first["anchor"], second["anchor"])

    def test_an_outstretched_limb_does_not_move_the_body(self):
        body = (20, 30, 60, 90)
        first, second = self.frames([[body], [body, (60, 40, 90, 46)]])
        self.assertEqual(first["anchor"], second["anchor"])

    def test_identical_frames_share_a_file(self):
        first, second = self.frames([[(20, 30, 60, 90)], [(20, 30, 60, 90)]])
        self.assertEqual(first["file"], second["file"])

    def test_largest_part_only_drops_detached_marks(self):
        shapes = [[(20, 40, 60, 90), (70, 10, 76, 16)]]
        frame, = self.frames(shapes, largest_part_only=True)
        self.assertEqual(self.size(frame), (40, 50))

    def test_floating_marks_rise_without_moving_the_body(self):
        body = (20, 40, 60, 90)
        mark = (50, 20, 56, 26)
        first, second = self.frames(
            [[body], [body, mark]],
            largest_part_only=True,
            float_marks={"from_column": 1, "offsets": {"1": [0, -8]}},
        )
        self.assertEqual(self.size(first), (40, 50))
        self.assertEqual(self.size(second), (40, 78))
        self.assertEqual(first["anchor"], [20, 50])
        self.assertEqual(second["anchor"], [20, 78])

    def test_empty_cell_is_an_error_and_keeps_old_output(self):
        self.frames([[(20, 30, 60, 90)]])
        with self.assertRaises(SliceError):
            self.frames([[]])
        self.assertTrue((self.folder / "frames" / "idle_0.png").exists())


if __name__ == "__main__":
    unittest.main()
