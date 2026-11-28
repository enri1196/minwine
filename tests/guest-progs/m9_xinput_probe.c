// level: kernel32-only
// link: ntdll advapi32
// cflags: -ffreestanding -fno-builtin -fms-extensions -fasynchronous-unwind-tables -D_WIN32_WINNT=0x0A00
//
// M9 Task 29 (D452): an observation-only probe of XInput on native Windows
// with no controller attached. The runner has no pad and no virtual-pad
// driver (D452 item 6), so it observes what a program sees without one:
// which XInput DLLs load, their export tables (names, ordinals, ordinals
// that share an entry point, forwarders), and for every function of
// xinput1_4 (the seven documented ones and ordinals 100 and 108, which
// SDL looks up) the return code, the last error and which bytes of the
// output it writes, for each user index, flag and type, and for null
// and bad pointers. No verdict and no golden: every line is
// "observe <name> <value...>" and the program exits 0.
//
// Outputs are filled with 0xcc before each call and printed as hex bytes,
// so a byte the call leaves alone shows as "cc". The last error is set to
// 12345 before each call ("RK"), so an error the call leaves alone prints
// as 12345. Entry points never print: two ordinals with the same entry
// print as "same <ordinal>".
//
// Families, each in its own thread (m9probe.h's runner, at most 60 s,
// exceptions caught): dlls, getstate, caps, setstate, battery, keystroke,
// audio, enable, pointers and timing.

#include "m9probe.h"
#include <xinput.h>

static HMODULE x14_;

typedef DWORD(WINAPI *get_state_fn)(DWORD, XINPUT_STATE *);
typedef DWORD(WINAPI *set_state_fn)(DWORD, XINPUT_VIBRATION *);
typedef DWORD(WINAPI *get_caps_fn)(DWORD, DWORD, XINPUT_CAPABILITIES *);
typedef DWORD(WINAPI *get_caps_ex_fn)(DWORD, DWORD, DWORD, void *);
typedef DWORD(WINAPI *get_battery_fn)(DWORD, BYTE, XINPUT_BATTERY_INFORMATION *);
typedef DWORD(WINAPI *get_keystroke_fn)(DWORD, DWORD, XINPUT_KEYSTROKE *);
typedef DWORD(WINAPI *get_audio_fn)(DWORD, LPWSTR, UINT *, LPWSTR, UINT *);
typedef void(WINAPI *enable_fn)(BOOL);

static get_state_fn get_state_, get_state_ex_;
static set_state_fn set_state_;
static get_caps_fn get_caps_;
static get_caps_ex_fn get_caps_ex_;
static get_battery_fn get_battery_;
static get_keystroke_fn get_keystroke_;
static get_audio_fn get_audio_;
static enable_fn enable_;

// The user indexes every family tries: the four slots, the first index
// past them, XUSER_INDEX_ANY, and two large values.
static const DWORD idx_[] = {0, 1, 2, 3, 4, 5, 0xFF, 0x100, 0xFFFFFFFF};
#define NIDX (sizeof idx_ / sizeof idx_[0])

static unsigned char out_[256];

static const char *idx_name(DWORD i) {
    return i == 0xFFFFFFFF ? "max" : num(i);
}

/// "<name>-<a> <ret> <last error> <the first `n` bytes of out_>".
static void call_line(const char *name, const char *a, DWORD r, DWORD e, unsigned n) {
    head(name, a);
    dec(r);
    out(" ");
    dec(e);
    out(" ");
    put_hexbytes(out_, n);
    out("\n");
}

#define CALL(name, a, n, expr)                                                                                         \
    do {                                                                                                               \
        fill(out_, sizeof out_, 0xcc);                                                                                 \
        SetLastError(12345);                                                                                           \
        DWORD r_ = (DWORD)(expr);                                                                                      \
        DWORD e_ = GetLastError();                                                                                     \
        call_line(name, a, r_, e_, n);                                                                                 \
    } while (0)

/// "<a>-<b>" in a rotating buffer.
static char join_[8][64];
static unsigned jnext_;
static const char *join(const char *a, const char *b) {
    char *d = join_[jnext_++ & 7];
    unsigned k = 0;
    for (unsigned i = 0; a[i] && k < 62; i++)
        d[k++] = a[i];
    if (b && *b && k < 62)
        d[k++] = '-';
    for (unsigned i = 0; b && b[i] && k < 63; i++)
        d[k++] = b[i];
    d[k] = 0;
    return d;
}

// ------------------------------------------------------------ dlls

/// The export directory of a loaded module, read from its mapped image:
/// "exports-<dll> <base> <functions> <names>", then one line per ordinal
/// with an entry: "export-<dll> <ordinal> <name or -> [same <ordinal>]
/// [fwd <target>]".
static void exports(const char *dll, HMODULE m) {
    const unsigned char *b = (const unsigned char *)m;
    const IMAGE_DOS_HEADER *dos = (const IMAGE_DOS_HEADER *)b;
    const IMAGE_NT_HEADERS64 *nt = (const IMAGE_NT_HEADERS64 *)(b + dos->e_lfanew);
    const IMAGE_DATA_DIRECTORY *dd = &nt->OptionalHeader.DataDirectory[IMAGE_DIRECTORY_ENTRY_EXPORT];
    if (!dd->VirtualAddress) {
        obs_s("exports", dll, "none");
        return;
    }
    const IMAGE_EXPORT_DIRECTORY *ed = (const IMAGE_EXPORT_DIRECTORY *)(b + dd->VirtualAddress);
    const DWORD *fns = (const DWORD *)(b + ed->AddressOfFunctions);
    const DWORD *names = (const DWORD *)(b + ed->AddressOfNames);
    const WORD *ords = (const WORD *)(b + ed->AddressOfNameOrdinals);
    head("exports", dll);
    dec(ed->Base);
    out(" ");
    dec(ed->NumberOfFunctions);
    out(" ");
    dec(ed->NumberOfNames);
    out(" ");
    out((const char *)(b + ed->Name));
    out("\n");
    for (DWORD i = 0; i < ed->NumberOfFunctions && i < 4096; i++) {
        if (!fns[i])
            continue;
        head("export", dll);
        dec(ed->Base + i);
        out(" ");
        const char *nm = 0;
        for (DWORD j = 0; j < ed->NumberOfNames; j++)
            if (ords[j] == i)
                nm = (const char *)(b + names[j]);
        out(nm ? nm : "-");
        for (DWORD k = 0; k < i; k++)
            if (fns[k] == fns[i]) {
                out(" same ");
                dec(ed->Base + k);
                break;
            }
        if (fns[i] >= dd->VirtualAddress && fns[i] < dd->VirtualAddress + dd->Size) {
            out(" fwd ");
            out((const char *)(b + fns[i]));
        }
        out("\n");
    }
}

static void family_dlls(void) {
    static const WCHAR *const dlls[] = {L"xinput1_4.dll", L"xinput1_3.dll", L"xinput1_2.dll", L"xinput1_1.dll",
                                        L"xinput9_1_0.dll", L"xinputuap.dll"};
    static const char *const tags[] = {"xinput1_4", "xinput1_3", "xinput1_2", "xinput1_1", "xinput9_1_0", "xinputuap"};
    for (unsigned i = 0; i < sizeof dlls / sizeof dlls[0]; i++) {
        SetLastError(0);
        HMODULE m = LoadLibraryW(dlls[i]);
        DWORD e = GetLastError();
        head("load", tags[i]);
        out(m ? "loaded" : "absent");
        out(" ");
        dec(m ? 0 : e);
        out("\n");
        if (!m)
            continue;
        exports(tags[i], m);
        // Is the module's file in System32? (A relation, never the path.)
        WCHAR path[MAX_PATH], sys[MAX_PATH];
        DWORD n = GetModuleFileNameW(m, path, MAX_PATH);
        UINT s = GetSystemDirectoryW(sys, MAX_PATH);
        int in_sys = n > s && s > 0;
        for (UINT k = 0; in_sys && k < s; k++) {
            WCHAR a = path[k], c = sys[k];
            if (a >= 'a' && a <= 'z')
                a -= 32;
            if (c >= 'a' && c <= 'z')
                c -= 32;
            if (a != c)
                in_sys = 0;
        }
        obs_s("location", tags[i], in_sys && path[s] == '\\' ? "system32" : "elsewhere");
        if (m != x14_)
            FreeLibrary(m);
    }
    // Ordinal lookups in xinput1_4: which resolve, and to which named export.
    static const char *const named[] = {"XInputGetState", "XInputSetState", "XInputGetCapabilities", "XInputEnable",
                                        "XInputGetBatteryInformation", "XInputGetKeystroke", "XInputGetAudioDeviceIds",
                                        "XInputGetDSoundAudioDeviceGuids", "XInputGetStateEx",
                                        "XInputGetCapabilitiesEx", "XInputWaitForGuideButton",
                                        "XInputCancelGuideButtonWait", "XInputPowerOffController",
                                        "XInputGetBaseBusInformation", "DllMain"};
    for (unsigned i = 0; i < sizeof named / sizeof named[0]; i++)
        obs_s("byname", named[i], has_export(x14_, named[i]) ? "yes" : "no");
    for (unsigned o = 1; o <= 120; o++) {
        FARPROC p = x14_ ? GetProcAddress(x14_, (LPCSTR)(ULONG_PTR)o) : 0;
        if (!p)
            continue;
        head("byordinal", num(o));
        const char *same = 0;
        for (unsigned i = 0; i < sizeof named / sizeof named[0]; i++)
            if (GetProcAddress(x14_, named[i]) == p)
                same = named[i];
        out(same ? same : "-");
        out("\n");
    }
    SetLastError(0);
    FARPROC p = x14_ ? GetProcAddress(x14_, (LPCSTR)(ULONG_PTR)121) : 0;
    obs2("byordinal-121", "", p != 0, GetLastError());
}

// ------------------------------------------------------------ getstate

static void family_getstate(void) {
    for (unsigned i = 0; i < NIDX; i++) {
        CALL("getstate", idx_name(idx_[i]), 24, get_state_(idx_[i], (XINPUT_STATE *)out_));
        CALL("getstateex", idx_name(idx_[i]), 24, get_state_ex_(idx_[i], (XINPUT_STATE *)out_));
    }
    // The same index twice in a row: the second call's bytes too.
    CALL("getstate-again", "0", 24, get_state_(0, (XINPUT_STATE *)out_));
    // The last error before the call, left as it was?
    SetLastError(0);
    DWORD r = get_state_(0, (XINPUT_STATE *)out_);
    obs2("getstate-lasterror-zero", "", r, GetLastError());
}

// ------------------------------------------------------------ caps

static void family_caps(void) {
    static const DWORD flags[] = {0, XINPUT_FLAG_GAMEPAD, 2, 4, 0x80000000, 0xFFFFFFFF};
    for (unsigned i = 0; i < NIDX; i++)
        for (unsigned f = 0; f < sizeof flags / sizeof flags[0]; f++)
            CALL(join("caps", idx_name(idx_[i])), numx(flags[f]), 28,
                 get_caps_(idx_[i], flags[f], (XINPUT_CAPABILITIES *)out_));
    // Ordinal 108: (a, user index, flags, XINPUT_CAPABILITIES_EX *).
    static const DWORD firsts[] = {0, 1, 2, 0xFFFFFFFF};
    for (unsigned a = 0; a < sizeof firsts / sizeof firsts[0]; a++)
        for (unsigned i = 0; i < NIDX; i++)
            CALL(join("capsex", idx_name(firsts[a])), idx_name(idx_[i]), 48, get_caps_ex_(firsts[a], idx_[i], 0, out_));
    CALL("capsex-flag1", "0", 48, get_caps_ex_(1, 0, XINPUT_FLAG_GAMEPAD, out_));
    CALL("capsex-flag2", "0", 48, get_caps_ex_(1, 0, 2, out_));
}

// ------------------------------------------------------------ setstate

static void family_setstate(void) {
    for (unsigned i = 0; i < NIDX; i++) {
        XINPUT_VIBRATION v = {0, 0};
        CALL("setstate-zero", idx_name(idx_[i]), 0, set_state_(idx_[i], &v));
        XINPUT_VIBRATION w = {65535, 65535};
        CALL("setstate-full", idx_name(idx_[i]), 0, set_state_(idx_[i], &w));
    }
    // The vibration structure is input only: is it written?
    XINPUT_VIBRATION v = {1234, 4321};
    set_state_(0, &v);
    head("setstate-input-kept", "");
    dec(v.wLeftMotorSpeed);
    out(" ");
    dec(v.wRightMotorSpeed);
    out("\n");
}

// ------------------------------------------------------------ battery

static void family_battery(void) {
    static const BYTE types[] = {BATTERY_DEVTYPE_GAMEPAD, BATTERY_DEVTYPE_HEADSET, 2, 0xFF};
    for (unsigned i = 0; i < NIDX; i++)
        for (unsigned t = 0; t < sizeof types / sizeof types[0]; t++)
            CALL(join("battery", idx_name(idx_[i])), num(types[t]), 4,
                 get_battery_(idx_[i], types[t], (XINPUT_BATTERY_INFORMATION *)out_));
}

// ------------------------------------------------------------ keystroke

static void family_keystroke(void) {
    static const DWORD reserved[] = {0, 1, 0xFFFFFFFF};
    for (unsigned i = 0; i < NIDX; i++)
        for (unsigned k = 0; k < sizeof reserved / sizeof reserved[0]; k++)
            CALL(join("keystroke", idx_name(idx_[i])), numx(reserved[k]), 12,
                 get_keystroke_(idx_[i], reserved[k], (XINPUT_KEYSTROKE *)out_));
}

// ------------------------------------------------------------ audio

static WCHAR render_[300], capture_[300];

/// One XInputGetAudioDeviceIds call: "<name> <ret> <error> <render count>
/// <capture count> <render's first unit> <capture's first unit>"; a count
/// or buffer passed as null prints "null".
static void audio_call(const char *name, DWORD idx, int rbuf, UINT rc, int rcnt, int cbuf, UINT cc, int ccnt) {
    fill(render_, sizeof render_, 0xcc);
    fill(capture_, sizeof capture_, 0xcc);
    UINT r_count = rc, c_count = cc;
    SetLastError(12345);
    DWORD r = get_audio_(idx, rbuf ? render_ : 0, rcnt ? &r_count : 0, cbuf ? capture_ : 0, ccnt ? &c_count : 0);
    DWORD e = GetLastError();
    head("audio", name);
    dec(r);
    out(" ");
    dec(e);
    out(" ");
    out(rcnt ? num(r_count) : "null");
    out(" ");
    out(ccnt ? num(c_count) : "null");
    out(" ");
    hex(render_[0]);
    out(" ");
    hex(capture_[0]);
    out("\n");
}

static void family_audio(void) {
    for (unsigned i = 0; i < NIDX; i++)
        audio_call(join("full", idx_name(idx_[i])), idx_[i], 1, 300, 1, 1, 300, 1);
    audio_call("zero-counts", 0, 1, 0, 1, 1, 0, 1);
    audio_call("one-counts", 0, 1, 1, 1, 1, 1, 1);
    audio_call("null-buffers", 0, 0, 300, 1, 0, 300, 1);
    audio_call("null-buffers-zero", 0, 0, 0, 1, 0, 0, 1);
    audio_call("null-counts", 0, 1, 300, 0, 1, 300, 0);
    audio_call("null-all", 0, 0, 0, 0, 0, 0, 0);
    audio_call("render-only", 0, 1, 300, 1, 0, 0, 0);
    audio_call("capture-only", 0, 0, 0, 0, 1, 300, 1);
    audio_call("null-all-idx4", 4, 0, 0, 0, 0, 0, 0);
}

// ------------------------------------------------------------ enable

static void family_enable(void) {
    SetLastError(12345);
    enable_(FALSE);
    obs("enable-false-lasterror", "", GetLastError());
    CALL("getstate-disabled", "0", 24, get_state_(0, (XINPUT_STATE *)out_));
    CALL("getstate-disabled", "4", 24, get_state_(4, (XINPUT_STATE *)out_));
    CALL("getstateex-disabled", "0", 24, get_state_ex_(0, (XINPUT_STATE *)out_));
    CALL("caps-disabled", "0", 28, get_caps_(0, 0, (XINPUT_CAPABILITIES *)out_));
    XINPUT_VIBRATION v = {65535, 65535};
    CALL("setstate-disabled", "0", 0, set_state_(0, &v));
    CALL("setstate-disabled", "4", 0, set_state_(4, &v));
    CALL("battery-disabled", "0", 4, get_battery_(0, 0, (XINPUT_BATTERY_INFORMATION *)out_));
    CALL("keystroke-disabled", "0", 12, get_keystroke_(0, 0, (XINPUT_KEYSTROKE *)out_));
    CALL("keystroke-disabled", "any", 12, get_keystroke_(0xFF, 0, (XINPUT_KEYSTROKE *)out_));
    audio_call("disabled", 0, 1, 300, 1, 1, 300, 1);
    enable_(2);
    CALL("getstate-enable2", "0", 24, get_state_(0, (XINPUT_STATE *)out_));
    SetLastError(12345);
    enable_(TRUE);
    obs("enable-true-lasterror", "", GetLastError());
    CALL("getstate-enabled", "0", 24, get_state_(0, (XINPUT_STATE *)out_));
}

// ------------------------------------------------------------ pointers

/// `expr` under __try: "<name> <ret> <error>" or "<name> exception <code>".
#define GUARD(name, expr)                                                                                              \
    do {                                                                                                               \
        __try {                                                                                                        \
            SetLastError(12345);                                                                                       \
            DWORD r_ = (DWORD)(expr);                                                                                  \
            obs2(name, "", r_, GetLastError());                                                                        \
        } __except (EXCEPTION_EXECUTE_HANDLER) {                                                                       \
            head(name, "");                                                                                            \
            out("exception ");                                                                                         \
            hex(GetExceptionCode());                                                                                   \
            out("\n");                                                                                                 \
        }                                                                                                              \
    } while (0)

#define BAD ((void *)(ULONG_PTR)0x10)

static void family_pointers(void) {
    GUARD("getstate-null-0", get_state_(0, 0));
    GUARD("getstate-null-4", get_state_(4, 0));
    GUARD("getstate-bad-0", get_state_(0, (XINPUT_STATE *)BAD));
    GUARD("getstateex-null-0", get_state_ex_(0, 0));
    GUARD("caps-null-0", get_caps_(0, 0, 0));
    GUARD("caps-null-4", get_caps_(4, 0, 0));
    GUARD("caps-null-0-flag2", get_caps_(0, 2, 0));
    GUARD("caps-bad-0", get_caps_(0, 0, (XINPUT_CAPABILITIES *)BAD));
    GUARD("capsex-null-0", get_caps_ex_(1, 0, 0, 0));
    GUARD("setstate-null-0", set_state_(0, 0));
    GUARD("setstate-null-4", set_state_(4, 0));
    GUARD("setstate-bad-0", set_state_(0, (XINPUT_VIBRATION *)BAD));
    GUARD("battery-null-0", get_battery_(0, 0, 0));
    GUARD("battery-null-0-type2", get_battery_(0, 2, 0));
    GUARD("battery-null-4", get_battery_(4, 0, 0));
    GUARD("keystroke-null-0", get_keystroke_(0, 0, 0));
    GUARD("keystroke-null-any", get_keystroke_(0xFF, 0, 0));
    GUARD("keystroke-null-4", get_keystroke_(4, 0, 0));
    GUARD("audio-bad-render", get_audio_(0, (LPWSTR)BAD, 0, 0, 0));
}

// ------------------------------------------------------------ timing

/// Coarse cost of a call on a disconnected slot: the median of 64 calls,
/// in a power-of-two bucket of 100 ns units ("<=N").
static void timing(const char *name, DWORD idx, int which) {
    LARGE_INTEGER f, a, b;
    QueryPerformanceFrequency(&f);
    unsigned long long t[64];
    for (unsigned i = 0; i < 64; i++) {
        QueryPerformanceCounter(&a);
        if (which == 0)
            get_state_(idx, (XINPUT_STATE *)out_);
        else if (which == 1)
            get_caps_(idx, 0, (XINPUT_CAPABILITIES *)out_);
        else
            get_keystroke_(idx, 0, (XINPUT_KEYSTROKE *)out_);
        QueryPerformanceCounter(&b);
        t[i] = (unsigned long long)(b.QuadPart - a.QuadPart) * 10000000ull / (unsigned long long)f.QuadPart;
    }
    for (unsigned i = 1; i < 64; i++)
        for (unsigned j = i; j > 0 && t[j - 1] > t[j]; j--) {
            unsigned long long x = t[j];
            t[j] = t[j - 1];
            t[j - 1] = x;
        }
    unsigned long long m = t[32], bucket = 1;
    while (bucket < m)
        bucket <<= 1;
    head("timing", name);
    out("<=");
    dec(bucket);
    out("\n");
}

static void family_timing(void) {
    timing("getstate-0", 0, 0);
    timing("getstate-4", 4, 0);
    timing("caps-0", 0, 1);
    timing("keystroke-any", 0xFF, 2);
}

// ------------------------------------------------------------ entry

void entry(void) {
    SetLastError(0);
    x14_ = LoadLibraryW(L"xinput1_4.dll");
    obs2("xinput1_4", "", x14_ != 0, x14_ ? 0 : GetLastError());
    get_state_ = (get_state_fn)(void *)resolve(x14_, "XInputGetState");
    set_state_ = (set_state_fn)(void *)resolve(x14_, "XInputSetState");
    get_caps_ = (get_caps_fn)(void *)resolve(x14_, "XInputGetCapabilities");
    get_battery_ = (get_battery_fn)(void *)resolve(x14_, "XInputGetBatteryInformation");
    get_keystroke_ = (get_keystroke_fn)(void *)resolve(x14_, "XInputGetKeystroke");
    get_audio_ = (get_audio_fn)(void *)resolve(x14_, "XInputGetAudioDeviceIds");
    enable_ = (enable_fn)(void *)resolve(x14_, "XInputEnable");
    FARPROC p100 = x14_ ? GetProcAddress(x14_, (LPCSTR)(ULONG_PTR)100) : 0;
    FARPROC p108 = x14_ ? GetProcAddress(x14_, (LPCSTR)(ULONG_PTR)108) : 0;
    if (!p100)
        out("observe missing ordinal-100\n");
    if (!p108)
        out("observe missing ordinal-108\n");
    get_state_ex_ = (get_state_fn)(void *)(p100 ? p100 : (FARPROC)(void *)missing_fn);
    get_caps_ex_ = (get_caps_ex_fn)(void *)(p108 ? p108 : (FARPROC)(void *)missing_fn);
    if (fam("dlls", family_dlls) && fam("getstate", family_getstate) && fam("caps", family_caps) &&
        fam("setstate", family_setstate) && fam("battery", family_battery) && fam("keystroke", family_keystroke) &&
        fam("audio", family_audio) && fam("enable", family_enable) && fam("pointers", family_pointers) &&
        fam("timing", family_timing))
        out("observe done\n");
    ExitProcess(0);
}
