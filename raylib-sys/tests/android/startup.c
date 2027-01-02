// Host test for raylib's Android start: InitWindow() while Android takes the
// window away, gives it back, or destroys the activity. Android itself (the
// looper, the window, EGL and the few GL calls of the start) is faked below.
// Run it with scripts/test_android_startup.sh.

#include "rcore.c"

#include <stdio.h>
#include <stdlib.h>

static void Fail(const char *what, int line)
{
    printf("FAILED line %d: %s\n", line, what);
    exit(1);
}
#define CHECK(cond) do { if (!(cond)) Fail(#cond, __LINE__); } while (0)

//----------------------------------------------------------------------------------
// Fake EGL: one display, and whether its context is current
//----------------------------------------------------------------------------------
static int fakeDisplay, fakeConfig;
static int contextCount = 0;            // Contexts alive
static int contextsCreated = 0;
static int surfaceCount = 0;            // Surfaces alive
static bool contextCurrent = false;
static int attachFailures = 0;          // How many of the next eglMakeCurrent() fail
static int surfaceFailures = 0;         // How many of the next eglCreateWindowSurface() fail
static int contextVersion = 0;          // OpenGL ES version asked for by the newest context
static int configTypes = 0;             // OpenGL ES versions the configuration has to support
static int lastObject = 0;              // Last GL object of the newest context

EGLDisplay eglGetDisplay(EGLNativeDisplayType id) { (void)id; return (EGLDisplay)&fakeDisplay; }
EGLBoolean eglInitialize(EGLDisplay d, EGLint *major, EGLint *minor) { (void)d; (void)major; (void)minor; return EGL_TRUE; }
EGLBoolean eglTerminate(EGLDisplay d) { (void)d; return EGL_TRUE; }
EGLBoolean eglBindAPI(EGLenum api) { (void)api; return EGL_TRUE; }
__eglMustCastToProperFunctionPointerType eglGetProcAddress(const char *name) { (void)name; return NULL; }
EGLint eglGetError(void) { return EGL_SUCCESS; }
EGLBoolean eglSwapBuffers(EGLDisplay d, EGLSurface s) { (void)d; (void)s; return EGL_TRUE; }
static EGLint Attribute(const EGLint *attribs, EGLint name)
{
    for (; *attribs != EGL_NONE; attribs += 2) if (*attribs == name) return attribs[1];
    return 0;
}
EGLBoolean eglChooseConfig(EGLDisplay d, const EGLint *attribs, EGLConfig *configs, EGLint size, EGLint *count)
{
    (void)d; (void)size;
    configTypes = Attribute(attribs, EGL_RENDERABLE_TYPE);
    configs[0] = (EGLConfig)&fakeConfig;
    *count = 1;
    return EGL_TRUE;
}
EGLBoolean eglGetConfigAttrib(EGLDisplay d, EGLConfig c, EGLint name, EGLint *value) { (void)d; (void)c; (void)name; *value = 1; return EGL_TRUE; }
EGLContext eglCreateContext(EGLDisplay d, EGLConfig c, EGLContext share, const EGLint *attribs)
{
    (void)d; (void)c; (void)share;
    contextVersion = Attribute(attribs, EGL_CONTEXT_CLIENT_VERSION);
    contextCount++;
    contextsCreated++;
    lastObject = 0;
    return (EGLContext)(intptr_t)contextsCreated;
}
EGLBoolean eglDestroyContext(EGLDisplay d, EGLContext c) { (void)d; CHECK(c != EGL_NO_CONTEXT); contextCount--; return EGL_TRUE; }
EGLSurface eglCreateWindowSurface(EGLDisplay d, EGLConfig c, EGLNativeWindowType window, const EGLint *attribs)
{
    (void)d; (void)c; (void)attribs;
    CHECK(window != NULL);
    if (surfaceFailures > 0) { surfaceFailures--; return EGL_NO_SURFACE; }
    surfaceCount++;
    return (EGLSurface)window;
}
EGLBoolean eglDestroySurface(EGLDisplay d, EGLSurface s) { (void)d; CHECK(s != EGL_NO_SURFACE); surfaceCount--; return EGL_TRUE; }
EGLBoolean eglMakeCurrent(EGLDisplay d, EGLSurface draw, EGLSurface read, EGLContext c)
{
    (void)d; (void)draw; (void)read;
    contextCurrent = false;
    if (c == EGL_NO_CONTEXT) return EGL_TRUE;
    if (attachFailures > 0) { attachFailures--; return EGL_FALSE; }
    contextCurrent = true;              // Also without a surface, as many phones allow
    return EGL_TRUE;
}

//----------------------------------------------------------------------------------
// Fake GL: making an object without a current context gives no id, as on a phone.
// The ids tell which context an object belongs to: it is gone with its context.
//----------------------------------------------------------------------------------
#define OBJECTS_PER_CONTEXT 1000
static int lostObjects = 0;             // Objects asked for without a context
static GLuint NewId(void)
{
    if (!contextCurrent) { lostObjects++; return 0; }
    lastObject++;
    return (GLuint)(contextsCreated*OBJECTS_PER_CONTEXT + lastObject);
}
static void NewIds(GLsizei n, GLuint *ids) { for (int i = 0; i < n; i++) ids[i] = NewId(); }

void glGenTextures(GLsizei n, GLuint *ids) { NewIds(n, ids); }
void glGenBuffers(GLsizei n, GLuint *ids) { NewIds(n, ids); }
void glGenFramebuffers(GLsizei n, GLuint *ids) { NewIds(n, ids); }
void glGenRenderbuffers(GLsizei n, GLuint *ids) { NewIds(n, ids); }
GLuint glCreateShader(GLenum type) { (void)type; return NewId(); }
GLuint glCreateProgram(void) { return NewId(); }
const GLubyte *glGetString(GLenum name) { (void)name; return contextCurrent? (const GLubyte *)"" : NULL; }
void glGetShaderiv(GLuint s, GLenum name, GLint *value) { (void)s; (void)name; *value = contextCurrent; }
void glGetProgramiv(GLuint p, GLenum name, GLint *value) { (void)p; (void)name; *value = contextCurrent; }
GLenum glCheckFramebufferStatus(GLenum target) { (void)target; return contextCurrent? GL_FRAMEBUFFER_COMPLETE : 0; }

// The rest of the start's GL calls do nothing and return 0
#define IGNORED(call) __asm__(".globl " #call "\n" #call ": xor %eax, %eax\n ret");
IGNORED(glGetShaderInfoLog) IGNORED(glGetProgramInfoLog) IGNORED(glDeleteShader) IGNORED(glDeleteProgram) IGNORED(glDetachShader)
IGNORED(glActiveTexture) IGNORED(glAttachShader) IGNORED(glBindAttribLocation) IGNORED(glBindBuffer)
IGNORED(glBindFramebuffer) IGNORED(glBindRenderbuffer) IGNORED(glBindTexture) IGNORED(glBlendFunc)
IGNORED(glBufferData) IGNORED(glBufferSubData) IGNORED(glClear) IGNORED(glClearColor) IGNORED(glClearDepthf)
IGNORED(glCompileShader) IGNORED(glCullFace) IGNORED(glDeleteBuffers) IGNORED(glDeleteTextures)
IGNORED(glDepthFunc) IGNORED(glDepthMask) IGNORED(glDisable) IGNORED(glDisableVertexAttribArray)
IGNORED(glDrawArrays) IGNORED(glDrawElements) IGNORED(glEnable) IGNORED(glEnableVertexAttribArray)
IGNORED(glFramebufferRenderbuffer) IGNORED(glFramebufferTexture2D) IGNORED(glFrontFace)
IGNORED(glGetAttribLocation) IGNORED(glGetError) IGNORED(glGetFloatv) IGNORED(glGetIntegerv)
IGNORED(glGetUniformLocation) IGNORED(glLinkProgram) IGNORED(glPixelStorei) IGNORED(glRenderbufferStorage)
IGNORED(glShaderSource) IGNORED(glTexImage2D) IGNORED(glTexParameterf) IGNORED(glTexParameteri)
IGNORED(glUniform1i) IGNORED(glUniform4f) IGNORED(glUniformMatrix4fv) IGNORED(glUseProgram)
IGNORED(glVertexAttribPointer) IGNORED(glViewport)
#if defined(GRAPHICS_API_OPENGL_ES3)
// An extension on OpenGL ES 2.0, which the fake doesn't have
void glGenVertexArrays(GLsizei n, GLuint *ids) { NewIds(n, ids); }
IGNORED(glBindVertexArray) IGNORED(glDeleteVertexArrays)
#endif

//----------------------------------------------------------------------------------
// Fake Android: the window, and the commands the UI thread sends
//----------------------------------------------------------------------------------
#define MAX_COMMANDS 32
#define TURN (-2)                       // The phone turns: the next window is landscape
#define LATER (-1)                      // The commands after it arrive once raylib has handled the ones before

static struct android_app app = { 0 };
static ANativeActivity activity = { 0 };
static int windowWidth = 0, windowHeight = 0;
static int commands[MAX_COMMANDS];
static int commandHead = 0;
static int commandCount = 0;
static int emptyPolls = 0;

struct ANativeWindow { int unused; };
static struct ANativeWindow window;

int32_t ANativeWindow_getWidth(ANativeWindow *w) { (void)w; return windowWidth; }
int32_t ANativeWindow_getHeight(ANativeWindow *w) { (void)w; return windowHeight; }
int32_t ANativeWindow_setBuffersGeometry(ANativeWindow *w, int32_t width, int32_t height, int32_t format) { (void)width; (void)height; (void)format; CHECK(w != NULL); return 0; }
void ANativeActivity_setWindowFlags(ANativeActivity *a, uint32_t add, uint32_t remove) { (void)a; (void)add; (void)remove; }
int32_t AConfiguration_getOrientation(AConfiguration *config) { (void)config; return ACONFIGURATION_ORIENTATION_LAND; }
void AConfiguration_setOrientation(AConfiguration *config, int32_t orientation) { (void)config; (void)orientation; }
int __android_log_vprint(int prio, const char *tag, const char *fmt, va_list ap) { (void)prio; (void)tag; (void)fmt; (void)ap; return 0; }

// What native_app_glue does around onAppCmd
static void ProcessCommand(struct android_app *a, struct android_poll_source *source)
{
    (void)source;
    int cmd = commands[commandHead++];
    if (cmd == APP_CMD_INIT_WINDOW) a->window = &window;
    if (cmd == APP_CMD_DESTROY) a->destroyRequested = 1;
    a->onAppCmd(a, cmd);
    if (cmd == APP_CMD_TERM_WINDOW) a->window = NULL;
}
static struct android_poll_source commandSource = { .process = ProcessCommand };

int ALooper_pollOnce(int timeout, int *fd, int *events, void **data)
{
    (void)fd; (void)events;
    *data = NULL;
    if (commandHead == commandCount)
    {
        // Nothing will ever come: waiting here hangs the game
        CHECK(timeout == 0);
        emptyPolls++;
        CHECK(emptyPolls < 1000);
        return ALOOPER_POLL_TIMEOUT;
    }
    if (commands[commandHead] == LATER)
    {
        commandHead++;
        if (timeout == 0) return ALOOPER_POLL_TIMEOUT;
    }
    if (commands[commandHead] == TURN)
    {
        commandHead++;
        windowWidth = 1280;
        windowHeight = 720;
    }
    *data = &commandSource;
    return LOOPER_ID_MAIN;
}

//----------------------------------------------------------------------------------
// Test rig
//----------------------------------------------------------------------------------
static void Setup(void)
{
    if (GetFontDefault().glyphs != NULL) UnloadFontDefault();
    memset(&CORE, 0, sizeof(CORE));
    platform = (PlatformData){ 0 };
    app = (struct android_app){ 0 };
    app.activity = &activity;
    platform.app = &app;
    commandHead = commandCount = emptyPolls = 0;
    contextCount = contextsCreated = surfaceCount = attachFailures = surfaceFailures = lostObjects = 0;
    contextCurrent = false;
    windowWidth = 1280;
    windowHeight = 720;
}

static void Send(int cmd) { CHECK(commandCount < MAX_COMMANDS); commands[commandCount++] = cmd; }

static void Start(void) { InitWindow(640, 360, "test"); }

static bool IsAlive(unsigned int id) { return (id/OBJECTS_PER_CONTEXT == (unsigned int)contextsCreated); }

static void CheckReadyToDraw(void)
{
    CHECK(IsWindowReady());
    CHECK(contextCurrent);
    CHECK(contextCount == 1 && surfaceCount == 1);
    CHECK(IsAlive(rlGetTextureIdDefault()));
    CHECK(IsAlive(rlGetShaderIdDefault()));
    CHECK(IsAlive(GetFontDefault().texture.id));
    CHECK(GetShapesTexture().id == GetFontDefault().texture.id);
    CHECK(IsAlive(LoadRenderTexture(320, 180).id));
    CHECK(lostObjects == 0);
}

//----------------------------------------------------------------------------------
// Tests
//----------------------------------------------------------------------------------
static void AnUndisturbedStartIsReadyToDraw(void)
{
    Send(APP_CMD_START);
    Send(APP_CMD_RESUME);
    Send(LATER);
    Send(APP_CMD_INIT_WINDOW);
    Start();
    CheckReadyToDraw();
    CHECK(contextsCreated == 1);
}

static void TheContextIsOfTheVersionRaylibIsBuiltFor(void)
{
    Send(APP_CMD_INIT_WINDOW);
    Start();
#if defined(GRAPHICS_API_OPENGL_ES3)
    CHECK(configTypes == EGL_OPENGL_ES3_BIT);
    CHECK(contextVersion == 3);
#else
    CHECK(configTypes == EGL_OPENGL_ES2_BIT);
    CHECK(contextVersion == 2);
#endif
}

static void AWindowTakenAwayDuringTheStartIsWaitedFor(void)
{
    Send(APP_CMD_INIT_WINDOW);
    Send(APP_CMD_PAUSE);
    Send(APP_CMD_TERM_WINDOW);
    Send(LATER);
    Send(APP_CMD_RESUME);
    Send(LATER);
    Send(APP_CMD_INIT_WINDOW);
    Start();
    CheckReadyToDraw();
}

static void AWindowThatComesBackTurnedGivesItsOwnSize(void)
{
    // A phone held upright starts a landscape game in a portrait window first
    windowWidth = 720;
    windowHeight = 1280;
    Send(APP_CMD_INIT_WINDOW);
    Send(APP_CMD_TERM_WINDOW);
    Send(TURN);
    Send(APP_CMD_INIT_WINDOW);
    InitWindow(0, 0, "test");   // 0: as big as the window
    CheckReadyToDraw();
    CHECK(GetScreenWidth() == 1280 && GetScreenHeight() == 720);
    CHECK(GetRenderWidth() == 1280 && GetRenderHeight() == 720);
}

// A large game on a phone with few pixels: what the game draws and where a finger is both follow the screen size
static void AScreenLargerThanTheWindowShrinksToFitIt(void)
{
    windowWidth = 1600;
    windowHeight = 720;
    Send(APP_CMD_INIT_WINDOW);
    InitWindow(1920, 1080, "test");
    CheckReadyToDraw();
    CHECK(GetScreenWidth() == 1280 && GetScreenHeight() == 720);
    CHECK(GetRenderWidth() == 1280 && GetRenderHeight() == 720);
    CHECK(CORE.Window.screenScale.m0 == 1.0f && CORE.Window.screenScale.m5 == 1.0f);

    // Held upright, and too large on both sides
    Setup();
    windowWidth = 720;
    windowHeight = 1600;
    Send(APP_CMD_INIT_WINDOW);
    InitWindow(2160, 3840, "test");
    CheckReadyToDraw();
    CHECK(GetScreenWidth() == 720 && GetScreenHeight() == 1280);
}

static void StartWithAWindowThatCannotBeDrawnOn(void)
{
    Send(APP_CMD_INIT_WINDOW);
    Send(LATER);
    Send(APP_CMD_TERM_WINDOW);
    Send(LATER);
    Send(APP_CMD_INIT_WINDOW);
    Start();
    CheckReadyToDraw();
}

static void AWindowThatCannotBeAttachedIsReplacedByTheNext(void)
{
    attachFailures = 1;
    StartWithAWindowThatCannotBeDrawnOn();
}

static void AWindowWithoutASurfaceIsReplacedByTheNext(void)
{
    surfaceFailures = 1;
    StartWithAWindowThatCannotBeDrawnOn();
}

static void AnActivityDestroyedDuringTheStartLeavesNothingBehind(void)
{
    Send(APP_CMD_INIT_WINDOW);
    Send(APP_CMD_TERM_WINDOW);
    Send(LATER);
    Send(APP_CMD_STOP);
    Send(APP_CMD_DESTROY);
    Start();
    CHECK(!IsWindowReady());
    CHECK(contextCount == 0 && surfaceCount == 0);
}

static void AnActivityDestroyedWithItsWindowStillThereLeavesNothingBehind(void)
{
    Send(APP_CMD_INIT_WINDOW);
    Send(APP_CMD_DESTROY);
    Start();
    CHECK(!IsWindowReady());
    CHECK(contextCount == 0 && surfaceCount == 0);
}

static void AnActivityLaunchedAgainAfterThatIsReadyToDraw(void)
{
    AnActivityDestroyedWithItsWindowStillThereLeavesNothingBehind();
    // Same process: whatever raylib keeps outside CORE and platform stays
    app.destroyRequested = 0;
    platform.app = &app;
    Send(APP_CMD_INIT_WINDOW);
    Start();
    CheckReadyToDraw();
}

static void APauseAfterTheStartKeepsTheContext(void)
{
    Send(APP_CMD_INIT_WINDOW);
    Send(APP_CMD_GAINED_FOCUS);
    Start();
    CheckReadyToDraw();
    Send(APP_CMD_LOST_FOCUS);
    Send(APP_CMD_TERM_WINDOW);
    Send(LATER);
    Send(APP_CMD_INIT_WINDOW);
    Send(APP_CMD_GAINED_FOCUS);
    PollInputEvents();
    CheckReadyToDraw();
    CHECK(contextsCreated == 1);
}

#define RUN(test) do { Setup(); test(); printf("ok %s\n", #test); } while (0)

int main(int argc, char *argv[])
{
    (void)argc; (void)argv;
    setbuf(stdout, NULL);
    RUN(AnUndisturbedStartIsReadyToDraw);
    RUN(TheContextIsOfTheVersionRaylibIsBuiltFor);
    RUN(AWindowTakenAwayDuringTheStartIsWaitedFor);
    RUN(AWindowThatComesBackTurnedGivesItsOwnSize);
    RUN(AScreenLargerThanTheWindowShrinksToFitIt);
    RUN(AWindowThatCannotBeAttachedIsReplacedByTheNext);
    RUN(AWindowWithoutASurfaceIsReplacedByTheNext);
    RUN(AnActivityDestroyedDuringTheStartLeavesNothingBehind);
    RUN(AnActivityDestroyedWithItsWindowStillThereLeavesNothingBehind);
    RUN(AnActivityLaunchedAgainAfterThatIsReadyToDraw);
    RUN(APauseAfterTheStartKeepsTheContext);
    return 0;
}
