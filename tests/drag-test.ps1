# Drags finished files from PDM with the real mouse, onto a window that hands them to Windows' own folder, the way Explorer does. Starts only if nobody is using the PC.
# usage: tests\drag-test.ps1 [-Exe target\release\PDM.exe] [-Idle 10] [-Shot folder]
param([string]$Exe = "", [int]$Idle = 10, [string]$Shot = "", [string]$Target = "")
$ErrorActionPreference = 'Stop'
if ($Target) {   # the other side: a window that takes what is dropped on it
    Add-Type -ReferencedAssemblies System.Windows.Forms, System.Drawing @"
using System; using System.Drawing; using System.Runtime.InteropServices; using System.Windows.Forms;
[ComImport, Guid("43826d1e-e718-42ee-bc55-a1e261c37bfe"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)] public interface Shi { void BindToHandler(IntPtr c, [In] ref Guid b, [In] ref Guid i, out IntPtr o); }
public class T { [DllImport("shell32.dll", CharSet=CharSet.Unicode, PreserveSig=false)] static extern void SHCreateItemFromParsingName(string p, IntPtr c, [In] ref Guid i, out Shi o); [DllImport("ole32.dll", PreserveSig=false)] static extern void RegisterDragDrop(IntPtr h, IntPtr t); [DllImport("user32.dll")] static extern bool SetProcessDPIAware();
 public static void Run(string folder) { SetProcessDPIAware(); Application.OleRequired(); var a = new Guid("43826d1e-e718-42ee-bc55-a1e261c37bfe"); var b = new Guid("3981e225-f559-11d3-8e3a-00c04f6837d5"); var c = new Guid("00000122-0000-0000-C000-000000000046"); Shi s; IntPtr o; SHCreateItemFromParsingName(folder, IntPtr.Zero, ref a, out s); s.BindToHandler(IntPtr.Zero, ref b, ref c, out o);
  var w = Screen.PrimaryScreen.Bounds; var f = new Form { Text = "Test folder", StartPosition = FormStartPosition.Manual, TopMost = true, ShowInTaskbar = false, Bounds = new Rectangle(w.Width / 2 + 10, 40, w.Width / 2 - 40, 700) }; f.HandleCreated += (x, y) => RegisterDragDrop(f.Handle, o); Application.Run(f); } }
"@
    [T]::Run($Target); exit 0
}
 $repo = Split-Path $PSScriptRoot; if (-not $Exe) { $Exe = "$repo\target\release\PDM.exe" }; $script:bad = 0
Add-Type -ReferencedAssemblies System.Drawing @"
using System; using System.Collections.Generic; using System.Runtime.InteropServices; using System.Text; using System.Threading;
public class M {
 [StructLayout(LayoutKind.Sequential)] public struct R { public int l, t, r, b; } [StructLayout(LayoutKind.Sequential)] public struct P { public int x, y; } [StructLayout(LayoutKind.Sequential)] struct L { public uint s, t; }
 delegate bool E(IntPtr h, IntPtr l); [DllImport("user32.dll")] static extern bool EnumWindows(E e, IntPtr l); [DllImport("user32.dll")] static extern bool EnumChildWindows(IntPtr h, E e, IntPtr l); [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr h, out uint p); [DllImport("user32.dll", CharSet=CharSet.Unicode)] static extern int GetClassNameW(IntPtr h, StringBuilder s, int n); [DllImport("user32.dll", CharSet=CharSet.Unicode)] static extern int GetWindowTextW(IntPtr h, StringBuilder s, int n);
 [DllImport("user32.dll")] public static extern bool SetProcessDPIAware(); [DllImport("user32.dll")] public static extern int GetDpiForSystem(); [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out R r); [DllImport("user32.dll")] public static extern bool SetWindowPos(IntPtr h, IntPtr a, int x, int y, int w, int t, uint f); [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h); [DllImport("user32.dll")] static extern bool GetLastInputInfo(ref L l); [DllImport("user32.dll")] public static extern IntPtr GetDlgItem(IntPtr h, int i);
 [DllImport("user32.dll")] static extern IntPtr WindowFromPoint(P p); [DllImport("user32.dll")] static extern IntPtr GetAncestor(IntPtr h, uint f); [DllImport("user32.dll")] public static extern bool GetCursorPos(out P p); [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y); [DllImport("user32.dll")] static extern void mouse_event(uint f, int x, int y, int d, UIntPtr e); [DllImport("user32.dll")] static extern void keybd_event(byte k, byte s, uint f, UIntPtr e); [DllImport("user32.dll")] public static extern bool PostMessageW(IntPtr h, uint m, IntPtr w, IntPtr l); [DllImport("user32.dll")] public static extern int GetSystemMetrics(int i); [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern IntPtr SendMessageW(IntPtr h, uint m, IntPtr n, StringBuilder s);
 static string C(IntPtr h) { var b = new StringBuilder(99); GetClassNameW(h, b, 99); return b.ToString(); }
 public static uint Idle() { var l = new L { s = 8 }; GetLastInputInfo(ref l); return ((uint)Environment.TickCount - l.t) / 1000; }
 public static List<IntPtr> All(string cls, int pid, string title) { var v = new List<IntPtr>(); EnumWindows((h, l) => { uint p; GetWindowThreadProcessId(h, out p); var t = new StringBuilder(300); GetWindowTextW(h, t, 300); if (C(h) == cls && IsWindowVisible(h) && (pid == 0 || p == pid) && (string.IsNullOrEmpty(title) || t.ToString() == title)) v.Add(h); return true; }, IntPtr.Zero); return v; }
 public static List<IntPtr> Any(int pid, string title) { var v = new List<IntPtr>(); EnumWindows((h, l) => { uint p; GetWindowThreadProcessId(h, out p); var t = new StringBuilder(300); GetWindowTextW(h, t, 300); if (IsWindowVisible(h) && p == pid && t.ToString() == title) v.Add(h); return true; }, IntPtr.Zero); return v; }
 public static IntPtr Child(IntPtr w, string cls) { IntPtr f = IntPtr.Zero; EnumChildWindows(w, (h, l) => { if (f == IntPtr.Zero && C(h) == cls && IsWindowVisible(h)) f = h; return true; }, IntPtr.Zero); return f; }
 public static string Text(IntPtr h, int i) { var b = new StringBuilder(600); SendMessageW(GetDlgItem(h, i), 0xD, (IntPtr)600, b); return b.ToString(); }
 static string Name(int x, int y) { IntPtr h = GetAncestor(WindowFromPoint(new P { x = x, y = y }), 2); uint p; GetWindowThreadProcessId(h, out p); R r; GetWindowRect(h, out r); return C(h) + " of process " + p + " at " + r.l + "," + r.t + "," + r.r + "," + r.b + ", point " + x + "," + y; }
 public static bool Over(IntPtr w, int x, int y) { return GetAncestor(WindowFromPoint(new P { x = x, y = y }), 2) == w; }
 public static void Snap(IntPtr h, string file) { R r; GetWindowRect(h, out r); using (var b = new System.Drawing.Bitmap(r.r - r.l, r.b - r.t)) { using (var g = System.Drawing.Graphics.FromImage(b)) g.CopyFromScreen(r.l, r.t, 0, 0, b.Size); b.Save(file); } }
 static void Go(int x, int y) { SetCursorPos(x, y); mouse_event(1, 1, 0, 0, UIntPtr.Zero); mouse_event(1, -1, 0, 0, UIntPtr.Zero); Thread.Sleep(12); }
 public static void Click(IntPtr w, int x, int y, bool ctrl) { if (!Over(w, x, y)) throw new Exception("another window is in the way"); Go(x, y); if (ctrl) keybd_event(17, 0, 0, UIntPtr.Zero); mouse_event(2, 0, 0, 0, UIntPtr.Zero); mouse_event(4, 0, 0, 0, UIntPtr.Zero); Thread.Sleep(60); if (ctrl) keybd_event(17, 0, 2, UIntPtr.Zero); Thread.Sleep(600); }
 // Presses only on `from` and lets go only over `to`; anything else ends with Escape.
 public static void Drag(IntPtr from, int x, int y, IntPtr to, int u, int v, bool shift, string shot) {
  if (!Over(from, x, y)) throw new Exception("PDM is covered by " + Name(x, y)); if (!Over(to, u, v)) throw new Exception("the target is covered by " + Name(u, v)); Go(x, y); mouse_event(2, 0, 0, 0, UIntPtr.Zero); Thread.Sleep(80); if (shift) keybd_event(16, 0, 0, UIntPtr.Zero);
  IntPtr at = IntPtr.Zero; bool ok = false; try {
   for (int i = 1; i <= 40; i++) Go(x + (u - x) * i / 40, y + (v - y) * i / 40); Thread.Sleep(350); Go(u, v); at = WindowFromPoint(new P { x = u, y = v }); ok = Over(to, u, v) || C(at) == "SysDragImage";   // the picture under the pointer
   if (!string.IsNullOrEmpty(shot)) using (var b = new System.Drawing.Bitmap(500, 300)) { using (var g = System.Drawing.Graphics.FromImage(b)) g.CopyFromScreen(u - 250, v - 150, 0, 0, b.Size); b.Save(shot); }
  } finally { if (!ok) { keybd_event(27, 0, 0, UIntPtr.Zero); keybd_event(27, 0, 2, UIntPtr.Zero); Thread.Sleep(100); } mouse_event(4, 0, 0, 0, UIntPtr.Zero); Thread.Sleep(80); if (shift) keybd_event(16, 0, 2, UIntPtr.Zero); }
  if (!ok) throw new Exception("the target was covered by " + C(at)); }
}
"@
function Check($ok, $what) { if ($ok) { "ok    $what" } else { $script:bad++; "FAIL  $what" } }
function Wait-For($f, $n = 60) { for ($i = 0; $i -lt $n; $i++) { if (& $f) { return $true }; Start-Sleep -Milliseconds 100 }; $false }
function Window($id, $title) { foreach ($c in [M]::Any($id, $title)) { return $c } }
function Rect($h) { $r = New-Object M+R; [void][M]::GetWindowRect($h, [ref]$r); $r }
[void][M]::SetProcessDPIAware(); if ([M]::Idle() -lt $Idle) { throw "Someone is using this PC (last input $([M]::Idle()) s ago). Nothing was started." }
$work = Join-Path "$env:LOCALAPPDATA\Temp" ('pdm-drag-' + [guid]::NewGuid().ToString('N').Substring(0, 8)); $out = "$work\out"; $to = "$work\target"; New-Item -ItemType Directory "$work\home", $out, $to | Out-Null; $env:PDM_HOME = "$work\home"; Copy-Item $Exe "$work\PDM.exe"
$z = [M]::GetDpiForSystem() / 96; $was = New-Object M+P; [void][M]::GetCursorPos([ref]$was); $app = $null; $other = $null; $web = $null
$names = 'one.pdf', 'two.pdf', 'three.pdf'; $x = '<?xml version="1.0" encoding="utf-8"?><downloads>'; $n = 0; foreach ($f in $names) { $n++; Set-Content "$out\$f" ("$f " * 5000); $x += "<d id=`"0000000$n`" url=`"http://127.0.0.1:9/$f`" file=`"$f`" folder=`"$out`" cat=`"Documents`" size=`"$((Get-Item "$out\$f").Length)`" status=`"Complete`" order=`"$n`" added=`"2026-12-0${n}T10:00:00Z`" completed=`"2026-12-0${n}T10:00:00Z`" />" }; Set-Content "$work\home\downloads.xml" "$x</downloads>" -Encoding UTF8
function Settings($look) { Set-Content "$work\home\settings.xml" "<?xml version=`"1.0`" encoding=`"utf-8`"?><settings><BaseFolder>$out</BaseFolder><CategoryFolders>false</CategoryFolders><Interface>$look</Interface><VirusScan>false</VirusScan><Updates>false</Updates><TrayTold>true</TrayTold><ShowProgress>false</ShowProgress><CloseToTray>false</CloseToTray></settings>" -Encoding UTF8 }
function Start-Pdm($look, $link) { Settings $look; $i = New-Object Diagnostics.ProcessStartInfo "$work\PDM.exe", $link; $i.UseShellExecute = $false; $script:app = [Diagnostics.Process]::Start($i); if (-not (Wait-For { ($script:main = [M]::All('PDMMain', $app.Id, 'PDM') | Select-Object -First 1) })) { throw 'PDM did not open' }; [void][M]::SetWindowPos($main, [IntPtr](-1), 20, 40, ($half - 40), 700, 0x10); Start-Sleep -Milliseconds 500; $script:list = [M]::Child($main, 'SysListView32'); $n = [M]::SendMessageW($list, 0x1004, [IntPtr]::Zero, $null); if ($Shot) { [M]::Snap($main, "$Shot\main-$look.png") }; if ([int]$n -lt 3) { throw "$look`: the list has $n rows" } }
function Stop-Pdm { [void][M]::PostMessageW($main, 0x10, [IntPtr]::Zero, [IntPtr]::Zero); if (-not $app.WaitForExit(5000)) { $app.Kill() } }
function Row($n) { $r = Rect $list; if ($look -eq 'Modern') { @([int]($r.l + 120 * $z), [int]($r.t + (74 * $n + 37) * $z)) } else { $k = Rect ([M]::Child($list, 'SysHeader32')); @([int]($r.l + 60 * $z), [int]($k.b + (22 * $n + 12) * $z)) } }
function Got { @(Get-ChildItem $to -File | ForEach-Object Name | Sort-Object) }
function Drop($p, $shift = $false, $shot = "") { [M]::Drag($from, $p[0], $p[1], $view, $tx, $ty, $shift, $shot) }
try {
    $half = [int]([M]::GetSystemMetrics(0) / 2); $other = Start-Process powershell -ArgumentList '-NoProfile', '-STA', '-ExecutionPolicy', 'Bypass', '-File', "`"$PSCommandPath`"", '-Target', "`"$to`"" -PassThru -WindowStyle Hidden; if (-not (Wait-For { ($script:view = Window $other.Id 'Test folder') } 150)) { throw 'the target window did not open' }
    Start-Sleep -Milliseconds 300; $r = Rect $view; $tx = [int]($r.r - 140 * $z); $ty = [int]($r.b - 120 * $z)
    foreach ($look in 'Classic', 'Modern') {
        Start-Pdm $look ''; $from = $main; Get-ChildItem $to -File | Remove-Item
        Drop (Row 0) $false $(if ($Shot) { "$Shot\drag-$look.png" } else { "" }); [void](Wait-For { (Got).Count -eq 1 }); $g = @(Got); Check ($g.Count -eq 1 -and (Get-FileHash "$to\$($g[0])").Hash -eq (Get-FileHash "$out\$($g[0])").Hash) "$look`: a row dragged to a folder is copied there: $g"
        [M]::Click($main, (Row 1)[0], (Row 1)[1], $false); [M]::Click($main, (Row 2)[0], (Row 2)[1], $true); Drop (Row 2); Check (Wait-For { (Got).Count -eq 3 }) "$look`: two selected ones go together: $(Got)"
        [M]::Drag($from, (Row 0)[0], (Row 0)[1], $main, (Row 2)[0], (Row 2)[1], $false, ""); Start-Sleep -Milliseconds 300; Check ([M]::All('PDMForm', $app.Id, $null).Count -eq 0) "$look`: dropped on PDM itself, nothing happens"
        if ($look -eq 'Modern') { Get-ChildItem $to -File | Remove-Item; Drop (Row 0) $true; [void](Wait-For { (Got).Count -eq 1 }); $g = "$(Got)"; Check ($g -and -not (Test-Path "$out\$g")) "Shift moves: $g"; Check (Wait-For { (Get-Content "$work\home\downloads.xml" -Raw) -match "file=`"$g`"[^>]*folder=`"[^`"]*\\target`"" }) 'and the list follows the file' }
        Stop-Pdm
    }
    # the finished window, after a real download
    $port = 20000 + (Get-Random 20000); $web = Start-Process node -ArgumentList '-e', "`"require('http').createServer((q,r)=>{const b=Buffer.alloc(300000,7);r.setHeader('content-length',b.length);r.end(q.method==='HEAD'?undefined:b)}).listen($port,'127.0.0.1')`"" -PassThru -WindowStyle Hidden; Start-Sleep -Milliseconds 700
    Get-ChildItem $to -File | Remove-Item; $look = 'Classic'; Start-Pdm $look "http://127.0.0.1:$port/fresh.zip"; [void](Wait-For { ($script:add = [M]::All('PDMForm', $app.Id, $null) | Select-Object -First 1) }); Start-Sleep -Milliseconds 800; [void][M]::PostMessageW($add, 0x111, [IntPtr]1, [M]::GetDlgItem($add, 1))
    if (-not (Wait-For { ($script:done = [M]::All('PDMForm', $app.Id, 'Download complete') | Select-Object -First 1) } 120)) { throw "no finished window: $([M]::All('PDMForm', $app.Id, $null).Count) others" }
    $from = $done; [void][M]::SetWindowPos($done, [IntPtr](-1), 60, 200, 0, 0, 0x11); Start-Sleep -Milliseconds 400; foreach ($i in 16, 8) { Get-ChildItem $to -File | Remove-Item; Start-Sleep -Milliseconds 300; $r = Rect ([M]::GetDlgItem($done, $i)); Drop @([int](($r.l + $r.r) / 2), [int](($r.t + $r.b) / 2)) $false $(if ($Shot) { "$Shot\drag-done-$i.png" } else { "" }); Check (Wait-For { "$(Got)" -eq 'fresh.zip' }) "finished window: $(if ($i -eq 8) { 'its icon' } else { 'the box' }) gives the file" }
    Get-ChildItem $to -File | Remove-Item; Start-Sleep -Milliseconds 300; $r = Rect ([M]::GetDlgItem($done, 16)); Drop @([int](($r.l + $r.r) / 2), [int](($r.t + $r.b) / 2)) $true; Check (Wait-For { [M]::Text($done, 13) -like '*\target\fresh.zip' }) "after a move it shows the new place: $([M]::Text($done, 13))"
    Stop-Pdm
} catch { Check $false "$_ (line $($_.InvocationInfo.ScriptLineNumber))" } finally {
    [void][M]::SetCursorPos($was.x, $was.y); if ($app -and -not $app.HasExited) { $app.Kill() }; if ($web -and -not $web.HasExited) { $web.Kill() }; if ($other -and -not $other.HasExited) { $other.Kill() }; Start-Sleep -Milliseconds 700; Remove-Item $work -Recurse -Force -ErrorAction SilentlyContinue
}
"$script:bad failed"; exit $script:bad
