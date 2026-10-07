# Отдельный live-ledger run; CPU/allocator timing в других процессах.
param([ValidateSet('table','tree')][string]$Domain='table', [string]$Label='stream-memory')
$ErrorActionPreference='Stop'
$root=(Resolve-Path (Join-Path $PSScriptRoot '..\..')).Path
if($Label -notmatch '^[A-Za-z0-9_.-]+$'){throw 'Invalid label'}
$binary=if($Domain -eq 'tree'){'tree-stream-bench'}else{'stream-bench'}
$exe=Join-Path $root ('target/quality-bench/release/'+$binary+'.exe')
$stem=Join-Path $root ('.git/vtable-vtree-'+$Label+'-'+$Domain)
function Workers { @(Get-Process cargo,rustc,rustdoc,clippy-driver -ErrorAction SilentlyContinue | ForEach-Object {$_.ProcessName+':'+$_.Id}) }
function Hashes {
    $hashes=@{}
    foreach($crate in @('egui-vtable','egui-vtree','egui-mods-core','egui-test-rig')) {
        Get-ChildItem (Join-Path $root ($crate+'/src')) -Recurse -File -Filter '*.rs' | ForEach-Object {
            $hashes[$_.FullName.Substring($root.Length+1)]=(Get-FileHash -LiteralPath $_.FullName -Algorithm SHA256).Hash
        }
    }
    foreach($file in @('Cargo.toml','Cargo.lock','rust-toolchain.toml','egui-vtable/Cargo.toml','egui-vtree/Cargo.toml','egui-mods-core/Cargo.toml','egui-test-rig/Cargo.toml','egui-vtable/benches/support/stream_bench.rs','egui-vtable/benches/support/tree_stream_bench.rs','egui-vtable/benches/quality-bench.lock','egui-vtable/benches/run_memory_bench.ps1','.git/vtable-vtree-bench/stream_bench.rs','.git/vtable-vtree-bench/tree_stream_bench.rs','.git/vtable-vtree-bench/Cargo.lock')) {
        $hashes[$file]=(Get-FileHash -LiteralPath (Join-Path $root $file) -Algorithm SHA256).Hash
    }
    foreach($file in @('egui-vtable/benches/setup_quality_bench.py','.git/vtable-vtree-bench/Cargo.toml')) {
        $hashes[$file]=(Get-FileHash -LiteralPath (Join-Path $root $file) -Algorithm SHA256).Hash
    }
    return $hashes
}
if((Workers).Count){Write-Output 'PRECHECK_BUSY'; exit 2}
foreach($name in @('stream_bench.rs','tree_stream_bench.rs')) {
    $current=Join-Path $root ('egui-vtable/benches/support/'+$name)
    $copied=Join-Path $root ('.git/vtable-vtree-bench/'+$name)
    if((Get-FileHash -LiteralPath $current -Algorithm SHA256).Hash -ne (Get-FileHash -LiteralPath $copied -Algorithm SHA256).Hash) {
        throw ('Stale copied harness: '+$name+'; rerun setup and release build')
    }
}
$scenes=@(& $exe --list)
$expected=if($Domain -eq 'tree'){4}else{19}
if($LASTEXITCODE -ne 0 -or $scenes.Count -ne $expected -or @($scenes|Sort-Object -Unique).Count -ne $expected){throw 'Scene inventory failed'}
$initial=Hashes
$exeHash=(Get-FileHash -LiteralPath $exe -Algorithm SHA256).Hash
$seen=@{}
$proc=Start-Process -FilePath $exe -ArgumentList '--memory' -WindowStyle Hidden -PassThru -RedirectStandardOutput ($stem+'.csv') -RedirectStandardError ($stem+'.stderr')
while(-not $proc.WaitForExit(250)){foreach($worker in (Workers)){$seen[$worker]=$true}}
foreach($worker in (Workers)){$seen[$worker]=$true}
$rows=@(Import-Csv ($stem+'.csv'))
$valid=$proc.ExitCode -eq 0 -and $rows.Count -eq $scenes.Count*2 -and $seen.Count -eq 0
foreach($scene in $scenes) {
    foreach($arm in @('baseline','candidate')) {
        $part=@($rows|Where-Object {$_.scene -eq $scene -and $_.arm -eq $arm})
        $valid=$valid -and $part.Count -eq 1
        if($part.Count -eq 1) {
            $row=$part[0]
            $valid=$valid -and [long]$row.seed_live_bytes -ge 0 -and [long]$row.steady_live_bytes -ge 0
            $valid=$valid -and [long]$row.observed_frame_peak_bytes -ge [long]$row.seed_live_bytes -and [long]$row.observed_frame_peak_bytes -ge [long]$row.steady_live_bytes
        }
    }
}
$final=Hashes
$stable=$initial.Count -eq $final.Count
foreach($key in $initial.Keys){$stable=$stable -and $initial[$key] -eq $final[$key]}
$exeStable=$exeHash -eq (Get-FileHash -LiteralPath $exe -Algorithm SHA256).Hash
$valid=$valid -and $stable -and $exeStable
[PSCustomObject]@{valid=$valid;domain=$Domain;exit=$proc.ExitCode;workers=@($seen.Keys);scenes=$scenes;source_stable=$stable;source_initial_sha256=$initial;source_final_sha256=$final;source_sha256=$final;exe_sha256=$exeHash;exe_stable=$exeStable;frames=20;metric='net outstanding successful System Layout requested bytes above pre-fixture baseline; quiescent seed/after-frame samples; not RSS, allocator bookkeeping or transient peak';after_drop='net additional live requested bytes; not object-level proof'}|ConvertTo-Json -Depth 6|Set-Content ($stem+'-metadata.json') -Encoding utf8
Write-Output ('VALID='+$valid)
if(-not $valid){exit 3}
