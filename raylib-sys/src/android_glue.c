// Android-only accessors for the engine side of a NativeActivity app.
//
// raylib's Android platform keeps the `android_app` handed to `android_main`
// and exposes it through `GetAndroidApp()` (rcore_android.c), but doesn't
// declare it in raylib.h. These accessors read the two fields a Rust
// engine needs, so Rust never mirrors the NDK's `android_app` /
// `ANativeActivity` struct layouts. Both return NULL until `android_main` has
// run, which is always before the `main` it calls.
//
// Compiled by build.rs for Android targets only.

#include <android_native_app_glue.h>
#include <stddef.h>

struct android_app *GetAndroidApp(void);

// The APK's AAssetManager, for reading files packed under `assets/`.
void *sola_android_asset_manager(void)
{
    struct android_app *app = GetAndroidApp();
    if (app == NULL || app->activity == NULL) return NULL;
    return (void *)app->activity->assetManager;
}

// The app's private, always-writable storage directory
// (for example /data/user/0/<package>/files).
const char *sola_android_data_path(void)
{
    struct android_app *app = GetAndroidApp();
    if (app == NULL || app->activity == NULL) return NULL;
    return app->activity->internalDataPath;
}
