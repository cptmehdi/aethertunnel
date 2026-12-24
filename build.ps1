# Build Aether VPN: portable Windows zip + Android arm64-v8a and armeabi-v7a APKs.
# Usage: .\build.ps1          # builds Windows + Android
#        .\build.ps1 -SkipWindows
#        .\build.ps1 -SkipAndroid
param(
    [switch]$SkipWindows,
    [switch]$SkipAndroid
)

$ErrorActionPreference = "Stop"
$root = Resolve-Path "$PSScriptRoot"
$dist = Join-Path $root "dist"
if (!(Test-Path $dist)) { New-Item -ItemType Directory -Path $dist | Out-Null }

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
    Write-Host "`n==> Building Windows release (cargo)"
    cargo build --release

    $srcExe = Join-Path $root "target/release/aether-vpn.exe"
    if (!(Test-Path $srcExe)) { throw "Expected Windows exe not found: $srcExe" }

    # Embed app icon into the exe.
    $ico = Join-Path $root "assets/icon.ico"
    if (Test-Path $ico) {
        & python (Join-Path $root "tools/set_exe_icon.py") $srcExe $ico
    }

    $dstExe = Join-Path $dist "aether-vpn-$version.exe"
    Copy-Item $srcExe $dstExe -Force
    Write-Host "Windows exe: $dstExe"

    # Portable Windows package: exe + runtime assets in one zip.
    $stage = Join-Path $dist ".win-stage"
    if (Test-Path $stage) { Remove-Item -Recurse -Force $stage }
    New-Item -ItemType Directory -Path $stage | Out-Null
    New-Item -ItemType Directory -Path (Join-Path $stage "assets") | Out-Null
    Copy-Item $dstExe (Join-Path $stage "aether-vpn.exe") -Force
    foreach ($name in @("aether.exe", "aether-lastconn.toml", "sing-box.exe", "wintun.dll")) {
        $asset = Join-Path $root "assets/$name"
        if (!(Test-Path $asset)) { throw "Required Windows asset missing: $asset" }
        Copy-Item $asset (Join-Path $stage "assets/$name") -Force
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
        @{ Path = (Join-Path $stage "assets/wintun.dll"); Name = "assets/wintun.dll" }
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

    $local = [Environment]::GetFolderPath("LocalApplicationData")
    $androidRoot = Join-Path $local "Android"

    $sdkDir = Join-Path $root "android/local.properties"
    $sdk = $null
    if (Test-Path $sdkDir) {
        $line = Get-Content $sdkDir | Select-String -Pattern "^\s*sdk\.dir\s*=" | Select-Object -First 1
        if ($line) {
            $raw = ($line.ToString() -split '=')[1]
            # unescape Java properties: \: -> :, \\ -> \
            $sdk = $raw -replace '\\:', ':' -replace '\\\\', '\'
        }
    }
    if (-not $sdk -or !(Test-Path $sdk)) { $sdk = $env:ANDROID_SDK_ROOT }
    if (-not $sdk -or !(Test-Path $sdk)) { $sdk = $env:ANDROID_HOME }
    if (-not $sdk -or !(Test-Path $sdk)) { $sdk = "C:\mahdi\software\Android SDK" }
    $sdk = $sdk.Trim()

    $jdk = Join-Path $androidRoot "jdk17"
    $gradleBin = Join-Path $androidRoot "gradle-8.7/bin/gradle.bat"

    $ndk27 = Join-Path $sdk "ndk/27.0.12077973"
    $ndk16 = Join-Path $sdk "NDK"
    $wrap7 = Join-Path $androidRoot "cc-armv7.cmd"
    $wrap64 = Join-Path $androidRoot "cc-aarch64.cmd"

    if (!(Test-Path $wrap7)) {
        throw "Android NDK linker wrapper not found: $wrap7 (run tools/android_setup.sh first)"
    }
    if (!(Test-Path $wrap64)) {
        throw "Android NDK arm64 linker wrapper not found: $wrap64 (run tools/android_setup.sh first)"
    }

    $env:JAVA_HOME = $jdk
    $env:ANDROID_HOME = $sdk
    $env:ANDROID_SDK_ROOT = $sdk
    $env:PATH = "$jdk\bin;$env:PATH"
    $env:CARGO_TARGET_ARMV7_LINUX_ANDROIDEABI_LINKER = $wrap7
    $env:CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER = $wrap64
    $env:CC_aarch64_linux_android = $wrap64

    Push-Location (Join-Path $root "android")
    try {
        cargo build --release --target armv7-linux-androideabi
        if ($LASTEXITCODE -ne 0) { throw "cargo build failed for armv7-linux-androideabi" }

        # NDK r16 keeps the AArch64 unwinder in GCC's libgcc.a, which Rust
        # does not link automatically; without it _Unwind_* stays unresolved
        # and dlopen fails with UnsatisfiedLinkError on arm64.
        $arm64Gcc = Join-Path $ndk16 "toolchains/aarch64-linux-android-4.9/prebuilt/windows-x86_64/lib/gcc/aarch64-linux-android/4.9.x/libgcc.a"
        if (Test-Path $arm64Gcc) {
            $env:RUSTFLAGS = "-C link-arg=-lgcc"
        } else {
            Remove-Item Env:RUSTFLAGS -ErrorAction SilentlyContinue
        }
        cargo build --release --target aarch64-linux-android
        if ($LASTEXITCODE -ne 0) { throw "cargo build failed for aarch64-linux-android" }
        Remove-Item Env:RUSTFLAGS -ErrorAction SilentlyContinue

        $jni7 = Join-Path $root "android/app/src/main/jniLibs/armeabi-v7a"
        if (!(Test-Path $jni7)) { New-Item -ItemType Directory -Path $jni7 | Out-Null }
        Copy-Item (Join-Path $root "android/target/armv7-linux-androideabi/release/libaether_android.so") (Join-Path $jni7 "libaether_android.so") -Force

        $jni8 = Join-Path $root "android/app/src/main/jniLibs/arm64-v8a"
        if (!(Test-Path $jni8)) { New-Item -ItemType Directory -Path $jni8 | Out-Null }
        Copy-Item (Join-Path $root "android/target/aarch64-linux-android/release/libaether_android.so") (Join-Path $jni8 "libaether_android.so") -Force

        & $gradleBin --no-daemon assembleRelease
        if ($LASTEXITCODE -ne 0) { throw "gradle assembleRelease failed" }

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

Write-Host "`nDone. Outputs in $dist"
