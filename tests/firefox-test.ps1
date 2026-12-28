# Runs firefox-test.mjs with a temporary registration and removes exactly what it added. usage: tests\firefox-test.ps1 -Browser <firefox.exe> [-Signed firefox\pdm.xpi]
param([Parameter(Mandatory)][string]$Browser, [string]$Exe = "", [string]$Signed = "")
$ErrorActionPreference = 'Stop'; $repo = Split-Path $PSScriptRoot; Set-Location $repo; if (-not $Exe) { $Exe = "$repo\target\release\PDM.exe" }; $Exe = (Resolve-Path $Exe).Path; if ((Split-Path $Exe -Leaf) -ne 'PDM.exe') { throw 'The test finds windows by the program name PDM, so the file has to be called PDM.exe.' }
$work = Join-Path $env:TEMP ('pdm-browser-' + [guid]::NewGuid().ToString('N').Substring(0, 8)); $rhome = "$work\home"; New-Item -ItemType Directory $rhome, "$work\out" | Out-Null
"<settings><BaseFolder>$work\out</BaseFolder><ShowProgress>False</ShowProgress><ShowComplete>False</ShowComplete><Theme>Dark</Theme><VirusScan>False</VirusScan></settings>" | Set-Content "$rhome\settings.xml" -Encoding utf8
$roots = 'Google\Chrome', 'Microsoft\Edge', 'Chromium', 'Mozilla'
foreach ($r in $roots) { if (Test-Path "HKCU:\Software\$r\NativeMessagingHosts\app.pdm.host") { throw "PDM is already connected. Use Options > Browser > Disconnect first." } }
$paths = foreach ($r in $roots) { "HKCU:\Software\$r\NativeMessagingHosts"; "HKCU:\Software\$r"; "HKCU:\Software\" + $r.Split('\')[0] }; $made = $paths | Select-Object -Unique | Where-Object { -not (Test-Path $_) }
New-Item -ItemType Directory "$work\video" | Out-Null; ffmpeg -y -nostdin -loglevel error -f lavfi -i testsrc=size=320x180:rate=25:duration=4 -f lavfi -i sine=duration=4 -map 0:v -map 1:a -pix_fmt yuv420p -c:v libx264 -g 25 -c:a aac -f hls -hls_time 1 -hls_playlist_type vod -var_stream_map "v:0,a:0" -master_pl_name master.m3u8 -hls_segment_filename "$work\video\p%v_%03d.ts" "$work\video\list%v.m3u8"
$code = 1
try { $env:PDM_HOME = $rhome; $c = Start-Process $Exe '--connect' -PassThru -Wait; if ($c.ExitCode) { throw 'connect failed' }; if ($Signed) { Copy-Item $Signed "$work\pdm.xpi" } else { & .\firefox\pack.ps1 -Out "$work\pdm.xpi" | Out-Null }; node tests\firefox-test.mjs $Browser $work "$work\pdm.xpi" $(if ($Signed) { "signed" }); $code = $LASTEXITCODE }
finally {
    Start-Process $Exe '--disconnect' -Wait
    foreach ($m in $made | Sort-Object Length -Descending) { $k = Get-Item $m -ErrorAction SilentlyContinue; if ($k -and $k.SubKeyCount -eq 0 -and $k.ValueCount -eq 0) { Remove-Item $m } }
    Get-CimInstance Win32_Process -Filter "Name='PDM.exe'" | Where-Object { $_.ExecutablePath -eq $Exe -and $_.CommandLine -match '--tray' } | ForEach-Object { Stop-Process -Id $_.ProcessId -Force }
    Get-CimInstance Win32_Process | Where-Object { $_.CommandLine -like "*$work\profile*" -and $_.ProcessId -ne $PID } | ForEach-Object { Stop-Process -Id $_.ProcessId -Force -ErrorAction SilentlyContinue }
    Start-Sleep -Milliseconds 500; Remove-Item $work -Recurse -Force -ErrorAction SilentlyContinue
}
"leftover keys: " + @($roots | Where-Object { Test-Path "HKCU:\Software\$_\NativeMessagingHosts\app.pdm.host" }).Count; exit $code
