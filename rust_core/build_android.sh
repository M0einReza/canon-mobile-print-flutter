#!/usr/bin/env bash
set -euo pipefail
ROOT="$(cd "$(dirname "$0")" && pwd)"
APP_JNI="$ROOT/../android/app/src/main/jniLibs"

NDK_HOME="${ANDROID_NDK_HOME:-${ANDROID_NDK_ROOT:-$HOME/Android/Sdk/ndk/26.1.10909125}}"
TOOLCHAIN_BIN="$NDK_HOME/toolchains/llvm/prebuilt/linux-x86_64/bin"

export CC_aarch64_linux_android="$TOOLCHAIN_BIN/aarch64-linux-android24-clang"
export AR_aarch64_linux_android="$TOOLCHAIN_BIN/llvm-ar"
export CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER="$TOOLCHAIN_BIN/aarch64-linux-android24-clang"

export CC_armv7_linux_androideabi="$TOOLCHAIN_BIN/armv7a-linux-androideabi24-clang"
export AR_armv7_linux_androideabi="$TOOLCHAIN_BIN/llvm-ar"
export CARGO_TARGET_ARMV7_LINUX_ANDROIDEABI_LINKER="$TOOLCHAIN_BIN/armv7a-linux-androideabi24-clang"

if [ -n "${CARGO_TARGET_DIR:-}" ]; then
  TARGET_OUT="$CARGO_TARGET_DIR"
elif [ -d "/mnt/allfiles" ] && [ -w "/mnt/allfiles" ]; then
  TARGET_OUT="/mnt/allfiles/cargo-target/canon-flutter-rust"
else
  TARGET_OUT="$ROOT/target"
fi
export CARGO_TARGET_DIR="$TARGET_OUT"

cd "$ROOT"
cargo build --release --target aarch64-linux-android
cargo build --release --target armv7-linux-androideabi

mkdir -p "$APP_JNI/arm64-v8a" "$APP_JNI/armeabi-v7a"
cp "$TARGET_OUT/aarch64-linux-android/release/libcanon_core.so" "$APP_JNI/arm64-v8a/libcanon_core.so"
cp "$TARGET_OUT/armv7-linux-androideabi/release/libcanon_core.so" "$APP_JNI/armeabi-v7a/libcanon_core.so"
echo "Updated jniLibs in $APP_JNI"
