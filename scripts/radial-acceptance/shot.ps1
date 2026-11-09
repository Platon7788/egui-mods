param(
    [string]$Exe = "target\release\examples\radial-demo.exe",
    [string]$Env = "",
    [string]$Actions = "",
    [int]$W = 1280,
    [int]$Height = 820,
    [int]$Boot = 2500
)
# Запуск демо, сценарий ввода (координаты — клиентские пиксели окна), съёмка клиентской области.
# Действия через ';': m:x,y  M:x,y,steps(плавно от текущей)  d:l|r|m  u:l|r|m  c:x,y(левый клик)
#   r:x,y(правый клик)  a:x,y(клик и проверка фокуса)  f(окно вперёд)  k:VK(hex/dec, нажать-отпустить)
#   kd:VK  ku:VK  w:ms  s:path(снимок PNG)  sz:w,h(размер клиентской области)
#   blur(окно демо теряет фокус: на передний план выходит вспомогательная форма этого процесса;
#   кнопки мыши не трогаются — так проверяется потеря фокуса посреди жеста)
# ВНИМАНИЕ: двигает настоящую мышь и шлёт настоящие клавиши. Стражи: точка вне окна демо или окно
# не в фокусе — ввод останавливается с ошибкой; зажатые кнопки отпускаются, демо закрывается в finally.
# Пути: -Exe (по умолчанию release-демо) — от корня репозитория, если не абсолютный; s:path — от
# текущей папки PowerShell, если не абсолютный.
$ErrorActionPreference = "Stop"
$Root = (Resolve-Path (Join-Path $PSScriptRoot "..\..")).Path
if (-not [System.IO.Path]::IsPathRooted($Exe)) { $Exe = Join-Path $Root $Exe }
Add-Type -AssemblyName System.Drawing
Add-Type @"
using System;
using System.Runtime.InteropServices;
public static class U {
  [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
  [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
  [DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr h, int c);
  [DllImport("user32.dll")] public static extern bool MoveWindow(IntPtr h, int x, int y, int w, int hh, bool r);
  [DllImport("user32.dll")] public static extern bool GetClientRect(IntPtr h, out RECT r);
  [DllImport("user32.dll")] public static extern bool ClientToScreen(IntPtr h, ref POINT p);
  [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
  [DllImport("user32.dll")] public static extern bool GetCursorPos(out POINT p);
  [DllImport("user32.dll")] public static extern void mouse_event(uint f, int dx, int dy, int d, IntPtr e);
  [DllImport("user32.dll")] public static extern void keybd_event(byte vk, byte sc, uint f, IntPtr e);
  [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
  [DllImport("user32.dll")] public static extern uint GetDpiForWindow(IntPtr h);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern IntPtr FindWindow(string c, string n);
  [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
  [DllImport("user32.dll")] public static extern bool AttachThreadInput(uint a, uint b, bool f);
  [DllImport("kernel32.dll")] public static extern uint GetCurrentThreadId();
  [DllImport("user32.dll")] public static extern bool BringWindowToTop(IntPtr h);
  [DllImport("user32.dll")] public static extern bool PrintWindow(IntPtr h, IntPtr dc, uint f);
  public static void Front(IntPtr h) {
    uint pid; IntPtr fg = GetForegroundWindow();
    uint a = GetWindowThreadProcessId(fg, out pid), me = GetCurrentThreadId();
    AttachThreadInput(me, a, true); BringWindowToTop(h); ShowWindow(h, 9); SetForegroundWindow(h); AttachThreadInput(me, a, false);
  }
  [DllImport("user32.dll")] public static extern bool SetWindowPos(IntPtr h, IntPtr a, int x, int y, int w, int hh, uint f);
  [DllImport("user32.dll")] public static extern IntPtr WindowFromPoint(POINT p);
  [DllImport("user32.dll")] public static extern IntPtr GetAncestor(IntPtr h, uint f);
  [StructLayout(LayoutKind.Sequential)] public struct RECT { public int L, T, R, B; }
  [StructLayout(LayoutKind.Sequential)] public struct POINT { public int X, Y; }
}
"@
[U]::SetProcessDPIAware() | Out-Null

$psi = New-Object System.Diagnostics.ProcessStartInfo
$psi.FileName = (Resolve-Path $Exe).Path
$psi.UseShellExecute = $false
$psi.WorkingDirectory = $Root
foreach ($kv in ($Env -split ';')) {
    if ($kv -match '^\s*([^=]+)=(.*)$') { $psi.EnvironmentVariables[$Matches[1].Trim()] = $Matches[2] }
}
$p = [System.Diagnostics.Process]::Start($psi)
$hwnd = [IntPtr]::Zero
for ($i = 0; $i -lt 100 -and $hwnd -eq [IntPtr]::Zero; $i++) {
    Start-Sleep -Milliseconds 100; $hwnd = [U]::FindWindow([NullString]::Value, "egui-radial demo")
}
if ($hwnd -eq [IntPtr]::Zero) { Write-Error "окно не появилось"; exit 2 }
function Fit([int]$cw, [int]$ch) {
    # Размер окна так, чтобы клиентская область была cw x ch.
    [U]::MoveWindow($hwnd, 40, 40, $cw, $ch, $true) | Out-Null
    Start-Sleep -Milliseconds 150
    $r = New-Object U+RECT; [U]::GetClientRect($hwnd, [ref]$r) | Out-Null
    $dw = $cw - ($r.R - $r.L); $dh = $ch - ($r.B - $r.T)
    [U]::MoveWindow($hwnd, 40, 40, $cw + $dw, $ch + $dh, $true) | Out-Null
}
Fit $W $Height
[U]::ShowWindow($hwnd, 9) | Out-Null
[U]::SetWindowPos($hwnd, [IntPtr](-1), 0, 0, 0, 0, 0x0013) | Out-Null
[U]::Front($hwnd)
Start-Sleep -Milliseconds $Boot
[U]::Front($hwnd)
function Org { $pt = New-Object U+POINT; [U]::ClientToScreen($hwnd, [ref]$pt) | Out-Null; $pt }
function MoveTo([int]$x, [int]$y) {
    $o = Org; $q = New-Object U+POINT; $q.X = $o.X + $x; $q.Y = $o.Y + $y
    $top = [U]::GetAncestor([U]::WindowFromPoint($q), 2)
    if ($top -ne $hwnd) { throw "точка $x,$y не над окном демо (над $top) — ввод остановлен" }
    [U]::SetCursorPos($q.X, $q.Y) | Out-Null
}
function KeyGuard { if ([U]::GetForegroundWindow() -ne $hwnd) { throw "окно демо не в фокусе — клавиши не шлются" } }
function Btn([string]$b, [bool]$down) {
    $f = switch ($b) { 'l' { if ($down) { 2 } else { 4 } } 'r' { if ($down) { 8 } else { 16 } } 'm' { if ($down) { 32 } else { 64 } } }
    [U]::mouse_event($f, 0, 0, 0, [IntPtr]::Zero)
}
function Vk([string]$s) { if ($s -match '^0x') { [Convert]::ToInt32($s.Substring(2), 16) } else { [int]$s } }
function Shot([string]$path) {
    # .NET пишет относительный путь от своей текущей папки, а не от папки PowerShell.
    if (-not [System.IO.Path]::IsPathRooted($path)) { $path = Join-Path (Get-Location).Path $path }
    $r = New-Object U+RECT; [U]::GetClientRect($hwnd, [ref]$r) | Out-Null
    $o = Org; $w = $r.R - $r.L; $hh = $r.B - $r.T
    $bmp = New-Object System.Drawing.Bitmap $w, $hh
    $g = [System.Drawing.Graphics]::FromImage($bmp)
    $g.CopyFromScreen($o.X, $o.Y, 0, 0, (New-Object System.Drawing.Size $w, $hh))
    $g.Dispose(); $bmp.Save($path, [System.Drawing.Imaging.ImageFormat]::Png); $bmp.Dispose()
    Write-Output "shot $path ${w}x$hh org=$($o.X),$($o.Y)"
}
$held = @{}
$other = $null
try {
    foreach ($a in ($Actions -split ';')) {
        $a = $a.Trim(); if (-not $a) { continue }
        # Действие без аргумента (`f`, `blur`) — без двоеточия.
        $i = $a.IndexOf(':'); if ($i -lt 0) { $op = $a; $arg = '' } else { $op = $a.Substring(0, $i); $arg = $a.Substring($i + 1) }
        switch ($op) {
            'm' { $v = $arg -split ','; MoveTo $v[0] $v[1]; Start-Sleep -Milliseconds 30 }
            'M' {
                $v = $arg -split ','; $o = Org; $c = New-Object U+POINT; [U]::GetCursorPos([ref]$c) | Out-Null
                $x0 = $c.X - $o.X; $y0 = $c.Y - $o.Y; $n = [int]$v[2]
                for ($k = 1; $k -le $n; $k++) { MoveTo ($x0 + ($v[0] - $x0) * $k / $n) ($y0 + ($v[1] - $y0) * $k / $n); Start-Sleep -Milliseconds 16 }
            }
            'd' { $held[$arg] = 1; Btn $arg $true; Start-Sleep -Milliseconds 40 }
            'u' { $held.Remove($arg); Btn $arg $false; Start-Sleep -Milliseconds 40 }
            'c' { $v = $arg -split ','; MoveTo $v[0] $v[1]; Start-Sleep -Milliseconds 60; Btn 'l' $true; Start-Sleep -Milliseconds 50; Btn 'l' $false; Start-Sleep -Milliseconds 60 }
            'r' { $v = $arg -split ','; MoveTo $v[0] $v[1]; Start-Sleep -Milliseconds 60; Btn 'r' $true; Start-Sleep -Milliseconds 50; Btn 'r' $false; Start-Sleep -Milliseconds 60 }
            'k' { KeyGuard; $vk = Vk $arg; [U]::keybd_event($vk, 0, 0, [IntPtr]::Zero); Start-Sleep -Milliseconds 40; [U]::keybd_event($vk, 0, 2, [IntPtr]::Zero); Start-Sleep -Milliseconds 60 }
            'kd' { KeyGuard; [U]::keybd_event((Vk $arg), 0, 0, [IntPtr]::Zero); Start-Sleep -Milliseconds 40 }
            'ku' { [U]::keybd_event((Vk $arg), 0, 2, [IntPtr]::Zero); Start-Sleep -Milliseconds 40 }
            'w' { Start-Sleep -Milliseconds ([int]$arg) }
            's' { Shot $arg }
            'sz' { $v = $arg -split ','; Fit $v[0] $v[1]; Start-Sleep -Milliseconds 400 }
            'a' { $v = $arg -split ','; MoveTo $v[0] $v[1]; Start-Sleep -Milliseconds 60; Btn 'l' $true; Start-Sleep -Milliseconds 50; Btn 'l' $false; Start-Sleep -Milliseconds 200; KeyGuard }
            'f' { [U]::Front($hwnd); Start-Sleep -Milliseconds 100 }
            'blur' {
                # Своё окно (форма WinForms этого процесса) — вперёд через AttachThreadInput: демо
                # получает WM_KILLFOCUS / WindowFocused(false), пока кнопка мыши ещё зажата.
                if (-not $other) {
                    Add-Type -AssemblyName System.Windows.Forms
                    $other = New-Object System.Windows.Forms.Form
                    $other.Text = "radial-acceptance blur"; $other.StartPosition = 'Manual'
                    $other.Location = New-Object System.Drawing.Point 0, 0; $other.Size = New-Object System.Drawing.Size 240, 120
                    $other.Show(); [System.Windows.Forms.Application]::DoEvents()
                }
                $oh = $other.Handle
                [U]::Front($oh); [System.Windows.Forms.Application]::DoEvents(); Start-Sleep -Milliseconds 150
                $fg = [U]::GetForegroundWindow()
                Write-Output "blur fg=$fg demo=$hwnd other=$oh lost=$($fg -ne $hwnd)"
            }
            default { Write-Error "неизвестное действие $op" }
        }
    }
} finally {
    foreach ($b in @($held.Keys)) { Btn $b $false }
    if (-not $p.HasExited) { $p.Kill() }
    if ($other) { $other.Close(); $other.Dispose() }
}






