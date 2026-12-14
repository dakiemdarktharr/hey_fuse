# Draws the pages with Edge (headless, own profile). The committed PNGs and boxes are the reference; redraw only after changing a page.
param([string[]]$Only = '*')  # page names, such as clean-login
$edge = 'C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe'
$profileDir = Join-Path $PSScriptRoot '..\..\.tools\tmp\eval-edge'
$pages = @()
foreach ($f in Get-ChildItem $PSScriptRoot -Filter *.html | Where-Object { $n = $_.BaseName; $Only | Where-Object { $n -like $_ } }) {
    if ($f.BaseName -like '*app-*') { 1..4 | ForEach-Object { $pages += , @($f, "?s=$_", "$($f.BaseName)-$_") } } else { $pages += , @($f, '', $f.BaseName) }
}
foreach ($p in $pages) {
    $html = Get-Content $p[0].FullName -Raw -Encoding utf8
    $null = $html -match 'body\{margin:0;width:(\d+)px;height:(\d+)px'
    $size = "$($Matches[1]),$($Matches[2])"
    $url = ([Uri]$p[0].FullName).AbsoluteUri + $p[1]
    $common = @('--headless=new', '--disable-gpu', '--hide-scrollbars', '--force-device-scale-factor=1', "--user-data-dir=$profileDir", "--window-size=$size")
    $png = Join-Path $PSScriptRoot "$($p[2]).png"
    Start-Process $edge ($common + @("--screenshot=`"$png`"", "`"$url`"")) -Wait -WindowStyle Hidden
    $dump = Join-Path $profileDir 'dump.txt'
    Start-Process $edge ($common + @('--dump-dom', "`"$url`"")) -Wait -WindowStyle Hidden -RedirectStandardOutput $dump
    $dom = [IO.File]::ReadAllText($dump)
    if ($dom -notmatch '(?s)id="boxes">(.*?)</script>') { throw "No boxes for $($p[2])" }
    [IO.File]::WriteAllText((Join-Path $PSScriptRoot "$($p[2]).json"), [Net.WebUtility]::HtmlDecode($Matches[1]))
    "$($p[2]) $size"
}
Remove-Item $profileDir -Recurse -Force -ErrorAction SilentlyContinue
