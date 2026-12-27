---
name: ss
description: Reads SnapMark screenshots or captures the screen right now. Use when the user says "ss", "/ss", "latest screenshot", "look at my last screenshot", "the last 3 screenshots", "the one I just took", "look at my screen", "what's on my screen", "look at the second monitor", "take a screenshot", or in Turkish "son ekran görüntüsü", "son ekran görüntüme bak", "son 3 ekran görüntüsü", "az önce çektiğim görüntü", "ekranıma bak", "ekranımda ne var", "ikinci monitöre bak"; also when they refer to something on screen without pasting an image ("that button there", "the spot marked 1", "1 numaralı yer").
---

# ss: SnapMark screenshots

SnapMark is the tool the user takes and annotates screenshots with. This skill does two things:
read screenshots the user has **already taken**, and **capture the screen now** when needed.

Paths (filled in for this machine at install time):

- Exe: `{{SNAPMARK_EXE}}`
- Save folder: `{{SNAPMARK_DIR}}`

## Which one to do

| What the user said | What to do |
|---|---|
| "latest screenshot", "the one I just took", "ss", a reference to an annotated image | Read the latest saved image |
| "the last 3 screenshots", "my recent ones" | Read the latest N saved images |
| "look at my screen", "what's on my screen", "what do you see right now" | Capture the screen now |

When unsure, look at the latest saved image first: the user usually means an image they annotated.
If that image is more than a few minutes old, say so and add that you can capture the screen now.

## Reading the latest saved images

List the newest N files (1 if N was not given):

```powershell
Get-ChildItem "{{SNAPMARK_DIR}}" -Filter *.png | Sort-Object LastWriteTime -Descending | Select-Object -First 1 | ForEach-Object { "$($_.FullName)  $($_.LastWriteTime.ToString('HH:mm:ss'))" }
```

Then open each file with the Read tool. If the folder is empty or missing, tell the user to take a
screenshot with SnapMark and copy or save it (saving to the folder when copying is on by default).

## Capturing the screen now

First list the monitors (number 1 is the leftmost):

```powershell
& "{{SNAPMARK_EXE}}" --monitors
```

Then capture. Without a file name it writes to the save folder under a timestamped name and prints
the path:

```powershell
& "{{SNAPMARK_EXE}}" --capture --monitor 2
```

Options: `--monitor N` for one monitor, `--cursor` for the monitor under the cursor, and neither for
all monitors in one image. The first argument may be a file path: `--capture C:\temp\screen.png`.
The first line of output is the file path and the second is the size; a non-zero exit code means the
error message is on stderr. Open the path with the Read tool.

If the user did not say which monitor they mean and there is more than one, capture the primary
monitor (marked "primary" in the list) rather than all of them at once; look at the other one if
that is not enough. A single image of all monitors is very wide and its text becomes unreadable.

## Interpreting the image

- Numbers inside circles (1, 2, 3...) are **number stamps** the user placed. When their message says
  "the one at 1" or "number 2", they mean the spot that stamp marks. Refer to the same numbers in
  your reply.
- Arrows, rectangles, highlighter strokes and coloured text drawn over the image are also the user's
  annotations, not part of the app on screen.
- The image may contain the user's personal content (messages, email, other windows). Use only the
  part that relates to the question; do not summarise the rest or pass it on.
- Reply in the language the user is writing in.
