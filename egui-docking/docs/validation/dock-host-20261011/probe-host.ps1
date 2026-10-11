param([string]$Scenario = 'idle', [switch]$Warp, [switch]$Minimized, [switch]$Background,
    [string]$ExecutablePath = '', [string]$LabelPrefix = '', [string]$OutputDirectory = '')
$ErrorActionPreference = 'Stop'
$root = (Resolve-Path (Join-Path $PSScriptRoot '../../../..')).Path
$exe = Join-Path $root 'target/release/examples/demo.exe'
if ($ExecutablePath) { $exe = (Resolve-Path -LiteralPath $ExecutablePath).Path }
if (-not $OutputDirectory) { $OutputDirectory = $PSScriptRoot }
if (-not (Test-Path -LiteralPath $OutputDirectory)) { New-Item -ItemType Directory -Path $OutputDirectory | Out-Null }
$label = "$Scenario-$(if ($Warp) {'warp'} else {'dx12'})-$(if ($Minimized) {'hidden'} else {if ($Background) {'background'} else {'visible'}})"
$label = "$LabelPrefix$label"
$out = Join-Path $OutputDirectory "$label.stdout.txt"
$err = Join-Path $OutputDirectory "$label.stderr.txt"
$oldWarp = $env:EGUI_HOST_FORCE_WARP
try {
    if ($Warp) { $env:EGUI_HOST_FORCE_WARP = '1' } else { Remove-Item Env:EGUI_HOST_FORCE_WARP -ErrorAction SilentlyContinue }
    $probeArgs = @('--scenario', $Scenario, '--seconds', '10', '--no-panel')
    if ($Minimized) { $probeArgs += @('--minimize-after', '2', '--restore-after', '8') }
    $probe = Start-Process -FilePath $exe -ArgumentList $probeArgs -WindowStyle Hidden -RedirectStandardOutput $out -RedirectStandardError $err -PassThru
    # Ожидание readiness только в QA-скрипте, не в событийном цикле продукта.
    $readyWatch = [Diagnostics.Stopwatch]::StartNew()
    while (-not ((Get-Content $out -ErrorAction SilentlyContinue) -match '^DEMO ')) {
        if ($readyWatch.Elapsed.TotalSeconds -gt 30 -or $probe.HasExited) { throw 'Хост не сообщил readiness' }
        Start-Sleep -Milliseconds 100
    }
    if ($Background) {
        Start-Sleep -Seconds 1
        $focusProbe = Start-Process -FilePath (Join-Path $root 'target/release/examples/fixed_splitter.exe') -ArgumentList '--seconds','12' -WindowStyle Hidden -PassThru
    }
    Start-Sleep -Seconds 3
    $probe.Refresh()
    $cpuStart = $probe.TotalProcessorTime.TotalSeconds
    $watch = [Diagnostics.Stopwatch]::StartNew()
    Start-Sleep -Seconds 4
    $probe.Refresh()
    $cpuDelta = $probe.TotalProcessorTime.TotalSeconds - $cpuStart
    $sampleSeconds = $watch.Elapsed.TotalSeconds
    $logicalProcessors = (Get-CimInstance Win32_ComputerSystem).NumberOfLogicalProcessors
    $cpuAll = 100.0 * $cpuDelta / $sampleSeconds / $logicalProcessors
    if (-not $probe.WaitForExit(30000)) { throw 'Хост не завершился за 30 секунд' }
    $probe.Refresh()
    if ($probe.ExitCode -ne 0) { throw "Код выхода хоста: $($probe.ExitCode)" }
    if ($Background -and -not $focusProbe.WaitForExit(15000)) { throw 'Окно переноса фокуса не завершилось' }
    $record = [pscustomobject]@{ scenario=$Scenario; backend=$(if ($Warp) {'warp'} else {'dx12'}); window=$(if ($Minimized) {'hidden'} else {if ($Background) {'background'} else {'visible'}}); sample_seconds=([Math]::Round($sampleSeconds,3)).ToString([Globalization.CultureInfo]::InvariantCulture); cpu_seconds=([Math]::Round($cpuDelta,6)).ToString([Globalization.CultureInfo]::InvariantCulture); logical_processors=$logicalProcessors; cpu_percent_all=([Math]::Round($cpuAll,4)).ToString([Globalization.CultureInfo]::InvariantCulture); exit_code=$probe.ExitCode }
    $record | Export-Csv -Path (Join-Path $OutputDirectory 'native-cpu.csv') -NoTypeInformation -Append -Encoding utf8
    $record | Format-List
    Get-Content $out | Select-String '^GPU|^STATS'
} finally {
    if ($null -eq $oldWarp) { Remove-Item Env:EGUI_HOST_FORCE_WARP -ErrorAction SilentlyContinue } else { $env:EGUI_HOST_FORCE_WARP = $oldWarp }
}
