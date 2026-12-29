#!/usr/bin/env bash
# Builds the Rust Android UI and packages the APK.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
ANDROID_ROOT="${LOCALAPPDATA:-$HOME/AppData/Local}/Android"
SDK="${ANDROID_SDK:-/c/mahdi/software/Android SDK}"
JDK="$ANDROID_ROOT/jdk17"
GRADLE="$ANDROID_ROOT/gradle-8.7"
WRAP7="$ANDROID_ROOT/cc-armv7.cmd"
WRAP64="$ANDROID_ROOT/cc-aarch64.cmd"
NDK27="$SDK/ndk/27.0.12077973"
NDK16="$SDK/NDK"

export JAVA_HOME="$(cygpath -w "$JDK")"
export ANDROID_HOME="$(cygpath -w "$SDK")"
export ANDROID_SDK_ROOT="$ANDROID_HOME"
export PATH="$JDK/bin:$PATH"

if [ -f "$NDK27/toolchains/llvm/prebuilt/windows-x86_64/bin/armv7a-linux-androideabi29-clang.cmd" ]; then
  CLANG7="$(cygpath -w "$NDK27/toolchains/llvm/prebuilt/windows-x86_64/bin/armv7a-linux-androideabi29-clang.cmd")"
  printf '@echo off\r\n"%s" %%*\r\n' "$CLANG7" > "$WRAP7"
elif [ -f "$NDK16/toolchains/llvm/prebuilt/windows-x86_64/bin/clang.exe" ]; then
  NDK16W="$(cygpath -w "$NDK16")"
  cat > "$WRAP7" <<EOF
@echo off
"$NDK16W\\toolchains\\llvm\\prebuilt\\windows-x86_64\\bin\\clang.exe" --target=armv7a-linux-androideabi27 --sysroot="$NDK16W\\platforms\\android-27\\arch-arm" -gcc-toolchain "$NDK16W\\toolchains\\arm-linux-androideabi-4.9\\prebuilt\\windows-x86_64" -L"$NDK16W\\sources\\cxx-stl\\llvm-libc++\\libs\\armeabi-v7a" %*
EOF
else
  echo "No usable Android NDK found under $SDK" >&2
  exit 1
fi
export CARGO_TARGET_ARMV7_LINUX_ANDROIDEABI_LINKER="$(cygpath -w "$WRAP7")"

if [ -f "$NDK27/toolchains/llvm/prebuilt/windows-x86_64/bin/aarch64-linux-android29-clang.cmd" ]; then
  CLANG64="$(cygpath -w "$NDK27/toolchains/llvm/prebuilt/windows-x86_64/bin/aarch64-linux-android29-clang.cmd")"
  # NDK r16 ships no aarch64 libunwind.a; a stub archive satisfies -lunwind
  # (the unwinder symbols come from libgcc.a via RUSTFLAGS -C link-arg=-lgcc).
  mkdir -p "$ANDROID_ROOT/dummyunwind"
  printf '@echo off\r\n"%s" -L"%s" %%*\r\n' "$CLANG64" "$(cygpath -w "$ANDROID_ROOT/dummyunwind")" > "$WRAP64"
elif [ -f "$NDK16/toolchains/llvm/prebuilt/windows-x86_64/bin/clang.exe" ]; then
  NDK16W="$(cygpath -w "$NDK16")"
  # NDK r16 ships no aarch64 libunwind.a; a stub archive satisfies -lunwind
  # (the unwinder symbols come from libgcc.a via RUSTFLAGS -C link-arg=-lgcc).
  mkdir -p "$ANDROID_ROOT/dummyunwind"
  cat > "$WRAP64" <<EOF
@echo off
"$NDK16W\\toolchains\\llvm\\prebuilt\\windows-x86_64\\bin\\clang.exe" --target=aarch64-linux-android27 --sysroot="$NDK16W\\platforms\\android-27\\arch-arm64" -gcc-toolchain "$NDK16W\\toolchains\\aarch64-linux-android-4.9\\prebuilt\\windows-x86_64" -L"$NDK16W\\sources\\cxx-stl\\llvm-libc++\\libs\\arm64-v8a" -L"$(cygpath -w "$ANDROID_ROOT/dummyunwind")" %*
EOF
else
  echo "No usable Android NDK for arm64 found under $SDK" >&2
  exit 1
fi
export CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER="$(cygpath -w "$WRAP64")"
export CC_aarch64_linux_android="$(cygpath -w "$WRAP64")"

cp -f "$ROOT/assets/aether-lastconn.toml" "$ROOT/android/app/src/main/assets/"

# The patched crates ship as vendor.zip so the source tree fits GitHub's
# 100-file browser upload limit; extract them on first build.
if [ ! -d "$ROOT/android/vendor" ] && [ -f "$ROOT/android/vendor.zip" ]; then
  (cd "$ROOT/android" && unzip -q -o vendor.zip)
fi

MISSING=""
for f in \
  app/libs/core.aar \
  app/src/main/jniLibs/arm64-v8a/libaether.so \
  app/src/main/jniLibs/armeabi-v7a/libaether.so \
  app/src/main/jniLibs/arm64-v8a/libhev-socks5-tunnel.so \
  app/src/main/jniLibs/armeabi-v7a/libhev-socks5-tunnel.so; do
  if [ ! -f "$ROOT/android/$f" ]; then MISSING="$MISSING $f"; fi
done
if [ -n "$MISSING" ]; then
  echo "Missing prebuilt Android libraries:$MISSING" >&2
  echo "Run tools/fetch_assets.ps1 first to restore them from the release zip." >&2
  exit 1
fi

cd "$ROOT/android"
cargo build --release --target armv7-linux-androideabi
ARM64_GCC="$NDK16/toolchains/aarch64-linux-android-4.9/prebuilt/windows-x86_64/lib/gcc/aarch64-linux-android/4.9.x/libgcc.a"
if [ -f "$ARM64_GCC" ]; then
  RUSTFLAGS="-C link-arg=-lgcc" cargo build --release --target aarch64-linux-android
else
  cargo build --release --target aarch64-linux-android
fi
mkdir -p app/src/main/jniLibs/armeabi-v7a app/src/main/jniLibs/arm64-v8a
cp -f target/armv7-linux-androideabi/release/libaether_android.so \
  app/src/main/jniLibs/armeabi-v7a/libaether_android.so
cp -f target/aarch64-linux-android/release/libaether_android.so \
  app/src/main/jniLibs/arm64-v8a/libaether_android.so

"$GRADLE/bin/gradle" --no-daemon -p "$ROOT/android" assembleRelease

VERSION=$(grep -m1 '^version' "$ROOT/Cargo.toml" | sed -E 's/.*"([^"]+)".*/\1/')
mkdir -p "$ROOT/release"
for ABI in arm64-v8a armeabi-v7a; do
  SRC="$ROOT/android/app/build/outputs/apk/release/app-$ABI-release.apk"
  DST="$ROOT/release/aether-vpn-$VERSION-$ABI.apk"
  cp -f "$SRC" "$DST"
  echo "APK ($ABI): $DST"
done
