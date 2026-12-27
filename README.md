# SnapMark

A small screenshot and annotation tool for Windows that runs entirely on your machine. One exe, no
installer, no network access.

![The SnapMark capture screen: a selected region with a rectangle, numbered stamps, an arrow, text and a highlight, and the toolbar below it](docs/overlay.png)

Press `PrtSc`, drag a region, mark it up, press `C`. The result is on your clipboard:

![The annotated region as it is copied to the clipboard](docs/result.png)

The interface is available in English and Turkish. It follows the Windows display language, and you
can switch it from the tray menu under **Language / Dil**.

## Download

Get `SnapMark.exe` from the [Releases](../../releases/latest) page. There is nothing to install:
put the file in any folder and run it.

## Usage

Run `SnapMark.exe` and it sits in the system tray.

| Shortcut | Action |
|---|---|
| `PrtSc` | Freeze the screen and select a region |
| `Ctrl+PrtSc` | Open with the whole capture area selected |
| `C` / `Enter` | Copy to the clipboard (also saves to the folder if that option is on) |
| `Ctrl+S` | Save as PNG |
| `Ctrl+Shift+C` | Save and copy the file path to the clipboard |
| `Ctrl+Z` / `Ctrl+Y` | Undo / redo |
| `P` `L` `A` `B` `M` `T` | Pen, line, arrow, rectangle (box), highlighter, text |
| `N` | Number stamp: each click places the next number (1, 2, 3...) |
| Mouse wheel | Thickness / text size; the cursor shows a circle and the px value |
| Arrow keys | Nudge the selection by 1 pixel (10 with `Shift`) |
| `Ctrl+A` | Select the whole area |
| `Esc` | Cancel |

In the text tool, `Enter` finishes the text and `Shift+Enter` starts a new line.

These are the defaults. Every shortcut except `Esc`, `Enter`, the arrow keys and the mouse wheel can
be changed in the **Shortcuts...** window from the tray menu: click a box and press the new key.

<img src="docs/shortcuts.png" alt="The Shortcuts window, listing every shortcut with a box to change it" width="380">

The toolbar sits below or above the selection. When it fits in neither place (full screen), it moves
to the top centre of the monitor. Drag it by the grip on its left end to put it anywhere.

Right-click the tray icon for the other options:

| Menu item | Meaning |
|---|---|
| Capture area | All monitors, the monitor under the cursor, or a specific monitor |
| PrtSc captures the full screen directly | Makes `PrtSc` open with the full area selected |
| Also save to folder when copying | Writes a PNG to the save folder on every copy |
| Start with Windows | Runs SnapMark when you sign in |
| Open save folder | Opens the folder the images are written to |
| Language / Dil | Automatic, English or Türkçe |

## Command line

Capture without opening a window, for scripts and tools such as Claude Code:

```powershell
SnapMark.exe --monitors
SnapMark.exe --capture --monitor 2
SnapMark.exe --capture C:\temp\screen.png --cursor
```

`--monitor N` captures one monitor (1 is the leftmost), `--cursor` captures the monitor under the
cursor, and with neither it captures all monitors. Without a file name the image goes to the save
folder under a timestamped name. The first line of output is the file path and the second is the
size; the exit code is non-zero on failure.

## Claude Code integration

The `ss` skill under `integrations\claude-code` lets Claude Code read SnapMark screenshots without
pasting them, and capture the screen itself when asked. To install it:

```powershell
.\integrations\claude-code\install.ps1 -Exe "C:\path\to\SnapMark.exe"
```

Then, in Claude Code, say "look at my latest screenshot", "the last 3 screenshots" or "look at my
screen". It works well with number stamps: put 1, 2, 3 on the image and say "make the button at 1
bigger". If you changed the `save_dir` setting, pass the same folder with `-SaveDir` when installing.

The skill also triggers on the Turkish equivalents of these phrases.

## Settings

Settings live in `%APPDATA%\SnapMark\settings.json`. Shortcuts are changed in the Shortcuts window
and the other options in the tray menu. If you edit the file by hand, choose "Reload settings" from
the tray menu. When `save_dir` is empty, images go to
`Pictures\SnapMark`.

Version history: [CHANGELOG.md](CHANGELOG.md). How the code is organised and why:
[docs/architecture.md](docs/architecture.md).

## Building

The Rust GNU toolchain is enough; Visual Studio is not needed:

```powershell
rustup default stable-x86_64-pc-windows-gnu
.\build.ps1
```

`build.ps1` builds the release profile, embeds `assets\icon.ico` into the exe and produces
`dist\SnapMark.exe`. To change the icon, replace `assets\icon.ico` and run the script again. An exe
built with plain `cargo build --release` has no icon and draws a fallback icon in the tray.

`windows-sys` is pinned to 0.59 on purpose: later versions need `dlltool` and `as` on the GNU target,
and the tools that ship with rustup do not include `as`.

Development tests, which draw to a PNG without opening a window:

```powershell
snapmark.exe --render-test frame.png out.png
snapmark.exe --settings-test settings.png
```

The screenshots in this README are generated the same way, over a sample background instead of the
real screen:

```powershell
$env:SNAPMARK_LANG = "en"
snapmark.exe --demo docs\demo-base.png docs
snapmark.exe --settings-test docs\shortcuts.png
```

## Notes

- Shortcuts that include PrtSc are caught with a low-level keyboard hook, so the Windows 11 Snipping
  Tool does not open as well.
- The app is per-monitor DPI aware; captures are 1:1 pixels on monitors with different scaling.
- The exe is unsigned, so SmartScreen warns the first time it runs on another computer
  ("More info" → "Run anyway").

## License

[MIT](LICENSE)
