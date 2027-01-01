# Builds the installer and the update packages. Usage: tools\release.ps1 0.2.0
# Output in .tools\release\feed: Fuse-win-Setup.exe for new users, the full and delta packages that installed copies update
# from, and a portable zip. Older builds are deleted; the previous full package is kept only until this delta is made.
# -Edition Launch builds the public Fuse (the island and Adjust page) into .tools\release\launch. Full, the default, builds everything
# into .tools\release\feed; it never updates from GitHub and is not published there.
# -Rust builds the Rust version (rust\) into .tools\release\rust-feed or rust-launch.
param([Parameter(Mandatory)][ValidatePattern('^\d+\.\d+\.\d+$')][string]$Version, [ValidateSet('Full', 'Launch', IgnoreCase = $false)][string]$Edition = 'Full', [switch]$Rust)
$ErrorActionPreference = 'Stop'
# Published on 26 December 2026. Usage stats and updates tell builds apart by version only.
if ($Version -eq '1.0.0') { throw 'Release refused: 1.0.0 is already published. Give this one a higher version.' }
$root = Split-Path $PSScriptRoot -Parent
$release = Join-Path $root '.tools\release'
$build = Join-Path $release 'build'
$feed = Join-Path $release ($(if ($Rust) { 'rust-' }) + $(if ($Edition -eq 'Launch') { 'launch' } else { 'feed' }))
$vpkVersion = '1.2.161' # must match the Velopack package in src\Fuse.App
$vpkFolder = Join-Path $root '.tools\vpk'
$vpk = Join-Path $vpkFolder 'vpk.exe'
$dev = Join-Path $PSScriptRoot 'dev.ps1'

# Sessions share this checkout, so its files can hold someone's unfinished work. Build only from a clean, tested commit:
# git worktree add --detach <folder> <commit>, link <folder>\.tools to this .tools, run this script there.
$dirty = @(git -C $root status --porcelain --untracked-files=no)
# New files too, where a build takes every file it finds.
$dirty += git -C $root status --porcelain --untracked-files=all -- src rust | Where-Object { $_ -like '[?][?]*' }
if ($dirty) { throw "Release refused: $root has uncommitted changes, which would go into the package. Run this from a clean worktree of the tested commit.`n$($dirty -join "`n")" }

# Older layouts: a loose app folder and zip per version.
Get-ChildItem $release -ErrorAction SilentlyContinue | Where-Object Name -notin 'feed', 'launch', 'rust-feed', 'rust-launch' | Remove-Item -Recurse -Force

if ($Rust) {
    & (Join-Path $PSScriptRoot 'build-rust.ps1') -Version $Version -Edition $Edition -Out $build
} else {
    # Self-contained, so users need no .NET. Without symbols, so this PC's folder names stay out of it.
    # ReadyToRun compiles ahead so less is compiled at each start (measured 2026-12-15: first window 801 -> 750 ms warm,
    # 3.5 -> 2.6 s cold; full package 96.9 -> 108.1 MB). Tiered compilation and PGO stay at the .NET defaults, which are on.
    & $dev publish (Join-Path $root 'src\Fuse.App') -c Release -r win-x64 --self-contained true -o $build "-p:Version=$Version" "-p:FuseEdition=$Edition" -p:PublishReadyToRun=true -p:DebugType=none -p:IncludeSourceRevisionInInformationalVersion=false -nologo -v:q
    if ($LASTEXITCODE -ne 0) { throw 'Publishing failed.' }

    # Only needed to compile against these libraries, or for other processors.
    Get-ChildItem $build -Recurse -Filter *.lib | Remove-Item
    Get-ChildItem $build -Recurse -Directory | Where-Object Name -in 'win-x86', 'win-arm64' | Remove-Item -Recurse
    Copy-Item (Join-Path $root 'THIRD_PARTY_NOTICES.md') $build
}
Copy-Item (Join-Path $root 'LICENSE'), (Join-Path $root 'README.md') $build

$installed = (Test-Path $vpk) -and ((& $dev tool list --tool-path $vpkFolder) -match "vpk\s+$([regex]::Escape($vpkVersion))\s")
if (-not $installed) {
    & $dev tool update vpk --version $vpkVersion --tool-path $vpkFolder
    if ($LASTEXITCODE -ne 0) { throw 'Installing vpk failed.' }
}
# dev.ps1 has pointed DOTNET_ROOT and the caches at this drive; vpk runs on that .NET.
& $vpk pack --packId Fuse --packVersion $Version --packDir $build --mainExe Fuse.exe --runtime win-x64 --packTitle Fuse --packAuthors dakiemdarktharr --outputDir $feed --delta BestSize
if ($LASTEXITCODE -ne 0) { throw 'Packing failed.' }
Remove-Item -Recurse -Force $build

# Keep only this version's packages: the next release makes its delta from this full package.
Get-ChildItem $feed -Filter 'Fuse-*.nupkg' | Where-Object Name -notlike "Fuse-$Version-*" | Remove-Item
# vpk keeps listing older packages; drop the entries whose files are gone so the feed never points at a missing file.
$utf8 = New-Object System.Text.UTF8Encoding $false
$index = Join-Path $feed 'releases.win.json'
$assets = @((Get-Content $index -Raw | ConvertFrom-Json).Assets | Where-Object { Test-Path (Join-Path $feed $_.FileName) })
[IO.File]::WriteAllText($index, (@{ Assets = $assets } | ConvertTo-Json -Depth 5 -Compress), $utf8)
$legacy = Join-Path $feed 'RELEASES'
$lines = @(Get-Content $legacy | Where-Object { Test-Path (Join-Path $feed ($_ -split ' ')[1]) })
[IO.File]::WriteAllText($legacy, ($lines -join "`n"), $utf8)
Get-ChildItem $feed | Sort-Object Name | Select-Object Name, @{ n = 'MB'; e = { [math]::Round($_.Length / 1MB, 1) } }, @{ n = 'SHA256'; e = { (Get-FileHash $_.FullName).Hash.Substring(0, 16) } } | Format-Table -AutoSize
