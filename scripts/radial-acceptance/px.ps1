param([string]$In, [string]$Points)
# Цвет пикселей снимка: точки "x,y;x,y;…". Относительный путь — от текущей папки PowerShell.
Add-Type -AssemblyName System.Drawing
if (-not [System.IO.Path]::IsPathRooted($In)) { $In = Join-Path (Get-Location).Path $In }
$b = New-Object System.Drawing.Bitmap $In
foreach ($pt in ($Points -split ';')) {
    $v = $pt -split ','; $c = $b.GetPixel([int]$v[0], [int]$v[1])
    "{0},{1}: #{2:X2}{3:X2}{4:X2}" -f $v[0], $v[1], $c.R, $c.G, $c.B
}
$b.Dispose()
