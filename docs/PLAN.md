# DeskComp plan

DeskComp is a Windows desktop companion. The first character is a cat, and more characters can be added as sprite packs.

This plan is based on `resources/idea.md` (not versioned). Where the two differ, this plan wins.

**The first requirement is efficiency:** idle CPU near zero and memory in the single-digit MB range.

## Decisions

| Topic | Decision |
|---|---|
| Name | DeskComp. "Pet" or "character" in code and config, never "cat", except in the cat pack itself. |
| Components | `engine/` (Rust, `deskcomp-engine`), `manager/` (C# WinForms, `DeskComp.Manager`), `tools/slicer/` (Python + Pillow) |
| Config | `%APPDATA%\DeskComp\config.json`, with a `pets` array |
| Reload message | `RegisterWindowMessage("DeskComp.Reload")` |
| Mirroring | Keep one direction in memory. Mirror into a reused buffer when drawing the other direction. |
| Art | The original generated sheet, `assets/packs/orange-cream-cat/sheet.png`. The earlier atlas is not used: its paws were cut off. |

## Extensibility rules

A new character is a new folder in `assets/packs/`, with no engine code changes.

- The manifest names the animations, their fps, loop flag, anchor and the direction the art faces.
- The manifest maps engine states to animations. A pack with no animation for a state falls back to another one, ending at `idle`.
- Character-specific behaviour, such as which reactions a click can trigger, is pack data.
- Pets using the same pack at the same scale share decoded frames.

## Cat sheet notes

- 8 rows of 8 cats with row labels on the left, not on an exact grid.
- The background is faint and soft-edged. The slicer cuts on alpha, keeps dark outlines and trims the light rim.
- Walking and running face left.
- `sitting` is a sit-down transition and `stretching` is a one-off, so neither should loop.
- The sitting poses (idle, sit, play) are drawn larger than the rest, so the layout scales them down.
- The last sleep frame (eyes open) is left out.
- Grabbed uses `hang.png`, a second sheet: the pet rises once, then hangs from the cursor. There is no art for Falling, Reacting or Chase; these reuse other animations.

## Phases

After each phase from 2 on, check idle CPU (0.0%) and that the working set stays flat.

| # | Phase | Delivers | Done when |
|---|---|---|---|
| 0 | Setup | Rust toolchain, repo layout, `.gitignore`, first commit | An empty engine builds with the release profile |
| 1 | Slicer | Cropped frames, foot anchors, `manifest.json` | A preview GIF of each animation shows no jitter |
| 2 | Engine skeleton | One layered window playing idle, waitable-timer loop, per-monitor DPI awareness, tray icon with Quit | No focus stealing; idle CPU reads 0.0% |
| 3 | Walking | Taskbar ground, edge turns, mirroring, ~30 Hz movement | Walks end to end with any taskbar position |
| 4 | Behaviour | State machine, gravity, jumps, multi-monitor, display changes | Transition tests pass; unplugging a monitor strands no pet |
| 5 | Interaction | Click reactions, drag and drop, cursor chase | Dragging works and typing is never interrupted |
| 6 | Suppression | Fullscreen, lock and display-off handling | Ticking stops fully; memory stays flat over several hours |
| 7 | Config | `config.json`, reload message, several pets, full tray menu, single instance | Editing the file and reloading updates pets live |
| 8 | Manager | Pet list, behaviour settings, size setting, performance settings, pack picker, start with Windows | Changes apply live and the process exits on close |
| 9 | Reminders | Water, eye rest and walking reminders, delivered by a pet with a speech bubble | Only time at the PC counts; typing is never interrupted |
| Later | Extras | Slicer in the manager, walking on window tops, more characters | |
