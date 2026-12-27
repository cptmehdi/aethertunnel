# Build Aether VPN: portable Windows zip + Android arm64-v8a and armeabi-v7a APKs.
# Usage: .\build.ps1          # builds Windows + Android
#        .\build.ps1 -SkipWindows
#        .\build.ps1 -SkipAndroid
param(
    [switch]$SkipWindows,
    [switch]$SkipAndroid
)

$ErrorActionPreference = "Stop"

# Runs a native tool without letting progress/warning lines on stderr abort the
# script (Windows PowerShell 5.1 turns stderr into terminating errors when
# $ErrorActionPreference is Stop). The exit code is still checked.
function Invoke-Native {
    param([string]$Description, [scriptblock]$Command)
    $previous = $ErrorActionPreference
    $ErrorActionPreference = "Continue"
    try {
        & $Command 2>&1 | ForEach-Object {
            if ($_ -is [System.Management.Automation.ErrorRecord]) {
                Write-Host ($_.Exception.Message.TrimEnd())
            } else {
                Write-Host $_
            }
        }
    } finally {
        $ErrorActionPreference = $previous
    }
    if ($LASTEXITCODE -ne 0) { throw "$Description failed (exit $LASTEXITCODE)" }
}

$root = Resolve-Path "$PSScriptRoot"
$dist = Join-Path $root "release"
if (!(Test-Path $dist)) { New-Item -ItemType Directory -Path $dist | Out-Null }

# The patched crate copies are stored as zip archives so the source tree fits
# GitHub's 100-file browser upload limit; extract them on first build.
function Expand-BundledSource {
    param([string]$ZipRelative, [string]$DirRelative)
    $zipPath = Join-Path $root $ZipRelative
    $dirPath = Join-Path $root $DirRelative
    if ((Test-Path -LiteralPath $zipPath) -and !(Test-Path -LiteralPath $dirPath)) {
        Write-Host "Extracting $ZipRelative"
        Add-Type -AssemblyName System.IO.Compression.FileSystem
        [System.IO.Compression.ZipFile]::ExtractToDirectory($zipPath, (Split-Path -Parent $dirPath))
    }
}

# Single source of truth: root Cargo.toml [package] version
$cargoToml = Get-Content (Join-Path $root "Cargo.toml") -Raw
if ($cargoToml -match '(?m)^\s*version\s*=\s*"([^"]+)"') {
    $version = $matches[1]
} else {
    throw "Could not read version from Cargo.toml"
}
Write-Host "Aether VPN build v$version"

# ---------------------------------------------------------------------------
# Windows release .exe
# ---------------------------------------------------------------------------
if (!$SkipWindows) {
    $winTarget = if ($env:AETHER_WIN_TARGET_DIR) {
        $env:AETHER_WIN_TARGET_DIR
    } else {
        Join-Path $root "target"
    }

    $required = @(
        "assets/aether.exe",
        "assets/aether-lastconn.toml",
        "assets/sing-box.exe",
        "assets/wintun.dll",
        "assets/firefox/arman-vpn-core.exe",
        "assets/firefox/aether.exe"
    )
    foreach ($rel in $required) {
        $asset = Join-Path $root $rel
        if (!(Test-Path $asset)) {
            throw "Required Windows asset missing: $asset (run tools/fetch_assets.ps1 to restore assets from the release zip)"
        }
    }

    Expand-BundledSource "vendor.zip" "vendor"

    Write-Host "`n==> Building Windows release (cargo)"
    $env:CARGO_TARGET_DIR = $winTarget
    Invoke-Native "cargo build for Windows" { cargo build --release }

    $srcExe = Join-Path $winTarget "release/aether-vpn.exe"
    if (!(Test-Path $srcExe)) { throw "Expected Windows exe not found: $srcExe" }

    # Portable Windows package: exe + runtime assets in one zip.
    $stage = Join-Path $dist ".win-stage"
    if (Test-Path $stage) { Remove-Item -Recurse -Force $stage }
    New-Item -ItemType Directory -Path $stage | Out-Null
    New-Item -ItemType Directory -Path (Join-Path $stage "assets") | Out-Null
    $dstExe = Join-Path $stage "aether-vpn.exe"
    Copy-Item $srcExe $dstExe -Force

    # Embed app icon into the exe.
    $ico = Join-Path $root "assets/icon.ico"
    if (Test-Path $ico) {
        Invoke-Native "set_exe_icon.py" { & python (Join-Path $root "tools/set_exe_icon.py") $dstExe $ico }
    }

    foreach ($name in @("aether.exe", "aether-lastconn.toml", "sing-box.exe", "wintun.dll")) {
        Copy-Item (Join-Path $root "assets/$name") (Join-Path $stage "assets/$name") -Force
    }
    # Firefox VPN engine: the Arman core and the Aether WARP engine it runs
    # beside itself when Mozilla's servers are blocked.
    New-Item -ItemType Directory -Path (Join-Path $stage "assets/firefox") -Force | Out-Null
    foreach ($name in @("arman-vpn-core.exe", "aether.exe")) {
        Copy-Item (Join-Path $root "assets/firefox/$name") (Join-Path $stage "assets/firefox/$name") -Force
    }

    $zip = Join-Path $dist "aether-vpn-$version-windows-x64.zip"
    if (Test-Path $zip) { Remove-Item $zip -Force }
    Add-Type -AssemblyName System.IO.Compression
    Add-Type -AssemblyName System.IO.Compression.FileSystem
    $zipStream = [System.IO.File]::Open($zip, [System.IO.FileMode]::Create)
    $archive = New-Object System.IO.Compression.ZipArchive(
        $zipStream, [System.IO.Compression.ZipArchiveMode]::Create, $false)
    $files = @(
        @{ Path = (Join-Path $stage "aether-vpn.exe"); Name = "aether-vpn.exe" },
        @{ Path = (Join-Path $stage "assets/aether.exe"); Name = "assets/aether.exe" },
        @{ Path = (Join-Path $stage "assets/aether-lastconn.toml"); Name = "assets/aether-lastconn.toml" },
        @{ Path = (Join-Path $stage "assets/sing-box.exe"); Name = "assets/sing-box.exe" },
        @{ Path = (Join-Path $stage "assets/wintun.dll"); Name = "assets/wintun.dll" },
        @{ Path = (Join-Path $stage "assets/firefox/arman-vpn-core.exe"); Name = "assets/firefox/arman-vpn-core.exe" },
        @{ Path = (Join-Path $stage "assets/firefox/aether.exe"); Name = "assets/firefox/aether.exe" }
    )
    foreach ($entry in $files) {
        [System.IO.Compression.ZipFileExtensions]::CreateEntryFromFile(
            $archive, $entry.Path, $entry.Name,
            [System.IO.Compression.CompressionLevel]::Optimal) | Out-Null
    }
    $archive.Dispose()
    $zipStream.Dispose()
    Remove-Item -Recurse -Force $stage
    Write-Host "Windows: $zip"
}

# ---------------------------------------------------------------------------
# Android APKs: separate arm64-v8a and armeabi-v7a builds
# ---------------------------------------------------------------------------
if (!$SkipAndroid) {
    Write-Host "`n==> Building Android APKs (arm64-v8a + armeabi-v7a)"

    Expand-BundledSource "android\vendor.zip" "android\vendor"

    $androidRequired = @(
        "android/app/libs/core.aar",
        "android/app/src/main/jniLibs/arm64-v8a/libaether.so",
        "android/app/src/main/jniLibs/armeabi-v7a/libaether.so",
        "android/app/src/main/jniLibs/arm64-v8a/libhev-socks5-tunnel.so",
        "android/app/src/main/jniLibs/armeabi-v7a/libhev-socks5-tunnel.so"
    )
    foreach ($rel in $androidRequired) {
        $lib = Join-Path $root $rel
        if (!(Test-Path -LiteralPath $lib)) {
            throw "Required Android prebuilt library missing: $lib (run tools/fetch_assets.ps1 to restore prebuilt libraries from the release zip)"
        }
    }

    $local = [Environment]::GetFolderPath("LocalApplicationData")
    $androidRoot = Join-Path $local "Android"

    $sdkDir = Join-Path $root "android/local.properties"
    $sdkCandidates = @()
    if (Test-Path $sdkDir) {
        $line = Get-Content $sdkDir | Select-String -Pattern "^\s*sdk\.dir\s*=" | Select-Object -First 1
        if ($line) {
            $raw = ($line.ToString() -split '=', 2)[1]
            # unescape Java properties: \: -> :, \\ -> \
            $sdkCandidates += ($raw -replace '\\:', ':' -replace '\\\\', '\').Trim()
        }
    }
    $sdkCandidates += @($env:ANDROID_SDK_ROOT, $env:ANDROID_HOME, "C:\mahdi\software\Android SDK", "C:\mahdi\software\android-sdk")
    $sdk = $sdkCandidates | Where-Object { $_ -and (Test-Path "$_\build-tools\34.0.0") -and (Test-Path "$_\platforms\android-34") } | Select-Object -First 1
    if (-not $sdk) { throw "Android SDK with platform 34 and build-tools 34.0.0 not found. Set sdk.dir in android/local.properties." }
    $sdk = $sdk.Trim()

    $jdk = Join-Path $androidRoot "jdk17"
    $gradleBin = Join-Path $androidRoot "gradle-8.7/bin/gradle.bat"

    $ndk16 = Join-Path $sdk "NDK"
    $wrap7 = Join-Path $androidRoot "cc-armv7.cmd"
    $wrap64 = Join-Path $androidRoot "cc-aarch64.cmd"

    if (!(Test-Path $wrap7)) {
        throw "Android NDK linker wrapper not found: $wrap7 (run tools/android_setup.sh first)"
    }
    if (!(Test-Path $wrap64)) {
        throw "Android NDK arm64 linker wrapper not found: $wrap64 (run tools/android_setup.sh first)"
    }

    $androidTarget = if ($env:AETHER_ANDROID_TARGET_DIR) {
        $env:AETHER_ANDROID_TARGET_DIR
    } else {
        Join-Path $root "android/target"
    }

    $env:JAVA_HOME = $jdk
    $env:ANDROID_HOME = $sdk
    $env:ANDROID_SDK_ROOT = $sdk
    $env:PATH = "$jdk\bin;$env:PATH"
    $env:CARGO_TARGET_DIR = $androidTarget
    $env:CARGO_TARGET_ARMV7_LINUX_ANDROIDEABI_LINKER = $wrap7
    $env:CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER = $wrap64
    $env:CC_aarch64_linux_android = $wrap64

    Push-Location (Join-Path $root "android")
    try {
        Invoke-Native "cargo build for armv7-linux-androideabi" { cargo build --release --target armv7-linux-androideabi }

        # NDK r16 keeps the AArch64 unwinder in GCC's libgcc.a, which Rust
        # does not link automatically; without it _Unwind_* stays unresolved
        # and dlopen fails with UnsatisfiedLinkError on arm64.
        $arm64Gcc = Join-Path $ndk16 "toolchains/aarch64-linux-android-4.9/prebuilt/windows-x86_64/lib/gcc/aarch64-linux-android/4.9.x/libgcc.a"
        if (Test-Path $arm64Gcc) {
            $env:RUSTFLAGS = "-C link-arg=-lgcc"
        } else {
            Remove-Item Env:RUSTFLAGS -ErrorAction SilentlyContinue
        }
        Invoke-Native "cargo build for aarch64-linux-android" { cargo build --release --target aarch64-linux-android }
        Remove-Item Env:RUSTFLAGS -ErrorAction SilentlyContinue

        $jni7 = Join-Path $root "android/app/src/main/jniLibs/armeabi-v7a"
        if (!(Test-Path $jni7)) { New-Item -ItemType Directory -Path $jni7 | Out-Null }
        Copy-Item (Join-Path $androidTarget "armv7-linux-androideabi/release/libaether_android.so") (Join-Path $jni7 "libaether_android.so") -Force

        $jni8 = Join-Path $root "android/app/src/main/jniLibs/arm64-v8a"
        if (!(Test-Path $jni8)) { New-Item -ItemType Directory -Path $jni8 | Out-Null }
        Copy-Item (Join-Path $androidTarget "aarch64-linux-android/release/libaether_android.so") (Join-Path $jni8 "libaether_android.so") -Force

        Invoke-Native "gradle assembleRelease" { & $gradleBin --no-daemon assembleRelease }

        $apkDir = Join-Path $root "android/app/build/outputs/apk/release"
        $apk64 = Join-Path $apkDir "app-arm64-v8a-release.apk"
        $apk7 = Join-Path $apkDir "app-armeabi-v7a-release.apk"
        if (!(Test-Path $apk64)) { throw "arm64-v8a release APK not found: $apk64" }
        if (!(Test-Path $apk7)) { throw "armeabi-v7a release APK not found: $apk7" }
        $dst64 = Join-Path $dist "aether-vpn-$version-arm64-v8a.apk"
        $dst7 = Join-Path $dist "aether-vpn-$version-armeabi-v7a.apk"
        Copy-Item $apk64 $dst64 -Force
        Copy-Item $apk7 $dst7 -Force
        Write-Host "Android arm64-v8a: $dst64"
        Write-Host "Android armeabi-v7a: $dst7"
    } finally {
        Pop-Location
    }
}

# ---------------------------------------------------------------------------
# Checksums for the release artifacts
# ---------------------------------------------------------------------------
$artifactNames = @(
    "aether-vpn-$version-arm64-v8a.apk",
    "aether-vpn-$version-armeabi-v7a.apk",
    "aether-vpn-$version-windows-x64.zip",
    "aether-vpn-$version-android-prebuilt.zip"
)
$sums = @()
foreach ($name in $artifactNames) {
    $path = Join-Path $dist $name
    if (Test-Path $path) {
        $hash = (Get-FileHash -LiteralPath $path -Algorithm SHA256).Hash.ToLowerInvariant()
        $sums += "$hash  $name"
    }
}
if ($sums.Count -gt 0) {
    Set-Content -LiteralPath (Join-Path $dist "SHA256SUMS.txt") -Value $sums -Encoding ascii
    Write-Host "Checksums: $(Join-Path $dist 'SHA256SUMS.txt')"
}

Write-Host "`nDone. Outputs in $dist"
