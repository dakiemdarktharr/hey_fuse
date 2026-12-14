# Runs dotnet with every cache on this drive. Usage: tools\dev.ps1 test Fuse.slnx
$root = Split-Path $PSScriptRoot -Parent
$tools = Join-Path $root '.tools'
$env:DOTNET_ROOT = Join-Path $tools 'dotnet'
$env:DOTNET_CLI_HOME = Join-Path $tools 'home'
$env:NUGET_PACKAGES = Join-Path $tools 'nuget'
$env:TEMP = Join-Path $tools 'tmp'
$env:TMP = $env:TEMP
$env:DOTNET_CLI_TELEMETRY_OPTOUT = '1'
$env:DOTNET_NOLOGO = '1'
# Build servers stay resident and this machine is short on memory.
$env:MSBUILDDISABLENODEREUSE = '1'
$env:UseSharedCompilation = 'false'
New-Item -ItemType Directory -Force $env:TEMP, $env:NUGET_PACKAGES, $env:DOTNET_CLI_HOME | Out-Null
$extra = @()
if ($args[0] -in 'build', 'test', 'publish') { $extra = @('-maxcpucount:2') }
& (Join-Path $env:DOTNET_ROOT 'dotnet.exe') @args @extra
exit $LASTEXITCODE
