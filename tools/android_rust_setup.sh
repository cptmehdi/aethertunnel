#!/usr/bin/env bash
# Installs JDK 17, Gradle 8.7, and Android SDK packages (build-tools, platform, NDK)
# for the Rust Android build. SDK packages go into the user's Android SDK folder.
set -euo pipefail

ROOT="${LOCALAPPDATA:-$HOME/AppData/Local}/Android"
SDK="${ANDROID_SDK:-/c/mahdi/software/Android SDK}"
JDK="$ROOT/jdk17"
GRADLE="$ROOT/gradle-8.7"
TMP="$ROOT/dl"
mkdir -p "$ROOT" "$TMP"

echo "[1/5] JDK 17"
if [ ! -x "$JDK/bin/java.exe" ]; then
  for i in 1 2 3; do
    curl -fsSL --retry 5 --retry-all-errors --retry-delay 2 -o "$TMP/jdk17.zip" "https://api.adoptium.net/v3/binary/latest/17/ga/windows/x64/jdk/hotspot/normal/eclipse" && break
    sleep 2
  done
  rm -rf "$JDK" "$TMP/jdk17_extract" && mkdir -p "$JDK" "$TMP/jdk17_extract"
  unzip -q -o "$TMP/jdk17.zip" -d "$TMP/jdk17_extract"
  inner="$(find "$TMP/jdk17_extract" -mindepth 1 -maxdepth 1 -type d | head -1)"
  cp -r "$inner"/. "$JDK"/
  rm -rf "$TMP/jdk17.zip" "$TMP/jdk17_extract"
fi
"$JDK/bin/java.exe" -version

echo "[2/5] Android command-line tools"
CMDLINE="$ROOT/cmdline-tools"
if [ ! -d "$CMDLINE/latest/bin" ]; then
  curl -fsSL --retry 8 --retry-all-errors --retry-delay 2 -o "$TMP/cmdline-tools.zip" "https://dl.google.com/android/repository/commandlinetools-win-11076708_latest.zip"
  rm -rf "$TMP/cmdline_extract" "$CMDLINE"
  mkdir -p "$TMP/cmdline_extract" "$CMDLINE"
  unzip -q -o "$TMP/cmdline-tools.zip" -d "$TMP/cmdline_extract"
  mv "$TMP/cmdline_extract/cmdline-tools" "$CMDLINE/latest"
  rm -rf "$TMP/cmdline-tools.zip" "$TMP/cmdline_extract"
fi

echo "[3/5] Gradle 8.7"
if [ ! -x "$GRADLE/bin/gradle" ]; then
  curl -fsSL --retry 8 --retry-all-errors --retry-delay 2 -o "$TMP/gradle.zip" "https://services.gradle.org/distributions/gradle-8.7-bin.zip"
  rm -rf "$GRADLE"
  unzip -q -o "$TMP/gradle.zip" -d "$ROOT"
  rm -f "$TMP/gradle.zip"
fi

echo "[4/5] SDK packages into $SDK"
export JAVA_HOME="$JDK"
SDKM="$CMDLINE/latest/bin/sdkmanager.bat"
yes | "$SDKM" --sdk_root="$SDK" --licenses >/dev/null 2>&1 || true
"$SDKM" --sdk_root="$SDK" "platforms;android-34" "build-tools;34.0.0" "ndk;27.0.12077973"

echo "[5/5] Done"
ls "$SDK"
ls "$SDK/ndk" 2>/dev/null || true
"$GRADLE/bin/gradle" --version | head -8
