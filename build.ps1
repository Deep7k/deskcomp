# Build the engine and the manager, and put them with the sprite packs in dist\.
# Needs Rust and the .NET SDK. Quit DeskComp first if it is running from dist\.
$ErrorActionPreference = 'Stop'
$root = $PSScriptRoot
$dist = Join-Path $root 'dist'

if (-not (Get-Command cargo -ErrorAction SilentlyContinue)) {
    $env:Path = "$env:USERPROFILE\.cargo\bin;$env:Path"
}

cargo build --release --manifest-path (Join-Path $root 'engine\Cargo.toml')
if ($LASTEXITCODE) { throw 'The engine did not build.' }

# Framework-dependent: needs the .NET 10 Desktop Runtime, and stays small.
dotnet publish (Join-Path $root 'manager\DeskComp.Manager') -c Release -r win-x64 `
    --self-contained false -p:PublishSingleFile=true -p:DebugType=none -o $dist
if ($LASTEXITCODE) { throw 'The manager did not build.' }

Copy-Item (Join-Path $root 'engine\target\release\deskcomp-engine.exe') $dist

# Only what the engine loads; the original sheets stay behind.
foreach ($pack in Get-ChildItem (Join-Path $root 'assets\packs') -Directory) {
    $target = Join-Path $dist "assets\packs\$($pack.Name)"
    if (Test-Path $target) { Remove-Item $target -Recurse }
    New-Item $target -ItemType Directory -Force | Out-Null
    Copy-Item (Join-Path $pack.FullName 'manifest.json') $target
    Copy-Item (Join-Path $pack.FullName 'frames') $target -Recurse
}
Write-Host "Built $dist"
