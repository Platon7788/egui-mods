# Последовательный headless pilot вкладок; не измеряет network/native throughput.
param([string]$Label='scale-final',[int]$TabCount=0,[int]$Capacity=0,[int]$PayloadBytes=0)
$ErrorActionPreference='Stop'
if($Label -notmatch '^[A-Za-z0-9_.-]+$'){throw 'Invalid label'}
if($TabCount -lt 0 -or $TabCount -gt 100 -or $Capacity -lt 0 -or $Capacity -gt 100000 -or $PayloadBytes -lt 0 -or $PayloadBytes -gt 65536){throw 'Invalid workload'}
if($PayloadBytes -gt 0 -and ($TabCount -eq 0 -or $Capacity -eq 0)){throw 'Payload requires explicit tabs and capacity'}
$root=(Resolve-Path (Join-Path $PSScriptRoot '../..')).Path
$exe=Join-Path $root 'target/quality-bench/release/scale-pilot.exe'
$stem=Join-Path $root ('.git/vtable-vtree-'+$Label)
function Workers { @(Get-Process cargo,rustc,rustdoc,clippy-driver -ErrorAction SilentlyContinue | ForEach-Object {$_.ProcessName+':'+$_.Id}) }
function Hashes {
    $hashes=@{}
    foreach($crate in @('egui-vtable','egui-vtree','egui-mods-core','egui-test-rig')) {
        Get-ChildItem (Join-Path $root ($crate+'/src')) -Recurse -File -Filter '*.rs' | ForEach-Object {
            $hashes[$_.FullName.Substring($root.Length+1)]=(Get-FileHash -LiteralPath $_.FullName -Algorithm SHA256).Hash
        }
    }
    foreach($file in @('Cargo.toml','Cargo.lock','rust-toolchain.toml','egui-vtable/benches/support/scale_pilot.rs','egui-vtable/benches/run_scale_pilot.ps1','egui-vtable/benches/setup_quality_bench.py','egui-vtable/benches/quality-bench.lock','.git/vtable-vtree-bench/Cargo.toml','.git/vtable-vtree-bench/Cargo.lock')) {
        $hashes[$file]=(Get-FileHash -LiteralPath (Join-Path $root $file) -Algorithm SHA256).Hash
    }
    $hashes
}
if((Workers).Count){Write-Output 'REJECT_COMPILATION_BEFORE_START'; exit 2}
$initial=Hashes
$exeHash=(Get-FileHash -LiteralPath $exe -Algorithm SHA256).Hash
$seen=@{}
$arguments=@()
if($TabCount){$arguments+=@('--tabs',$TabCount.ToString())}
if($Capacity){$arguments+=@('--capacity',$Capacity.ToString())}
if($PayloadBytes){$arguments+=@('--payload-bytes',$PayloadBytes.ToString())}
$launch=@{FilePath=$exe;WindowStyle='Hidden';PassThru=$true;RedirectStandardOutput=($stem+'.csv');RedirectStandardError=($stem+'.stderr')}
if($arguments.Count){$launch.ArgumentList=$arguments}
$proc=Start-Process @launch
while(-not $proc.WaitForExit(250)){foreach($worker in (Workers)){$seen[$worker]=$true}}
foreach($worker in (Workers)){$seen[$worker]=$true}
$rows=@(Import-Csv ($stem+'.csv'))
$tabs=if($TabCount){@($TabCount)}else{@(1)}
$caps=if($Capacity){@($Capacity)}else{@(22000,100000)}
$valid=$proc.ExitCode -eq 0 -and $seen.Count -eq 0 -and $rows.Count -eq $tabs.Count*$caps.Count*11
$phases=@('active_identity','idle_identity','idle_filter','active_filter','idle_sorted','active_sorted')
foreach($tab in $tabs){foreach($cap in $caps){
    $part=@($rows|Where-Object {[int]$_.tabs -eq $tab -and [int]$_.capacity -eq $cap -and [int]$_.payload_bytes -eq $PayloadBytes})
    $valid=$valid -and $part.Count -eq 11
    foreach($phase in $phases){
        $one=@($part|Where-Object phase -eq $phase)
        $expected=if($phase -eq 'active_identity'){600}else{60}
        $valid=$valid -and $one.Count -eq 1
        if($one.Count){$valid=$valid -and [int]$one[0].samples -eq $expected}
        if($phase -ne 'active_identity'){
            $prepare=@($part|Where-Object phase -eq ($phase+'_prepare'))
            $valid=$valid -and $prepare.Count -eq 1
            if($prepare.Count){$valid=$valid -and [int]$prepare[0].samples -eq 1}
        }
    }
}}
foreach($row in $rows){
    $valid=$valid -and [long]$row.p50_ns -gt 0 -and [long]$row.p95_ns -ge [long]$row.p50_ns -and [long]$row.p99_ns -ge [long]$row.p95_ns -and [long]$row.observed_worst_ns -ge [long]$row.p99_ns
}
$oracles=@(Select-String -LiteralPath ($stem+'.stderr') -Pattern '^ORACLE_PASS ')
$valid=$valid -and $oracles.Count -eq $tabs.Count*$caps.Count
$final=Hashes
$stable=$initial.Count -eq $final.Count
foreach($key in $initial.Keys){$stable=$stable -and $initial[$key] -eq $final[$key]}
$exeStable=$exeHash -eq (Get-FileHash -LiteralPath $exe -Algorithm SHA256).Hash
$valid=$valid -and $stable -and $exeStable
[PSCustomObject]@{valid=$valid;exit=$proc.ExitCode;workers=@($seen.Keys);source_stable=$stable;source_initial_sha256=$initial;source_final_sha256=$final;exe_sha256=$exeHash;exe_stable=$exeStable;tabs=$tabs;capacities=$caps;payload_bytes=$PayloadBytes;scope='one visible widget; synchronous sequential producer; virtual offers, not achieved network rate; count guard scales with tabs; instrumentation overhead included; not RSS, scheduler fairness or contention';oracles='full retained FIFO; hidden callbacks absent; identity-phase selection catch-up; payload length/end sentinels; created/dropped owner accounting'}|ConvertTo-Json -Depth 6|Set-Content ($stem+'-metadata.json') -Encoding utf8
Write-Output ('VALID='+$valid)
if(-not $valid){exit 3}
