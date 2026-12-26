# Collects what a release needs in dist. The setup program is PDM.exe under another name.
$ErrorActionPreference = 'Stop'; Set-Location $PSScriptRoot; $exe = 'target\release\PDM.exe'; $v = (Get-Item $exe).VersionInfo.ProductVersion; New-Item -ItemType Directory -Force dist | Out-Null
Get-ChildItem dist -File | Remove-Item; Copy-Item $exe "dist\PDM-Setup-$v.exe"; Copy-Item $exe 'dist\PDM.exe'
# The browsers' stores choose the id themselves and refuse a package with a "key". That package only works from a store, so it isn't part of a release.
$t = 'target\store'; if (Test-Path $t) { Remove-Item $t -Recurse }; Copy-Item extension $t -Recurse; $m = Get-Content "$t\manifest.json" | Where-Object { $_ -notmatch '^\s*"key":' }; [IO.File]::WriteAllLines("$PSScriptRoot\$t\manifest.json", $m); New-Item -ItemType Directory -Force dist\store | Out-Null; Compress-Archive "$t\*" "dist\store\PDM-extension-$v.zip" -Force
Get-ChildItem dist -File | Get-FileHash | ForEach-Object { "$($_.Hash.ToLower())  $(Split-Path $_.Path -Leaf)" } | Set-Content dist\SHA256SUMS.txt -Encoding ascii; Get-ChildItem dist | Format-Table Name, Length
