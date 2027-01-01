# Exercise only the release parameter binder. No build, file cleanup or packaging runs here.
$ErrorActionPreference = 'Stop'
$release = Get-Command (Join-Path $PSScriptRoot '..\..\tools\release.ps1')
$parameters = $release.ScriptBlock.Ast.ParamBlock.Extent.Text
$bind = [scriptblock]::Create($parameters + "`n" + '$Edition')
foreach ($rust in $false, $true) {
    foreach ($edition in 'Full', 'Launch') {
        if ((& $bind -Version '1.0.1' -Edition $edition -Rust:$rust) -cne $edition) { throw "Rejected $edition" }
    }
    foreach ($edition in 'launch', 'LAUNCH', 'full', 'FULL') {
        try { $accepted = & $bind -Version '1.0.1' -Edition $edition -Rust:$rust }
        catch [System.Management.Automation.ParameterBindingException] { continue }
        throw "Noncanonical edition passed to the build: $accepted"
    }
}
