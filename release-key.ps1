# Makes the key that signs updates, once. The private half is kept in your user folder, encrypted for your Windows account, and must never be published.
# Copies of PDM only trust the key they were built with: if it is lost, their users have to install the next version by hand.
$ErrorActionPreference = 'Stop'; $at = Join-Path $env:USERPROFILE '.pdm\release-key.dat'; if (Test-Path $at) { throw "There already is a key: $at" }
$p = New-Object Security.Cryptography.CngKeyCreationParameters; $p.ExportPolicy = [Security.Cryptography.CngExportPolicies]::AllowPlaintextExport; $k = [Security.Cryptography.CngKey]::Create([Security.Cryptography.CngAlgorithm]::ECDsaP256, $null, $p)
Add-Type -AssemblyName System.Security; New-Item -ItemType Directory -Force (Split-Path $at) | Out-Null
[IO.File]::WriteAllBytes($at, [Security.Cryptography.ProtectedData]::Protect($k.Export([Security.Cryptography.CngKeyBlobFormat]::EccPrivateBlob), $null, 'CurrentUser'))
[IO.File]::WriteAllBytes("$PSScriptRoot\assets\release-key.pub", $k.Export([Security.Cryptography.CngKeyBlobFormat]::EccPublicBlob)[8..71]); "Made $at and assets\release-key.pub"
