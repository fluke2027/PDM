# Collects what a release needs in dist. Setup and the portable version are both PDM.exe: a name with "setup" in it makes it install itself.
$ErrorActionPreference = 'Stop'; Set-Location $PSScriptRoot; $exe = 'target\release\PDM.exe'; $v = (Get-Item $exe).VersionInfo.ProductVersion; New-Item -ItemType Directory -Force dist | Out-Null
Get-ChildItem dist -File | Remove-Item; Copy-Item $exe "dist\PDM-Setup-$v.exe"; Copy-Item $exe "dist\PDM-Portable-$v.exe"
# The browsers' stores choose the id themselves and refuse a package with a "key". That package only works from a store, so it isn't part of a release.
$t = 'target\store'; if (Test-Path $t) { Remove-Item $t -Recurse }; Copy-Item extension $t -Recurse; $m = Get-Content "$t\manifest.json" | Where-Object { $_ -notmatch '^\s*"key":' }; [IO.File]::WriteAllLines("$PSScriptRoot\$t\manifest.json", $m); New-Item -ItemType Directory -Force dist\store | Out-Null; Compress-Archive "$t\*" "dist\store\PDM-extension-$v.zip" -Force
# Installed copies update from this signed note. Only someone with the release key can make it.
if (Test-Path (Join-Path $env:USERPROFILE '.pdm\release-key.dat')) { & .\sign-update.ps1 -Setup "dist\PDM-Setup-$v.exe" -Out "$PSScriptRoot\dist\update.txt" } else { 'No release key, so no update.txt was made.' }
$sums = Get-ChildItem dist -File -Filter *.exe | Get-FileHash | ForEach-Object { "$($_.Hash.ToLower())  $(Split-Path $_.Path -Leaf)`n" }; [IO.File]::WriteAllText("$PSScriptRoot\dist\SHA256SUMS.txt", -join $sums); Get-ChildItem dist | Format-Table Name, Length
