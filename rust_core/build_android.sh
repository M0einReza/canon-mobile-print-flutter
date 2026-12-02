#!/usr/bin/env bash
set -euo pipefail
ROOT="$(cd "$(dirname "$0")" && pwd)"
APP_JNI="$ROOT/../android/app/src/main/jniLibs"
TARGET_OUT="/mnt/allfiles/cargo-target/canon-flutter-rust"

cd "$ROOT"
cargo build --release --target aarch64-linux-android
cargo build --release --target armv7-linux-androideabi

mkdir -p "$APP_JNI/arm64-v8a" "$APP_JNI/armeabi-v7a"
cp "$TARGET_OUT/aarch64-linux-android/release/libcanon_core.so" "$APP_JNI/arm64-v8a/libcanon_core.so"
cp "$TARGET_OUT/armv7-linux-androideabi/release/libcanon_core.so" "$APP_JNI/armeabi-v7a/libcanon_core.so"
echo "Updated jniLibs in $APP_JNI"
