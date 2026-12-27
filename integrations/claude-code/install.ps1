# "ss" skill'ini Claude Code'un kullanıcı skill klasörüne kurar ve yolları bu makineye göre doldurur.
#
#   .\install.ps1                         # exe: depo içindeki dist\SnapMark.exe
#   .\install.ps1 -Exe "D:\Araclar\SnapMark.exe"
#   .\install.ps1 -SaveDir "D:\Goruntuler"   # SnapMark'ta save_dir değiştirildiyse
param(
    [string]$Exe = (Join-Path $PSScriptRoot '..\..\dist\SnapMark.exe'),
    [string]$SaveDir = (Join-Path ([Environment]::GetFolderPath('MyPictures')) 'SnapMark')
)
$ErrorActionPreference = 'Stop'
if (-not (Test-Path $Exe)) { throw "SnapMark.exe bulunamadi: $Exe  (-Exe ile yolunu verin)" }
$Exe = (Resolve-Path $Exe).Path

$target = Join-Path $env:USERPROFILE '.claude\skills\ss'
New-Item -ItemType Directory -Force $target | Out-Null
$text = [IO.File]::ReadAllText((Join-Path $PSScriptRoot 'ss\SKILL.md'), [Text.Encoding]::UTF8)
$text = $text.Replace('{{SNAPMARK_EXE}}', $Exe).Replace('{{SNAPMARK_DIR}}', $SaveDir)
[IO.File]::WriteAllText((Join-Path $target 'SKILL.md'), $text, (New-Object Text.UTF8Encoding($false)))
"Kuruldu: $target\SKILL.md"
"  exe:    $Exe"
"  klasor: $SaveDir"
