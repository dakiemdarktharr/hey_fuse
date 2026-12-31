# Uses the installed public Fuse as a person would, on synthetic pages in Edge, and checks what it says, copies and counts.
# Usage: adjust.ps1 -Setup <Fuse-win-Setup.exe> -Version <its version> -Out <folder for the report, pictures and log>
# Only for a throwaway Windows, such as a GitHub runner: it installs Fuse, moves the mouse and blocks the usage server in the hosts file.
param([Parameter(Mandatory)][string]$Setup, [Parameter(Mandatory)][string]$Version, [Parameter(Mandatory)][string]$Out)
$ErrorActionPreference = 'Stop'
if ($env:GITHUB_ACTIONS -ne 'true') { throw 'This runs only on a GitHub runner: it would use your own Fuse, mouse and clipboard.' }

Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes, System.Windows.Forms, System.Drawing
Add-Type @'
using System; using System.Collections.Generic; using System.Runtime.InteropServices; using System.Text; using System.Threading;
public static class Hands {
    [DllImport("user32")] static extern bool SetCursorPos(int x, int y);
    [DllImport("user32")] static extern void mouse_event(uint flags, int x, int y, int data, IntPtr extra);
    [DllImport("user32")] static extern void keybd_event(byte key, byte scan, uint flags, IntPtr extra);
    [DllImport("user32")] public static extern bool SetForegroundWindow(IntPtr window);
    [DllImport("user32")] public static extern IntPtr GetForegroundWindow();
    [DllImport("user32")] public static extern IntPtr GetShellWindow();
    [DllImport("user32")] static extern uint GetWindowThreadProcessId(IntPtr window, out int process);
    [DllImport("user32")] public static extern bool OpenClipboard(IntPtr window);
    [DllImport("user32")] public static extern bool CloseClipboard();
    [DllImport("user32")] static extern bool PostMessage(IntPtr window, uint message, IntPtr w, IntPtr l);
    [DllImport("user32", CharSet = CharSet.Unicode)] static extern int GetClassName(IntPtr window, StringBuilder name, int most);
    delegate bool Each(IntPtr window, IntPtr extra);
    [DllImport("user32")] static extern bool EnumWindows(Each each, IntPtr extra);
    public static int FrontProcess() { int p; GetWindowThreadProcessId(GetForegroundWindow(), out p); return p; }
    public static void Move(int x, int y) { SetCursorPos(x, y); mouse_event(1, 0, 0, 0, IntPtr.Zero); Thread.Sleep(60); }
    public static void Click(int x, int y) { Move(x, y); mouse_event(2, 0, 0, 0, IntPtr.Zero); Thread.Sleep(60); mouse_event(4, 0, 0, 0, IntPtr.Zero); Thread.Sleep(250); }
    public static void Drag(int x, int y, int toX, int toY) {
        Move(x, y); mouse_event(2, 0, 0, 0, IntPtr.Zero); Thread.Sleep(80);
        for (int i = 1; i <= 10; i++) Move(x + (toX - x) * i / 10, y + (toY - y) * i / 10);
        mouse_event(4, 0, 0, 0, IntPtr.Zero); Thread.Sleep(250);
    }
    public static void Keys(int hold, params byte[] keys) {
        foreach (byte k in keys) { keybd_event(k, 0, 0, IntPtr.Zero); Thread.Sleep(40); }
        Thread.Sleep(hold);
        for (int i = keys.Length - 1; i >= 0; i--) { keybd_event(keys[i], 0, 2, IntPtr.Zero); Thread.Sleep(40); }
    }
    /// What Windows tells the tray icon's window after a right click on the icon, which has no window of its own to click.
    public static int RightClickTray(int process) {
        int asked = 0;
        EnumWindows((w, _) => {
            int p; GetWindowThreadProcessId(w, out p);
            var name = new StringBuilder(200); GetClassName(w, name, 200);
            if (p == process && name.ToString().StartsWith("WindowsForms10.")) { PostMessage(w, 0x800, IntPtr.Zero, (IntPtr)0x205); asked++; }
            return true;
        }, IntPtr.Zero);
        return asked;
    }
}
'@

New-Item -ItemType Directory -Force $Out | Out-Null
$report = [ordered]@{ checks = @() }
$data = Join-Path $env:LOCALAPPDATA 'Fuse'
$pending = Join-Path $data 'usage-pending.json'
$settings = Join-Path $env:APPDATA 'Fuse\settings.json'
$pages = Join-Path $env:RUNNER_TEMP 'fuse-pages'
New-Item -ItemType Directory -Force $pages | Out-Null
$screen = [Windows.Forms.Screen]::PrimaryScreen.Bounds
$script:shots = 0

function Save-Screen([string]$name) {
    $script:shots++
    $picture = New-Object Drawing.Bitmap $screen.Width, $screen.Height
    $g = [Drawing.Graphics]::FromImage($picture)
    $g.CopyFromScreen($screen.Location, [Drawing.Point]::Empty, $screen.Size)
    $g.Dispose()
    $picture.Save((Join-Path $Out ('{0:00}-{1}.png' -f $script:shots, $name)))
    $picture.Dispose()
}
function Check([string]$what, [bool]$isRight, [string]$seen = '') {
    $script:report.checks += [ordered]@{ what = $what; ok = $isRight; seen = $seen }
    Write-Host ("{0}  {1}{2}" -f $(if ($isRight) { 'ok  ' } else { 'FAIL' }), $what, $(if ($seen) { "  [$seen]" }))
    if (-not $isRight) { Save-Screen 'failed' }
}
function Wait-For([scriptblock]$until, [string]$what, [int]$seconds = 30) {
    $end = (Get-Date).AddSeconds($seconds)
    while ((Get-Date) -lt $end) {
        try { $found = & $until } catch [System.Windows.Automation.ElementNotAvailableException] { $found = $null }
        if ($found) { return $found }
        Start-Sleep -Milliseconds 200
    }
    Save-Screen 'waited-in-vain'
    throw "Waited $seconds s in vain: $what"
}

# ---- What is on the screen
$auto = [Windows.Automation.AutomationElement]
$everything = [Windows.Automation.Condition]::TrueCondition
function Where-Is($property, $value) { New-Object Windows.Automation.PropertyCondition $property, $value }
function Get-FuseWindows { if ($script:fuse) { @($auto::RootElement.FindAll('Children', (Where-Is $auto::ProcessIdProperty $script:fuse.Id))) } }
function Find-InFuse([string]$id) { foreach ($w in Get-FuseWindows) { $e = $w.FindFirst('Descendants', (Where-Is $auto::AutomationIdProperty $id)); if ($e) { return $e } } }
function Get-Said { (@(foreach ($w in Get-FuseWindows) { foreach ($e in $w.FindAll('Descendants', $everything)) { $e.Current.Name } }) | Where-Object { $_ }) -join ' | ' }
function Get-Told { $e = Find-InFuse 'MockupTell'; if ($e) { $e.Current.Name } else { '' } }
function Push([string]$id) {
    $e = Wait-For { Find-InFuse $id } "the button $id"
    $e.GetCurrentPattern([Windows.Automation.InvokePattern]::Pattern).Invoke()
    Start-Sleep -Milliseconds 400
}

# ---- The pages, which are nobody's
function Write-Page([string]$file, [string]$title, [string]$first, [string]$buyStyle = 'width:160px;height:48px', [bool]$hasOld = $true) {
    $old = if ($hasOld) { '<button style="left:40px;top:150px;width:160px;height:48px">Old offer</button>' }
    [IO.File]::WriteAllText((Join-Path $pages $file), @"
<!doctype html><html lang="en"><meta charset="utf-8"><title>$title</title>
<style>body{margin:0;background:#fff;font:20px "Segoe UI"}h1,p,button{position:absolute;margin:0;font:inherit}h1{font-size:36px;font-weight:700}button{border:0;background:#1d4ed8;color:#fff}</style>
<h1 style="left:40px;top:20px">$title</h1><p style="left:40px;top:90px">A made-up page for a test.</p>
$old<button style="left:40px;top:230px;$buyStyle">$first</button>
<button style="left:420px;top:150px;width:160px;height:48px">Subscribe</button><button style="left:420px;top:230px;width:160px;height:48px">Contact</button>
<button style="left:420px;top:310px;width:160px;height:48px">Help</button></html>
"@)
    ([Uri](Join-Path $pages $file)).AbsoluteUri
}
$edgeExe = @("${env:ProgramFiles(x86)}\Microsoft\Edge\Application\msedge.exe", "$env:ProgramFiles\Microsoft\Edge\Application\msedge.exe") | Where-Object { Test-Path $_ } | Select-Object -First 1
function Open-Page([string]$address) {
    Start-Process $edgeExe "--user-data-dir=`"$(Join-Path $env:RUNNER_TEMP 'fuse-edge')`"", '--no-first-run', '--no-default-browser-check', '--disable-sync', '--start-maximized', $address
}
function Find-Page([string]$title) {
    foreach ($w in $auto::RootElement.FindAll('Children', (Where-Is $auto::ClassNameProperty 'Chrome_WidgetWin_1'))) {
        if ($w.Current.Name -notlike "$title*") { continue }
        $d = $w.FindFirst('Descendants', (New-Object Windows.Automation.AndCondition (Where-Is $auto::ControlTypeProperty ([Windows.Automation.ControlType]::Document)), (Where-Is $auto::NameProperty $title)))
        if ($d -and $d.Current.BoundingRectangle.Width -gt 200) { return $d }
    }
}
function Show-Page([string]$title) {
    $page = Wait-For { Find-Page $title } "the page $title in Edge" 60
    $r = $page.Current.BoundingRectangle
    # An empty spot of the page, so that Edge is in front as if the user had clicked it.
    [Hands]::Click([int]($r.Right - 40), [int]($r.Bottom - 30))
    $script:page = $page.Current.BoundingRectangle
}
function Update-Page([string]$title) { Show-Page $title; [Hands]::Keys(60, 0x74); Start-Sleep 2; Show-Page $title }
function Get-Button([string]$title, [string]$name) { (Wait-For { $p = Find-Page $title; if ($p) { $p.FindFirst('Descendants', (Where-Is $auto::NameProperty $name)) } } "$name on $title").Current.BoundingRectangle }

# ---- Fuse
function Start-Fuse {
    Start-Process (Join-Path $data 'current\Fuse.exe')
    $script:fuse = Wait-For { Get-Process Fuse -ErrorAction SilentlyContinue | Select-Object -First 1 } 'Fuse to start'
    # The island itself is only drawn; what Windows is told about is its clock.
    # The first time a line lies over it.
    $null = Wait-For { (Find-InFuse 'IslandClock') -or (Find-InFuse 'Hello') } 'the island' 60
    Start-Sleep 2
}
function Call-Fuse([switch]$ByClick) {
    if ($ByClick) {
        $r = (Wait-For { Find-InFuse 'IslandClock' } 'the island').Current.BoundingRectangle
        [Hands]::Click([int]($r.X + $r.Width / 2), [int]($r.Y + $r.Height / 2))
    } else { [Hands]::Keys(500, 0x11, 0x5B, 0x12) } # Ctrl + Win + Alt, held and let go
}
function Wait-Editor { $null = Wait-For { Find-InFuse 'CopyForAi' } 'the editor'; Start-Sleep 1 }
function Wait-NoEditor { $null = Wait-For { -not (Find-InFuse 'CopyForAi') } 'the editor to close'; Start-Sleep -Milliseconds 500 }
# Where the editor draws a spot of the page. It fits the page below its strip: see MockupView.Place.
function Get-Spot([double]$x, [double]$y) {
    $scale = [Math]::Min([Math]::Min(($screen.Width - 112) / $script:page.Width, ($screen.Height - 132) / $script:page.Height), 2)
    [int](($screen.Width - $script:page.Width * $scale) / 2 + ($x - $script:page.X) * $scale)
    [int](76 + ($screen.Height - 132 - $script:page.Height * $scale) / 2 + ($y - $script:page.Y) * $scale)
}
function Stop-Fuse {
    if ([Hands]::RightClickTray($script:fuse.Id) -eq 0) { throw 'The tray icon was not found.' }
    $quit = Wait-For { $auto::RootElement.FindFirst('Descendants', (New-Object Windows.Automation.AndCondition (Where-Is $auto::ProcessIdProperty $script:fuse.Id), (Where-Is $auto::NameProperty 'Quit Fuse'))) } 'the tray menu'
    $quit.GetCurrentPattern([Windows.Automation.InvokePattern]::Pattern).Invoke()
    if (-not $script:fuse.WaitForExit(20000)) { throw 'Fuse did not quit.' }
    $script:fuse = $null
}
function Get-Kept { if (Test-Path $pending) { @(Get-Content $pending -Raw -Encoding UTF8 | ConvertFrom-Json | ForEach-Object { $_ }) } else { @() } }

try {
    # ---- Nothing may reach the real usage server
    Add-Content "$env:SystemRoot\System32\drivers\etc\hosts" "`r`n127.0.0.1 us.i.posthog.com`r`n::1 us.i.posthog.com"
    ipconfig /flushdns | Out-Null
    $to = @([Net.Dns]::GetHostAddresses('us.i.posthog.com') | ForEach-Object { $_.ToString() })
    if ($to | Where-Object { $_ -notin '127.0.0.1', '::1' }) { throw "The usage server is not blocked: $to" }
    $env:FUSE_POSTHOG_KEY = 'smoke-test-no-project'

    # ---- Install
    $installing = Start-Process $Setup '--silent' -PassThru -Wait
    $exe = Join-Path $data 'current\Fuse.exe'
    Check 'The installer finishes and Fuse is there' ($installing.ExitCode -eq 0 -and (Test-Path $exe)) "exit code $($installing.ExitCode)"
    $report.build = [ordered]@{
        version = $Version; commit = $env:COMMIT; run = "$env:GITHUB_RUN_ID"
        setup_sha256 = (Get-FileHash $Setup).Hash; dll_sha256 = (Get-FileHash (Join-Path $data 'current\Fuse.dll')).Hash
        product_version = (Get-Item (Join-Path $data 'current\Fuse.dll')).VersionInfo.ProductVersion
        windows = [Environment]::OSVersion.Version.ToString(); edge = (Get-Item $edgeExe).VersionInfo.ProductVersion
        screens = [Windows.Forms.Screen]::AllScreens.Count; screen = "$($screen.Width) x $($screen.Height)"
    }

    # ---- No window
    Start-Fuse
    $hello = Get-Said
    Save-Screen 'first-start'
    Check 'The first start says how to begin' ($hello -like '*Open a page, then click here.*') $hello
    (New-Object -ComObject Shell.Application).MinimizeAll()
    Start-Sleep 1
    [Hands]::SetForegroundWindow([Hands]::GetShellWindow()) | Out-Null
    Start-Sleep 1
    Call-Fuse
    $null = Wait-For { (Get-Said) -like '*No window is open to adjust.*' } 'the word that no window is open'
    Check 'Without a window it says so and opens no editor' (-not (Find-InFuse 'CopyForAi'))
    Save-Screen 'no-window'

    # ---- Adjust, copy once, close
    $shop = 'Smoke shop'
    $address = Write-Page 'shop.html' $shop 'Buy tea'
    Open-Page $address
    Show-Page $shop
    Start-Sleep 2
    $old = Get-Button $shop 'Old offer'
    $buy = Get-Button $shop 'Buy tea'
    Call-Fuse
    Wait-Editor
    Save-Screen 'editor'
    [Hands]::Click((Get-Spot ($old.X + $old.Width / 2) ($old.Y + $old.Height / 2))[0], (Get-Spot 0 ($old.Y + $old.Height / 2))[1])
    Push 'Remove'
    $middle = Get-Spot ($buy.X + $buy.Width / 2) ($buy.Y + $buy.Height / 2)
    [Hands]::Click($middle[0], $middle[1])
    $corner = Get-Spot $buy.Right $buy.Bottom
    [Hands]::Drag($corner[0], $corner[1], $corner[0] + 70, $corner[1] + 24)
    Save-Screen 'changed'
    [Windows.Forms.Clipboard]::Clear()
    Push 'CopyForAi'
    $null = Wait-For { (Get-Told) -like 'Copied.*' } 'the word that it was copied'
    $brief = [Windows.Forms.Clipboard]::GetText()
    Set-Content (Join-Path $Out 'brief.txt') $brief -Encoding UTF8
    Check 'The copy holds a picture and the brief' ([Windows.Forms.Clipboard]::ContainsImage() -and $brief -like '*Change the code of this page*')
    $changes = @($brief -split "`r?`n" | Where-Object { $_ -like '- *' -and $_ -match 'removed|resized|moved' })
    Check 'The brief names the two changes and no other' ($changes.Count -eq 2 -and $brief -match 'Old offer.*' -and $changes[-1] -match 'resized from (\d+) x (\d+) to (\d+) x (\d+)') ($changes -join ' / ')
    $size = [regex]::Match($brief, 'resized from \d+ x \d+ to (\d+) x (\d+)')
    Push 'Close'
    Wait-NoEditor

    # ---- The other AI did half of it: only the rest is asked for; a clipboard held by another program; Alt+F4
    $null = Write-Page 'shop.html' $shop 'Buy tea' -hasOld $false
    Update-Page $shop
    Call-Fuse
    Wait-Editor
    Check 'After half the changes it says 1 of 2' ((Get-Told) -like '1 of 2 changes are there.*') (Get-Told)
    # Windows is not told about the pins, so the first one is clicked for its note. The picture shows that it is the only one.
    $pin = Get-Spot $buy.X $buy.Y
    [Hands]::Click($pin[0], $pin[1])
    $said = Get-Said
    Check 'What is left is pinned, with what is wrong' ($said -match 'Buy tea.*has the wrong size' -and $said -notmatch 'still there') $said
    Save-Screen 'half-done'
    if (-not [Hands]::OpenClipboard([IntPtr]::Zero)) { throw 'The clipboard could not be held.' }
    try {
        Push 'CopyForAi'
        $null = Wait-For { (Get-Told) -like 'Not copied:*' } 'the word that it was not copied'
    } finally { [Hands]::CloseClipboard() | Out-Null }
    Check 'A clipboard held by another program is said' $true (Get-Told)
    Save-Screen 'not-copied'
    if ([Hands]::FrontProcess() -ne $fuse.Id) { throw 'The editor is not in front, so Alt+F4 would close something else.' }
    [Hands]::Keys(60, 0x12, 0x73)
    Wait-NoEditor
    Check 'After Alt+F4 the editor is gone, Fuse and the page are not' (-not $fuse.HasExited -and [bool](Find-Page $shop))

    # ---- Another document that looks the same
    $stand = 'Smoke stand'
    Open-Page (Write-Page 'stand.html' $stand 'Buy coffee')
    Show-Page $stand
    Start-Sleep 2
    Call-Fuse
    Wait-Editor
    $told = Get-Told
    Check 'A similar document gets nothing of the first one' ($told -like 'Drag anything.*') $told
    Save-Screen 'similar-document'
    Push 'Close'
    Wait-NoEditor
    Show-Page $stand
    [Hands]::Keys(60, 0x11, 0x57) # Ctrl+W

    # ---- Covered
    Show-Page $shop
    $cover = Join-Path $env:RUNNER_TEMP 'cover.ps1'
    Set-Content $cover @'
Add-Type -AssemblyName System.Windows.Forms, System.Drawing
Add-Type -ReferencedAssemblies System.Windows.Forms 'public class Quiet : System.Windows.Forms.Form { protected override bool ShowWithoutActivation { get { return true; } } }'
$f = New-Object Quiet
$s = [Windows.Forms.Screen]::PrimaryScreen.Bounds
$f.Text = 'Cover'; $f.TopMost = $true; $f.StartPosition = 'Manual'; $f.SetBounds($s.Width / 2 - 200, $s.Height / 2 - 150, 400, 300)
[Windows.Forms.Application]::Run($f)
'@
    $covering = Start-Process powershell '-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', $cover -WindowStyle Hidden -PassThru
    $null = Wait-For { $auto::RootElement.FindFirst('Children', (Where-Is $auto::NameProperty 'Cover')) } 'the window that covers the page'
    Show-Page $shop
    Call-Fuse
    $null = Wait-For { (Get-Said) -like '*Another window lies over your page.*' } 'the word that the page is covered'
    Check 'Under another window it says so and opens no editor' (-not (Find-InFuse 'CopyForAi'))
    Save-Screen 'covered'
    Stop-Process $covering -Force
    Push 'Close'

    # ---- All done, called with a click on the island this time
    $null = Write-Page 'shop.html' $shop 'Buy tea' "width:$($size.Groups[1].Value)px;height:$($size.Groups[2].Value)px" $false
    Update-Page $shop
    Call-Fuse -ByClick
    Wait-Editor
    Check 'When all is done it says so' ((Get-Told) -eq 'Every change is there.') (Get-Told)
    Save-Screen 'all-done'
    Push 'Close'
    Wait-NoEditor
    Stop-Fuse

    # ---- What was counted
    $kept = Get-Kept
    Copy-Item $pending (Join-Path $Out 'usage-1.json')
    $adjusts = @($kept | Where-Object event -eq 'adjust')
    $closes = @($kept | Where-Object event -eq 'editor_closed')
    Check 'Every attempt was counted once, with its outcome' (($adjusts.properties.outcome -join ' ') -eq 'no_window success success success covered success') ($adjusts.properties.outcome -join ' ')
    Check 'Success has parts, the others none' (-not ($adjusts | Where-Object { ($_.properties.outcome -eq 'success') -ne ($_.properties.parts -gt 0) })) ($adjusts.properties.parts -join ' ')
    Check 'Only the copy that reached the clipboard was counted' (($closes.properties.copies_for_ai -join ' ') -eq '1 0 0 0') ($closes.properties.copies_for_ai -join ' ')
    Check 'The events carry this version and the new way of counting' (-not ($kept | Where-Object { $_.properties.app_version -ne $Version }) -and -not ($adjusts | Where-Object { $_.properties.counting -ne 2 })) "$($kept.Count) events"
    $names = @($kept | ForEach-Object { $_.properties.PSObject.Properties.Name } | Sort-Object -Unique)
    $raw = Get-Content $pending -Raw
    Check 'No page, title, word, file or address is in the events' ($raw -notmatch 'Smoke|Buy|offer|shop|stand|file:|html|Users') ($names -join ' ')
    Check 'No error was shown or logged' (-not ($kept | Where-Object event -eq 'error_shown'))

    # ---- The second start, and an end nobody asked for
    Remove-Item $pending
    Start-Fuse
    Check 'The second start is not taken for an update' ((Get-Said) -notmatch 'Adjust page only|is now') ''
    Show-Page $shop
    Call-Fuse
    Wait-Editor
    Stop-Process $fuse -Force
    $fuse.WaitForExit(10000) | Out-Null
    $script:fuse = $null
    Check 'Ended from outside, no close is made up: it is missing' (-not (Get-Kept | Where-Object event -eq 'editor_closed')) "$(@(Get-Kept).Count) events kept"

    # ---- Opted out
    $chosen = Get-Content $settings -Raw | ConvertFrom-Json
    if ($chosen.PSObject.Properties['ShareUsage']) { $chosen.ShareUsage = $false } else { $chosen | Add-Member ShareUsage $false }
    [IO.File]::WriteAllText($settings, ($chosen | ConvertTo-Json))
    if (Test-Path $pending) { Remove-Item $pending }
    Start-Fuse
    Show-Page $shop
    Call-Fuse
    Wait-Editor
    Push 'Close'
    Wait-NoEditor
    Stop-Fuse
    Check 'With stats turned off nothing is counted' (-not (Test-Path $pending))
}
catch {
    $report.stopped = "$_ $($_.ScriptStackTrace)"
    Write-Host "STOPPED: $($report.stopped)"
    Save-Screen 'stopped'
}
finally {
    if ($script:fuse -and -not $script:fuse.HasExited) { Stop-Process $script:fuse -Force }
    foreach ($file in 'log.txt', 'version.txt') { if (Test-Path (Join-Path $data $file)) { Copy-Item (Join-Path $data $file) $Out } }
    $report | ConvertTo-Json -Depth 5 | Set-Content (Join-Path $Out 'report.json') -Encoding UTF8
}
$failed = @($report.checks | Where-Object { -not $_.ok })
if ($report.stopped -or $failed.Count -gt 0) { Write-Host "$($failed.Count) checks failed$(if ($report.stopped) { ', and it stopped before the end' })."; exit 1 }
Write-Host "All $($report.checks.Count) checks passed."
