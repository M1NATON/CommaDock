[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$Executable,
    [Parameter(Mandatory)][string]$ModelsDir,
    [string]$OrtDll
)
# Interactive Windows-only test. It sends real keyboard input only to its own
# fixture window or to the CommaDock --test-hotkey process, and restores the
# clipboard on exit. It never registers a tray icon or touches user apps.
$ErrorActionPreference = 'Stop'
if ([Environment]::UserInteractive -eq $false) { throw 'Native input test requires an interactive desktop session' }
Add-Type -AssemblyName System.Windows.Forms
Add-Type -AssemblyName UIAutomationClient
Add-Type -AssemblyName UIAutomationTypes
Add-Type -AssemblyName System.Drawing
Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
public struct NativePoint { public int X; public int Y; }
public static class NativeInput {
    [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
    [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
    [DllImport("user32.dll")] public static extern bool BringWindowToTop(IntPtr h);
    [DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr h, int cmd);
    [DllImport("user32.dll")] public static extern bool AttachThreadInput(uint attach, uint attachTo, bool enable);
    [DllImport("kernel32.dll")] public static extern uint GetCurrentThreadId();
    [DllImport("user32.dll")] public static extern short GetAsyncKeyState(int key);
    [DllImport("user32.dll")] public static extern void keybd_event(byte key, byte scan, uint flags, UIntPtr extra);
    [DllImport("user32.dll")] public static extern uint GetClipboardSequenceNumber();
    [DllImport("user32.dll")] public static extern bool SetProcessDpiAwarenessContext(IntPtr value);
    [DllImport("user32.dll")] public static extern IntPtr MonitorFromPoint(NativePoint point, uint flags);
    [DllImport("user32.dll")] public static extern uint GetDpiForWindow(IntPtr hwnd);
    [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr hwnd);
    [DllImport("shcore.dll")] public static extern int GetDpiForMonitor(IntPtr monitor, int dpiType, out uint dpiX, out uint dpiY);
}
'@
[void][NativeInput]::SetProcessDpiAwarenessContext([IntPtr](-4))

$root = (Resolve-Path (Split-Path -Parent $PSScriptRoot)).Path
$app = (Resolve-Path -LiteralPath $Executable).Path
$models = (Resolve-Path -LiteralPath $ModelsDir).Path
if (!$OrtDll) { $OrtDll = Join-Path $root 'runtime/onnxruntime.dll' }
$ort = (Resolve-Path -LiteralPath $OrtDll).Path
if (Get-Process -Name CommaDock,prooflet -ErrorAction SilentlyContinue) {
    throw 'Exit CommaDock/prooflet before the native input integration test'
}

$runRoot = Join-Path ([IO.Path]::GetTempPath()) ('commadock-native-' + [Guid]::NewGuid().ToString('N'))
$config = Join-Path $runRoot 'config'
$stderr = Join-Path $runRoot 'app.err'
$stdout = Join-Path $runRoot 'app.out'
New-Item -ItemType Directory -Force -Path $config | Out-Null
[IO.File]::WriteAllText((Join-Path $config 'preferences-v1.txt'), "shortcut=alt-q`nappearance=system`ntarget=auto`ncopy_only=false`nauto_check_updates=false`npreview_changes=false`n", [Text.UTF8Encoding]::new($false))

$scriptPid = $PID
$forms = New-Object System.Collections.ArrayList
$process = $null
$ctrlHeld = $false
$clipboardSeq = [NativeInput]::GetClipboardSequenceNumber()
$data = [Windows.Forms.Clipboard]::GetDataObject()
if ($data -and @($data.GetFormats($false) | Where-Object { $_ -notin 'UnicodeText','Text','OEMText','Locale','System.String' }).Count) {
    throw 'Use a disposable session with an empty or text-only clipboard'
}
$clipboardBackup = [Windows.Forms.Clipboard]::GetText()
function Wait-Ui([int]$Milliseconds) {
    $clock = [Diagnostics.Stopwatch]::StartNew()
    do {
        [Windows.Forms.Application]::DoEvents()
        Start-Sleep -Milliseconds 10
    } while ($clock.ElapsedMilliseconds -lt $Milliseconds)
}

function Get-ForegroundPid {
    $owner = [uint32]0
    [void][NativeInput]::GetWindowThreadProcessId([NativeInput]::GetForegroundWindow(), [ref]$owner)
    $owner
}
function Force-Foreground([IntPtr]$handle) {
    $foreground = [NativeInput]::GetForegroundWindow()
    $fgPid = [uint32]0
    $fgThread = [NativeInput]::GetWindowThreadProcessId($foreground, [ref]$fgPid)
    $current = [NativeInput]::GetCurrentThreadId()
    $attached = $false
    if ($fgThread -ne 0 -and $fgThread -ne $current) {
        $attached = [NativeInput]::AttachThreadInput($fgThread, $current, $true)
    }
    try {
        [void][NativeInput]::BringWindowToTop($handle)
        [void][NativeInput]::ShowWindow($handle, 5)
        [void][NativeInput]::SetForegroundWindow($handle)
    } finally {
        if ($attached) { [void][NativeInput]::AttachThreadInput($fgThread, $current, $false) }
    }
}
function Send-Guarded([int]$ownerPid, [int[]]$keys) {
    if ((Get-ForegroundPid) -ne $ownerPid) { throw 'Guard refused: foreground is not the test owner' }
    foreach ($key in 16, 17, 18, 91, 92, 13, 37, 39) {
        if ([NativeInput]::GetAsyncKeyState($key) -lt 0) { throw "Guard refused: key $key is physically held" }
    }
    foreach ($key in $keys) { [NativeInput]::keybd_event([byte]$key, 0, 0, [UIntPtr]::Zero) }
    for ($i = $keys.Length - 1; $i -ge 0; $i--) { [NativeInput]::keybd_event([byte]$keys[$i], 0, 2, [UIntPtr]::Zero) }
}
function Wait-Foreground([int]$ownerPid, [int]$milliseconds = 4000) {
    for ($i = 0; $i -lt [Math]::Ceiling($milliseconds / 100); $i++) {
        if ((Get-ForegroundPid) -eq $ownerPid) { return $true }
        Wait-Ui -Milliseconds 100
    }
    $false
}
function Get-AppWindow([int]$appPid) {
    $condition = New-Object Windows.Automation.PropertyCondition([Windows.Automation.AutomationElement]::ProcessIdProperty, $appPid)
    $element = [Windows.Automation.AutomationElement]::RootElement.FindFirst([Windows.Automation.TreeScope]::Children, $condition)
    $element
}
function Test-AppVisible([int]$appPid) {
    $element = Get-AppWindow $appPid
    if (!$element) { return $false }
    try { return [NativeInput]::IsWindowVisible([IntPtr]$element.Current.NativeWindowHandle) } catch { return $false }
}
function Wait-AppVisible([int]$appPid, [bool]$visible, [int]$milliseconds = 4000) {
    for ($i = 0; $i -lt [Math]::Ceiling($milliseconds / 100); $i++) {
        if ((Test-AppVisible $appPid) -eq $visible) { return $true }
        Wait-Ui -Milliseconds 100
    }
    $false
}
function New-TestField([string]$title, [string]$text, [int]$x, [int]$y, [int]$width, [int]$height, [bool]$password = $false, [bool]$readonly = $false) {
    $form = New-Object Windows.Forms.Form
    $form.Text = $title
    $form.Width = $width
    $form.Height = $height
    $form.StartPosition = 'Manual'
    $form.Location = New-Object Drawing.Point($x, $y)
    $form.ShowInTaskbar = $false
    $form.TopMost = $true
    $box = New-Object Windows.Forms.TextBox
    $box.Multiline = !$password
    $box.AcceptsReturn = $true
    $box.Dock = 'Fill'
    $box.Font = New-Object Drawing.Font('Segoe UI', 12)
    $box.Text = $text
    $box.UseSystemPasswordChar = $password
    $box.ReadOnly = $readonly
    $box.Name = 'field'
    [void]$form.Controls.Add($box)
    $form.Tag = @{ Field = $box }
    [void]$forms.Add($form)
    $form.Show()
    [Windows.Forms.Application]::DoEvents()
    $form
}
function Focus-TestWindow($form) {
    Force-Foreground $form.Handle
    Wait-Ui -Milliseconds 150
    if ((Get-ForegroundPid) -ne $scriptPid) { throw 'Test fixture did not become foreground; no input sent' }
}
function Select-AllText($box) {
    $box.Focus() | Out-Null
    $box.Select(0, $box.TextLength)
    Wait-Ui -Milliseconds 120
    if ($box.SelectionLength -ne $box.TextLength) { throw 'Could not create the synthetic selection' }
}
function Close-TestWindow($form) {
    if ($form -and !$form.IsDisposed) {
        $form.Close()
        $form.Dispose()
        [void]$forms.Remove($form)
    }
}
function Invoke-TestHotkey($form, [int]$appPid, [string]$label) {
    Focus-TestWindow $form
    Select-AllText $form.Tag.Field
    Send-Guarded $scriptPid @(18, 81)
    if (!(Wait-Foreground $appPid)) { throw "Panel did not become foreground: $label" }
    if (!(Wait-AppVisible $appPid $true)) { throw "Panel did not become visible: $label" }
    Wait-Ui -Milliseconds 250
    if ((Get-ForegroundPid) -ne $appPid) { throw "Panel lost foreground: $label" }
}
function Dismiss-Panel([int]$appPid, [string]$label) {
    if (!(Test-AppVisible $appPid)) { return }
    if ((Get-ForegroundPid) -ne $appPid) { throw "Cannot dismiss panel safely: $label" }
    Send-Guarded $appPid @(27)
    if (!(Wait-AppVisible $appPid $false 3000)) { throw "Escape did not hide the panel: $label" }
}
function Get-LogText {
    if (!(Test-Path -LiteralPath $stderr)) { return '' }
    try { return [IO.File]::ReadAllText($stderr) } catch { return '' }
}
function Wait-LogMatch([int]$offset, [string]$pattern, [int]$milliseconds = 5000) {
    for ($i = 0; $i -lt [Math]::Ceiling($milliseconds / 100); $i++) {
        $text = Get-LogText
        if ($text.Length -gt $offset) {
            $new = $text.Substring($offset)
            if ($new -match $pattern) { return $new }
        }
        Wait-Ui -Milliseconds 100
    }
    $null
}
function Wait-TextValue($box, [string]$expected, [int]$milliseconds = 15000) {
    for ($i = 0; $i -lt [Math]::Ceiling($milliseconds / 100); $i++) {
        if ($box.Text -ceq $expected) { return $true }
        Wait-Ui -Milliseconds 100
    }
    $false
}

try {
    $env:PROOFLET_MODELS = $models
    $env:ORT_DYLIB_PATH = $ort
    $env:COMMADOCK_CONFIG_DIR = $config
    $process = Start-Process -FilePath $app -ArgumentList '--test-hotkey' -WorkingDirectory $runRoot -PassThru -RedirectStandardError $stderr -RedirectStandardOutput $stdout
    Wait-Ui -Milliseconds 900
    if ($process.HasExited) { throw "CommaDock exited early: $(Get-LogText)" }

    $screens = [Windows.Forms.Screen]::AllScreens
    Write-Output ("Monitors: " + (($screens | ForEach-Object { "$($_.DeviceName) $($_.Bounds.Width)x$($_.Bounds.Height)" }) -join '; '))
    $work = [Windows.Forms.Screen]::PrimaryScreen.WorkingArea
    $w = [Math]::Min(560, [Math]::Max(260, $work.Width - 120))
    $h = [Math]::Min(160, [Math]::Max(90, [int]($work.Height / 4)))
    $x = [Math]::Max($work.Left + 60, $work.Left + [int](($work.Width - $w) / 4))
    $y = [Math]::Max($work.Top + 60, $work.Top + [int](($work.Height - $h) / 4))
    $raw = 'hello how are you today'
    $replaced = 'Hello, how are you today?'

    $fixture = New-TestField 'CommaDock native input fixture' $raw $x $y $w $h
    $box = $fixture.Tag.Field
    Focus-TestWindow $fixture
    Select-AllText $box

    # 1) Hotkey, keyboard selection, Enter direct replacement, clipboard result.
    $offset = (Get-LogText).Length
    Send-Guarded $scriptPid @(18, 81)
    if (!(Wait-Foreground $process.Id)) { throw 'Panel did not activate for the editable scenario' }
    if (!(Wait-AppVisible $process.Id $true)) { throw 'Panel did not become visible for the editable scenario' }
    Wait-Ui -Milliseconds 300
    $panel = Get-AppWindow $process.Id
    if (!$panel) { throw 'No CommaDock window found' }
    $initialFocus = [Windows.Automation.AutomationElement]::FocusedElement.Current
    if ($initialFocus.ProcessId -ne $process.Id) { throw 'Panel did not receive keyboard focus' }
    $panelRect = $panel.Current.BoundingRectangle
    if ($panelRect.Width -le 0 -or $panelRect.Height -le 0) { throw 'Panel has invalid bounds' }
    $panelDpi = [NativeInput]::GetDpiForWindow([IntPtr]$panel.Current.NativeWindowHandle)
    if ($panelDpi -le 0) { throw 'Could not read panel DPI' }
    Write-Output "Panel: dpi=$panelDpi bounds=$($panelRect.Width)x$($panelRect.Height)"
    Send-Guarded $process.Id @(39)
    Wait-Ui -Milliseconds 200
    $focused = [Windows.Automation.AutomationElement]::FocusedElement.Current
    if ($focused.ProcessId -ne $process.Id) { throw 'Keyboard focus left the panel after Right' }
    Send-Guarded $process.Id @(13)
    if (!(Wait-TextValue $box $replaced)) { throw "Editable replacement failed: '$($box.Text)'" }
    if (![Windows.Forms.Clipboard]::ContainsText() -or [Windows.Forms.Clipboard]::GetText() -cne $replaced) {
        throw 'Replacement result was not placed in the clipboard'
    }
    $newLog = Wait-LogMatch $offset 'Test operation punct editable=True[\s\S]*Test replacement sent'
    if (!$newLog) { throw "Missing editable replacement log`n$(Get-LogText)" }
    if (!(Wait-AppVisible $process.Id $false 3000)) { throw 'Panel did not hide after replacement' }
    $box.Text = $raw
    Focus-TestWindow $fixture
    Write-Output 'PASS editable selection + keyboard navigation + direct replacement + clipboard'

    # 2) Escape hides the panel and leaves the source text untouched.
    $before = $box.Text
    Invoke-TestHotkey $fixture $process.Id 'escape'
    Send-Guarded $process.Id @(27)
    if (!(Wait-AppVisible $process.Id $false 3000)) { throw 'Escape did not hide the panel' }
    if ($box.Text -cne $before) { throw 'Escape changed the source field' }
    Focus-TestWindow $fixture
    Write-Output 'PASS Escape dismissal'

    # 3) Read-only field: copy/result must not modify it.
    $ro = New-TestField 'CommaDock readonly fixture' 'read only sentence' $x $y $w $h $false $true
    $roBox = $ro.Tag.Field
    $offset = (Get-LogText).Length
    Invoke-TestHotkey $ro $process.Id 'read-only'
    Send-Guarded $process.Id @(39)
    Wait-Ui -Milliseconds 200
    Send-Guarded $process.Id @(13)
    $newLog = Wait-LogMatch $offset 'Test operation punct editable=False'
    if (!$newLog) { throw "Read-only field was not reported as non-editable`n$(Get-LogText)" }
    Wait-Ui -Milliseconds 600
    if ($roBox.Text -cne 'read only sentence') { throw 'Read-only field was modified' }
    if (!(Wait-LogMatch $offset 'Test state:' 3000)) { throw 'Read-only result was not announced' }
    Dismiss-Panel $process.Id 'read-only'
    Close-TestWindow $ro
    Focus-TestWindow $fixture
    Write-Output 'PASS read-only selection'

    # 4) Password field must be rejected without exposing or changing its text.
    $password = New-TestField 'CommaDock password fixture' 'secret password' $x $y $w $h $true
    $passBox = $password.Tag.Field
    Invoke-TestHotkey $password $process.Id 'password'
    $passwordOffset = (Get-LogText).Length
    Send-Guarded $process.Id @(17, 50)
    Wait-Ui -Milliseconds 250
    if ((Get-LogText).Substring($passwordOffset) -match 'Test operation') { throw 'Password selection accepted' }
    if ($passBox.Text -cne 'secret password') { throw 'Password field was modified' }
    if ([Windows.Forms.Clipboard]::ContainsText() -and [Windows.Forms.Clipboard]::GetText() -eq 'secret password') {
        throw 'Password text reached the clipboard'
    }
    Wait-Ui -Milliseconds 250
    Dismiss-Panel $process.Id 'password'
    Close-TestWindow $password
    Focus-TestWindow $fixture
    Write-Output 'PASS password rejection'

    # 5) Focus change hides/aborts the panel; neither field is modified.
    $otherX = $x
    $otherY = $y + $h + 24
    if ($otherY + $h -gt $work.Bottom) {
        $otherX = $x + $w + 24
        if ($otherX + $w -gt $work.Right) { $otherX = $work.Left + 10 }
        $otherY = $work.Top + 10
    }
    $other = New-TestField 'CommaDock focus fixture' 'other field text' $otherX $otherY $w $h
    $before = $box.Text
    Invoke-TestHotkey $fixture $process.Id 'focus-change'
    Focus-TestWindow $other
    Wait-Ui -Milliseconds 500
    if (!(Wait-AppVisible $process.Id $false 3000)) { throw 'Panel stayed visible after focus changed' }
    if ($box.Text -cne $before) { throw 'Focus change modified the original field' }
    if ($other.Tag.Field.Text -cne 'other field text') { throw 'Focus change modified the second field' }
    Close-TestWindow $other
    Focus-TestWindow $fixture
    Write-Output 'PASS focus change cancellation'

    # 6) Changed selection: a paste command must not replace a different selection.
    $before = $box.Text
    Focus-TestWindow $fixture
    $box.Select(0, 5)
    Send-Guarded $scriptPid @(18, 81)
    if (!(Wait-Foreground $process.Id) -or !(Wait-AppVisible $process.Id $true)) { throw 'Panel did not open for selection-change scenario' }
    Wait-Ui -Milliseconds 250
    $box.Select(0, 1)
    Wait-Ui -Milliseconds 180
    $offset = (Get-LogText).Length
    Send-Guarded $process.Id @(13)
    $newLog = Wait-LogMatch $offset 'Test state:' 5000
    if (!$newLog) { throw "Selection change was not rejected`n$(Get-LogText)" }
    if ($newLog -match 'Test replacement sent') { throw 'Changed selection was replaced' }
    Wait-Ui -Milliseconds 300
    if ($box.Text -cne $before) { throw 'Changed selection was modified' }
    Dismiss-Panel $process.Id 'selection'
    Focus-TestWindow $fixture
    Write-Output 'PASS changed selection cancellation'

    # 7) Changed clipboard: hold Ctrl to keep the guarded paste pending, replace the
    # clipboard after the app writes its result, then release Ctrl. Nothing pasted.
    $before = $box.Text
    Invoke-TestHotkey $fixture $process.Id 'clipboard'
    [Windows.Forms.Clipboard]::SetText('clipboard-before-scenario')
    Wait-Ui -Milliseconds 80
    $seq = [NativeInput]::GetClipboardSequenceNumber()
    $offset = (Get-LogText).Length
    if ((Get-ForegroundPid) -ne $process.Id) { throw 'Panel lost foreground before clipboard scenario' }
    [NativeInput]::keybd_event([byte]13, 0, 0, [UIntPtr]::Zero)
    [NativeInput]::keybd_event([byte]13, 0, 2, [UIntPtr]::Zero)
    [NativeInput]::keybd_event([byte]17, 0, 0, [UIntPtr]::Zero)
    $ctrlHeld = $true
    $written = $false
    for ($i = 0; $i -lt 150; $i++) {
        if ([NativeInput]::GetClipboardSequenceNumber() -ne $seq) { $written = $true; break }
        Wait-Ui -Milliseconds 20
    }
    if (!$written) {
        [NativeInput]::keybd_event([byte]17, 0, 2, [UIntPtr]::Zero)
        $ctrlHeld = $false
        throw 'App did not stage the result in the clipboard while paste was guarded'
    }
    [Windows.Forms.Clipboard]::SetText('external clipboard change')
    [NativeInput]::keybd_event([byte]17, 0, 2, [UIntPtr]::Zero)
    $ctrlHeld = $false
    $newLog = Wait-LogMatch $offset 'Test state:' 5000
    if (!$newLog) { throw "Clipboard change was not rejected`n$(Get-LogText)" }
    if ($newLog -match 'Test replacement sent') { throw 'Changed clipboard was pasted into the source field' }
    Wait-Ui -Milliseconds 300
    if ($box.Text -cne $before) { throw 'Changed clipboard scenario modified the source field' }
    if (Test-AppVisible $process.Id) { Dismiss-Panel $process.Id 'clipboard' }
    Focus-TestWindow $fixture
    Write-Output 'PASS clipboard change cancellation'

    # 8) Closing the source window while the panel is open must not crash or paste.
    $closing = New-TestField 'CommaDock closing fixture' 'closing window text' $x $y $w $h
    Invoke-TestHotkey $closing $process.Id 'closing-window'
    Close-TestWindow $closing
    Wait-Ui -Milliseconds 500
    $process.Refresh()
    if ($process.HasExited) { throw 'CommaDock exited after the source window closed' }
    if (Test-AppVisible $process.Id) {
        if ((Get-ForegroundPid) -eq $process.Id) { Send-Guarded $process.Id @(27); [void](Wait-AppVisible $process.Id $false 3000) }
    }
    Focus-TestWindow $fixture
    Wait-Ui -Milliseconds 300
    if ($box.Text -cne $before) { throw 'Closing the source window modified another fixture' }
    Write-Output 'PASS closing source window'

    # 9) Every available monitor: popup placement and per-monitor DPI.
    foreach ($screen in $screens) {
        $bounds = $screen.WorkingArea
        $mw = [Math]::Min(480, [Math]::Max(220, $bounds.Width - 80))
        $mh = [Math]::Min(120, [Math]::Max(70, [int]($bounds.Height / 5)))
        $mx = $bounds.Left + [Math]::Min(180, [Math]::Max(30, [int]($bounds.Width / 4)))
        $my = $bounds.Top + [Math]::Min(140, [Math]::Max(30, [int]($bounds.Height / 4)))
        $monitor = New-TestField ("CommaDock monitor {0}" -f $screen.DeviceName) $raw $mx $my $mw $mh
        Invoke-TestHotkey $monitor $process.Id ("monitor " + $screen.DeviceName)
        $panel = Get-AppWindow $process.Id
        if (!$panel) { throw "Panel missing on monitor $($screen.DeviceName)" }
        $rect = $panel.Current.BoundingRectangle
        $tolerance = 40
        if ($rect.Left -lt ($bounds.Left - $tolerance) -or $rect.Top -lt ($bounds.Top - $tolerance) -or
            $rect.Right -gt ($bounds.Right + $tolerance) -or $rect.Bottom -gt ($bounds.Bottom + $tolerance)) {
            throw "Panel outside work area on monitor $($screen.DeviceName): $rect vs $bounds"
        }
        $panelDpi = [NativeInput]::GetDpiForWindow([IntPtr]$panel.Current.NativeWindowHandle)
        $point = New-Object NativePoint
        $point.X = [int]($bounds.Left + $bounds.Width / 2)
        $point.Y = [int]($bounds.Top + $bounds.Height / 2)
        $hmon = [NativeInput]::MonitorFromPoint($point, 2)
        $dpiX = [uint32]0
        $dpiY = [uint32]0
        $hr = [NativeInput]::GetDpiForMonitor($hmon, 0, [ref]$dpiX, [ref]$dpiY)
        if ($hr -ne 0 -or $dpiX -eq 0 -or $dpiY -eq 0) { throw "Could not read monitor DPI on $($screen.DeviceName)" }
        if ($panelDpi -ne $dpiX) { throw "Panel DPI $panelDpi differs from monitor DPI $dpiX on $($screen.DeviceName)" }
        Write-Output "PASS monitor $($screen.DeviceName) work=$($bounds.Width)x$($bounds.Height) dpi=$panelDpi panel=$($rect.Width)x$($rect.Height)"
        Dismiss-Panel $process.Id ("monitor " + $screen.DeviceName)
        Close-TestWindow $monitor
        Focus-TestWindow $fixture
    }

    Write-Output 'NATIVE_INPUT_OK'
} finally {
    if ($ctrlHeld) { [NativeInput]::keybd_event([byte]17, 0, 2, [UIntPtr]::Zero) }
    foreach ($form in @($forms)) { Close-TestWindow $form }
    try {
        if ([NativeInput]::GetClipboardSequenceNumber() -ne $clipboardSeq) {
            if ($clipboardBackup) { [Windows.Forms.Clipboard]::SetText($clipboardBackup) }
            else { [Windows.Forms.Clipboard]::Clear() }
        }
    } catch { Write-Warning "Clipboard restore failed: $_" }
    if ($process) {
        $process.Refresh()
        if (!$process.HasExited -and $process.Path -eq $app) { Stop-Process -Id $process.Id -Force -ErrorAction SilentlyContinue }
    }
    Wait-Ui -Milliseconds 250
    if (Test-Path -LiteralPath $runRoot) { Remove-Item -LiteralPath $runRoot -Recurse -Force -ErrorAction SilentlyContinue }
}
