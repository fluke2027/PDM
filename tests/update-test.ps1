# Installs PDM in a temporary place and lets it update itself from a local server. Needs the release key, so only the developer can run it.
param([string]$Exe = "")
$ErrorActionPreference = 'Stop'; $repo = Split-Path $PSScriptRoot; if (-not $Exe) { $Exe = "$repo\target\release\PDM.exe" }; $script:bad = 0; $un = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\PDM'
if ((Test-Path $un) -or (Test-Path 'HKCU:\Software\Google\Chrome\NativeMessagingHosts\app.pdm.host')) { throw 'PDM is already set up on this account. Remove it first.' }
$work = Join-Path "$env:LOCALAPPDATA\Temp" ('pdm-setup-' + [guid]::NewGuid().ToString('N').Substring(0, 8)); $dir = "$work\My Apps\PDM"; $www = "$work\www"; New-Item -ItemType Directory "$work\home", $www | Out-Null; $env:PDM_HOME = "$work\home"; $env:PDM_SHELL = "$work\shell"
Copy-Item $Exe "$www\PDM-Setup-9.9.9.exe"; & "$repo\sign-update.ps1" -Setup "$www\PDM-Setup-9.9.9.exe" -Out "$www\update.txt" -Version 9.9.9
Add-Type @"
using System; using System.Runtime.InteropServices; using System.Text;
public class Up { delegate bool P(IntPtr h, IntPtr l); [DllImport("user32.dll")] static extern bool EnumWindows(P p, IntPtr l); [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr h, out uint p); [DllImport("user32.dll", CharSet=CharSet.Unicode)] static extern int GetClassNameW(IntPtr h, StringBuilder s, int n); [DllImport("user32.dll", CharSet=CharSet.Unicode)] static extern int GetWindowTextW(IntPtr h, StringBuilder s, int n); [DllImport("user32.dll", CharSet=CharSet.Unicode)] static extern IntPtr SendMessageW(IntPtr h, uint m, IntPtr w, StringBuilder l); [DllImport("user32.dll")] public static extern bool PostMessageW(IntPtr h, uint m, IntPtr w, IntPtr l); [DllImport("user32.dll")] static extern IntPtr GetDlgItem(IntPtr h, int i); [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
 public static IntPtr Of(int pid, string cls, string title) { IntPtr f = IntPtr.Zero; EnumWindows((h, l) => { uint p; GetWindowThreadProcessId(h, out p); if (p == pid) { var b = new StringBuilder(99); GetClassNameW(h, b, 99); var t = new StringBuilder(99); GetWindowTextW(h, t, 99); if (b.ToString() == cls && t.ToString() == title) f = h; } return true; }, IntPtr.Zero); return f; }
 public static string Text(IntPtr h, int i) { var b = new StringBuilder(300); SendMessageW(GetDlgItem(h, i), 0xD, (IntPtr)300, b); return b.ToString(); } }
"@
function Check($ok, $what) { if ($ok) { "ok    $what" } else { $script:bad++; "FAIL  $what" } }
function Run($file, $list) { $i = New-Object Diagnostics.ProcessStartInfo $file, $list; $i.UseShellExecute = $false; [Diagnostics.Process]::Start($i) }
function Wait-For($f) { for ($i = 0; $i -lt 150; $i++) { if (& $f) { return $true }; Start-Sleep -Milliseconds 100 }; $false }
function Mine { @(Get-CimInstance Win32_Process -Filter "Name='PDM.exe'" | Where-Object { $_.ExecutablePath -eq "$dir\PDM.exe" }) }
$server = $null
try {
    $js = "const h=require('http'),f=require('fs');const s=h.createServer((q,r)=>{try{const b=f.readFileSync(process.argv[1]+q.url);r.writeHead(200,{'Content-Length':b.length});r.end(b)}catch{r.writeHead(404);r.end()}}).listen(0,'127.0.0.1',()=>f.writeFileSync(process.argv[1]+'/port',''+s.address().port))"
    $server = Run (Get-Command node).Source "-e `"$js`" `"$($www.Replace('\','/'))`""; [void](Wait-For { Test-Path "$www\port" }); Start-Sleep -Milliseconds 100; $env:PDM_UPDATE_NOTE = "http://127.0.0.1:$(Get-Content "$www\port")/update.txt"
    Copy-Item $Exe "$work\PDM-Setup.exe"; $p = Run "$work\PDM-Setup.exe" "/S `"/D=$dir`""; [void]$p.WaitForExit(20000); $id = [int]([regex]::Match((Get-Content "$repo\src\app.rs" -Raw), 'ids! \{ (.*?) \}').Groups[1].Value.Split(' ').IndexOf('UPDATE')) + 100
    function Offer { $script:app = Run "$dir\PDM.exe" '--tray'; [void](Wait-For { ($script:main = [Up]::Of($app.Id, 'PDMMain', 'PDM')) -ne [IntPtr]::Zero }); Start-Sleep -Milliseconds 400; [void][Up]::PostMessageW($main, 0x111, [IntPtr]$id, [IntPtr]::Zero); [void](Wait-For { ($script:win = [Up]::Of($app.Id, 'PDMForm', 'Update PDM')) -ne [IntPtr]::Zero }); Wait-For { [Up]::Text($win, 10) -like 'PDM 9.9.9 is available*' } }
    Check (Offer) 'the new version is found'
    $good = [IO.File]::ReadAllBytes("$www\PDM-Setup-9.9.9.exe"); $evil = $good.Clone(); $evil[5000] = $evil[5000] -bxor 1; [IO.File]::WriteAllBytes("$www\PDM-Setup-9.9.9.exe", $evil); $t = (Get-Item "$dir\PDM.exe").LastWriteTime
    [void][Up]::PostMessageW($win, 0x111, [IntPtr]1, [IntPtr]::Zero); Check ((Wait-For { [Up]::Text($win, 10) -eq "PDM couldn't be updated." }) -and -not $app.HasExited -and (Get-Item "$dir\PDM.exe").LastWriteTime -eq $t) 'a changed file is refused and nothing is replaced'
    [void][Up]::PostMessageW($main, 0x111, [IntPtr]102, [IntPtr]::Zero); [void]$app.WaitForExit(8000); [IO.File]::WriteAllBytes("$www\PDM-Setup-9.9.9.exe", $good); [void](Offer); $old = $app.Id
    [void][Up]::PostMessageW($win, 0x111, [IntPtr]1, [IntPtr]::Zero); Check (Wait-For { $app.HasExited }) 'PDM closes itself for the update'
    Check (Wait-For { $m = @(Mine); $m.Count -eq 1 -and $m[0].ProcessId -ne $old }) 'and is opened again'; $m = @(Mine); Check ((Get-Item "$dir\PDM.exe").LastWriteTime -ne $t -and (Get-FileHash "$dir\PDM.exe").Hash -eq (Get-FileHash $Exe).Hash) 'with the program replaced'
    Check ($m[0].CommandLine -match '--tray' -and (Wait-For { ($script:h = [Up]::Of($m[0].ProcessId, 'PDMMain', 'PDM')) -ne [IntPtr]::Zero }) -and -not [Up]::IsWindowVisible($h)) 'in the tray, as it was'
    Check (-not (Test-Path "$work\shell\Desktop\PDM.lnk") -or (Get-ItemProperty $un).InstallLocation -eq $dir) 'still installed in the same place'; [void][Up]::PostMessageW($h, 0x111, [IntPtr]102, [IntPtr]::Zero); [void](Wait-For { @(Mine).Count -eq 0 })
} finally {
    if ($server -and -not $server.HasExited) { $server.Kill() }; Get-CimInstance Win32_Process | Where-Object { $_.ExecutablePath -like "$work\*" } | ForEach-Object { Stop-Process -Id $_.ProcessId -Force }
    if ((Get-ItemProperty $un -ErrorAction SilentlyContinue).InstallLocation -like "$work\*") { Remove-Item $un -Recurse }
    foreach ($r in 'Google\Chrome', 'Microsoft\Edge', 'Chromium', 'Mozilla') { $k = "HKCU:\Software\$r\NativeMessagingHosts\app.pdm.host"; if ((Get-ItemProperty $k -ErrorAction SilentlyContinue).'(default)' -like "$work\*") { Remove-Item $k } }
    Start-Sleep -Milliseconds 300; Remove-Item $work -Recurse -Force -ErrorAction SilentlyContinue; Get-ChildItem "$env:LOCALAPPDATA\Temp" -Directory | Where-Object Name -match '^PDM-update-[0-9a-f]{32}$' | Remove-Item -Recurse -Force -ErrorAction SilentlyContinue
}
"$script:bad failed"; exit $script:bad
