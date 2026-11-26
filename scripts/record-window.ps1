# Saves a picture of ONE app's window each time what it shows changes, while
# you use that app yourself. Nothing else on the screen is captured, and
# nothing is clicked or typed for you.
#
#   .\scripts\record-window.ps1                       # Nexa, 10 minutes
#   .\scripts\record-window.ps1 -Minutes 5 -Process nexa
#
# Pictures go to .smoke\nexa\ (not in git). Close this window or press Ctrl+C
# to stop early.

param(
    [string]$Process = "nexa",
    [double]$Minutes = 10,
    [int]$EveryMs = 600,
    [string]$Out = ""
)

Add-Type -AssemblyName System.Drawing
Add-Type @"
using System;
using System.Runtime.InteropServices;
public static class RecWin {
    [StructLayout(LayoutKind.Sequential)] public struct RECT { public int L, T, R, B; }
    [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out RECT r);
    [DllImport("user32.dll")] public static extern bool PrintWindow(IntPtr h, IntPtr hdc, uint flags);
    [DllImport("user32.dll")] public static extern bool IsIconic(IntPtr h);
    [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
}
"@
[RecWin]::SetProcessDPIAware() | Out-Null

if (-not $Out) { $Out = Join-Path (Split-Path -Parent $PSScriptRoot) ".smoke\nexa" }
New-Item -ItemType Directory -Force $Out | Out-Null

$sha = [System.Security.Cryptography.SHA1]::Create()
$last = ""
$count = 0
$until = (Get-Date).AddMinutes($Minutes)
Write-Host "Recording the '$Process' window for $Minutes minutes. Click through every screen, menu and setting; pictures are saved only when the window changes." -ForegroundColor Cyan

while ((Get-Date) -lt $until) {
    Start-Sleep -Milliseconds $EveryMs
    $p = Get-Process -Name $Process -ErrorAction SilentlyContinue | Where-Object { $_.MainWindowHandle -ne [IntPtr]::Zero } | Select-Object -First 1
    if (-not $p) { continue }
    $h = $p.MainWindowHandle
    if ([RecWin]::IsIconic($h)) { continue }
    $r = New-Object RecWin+RECT
    [RecWin]::GetWindowRect($h, [ref]$r) | Out-Null
    $w = $r.R - $r.L; $ht = $r.B - $r.T
    if ($w -lt 200 -or $ht -lt 200) { continue }
    $bmp = New-Object System.Drawing.Bitmap $w, $ht
    $g = [System.Drawing.Graphics]::FromImage($bmp)
    $hdc = $g.GetHdc()
    [RecWin]::PrintWindow($h, $hdc, 2) | Out-Null
    $g.ReleaseHdc($hdc)
    $g.Dispose()

    # Compare a small copy, so tiny cursor blinks don't count as a change.
    $small = New-Object System.Drawing.Bitmap $bmp, 160, 100
    $ms = New-Object System.IO.MemoryStream
    $small.Save($ms, [System.Drawing.Imaging.ImageFormat]::Bmp)
    $hash = [BitConverter]::ToString($sha.ComputeHash($ms.ToArray()))
    $small.Dispose(); $ms.Dispose()

    if ($hash -ne $last) {
        $last = $hash
        $count++
        $name = "{0:D4}-{1}.png" -f $count, (Get-Date -Format "HHmmss")
        $bmp.Save((Join-Path $Out $name), [System.Drawing.Imaging.ImageFormat]::Png)
        Write-Host "  saved $name"
    }
    $bmp.Dispose()
}
Write-Host "Done: $count pictures in $Out" -ForegroundColor Green
