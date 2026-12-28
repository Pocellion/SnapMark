# Builds the release profile, embeds assets\icon.ico and the version information into the exe and copies
# it to dist\SnapMark.exe (-OutDir writes it to another folder, for example while dist is in use).
# The resources are added with the Windows UpdateResource API, so no resource compiler (rc/windres) is needed.
param([string]$OutDir)
$ErrorActionPreference = 'Stop'
$root = $PSScriptRoot
$env:Path += ";$env:USERPROFILE\.cargo\bin"

# Rust embeds the absolute paths of source files in the exe (for panic messages), which would leak
# this machine's user folder. Remap them to neutral names. The encoded form (0x1F-separated) is used
# so that paths containing spaces still work.
$remap = @(
    "--remap-path-prefix=$env:USERPROFILE\.cargo=cargo",
    "--remap-path-prefix=$env:USERPROFILE\.rustup=rustup",
    "--remap-path-prefix=$root=snapmark",
    "--remap-path-prefix=$env:USERPROFILE=home"
)
$env:CARGO_ENCODED_RUSTFLAGS = $remap -join [char]0x1f

Push-Location $root
try { cargo build --release --locked; if ($LASTEXITCODE -ne 0) { throw "cargo build failed" } } finally { Pop-Location }

$src = Join-Path $root 'target\release\snapmark.exe'
$dist = if ($OutDir) { $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($OutDir) } else { Join-Path $root 'dist' }
$exe = Join-Path $dist 'SnapMark.exe'
New-Item -ItemType Directory -Force $dist | Out-Null
Copy-Item $src $exe -Force

Add-Type @'
using System;
using System.Runtime.InteropServices;
public static class Res {
  [DllImport("kernel32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
  public static extern IntPtr BeginUpdateResourceW(string file, bool deleteExisting);
  [DllImport("kernel32.dll", SetLastError = true)]
  public static extern bool UpdateResourceW(IntPtr h, IntPtr type, IntPtr name, ushort lang, byte[] data, uint size);
  [DllImport("kernel32.dll", SetLastError = true)]
  public static extern bool EndUpdateResourceW(IntPtr h, bool discard);
}
'@

# The version comes from the package section of Cargo.toml.
$version = [regex]::Match([IO.File]::ReadAllText((Join-Path $root 'Cargo.toml')), '(?m)^version = "(\d+)\.(\d+)\.(\d+)"')
if (-not $version.Success) { throw "no X.Y.Z version in Cargo.toml" }
$major, $minor, $patch = 1..3 | ForEach-Object { [uint32]$version.Groups[$_].Value }
$versionText = "$major.$minor.$patch"

# One VS_VERSIONINFO node: length, value length, type (1 = text), key, value, children. The value and
# every child start on a 4-byte boundary.
function New-VersionNode([string]$Key, [int]$ValueLength, [int]$Type, [byte[]]$Value, [object[]]$Children) {
  $b = New-Object System.Collections.Generic.List[byte]
  $b.AddRange([byte[]](0, 0))
  $b.AddRange([BitConverter]::GetBytes([uint16]$ValueLength))
  $b.AddRange([BitConverter]::GetBytes([uint16]$Type))
  $b.AddRange([Text.Encoding]::Unicode.GetBytes($Key + [char]0))
  while ($b.Count % 4) { $b.Add(0) }
  if ($Value) { $b.AddRange($Value) }
  foreach ($child in $Children) {
    while ($b.Count % 4) { $b.Add(0) }
    $b.AddRange([byte[]]$child)
  }
  $length = [BitConverter]::GetBytes([uint16]$b.Count)
  $b[0] = $length[0]; $b[1] = $length[1]
  return , $b.ToArray()
}

$strings = foreach ($pair in @(
    @('FileDescription', 'SnapMark'), @('FileVersion', $versionText), @('InternalName', 'SnapMark'),
    @('OriginalFilename', 'SnapMark.exe'), @('ProductName', 'SnapMark'), @('ProductVersion', $versionText))) {
  $text = $pair[1] + [char]0
  , (New-VersionNode $pair[0] $text.Length 1 ([Text.Encoding]::Unicode.GetBytes($text)) @())
}
# VS_FIXEDFILEINFO: signature, struct version, file and product version, flags, NT/Windows32, application.
$high = [uint32]($major * 65536 + $minor)
$low = [uint32]($patch * 65536)
$fixed = [byte[]]($(foreach ($n in 4277077181, 65536, $high, $low, $high, $low, 63, 0, 262148, 1, 0, 0, 0) { [BitConverter]::GetBytes([uint32]$n) }))
$table = New-VersionNode '040904B0' 0 1 $null $strings   # US English, Unicode
$stringInfo = New-VersionNode 'StringFileInfo' 0 1 $null @(, $table)
$translation = New-VersionNode 'Translation' 4 0 ([byte[]](0x09, 0x04, 0xB0, 0x04)) @()
$varInfo = New-VersionNode 'VarFileInfo' 0 1 $null @(, $translation)
$versionInfo = New-VersionNode 'VS_VERSION_INFO' $fixed.Length 0 $fixed @($stringInfo, $varInfo)

$ico = [IO.File]::ReadAllBytes((Join-Path $root 'assets\icon.ico'))
$count = [BitConverter]::ToUInt16($ico, 4)
$h = [Res]::BeginUpdateResourceW($exe, $false)
if ($h -eq [IntPtr]::Zero) { throw "BeginUpdateResource failed" }

# RT_GROUP_ICON directory: a 6-byte header plus 14 bytes per image (the last 2 bytes are the RT_ICON id).
$group = New-Object System.Collections.Generic.List[byte]
$group.AddRange([byte[]]$ico[0..5])
for ($i = 0; $i -lt $count; $i++) {
  $e = 6 + 16 * $i
  $size = [BitConverter]::ToUInt32($ico, $e + 8)
  $offset = [BitConverter]::ToUInt32($ico, $e + 12)
  $data = New-Object byte[] $size
  [Array]::Copy($ico, $offset, $data, 0, $size)
  if (-not [Res]::UpdateResourceW($h, [IntPtr]3, [IntPtr]($i + 1), 0, $data, $size)) { throw "could not add RT_ICON" }
  $group.AddRange([byte[]]$ico[$e..($e + 11)])
  $group.AddRange([BitConverter]::GetBytes([uint16]($i + 1)))
}
$g = $group.ToArray()
if (-not [Res]::UpdateResourceW($h, [IntPtr]14, [IntPtr]1, 0, $g, $g.Length)) { throw "could not add RT_GROUP_ICON" }
if (-not [Res]::UpdateResourceW($h, [IntPtr]16, [IntPtr]1, 0x0409, $versionInfo, $versionInfo.Length)) { throw "could not add RT_VERSION" }
if (-not [Res]::EndUpdateResourceW($h, $false)) { throw "EndUpdateResource failed" }

"{0}  ({1:N0} KB)" -f $exe, ((Get-Item $exe).Length / 1KB)
