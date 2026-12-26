# Writes the signed note that tells installed copies about a setup file. -Version is only for tests.
param([Parameter(Mandatory)][string]$Setup, [Parameter(Mandatory)][string]$Out, [string]$Version = '')
$ErrorActionPreference = 'Stop'; $at = Join-Path $env:USERPROFILE '.pdm\release-key.dat'; $f = Get-Item $Setup; if (-not $Version) { $Version = $f.VersionInfo.ProductVersion }
Add-Type -AssemblyName System.Security; $b = [Security.Cryptography.ProtectedData]::Unprotect([IO.File]::ReadAllBytes($at), $null, 'CurrentUser'); $s = New-Object Security.Cryptography.ECDsaCng ([Security.Cryptography.CngKey]::Import($b, [Security.Cryptography.CngKeyBlobFormat]::EccPrivateBlob))
$t = "PDM update 1`nversion $Version`nfile $($f.Name)`nsize $($f.Length)`nsha256 $((Get-FileHash $f.FullName).Hash.ToLower())`n"
$h = [Security.Cryptography.SHA256]::Create().ComputeHash([Text.Encoding]::ASCII.GetBytes($t)); [IO.File]::WriteAllText($Out, $t + 'signature ' + [Convert]::ToBase64String($s.SignHash($h)) + "`n", [Text.Encoding]::ASCII)
