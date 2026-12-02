# Builds a release: dist\usbdctl-setup-<version>.exe (installer + portable in one file)
# and dist\usbdctl-<version>-portable.zip.
#   powershell -ExecutionPolicy Bypass -File package.ps1 [-SkipTests]
param([switch]$SkipTests)
$ErrorActionPreference = 'Stop'
Set-Location $PSScriptRoot

function Get-Version($toml) { (Select-String -Path $toml -Pattern '^version = "(.+)"' | Select-Object -First 1).Matches[0].Groups[1].Value }
$ver = Get-Version 'Cargo.toml'
$setupVer = Get-Version 'installer\Cargo.toml'
if ($ver -ne $setupVer) { throw "Versions differ: Cargo.toml $ver, installer\Cargo.toml $setupVer" }

# A separate target dir, so packaging works while a dev build of the app is running.
$target = Join-Path $PSScriptRoot 'target\pkg'
if (-not $SkipTests) {
    cargo test --release --target-dir $target
    if ($LASTEXITCODE) { throw 'program tests failed' }
}
cargo build --release --target-dir $target
if ($LASTEXITCODE) { throw 'program build failed' }

$payload = Join-Path $PSScriptRoot 'target\payload'
if (Test-Path $payload) { Remove-Item -Recurse -Force $payload }
New-Item -ItemType Directory -Force $payload | Out-Null
foreach ($f in 'usbdctl-app.exe', 'usbdctl.exe', 'usbdctl-sensors.exe') { Copy-Item (Join-Path $target "release\$f") $payload -Force }
Copy-Item README.md $payload -Force

$env:USBDCTL_PAYLOAD = $payload
if (-not $SkipTests) {
    cargo test --release --manifest-path installer\Cargo.toml --target-dir $target
    if ($LASTEXITCODE) { throw 'installer tests failed' }
}
cargo build --release --manifest-path installer\Cargo.toml --target-dir $target
if ($LASTEXITCODE) { throw 'installer build failed' }

$dist = Join-Path $PSScriptRoot 'dist'
New-Item -ItemType Directory -Force $dist | Out-Null
$setup = Join-Path $dist "usbdctl-setup-$ver.exe"
Copy-Item (Join-Path $target 'release\usbdctl-setup.exe') $setup -Force
$zip = Join-Path $dist "usbdctl-$ver-portable.zip"
if (Test-Path $zip) { Remove-Item $zip }
Compress-Archive -Path "$payload\*" -DestinationPath $zip

Get-ChildItem $dist | Where-Object { $_.Name -like "*$ver*" } | ForEach-Object {
    '{0,-36} {1,8:N1} MB  SHA256 {2}' -f $_.Name, ($_.Length / 1MB), (Get-FileHash $_.FullName).Hash
}
