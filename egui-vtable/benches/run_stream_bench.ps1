# Только готовый release binary; этот runner не вызывает Cargo и не чистит target.
param([string]$Label='stream-final', [string[]]$Scenes=@(), [ValidateSet('table','tree')][string]$Domain='table')
$ErrorActionPreference='Stop'
$root=(Resolve-Path (Join-Path $PSScriptRoot '..\..')).Path
if($Label -notmatch '^[A-Za-z0-9_.-]+$'){throw 'Invalid output label'}
$binary=if($Domain -eq 'tree'){'tree-stream-bench'}else{'stream-bench'}
$exe=Join-Path $root ('target\quality-bench\release\'+$binary+'.exe')
$stem=Join-Path $root ('.git/vtable-vtree-'+$Label)
function Workers {
    @(Get-Process cargo,rustc,rustdoc,clippy-driver -ErrorAction SilentlyContinue | ForEach-Object {
        [PSCustomObject]@{pid=$_.Id;name=$_.ProcessName;cpu=$_.CPU}
    })
}
function SourceHashes {
    $hashes=@{}
    foreach($crate in @('egui-vtable','egui-vtree','egui-mods-core','egui-test-rig')) {
        Get-ChildItem (Join-Path $root ($crate+'/src')) -Recurse -File -Filter '*.rs' | ForEach-Object {
            $hashes[$_.FullName.Substring($root.Length+1)]=(Get-FileHash -LiteralPath $_.FullName -Algorithm SHA256).Hash
        }
    }
    foreach($file in @('Cargo.toml','Cargo.lock','rust-toolchain.toml','egui-vtable/Cargo.toml','egui-vtree/Cargo.toml','egui-mods-core/Cargo.toml','egui-test-rig/Cargo.toml','egui-vtable/benches/support/stream_bench.rs','egui-vtable/benches/support/tree_stream_bench.rs','egui-vtable/benches/setup_quality_bench.py','egui-vtable/benches/run_stream_bench.ps1','egui-vtable/benches/quality-bench.lock','.git/vtable-vtree-bench/stream_bench.rs','.git/vtable-vtree-bench/tree_stream_bench.rs','.git/vtable-vtree-bench/Cargo.toml','.git/vtable-vtree-bench/Cargo.lock')) {
        $hashes[$file]=(Get-FileHash -LiteralPath (Join-Path $root $file) -Algorithm SHA256).Hash
    }
    return $hashes
}
function CpuSnapshot {
    $map=@{}
    Get-Process | ForEach-Object {try {$map[$_.Id]=[PSCustomObject]@{name=$_.ProcessName;cpu=$_.CPU;started=$_.StartTime.Ticks}}catch{}}
    return $map
}
function ValidateRows($rows,$expected) {
    if($rows.Count -ne $expected.Count*8*2*20){return $false}
    if(@($rows | Where-Object {$_.scene -notin $expected}).Count){return $false}
    foreach($scene in $expected) {
        foreach($rep in 0..7) {
            foreach($arm in @('baseline','candidate')) {
                $group=@($rows | Where-Object {$_.scene -eq $scene -and [int]$_.rep -eq $rep -and $_.arm -eq $arm})
                if($group.Count -ne 20){return $false}
                $order=if(($rep%2 -eq 0) -eq ($arm -eq 'baseline')){0}else{1}
                foreach($kind in @('cpu','allocation')) {
                    $count=if($kind -eq 'cpu'){16}else{4}
                    $part=@($group | Where-Object kind -eq $kind)
                    if($part.Count -ne $count){return $false}
                    foreach($frame in 0..($count-1)) {
                        $one=@($part | Where-Object {[int]$_.frame -eq $frame})
                        if($one.Count -ne 1 -or [int]$one[0].order -ne $order){return $false}
                        $row=$one[0]
                        $ns=[double]::Parse($row.ns,[Globalization.CultureInfo]::InvariantCulture)
                        $calls=[double]::Parse($row.alloc_calls,[Globalization.CultureInfo]::InvariantCulture)
                        $bytes=[double]::Parse($row.requested_bytes,[Globalization.CultureInfo]::InvariantCulture)
                        if(-not [double]::IsFinite($ns) -or -not [double]::IsFinite($calls) -or -not [double]::IsFinite($bytes)){return $false}
                        if($kind -eq 'cpu') {if($ns -le 0 -or $calls -ne 0 -or $bytes -ne 0){return $false}}
                        elseif($ns -ne 0 -or $calls -lt 0 -or $bytes -lt 0){return $false}
                    }
                }
            }
        }
    }
    return $true
}
function Quantile($values,[double]$q) {
    $sorted=@($values | Sort-Object)
    return $sorted[[Math]::Max(0,[int][Math]::Ceiling($q*$sorted.Count)-1)]
}
$initialHashes=SourceHashes
if($initialHashes['egui-vtable/benches/support/stream_bench.rs'] -ne $initialHashes['.git/vtable-vtree-bench/stream_bench.rs']){throw 'Run setup: copied stream harness differs'}
if($initialHashes['egui-vtable/benches/support/tree_stream_bench.rs'] -ne $initialHashes['.git/vtable-vtree-bench/tree_stream_bench.rs']){throw 'Run setup: copied tree harness differs'}
$exeHash=(Get-FileHash -LiteralPath $exe -Algorithm SHA256).Hash
$pre=Workers
if($pre.Count){$pre|ConvertTo-Json|Set-Content ($stem+'-busy.json'); Write-Output 'PRECHECK_BUSY'; exit 2}
$inventory=@(& $exe --list)
$inventoryCount=if($Domain -eq 'tree'){4}else{19}
if($LASTEXITCODE -ne 0 -or $inventory.Count -ne $inventoryCount -or @($inventory|Sort-Object -Unique).Count -ne $inventoryCount){throw 'Invalid scene inventory'}
if($Scenes.Count) {
    foreach($scene in $Scenes){if($scene -notin $inventory){throw "Unknown exact scene: $scene"}}
    $expected=@($Scenes|Sort-Object -Unique)
}else{$expected=$inventory}
$stages=@()
foreach($control in @($true,$false)) {
    $mode=if($control){'control'}else{'paired'}
    $arguments=@($expected | ForEach-Object {'--scene='+$_})
    if($control){$arguments=@('--control')+$arguments}
    $before=CpuSnapshot
    $stagePre=Workers
    $watch=[Diagnostics.Stopwatch]::StartNew()
    $seen=@{}
    foreach($worker in $stagePre){$seen[$worker.pid]=$worker}
    $proc=Start-Process -FilePath $exe -ArgumentList $arguments -WindowStyle Hidden -PassThru -RedirectStandardOutput ($stem+'-'+$mode+'.csv') -RedirectStandardError ($stem+'-'+$mode+'.stderr')
    $maxWorkingSet=0L
    while(-not $proc.WaitForExit(250)) {
        foreach($worker in (Workers)){$seen[$worker.pid]=$worker}
        try {$proc.Refresh();$maxWorkingSet=[Math]::Max($maxWorkingSet,$proc.WorkingSet64)}catch{}
    }
    foreach($worker in (Workers)){$seen[$worker.pid]=$worker}
    $watch.Stop()
    $rows=@(Import-Csv ($stem+'-'+$mode+'.csv'))
    $rowsValid=ValidateRows $rows $expected
    $load=@(Get-Process | ForEach-Object {try {
        if($before.ContainsKey($_.Id) -and $before[$_.Id].started -eq $_.StartTime.Ticks) {
            [PSCustomObject]@{name=$_.ProcessName;machine_percent=100*($_.CPU-$before[$_.Id].cpu)/$watch.Elapsed.TotalSeconds/[Environment]::ProcessorCount}
        }
    }catch{}}|Sort-Object machine_percent -Descending|Select-Object -First 12)
    $stages += [PSCustomObject]@{mode=$mode;exit=$proc.ExitCode;rows_valid=$rowsValid;seconds=$watch.Elapsed.TotalSeconds;workers=@($seen.Values);observed_peak_working_set_bytes=$maxWorkingSet;competing_load=$load}
    if($proc.ExitCode -ne 0 -or -not $rowsValid -or $seen.Count){break}
    $summary=foreach($scene in $expected) {
        foreach($arm in @('baseline','candidate')) {
            $cpu=@($rows|Where-Object {$_.scene -eq $scene -and $_.arm -eq $arm -and $_.kind -eq 'cpu'}|ForEach-Object {[double]$_.ns})
            $alloc=@($rows|Where-Object {$_.scene -eq $scene -and $_.arm -eq $arm -and $_.kind -eq 'allocation'})
            [PSCustomObject]@{scene=$scene;arm=$arm;cpu_frames=$cpu.Count;p50_ns=(Quantile $cpu .50);p95_ns=(Quantile $cpu .95);p99_ns=(Quantile $cpu .99);allocation_frames=$alloc.Count;mean_alloc_calls=($alloc|Measure-Object alloc_calls -Average).Average;mean_requested_bytes=($alloc|Measure-Object requested_bytes -Average).Average}
        }
    }
    $summary|Export-Csv ($stem+'-'+$mode+'-summary.csv') -NoTypeInformation
}
$finalHashes=SourceHashes
$sourceStable=$finalHashes.Count -eq $initialHashes.Count
foreach($key in $initialHashes.Keys){$sourceStable=$sourceStable -and $initialHashes[$key] -eq $finalHashes[$key]}
$exeStable=$exeHash -eq (Get-FileHash -LiteralPath $exe -Algorithm SHA256).Hash
$valid=$sourceStable -and $exeStable -and $stages.Count -eq 2 -and @($stages|Where-Object {$_.exit -ne 0 -or -not $_.rows_valid -or $_.workers.Count}).Count -eq 0
[PSCustomObject]@{valid=$valid;domain=$Domain;scenes=$expected;preflight=$pre;stages=$stages;logical_processors=[Environment]::ProcessorCount;exe_sha256=$exeHash;exe_stable=$exeStable;source_stable=$sourceStable;source_initial_sha256=$initialHashes;source_final_sha256=$finalHashes;repetitions=8;cpu_frames_per_arm=16;allocation_frames_per_arm=4;quantile='nearest-rank individual frame observations, pooled across repetitions';scope='whole-frame generation, admission/drain, FIFO eviction or materialize/remap, state/index, Rig.frame and output destruction; excludes seed/warm/oracles/GPU/tessellation/native input';allocation='gross requested alloc/alloc_zeroed/realloc bytes, NOT retained heap';working_set='250ms sampled Windows process working set, NOT retained Rust heap; includes fixture/oracle phases';observer='250ms all-host cargo/rustc/rustdoc/clippy inventory plus pre/post; finite sampling cannot exclude all transient competing work';offered_work='batch sizes per synthetic tick; no real-time scheduler or achieved rows/s assertion'}|ConvertTo-Json -Depth 8|Set-Content ($stem+'-metadata.json') -Encoding utf8
Write-Output ('VALID='+$valid)
if(-not $valid){exit 3}
