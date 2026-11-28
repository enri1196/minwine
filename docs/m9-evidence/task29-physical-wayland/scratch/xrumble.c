// Scratch (not part of minwine): 5 s of left-motor rumble on the DualSense
// through XInputSetState only, polling XInputGetState every 8 ms meanwhile.
#include <windows.h>
#include <xinput.h>
#include <stdio.h>
typedef DWORD (WINAPI *gs_t)(DWORD, XINPUT_STATE *);
typedef DWORD (WINAPI *ss_t)(DWORD, XINPUT_VIBRATION *);
typedef DWORD (WINAPI *gc_t)(DWORD, DWORD, DWORD, void *);
int main(int argc, char **argv) {
    int poll = argc > 1;
    HMODULE m = LoadLibraryW(L"xinput1_4.dll");
    gs_t gs = (gs_t)GetProcAddress(m, "XInputGetState");
    ss_t ss = (ss_t)GetProcAddress(m, "XInputSetState");
    gc_t gcx = (gc_t)GetProcAddress(m, (LPCSTR)108);
    int ds = -1;
    for (int s = 0; s < 4; s++) {
        unsigned char c[32] = {0};
        if (gcx(1, s, 0, c) == 0 && (c[20] | c[21] << 8) == 0x054c) ds = s;
    }
    printf("dualsense slot %d, polling %d\n", ds, poll); fflush(stdout);
    if (ds < 0) return 1;
    XINPUT_VIBRATION on = {65535, 0}, off = {0, 0};
    printf("set %lu\n", ss(ds, &on)); fflush(stdout);
    DWORD t = GetTickCount();
    while (GetTickCount() - t < 5000) {
        if (poll) for (int s = 0; s < 4; s++) { XINPUT_STATE x; gs(s, &x); }
        Sleep(8);
    }
    printf("stop %lu\n", ss(ds, &off)); fflush(stdout);
    Sleep(500);
    return 0;
}
