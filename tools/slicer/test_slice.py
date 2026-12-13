import json
import tempfile
import unittest
from pathlib import Path

from PIL import Image, ImageDraw

from slice import SliceError, slice_sheet

CELL = 100
BODY = (20, 30, 60, 90)  # 40 x 60


class SliceTests(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.folder = Path(temp.name)

    def slice(self, shapes, background=(0, 0, 0, 0), draw_extra=None, **layout):
        """One row of characters; shapes[i] lists the rectangles of number i."""
        sheet = Image.new("RGBA", (CELL * len(shapes), CELL), background)
        draw = ImageDraw.Draw(sheet)
        for column, rectangles in enumerate(shapes):
            for x0, y0, x1, y1 in rectangles:
                box = (column * CELL + x0, y0, column * CELL + x1 - 1, y1 - 1)
                draw.rectangle(box, "orange")
        if draw_extra:
            draw_extra(draw)
        sheet.save(self.folder / "sheet.png")

        columns = list(range(len(shapes)))
        layout = {
            "name": "test",
            "facing": "left",
            "grid": [len(shapes), 1],
            "states": {"idle": ["idle"]},
            "animations": {"idle": {"row": 0, "columns": columns, "fps": 8, "loop": True}},
            **layout,
        }
        (self.folder / "layout.json").write_text(json.dumps(layout), encoding="utf-8")
        manifest = slice_sheet(self.folder / "sheet.png", self.folder / "layout.json")
        return manifest["animations"]["idle"]["frames"]

    def open(self, frame):
        with Image.open(self.folder / frame["file"]) as image:
            return image.convert("RGBA")

    def test_crops_to_the_bounding_box_and_anchors_at_the_feet(self):
        frame, = self.slice([[BODY]])
        self.assertEqual(self.open(frame).size, (40, 60))
        self.assertEqual(frame["anchor"], [20, 60])

    def test_anchor_is_the_same_wherever_the_character_was_drawn(self):
        first, second = self.slice([[BODY], [(27, 26, 67, 86)]])
        self.assertEqual(first["anchor"], second["anchor"])

    def test_an_outstretched_limb_does_not_move_the_body(self):
        first, second = self.slice([[BODY], [BODY, (60, 40, 90, 46)]])
        self.assertEqual(first["anchor"], second["anchor"])

    def test_identical_frames_share_a_file(self):
        first, second = self.slice([[BODY], [BODY]])
        self.assertEqual(first["file"], second["file"])

    def test_a_mark_stays_with_the_character_next_to_it(self):
        first, second = self.slice([[BODY], [BODY, (50, 10, 56, 16)]])
        self.assertEqual(self.open(first).size, (40, 60))
        self.assertEqual(self.open(second).size, (40, 80))
        self.assertEqual(second["anchor"], [20, 80])

    def test_labels_left_of_the_art_are_ignored(self):
        frame, = self.slice([[(2, 40, 12, 90), BODY]], ignore_left=15)
        self.assertEqual(self.open(frame).size, (40, 60))

    def test_a_soft_background_and_light_rim_are_removed(self):
        def soft(draw):
            draw.rectangle((10, 10, 89, 99), fill=(230, 220, 210, 180))  # glow
            draw.rectangle((19, 19, 80, 90), fill=(230, 220, 210, 240))  # light rim
            draw.rectangle((20, 20, 79, 89), fill=(250, 245, 240), outline=(60, 40, 30, 200))

        frame, = self.slice(
            [[]], (230, 220, 210, 40), soft, solid_alpha=220, fringe_lighter_than=170
        )
        image = self.open(frame)
        self.assertEqual(image.size, (60, 70))  # the faint dark outline is kept
        self.assertEqual(image.getpixel((30, 35)), (250, 245, 240, 255))

    def test_a_named_hole_is_cleared(self):
        def ring(draw):
            draw.rectangle((20, 30, 59, 89), fill="black")
            draw.rectangle((35, 50, 44, 59), fill="white")  # trapped background

        frame, = self.slice([[]], draw_extra=ring, holes=[[40, 55]])
        image = self.open(frame)
        self.assertEqual(image.getpixel((20, 25))[3], 0)
        self.assertEqual(image.getpixel((2, 2))[3], 255)

    def test_scale_shrinks_an_oversized_pose(self):
        sheet_frames = self.slice([[BODY]])
        self.assertEqual(self.open(sheet_frames[0]).size, (40, 60))
        layout = json.loads((self.folder / "layout.json").read_text(encoding="utf-8"))
        layout["animations"]["idle"]["scale"] = 0.5
        (self.folder / "layout.json").write_text(json.dumps(layout), encoding="utf-8")
        manifest = slice_sheet(self.folder / "sheet.png", self.folder / "layout.json")
        frame, = manifest["animations"]["idle"]["frames"]
        width, height = self.open(frame).size
        # A pixel either way: an edge halfway across a pixel is kept.
        self.assertAlmostEqual(width, 20, delta=1)
        self.assertAlmostEqual(height, 30, delta=1)
        self.assertEqual(frame["anchor"][1], height)  # still standing on its feet

    def test_a_missing_character_is_an_error_and_keeps_old_output(self):
        self.slice([[BODY]])
        with self.assertRaises(SliceError):
            self.slice([[]])
        self.assertTrue((self.folder / "frames" / "idle_0.png").exists())


if __name__ == "__main__":
    unittest.main()
