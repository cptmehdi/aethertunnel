# Restores the prebuilt runtime binaries that are not stored in the source
# repository, so build.ps1 can package the Windows zip and the Android APKs:
#   - Windows runtime files into assets/
#   - Android prebuilt libraries into android/app/
#
# They are taken from the matching zip files in the local release/ folder, or
# downloaded from the GitHub release when those are not present. The files are
# large third-party binaries and are intentionally not committed to the source.
#
# Usage:
#   .\tools\fetch_assets.ps1
#   .\tools\fetch_assets.ps1 -ReleaseZip .\release\aether-vpn-2.0.0-windows-x64.zip -AndroidZip .\release\aether-vpn-2.0.0-android-prebuilt.zip
#   .\tools\fetch_assets.ps1 -FromDir .\some-folder-with-windows-assets
param(
    [string]$ReleaseZip,
    [string]$AndroidZip,
    [string]$FromDir
)

$ErrorActionPreference = "Stop"
$root = Resolve-Path (Join-Path $PSScriptRoot "..")
$assets = Join-Path $root "assets"
$winWanted = @(
    "assets/aether.exe",
    "assets/aether-lastconn.toml",
    "assets/sing-box.exe",
    "assets/wintun.dll",
    "assets/firefox/arman-vpn-core.exe",
    "assets/firefox/aether.exe"
)
$androidWanted = @(
    "android/app/libs/core.aar",
    "android/app/src/main/jniLibs/arm64-v8a/libaether.so",
    "android/app/src/main/jniLibs/armeabi-v7a/libaether.so",
    "android/app/src/main/jniLibs/arm64-v8a/libhev-socks5-tunnel.so",
    "android/app/src/main/jniLibs/armeabi-v7a/libhev-socks5-tunnel.so"
)

if ($FromDir) {
    $source = Resolve-Path $FromDir
    foreach ($rel in $winWanted) {
        $relWin = $rel -replace '^assets/', ''
        $src = Join-Path $source $relWin
        if (!(Test-Path -LiteralPath $src)) {
            $src = Join-Path $source $rel
        }
        if (!(Test-Path -LiteralPath $src)) { throw "Missing $relWin in $source" }
        $dst = Join-Path $assets $relWin
        New-Item -ItemType Directory -Path (Split-Path $dst) -Force | Out-Null
        Copy-Item -LiteralPath $src -Destination $dst -Force
        Write-Host "Copied $relWin"
    }
    return
}

$cargoToml = Get-Content (Join-Path $root "Cargo.toml") -Raw
if ($cargoToml -match '(?m)^\s*version\s*=\s*"([^"]+)"') { $version = $matches[1] } else { throw "Could not read version from Cargo.toml" }

function Resolve-ReleaseZip {
    param([string]$Provided, [string]$Filter, [string]$AssetName)
    if ($Provided) { return (Resolve-Path -LiteralPath $Provided).Path }
    $candidates = Get-ChildItem -Path (Join-Path $root "release") -Filter $Filter -ErrorAction SilentlyContinue |
        Sort-Object LastWriteTime -Descending
    if ($candidates) { return $candidates[0].FullName }
    $url = "https://github.com/cptmehdi/aethertunnel/releases/download/v$version/$AssetName"
    $out = Join-Path $env:TEMP $AssetName
    Write-Host "Downloading $url"
    Invoke-WebRequest -Uri $url -OutFile $out -UseBasicParsing
    return $out
}

function Expand-Binaries {
    param([string]$ZipPath, [string[]]$Entries)
    Add-Type -AssemblyName System.IO.Compression
    Add-Type -AssemblyName System.IO.Compression.FileSystem
    $archive = [System.IO.Compression.ZipFile]::OpenRead((Resolve-Path -LiteralPath $ZipPath).Path)
    try {
        foreach ($rel in $Entries) {
            $entry = $archive.GetEntry($rel)
            if (!$entry) { throw "Missing $rel in $ZipPath" }
            $dst = Join-Path $root ($rel -replace '/', '\')
            New-Item -ItemType Directory -Path (Split-Path $dst) -Force | Out-Null
            [System.IO.Compression.ZipFileExtensions]::ExtractToFile($entry, $dst, $true)
            Write-Host "Extracted $rel"
        }
    } finally {
        $archive.Dispose()
    }
}

$releaseZip = Resolve-ReleaseZip -Provided $ReleaseZip -Filter "aether-vpn-*-windows-x64.zip" -AssetName "aether-vpn-$version-windows-x64.zip"
$prebuiltZip = Resolve-ReleaseZip -Provided $AndroidZip -Filter "aether-vpn-*-android-prebuilt.zip" -AssetName "aether-vpn-$version-android-prebuilt.zip"
Expand-Binaries -ZipPath $releaseZip -Entries $winWanted
Expand-Binaries -ZipPath $prebuiltZip -Entries $androidWanted
