# Architecture and decisions

How SnapMark works and why it is built this way. The README covers usage; this file is for whoever
changes the code.

## Shape of the program

One Win32 process with no GUI framework. `main.rs` owns a hidden window, the tray icon, the global
shortcuts and the command-line modes. Pressing a shortcut calls `overlay::open`, which captures the
screen once and shows a topmost borderless window with that frozen image; everything the user sees
after that (dimming, selection, annotations, toolbar) is drawn by the app into a pixel buffer and
blitted to the window.

| File | Responsibility |
|---|---|
| `main.rs` | Entry point, tray menu, global shortcuts, keyboard hook, command-line modes |
| `capture.rs` | Monitor list and screen capture |
| `overlay.rs` | Capture screen: selection, tools, toolbar, output |
| `settings_ui.rs` | Shortcuts window |
| `settings.rs` | Settings file, shortcut parsing and formatting |
| `output.rs` | PNG encoding, clipboard, file names |
| `lang.rs` | Interface language |

## Decisions

**Rust with the GNU toolchain, raw Win32 through `windows-sys`.**
Why: the exe has to be handed to other people as a single small file with nothing to install. A
self-contained .NET build is 60-70 MB; this is about 1 MB. The GNU toolchain was chosen over MSVC
because it needs no Visual Studio components. A GUI framework (winit, egui, iced) was ruled out for
size.

**`windows-sys` is pinned to 0.59.**
Why: later versions generate import libraries at build time on the GNU target, which needs `dlltool`
and `as`. The tools rustup ships include `dlltool` but not `as`, so the build fails. 0.59 links
against prebuilt import libraries.

**Only pure-Rust dependencies.**
Why: there is no C compiler on the build machine, so any crate with a `cc` build step fails. Drawing
uses `tiny-skia`, text uses `fontdue` with fonts read from `C:\Windows\Fonts` at run time.

**Shortcuts that include PrtSc go through a low-level keyboard hook; other keys use `RegisterHotKey`.**
Why: on Windows 11, pressing PrtSc also opens the system Snipping Tool. The hook swallows the key so
only SnapMark reacts.

**The hook runs on its own thread with its own message loop.**
Why: every keystroke system-wide waits for the hook callback. On the UI thread it would wait behind
capture, drawing and PNG encoding, and Windows silently removes a hook whose callback is too slow.
The callback only matches the key and posts a message.

**The overlay takes focus in three steps: `SetForegroundWindow`, then attaching to the foreground
window's input queue, then sending an unassigned key (0xFF) and retrying.**
Why: when a shortcut with a modifier (Ctrl+PrtSc) comes through the hook, the modifier went to the
foreground app, and Windows refuses a plain `SetForegroundWindow`. The overlay then shows but Esc,
Enter and tool keys never reach it.

**Per-monitor DPI awareness (v2); the capture is drawn 1:1 in physical pixels and only the toolbar,
labels and text scale with the monitor.**
Why: mixed scaling (for example 100% and 125%) otherwise gives offset selections or blurry output.

**Everything in `overlay.rs` uses window coordinates.**
The captured area's top-left corner is (0,0). Virtual-desktop coordinates, which are negative for a
monitor left of the primary one, are converted in one place (`build`).

**`compose` produces both the live preview and the output.**
It crops the base image to the selection and draws the shapes shifted by the selection origin, so
shapes are clipped to the selection for free and the copied image is exactly what was on screen.

**On copy or save the window is hidden first, the PNG is encoded once with fast compression, and the
same bytes go to the clipboard and the file.**
Why: encoding a full-screen image twice at default compression took over a second with the screen
frozen. It now takes about 50 ms.

**Release profile is `opt-level = 3`, not `"z"`.**
Why: size optimisation made dragging and PNG encoding slow. LTO, `strip` and `panic = "abort"` keep
the exe small anyway.

**The icon and version information are embedded after the build with the Windows `UpdateResource` API (`build.ps1`).**
Why: the rustup GNU toolchain has no resource compiler (`windres`), so the usual build-script crates
cannot be used. A plain `cargo build` therefore produces an exe without an icon; the app then draws
a fallback tray icon. The version resource is assembled by hand in the script from the `Cargo.toml`
version.

**Release builds remap source paths (`build.ps1` sets `--remap-path-prefix`).**
Why: Rust embeds absolute source paths in the exe for panic messages, which exposed the build
machine's user folder in published files. Always build releases with `build.ps1`.

**Published exes are built by GitHub Actions (`.github/workflows/release.yml`) and attested.**
Why: people asked how they can trust the download. The attestation ties the exe to a commit of this
repository, which a build from a private machine cannot do. The build job has read-only permissions;
only the separate release job, which runs no project code, can write. Actions are pinned by commit and
the Rust version is pinned in the workflow.

**Every user-facing string is written at its call site as `tx("English", "Türkçe")`.**
The language follows the Windows display language unless the `language` setting says otherwise.
Command-line output and log messages are English only, so scripts can parse them.

**Repository text is English: commits, comments, README, changelog, release notes.**
The app interface stays localised.

**Global shortcuts must include Ctrl, Alt or Win unless the key is non-typing (PrtSc, F-keys).**
Why: a global shortcut swallows the key in every app; a bare letter would break typing.

**The toolbar sits below the selection, else above it, else at the top centre of the monitor under
the cursor; the user can drag it.**
Why: in full screen there is no room outside the selection, and the bottom-right corner put it on
top of the taskbar where it was hard to tell apart from the screenshot.

## Releasing

1. Set `version` in `Cargo.toml` and add a section to `CHANGELOG.md`.
2. Run `cargo update --workspace` to put the new version in `Cargo.lock` (the build uses `--locked`),
   then `.\build.ps1`, which writes `dist\SnapMark.exe`, and test the exe.
3. Commit and push. Optionally run the Release workflow by hand first: it builds without publishing.
4. Push the tag `vX.Y.Z`. The workflow checks it against the `Cargo.toml` version, builds, attests and
   creates a draft release.
5. Download the exe from the draft, scan it, run `gh attestation verify` on it, then publish the draft.
   Do not replace the attached exe with a local build; it would fail verification.

A running SnapMark locks `dist\SnapMark.exe`; rename the running file first (Windows allows renaming
a running exe), exit it from the tray, or build elsewhere with `.\build.ps1 -OutDir <folder>`.

## Testing

Commands that draw to a PNG without opening a window are listed in the README (`--render-test`,
`--settings-test`, `--demo`). `SNAPMARK_LANG=en|tr` forces the language and `SNAPMARK_TEST_FULL=1`
makes `--render-test` use a full-area selection. `SNAPMARK_DEBUG=1` logs hook and key events to
`%APPDATA%\SnapMark\snapmark.log`.

`--dev` lets a second instance run next to one that is already running. A test instance can be
driven without touching the real shortcuts by posting `WM_COMMAND` to its `SnapMarkMain` window
(100 = capture region, 153 = shortcuts window, 160-162 = language) and sending keys and mouse input
to the overlay.

Covered by live runs with simulated input: region capture on both monitors of a 100% + 125% setup,
each capture-area setting, copy, save, copy path, the number stamp, undo, shortcut assignment and
conflict handling, and language switching.

## Open items

- Dragging the toolbar and the look of the tray menu have only been checked in rendered frames, not
  in a live run.
- One automated run stopped responding to keys after the overlay opened; it did not reproduce and
  the cause is unknown.
- The `ss` skill assumes the default save folder; a changed `save_dir` has to be passed to
  `install.ps1 -SaveDir`.
- The exe is unsigned, so SmartScreen warns on first run. SignPath Foundation signs open source
  projects for free, but requires "a certain verifiable reputation", an application by the owner, and
  its attribution line under "Code signing policy" in the README. The signing step goes between the
  build and the attestation in the release workflow.
- Only the two global shortcuts and the capture-screen shortcuts are configurable; Esc, Enter, the
  arrow keys and the mouse wheel are fixed.
