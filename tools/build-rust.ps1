# Builds the Rust Fuse and puts everything it ships with into one folder. Usage: tools\build-rust.ps1 1.2.0 -Edition Full -Out <folder>
# release.ps1 -Rust packs that folder.
param([Parameter(Mandatory)][string]$Version, [ValidateSet('Full', 'Launch')][string]$Edition = 'Full', [Parameter(Mandatory)][string]$Out)
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot -Parent
$tools = Join-Path $root '.tools'
$crates = Join-Path $root 'rust'
$env:RUSTUP_HOME = "$tools\rust\rustup"
$env:CARGO_HOME = "$tools\rust\cargo"
$env:CARGO_TARGET_DIR = "$tools\rust\target"
$cargo = "$env:CARGO_HOME\bin\cargo.exe"
$features = if ($Edition -eq 'Launch') { @('--features', 'launch') } else { @() }

if (Test-Path $Out) { Remove-Item -Recurse -Force $Out }
New-Item -ItemType Directory $Out | Out-Null
Push-Location $crates # cargo reads .cargo\config.toml from where it is started
try {
    $env:FUSE_VERSION = $Version
    & $cargo build --quiet --locked --release -p fuse-app @features
    if ($LASTEXITCODE -ne 0) { throw 'Building the Rust Fuse failed.' }
    $libraries = & $cargo tree --quiet --locked -p fuse-app -e normal --target x86_64-pc-windows-msvc --prefix none --format '{p}|{l}|{r}' @features
    if ($LASTEXITCODE -ne 0) { throw 'Listing the libraries failed.' }
} finally {
    Remove-Item Env:FUSE_VERSION -ErrorAction SilentlyContinue
    Pop-Location
}
Copy-Item "$env:CARGO_TARGET_DIR\release\Fuse.exe" $Out

if ($Edition -eq 'Full') {
    # The browser in the Terminology and ideas windows, and the voice. Public Fuse has none of them.
    $packages = "$tools\nuget"
    Copy-Item "$packages\microsoft.web.webview2\1.0.4402.50\build\native\x64\WebView2Loader.dll", "$packages\microsoft.ml.onnxruntime\1.32.0\runtimes\win-x64\native\onnxruntime.dll" $Out
    'whisper', 'ggml-whisper', 'ggml-base-whisper', 'ggml-cpu-whisper' | ForEach-Object { Copy-Item "$packages\whisper.net.runtime\1.9.1\build\win-x64\$_.dll" $Out }
    # What the voice libraries need and a new Windows does not have.
    $studio = & "${env:ProgramFiles(x86)}\Microsoft Visual Studio\Installer\vswhere.exe" -latest -products * -property installationPath
    $redist = Get-ChildItem "$studio\VC\Redist\MSVC\*\x64\Microsoft.VC*.CRT" -Directory | Sort-Object { $_.Parent.Parent.Name } | Select-Object -Last 1
    if (-not $redist) { throw "The Visual C++ redistributable files were not found under $studio." }
    'msvcp140', 'msvcp140_1', 'vcruntime140', 'vcruntime140_1' | ForEach-Object { Copy-Item "$($redist.FullName)\$_.dll" $Out }
    Copy-Item "$($redist.Parent.FullName)\Microsoft.VC*.OpenMP\vcomp140.dll" $Out
}

# Every library in Fuse.exe, with the licence files it came with. The same text is there once, under all it is for.
$texts = [ordered]@{}
$sources = Get-ChildItem "$env:CARGO_HOME\registry\src" -Directory
$list = foreach ($line in $libraries -replace ' \(\*\)$' | Sort-Object -Unique) {
    if ($line -notmatch '^(?<name>\S+) v(?<version>[^\s|]+)(?<rest>[^|]*)\|(?<licence>[^|]*)\|(?<source>.*)$' -or $Matches.rest -match 'rust[\\/]') { continue }
    $library = "$($Matches.name) $($Matches.version)"
    if (-not $Matches.licence) { throw "$library names no licence." }
    "- $library`: $($Matches.licence). $($Matches.source)"
    $folder = $sources | ForEach-Object { Join-Path $_.FullName "$($Matches.name)-$($Matches.version)" } | Where-Object { Test-Path $_ } | Select-Object -First 1
    if (-not $folder) { throw "The source of $library is not there." }
    foreach ($file in Get-ChildItem $folder -File | Where-Object Name -match '^(LICEN[CS]E|COPYING|NOTICE|UNLICENSE)') {
        $text = ([IO.File]::ReadAllText($file.FullName) -replace "`r`n", "`n").Trim()
        if (-not $texts.Contains($text)) { $texts[$text] = New-Object System.Collections.Generic.List[string] }
        if (-not $texts[$text].Contains($library)) { $texts[$text].Add($library) }
    }
}
if (@($list).Count -lt 50) { throw "Only $(@($list).Count) libraries were listed." }
$parts = @([IO.File]::ReadAllText("$crates\THIRD_PARTY_NOTICES.md").TrimEnd(), "## Rust libraries in Fuse.exe`n", (@($list) -join "`n"), '')
$parts += foreach ($text in $texts.Keys) { "### Licence of $($texts[$text] -join ', ')`n`n``````````text`n$text`n```````````n" }
[IO.File]::WriteAllText("$Out\THIRD_PARTY_NOTICES.md", ($parts -join "`n"), (New-Object System.Text.UTF8Encoding $false))
