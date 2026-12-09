#![allow(non_upper_case_globals)]
#![allow(non_camel_case_types)]
#![allow(non_snake_case)]
#![allow(clippy::approx_constant)]

#[cfg(feature = "bindgen")]
include!(concat!(env!("OUT_DIR"), "/bindings.rs"));

#[cfg(not(feature = "bindgen"))]
include!(env!("RAYLIB_BINDGEN_LOCATION"));

#[cfg(target_os = "macos")]
pub const MAX_MATERIAL_MAPS: u32 = 12;

/// Hooks for running raylib as an Android NativeActivity from a Rust cdylib.
///
/// raylib's `android_main` calls a C `main(argc, argv)` on the app thread,
/// which the cdylib defines with `#[no_mangle]`. The cdylib also has to
/// export `ANativeActivity_onCreate` itself, because the glue's copy is
/// renamed at build time and would be hidden anyway (see `build.rs`):
///
/// ```ignore
/// #[no_mangle]
/// pub unsafe extern "C" fn ANativeActivity_onCreate(
///     activity: *mut std::ffi::c_void,
///     saved_state: *mut std::ffi::c_void,
///     saved_state_size: usize,
/// ) {
///     raylib_sys::android::__sola_anative_activity_on_create(
///         activity, saved_state, saved_state_size,
///     )
/// }
/// ```
#[cfg(target_os = "android")]
pub mod android {
    use std::os::raw::{c_char, c_void};

    extern "C" {
        /// The NDK glue's `ANativeActivity_onCreate`, under the name it is
        /// compiled with. Forward the framework's call to it unchanged.
        pub fn __sola_anative_activity_on_create(
            activity: *mut c_void,
            saved_state: *mut c_void,
            saved_state_size: usize,
        );

        /// The APK's `AAssetManager*`, or null before `android_main` runs.
        pub fn sola_android_asset_manager() -> *mut c_void;

        /// The app's private writable directory (`internalDataPath`) as a
        /// NUL-terminated string, or null before `android_main` runs.
        pub fn sola_android_data_path() -> *const c_char;
    }
}

// TraceLogLevel is bindgen-generated so we can't use `#[default]` on its
// variants; the manual Default impl is the only way to select LOG_INFO here.
#[allow(clippy::derivable_impls)]
impl Default for TraceLogLevel {
    fn default() -> Self {
        TraceLogLevel::LOG_INFO
    }
}
