# Диагностика текущего ошибочного поведения, а не acceptance исправлений.
$ErrorActionPreference = 'Stop'
$cratePath = [IO.Path]::GetFullPath((Join-Path $PSScriptRoot '../..'))
$repoPath = [IO.Path]::GetFullPath((Join-Path $cratePath '..'))
$probePath = Join-Path $cratePath 'tests/__audit_probe.rs'
if (Test-Path -LiteralPath $probePath) {
    throw "Файл уже существует, перезапись запрещена: $probePath"
}
$baseline = Get-Content -LiteralPath (Join-Path $cratePath 'tests/dock.rs') -Raw
$append = Get-Content -LiteralPath (Join-Path $PSScriptRoot 'append.rs') -Raw
$resultCode = 1
try {
    [IO.File]::WriteAllText($probePath, $baseline + $append)
    Push-Location $repoPath
    try {
        cargo test -p egui-dock-lite --all-features --test __audit_probe audit_ -- --nocapture
        $resultCode = $LASTEXITCODE
    } finally {
        Pop-Location
    }
} finally {
    Remove-Item -LiteralPath $probePath
}
exit $resultCode
