param(
    [string]$Exe = "target\release\examples\radial-demo.exe",
    [string]$Scenarios = "idle@wheel,idle@fan,idle@orbit,wheelhover,wheelhud,fanhover,hover",
    [int]$Repeats = 3,
    [double]$From = 8,
    [double]$To = 18,
    [double]$Secs = 20,
    [switch]$NoBase,
    [string]$OutDir = ""
)
# Замер реального окна демо (docs/RADIAL-PERF.md §2.2): CPU процесса в % ВСЕХ ядер (как Диспетчер
# задач: ΔCPU / (Δt · ядер) · 100) в окне From..To секунд после запуска, память, дескрипторы, отчёт
# демо (RADIAL_DEMO_PERF_OUT: кадр, панели, интервал). Сценарий `idle@<вкладка>` — простой вкладки
# (`RADIAL_DEMO_TAB`; `orbit` — вкладка по умолчанию), кадры в окне считаются по отчёту `idle`.
# Остальные сценарии — парой «с панелью / без» (`RADIAL_DEMO_PERF_NOPANEL=1`), если не -NoBase.
# Прогоны чередуются, повтор — по кругу всех сценариев. Мышь не двигается, кроме парковки курсора в
# правый нижний угол экрана перед каждым запуском (курсор над окном даёт кадры от ввода ОС).
$ErrorActionPreference = "Stop"
$Root = (Resolve-Path (Join-Path $PSScriptRoot "..\..")).Path
if (-not [System.IO.Path]::IsPathRooted($Exe)) { $Exe = Join-Path $Root $Exe }
if (-not $OutDir) { $OutDir = Join-Path ([System.IO.Path]::GetTempPath()) "radial-perf" }
New-Item -ItemType Directory -Force $OutDir | Out-Null
Add-Type -AssemblyName System.Windows.Forms
Add-Type @"
using System;
using System.Runtime.InteropServices;
public static class PU { [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y); }
"@
$cores = [Environment]::ProcessorCount
$scr = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds
$runs = @()
foreach ($s in ($Scenarios -split ',')) {
    $s = $s.Trim(); if (-not $s) { continue }
    if ($s -like 'idle@*') { $runs += , @($s, $false) }
    else { $runs += , @($s, $false); if (-not $NoBase) { $runs += , @($s, $true) } }
}
Write-Output "ядер $cores; окно CPU $From..$To с; повторов $Repeats; отчёты в $OutDir"
for ($r = 1; $r -le $Repeats; $r++) {
    foreach ($run in $runs) {
        $name = $run[0]; $base = $run[1]
        [PU]::SetCursorPos($scr.Right - 1, $scr.Bottom - 1) | Out-Null
        $tag = ($name -replace '@', '_') + $(if ($base) { '_base' } else { '' }) + "_$r"
        $out = Join-Path $OutDir "$tag.txt"; Remove-Item $out -ErrorAction SilentlyContinue
        $psi = New-Object System.Diagnostics.ProcessStartInfo
        $psi.FileName = (Resolve-Path $Exe).Path; $psi.UseShellExecute = $false; $psi.WorkingDirectory = $Root
        $idle = $name -like 'idle@*'
        if ($idle) {
            $psi.EnvironmentVariables['RADIAL_DEMO_PERF'] = 'idle'
            $tab = $name.Substring(5)
            if ($tab -ne 'orbit') { $psi.EnvironmentVariables['RADIAL_DEMO_TAB'] = $tab }
        } else {
            $psi.EnvironmentVariables['RADIAL_DEMO_PERF'] = $name
            if ($base) { $psi.EnvironmentVariables['RADIAL_DEMO_PERF_NOPANEL'] = '1' }
        }
        $psi.EnvironmentVariables['RADIAL_DEMO_PERF_SECS'] = "$Secs"
        $psi.EnvironmentVariables['RADIAL_DEMO_PERF_OUT'] = $out
        $load = @(Get-Process cargo, rustc -ErrorAction SilentlyContinue).Count
        $p = [System.Diagnostics.Process]::Start($psi)
        $sw = [System.Diagnostics.Stopwatch]::StartNew()
        while ($sw.Elapsed.TotalSeconds -lt $From) { Start-Sleep -Milliseconds 50 }
        $p.Refresh(); $c0 = $p.TotalProcessorTime.TotalSeconds; $t0 = $sw.Elapsed.TotalSeconds
        $ws0 = $p.WorkingSet64; $pb0 = $p.PrivateMemorySize64; $h0 = $p.HandleCount
        while ($sw.Elapsed.TotalSeconds -lt $To) { Start-Sleep -Milliseconds 50 }
        $p.Refresh(); $c1 = $p.TotalProcessorTime.TotalSeconds; $t1 = $sw.Elapsed.TotalSeconds
        $ws1 = $p.WorkingSet64; $pb1 = $p.PrivateMemorySize64; $h1 = $p.HandleCount
        $cpu = ($c1 - $c0) / (($t1 - $t0) * $cores) * 100
        if ($idle) { Start-Sleep -Milliseconds 500; if (-not $p.HasExited) { $p.Kill() } }
        else { if (-not $p.WaitForExit([int](($Secs + 15) * 1000))) { $p.Kill() } }
        $rep = ''
        if (Test-Path $out) {
            $lines = Get-Content $out
            if ($idle) {
                $inwin = @($lines | Where-Object { $_ -match 't=([\d.]+)' -and [double]$Matches[1] -ge $From -and [double]$Matches[1] -le $To }).Count
                $rep = "кадров в окне $inwin, всего $(@($lines).Count)"
            } else { $rep = ($lines | Select-Object -Last 1) }
        }
        "{0,-22} cpu%={1:N3} ws={2:N1}->{3:N1}MB priv={4:N1}->{5:N1}MB handles={6}->{7} cargo/rustc={8} | {9}" -f `
            $tag, $cpu, ($ws0 / 1MB), ($ws1 / 1MB), ($pb0 / 1MB), ($pb1 / 1MB), $h0, $h1, $load, $rep
        Start-Sleep -Milliseconds 800
    }
}
