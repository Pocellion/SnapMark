# SnapMark

Windows screenshot and annotation tool in Rust. Design and the reasons behind it:
[docs/architecture.md](docs/architecture.md). Usage: [README.md](README.md).

## Rules

- **Repository text is English**: commit messages, code comments, README, changelog, release notes.
  The app interface is localised; write every user-facing string as `tx("English", "Türkçe")`.
- **Build releases with `.\build.ps1`**, never plain `cargo build`. Only the script embeds the icon
  and removes this machine's paths from the exe.
- **Before publishing an exe, scan it** for `Users\`, the user's name and e-mail. Scan commit
  messages and every line of the git history the same way before making anything public; do not
  filter comment lines out of that search.
- **Do not stop a SnapMark instance the user started.** It locks `dist\SnapMark.exe`: rename the
  running file to `SnapMark.old.exe` and build next to it, then tell the user to restart.
- **Test with a second instance** (`--dev`) and drive it with `WM_COMMAND`; see the Testing section
  of the architecture doc. Tests take over the mouse and overwrite the clipboard, so say so first.
- **The save folder (`Pictures\SnapMark`) holds the user's own screenshots.** Delete only files a
  test created, by exact name; never by wildcard.
- Keep `windows-sys` at 0.59 and add only pure-Rust dependencies (reasons in the architecture doc).
