# Локальный microprobe: Cargo и UI не участвуют; baseline закреплён до исправления.
param([string]$ProbeRoot = 'E:/egui-code-editor-temp/lexer-microprobe')
$ErrorActionPreference = 'Stop'
$repo = (Resolve-Path (Join-Path $PSScriptRoot '../../..')).Path
$baselineRevision = '36b702abd957f49ac0269351a75e2a885c0fb234'
$probe = [System.IO.Path]::GetFullPath($ProbeRoot)
New-Item -ItemType Directory -Path $probe -Force | Out-Null
$baseline = Join-Path $probe 'baseline-lang'
New-Item -ItemType Directory -Path $baseline -Force | Out-Null
Copy-Item -Path (Join-Path $repo 'code-editor/src/lang/*') -Destination $baseline -Recurse -Force
foreach ($relative in @('markdown/inline.rs', 'toml.rs')) {
    $original = & git -C $repo show "${baselineRevision}:code-editor/src/lang/$relative"
    if ($LASTEXITCODE -ne 0) { throw "git show failed: $relative" }
    [System.IO.File]::WriteAllLines((Join-Path $baseline $relative), $original)
}
$template = Get-Content -LiteralPath (Join-Path $PSScriptRoot 'lexer_microprobe.rs.in') -Raw
$token = (Join-Path $repo 'code-editor/src/token.rs').Replace('\', '/')
foreach ($revision in @('before', 'after')) {
    $lang = if ($revision -eq 'before') { Join-Path $baseline 'mod.rs' } else { Join-Path $repo 'code-editor/src/lang/mod.rs' }
    $source = $template.Replace('@TOKEN@', $token).Replace('@LANG@', $lang.Replace('\', '/'))
    $sourcePath = Join-Path $probe "$revision.rs"
    [System.IO.File]::WriteAllText($sourcePath, $source)
    & rustc --edition=2024 -O -o (Join-Path $probe "$revision.exe") $sourcePath
    if ($LASTEXITCODE -ne 0) { throw "rustc failed: $revision" }
}
$rows = @('order,revision,language,n,elapsed_ns,token_count')
foreach ($run in @(@('AB', 'before'), @('AB', 'after'), @('BA', 'after'), @('BA', 'before'))) {
    $rows += & (Join-Path $probe "$($run[1]).exe") $run[0] $run[1]
    if ($LASTEXITCODE -ne 0) { throw "probe failed: $run" }
}
[System.IO.File]::WriteAllLines((Join-Path $PSScriptRoot 'lexer_microprobe.csv'), $rows)
$metadata = @(
    'Build: rustc --edition=2024 -O; default target; standalone lexer microprobe, no UI/Cargo.',
    "Baseline: $baselineRevision markdown/inline.rs and toml.rs; other modules from current worktree.",
    "HEAD: $(& git -C $repo rev-parse HEAD)",
    "OS: $([System.Environment]::OSVersion.VersionString)",
    "CPU: $((Get-CimInstance Win32_Processor).Name -join ', ')",
    "Time: $([DateTimeOffset]::Now.ToString('o'))"
)
$metadata += & rustc -vV
[System.IO.File]::WriteAllLines((Join-Path $PSScriptRoot 'lexer_microprobe.txt'), $metadata)
$rows
