/* raylib-sys
   build.rs - Cargo build script

Copyright (c) 2018-2019 Paul Clement (@deltaphc)

This software is provided "as-is", without any express or implied warranty. In no event will the authors be held liable for any damages arising from the use of this software.

Permission is granted to anyone to use this software for any purpose, including commercial applications, and to alter it and redistribute it freely, subject to the following restrictions:

  1. The origin of this software must not be misrepresented; you must not claim that you wrote the original software. If you use this software in a product, an acknowledgment in the product documentation would be appreciated but is not required.

  2. Altered source versions must be plainly marked as such, and must not be misrepresented as being the original software.

  3. This notice may not be removed or altered from any source distribution.
*/
#![allow(dead_code)]

extern crate bindgen;

use std::collections::HashSet;
use std::env;
use std::path::{Path, PathBuf};

/// latest version on github's release page as of time or writing
const LATEST_RAYLIB_VERSION: &str = "5.0.0";
const LATEST_RAYLIB_API_VERSION: &str = "5";

/// The name `ANativeActivity_onCreate` is compiled under inside libraylib.a.
/// Must match `raylib_sys::android` in `src/lib.rs`.
const ANATIVE_ACTIVITY_ON_CREATE_RENAMED: &str = "__sola_anative_activity_on_create";

/// Supported Android targets: (Rust triple, NDK ABI).
const ANDROID_TARGETS: [(&str, &str); 2] = [
    ("aarch64-linux-android", "arm64-v8a"),
    ("x86_64-linux-android", "x86_64"),
];

#[derive(Debug)]
struct IgnoreMacros(HashSet<String>);

impl bindgen::callbacks::ParseCallbacks for IgnoreMacros {
    fn will_parse_macro(&self, name: &str) -> bindgen::callbacks::MacroParsingBehavior {
        if self.0.contains(name) {
            bindgen::callbacks::MacroParsingBehavior::Ignore
        } else {
            bindgen::callbacks::MacroParsingBehavior::Default
        }
    }
}
#[cfg(feature = "nobuild")]
fn build_with_cmake(_src_path: &str) {}

#[cfg(not(feature = "nobuild"))]
fn build_with_cmake(src_path: &str) {
    // CMake uses different lib directories on different systems.
    // I do not know how CMake determines what directory to use,
    // so we will check a few possibilities and use whichever is present.
    fn join_cmake_lib_directory(path: PathBuf) -> PathBuf {
        let possible_cmake_lib_directories = ["lib", "lib64", "lib32"];
        for lib_directory in &possible_cmake_lib_directories {
            let lib_path = path.join(lib_directory);
            if lib_path.exists() {
                return lib_path;
            }
        }
        path
    }

    let target = env::var("TARGET").expect("Cargo build scripts always have TARGET");

    let (platform, platform_os) = platform_from_target(&target);
    configure_windows_cmake_generator();
    configure_windows_emscripten_wrappers(&target);

    let mut conf = cmake::Config::new(src_path);
    let mut builder;
    let profile;
    #[cfg(debug_assertions)]
    {
        builder = conf.profile("Debug");
        builder = builder.define("CMAKE_BUILD_TYPE", "Debug");
        profile = "Debug";
    }

    #[cfg(not(debug_assertions))]
    {
        builder = conf.profile("Release");
        builder = builder.define("CMAKE_BUILD_TYPE", "Release");
        profile = "Release";
    }

    builder
        .define("BUILD_EXAMPLES", "OFF")
        .define("CMAKE_BUILD_TYPE", profile);

    // Keep the C build's macOS deployment target aligned with Rust's link
    // target to avoid version-mismatch warnings and linkage issues on newer
    // SDKs (e.g. GitHub macOS runners).
    if platform_os == PlatformOS::OSX {
        if let Ok(ver) = env::var("MACOSX_DEPLOYMENT_TARGET") {
            builder.define("CMAKE_OSX_DEPLOYMENT_TARGET", ver);
        }
    }

    // On Windows, cc-rs represents emsdk's batch-file compilers as
    // `cmd /c emcc.bat`. The cmake crate appends those wrapper args to
    // CMAKE_C_FLAGS, which makes clang see `/c` and `emcc.bat` as input
    // files. Defining the flags here keeps raylib's CMake build on the
    // emscripten toolchain without leaking Windows shell wrapper details.
    if platform == Platform::Web && cfg!(windows) {
        let cflags = emscripten_cmake_flags();
        builder
            .define("CMAKE_C_FLAGS", &cflags)
            .define("CMAKE_CXX_FLAGS", &cflags)
            .define("CMAKE_ASM_FLAGS", &cflags);
    }

    // Enable raylib's `SUPPORT_CUSTOM_FRAME_CONTROL` so the user drives
    // `SwapScreenBuffer`, `PollInputEvents`, and frame timing manually.
    //
    // Same reasoning as `noscreenshot`: pre-define the macro on the C compile
    // line via `cflag` rather than going through CMake's `CUSTOMIZE_BUILD`
    // switch. `CUSTOMIZE_BUILD=ON` defines `EXTERNAL_CONFIG_FLAGS`, which
    // makes raylib's `config.h` skip every other `SUPPORT_*` default and
    // breaks rendering (issue #40). Pre-defining the single macro lets
    // `config.h`'s `#ifndef` guard short-circuit while everything else flows
    // through normally. Before this fix the feature compiled but had no
    // effect, since `builder.define` only reaches the compiler under
    // `CUSTOMIZE_BUILD`.
    #[cfg(feature = "custom_frame_control")]
    builder.cflag("-DSUPPORT_CUSTOM_FRAME_CONTROL=1");

    // Pin the audio device rate. `raudio.c` guards `AUDIO_DEVICE_SAMPLE_RATE`
    // with `#ifndef` and defaults it to 0, which miniaudio reads as "the
    // device's native rate" (44.1 kHz or 48 kHz depending on the hardware,
    // the sound server or the browser). Pre-defining it here, the same way
    // as `SUPPORT_CUSTOM_FRAME_CONTROL`, makes the callback rate fixed on
    // every platform; miniaudio converts to the hardware rate itself.
    #[cfg(feature = "audio_48khz")]
    builder.cflag("-DAUDIO_DEVICE_SAMPLE_RATE=48000");

    // Build raylib's FLAC decoder, which `config.h` turns off by default.
    #[cfg(feature = "audio_flac")]
    builder.cflag("-DSUPPORT_FILEFORMAT_FLAC=1");

    // Enable wayland cmake flag if feature is specified. raylib 6.0 renamed
    // the knob from USE_WAYLAND (gone) to GLFW_BUILD_WAYLAND.
    #[cfg(feature = "wayland")]
    {
        builder.define("GLFW_BUILD_WAYLAND", "ON");
        builder.define("USE_EXTERNAL_GLFW", "ON"); // Necessary for wayland support in my testing
    }

    // Scope implementing flags for forcing OpenGL version
    // See all possible flags at https://github.com/raysan5/raylib/wiki/CMake-Build-Options
    {
        #[cfg(feature = "opengl_33")]
        builder.define("OPENGL_VERSION", "3.3");

        #[cfg(feature = "opengl_21")]
        builder.define("OPENGL_VERSION", "2.1");

        // #[cfg(feature = "opengl_11")]
        // builder.define("OPENGL_VERSION", "1.1");

        #[cfg(feature = "opengl_es_20")]
        {
            builder.define("OPENGL_VERSION", "ES 2.0");
            link_desktop_gles(&platform);
        }

        #[cfg(feature = "opengl_es_30")]
        {
            builder.define("OPENGL_VERSION", "ES 3.0");
            link_desktop_gles(&platform);
        }

        // raylib 6.0 CPU rasterizer (rlsw). Also implicitly enabled by
        // PLATFORM=Memory; we don't need to set it here in that case
        // because raylib's CMake flips OPENGL_VERSION=Software itself.
        #[cfg(all(feature = "software_render", not(feature = "platform_memory")))]
        builder.define("OPENGL_VERSION", "Software");

        // Once again felt this was necessary incase a default was changed :)
        #[cfg(not(any(
            feature = "opengl_33",
            feature = "opengl_21",
            // feature = "opengl_11",
            feature = "opengl_es_20",
            feature = "opengl_es_30",
            feature = "software_render",
            feature = "platform_memory"
        )))]
        builder.define("OPENGL_VERSION", "OFF");
    }

    // Disable raylib's built-in F12-screenshot keybind.
    //
    // raylib's `config.h` guards `SUPPORT_SCREEN_CAPTURE` behind
    // `#ifndef SUPPORT_SCREEN_CAPTURE / #define ... 1`, and the F12 handler in
    // rcore.c gates on `#if SUPPORT_SCREEN_CAPTURE`. Predefining the macro to
    // 0 on the C command line short-circuits the `#ifndef`, leaves it at 0,
    // and skips the handler.
    //
    // Why not the `CUSTOMIZE_BUILD=ON` route raylib's CMake exposes? That
    // switch also defines `EXTERNAL_CONFIG_FLAGS`, which makes `config.h`
    // skip its entire defaults block; every `SUPPORT_*` becomes undefined.
    // Rendering, the rtextures module, and Wayland window mapping all break
    // (issue #40). Going through `cflag` keeps every other default intact.
    #[cfg(feature = "noscreenshot")]
    builder.cflag("-DSUPPORT_SCREEN_CAPTURE=0");

    match platform {
        Platform::Desktop => {
            // `platform_memory` wins over everything else on desktop —
            // it's a full backend swap (no window, framebuffer in RAM).
            #[cfg(feature = "platform_memory")]
            {
                conf.define("PLATFORM", "Memory")
            }
            #[cfg(all(feature = "sdl", not(feature = "platform_memory")))]
            {
                // We link SDL after the build by reading raylib's own
                // resolved choice from the generated config file. See
                // emit_sdl_link_lib().
                conf.define("PLATFORM", "SDL")
            }
            #[cfg(not(any(feature = "sdl", feature = "platform_memory")))]
            {
                conf.define("PLATFORM", "Desktop")
            }
        }
        Platform::Web => {
            #[cfg(feature = "platform_web_rgfw")]
            {
                conf.define("PLATFORM", "WebRGFW")
            }
            #[cfg(not(feature = "platform_web_rgfw"))]
            {
                conf.define("PLATFORM", "Web")
            }
        }
        Platform::RPI => conf.define("PLATFORM", "Raspberry Pi"),
        Platform::Android => {
            // https://developer.android.com/ndk/guides/cmake#command-line_1
            // https://cmake.org/cmake/help/v3.31/manual/cmake-toolchains.7.html#cross-compiling-for-android-with-the-ndk
            //
            // The consumer sets the per-API clang wrapper as its cargo linker
            // (e.g. `aarch64-linux-android28-clang`); this arm only drives
            // the C side. See `book/src/android.md`.
            let ndk = android_ndk_root();
            let api = android_api_level();
            let toolchain_file = ndk.join("build/cmake/android.toolchain.cmake");
            let abi = android_abi(&target);
            // The NDK's `android_native_app_glue.c`, which raylib compiles
            // into libraylib.a, defines `ANativeActivity_onCreate`, the
            // symbol the framework looks up after loading the app's .so. A
            // Rust cdylib's version script hides every symbol that comes
            // from a static archive, and lld lets that script override
            // `--export-dynamic-symbol`, so the glue's own definition never
            // gets exported. Renaming it lets the consumer re-export it from
            // a `#[no_mangle]` Rust forwarder, which the version script keeps
            // (see `raylib_sys::android`).
            conf.cflag(format!(
                "-DANativeActivity_onCreate={ANATIVE_ACTIVITY_ON_CREATE_RENAMED}"
            ))
            .define("CMAKE_SYSTEM_NAME", "Android")
            .define("PLATFORM", "Android")
            .define("CMAKE_SYSTEM_VERSION", api.to_string())
            .define("ANDROID_ABI", abi)
            .define("CMAKE_ANDROID_ARCH_ABI", abi)
            .define("CMAKE_ANDROID_NDK", &ndk)
            .define("ANDROID_PLATFORM", format!("android-{api}"))
            .define("CMAKE_TOOLCHAIN_FILE", &toolchain_file)
        }
    };

    let dst = conf.build();
    let dst_lib = join_cmake_lib_directory(dst);
    #[cfg(all(feature = "sdl", not(feature = "platform_memory")))]
    if platform == Platform::Desktop {
        emit_sdl_link_lib(&dst_lib);
    }
    // on windows copy the static library to the proper file name
    if platform_os == PlatformOS::Windows {
        if Path::new(&dst_lib.join("raylib.lib")).exists() {
            // DO NOTHING
        } else if Path::new(&dst_lib.join("raylib_static.lib")).exists() {
            std::fs::copy(
                dst_lib.join("raylib_static.lib"),
                dst_lib.join("raylib.lib"),
            )
            .expect("failed to create windows library");
        } else if Path::new(&dst_lib.join("libraylib_static.a")).exists() {
            std::fs::copy(
                dst_lib.join("libraylib_static.a"),
                dst_lib.join("libraylib.a"),
            )
            .expect("failed to create windows library");
        } else if Path::new(&dst_lib.join("libraylib.a")).exists() {
            // DO NOTHING
        } else {
            panic!("failed to create windows library");
        }
    } // on web copy libraylib.bc to libraylib.a
    if platform == Platform::Web && !Path::new(&dst_lib.join("libraylib.a")).exists() {
        std::fs::copy(dst_lib.join("libraylib.bc"), dst_lib.join("libraylib.a"))
            .expect("failed to create wasm library");
    }
    // println!("cmake build {}", c.display());
    println!("cargo:rustc-link-search=native={}", dst_lib.display());
    if platform == Platform::Android {
        println!("cargo:rustc-link-lib=log");
        println!("cargo:rustc-link-lib=android");
        println!("cargo:rustc-link-lib=EGL");
        // libGLESv3 has the ES 2 functions too, libGLESv2 lacks the ES 3 ones.
        #[cfg(feature = "opengl_es_30")]
        println!("cargo:rustc-link-lib=GLESv3");
        #[cfg(not(feature = "opengl_es_30"))]
        println!("cargo:rustc-link-lib=GLESv2");
        println!("cargo:rustc-link-lib=OpenSLES");
        println!("cargo:rustc-link-lib=c");
        println!("cargo:rustc-link-lib=m");
    }
}

/// Link the OpenGL ES library of a desktop. Android's is linked with the rest
/// of its system libraries, and on the web emscripten brings its own.
#[cfg(any(feature = "opengl_es_20", feature = "opengl_es_30"))]
fn link_desktop_gles(platform: &Platform) {
    if !matches!(platform, Platform::Web | Platform::Android) {
        println!("cargo:rustc-link-lib=GLESv2");
        println!("cargo:rustc-link-lib=GLdispatch");
    }
}

/// Link the SDL version raylib actually built against.
///
/// raylib's CMake prefers SDL3 via find_package() and falls back to SDL2,
/// then records that choice in the generated `raylib-config.cmake` as a
/// `find_dependency(SDL3 ...)` or `find_dependency(SDL2 ...)` line. Reading
/// it back mirrors raylib's resolution on every platform without relying on
/// pkg-config (which Windows does not ship). We also try to emit the library
/// search path when CMake found SDL in a non-standard prefix (e.g.
/// Homebrew/Linuxbrew), so the final Rust link step can locate it.
#[cfg(all(feature = "sdl", not(feature = "platform_memory")))]
fn emit_sdl_link_lib(dst_lib: &Path) {
    let config = dst_lib.join("cmake/raylib/raylib-config.cmake");
    let contents = std::fs::read_to_string(&config).unwrap_or_else(|e| {
        panic!(
            "failed to read raylib's generated config at {} to determine the \
             SDL version it linked: {e}",
            config.display()
        )
    });
    let sdl_pkg = if contents.contains("find_dependency(SDL3") {
        println!("cargo:rustc-link-lib=SDL3");
        "SDL3"
    } else if contents.contains("find_dependency(SDL2") {
        println!("cargo:rustc-link-lib=SDL2");
        "SDL2"
    } else {
        panic!(
            "raylib was built with PLATFORM=SDL but its config at {} records \
             neither SDL3 nor SDL2",
            config.display()
        );
    };

    if let Some(lib_dir) = find_sdl_link_search_dir(dst_lib, sdl_pkg) {
        println!("cargo:rustc-link-search=native={}", lib_dir.display());
    }
}

#[cfg(all(feature = "sdl", not(feature = "platform_memory")))]
fn find_sdl_link_search_dir(dst_lib: &Path, sdl_pkg: &str) -> Option<PathBuf> {
    use std::process::Command;

    // Try to derive the lib dir from CMake's <PKG>_DIR cache entry, e.g.
    // /prefix/lib/cmake/SDL3 -> /prefix/lib. CMake may find SDL in a prefix
    // that isn't on the default linker search path (Homebrew/Linuxbrew).
    if let Some(build_root) = dst_lib.parent() {
        let cache = build_root.join("build/CMakeCache.txt");
        if let Ok(cache_contents) = std::fs::read_to_string(&cache) {
            let needle = format!("{sdl_pkg}_DIR:PATH=");
            if let Some(line) = cache_contents.lines().find(|l| l.starts_with(&needle)) {
                let dir = PathBuf::from(line.trim_start_matches(&needle));
                if let Some(lib_dir) = sdl_lib_dir_from_cmake_dir(&dir, sdl_pkg) {
                    return Some(lib_dir);
                }
            }
        }
    }

    // Fall back to pkg-config (helpful on Unix when it knows about SDL).
    let pkg = if sdl_pkg == "SDL3" { "sdl3" } else { "sdl2" };
    if let Ok(out) = Command::new("pkg-config")
        .args(["--libs-only-L", pkg])
        .output()
    {
        if out.status.success() {
            let stdout = String::from_utf8_lossy(&out.stdout);
            for token in stdout.split_whitespace() {
                if let Some(path) = token.strip_prefix("-L") {
                    let p = PathBuf::from(path);
                    if p.is_dir() {
                        return Some(p);
                    }
                }
            }
        }
    }

    None
}

#[cfg(all(feature = "sdl", not(feature = "platform_memory")))]
fn sdl_lib_dir_from_cmake_dir(cmake_dir: &Path, sdl_pkg: &str) -> Option<PathBuf> {
    // Typical layouts: <prefix>/lib/cmake/SDL3 or <prefix>/lib64/cmake/SDL3.
    let lib_names: &[&str] = if sdl_pkg == "SDL3" {
        &["libSDL3.so", "libSDL3.dylib", "SDL3.lib"]
    } else {
        &["libSDL2.so", "libSDL2.dylib", "SDL2.lib"]
    };

    let mut cur = cmake_dir.to_path_buf();
    for _ in 0..4 {
        if !cur.pop() {
            break;
        }
        for name in lib_names {
            if cur.join(name).exists() {
                return Some(cur.clone());
            }
        }
    }
    None
}

fn gen_bindings() {
    let target = env::var("TARGET").expect("Cargo build scripts always have TARGET");
    let (platform, os) = platform_from_target(&target);

    let plat = match platform {
        Platform::Desktop => {
            #[cfg(feature = "platform_memory")]
            {
                "-DPLATFORM_MEMORY"
            }
            #[cfg(not(feature = "platform_memory"))]
            {
                "-DPLATFORM_DESKTOP"
            }
        }
        Platform::RPI => "-DPLATFORM_RPI",
        Platform::Android => "-DPLATFORM_ANDROID",
        Platform::Web => {
            #[cfg(feature = "platform_web_rgfw")]
            {
                "-DPLATFORM_WEB_RGFW"
            }
            #[cfg(not(feature = "platform_web_rgfw"))]
            {
                "-DPLATFORM_WEB"
            }
        }
    };

    let ignored_macros = IgnoreMacros(
        vec![
            "FP_INFINITE".into(),
            "FP_NAN".into(),
            "FP_NORMAL".into(),
            "FP_SUBNORMAL".into(),
            "FP_ZERO".into(),
            "IPPORT_RESERVED".into(),
        ]
        .into_iter()
        .collect(),
    );

    let mut builder = bindgen::Builder::default()
        .header("binding/binding.h")
        .rustified_enum(".+")
        .clang_arg("-std=c99")
        // Point clang at the submoduled raylib headers. Without this, clang
        // falls back to a system-installed raylib.h (e.g. /usr/include) when
        // raygui.h does `#include "raylib.h"`, which silently generates
        // bindings against the wrong version.
        .clang_arg("-I./raylib/src")
        .clang_arg(plat)
        .parse_callbacks(Box::new(ignored_macros));

    if platform == Platform::Desktop && os == PlatformOS::Windows {
        // odd workaround for booleans being broken
        builder = builder.clang_arg("-D__STDC__");
    }

    if platform == Platform::Web {
        builder = builder
            .clang_arg("-fvisibility=default")
            .clang_arg("--target=wasm32-emscripten");
        if let Some(sysroot) = emscripten_sysroot() {
            builder = builder
                .clang_arg(format!("--sysroot={}", sysroot.display()))
                .clang_arg(format!("-I{}", sysroot.join("include").display()));
        }
    }

    // Android: libclang has to parse against the NDK's sysroot (bionic and
    // the GLES headers rlgl includes), plus the toolchain's own builtin
    // headers (stdarg.h and friends), which the sysroot doesn't carry.
    if platform == Platform::Android {
        let ndk = android_ndk_root();
        let toolchain = android_toolchain(&ndk);
        let sysroot = toolchain.join("sysroot");
        builder = builder
            .clang_arg(format!("--target={}", android_clang_target(&target)))
            .clang_arg(format!("--sysroot={}", sysroot.display()));
        if let Some(inc) = android_clang_builtin_include(&toolchain) {
            builder = builder.clang_arg(format!("-isystem{}", inc.display()));
        }
    }

    // Build
    let bindings = builder.generate().expect("Unable to generate bindings");

    let out_path = PathBuf::from(env::var("OUT_DIR").unwrap());
    bindings
        .write_to_file(out_path.join("bindings.rs"))
        .expect("Couldn't write bindings!");
}

fn gen_rgui() {
    // Compile the code and link with cc crate. `raygui.h` does
    // `#include "raylib.h"`, so we need the submoduled raylib src on the
    // include path — otherwise cc falls back to a system install (and
    // fails outright on machines that don't have one, e.g. CI runners).
    #[cfg(target_os = "windows")]
    {
        cc::Build::new()
            .files(vec!["binding/rgui_wrapper.cpp", "binding/utils_log.cpp"])
            .include("binding")
            .include("raylib/src")
            .warnings(false)
            // .flag("-std=c99")
            .extra_warnings(false)
            .compile("rgui");
    }
    #[cfg(not(target_os = "windows"))]
    {
        cc::Build::new()
            .files(vec!["binding/rgui_wrapper.c", "binding/utils_log.c"])
            .include("binding")
            .include("raylib/src")
            .warnings(false)
            // .flag("-std=c99")
            .extra_warnings(false)
            .compile("rgui");
    }
}

fn configure_windows_emscripten_wrappers(target: &str) {
    if !target.contains("wasm32-unknown-emscripten") || !cfg!(windows) {
        return;
    }

    let Some(root) = emscripten_root() else {
        return;
    };

    set_env_if_missing("EMCMAKE", root.join("emcmake.bat"));
    set_env_if_missing("EMMAKE", root.join("emmake.bat"));
}

fn configure_windows_cmake_generator() {
    if !cfg!(windows) || env::var_os("CMAKE_GENERATOR").is_some() {
        return;
    }

    if command_exists("ninja") {
        env::set_var("CMAKE_GENERATOR", "Ninja");
    }
}

/// Inject the MSVC env vars into the build environment for Windows builds.
fn configure_windows_msvc_env(target: &str) {
    if !cfg!(windows) || target.contains("wasm") || !target.contains("msvc") {
        return;
    }

    if env::var_os("INCLUDE").is_some() {
        return;
    }

    let Some(tool) = cc::windows_registry::find_tool(target, "cl.exe") else {
        println!("cargo:warning=could not locate the MSVC toolchain; set up vcvars manually if the build fails");
        return;
    };

    for (key, value) in tool.get_envs() {
        if key.to_string_lossy().eq_ignore_ascii_case("path") {
            let mut combined = value.to_os_string();
            if let Some(existing) = env::var_os("PATH") {
                #[cfg(windows)]
                combined.push(";");
                #[cfg(not(windows))]
                combined.push(":");
                combined.push(existing);
            }
            env::set_var("PATH", combined);
        } else {
            env::set_var(key, value);
        }
    }
}

fn command_exists(name: &str) -> bool {
    env::var_os("PATH")
        .and_then(|paths| {
            env::split_paths(&paths)
                .map(|path| path.join(name))
                .find(|path| {
                    path.is_file()
                        || path.with_extension("exe").is_file()
                        || path.with_extension("bat").is_file()
                        || path.with_extension("cmd").is_file()
                })
        })
        .is_some()
}

fn set_env_if_missing(name: &str, value: PathBuf) {
    if env::var_os(name).is_some() || !value.exists() {
        return;
    }
    env::set_var(name, value);
}

fn emscripten_cmake_flags() -> String {
    "-fwasm-exceptions -sSUPPORT_LONGJMP=wasm".to_string()
}

fn emscripten_sysroot() -> Option<PathBuf> {
    emscripten_root()
        .map(|root| root.join("cache").join("sysroot"))
        .filter(|path| path.join("include").exists())
}

fn emscripten_root() -> Option<PathBuf> {
    if let Some(path) = env::var_os("EMSCRIPTEN") {
        let path = PathBuf::from(path);
        if path.exists() {
            return Some(path);
        }
    }

    if let Some(path) = env::var_os("EMSDK") {
        let path = PathBuf::from(path).join("upstream").join("emscripten");
        if path.exists() {
            return Some(path);
        }
    }

    #[cfg(windows)]
    {
        if let Some(profile) = env::var_os("USERPROFILE") {
            let path = PathBuf::from(profile)
                .join(".local")
                .join("share")
                .join("emsdk")
                .join("upstream")
                .join("emscripten");
            if path.exists() {
                return Some(path);
            }
        }
    }

    #[cfg(not(windows))]
    {
        if let Some(home) = env::var_os("HOME") {
            let path = PathBuf::from(home)
                .join(".local")
                .join("share")
                .join("emsdk")
                .join("upstream")
                .join("emscripten");
            if path.exists() {
                return Some(path);
            }
        }
    }

    None
}

#[cfg(feature = "nobuild")]
fn link(_platform: Platform, _platform_os: PlatformOS) {}

#[cfg(not(feature = "nobuild"))]
fn link(platform: Platform, platform_os: PlatformOS) {
    match platform_os {
        PlatformOS::Windows => {
            println!("cargo:rustc-link-lib=dylib=winmm");
            println!("cargo:rustc-link-lib=dylib=gdi32");
            println!("cargo:rustc-link-lib=dylib=user32");
            println!("cargo:rustc-link-lib=dylib=shell32");
        }
        PlatformOS::Linux => {
            // X11 linking
            #[cfg(not(feature = "wayland"))]
            {
                println!("cargo:rustc-link-search=/usr/local/lib");
                println!("cargo:rustc-link-lib=X11");
            }

            // Wayland linking
            #[cfg(feature = "wayland")]
            {
                println!("cargo:rustc-link-search=/usr/local/lib");
                println!("cargo:rustc-link-lib=wayland-client");
                println!("cargo:rustc-link-lib=glfw"); // Link against locally installed glfw
            }
        }
        PlatformOS::OSX => {
            println!("cargo:rustc-link-search=native=/usr/local/lib");
            println!("cargo:rustc-link-lib=framework=OpenGL");
            println!("cargo:rustc-link-lib=framework=Cocoa");
            println!("cargo:rustc-link-lib=framework=IOKit");
            println!("cargo:rustc-link-lib=framework=CoreFoundation");
            println!("cargo:rustc-link-lib=framework=CoreVideo");
            println!("cargo:rustc-link-lib=framework=QuartzCore");
        }
        _ => (),
    }
    if platform == Platform::Web {
        // Nothing to do here. The link flags raylib needs (USE_GLFW,
        // ASYNCIFY, SUPPORT_LONGJMP, FORCE_FILESYSTEM,
        // EXPORTED_RUNTIME_METHODS, ALLOW_MEMORY_GROWTH) have to live in
        // the consumer's `.cargo/config.toml`: cargo silently drops
        // `cargo:rustc-link-arg` from rlib build scripts. See
        // `book/src/web.md` and `examples/.cargo/config.toml`.
    } else if platform == Platform::RPI {
        println!("cargo:rustc-link-search=/opt/vc/lib");
        println!("cargo:rustc-link-lib=bcm_host");
        println!("cargo:rustc-link-lib=brcmEGL");
        println!("cargo:rustc-link-lib=brcmGLESv2");
        println!("cargo:rustc-link-lib=vcos");
    }

    println!("cargo:rustc-link-lib=static=raylib");
}

#[cfg(not(feature = "nobuild"))]
fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=./binding/binding.h");
    emit_env_change_triggers();
    let target = env::var("TARGET").expect("Cargo build scripts always have TARGET");

    configure_windows_msvc_env(&target);

    let (platform, platform_os) = platform_from_target(&target);

    let raylib_src = "./raylib";
    if is_directory_empty(raylib_src) {
        panic!("raylib source does not exist in: `raylib-sys/raylib`. Please copy it in");
    }
    if platform == Platform::Android {
        configure_android_cc_env(&target);
    }
    build_with_cmake(raylib_src);

    gen_bindings();

    if platform == Platform::Android {
        build_android_glue();
    }

    link(platform, platform_os);

    gen_rgui();
}

#[cfg(feature = "nobuild")]
fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=./binding/binding.h");
    emit_env_change_triggers();
    let target = env::var("TARGET").expect("Cargo build scripts always have TARGET");

    configure_windows_msvc_env(&target);

    if target.contains("wasm32-unknown-emscripten") {
        if let Err(e) = env::var("EMCC_CFLAGS") {
            if e == std::env::VarError::NotPresent {
                panic!("\nYou must have to set EMCC_CFLAGS yourself to compile for WASM.\n{}{}\"\n",{
                    #[cfg(target_family = "windows")]
                    {"set EMCC_CFLAGS="}
                    #[cfg(not(target_family = "windows"))]
                    {"export EMCC_CFLAGS="}
                },"\"-O3 -sUSE_GLFW=3 -sASSERTIONS=1 -sWASM=1 -sASYNCIFY -sGL_ENABLE_GET_PROC_ADDRESS=1\"");
            } else {
                panic!("\nError regarding EMCC_CFLAGS: {:?}\n", e);
            }
        }
    }

    #[cfg(feature = "bindgen")]
    gen_bindings();

    gen_rgui();
}

/// The Android API level the C side compiles against (the app's minSdk).
///
/// A bare Rust triple like `aarch64-linux-android` carries no API level, so it
/// comes from `ANDROID_API_LEVEL`, defaulting to 28. Rust's std calls bionic
/// functions (such as `getrandom`) that only exist from API 28, and a
/// library that imports a symbol newer than the device's API fails to load.
/// Keep it equal to the API level of the consumer's linker.
fn android_api_level() -> u32 {
    match env::var("ANDROID_API_LEVEL") {
        Ok(v) => v
            .trim()
            .parse()
            .unwrap_or_else(|_| panic!("ANDROID_API_LEVEL={} is not a number", v)),
        Err(_) => 28,
    }
}

/// The NDK ABI name for a Rust Android target. The clang target (without
/// the API level) is the same string as the Rust triple for both.
fn android_abi(target: &str) -> &'static str {
    ANDROID_TARGETS
        .iter()
        .find(|(triple, _)| *triple == target)
        .map(|(_, abi)| *abi)
        .unwrap_or_else(|| {
            panic!(
                "unsupported Android target {}: expected aarch64-linux-android or \
                 x86_64-linux-android",
                target
            )
        })
}

/// The NDK clang target for a Rust Android target, including the API level
/// (e.g. `aarch64-linux-android28`).
fn android_clang_target(target: &str) -> String {
    format!("{}{}", target, android_api_level())
}

/// Finds the NDK: `ANDROID_NDK_HOME`, then `ANDROID_NDK_ROOT`, then the
/// newest `ndk/<version>` under `ANDROID_HOME` or `ANDROID_SDK_ROOT`. Looked up
/// once per build script run.
fn android_ndk_root() -> PathBuf {
    static NDK: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
    NDK.get_or_init(find_android_ndk).clone()
}

fn find_android_ndk() -> PathBuf {
    let is_ndk = |p: &Path| p.join("build/cmake/android.toolchain.cmake").is_file();
    for key in ["ANDROID_NDK_HOME", "ANDROID_NDK_ROOT"] {
        if let Ok(v) = env::var(key) {
            let p = PathBuf::from(&v);
            if is_ndk(&p) {
                return p;
            }
            panic!(
                "{}={} is not an Android NDK (no build/cmake/android.toolchain.cmake)",
                key, v
            );
        }
    }
    for key in ["ANDROID_HOME", "ANDROID_SDK_ROOT"] {
        let Ok(sdk) = env::var(key) else { continue };
        let Ok(entries) = std::fs::read_dir(Path::new(&sdk).join("ndk")) else {
            continue;
        };
        let newest = entries
            .flatten()
            .map(|e| e.path())
            .filter(|p| is_ndk(p))
            .max_by_key(|p| ndk_revision(p));
        if let Some(p) = newest {
            return p;
        }
    }
    panic!(
        "could not find the Android NDK: set ANDROID_NDK_HOME, or install an NDK \
         under $ANDROID_HOME/ndk/"
    );
}

/// The NDK's `Pkg.Revision` from `source.properties`, as comparable numbers.
fn ndk_revision(ndk: &Path) -> Vec<u32> {
    std::fs::read_to_string(ndk.join("source.properties"))
        .ok()
        .and_then(|s| {
            s.lines()
                .find_map(|l| l.strip_prefix("Pkg.Revision").map(str::to_owned))
        })
        .map(|v| {
            v.trim_start_matches([' ', '='])
                .split('.')
                .filter_map(|n| n.trim().parse().ok())
                .collect()
        })
        .unwrap_or_default()
}

/// `<ndk>/toolchains/llvm/prebuilt/<host>`.
fn android_toolchain(ndk: &Path) -> PathBuf {
    let host = if cfg!(windows) {
        "windows-x86_64"
    } else if cfg!(target_os = "macos") {
        "darwin-x86_64"
    } else {
        "linux-x86_64"
    };
    ndk.join("toolchains/llvm/prebuilt").join(host)
}

/// clang's builtin headers in the NDK toolchain (`lib/clang/<ver>/include`).
fn android_clang_builtin_include(toolchain: &Path) -> Option<PathBuf> {
    std::fs::read_dir(toolchain.join("lib/clang"))
        .ok()?
        .flatten()
        .map(|e| e.path().join("include"))
        .filter(|p| p.is_dir())
        .max()
}

/// Points cc-rs (used directly, and by the cmake crate) at the NDK's clang
/// wrappers for this target and API level, unless the consumer already set
/// `CC_<target>` / `CXX_<target>` / `AR_<target>`. cc-rs would otherwise look
/// for an `aarch64-linux-android-clang` on PATH, which the NDK doesn't ship.
fn configure_android_cc_env(target: &str) {
    let bin = android_toolchain(&android_ndk_root()).join("bin");
    let clang = android_clang_target(target);
    // The per-API clang wrappers are shell scripts, `.cmd` files on Windows.
    let (wrapper_ext, exe_ext) = if cfg!(windows) {
        (".cmd", ".exe")
    } else {
        ("", "")
    };
    let env_suffix = target.replace('-', "_");
    set_env_if_missing(
        &format!("CC_{}", env_suffix),
        bin.join(format!("{}-clang{}", clang, wrapper_ext)),
    );
    set_env_if_missing(
        &format!("CXX_{}", env_suffix),
        bin.join(format!("{}-clang++{}", clang, wrapper_ext)),
    );
    set_env_if_missing(
        &format!("AR_{}", env_suffix),
        bin.join(format!("llvm-ar{}", exe_ext)),
    );
}

/// Compiles `src/android_glue.c` (the asset manager and data path
/// accessors) into a static library that resolves `GetAndroidApp` from
/// libraylib.a.
fn build_android_glue() {
    println!("cargo:rerun-if-changed=src/android_glue.c");
    cc::Build::new()
        .include(android_ndk_root().join("sources/android/native_app_glue"))
        .file("src/android_glue.c")
        .compile("sola_android_glue");
}

fn emit_env_change_triggers() {
    for name in [
        "ANDROID_API_LEVEL",
        "ANDROID_HOME",
        "ANDROID_NDK_HOME",
        "ANDROID_NDK_ROOT",
        "ANDROID_SDK_ROOT",
        "CMAKE_GENERATOR",
        "EMCC_CFLAGS",
        "EMCMAKE",
        "EMMAKE",
        "EMSDK",
        "EMSCRIPTEN",
        "HOME",
        "OS",
        "PATH",
        "USERPROFILE",
    ] {
        println!("cargo:rerun-if-env-changed={name}");
    }
}

#[must_use]
/// returns false if the directory does not exist
fn is_directory_empty(path: &str) -> bool {
    match std::fs::read_dir(path) {
        Ok(mut dir) => dir.next().is_none(),
        Err(_) => true,
    }
}

// run_command runs a command to completion or panics. Used for running curl and powershell.
fn run_command(cmd: &str, args: &[&str]) {
    use std::process::Command;
    match Command::new(cmd).args(args).output() {
        Ok(output) => {
            if !output.status.success() {
                let error = std::str::from_utf8(&output.stderr).unwrap();
                panic!("Command '{}' failed: {}", cmd, error);
            }
        }
        Err(error) => {
            panic!("Error running command '{}': {:#}", cmd, error);
        }
    }
}

fn platform_from_target(target: &str) -> (Platform, PlatformOS) {
    let platform = if target.contains("wasm") {
        Platform::Web
    } else if target.contains("armv7-unknown-linux") {
        Platform::RPI
    } else if target.contains("android") {
        Platform::Android
    } else {
        Platform::Desktop
    };

    let platform_os = if platform == Platform::Desktop {
        // Determine PLATFORM_OS in case PLATFORM_DESKTOP selected
        if env::var("OS")
            .unwrap_or("".to_owned())
            .contains("Windows_NT")
            || env::var("TARGET")
                .unwrap_or("".to_owned())
                .contains("windows")
        {
            // No uname.exe on MinGW!, but OS=Windows_NT on Windows!
            // ifeq ($(UNAME),Msys) -> Windows
            PlatformOS::Windows
        } else {
            let un: &str = &uname();
            match un {
                "Linux" => PlatformOS::Linux,
                "FreeBSD" => PlatformOS::BSD,
                "OpenBSD" => PlatformOS::BSD,
                "NetBSD" => PlatformOS::BSD,
                "DragonFly" => PlatformOS::BSD,
                "Darwin" => PlatformOS::OSX,
                _ => panic!("Unknown platform {}", uname()),
            }
        }
    } else if platform == Platform::RPI {
        let un: &str = &uname();
        if un == "Linux" {
            PlatformOS::Linux
        } else {
            PlatformOS::Unknown
        }
    } else {
        PlatformOS::Unknown
    };

    (platform, platform_os)
}

fn uname() -> String {
    use std::process::Command;
    String::from_utf8_lossy(
        &Command::new("uname")
            .output()
            .expect("failed to run uname")
            .stdout,
    )
    .trim()
    .to_owned()
}

#[derive(Clone, Copy, Debug, PartialEq)]
#[allow(clippy::upper_case_acronyms)]
enum Platform {
    Web,
    Desktop,
    Android,
    RPI, // raspberry pi
}

#[derive(Clone, Copy, Debug, PartialEq)]
#[allow(clippy::upper_case_acronyms)]
enum PlatformOS {
    Windows,
    Linux,
    BSD,
    OSX,
    Unknown,
}

#[derive(Debug, PartialEq)]
enum LibType {
    Static,
    _Shared,
}

#[derive(Debug, PartialEq)]
enum BuildMode {
    Release,
    Debug,
}

struct BuildSettings {
    pub platform: Platform,
    pub platform_os: PlatformOS,
    pub bundled_glfw: bool,
}
