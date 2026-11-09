param([string]$In, [string]$Out, [int]$X0, [int]$Y0, [int]$X1, [int]$Y1, [int]$F = 3)
# Вырезка прямоугольника снимка и увеличение без сглаживания (ближайший сосед).
# Относительные пути — от текущей папки PowerShell (.NET считал бы от своей).
Add-Type -AssemblyName System.Drawing
$here = (Get-Location).Path
if (-not [System.IO.Path]::IsPathRooted($In)) { $In = Join-Path $here $In }
if (-not [System.IO.Path]::IsPathRooted($Out)) { $Out = Join-Path $here $Out }
$src = [System.Drawing.Image]::FromFile($In)
$w = $X1 - $X0; $h = $Y1 - $Y0
$dst = New-Object System.Drawing.Bitmap ($w * $F), ($h * $F)
$g = [System.Drawing.Graphics]::FromImage($dst)
$g.InterpolationMode = [System.Drawing.Drawing2D.InterpolationMode]::NearestNeighbor
$g.PixelOffsetMode = [System.Drawing.Drawing2D.PixelOffsetMode]::Half
$g.DrawImage($src, (New-Object System.Drawing.Rectangle 0, 0, ($w * $F), ($h * $F)), (New-Object System.Drawing.Rectangle $X0, $Y0, $w, $h), [System.Drawing.GraphicsUnit]::Pixel)
$g.Dispose(); $src.Dispose()
$dst.Save($Out, [System.Drawing.Imaging.ImageFormat]::Png); $dst.Dispose()
