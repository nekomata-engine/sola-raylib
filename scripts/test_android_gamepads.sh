#!/usr/bin/env bash
# Test raylib's Android gamepad slots on a Linux x86_64 host, no device needed:
# builds raylib-sys/tests/android/gamepads.c against the NDK as a static
# x86_64 Android executable, which Linux runs directly.
#
# Needs ANDROID_NDK_HOME (or ANDROID_NDK_ROOT) and the raylib submodule.
# RAYLIB_SRC points it at another raylib checkout's src/.
set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
ndk="${ANDROID_NDK_HOME:-${ANDROID_NDK_ROOT:?set ANDROID_NDK_HOME to the Android NDK}}"
raylib="${RAYLIB_SRC:-$root/raylib-sys/raylib/src}"
out="$(mktemp -d)"
trap 'rm -rf "$out"' EXIT

# The test stands in for the Android libraries it exercises. The rest of
# rcore.c (EGL, GL, assets) never runs, so its symbols may stay unresolved.
"$ndk/toolchains/llvm/prebuilt/linux-x86_64/bin/x86_64-linux-android28-clang" \
    -static -g -Wall -Wno-unused-function -Wno-unused-variable \
    -DPLATFORM_ANDROID -DGRAPHICS_API_OPENGL_ES2 \
    -I"$raylib" -I"$ndk/sources/android/native_app_glue" \
    -Wl,--unresolved-symbols=ignore-all \
    "$root/raylib-sys/tests/android/gamepads.c" -lm -o "$out/gamepads"
"$out/gamepads"
