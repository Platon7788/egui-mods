# Отдельный сценарий: контроль baseline/baseline и baseline/current с одинаковым наблюдателем.
# CPU процентов — доля ВСЕХ логических процессоров, не одного ядра.
param([Parameter(Mandatory=$true)][string]$Filter,[Parameter(Mandatory=$true)][string]$Label,[string]$Phase='canonical',[ValidateSet('window-bench','window-bench-guard-vs-final')][string]$ExecutableName='window-bench')
$ErrorActionPreference='Stop'
$root=(Resolve-Path (Join-Path $PSScriptRoot '..\..')).Path
$exe=Join-Path $root ('target\window-bench\release\'+$ExecutableName+'.exe')
$stem=Join-Path $root ('.git/window-bench-'+$Phase+'-'+$Label)
function Snapshot {
    $map=@{}
    Get-Process | ForEach-Object { try { $map[$_.Id]=[PSCustomObject]@{name=$_.ProcessName;cpu=$_.CPU} } catch {} }
    return $map
}
function CpuDelta($before,$seconds) {
    @(Get-Process | ForEach-Object { try { if($before.ContainsKey($_.Id)) { [PSCustomObject]@{pid=$_.Id;name=$_.ProcessName;machine_percent=[Math]::Round(100*($_.CPU-$before[$_.Id].cpu)/$seconds/[Environment]::ProcessorCount,3)} } } catch {} } | Sort-Object machine_percent -Descending | Select-Object -First 12)
}
function Workers {
    @(Get-Process -Name cargo,rustc -ErrorAction SilentlyContinue | ForEach-Object {
        $birthUtc=$null
        try {$birthUtc=$_.StartTime.ToUniversalTime().ToString('o')}catch{}
        [PSCustomObject]@{pid=$_.Id;name=$_.ProcessName;cpu=$_.CPU;start_utc=$birthUtc}
    })
}
function ValidateRows([string]$csvPath) {
    $wantedScene=if($Filter.StartsWith('primitive:')){$Filter.Substring('primitive:'.Length)}else{$Filter}
    $summaryRows=@()
    $rawRows=@()
    foreach($line in (Get-Content -LiteralPath $csvPath)) {
        $parts=$line.Split(',')
        if($parts[0] -eq 'summary' -and $parts.Length -ge 10) {
            $summaryRows += [PSCustomObject]@{scene=$parts[2];arm=$parts[3]}
        }
        if($parts[0] -eq 'raw' -and $parts.Length -ge 9) {
            $rawRows += [PSCustomObject]@{scene=$parts[1];rep=$parts[2];old_ns=$parts[3];current_ns=$parts[4]}
        }
    }
    # Exit 0 и один config header не доказывают, что фильтр выбрал сценарий.
    if($summaryRows.Count -ne 2 -or $rawRows.Count -ne 10){return $false}
    if(@($summaryRows|Where-Object{$_.scene -ne $wantedScene}).Count -or @($rawRows|Where-Object{$_.scene -ne $wantedScene}).Count){return $false}
    foreach($arm in @('old','current')){if(@($summaryRows|Where-Object{$_.arm -eq $arm}).Count -ne 1){return $false}}
    if((@($rawRows.rep|Sort-Object -Unique) -join ',') -ne '0,1,2,3,4,5,6,7,8,9'){return $false}
    foreach($row in $rawRows) {
        foreach($value in @($row.old_ns,$row.current_ns)) {
            $number=0.0
            if(-not [double]::TryParse($value,[Globalization.NumberStyles]::Float,[Globalization.CultureInfo]::InvariantCulture,[ref]$number) -or -not [double]::IsFinite($number) -or $number -le 0){return $false}
        }
    }
    return $true
}
$before=Snapshot
$preStart=Get-Date
Start-Sleep -Seconds 2
$pre=[PSCustomObject]@{utc=(Get-Date).ToUniversalTime().ToString('o');load=(CpuDelta $before ((Get-Date)-$preStart).TotalSeconds);workers=(Workers)}
if(@($pre.workers|Where-Object {$_.name -eq 'rustc'}).Count) { $pre|ConvertTo-Json -Depth 6|Set-Content ($stem+'-preflight-busy.json') -Encoding utf8; Write-Output 'PRECHECK_BUSY'; exit 2 }
$stages=@()
foreach($control in @($true,$false)) {
    $mode=if($control){'control'}else{'paired'}
    $benchmarkArgs=@('--filter',$Filter)
    if($control){$benchmarkArgs+= '--old-old'}
    $loadBefore=Snapshot
    $stageStart=Get-Date
    $seen=@{}
    $proc=Start-Process -FilePath $exe -ArgumentList $benchmarkArgs -WindowStyle Hidden -PassThru -RedirectStandardOutput ($stem+'-'+$mode+'.csv') -RedirectStandardError ($stem+'-'+$mode+'.stderr')
    $procStartUtc=$proc.StartTime.ToUniversalTime().ToString('o')
    while(-not $proc.WaitForExit(250)) {
        foreach($worker in (Workers)) { $seen[$worker.pid]=$worker }
    }
    $seconds=((Get-Date)-$stageStart).TotalSeconds
    $rowsValid=ValidateRows ($stem+'-'+$mode+'.csv')
    $stages += [PSCustomObject]@{mode=$mode;exit=$proc.ExitCode;expected_rows_valid=$rowsValid;start_utc=$procStartUtc;exit_utc=$proc.ExitTime.ToUniversalTime().ToString('o');seconds=$seconds;workers=@($seen.Values);load=(CpuDelta $loadBefore $seconds);csv=($stem+'-'+$mode+'.csv')}
    if($proc.ExitCode -ne 0 -or -not $rowsValid -or @($seen.Values|Where-Object {$_.name -eq 'rustc'}).Count) { break }
}
$postBefore=Snapshot
$postStart=Get-Date
Start-Sleep -Seconds 2
$post=[PSCustomObject]@{utc=(Get-Date).ToUniversalTime().ToString('o');load=(CpuDelta $postBefore ((Get-Date)-$postStart).TotalSeconds);workers=(Workers)}
# Новые post-only compiler процессы не могут изменить уже завершённые измерения.
# Неизвестный birth time или рождение до/во время последнего arm — консервативный отказ.
$lastExit=[DateTimeOffset]::Parse($stages[-1].exit_utc)
$postOverlap=@($post.workers|Where-Object{$_.name -eq 'rustc' -and (-not $_.start_utc -or [DateTimeOffset]::Parse($_.start_utc) -le $lastExit)})
$postAfter=@($post.workers|Where-Object{$_.name -eq 'rustc' -and $_.start_utc -and [DateTimeOffset]::Parse($_.start_utc) -gt $lastExit})
$valid=$stages.Count -eq 2 -and @($stages|Where-Object {$_.exit -ne 0 -or -not $_.expected_rows_valid}).Count -eq 0 -and @($stages|ForEach-Object{$_.workers}|Where-Object{$_.name -eq 'rustc'}).Count -eq 0 -and @($postOverlap).Count -eq 0
$record=[PSCustomObject]@{phase=$Phase;filter=$Filter;executable_name=$ExecutableName;comparison=$(if($ExecutableName -eq 'window-bench-guard-vs-final'){'correct_guarded_intermediate_to_corrected_final'}else{'baseline92b6f49_to_current'});logical_processors=[Environment]::ProcessorCount;preflight=$pre;stages=$stages;postflight=$post;post_compilers_born_after_arms=$postAfter.Count;quiet_policy='no preflight or observed-stage Rustc; post-only birth strictly after final arm exit is informational; unknown birth rejects';valid_without_observed_compilation=$valid;exe_sha256=(Get-FileHash $exe -Algorithm SHA256).Hash;harness_sha256=(Get-FileHash (Join-Path $root 'egui-window/benches/support/window_bench.rs') -Algorithm SHA256).Hash;current_hashes=(Get-Content (Join-Path $root '.git/window-current-probe/current.json') -Raw|ConvertFrom-Json);frames=200;warm=200;reps=10;observer='external PowerShell 250ms rustc/cargo inventory; pre/post 2s CPU and full-stage CPU deltas normalized across ALL logical processors; finite sampling cannot prove absence of every transient workload'}
$record|ConvertTo-Json -Depth 8|Set-Content ($stem+'-metadata.json') -Encoding utf8
Write-Output ('VALID='+$valid+' FILTER='+$Filter)
$stages | Select-Object mode,exit,seconds | Format-Table
if(-not $valid){exit 3}
