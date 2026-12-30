$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot
Set-Location $root

$manifest = Get-Content Cargo.toml -Raw
$version = [regex]::Match($manifest, '(?m)^version = "([^"]+)"').Groups[1].Value
$name = "RasterShift-$version-windows-x64"

cargo build --release --locked
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

$dist = Join-Path $root "dist"
$folder = Join-Path $dist $name
if (Test-Path $folder) { Remove-Item $folder -Recurse }
New-Item -ItemType Directory -Force $folder | Out-Null

Copy-Item target/release/rastershift.exe (Join-Path $folder "RasterShift.exe")
Copy-Item LICENSE (Join-Path $folder "LICENSE.txt")
Copy-Item THIRD_PARTY_NOTICES.md $folder

$archive = Join-Path $dist "$name.zip"
Compress-Archive -Path $folder -DestinationPath $archive -Force
$hash = (Get-FileHash $archive -Algorithm SHA256).Hash.ToLowerInvariant()
[IO.File]::WriteAllText("$archive.sha256", "$hash  $name.zip`n")

Write-Output "$archive"
Write-Output "SHA-256 $hash"
