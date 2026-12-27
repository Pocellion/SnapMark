# Installs the "ss" skill into Claude Code's user skill folder and fills in the paths for this machine.
#
#   .\install.ps1                         # exe: dist\SnapMark.exe inside the repo
#   .\install.ps1 -Exe "D:\Tools\SnapMark.exe"
#   .\install.ps1 -SaveDir "D:\Shots"       # if save_dir was changed in SnapMark
param(
    [string]$Exe = (Join-Path $PSScriptRoot '..\..\dist\SnapMark.exe'),
    [string]$SaveDir = (Join-Path ([Environment]::GetFolderPath('MyPictures')) 'SnapMark')
)
$ErrorActionPreference = 'Stop'
if (-not (Test-Path $Exe)) { throw "SnapMark.exe not found: $Exe  (pass its path with -Exe)" }
$Exe = (Resolve-Path $Exe).Path

$target = Join-Path $env:USERPROFILE '.claude\skills\ss'
New-Item -ItemType Directory -Force $target | Out-Null
$text = [IO.File]::ReadAllText((Join-Path $PSScriptRoot 'ss\SKILL.md'), [Text.Encoding]::UTF8)
$text = $text.Replace('{{SNAPMARK_EXE}}', $Exe).Replace('{{SNAPMARK_DIR}}', $SaveDir)
[IO.File]::WriteAllText((Join-Path $target 'SKILL.md'), $text, (New-Object Text.UTF8Encoding($false)))
"Installed: $target\SKILL.md"
"  exe:    $Exe"
"  folder: $SaveDir"
