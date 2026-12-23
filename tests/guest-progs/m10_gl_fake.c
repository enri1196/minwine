// level: crt
// output: dll
//
// M10, D1089: an opengl32.dll that draws nothing, for m10_gl_swap_bracket.c,
// which copies it beside itself under that name. It has what gdi32's
// SwapBuffers uses: wglSwapBuffers, and WGL_EXT_swap_control's two functions
// through wglGetProcAddress. fake_state() is how the test drives it.
#include <string.h>
#include <windows.h>

#include "m10_gl_fake.h"

static struct fake_state state = {1, 0, 0, 0, NULL};

static BOOL WINAPI swap_interval(int interval) {
    state.interval = interval;
    return TRUE;
}

static int WINAPI get_swap_interval(void) {
    return state.interval;
}

__declspec(dllexport) struct fake_state *fake_state(void) {
    return &state;
}

__declspec(dllexport) PROC WINAPI wglGetProcAddress(const char *name) {
    state.lookups++;
    if (strcmp(name, "wglSwapIntervalEXT") == 0)
        return (PROC)(void *)swap_interval;
    if (strcmp(name, "wglGetSwapIntervalEXT") == 0)
        return (PROC)(void *)get_swap_interval;
    return NULL;
}

__declspec(dllexport) BOOL WINAPI wglSwapBuffers(HDC dc) {
    state.swaps++;
    state.seen = state.interval;
    return state.swap ? state.swap(dc) : TRUE;
}
