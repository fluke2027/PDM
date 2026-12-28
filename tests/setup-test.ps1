# Installs, updates, starts and removes PDM for real, with its folders in a temporary place. Stops if PDM is already installed or connected.
param([string]$Exe = "")
$ErrorActionPreference = 'Stop'; $repo = Split-Path $PSScriptRoot; if (-not $Exe) { $Exe = "$repo\target\release\PDM.exe" }; $script:bad = 0
$un = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\PDM'; $run = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run'; $hosts = 'HKCU:\Software\Google\Chrome\NativeMessagingHosts\app.pdm.host'
if ((Test-Path $un) -or (Test-Path $hosts) -or (Get-ItemProperty $run -ErrorAction SilentlyContinue).PDM) { throw 'PDM is already set up on this account. Remove it first.' }
$work = Join-Path "$env:LOCALAPPDATA\Temp" ('pdm-setup-' + [guid]::NewGuid().ToString('N').Substring(0, 8)); $dir = "$work\My Apps\PDM"; $rhome = "$work\home"; New-Item -ItemType Directory $rhome | Out-Null
$env:PDM_HOME = $rhome; $env:PDM_SHELL = "$work\shell"; $setup = "$work\PDM-Setup (1).exe"; Copy-Item $Exe $setup; Set-Content "$setup" -Stream Zone.Identifier "[ZoneTransfer]`r`nZoneId=3"
Add-Type @"
using System; using System.Runtime.InteropServices; using System.Text;
public class Win { delegate bool P(IntPtr h, IntPtr l); [DllImport("user32.dll")] static extern bool EnumWindows(P p, IntPtr l); [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr h, out uint p); [DllImport("user32.dll", CharSet=CharSet.Unicode)] static extern int GetClassNameW(IntPtr h, StringBuilder s, int n); [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h); [DllImport("user32.dll")] public static extern bool IsIconic(IntPtr h);
 public static IntPtr Of(int pid) { IntPtr f = IntPtr.Zero; EnumWindows((h, l) => { uint p; GetWindowThreadProcessId(h, out p); if (p == pid) { var b = new StringBuilder(99); GetClassNameW(h, b, 99); if (b.ToString() == "PDMMain") f = h; } return true; }, IntPtr.Zero); return f; } }
"@
function Check($ok, $what) { if ($ok) { "ok    $what" } else { $script:bad++; "FAIL  $what" } }
# Started directly, not through Explorer, which would ask before running a file marked as downloaded.
function Run($file, $list) { $i = New-Object Diagnostics.ProcessStartInfo $file, $list; $i.UseShellExecute = $false; [Diagnostics.Process]::Start($i) }
function Go($file, $list) { $p = Run $file $list; if (-not $p.WaitForExit(30000)) { $p.Kill(); return 'too slow' }; $p.ExitCode }
function Wait-For($f) { for ($i = 0; $i -lt 100; $i++) { if (& $f) { return $true }; Start-Sleep -Milliseconds 100 }; $false }
try {
    Check ((Go $setup "/S `"/D=$dir`" /STARTUP=taskbar") -eq 0) 'setup runs silently'
    Check ((Get-FileHash "$dir\PDM.exe").Hash -eq (Get-FileHash $Exe).Hash -and (Test-Path "$dir\LICENSE.txt") -and (Test-Path "$dir\FFmpeg licence.txt")) 'the program is in place, in a folder with a space'
    Check (-not (Get-Item "$dir\PDM.exe" -Stream Zone.Identifier -ErrorAction SilentlyContinue)) 'and Windows will not warn at every start'
    $u = Get-ItemProperty $un; Check ($u.DisplayName -eq 'PDM' -and $u.DisplayVersion -eq (Get-Item $Exe).VersionInfo.ProductVersion -and $u.InstallLocation -eq $dir -and $u.EstimatedSize -gt 500) 'it is listed in Installed apps'
    $s = New-Object -ComObject WScript.Shell; foreach ($l in "$work\shell\Programs\PDM.lnk", "$work\shell\Desktop\PDM.lnk") { Check ((Test-Path $l) -and $s.CreateShortcut($l).TargetPath -eq "$dir\PDM.exe") "shortcut: $(Split-Path (Split-Path $l) -Leaf)" }
    Check ((Get-ItemProperty $run).PDM -eq "`"$dir\PDM.exe`" --min") 'it starts with Windows, minimized'
    $j = Get-Content (Get-ItemProperty $hosts).'(default)' -Raw | ConvertFrom-Json; Check ($j.path -eq "$dir\PDM.exe" -and (Test-Path "$rhome\extension\manifest.json")) 'browsers are connected to the installed copy'; $fx = 'HKCU:\Software\Mozilla\NativeMessagingHosts\app.pdm.host'; $j = Get-Content (Get-ItemProperty $fx).'(default)' -Raw | ConvertFrom-Json; Check ($j.path -eq "$dir\PDM.exe" -and @($j.allowed_extensions).Count -eq 1 -and -not $j.allowed_origins) 'and so is Firefox'
    $p = Run "$dir\PDM.exe" '--min'; Check (Wait-For { $h = [Win]::Of($p.Id); $h -ne [IntPtr]::Zero -and [Win]::IsIconic($h) -and [Win]::IsWindowVisible($h) }) 'started minimized on the taskbar'
    $t = (Get-Item "$dir\PDM.exe").LastWriteTime; Check ((Go $setup '/S') -eq 0) 'an update finds the folder and closes PDM by itself'; Check ($p.HasExited -and (Get-Item "$dir\PDM.exe").LastWriteTime -ne $t) 'the program was replaced'; Check ((Get-ItemProperty $run).PDM -like '*--min') 'the update keeps the startup choice'
    $p = Run "$dir\PDM.exe" '--tray'; Check (Wait-For { $h = [Win]::Of($p.Id); $h -ne [IntPtr]::Zero -and -not [Win]::IsWindowVisible($h) }) 'started hidden in the tray'
    New-Item -ItemType Directory -Force "$rhome\tools" | Out-Null; Set-Content "$rhome\tools\yt-dlp.exe" 'x'
    Set-Content "$dir\mine.txt" 'keep'; New-Item -ItemType Directory "$work\apps2" | Out-Null
    [void](Go "$dir\PDM.exe" '--uninstall --quiet'); Check (Wait-For { -not (Test-Path $un) }) 'removal finishes'; Start-Sleep -Milliseconds 700
    Check ($p.HasExited -and -not (Test-Path "$dir\PDM.exe") -and (Test-Path "$dir\mine.txt")) 'PDM is gone, other files in its folder stay'
    Check (-not (Test-Path $hosts) -and -not (Test-Path $fx) -and -not (Get-ItemProperty $run -ErrorAction SilentlyContinue).PDM -and -not (Test-Path "$work\shell\Desktop\PDM.lnk") -and -not (Test-Path "$work\shell\Programs\PDM.lnk") -and -not (Test-Path "$rhome\extension") -and -not (Test-Path "$rhome\tools")) 'no entries or shortcuts are left'
    Check (Test-Path "$rhome\downloads.xml") 'settings and the list are kept'
    [void](Go $setup "/S `"/D=$dir`""); [void](Go "$dir\PDM.exe" '--uninstall --quiet --purge'); Check (Wait-For { -not (Test-Path $rhome) }) 'unless you ask to delete them too'
} finally {
    Get-CimInstance Win32_Process -Filter "Name='PDM.exe'" | Where-Object { $_.ExecutablePath -like "$work\*" } | ForEach-Object { Stop-Process -Id $_.ProcessId -Force }
    # Whatever a failed run left behind, and only that.
    if ((Get-ItemProperty $un -ErrorAction SilentlyContinue).InstallLocation -like "$work\*") { Remove-Item $un -Recurse }; if ((Get-ItemProperty $run -ErrorAction SilentlyContinue).PDM -like "*$work\*") { Remove-ItemProperty $run PDM }
    foreach ($r in 'Google\Chrome', 'Microsoft\Edge', 'Chromium', 'Mozilla') { $k = "HKCU:\Software\$r\NativeMessagingHosts\app.pdm.host"; if ((Get-ItemProperty $k -ErrorAction SilentlyContinue).'(default)' -like "$work\*") { Remove-Item $k } }
    Start-Sleep -Milliseconds 300; Remove-Item $work -Recurse -Force -ErrorAction SilentlyContinue; Get-ChildItem $env:TEMP -Directory -Filter 'PDM-remove-*' | Remove-Item -Recurse -Force -ErrorAction SilentlyContinue
}
"$script:bad failed"; exit $script:bad
