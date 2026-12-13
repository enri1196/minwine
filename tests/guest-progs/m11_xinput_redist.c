// level: kernel32-only
// cflags: -ffreestanding -fno-builtin -D_WIN32_WINNT=0x0A00
//
// M11, Hogwarts Legacy (D852): xinput1_3.dll, xinput1_2.dll and
// xinput1_1.dll, the DirectX June 2010 redistributable's XInput DLLs, which
// minwine ships as its own DLLs over xinput1_4. Each is loaded at run time
// (as the game's bootstrap loads XINPUT1_3.DLL) and checked against the
// export table of the real DLL (docs/m11-evidence/xinput-redist): every
// name at its ordinal, by name and by ordinal; the names the version lacks
// not found; xinput1_3's ordinal 100 without a name. Then, with no pad
// attached (case m11_xinput_redist's empty test script), each function is
// called on pad 0 and the answers compared with xinput1_4's documented
// ones: ERROR_DEVICE_NOT_CONNECTED for a valid empty slot,
// ERROR_BAD_ARGUMENTS for user index 4 (D453); XInputGetBatteryInformation
// writes BATTERY_TYPE_DISCONNECTED for an empty slot (D453).
//
// Self-checking (D49, oracle = no): Wine is not the reference for these
// DLLs, and GitHub's Windows runners have no DirectX redistributable (r1 of
// m9_xinput_probe: `load-xinput1_3 absent 126`). The ordinals are the real
// DLLs' (the evidence above); DllMain (ordinal 1 there) and xinput1_3's
// ordinals 101 to 103 are not exported by minwine (D11, D852) and are not
// checked. Prints "FAIL <what>" for each difference, then
// "m11 xinput redist: pass|fail"; exits with the failure count. Prints no
// address or host path.

#include "k32.h"
#include <xinput.h>

typedef DWORD(WINAPI *get_state_fn)(DWORD, XINPUT_STATE *);
typedef DWORD(WINAPI *set_state_fn)(DWORD, XINPUT_VIBRATION *);
typedef DWORD(WINAPI *get_caps_fn)(DWORD, DWORD, XINPUT_CAPABILITIES *);
typedef void(WINAPI *enable_fn)(BOOL);
typedef DWORD(WINAPI *dsound_fn)(DWORD, GUID *, GUID *);
typedef DWORD(WINAPI *battery_fn)(DWORD, BYTE, XINPUT_BATTERY_INFORMATION *);
typedef DWORD(WINAPI *keystroke_fn)(DWORD, DWORD, XINPUT_KEYSTROKE *);

static int failures;

static void line(const char *dll, const char *what, int ok) {
    out(dll);
    out(" ");
    out(what);
    out(ok ? " yes\n" : " no\n");
    if (!ok)
        failures++;
}

static void code(const char *dll, const char *what, DWORD got, DWORD want) {
    out(dll);
    out(" ");
    out(what);
    out(" ");
    dec(got);
    out("\n");
    if (got != want) {
        failures++;
        out("FAIL ");
        out(dll);
        out(" ");
        out(what);
        out(" got ");
        dec(got);
        out(" want ");
        dec(want);
        out("\n");
    }
}

struct export {
    const char *name;
    WORD ordinal;
};

/// The real DLL's named exports (but DllMain) at their ordinals.
static const struct export x13[] = {
    {"XInputGetState", 2},
    {"XInputSetState", 3},
    {"XInputGetCapabilities", 4},
    {"XInputEnable", 5},
    {"XInputGetDSoundAudioDeviceGuids", 6},
    {"XInputGetBatteryInformation", 7},
    {"XInputGetKeystroke", 8},
    {0, 0},
};
static const struct export x12[] = {
    {"XInputEnable", 2},
    {"XInputGetCapabilities", 3},
    {"XInputGetDSoundAudioDeviceGuids", 4},
    {"XInputGetState", 5},
    {"XInputSetState", 6},
    {0, 0},
};

/// Names a version does not export.
static const char *const not_x13[] = {"XInputGetAudioDeviceIds", "XInputGetStateEx", "XInputGetCapabilitiesEx", 0};
static const char *const not_x12[] = {"XInputGetAudioDeviceIds", "XInputGetBatteryInformation", "XInputGetKeystroke",
                                      "XInputGetStateEx", 0};

static int in_system32(HMODULE m) {
    WCHAR path[MAX_PATH], sys[MAX_PATH];
    DWORD n = GetModuleFileNameW(m, path, MAX_PATH);
    UINT s = GetSystemDirectoryW(sys, MAX_PATH);
    if (n <= s || s == 0 || path[s] != '\\')
        return 0;
    for (UINT k = 0; k < s; k++) {
        WCHAR a = path[k], c = sys[k];
        if (a >= 'a' && a <= 'z')
            a -= 32;
        if (c >= 'a' && c <= 'z')
            c -= 32;
        if (a != c)
            return 0;
    }
    return 1;
}

static void exports(const char *dll, HMODULE m, const struct export *e, const char *const *absent) {
    for (; e->name; e++) {
        FARPROC by_name = GetProcAddress(m, e->name);
        FARPROC by_ordinal = GetProcAddress(m, (LPCSTR)(ULONG_PTR)e->ordinal);
        out(dll);
        out(" export ");
        out(e->name);
        out(" @");
        dec(e->ordinal);
        int ok = by_name && by_name == by_ordinal;
        out(ok ? " yes\n" : " no\n");
        if (!ok) {
            failures++;
            out("FAIL ");
            out(dll);
            out(" export ");
            out(e->name);
            out("\n");
        }
    }
    for (; *absent; absent++) {
        SetLastError(0);
        FARPROC p = GetProcAddress(m, *absent);
        DWORD err = GetLastError();
        out(dll);
        out(" no-export ");
        out(*absent);
        out(p ? " found\n" : " not-found\n");
        if (p || err != ERROR_PROC_NOT_FOUND) {
            failures++;
            out("FAIL ");
            out(dll);
            out(" no-export ");
            out(*absent);
            out(" err ");
            dec(err);
            out("\n");
        }
    }
}

/// The calls every version has, on an empty pad 0 and on user index 4.
static void common_calls(const char *dll, HMODULE m) {
    get_state_fn get_state = (get_state_fn)(void *)GetProcAddress(m, "XInputGetState");
    set_state_fn set_state = (set_state_fn)(void *)GetProcAddress(m, "XInputSetState");
    get_caps_fn get_caps = (get_caps_fn)(void *)GetProcAddress(m, "XInputGetCapabilities");
    enable_fn enable = (enable_fn)(void *)GetProcAddress(m, "XInputEnable");
    dsound_fn dsound = (dsound_fn)(void *)GetProcAddress(m, "XInputGetDSoundAudioDeviceGuids");
    if (!get_state || !set_state || !get_caps || !enable || !dsound) {
        failures++;
        out("FAIL ");
        out(dll);
        out(" calls: a function is missing\n");
        return;
    }
    enable(TRUE);
    XINPUT_STATE st;
    code(dll, "getstate-0", get_state(0, &st), ERROR_DEVICE_NOT_CONNECTED);
    code(dll, "getstate-4", get_state(4, &st), ERROR_BAD_ARGUMENTS);
    XINPUT_VIBRATION vib = {0x1000, 0x2000};
    code(dll, "setstate-0", set_state(0, &vib), ERROR_DEVICE_NOT_CONNECTED);
    code(dll, "setstate-4", set_state(4, &vib), ERROR_BAD_ARGUMENTS);
    XINPUT_CAPABILITIES caps;
    code(dll, "caps-0", get_caps(0, 0, &caps), ERROR_DEVICE_NOT_CONNECTED);
    code(dll, "caps-0-gamepad", get_caps(0, XINPUT_FLAG_GAMEPAD, &caps), ERROR_DEVICE_NOT_CONNECTED);
    code(dll, "caps-4", get_caps(4, 0, &caps), ERROR_BAD_ARGUMENTS);
    GUID render, capture;
    code(dll, "dsound-0", dsound(0, &render, &capture), ERROR_DEVICE_NOT_CONNECTED);
    code(dll, "dsound-4", dsound(4, &render, &capture), ERROR_BAD_ARGUMENTS);
    code(dll, "dsound-0-null", dsound(0, 0, &capture), ERROR_BAD_ARGUMENTS);
}

static void x13_calls(HMODULE m) {
    battery_fn battery = (battery_fn)(void *)GetProcAddress(m, "XInputGetBatteryInformation");
    keystroke_fn keystroke = (keystroke_fn)(void *)GetProcAddress(m, "XInputGetKeystroke");
    get_state_fn state_ex = (get_state_fn)(void *)GetProcAddress(m, (LPCSTR)100);
    if (!battery || !keystroke || !state_ex) {
        failures++;
        out("FAIL xinput1_3 calls: a function is missing\n");
        return;
    }
    XINPUT_BATTERY_INFORMATION b = {0xEE, 0xEE};
    code("xinput1_3", "battery-0", battery(0, BATTERY_DEVTYPE_GAMEPAD, &b), ERROR_DEVICE_NOT_CONNECTED);
    code("xinput1_3", "battery-0-type", b.BatteryType, BATTERY_TYPE_DISCONNECTED);
    XINPUT_KEYSTROKE k;
    code("xinput1_3", "keystroke-0", keystroke(0, 0, &k), ERROR_DEVICE_NOT_CONNECTED);
    XINPUT_STATE st;
    code("xinput1_3", "ordinal-100-0", state_ex(0, &st), ERROR_DEVICE_NOT_CONNECTED);
    code("xinput1_3", "ordinal-100-4", state_ex(4, &st), ERROR_BAD_ARGUMENTS);
}

static void one(const WCHAR *file, const char *dll, const struct export *e, const char *const *absent, int v13) {
    SetLastError(0);
    HMODULE m = LoadLibraryW(file);
    line(dll, "load", m != 0);
    if (!m)
        return;
    line(dll, "system32", in_system32(m));
    exports(dll, m, e, absent);
    if (v13) {
        line(dll, "ordinal-100", GetProcAddress(m, (LPCSTR)100) != 0);
    } else {
        SetLastError(0);
        FARPROC p = GetProcAddress(m, (LPCSTR)7);
        DWORD err = GetLastError();
        line(dll, "no-ordinal-7", p == 0 && err == ERROR_INVALID_ORDINAL);
    }
    common_calls(dll, m);
    if (v13)
        x13_calls(m);
    line(dll, "free", FreeLibrary(m));
}

void entry(void) {
    one(L"XINPUT1_3.DLL", "xinput1_3", x13, not_x13, 1);
    one(L"xinput1_2.dll", "xinput1_2", x12, not_x12, 0);
    one(L"xinput1_1.dll", "xinput1_1", x12, not_x12, 0);
    out(failures ? "m11 xinput redist: fail\n" : "m11 xinput redist: pass\n");
    ExitProcess(failures > 255 ? 255 : failures);
}
