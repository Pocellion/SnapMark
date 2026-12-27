# Release derler, assets\icon.ico simgesini exe'ye gömer ve dist\SnapMark.exe olarak kopyalar.
# Simge, kaynak derleyici (rc/windres) gerektirmeden Windows'un UpdateResource API'siyle eklenir.
$ErrorActionPreference = 'Stop'
$root = $PSScriptRoot
$env:Path += ";$env:USERPROFILE\.cargo\bin"

Push-Location $root
try { cargo build --release; if ($LASTEXITCODE -ne 0) { throw "cargo build basarisiz" } } finally { Pop-Location }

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
if ($h -eq [IntPtr]::Zero) { throw "BeginUpdateResource basarisiz" }

# RT_GROUP_ICON dizini: 6 baytlık başlık + görüntü başına 14 bayt (son 2 bayt RT_ICON kimliği).
$group = New-Object System.Collections.Generic.List[byte]
$group.AddRange([byte[]]$ico[0..5])
for ($i = 0; $i -lt $count; $i++) {
  $e = 6 + 16 * $i
  $size = [BitConverter]::ToUInt32($ico, $e + 8)
  $offset = [BitConverter]::ToUInt32($ico, $e + 12)
  $data = New-Object byte[] $size
  [Array]::Copy($ico, $offset, $data, 0, $size)
  if (-not [Res]::UpdateResourceW($h, [IntPtr]3, [IntPtr]($i + 1), 0, $data, $size)) { throw "RT_ICON eklenemedi" }
  $group.AddRange([byte[]]$ico[$e..($e + 11)])
  $group.AddRange([BitConverter]::GetBytes([uint16]($i + 1)))
}
$g = $group.ToArray()
if (-not [Res]::UpdateResourceW($h, [IntPtr]14, [IntPtr]1, 0, $g, $g.Length)) { throw "RT_GROUP_ICON eklenemedi" }
if (-not [Res]::EndUpdateResourceW($h, $false)) { throw "EndUpdateResource basarisiz" }

"{0}  ({1:N0} KB)" -f $exe, ((Get-Item $exe).Length / 1KB)
