# Times Bhippi's start from OUTSIDE the program, so any two builds can be
# compared with the same ruler: from starting the process to each of its
# windows really being on screen (visible and not cloaked), and to the splash
# being gone. It looks every 2 ms and touches nothing.
#
#   .\scripts\measure-startup.ps1 -Exe target\release\bhippi.exe -DataDir D:\tmp\data -Runs 5
#
# -DataDir must be a throwaway folder: never the real one. Runs are offline
# (BHIPPI_OFFLINE=1), so no update is looked for or installed.

param(
    [Parameter(Mandatory = $true)][string]$Exe,
    [Parameter(Mandatory = $true)][string]$DataDir,
    [int]$Runs = 5,
    [int]$HoldMs = 1500,
    # Pictures of the splash every this many ms into this folder (0: none).
    [int]$ShotEveryMs = 0,
    [string]$ShotDir = ""
)

if ((Resolve-Path $DataDir).Path -like "*\AppData\Roaming\BhippiOS*") { throw "never the real data folder" }

Add-Type -ReferencedAssemblies System.Drawing -TypeDefinition @"
using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Runtime.InteropServices;
using System.Text;
using System.Drawing;
using System.Drawing.Imaging;
public static class StartWatch {
    delegate bool EnumProc(IntPtr h, IntPtr l);
    [DllImport("user32.dll")] static extern bool EnumWindows(EnumProc p, IntPtr l);
    [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
    [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr h);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetClassName(IntPtr h, StringBuilder s, int n);
    [DllImport("user32.dll")] static extern bool GetWindowRect(IntPtr h, out RECT r);
    [DllImport("user32.dll")] static extern bool SetProcessDpiAwarenessContext(IntPtr v);
    [DllImport("dwmapi.dll")] static extern int DwmGetWindowAttribute(IntPtr h, int a, out int v, int n);
    [DllImport("winmm.dll")] static extern uint timeBeginPeriod(uint ms);
    [StructLayout(LayoutKind.Sequential)] public struct RECT { public int L, T, R, B; }
    public class Seen { public double On = -1, Off = -1; public string What; public int W, H; }

    // By its class name, or (up to v0.1.41, a plain GPUI window) by its shape.
    public static bool IsSplash(string what, int w, int h) {
        if (what.IndexOf("Finale") >= 0) return false;
        return what.IndexOf("Splash") >= 0 || (w < 2000 && Math.Abs(w * 560.0 / 940 - h) < 8);
    }

    public static List<Seen> Run(string exe, int holdMs, int shotEvery, string shotDir) {
        SetProcessDpiAwarenessContext((IntPtr)(-4));
        timeBeginPeriod(1);
        var info = new ProcessStartInfo(exe) { UseShellExecute = false };
        var clock = Stopwatch.StartNew();
        var p = Process.Start(info);
        var seen = new Dictionary<IntPtr, Seen>();
        double done = -1; double nextShot = 0; IntPtr splash = IntPtr.Zero; Seen main = null; RECT card = new RECT();
        while (clock.Elapsed.TotalSeconds < 60 && !p.HasExited) {
            double now = clock.Elapsed.TotalMilliseconds;
            var up = new HashSet<IntPtr>();
            EnumWindows((h, l) => {
                uint pid; GetWindowThreadProcessId(h, out pid);
                if (pid != p.Id || !IsWindowVisible(h)) return true;
                int cloaked; DwmGetWindowAttribute(h, 14, out cloaked, 4);
                RECT r; GetWindowRect(h, out r);
                int w = r.R - r.L, t = r.B - r.T;
                if (cloaked != 0 || w < 300 || t < 200) return true;
                up.Add(h);
                if (!seen.ContainsKey(h)) {
                    var c = new StringBuilder(200); GetClassName(h, c, 200);
                    seen[h] = new Seen { On = now, What = c.ToString(), W = w, H = t };
                    if (splash == IntPtr.Zero && IsSplash(c.ToString(), w, t)) { splash = h; card = r; }
                    else if (main == null && c.ToString().IndexOf("Splash") < 0) main = seen[h];
                }
                return true;
            }, IntPtr.Zero);
            foreach (var kv in seen) {
                if (up.Contains(kv.Key)) kv.Value.Off = -1;
                else if (kv.Value.Off < 0) kv.Value.Off = now;
            }
            bool splashUp = false;
            foreach (var kv in seen)
                if (up.Contains(kv.Key) && kv.Value != main) splashUp = true;
            if (shotEvery > 0 && splash != IntPtr.Zero && now >= nextShot && done < 0) {
                nextShot = now + shotEvery;
                int pad = 60;
                using (var b = new Bitmap(card.R - card.L + 2 * pad, card.B - card.T + 2 * pad))
                using (var g = Graphics.FromImage(b)) {
                    g.CopyFromScreen(card.L - pad, card.T - pad, 0, 0, b.Size);
                    b.Save(System.IO.Path.Combine(shotDir, string.Format("t{0:00000}.png", now)), ImageFormat.Png);
                }
            }
            if (main != null && !splashUp) {
                if (done < 0) done = now;
                if (now - done > holdMs) break;
            } else done = -1;
            System.Threading.Thread.Sleep(2);
        }
        if (!p.HasExited) { p.Kill(); p.WaitForExit(); }
        return new List<Seen>(seen.Values);
    }
}
"@

$env:BHIPPI_DATA_DIR = (Resolve-Path $DataDir).Path
$env:BHIPPI_OFFLINE = "1"
if ($ShotDir) { New-Item -ItemType Directory -Force $ShotDir | Out-Null; $ShotDir = (Resolve-Path $ShotDir).Path }
$exePath = (Resolve-Path $Exe).Path
$rows = @()
for ($i = 1; $i -le $Runs; $i++) {
    $seen = [StartWatch]::Run($exePath, $HoldMs, $ShotEveryMs, $ShotDir)
    $splash = $seen | Where-Object { [StartWatch]::IsSplash($_.What, $_.W, $_.H) } | Sort-Object On | Select-Object -First 1
    $finale = $seen | Where-Object { $_.What -like "*SplashFinale*" } | Select-Object -First 1
    $main = $seen | Where-Object { $_ -ne $splash -and $_ -ne $finale } | Sort-Object On | Select-Object -First 1
    $gone = ($splash, $finale | Where-Object { $_ } | ForEach-Object { $_.Off } | Measure-Object -Maximum).Maximum
    $rows += [pscustomobject]@{
        Run          = $i
        SplashFirst  = if ($splash) { [math]::Round($splash.On) } else { -1 }
        MainOnScreen = if ($main) { [math]::Round($main.On) } else { -1 }
        SplashGone   = [math]::Round($gone)
    }
    Start-Sleep -Milliseconds 700
}
$rows | Format-Table -AutoSize | Out-String
$mid = { param($name) ($rows.$name | Sort-Object)[[math]::Floor($rows.Count / 2)] }
"median ms: splash first frame {0}, app window on screen {1}, splash gone {2}" -f (& $mid SplashFirst), (& $mid MainOnScreen), (& $mid SplashGone)
