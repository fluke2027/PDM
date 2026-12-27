# Runs the portable version for real: from a drive whose letter changes, after its folder is moved, and where nothing can be saved.
param([string]$Exe = "")
$ErrorActionPreference = 'Stop'; $repo = Split-Path $PSScriptRoot; if (-not $Exe) { $Exe = "$repo\target\release\PDM.exe" }; $script:bad = 0
$work = Join-Path "$env:LOCALAPPDATA\Temp" ('pdm-portable-' + [guid]::NewGuid().ToString('N').Substring(0, 8)); $dir = "$work\stick\My tools"; New-Item -ItemType Directory $dir, "$work\appdata" | Out-Null; $env:APPDATA = "$work\appdata"; Remove-Item Env:PDM_HOME -ErrorAction SilentlyContinue
Add-Type @"
using System; using System.Runtime.InteropServices; using System.Text;
public class Pt { delegate bool P(IntPtr h, IntPtr l); [DllImport("user32.dll")] static extern bool EnumWindows(P p, IntPtr l); [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr h, out uint p); [DllImport("user32.dll", CharSet=CharSet.Unicode)] static extern int GetClassNameW(IntPtr h, StringBuilder s, int n); [DllImport("user32.dll")] public static extern bool PostMessageW(IntPtr h, uint m, IntPtr w, IntPtr l);
 public static IntPtr Of(int pid, string cls) { IntPtr f = IntPtr.Zero; EnumWindows((h, l) => { uint p; GetWindowThreadProcessId(h, out p); if (p == pid) { var b = new StringBuilder(99); GetClassNameW(h, b, 99); if (b.ToString() == cls) f = h; } return true; }, IntPtr.Zero); return f; } }
"@
function Check($ok, $what) { if ($ok) { "ok    $what" } else { $script:bad++; "FAIL  $what" } }
function Wait-For($f) { for ($i = 0; $i -lt 100; $i++) { if (& $f) { return $true }; Start-Sleep -Milliseconds 80 }; $false }
function Start-Copy($file) { $i = New-Object Diagnostics.ProcessStartInfo $file, '--tray'; $i.UseShellExecute = $false; $script:p = [Diagnostics.Process]::Start($i); Wait-For { ($script:h = [Pt]::Of($p.Id, 'PDMMain')) -ne [IntPtr]::Zero } }
function Stop-Copy { [void][Pt]::PostMessageW($h, 0x111, [IntPtr]102, [IntPtr]::Zero); $p.WaitForExit(9000) }
function Setting($n, $v) { $f = "$dir\PDM-Data\settings.xml"; [xml]$x = Get-Content $f -Raw -Encoding UTF8; if ($v) { $x.settings.$n = $v; $x.Save($f) } else { $x.settings.$n } }
$free = @([char[]](71..90) | Where-Object { -not (Test-Path "$($_):\") } | Select-Object -Last 2); $drives = @()
try {
    Copy-Item $Exe "$dir\PDM-Portable-1.0.exe"; $a, $b = $free[0], $free[1]; subst "$($a):" "$work\stick"; $drives += $a
    Check (Start-Copy "$($a):\My tools\PDM-Portable-1.0.exe") 'the portable version starts, without setup'; Check (Stop-Copy) 'and exits'
    Check ((Test-Path "$dir\PDM-Data\settings.xml") -and -not (Get-ChildItem "$work\appdata" -Recurse)) 'everything is beside it, nothing in the Windows user folder'; Check ((Setting Place) -eq "$($a):\My tools" -and (Setting BaseFolder) -eq '') 'it notes where it is, and not whose Downloads folder it uses'
    New-Item -ItemType Directory "$work\stick\Films" | Out-Null; Setting BaseFolder "$($a):\Films"; Setting FFmpeg "$($a):\My tools\ffmpeg.exe"
    subst "$($a):" /D; $drives = @(); subst "$($b):" "$work\stick"; $drives += $b; Check ((Start-Copy "$($b):\My tools\PDM-Portable-1.0.exe") -and (Stop-Copy)) 'the same drive with another letter'
    Check ((Setting BaseFolder) -eq "$($b):\Films" -and (Setting FFmpeg) -eq "$($b):\My tools\ffmpeg.exe") "its folders follow: $(Setting BaseFolder), $(Setting FFmpeg)"
    Copy-Item $Exe "$dir\PDM-Portable-2.0.exe"; Check ((Start-Copy "$($b):\My tools\PDM-Portable-2.0.exe") -and (Stop-Copy) -and (Setting BaseFolder) -eq "$($b):\Films") 'a newer file in the same folder keeps the settings'
    Rename-Item "$dir\PDM-Portable-2.0.exe" 'PDM.exe'; Check ((Start-Copy "$($b):\My tools\PDM.exe") -and (Stop-Copy) -and -not (Get-ChildItem "$work\appdata" -Recurse)) 'and so does one that was renamed'
    New-Item -ItemType Directory "$work\stick\Locked" | Out-Null; Copy-Item $Exe "$work\stick\Locked\PDM-Portable-1.0.exe"; $me = [Security.Principal.WindowsIdentity]::GetCurrent().Name; icacls "$work\stick\Locked" /deny "$($me):(WD,AD)" | Out-Null
    $i = New-Object Diagnostics.ProcessStartInfo "$work\stick\Locked\PDM-Portable-1.0.exe", '--tray'; $i.UseShellExecute = $false; $script:p = [Diagnostics.Process]::Start($i); Check (Wait-For { ($script:h = [Pt]::Of($p.Id, '#32770')) -ne [IntPtr]::Zero }) 'where nothing can be saved, it says so'; [void][Pt]::PostMessageW($h, 0x10, [IntPtr]::Zero, [IntPtr]::Zero); Check ($p.WaitForExit(5000) -and $p.ExitCode -eq 1) 'and does not start'
} finally {
    Get-CimInstance Win32_Process -Filter "Name like 'PDM%'" | Where-Object { $_.ExecutablePath -like "$work\*" -or ($free | Where-Object { $d = $_; $_ -and $drives -contains $d }) -and $_.ExecutablePath -like "$($drives[0]):\My tools\*" } | ForEach-Object { Stop-Process -Id $_.ProcessId -Force }
    foreach ($d in $drives) { subst "$($d):" /D }; if (Test-Path "$work\stick\Locked") { icacls "$work\stick\Locked" /reset | Out-Null }; Start-Sleep -Milliseconds 200; Remove-Item $work -Recurse -Force -ErrorAction SilentlyContinue
}
"$script:bad failed"; exit $script:bad
