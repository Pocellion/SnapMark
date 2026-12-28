# Changelog

The version number comes from the `version` field in `Cargo.toml`. It is shown on the first line of
the tray menu, in the tray tooltip and in the Shortcuts window. Each version is published on GitHub
under a `vX.Y.Z` tag.

## Unreleased

- Releases are built by GitHub Actions and carry a build attestation, so anyone can check that the exe
  comes from this source. See "Security and verification" in the README.
- The exe has version information (file properties, Task Manager).
- Development command `--demo`, which renders the README screenshots over a sample background.

## 0.3.0

- Interface language: English and Turkish. The app follows the Windows display language by default;
  switch it from the tray menu under "Language / Dil".
- Command-line output (`--capture`, `--monitors`) is now always English.
- Source comments, log messages, README and this changelog are in English.
- Release builds no longer embed the build machine's source paths. The published exes of 0.1.0,
  0.2.0 and 0.3.0 were rebuilt from their tags with this change.

## 0.2.0

- Shortcuts window (tray menu → "Shortcuts..."): the global shortcuts and every shortcut on the
  capture screen can be changed by clicking a box and pressing a key; PrtSc can be assigned too.
- Copy to clipboard now defaults to `C` (`Enter` always works). Rectangle moved to `B`.
- Number stamp tool (`N`): each click places 1, 2, 3...; undo gives the number back.
- Thickness preview: a circle at the cursor while a drawing tool is active, and a px label when the
  thickness changes.
- Toolbar: when it does not fit outside the selection (full screen) it sits at the top centre of the
  monitor; a shadow and border separate it from the background; drag it by the grip on its left end.
- Command-line capture: `--capture` and `--monitors`.
- `ss` skill for Claude Code (`integrations\claude-code`).
- Exe and tray icon.
- Version number in the tray menu and tooltip.

## 0.1.0

- First version: region selection with PrtSc, multi-monitor and DPI support, pen / line / arrow /
  rectangle / highlighter / text, copy to clipboard, save as PNG, copy file path.
