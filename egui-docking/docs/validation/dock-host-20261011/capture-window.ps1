param([int]$ProcessId, [string]$OutputPath)
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Drawing
Add-Type @"
using System;
using System.Runtime.InteropServices;
public static class NativeCapture {
    [StructLayout(LayoutKind.Sequential)] public struct RECT { public int Left,Top,Right,Bottom; }
    [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr hwnd, out RECT rect);
    [DllImport("user32.dll")] public static extern bool PrintWindow(IntPtr hwnd, IntPtr dc, uint flags);
    [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
}
"@
[NativeCapture]::SetProcessDPIAware() | Out-Null
$probe = Get-Process -Id $ProcessId
$probe.Refresh()
$hwnd = $probe.MainWindowHandle
if ($hwnd -eq [IntPtr]::Zero) { throw 'Окно не найдено' }
$bounds = New-Object NativeCapture+RECT
if (-not [NativeCapture]::GetWindowRect($hwnd, [ref]$bounds)) { throw 'GetWindowRect failed' }
$bitmap = New-Object System.Drawing.Bitmap(($bounds.Right-$bounds.Left), ($bounds.Bottom-$bounds.Top))
$graphics = [System.Drawing.Graphics]::FromImage($bitmap)
$dc = $graphics.GetHdc()
try {
    if (-not [NativeCapture]::PrintWindow($hwnd, $dc, 2)) { throw 'PrintWindow failed' }
} finally { $graphics.ReleaseHdc($dc); $graphics.Dispose() }
try { $bitmap.Save($OutputPath, [System.Drawing.Imaging.ImageFormat]::Png) } finally { $bitmap.Dispose() }
