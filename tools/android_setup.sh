#!/usr/bin/env bash
# Installs the Android build tools into %LOCALAPPDATA%/Android for the phone build.
set -euo pipefail

ROOT="${LOCALAPPDATA:-$HOME/AppData/Local}/Android"
SDK="$ROOT/Sdk"
JDK="$ROOT/jdk17"
GRADLE="$ROOT/gradle-8.7"
TMP="$ROOT/dl"
mkdir -p "$ROOT" "$TMP"

echo "[1/5] JDK 17"
if [ ! -x "$JDK/bin/java.exe" ]; then
  curl -fsSL -o "$TMP/jdk17.zip" "https://api.adoptium.net/v3/binary/latest/17/ga/windows/x64/jdk/hotspot/normal/eclipse"
  rm -rf "$JDK" && mkdir -p "$JDK"
  unzip -q -o "$TMP/jdk17.zip" -d "$TMP/jdk17_extract"
  inner="$(find "$TMP/jdk17_extract" -mindepth 1 -maxdepth 1 -type d | head -1)"
  cp -r "$inner"/. "$JDK"/
  rm -rf "$TMP/jdk17.zip" "$TMP/jdk17_extract"
fi
"$JDK/bin/java.exe" -version

echo "[2/5] Android command-line tools"
if [ ! -d "$SDK/cmdline-tools/latest/bin" ]; then
  curl -fsSL -o "$TMP/cmdline-tools.zip" "https://dl.google.com/android/repository/commandlinetools-win-11076708_latest.zip"
  rm -rf "$TMP/cmdline_extract" "$SDK/cmdline-tools"
  mkdir -p "$TMP/cmdline_extract" "$SDK/cmdline-tools"
  unzip -q -o "$TMP/cmdline-tools.zip" -d "$TMP/cmdline_extract"
  mv "$TMP/cmdline_extract/cmdline-tools" "$SDK/cmdline-tools/latest"
  rm -rf "$TMP/cmdline-tools.zip" "$TMP/cmdline_extract"
fi

echo "[3/5] Gradle 8.7"
if [ ! -x "$GRADLE/bin/gradle" ]; then
  curl -fsSL -o "$TMP/gradle.zip" "https://services.gradle.org/distributions/gradle-8.7-bin.zip"
  rm -rf "$GRADLE"
  unzip -q -o "$TMP/gradle.zip" -d "$ROOT"
  rm -f "$TMP/gradle.zip"
fi

echo "[4/5] SDK packages"
export JAVA_HOME="$JDK"
export ANDROID_HOME="$SDK"
export ANDROID_SDK_ROOT="$SDK"
SDKM="$SDK/cmdline-tools/latest/bin/sdkmanager.bat"
yes | "$SDKM" --sdk_root="$SDK" --licenses >/dev/null 2>&1 || true
"$SDKM" --sdk_root="$SDK" "platform-tools" "platforms;android-34" "build-tools;34.0.0"

echo "[5/5] Done"
ls "$SDK"
"$GRADLE/bin/gradle" --version | head -8
