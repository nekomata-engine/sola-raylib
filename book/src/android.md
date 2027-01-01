# Building for Android (NativeActivity)

How to build a sola-raylib game as the native library an Android app loads.
This covers the library only. Packing it into an APK (manifest, assets,
signing) is up to your project.

## Toolchain

- The Android NDK (r27 is what this fork is tested with). The build script
  looks for it in `ANDROID_NDK_HOME`, then `ANDROID_NDK_ROOT`, then the
  newest `ndk/<version>` under `ANDROID_HOME` or `ANDROID_SDK_ROOT`.
- The rustup targets you ship. arm64-v8a (`aarch64-linux-android`) and
  x86_64 (`x86_64-linux-android`, for emulators) are the supported ones:

```sh
rustup target add aarch64-linux-android x86_64-linux-android
```

- `cmake`, for raylib's C build.

The C side compiles for **API level 28** by default. Set `ANDROID_API_LEVEL`
to change it, and keep it the same as your linker's API level and your
manifest's `minSdkVersion`. Rust's std calls bionic functions that only
exist from API 28, so lower levels give a library that fails to load.

## Crate setup

Build a `cdylib`, and use the NDK's per-API clang wrapper as the linker, for
example in `.cargo/config.toml`:

```toml
[target.aarch64-linux-android]
linker = "<ndk>/toolchains/llvm/prebuilt/linux-x86_64/bin/aarch64-linux-android28-clang"
rustflags = ["-C", "link-arg=-Wl,-z,max-page-size=16384"]

[target.x86_64-linux-android]
linker = "<ndk>/toolchains/llvm/prebuilt/linux-x86_64/bin/x86_64-linux-android28-clang"
rustflags = ["-C", "link-arg=-Wl,-z,max-page-size=16384"]
```

The `max-page-size` flag keeps the library loadable on devices with 16 KB
memory pages. The build script points cc-rs at the same NDK wrappers
(`CC_<target>`, `CXX_<target>`, `AR_<target>`) unless you set them.

## Entry points

raylib's `android_main` runs on the app thread and calls a C `main`. Your
library defines it, and it is where your game loop goes. It also has to
export `ANativeActivity_onCreate`, the function Android looks up after loading
the library:

```rust
use std::ffi::{c_char, c_void};

#[no_mangle]
pub extern "C" fn main(_argc: i32, _argv: *mut *mut c_char) -> i32 {
    // `None` when Android closes the app before it has a window.
    let Some((mut rl, thread)) = raylib::init().try_build() else {
        return 0;
    };
    while !rl.window_should_close() {
        // ...
    }
    0
}

#[no_mangle]
pub unsafe extern "C" fn ANativeActivity_onCreate(
    activity: *mut c_void,
    saved_state: *mut c_void,
    saved_state_size: usize,
) {
    raylib::ffi::android::__sola_anative_activity_on_create(
        activity,
        saved_state,
        saved_state_size,
    )
}
```

Why the forwarder: a Rust `cdylib` only exports its own `#[no_mangle]`
symbols and hides everything that comes from a static library, including the
NDK glue's `ANativeActivity_onCreate`. The build script compiles the glue's
copy as `__sola_anative_activity_on_create`, and your forwarder exports the
real name.

## Assets and storage

`raylib::ffi::android` also has:

- `sola_android_asset_manager()`: the APK's `AAssetManager*`, for reading
  files under `assets/`.
- `sola_android_data_path()`: the app's private writable directory.

Both return null until `android_main` has run, which is always before your
`main` is called.

## Checking a build

A library that imports a symbol the device doesn't have fails to load, with
no log from your code. Check the undefined symbols against the NDK's stubs
for your API level:

```sh
NDK=<ndk>/toolchains/llvm/prebuilt/linux-x86_64
$NDK/bin/llvm-nm -D --undefined-only target/aarch64-linux-android/release/libgame.so
# every name should be defined by a stub in $NDK/sysroot/usr/lib/aarch64-linux-android/28/
```
