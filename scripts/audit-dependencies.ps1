# Проверка прямых и транзитивных registry-зависимостей по crates.io.
# Без -Refresh продолжается ранее начатый снимок; новый аудит — с -Refresh.
param(
    [string]$OutputDirectory = 'target/dependency-audit',
    [string]$ManifestPath = 'Cargo.toml',
    [switch]$Refresh
)
$ErrorActionPreference = 'Stop'
New-Item -ItemType Directory -Force -Path $OutputDirectory | Out-Null
$metadataJson = cargo metadata --manifest-path $ManifestPath --format-version 1 --no-deps
if ($LASTEXITCODE -ne 0) { throw 'cargo metadata завершился с ошибкой' }
$metadata = $metadataJson | ConvertFrom-Json
$direct = @($metadata.packages.dependencies | Where-Object { -not $_.path } |
    Select-Object -ExpandProperty name -Unique)
# Workspace может объявлять пока не используемые внешние зависимости.
$workspaceManifest = Join-Path $metadata.workspace_root 'Cargo.toml'
$workspaceText = Get-Content $workspaceManifest -Raw
$workspaceSection = if ($workspaceText -match '(?s)\[workspace\.dependencies\](.*?)(?=\r?\n\[|\z)') {
    $Matches[1]
} else { '' }
foreach ($match in [regex]::Matches($workspaceSection, '(?m)^([\w-]+)\s*=\s*"')) {
    if ($direct -notcontains $match.Groups[1].Value) { $direct += $match.Groups[1].Value }
}
$lockText = Get-Content (Join-Path $metadata.workspace_root 'Cargo.lock') -Raw
$locked = @{}
foreach ($entry in ($lockText -split '\[\[package\]\]')) {
    if ($entry -match 'source = "registry\+' -and $entry -match 'name = "([^"]+)"') {
        $name = $Matches[1]
        if ($entry -match 'version = "([^"]+)"') {
            $locked[$name] = @($locked[$name] | Where-Object { $_ }) + $Matches[1]
        }
    }
}
$rows = @()
foreach ($name in $direct) { if (-not $locked.ContainsKey($name)) { $locked[$name] = @() } }
$cached = @{}
if (-not $Refresh -and (Test-Path "$OutputDirectory/packages.json")) {
    foreach ($row in (Get-Content "$OutputDirectory/packages.json" -Raw | ConvertFrom-Json)) {
        $cached[$row.name] = $row
    }
}
foreach ($name in ($locked.Keys | Sort-Object)) {
    # Sparse index содержит версии и yanked; prerelease исключаются.
    $prefix = if ($name.Length -eq 1) { '1' } elseif ($name.Length -eq 2) { '2' }
        elseif ($name.Length -eq 3) { '3/' + $name.Substring(0, 1) }
        else { $name.Substring(0, 2) + '/' + $name.Substring(2, 2) }
    $uri = 'https://index.crates.io/' + $prefix + '/' + $name
    $newestLocked = @($locked[$name] | Where-Object { $_.Split('+')[0] -notmatch '-' } |
        Sort-Object { [version]($_.Split('+')[0]) } | Select-Object -Last 1)
    if ($cached.ContainsKey($name) -and $cached[$name].latest_stable -and
        (-not $newestLocked.Count -or [version]($cached[$name].latest_stable.Split('+')[0]) -ge
            [version]($newestLocked[0].Split('+')[0]))) {
        $latest = [pscustomobject]@{ vers = $cached[$name].latest_stable; rust_version = $cached[$name].latest_rust_version }
    } else {
        $response = Invoke-WebRequest -Uri $uri -Headers @{ 'User-Agent' = 'egui-custom-mods dependency audit' }
        $versions = @($response.Content -split "`n" | Where-Object { $_.Trim() } |
            ForEach-Object { $_ | ConvertFrom-Json } |
            Where-Object { -not $_.yanked -and $_.vers.Split('+')[0] -notmatch '-' })
        $latest = $versions | Sort-Object { [version]($_.vers.Split('+')[0]) } | Select-Object -Last 1
    }
    if (-not $latest.vers) { throw "Нет стабильной не-yanked версии: $name" }
    $row = [pscustomobject]@{
        name = $name
        direct = $direct -contains $name
        locked = @($locked[$name])
        latest_stable = $latest.vers
        latest_rust_version = $latest.rust_version
        latest_present = @($locked[$name]) -contains $latest.vers
        up_to_date = @($locked[$name]).Count -gt 0 -and
            @($locked[$name] | Where-Object { $_ -ne $latest.vers }).Count -eq 0
    }
    $rows += $row
    if ($row.direct -or -not $row.up_to_date) {
        Write-Output "$name : $($row.locked -join ', ') -> $($row.latest_stable) (direct=$($row.direct))"
    }
    $rows | ConvertTo-Json -Depth 5 | Set-Content -Encoding utf8 "$OutputDirectory/packages.json"
}
Write-Output "Проверено registry-пакетов: $($rows.Count), прямых: $($direct.Count)"
