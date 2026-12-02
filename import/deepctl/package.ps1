# Buduje wydanie: dist\deepctl-setup-<wersja>.exe (instalator/portable w jednym pliku)
# oraz dist\deepctl-<wersja>-portable.zip.
#   powershell -ExecutionPolicy Bypass -File package.ps1 [-SkipTests]
param([switch]$SkipTests)
$ErrorActionPreference = 'Stop'
Set-Location $PSScriptRoot

function Get-Version($toml) { (Select-String -Path $toml -Pattern '^version = "(.+)"' | Select-Object -First 1).Matches[0].Groups[1].Value }
$ver = Get-Version 'Cargo.toml'
$setupVer = Get-Version 'installer\Cargo.toml'
if ($ver -ne $setupVer) { throw "Wersje się różnią: Cargo.toml $ver, installer\Cargo.toml $setupVer" }

if (-not $SkipTests) {
    cargo test --release
    if ($LASTEXITCODE) { throw 'testy programu nie przeszły' }
}
cargo build --release
if ($LASTEXITCODE) { throw 'budowanie programu nieudane' }

$payload = Join-Path $PSScriptRoot 'target\payload'
New-Item -ItemType Directory -Force $payload | Out-Null
foreach ($f in 'deepctl-app.exe', 'deepctl.exe', 'deepctl-bg.exe', 'deepctl-sensors.exe') { Copy-Item "target\release\$f" $payload -Force }
Copy-Item README.md, README.pl.md $payload -Force
Copy-Item LICENSE (Join-Path $payload 'LICENSE.txt') -Force
Copy-Item assets\pawnio\COPYING (Join-Path $payload 'PawnIO-modules-LICENSE.txt') -Force

$env:DEEPCTL_PAYLOAD = $payload
$target = Join-Path $PSScriptRoot 'target'
if (-not $SkipTests) {
    cargo test --release --manifest-path installer\Cargo.toml --target-dir $target
    if ($LASTEXITCODE) { throw 'testy instalatora nie przeszły' }
}
cargo build --release --manifest-path installer\Cargo.toml --target-dir $target
if ($LASTEXITCODE) { throw 'budowanie instalatora nieudane' }

$dist = Join-Path $PSScriptRoot 'dist'
New-Item -ItemType Directory -Force $dist | Out-Null
$setup = Join-Path $dist "deepctl-setup-$ver.exe"
Copy-Item 'target\release\deepctl-setup.exe' $setup -Force
$zip = Join-Path $dist "deepctl-$ver-portable.zip"
if (Test-Path $zip) { Remove-Item $zip }
Compress-Archive -Path "$payload\*" -DestinationPath $zip

Get-ChildItem $dist | Where-Object { $_.Name -like "*$ver*" } | ForEach-Object {
    '{0,-40} {1,8:N1} MB  SHA256 {2}' -f $_.Name, ($_.Length / 1MB), (Get-FileHash $_.FullName).Hash
}
