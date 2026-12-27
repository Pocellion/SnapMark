# Builds the release profile, embeds assets\icon.ico into the exe and copies it to dist\SnapMark.exe.
# The icon is added with the Windows UpdateResource API, so no resource compiler (rc/windres) is needed.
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
try { cargo build --release; if ($LASTEXITCODE -ne 0) { throw "cargo build failed" } } finally { Pop-Location }

$src = Join-Path $root 'target\release\snapmark.exe'
$dist = Join-Path $root 'dist'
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
if (-not [Res]::EndUpdateResourceW($h, $false)) { throw "EndUpdateResource failed" }

"{0}  ({1:N0} KB)" -f $exe, ((Get-Item $exe).Length / 1KB)
