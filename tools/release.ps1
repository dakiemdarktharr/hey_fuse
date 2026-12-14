# Builds the folder and zip that users download. Usage: tools\release.ps1 0.1.0
param([Parameter(Mandatory)][ValidatePattern('^\d+\.\d+\.\d+$')][string]$Version)
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot -Parent
$release = Join-Path $root '.tools\release'
$app = Join-Path $release 'Fuse'
$zip = Join-Path $release "Fuse-$Version-win-x64.zip"
if (Test-Path $app) { Remove-Item -Recurse -Force $app }

# Self-contained, so users need no .NET. Without symbols, so this PC's folder names stay out of it.
& (Join-Path $PSScriptRoot 'dev.ps1') publish (Join-Path $root 'src\Fuse.App') -c Release -r win-x64 --self-contained true -o $app "-p:Version=$Version" -p:DebugType=none -p:IncludeSourceRevisionInInformationalVersion=false -nologo -v:q
if ($LASTEXITCODE -ne 0) { throw 'Publishing failed.' }

# Only needed to compile against these libraries, or for other processors.
Get-ChildItem $app -Recurse -Filter *.lib | Remove-Item
Get-ChildItem $app -Recurse -Directory | Where-Object Name -in 'win-x86', 'win-arm64' | Remove-Item -Recurse
Copy-Item (Join-Path $root 'LICENSE'), (Join-Path $root 'THIRD_PARTY_NOTICES.md'), (Join-Path $root 'README.md') $app

Compress-Archive $app $zip -Force
Get-Item $zip | Select-Object Name, @{ n = 'MB'; e = { [int]($_.Length / 1MB) } }, @{ n = 'SHA256'; e = { (Get-FileHash $_).Hash } } | Format-List
