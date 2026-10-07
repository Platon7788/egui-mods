# Измерения с одинаковым внешним наблюдателем и контрольным baseline/baseline.
param([string]$Label='final',[string]$Scene='all')
$ErrorActionPreference='Stop'
if($Label -notmatch '^[A-Za-z0-9_.-]+$'){throw 'Invalid label'}
$root=(Resolve-Path (Join-Path $PSScriptRoot '..\..')).Path
$exe=Join-Path $root 'target\quality-bench\release\vtable-vtree-bench.exe'
if($Scene -notmatch '^[A-Za-z0-9_-]+$'){throw 'Invalid scene'}
$inventory=@(& $exe --list)
if($LASTEXITCODE -ne 0 -or $inventory.Count -ne 12){throw 'Scene inventory failed'}
if($Scene -ne 'all' -and $Scene -notin $inventory){throw 'Unknown scene'}
$expectedScenes=@(if($Scene -eq 'all'){$inventory}else{$Scene})
$stem=Join-Path $root ('.git/vtable-vtree-bench-'+$Label)
function Workers {
    @(Get-Process cargo,rustc,rustdoc,clippy-driver -ErrorAction SilentlyContinue | ForEach-Object {
        [PSCustomObject]@{pid=$_.Id;name=$_.ProcessName;cpu=$_.CPU}
    })
}
function Snapshot {
    $map=@{}
    Get-Process | ForEach-Object { try { $map[$_.Id]=[PSCustomObject]@{name=$_.ProcessName;cpu=$_.CPU} } catch {} }
    return $map
}
function SourceHashes {
    $hashes=@{}
    foreach($crate in @('egui-vtable','egui-vtree','egui-mods-core','egui-test-rig')) {
        Get-ChildItem (Join-Path $root ($crate+'/src')) -Recurse -File -Filter '*.rs'|ForEach-Object{$hashes[$_.FullName.Substring($root.Length+1)]=(Get-FileHash -LiteralPath $_.FullName -Algorithm SHA256).Hash}
    }
    foreach($file in @('Cargo.toml','Cargo.lock','rust-toolchain.toml','egui-vtable/Cargo.toml','egui-vtree/Cargo.toml','egui-mods-core/Cargo.toml','egui-test-rig/Cargo.toml','egui-vtable/benches/support/quality_bench.rs','egui-vtable/benches/quality-bench.lock','egui-vtable/benches/run_quality_bench.ps1','egui-vtable/benches/setup_quality_bench.py','.git/vtable-vtree-bench/Cargo.toml','.git/vtable-vtree-bench/Cargo.lock','.git/vtable-vtree-bench/baseline.json')) {$hashes[$file]=(Get-FileHash (Join-Path $root $file) -Algorithm SHA256).Hash}
    return $hashes
}
$exeHash=(Get-FileHash -LiteralPath $exe -Algorithm SHA256).Hash
$initialHashes=SourceHashes
$pre=Workers
if(@($pre).Count) {
    $pre|ConvertTo-Json|Set-Content ($stem+'-busy.json') -Encoding utf8
    Write-Output 'PRECHECK_BUSY'; exit 2
}
$stages=@()
foreach($control in @($true,$false)) {
    $mode=if($control){'control'}else{'paired'}
    $arguments=@(if($control){'--old-old'})
    if($Scene -ne 'all'){$arguments+=@('--scene='+$Scene)}
    $before=Snapshot
    $watch=[Diagnostics.Stopwatch]::StartNew()
    $seen=@{}
    foreach($worker in (Workers)){$seen[$worker.pid]=$worker}
    $options=@{FilePath=$exe;WindowStyle='Hidden';PassThru=$true;RedirectStandardOutput=($stem+'-'+$mode+'.csv');RedirectStandardError=($stem+'-'+$mode+'.stderr')}
    if($arguments.Count){$options.ArgumentList=$arguments}
    $proc=Start-Process @options
    while(-not $proc.WaitForExit(250)) {foreach($worker in (Workers)){$seen[$worker.pid]=$worker}}
    foreach($worker in (Workers)){$seen[$worker.pid]=$worker}
    $watch.Stop()
    $rows=@(Import-Csv ($stem+'-'+$mode+'.csv'))
    $valid=$rows.Count -eq $expectedScenes.Count*24 -and @($rows|Group-Object scene).Count -eq $expectedScenes.Count
    foreach($expectedScene in $expectedScenes){$valid=$valid -and @($rows|Where-Object scene -eq $expectedScene).Count -eq 24}
    foreach($group in ($rows|Group-Object scene)) {
        $valid=$valid -and $group.Count -eq 24
        foreach($rep in 0..11) {
            $pair=@($group.Group|Where-Object{[int]$_.rep -eq $rep})
            $valid=$valid -and $pair.Count -eq 2 -and @($pair|Where-Object version -eq 'old').Count -eq 1 -and @($pair|Where-Object version -eq 'current').Count -eq 1
        }
    }
    foreach($row in $rows){$ns=[double]::Parse($row.ns_frame,[Globalization.CultureInfo]::InvariantCulture);$valid=$valid -and [double]::IsFinite($ns) -and $ns -gt 0}
    $load=@(Get-Process | ForEach-Object {try {if($before.ContainsKey($_.Id)) {
        [PSCustomObject]@{pid=$_.Id;name=$_.ProcessName;machine_percent=100*($_.CPU-$before[$_.Id].cpu)/$watch.Elapsed.TotalSeconds/[Environment]::ProcessorCount}
    }}catch{}} | Sort-Object machine_percent -Descending | Select-Object -First 12)
    $stages += [PSCustomObject]@{mode=$mode;exit=$proc.ExitCode;seconds=$watch.Elapsed.TotalSeconds;rows_valid=$valid;workers=@($seen.Values);load=$load}
    if($proc.ExitCode -ne 0 -or -not $valid -or $seen.Count){break}
}
$hashes=SourceHashes
$sourceStable=$hashes.Count -eq $initialHashes.Count
foreach($key in $initialHashes.Keys){$sourceStable=$sourceStable -and $hashes[$key] -eq $initialHashes[$key]}
$exeStable=$exeHash -eq (Get-FileHash -LiteralPath $exe -Algorithm SHA256).Hash
$valid=$sourceStable -and $exeStable -and $stages.Count -eq 2 -and @($stages|Where-Object{$_.exit -ne 0 -or -not $_.rows_valid}).Count -eq 0 -and @($stages|ForEach-Object{$_.workers}).Count -eq 0
[PSCustomObject]@{baseline='57b927f00ce1d02edc5b16f6dc6675849aa0afcd';preflight=$pre;stages=$stages;valid_without_observed_compilation=$valid;logical_processors=[Environment]::ProcessorCount;exe_sha256=$exeHash;exe_stable=$exeStable;source_sha256=$hashes;source_stable=$sourceStable;source_initial_sha256=$initialHashes;scenes=@($expectedScenes);scene_inventory=@($inventory);warm_frames=10;cpu_frames_per_arm=1000;allocator_frames_per_arm=50;repetitions=12;observer='250ms cargo/rustc/rustdoc/clippy inventory; full-stage CPU includes construction; finite sampling cannot exclude every transient external workload';scope='headless Rig.frame plus output destruction; no GPU/tessellation; bytes are gross allocation traffic, not retained heap/RSS'}|ConvertTo-Json -Depth 8|Set-Content ($stem+'-metadata.json') -Encoding utf8
Write-Output ('VALID='+$valid)
if(-not $valid){exit 3}
