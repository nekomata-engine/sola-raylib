#!/usr/bin/env bash
# Test raylib's Android start on a Linux x86_64 host, no device needed: builds
# raylib-sys/tests/android/startup.c against the NDK as a static x86_64
# Android executable, which Linux runs directly.
#
# Needs ANDROID_NDK_HOME (or ANDROID_NDK_ROOT) and the raylib submodule.
# RAYLIB_SRC points it at another raylib checkout's src/.
set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
ndk="${ANDROID_NDK_HOME:-${ANDROID_NDK_ROOT:?set ANDROID_NDK_HOME to the Android NDK}}"
raylib="${RAYLIB_SRC:-$root/raylib-sys/raylib/src}"
out="$(mktemp -d)"
trap 'rm -rf "$out"' EXIT

# The test stands in for the Android libraries and the GL calls of the start.
# What never runs (assets, Java, the rest of GL) may stay unresolved.
# Runs once for each OpenGL ES version raylib can be built for.
for version in ES2 ES3; do
    echo "== OpenGL $version"
    "$ndk/toolchains/llvm/prebuilt/linux-x86_64/bin/x86_64-linux-android28-clang" \
        -static -g -Wall -Wno-unused-function -Wno-unused-variable \
        -DPLATFORM_ANDROID "-DGRAPHICS_API_OPENGL_$version" \
        -I"$raylib" -I"$ndk/sources/android/native_app_glue" \
        -Wl,--unresolved-symbols=ignore-all \
        "$root/raylib-sys/tests/android/startup.c" \
        "$raylib/rtext.c" "$raylib/rtextures.c" "$raylib/rshapes.c" -lm -o "$out/startup"
    "$out/startup"
done
