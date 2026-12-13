# <img src="assets/icon/deskcomp.png" width="32" alt=""> DeskComp

A pet that lives on your Windows desktop. It walks along the taskbar, runs, jumps, plays, sleeps, chases the mouse pointer and reacts when you click it, without ever taking focus from what you are doing.

![The two characters](docs/images/pets.png)

## Install

You need Windows 10 or 11 (64-bit). The settings window also needs the [.NET 10 Desktop Runtime](https://dotnet.microsoft.com/download/dotnet/10.0); Windows offers to download it if it is missing.

1. Unzip `DeskComp-<version>-win-x64.zip` anywhere you like.
2. Run `deskcomp-engine.exe`.

The programs are not code-signed, so Windows SmartScreen may warn you the first time. Choose **More info**, then **Run anyway**, if you trust where you got the zip.

## Use

| Do this | The pet |
|---|---|
| Click it | hops or reacts |
| Drag it | hangs from the pointer |
| Drop it from high up | complains after landing |
| Leave the pointer nearby | comes after it |

Right-click the cat-face icon in the notification area to pause, send every pet to sleep, open the settings or quit.

Pets hide, and stop using the processor, while the screen is locked or off, or an app is full screen.

## Reminders

A pet can remind you to **drink water**, **rest your eyes** and **get up and walk**. All three are off until you turn them on under **Reminders** in the settings, where you also set how often, the message, working hours and which pet delivers them.

- Only time you are at the PC counts. Stepping away counts as your break.
- The pet comes over with a speech bubble. Choose **Done** (or click the pet) or **Snooze 10 min**. Ignore it, and it asks once more.
- Nothing appears over a full-screen app. Pause reminders for an hour or until tomorrow from the icon's menu.

![The reminder settings](docs/images/reminders.png)

## Settings

Choose **Manage pets...** from the icon's menu. Changes apply as you make them.

![The settings window](docs/images/manager.png)

- **Pets:** add or remove them, and set each one's name, character, size (50 to 150%), monitor, speed and personality.
- **Personality:** Balanced, Playful, Energetic, Lazy, Curious, Calm or Grumpy. Lazy and Grumpy pets never chase the pointer.
- **Start with Windows:** tick it again if you move the folder.
- **Movement:** smoother movement uses more processor time.

Settings are stored in `%APPDATA%\DeskComp\config.json`.

To remove DeskComp, untick **Start with Windows**, quit from the icon's menu, then delete the folder and `%APPDATA%\DeskComp`.

## Build from source

You need Rust (MSVC toolchain), the Visual Studio C++ build tools, the .NET 10 SDK and, for the sprite tools, Python with Pillow.

```powershell
./build.ps1        # into dist\
./build.ps1 -Zip   # a zip in release\
```

| Folder | What it holds |
|---|---|
| `engine/` | The pet itself, in Rust with plain Win32 |
| `manager/` | The settings window, in C# WinForms |
| `assets/packs/` | One folder per character |
| `tools/` | The sprite slicer and the icon generator |

Tests: `cargo test` in `engine/`, `dotnet test manager/DeskComp.Manager.Tests`, and `python -m unittest discover -s tools/slicer`.

## Add a character

Make a folder in `assets/packs/` with a sprite sheet (`sheet.png`) and a `layout.json` that says which row holds which animation; copy one from an existing pack. Then slice it:

```powershell
python tools/slicer/slice.py assets/packs/<name>/sheet.png --layout assets/packs/<name>/layout.json --preview tools/slicer/preview
```

The new character appears under **Character** the next time the settings window opens. No code changes are needed.

## License

[MIT](LICENSE)
