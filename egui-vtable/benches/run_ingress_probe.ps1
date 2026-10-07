# Конечный headless burst; отдельный процесс, без Cargo и native latency claims.
param([string]$Label='ingress-final')
$ErrorActionPreference='Stop'
if($Label -notmatch '^[A-Za-z0-9_.-]+$'){throw 'Invalid label'}
$root=(Resolve-Path (Join-Path $PSScriptRoot '..\..')).Path
$exe=Join-Path $root 'target/quality-bench/release/ingress-probe.exe'
$stem=Join-Path $root ('.git/vtable-vtree-'+$Label)
function Workers { @(Get-Process cargo,rustc,rustdoc,clippy-driver -ErrorAction SilentlyContinue | ForEach-Object {$_.ProcessName+':'+$_.Id}) }
function Hashes {
    $hashes=@{}
    foreach($crate in @('egui-vtable','egui-vtree','egui-mods-core','egui-test-rig')) {
        Get-ChildItem (Join-Path $root ($crate+'/src')) -Recurse -File -Filter '*.rs' | ForEach-Object {
            $hashes[$_.FullName.Substring($root.Length+1)]=(Get-FileHash -LiteralPath $_.FullName -Algorithm SHA256).Hash
        }
    }
    foreach($file in @('Cargo.toml','Cargo.lock','rust-toolchain.toml','egui-vtable/benches/support/ingress_probe.rs','egui-vtable/benches/run_ingress_probe.ps1','egui-vtable/benches/setup_quality_bench.py','egui-vtable/benches/quality-bench.lock','.git/vtable-vtree-bench/Cargo.toml','.git/vtable-vtree-bench/Cargo.lock')) {
        $hashes[$file]=(Get-FileHash -LiteralPath (Join-Path $root $file) -Algorithm SHA256).Hash
    }
    return $hashes
}
if((Workers).Count){throw 'Compiler active before ingress probe'}
$initial=Hashes
$exeHash=(Get-FileHash -LiteralPath $exe -Algorithm SHA256).Hash
$seen=@{}
$proc=Start-Process -FilePath $exe -WindowStyle Hidden -PassThru -RedirectStandardOutput ($stem+'.csv') -RedirectStandardError ($stem+'.stderr')
while(-not $proc.WaitForExit(250)){foreach($worker in (Workers)){$seen[$worker]=$true}}
foreach($worker in (Workers)){$seen[$worker]=$true}
$rows=@(Import-Csv ($stem+'.csv'))
$valid=$proc.ExitCode -eq 0 -and $rows.Count -eq 36 -and $seen.Count -eq 0
foreach($focus in @('focused','unfocused')) {
    foreach($fixture in @(@(64,16),@(1024,128))) {
        $cap=$fixture[0]; $budget=$fixture[1]; $frames=[int]($cap/$budget)
        $scene='burst'+$cap+'-budget'+$budget+'-'+$focus
        $part=@($rows|Where-Object scene -eq $scene)
        $valid=$valid -and $part.Count -eq $frames+3
        foreach($kind in @('cold_frame','steady_frame','artificial_burst_queue_lag','drain_edit_eviction_frame')) {
            $valid=$valid -and @($part|Where-Object kind -eq $kind).Count -eq 1
        }
        $drains=@($part|Where-Object {$_.kind -in @('drain_frame','drain_edit_eviction_frame')})
        $valid=$valid -and $drains.Count -eq $frames
        foreach($frame in 0..($frames-1)) {
            $one=@($drains|Where-Object {[int]$_.frame -eq $frame})
            $valid=$valid -and $one.Count -eq 1
            if($one.Count -eq 1){$valid=$valid -and [long]$one[0].pending -eq $cap-($frame+1)*$budget}
        }
        foreach($row in $part) {
            if($row.kind -eq 'artificial_burst_queue_lag') {
                $valid=$valid -and [long]$row.pending -eq $cap -and [long]$row.lag_p50_ns -gt 0 -and [long]$row.lag_p95_ns -ge [long]$row.lag_p50_ns -and [long]$row.lag_p99_ns -ge [long]$row.lag_p95_ns
            } else {$valid=$valid -and [long]$row.elapsed_ns -gt 0}
        }
    }
}
$final=Hashes
$stable=$initial.Count -eq $final.Count
foreach($key in $initial.Keys){$stable=$stable -and $initial[$key] -eq $final[$key]}
$exeStable=$exeHash -eq (Get-FileHash -LiteralPath $exe -Algorithm SHA256).Hash
$valid=$valid -and $stable -and $exeStable
[PSCustomObject]@{valid=$valid;exit=$proc.ExitCode;workers=@($seen.Keys);source_stable=$stable;source_initial_sha256=$initial;source_final_sha256=$final;exe_sha256=$exeHash;exe_stable=$exeStable;scope='one synchronous finite burst per scene; lag includes manual earlier Rig frames and diagnostic output; not native event-loop latency, worker contention, throughput or paired optimization verdict';oracles='Full returns ownership; exact FIFO/count/cap; coalesced wake without input; eviction draft one-shot recovery; source contents retained'}|ConvertTo-Json -Depth 6|Set-Content ($stem+'-metadata.json') -Encoding utf8
Write-Output ('VALID='+$valid)
if(-not $valid){exit 3}
