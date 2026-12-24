// Host test for raylib's Android gamepad slots: feeds input events in through
// the native_app_glue poll source and reads raylib's public gamepad functions.
// Android itself (the looper, input events, Java's InputDevice, the clock) is
// faked below. Run it with scripts/test_android_gamepads.sh.

#include <time.h>

static int FakeClock(clockid_t clock, struct timespec *ts);
#define clock_gettime FakeClock
#include "rcore.c"
#undef clock_gettime

#include <stdio.h>
#include <stdlib.h>

//----------------------------------------------------------------------------------
// Fake Android
//----------------------------------------------------------------------------------
struct AInputEvent {
    int32_t type;
    int32_t source;
    int32_t device;
    int32_t keycode;
    int32_t action;
    float axes[64];
};

#define MAX_EVENTS 64
static struct AInputEvent queue[MAX_EVENTS];
static int queueHead = 0;
static int queueCount = 0;
static int lastHandled = 0;         // What the input callback last returned

static double now = 0.0;            // Seconds
static int presentDevices[16];      // Device ids Android knows about
static int presentCount = 0;
static bool javaThrows = false;     // InputDevice.getDevice() raises
static bool javaAttached = false;   // The game thread already had a JNIEnv
static int attachBalance = 0;
static int localRefs = 0;

static int FakeClock(clockid_t clock, struct timespec *ts)
{
    (void)clock;
    ts->tv_sec = (time_t)now;
    ts->tv_nsec = (long)((now - (double)ts->tv_sec)*1e9);
    return 0;
}

int32_t AInputEvent_getType(const AInputEvent *event) { return event->type; }
int32_t AInputEvent_getSource(const AInputEvent *event) { return event->source; }
int32_t AInputEvent_getDeviceId(const AInputEvent *event) { return event->device; }
int32_t AKeyEvent_getKeyCode(const AInputEvent *event) { return event->keycode; }
int32_t AKeyEvent_getAction(const AInputEvent *event) { return event->action; }
float AMotionEvent_getAxisValue(const AInputEvent *event, int32_t axis, size_t pointer) { (void)pointer; return event->axes[axis]; }
int __android_log_vprint(int prio, const char *tag, const char *fmt, va_list ap) { (void)prio; (void)tag; (void)fmt; (void)ap; return 0; }

static void ProcessEvent(struct android_app *app, struct android_poll_source *source)
{
    (void)source;
    lastHandled = app->onInputEvent(app, &queue[queueHead++]);
}

static struct android_poll_source inputSource = { .process = ProcessEvent };

int ALooper_pollOnce(int timeout, int *fd, int *events, void **data)
{
    (void)timeout; (void)fd; (void)events;
    if (queueHead == queueCount) return ALOOPER_POLL_TIMEOUT;
    *data = &inputSource;
    return LOOPER_ID_INPUT;
}

//----------------------------------------------------------------------------------
// Fake Java: only InputDevice.getDevice(int), null for a device that is gone
//----------------------------------------------------------------------------------
static int fakeClass, fakeMethod, fakeDevice;
static bool pendingException = false;

static void Fail(const char *what, int line)
{
    printf("FAILED line %d: %s\n", line, what);
    exit(1);
}
#define CHECK(cond) do { if (!(cond)) Fail(#cond, __LINE__); } while (0)

static jclass JniFindClass(JNIEnv *env, const char *name)
{
    (void)env;
    CHECK(strcmp(name, "android/view/InputDevice") == 0);
    localRefs++;
    return (jclass)&fakeClass;
}
static jmethodID JniGetStaticMethodID(JNIEnv *env, jclass cls, const char *name, const char *sig)
{
    (void)env;
    CHECK(cls == (jclass)&fakeClass);
    CHECK(strcmp(name, "getDevice") == 0);
    CHECK(strcmp(sig, "(I)Landroid/view/InputDevice;") == 0);
    return (jmethodID)&fakeMethod;
}
static jobject JniCallStaticObjectMethod(JNIEnv *env, jclass cls, jmethodID method, ...)
{
    (void)env; (void)cls;
    CHECK(method == (jmethodID)&fakeMethod);
    CHECK(!pendingException);
    va_list args;
    va_start(args, method);
    int id = va_arg(args, jint);
    va_end(args);
    if (javaThrows) { pendingException = true; return NULL; }
    for (int i = 0; i < presentCount; i++)
    {
        if (presentDevices[i] == id) { localRefs++; return (jobject)&fakeDevice; }
    }
    return NULL;
}
static void JniDeleteLocalRef(JNIEnv *env, jobject ref) { (void)env; if (ref != NULL) localRefs--; }
static jboolean JniExceptionCheck(JNIEnv *env) { (void)env; return pendingException; }
static void JniExceptionClear(JNIEnv *env) { (void)env; pendingException = false; }

static const struct JNINativeInterface jni = {
    .FindClass = JniFindClass,
    .GetStaticMethodID = JniGetStaticMethodID,
    .CallStaticObjectMethod = JniCallStaticObjectMethod,
    .DeleteLocalRef = JniDeleteLocalRef,
    .ExceptionCheck = JniExceptionCheck,
    .ExceptionClear = JniExceptionClear,
};
static JNIEnv jniEnv = &jni;

static jint VmGetEnv(JavaVM *vm, void **env, jint version)
{
    (void)vm; (void)version;
    if (!javaAttached && (attachBalance == 0)) { *env = NULL; return JNI_EDETACHED; }
    *env = &jniEnv;
    return JNI_OK;
}
static jint VmAttach(JavaVM *vm, JNIEnv **env, void *args) { (void)vm; (void)args; attachBalance++; *env = &jniEnv; return JNI_OK; }
static jint VmDetach(JavaVM *vm) { (void)vm; attachBalance--; return JNI_OK; }

static const struct JNIInvokeInterface invoke = {
    .GetEnv = VmGetEnv,
    .AttachCurrentThread = VmAttach,
    .DetachCurrentThread = VmDetach,
};
static JavaVM javaVm = &invoke;

//----------------------------------------------------------------------------------
// Test rig
//----------------------------------------------------------------------------------
static struct android_app app = { 0 };
static ANativeActivity activity = { 0 };

static void Setup(void)
{
    memset(&CORE, 0, sizeof(CORE));
    platform = (PlatformData){ 0 };
    activity.vm = &javaVm;
    app.activity = &activity;
    app.onInputEvent = AndroidInputCallback;
    platform.app = &app;
    platform.appEnabled = true;
    queueHead = queueCount = 0;
    presentCount = 0;
    javaThrows = javaAttached = false;
    attachBalance = localRefs = 0;
    now = 0.0;
}

static void Plug(int device) { presentDevices[presentCount++] = device; }
static void Unplug(int device)
{
    for (int i = 0; i < presentCount; i++)
    {
        if (presentDevices[i] == device) { presentDevices[i] = presentDevices[--presentCount]; return; }
    }
}

static struct AInputEvent *Queue(void)
{
    if (queueHead == queueCount) queueHead = queueCount = 0;
    CHECK(queueCount < MAX_EVENTS);
    queue[queueCount] = (struct AInputEvent){ 0 };
    return &queue[queueCount++];
}

static void Key(int device, int keycode, int action)
{
    struct AInputEvent *event = Queue();
    event->type = AINPUT_EVENT_TYPE_KEY;
    event->source = AINPUT_SOURCE_GAMEPAD | AINPUT_SOURCE_KEYBOARD;
    event->device = device;
    event->keycode = keycode;
    event->action = action;
}
static void Press(int device, int keycode) { Key(device, keycode, AKEY_EVENT_ACTION_DOWN); }
static void Release(int device, int keycode) { Key(device, keycode, AKEY_EVENT_ACTION_UP); }

static void Move(int device, float x, float hatX)
{
    struct AInputEvent *event = Queue();
    event->type = AINPUT_EVENT_TYPE_MOTION;
    event->source = AINPUT_SOURCE_JOYSTICK;
    event->device = device;
    event->axes[AMOTION_EVENT_AXIS_X] = x;
    event->axes[AMOTION_EVENT_AXIS_HAT_X] = hatX;
}

static void Frame(void)
{
    now += 1.0/60.0;
    PollInputEvents();
    // Every poll leaves the Java side as it found it
    CHECK(attachBalance == 0);
    CHECK(localRefs == 0);
    CHECK(!pendingException);
}
static void Wait(double seconds) { for (int i = 0; i < (int)(seconds*60.0); i++) Frame(); }

#define A GAMEPAD_BUTTON_RIGHT_FACE_DOWN
#define B GAMEPAD_BUTTON_RIGHT_FACE_RIGHT

//----------------------------------------------------------------------------------
// Tests
//----------------------------------------------------------------------------------
static void TwoGamepadsKeepTheirOwnSlots(void)
{
    Plug(7);
    Plug(9);
    Press(7, AKEYCODE_BUTTON_A);
    Press(9, AKEYCODE_BUTTON_B);
    Move(7, -0.5f, 0.0f);
    Move(9, 1.0f, 1.0f);
    Frame();

    CHECK(IsGamepadAvailable(0) && IsGamepadAvailable(1) && !IsGamepadAvailable(2));
    CHECK(IsGamepadButtonPressed(0, A) && !IsGamepadButtonDown(0, B));
    CHECK(IsGamepadButtonPressed(1, B) && !IsGamepadButtonDown(1, A));
    CHECK(GetGamepadAxisMovement(0, GAMEPAD_AXIS_LEFT_X) == -0.5f);
    CHECK(GetGamepadAxisMovement(1, GAMEPAD_AXIS_LEFT_X) == 1.0f);
    CHECK(!IsGamepadButtonDown(0, GAMEPAD_BUTTON_LEFT_FACE_RIGHT));
    CHECK(IsGamepadButtonDown(1, GAMEPAD_BUTTON_LEFT_FACE_RIGHT));

    Release(9, AKEYCODE_BUTTON_B);
    Frame();
    CHECK(IsGamepadButtonDown(0, A) && IsGamepadButtonReleased(1, B));
}

static void AFifthGamepadIsIgnored(void)
{
    for (int device = 1; device <= 5; device++) Plug(device);
    for (int device = 1; device <= 4; device++) Move(device, 0.25f, 0.0f);
    Press(5, AKEYCODE_BUTTON_B);
    Frame();
    // Handled all the same: Android turns an unhandled B button into "back"
    CHECK(lastHandled == 1);
    Move(5, 1.0f, 1.0f);
    Frame();
    CHECK(lastHandled == 1);

    for (int slot = 0; slot < 4; slot++)
    {
        CHECK(IsGamepadAvailable(slot));
        CHECK(GetGamepadAxisMovement(slot, GAMEPAD_AXIS_LEFT_X) == 0.25f);
        CHECK(!IsGamepadButtonDown(slot, B));
        CHECK(!IsGamepadButtonDown(slot, GAMEPAD_BUTTON_LEFT_FACE_RIGHT));
    }
    CHECK(!IsKeyDown(KEY_BACK));
}

static void ADisconnectedGamepadFreesItsSlotAndLeavesNoState(void)
{
    Plug(7);
    Plug(9);
    Press(7, AKEYCODE_BUTTON_A);
    Move(7, -1.0f, 1.0f);
    Press(9, AKEYCODE_BUTTON_B);
    Wait(3.0);
    CHECK(IsGamepadAvailable(0) && IsGamepadAvailable(1));

    Unplug(7);
    Wait(1.0);
    CHECK(!IsGamepadAvailable(0));
    CHECK(IsGamepadAvailable(1) && IsGamepadButtonDown(1, B));

    // Android gives the same gamepad a new id when it comes back
    Plug(12);
    Press(12, AKEYCODE_BUTTON_B);
    Frame();
    CHECK(IsGamepadAvailable(0) && !IsGamepadAvailable(2));
    CHECK(IsGamepadButtonPressed(0, B));
    CHECK(!IsGamepadButtonDown(0, A) && !IsGamepadButtonReleased(0, A));
    CHECK(!IsGamepadButtonDown(0, GAMEPAD_BUTTON_LEFT_FACE_RIGHT));
    CHECK(GetGamepadAxisMovement(0, GAMEPAD_AXIS_LEFT_X) == 0.0f);
}

static void AGamepadThatKeepsDroppingNeverUsesUpTheSlots(void)
{
    for (int device = 1; device <= 20; device++)
    {
        Plug(device);
        Press(device, AKEYCODE_BUTTON_A);
        Frame();
        CHECK(IsGamepadButtonDown(0, A) && !IsGamepadAvailable(1));
        Unplug(device);
        Wait(1.0);
    }
}

static void ASlotReadsAsFreeBeforeAnotherGamepadTakesIt(void)
{
    // Whoever reads the slots once per frame must see the first gamepad leave,
    // whichever frame the second one shows up in
    for (int delay = 0; delay < 60; delay++)
    {
        Setup();
        Plug(7);
        Press(7, AKEYCODE_BUTTON_A);
        Frame();
        Unplug(7);
        for (int i = 0; i < delay; i++) Frame();
        Plug(12);

        bool seenFree = !IsGamepadAvailable(0);
        for (int i = 0; i < 60; i++)
        {
            Press(12, AKEYCODE_BUTTON_B);
            Frame();
            if (!IsGamepadAvailable(0)) seenFree = true;
            CHECK(seenFree || !IsGamepadButtonDown(0, B));
        }
        CHECK(seenFree);
        CHECK(IsGamepadButtonDown(0, B) != IsGamepadButtonDown(1, B));
    }
}

static void AFifthGamepadGetsTheSlotThatFrees(void)
{
    for (int device = 1; device <= 5; device++) Plug(device);
    for (int device = 1; device <= 4; device++) Press(device, AKEYCODE_BUTTON_A);
    Frame();
    Unplug(2);
    Wait(1.0);
    Press(5, AKEYCODE_BUTTON_B);
    Frame();
    CHECK(IsGamepadButtonDown(1, B) && !IsGamepadButtonDown(1, A));
    CHECK(IsGamepadButtonDown(0, A) && IsGamepadButtonDown(2, A) && IsGamepadButtonDown(3, A));
}

static void AButtonReleaseTakesNoSlot(void)
{
    // Android releases the held buttons of a gamepad as it disconnects
    Release(7, AKEYCODE_BUTTON_A);
    Frame();
    CHECK(!IsGamepadAvailable(0));
    CHECK(lastHandled == 1);
}

static void AJavaErrorKeepsTheGamepads(void)
{
    Plug(7);
    Press(7, AKEYCODE_BUTTON_A);
    Frame();
    javaThrows = true;
    Wait(2.0);
    CHECK(IsGamepadButtonDown(0, A));
}

static void AThreadAttachedToJavaStaysAttached(void)
{
    javaAttached = true;
    Plug(7);
    Press(7, AKEYCODE_BUTTON_A);
    Wait(1.0); // Frame() checks that no detach happened
    Unplug(7);
    Wait(1.0);
    CHECK(!IsGamepadAvailable(0));
}

static void DisconnectsAreSeenAfterTheClockRestarts(void)
{
    // A second session in one process starts its clock at 0 again
    now = 1000.0;
    Plug(7);
    Press(7, AKEYCODE_BUTTON_A);
    Wait(1.0);
    now = 0.0;
    Unplug(7);
    Wait(1.0);
    CHECK(!IsGamepadAvailable(0));
}

#define RUN(test) do { Setup(); test(); printf("ok %s\n", #test); } while (0)

int main(int argc, char *argv[])
{
    (void)argc; (void)argv;
    RUN(TwoGamepadsKeepTheirOwnSlots);
    RUN(AFifthGamepadIsIgnored);
    RUN(ADisconnectedGamepadFreesItsSlotAndLeavesNoState);
    RUN(AGamepadThatKeepsDroppingNeverUsesUpTheSlots);
    RUN(ASlotReadsAsFreeBeforeAnotherGamepadTakesIt);
    RUN(AFifthGamepadGetsTheSlotThatFrees);
    RUN(AButtonReleaseTakesNoSlot);
    RUN(AJavaErrorKeepsTheGamepads);
    RUN(AThreadAttachedToJavaStaysAttached);
    RUN(DisconnectsAreSeenAfterTheClockRestarts);
    return 0;
}
