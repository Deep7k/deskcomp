# Build the engine and the manager, and put them with the sprite packs in dist\.
# Needs Rust and the .NET SDK. Quit DeskComp first if it is running from dist\.
#
# With -Zip, builds into an empty release\DeskComp\ instead and zips it, ready
# to copy to another PC.
param([switch]$Zip)

$ErrorActionPreference = 'Stop'
$root = $PSScriptRoot
$release = Join-Path $root 'release'
$dist = Join-Path $root 'dist'
if ($Zip) {
    $dist = Join-Path $release 'DeskComp'
    if (Test-Path $dist) { Remove-Item $dist -Recurse }
}

if (-not (Get-Command cargo -ErrorAction SilentlyContinue)) {
    $env:Path = "$env:USERPROFILE\.cargo\bin;$env:Path"
}

# From inside engine\, where cargo finds .cargo\config.toml.
Push-Location (Join-Path $root 'engine')
try {
    cargo build --release
    if ($LASTEXITCODE) { throw 'The engine did not build.' }
} finally { Pop-Location }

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

if ($Zip) {
    Copy-Item (Join-Path $root 'LICENSE'), (Join-Path $root 'README.md') $dist
    # The pictures the README shows.
    foreach ($folder in 'docs\images', 'assets\icon') {
        New-Item (Join-Path $dist $folder) -ItemType Directory -Force | Out-Null
    }
    Copy-Item (Join-Path $root 'docs\images\*.png') (Join-Path $dist 'docs\images')
    Copy-Item (Join-Path $root 'assets\icon\deskcomp.png') (Join-Path $dist 'assets\icon')
    $version = (Select-String -Path (Join-Path $root 'engine\Cargo.toml') -Pattern '^version = "(.+)"').Matches[0].Groups[1].Value
    $archive = Join-Path $release "DeskComp-$version-win-x64.zip"
    Compress-Archive -Path $dist -DestinationPath $archive -Force
    Write-Host "Packed $archive"
}
