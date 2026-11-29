// level: kernel32-only
// cflags: -ffreestanding -fno-builtin -fms-extensions -fasynchronous-unwind-tables -D_WIN32_WINNT=0x0A00
//
// M9 Task 33 (D503; runs r1 to r6 filed; D518, D520 and D523 added
// PlaySound lines for r5, r6 and r7): an observation-only probe of winmm on
// native Windows, for what Microsoft's documentation leaves open: winmm's
// exports and ordinals, mmsystemGetVersion, the time functions (device
// caps, period requests, the clocks' relation and step, multimedia timer
// events), MIDI output without a device (D499 item 3), the waveOut device
// list and capabilities, the format matrix (D501), the header lifecycle and
// its errors, the callback modes, pause/restart/reset, positions, loops,
// volume, pitch and rate, waveOutMessage (D500), the error texts and
// PlaySound. No verdict and no golden: every line is
// "observe <name> <value...>" and the program exits 0.
//
// Line conventions (as m9_wasapi_probe's):
// - MMRESULTs and counts print in decimal, flags and versions in hex.
// - Pointers, handles, thread ids and timer ids never print: an
//   out-pointer is filled with a pattern before the call and prints as
//   "null", "untouched" or "set"; ids and threads print as relations
//   ("same", "other", "caller") or differences.
// - Device and endpoint names and IDs print as their shape and length
//   only; error texts print as text (they are Windows' message strings).
// - Timing prints rounded to 0.1 ms and is evidence only.
//
// Families, each in its own thread (m9probe.h's runner, at most 60 s,
// exceptions caught): dlls, time-caps, time-period, time-clock, midi,
// wave-nodevice, wave-devices, wave-formats, wave-header, wave-callbacks,
// wave-control, wave-errors, playsound, time-event. The wave families that
// need a device print "skipped no-device" when waveOutGetNumDevs is 0,
// which is what a runner without an audio device shows. The probe plays
// silence only, except PlaySound of a system alias and of a missing alias
// without SND_NODEFAULT, which play the system's sounds (D503 item 1).
// The playsound family's lines after `ps-final-stop` are new for run r5
// (D518): they play silence, and write and delete HKCU\AppEvents\Schemes
// keys of their own (D518 amends D503 item 1).
// time-event is last: a kill from inside a callback might not return.
//
// Runs (D503): with m9_wasapi_probe in m9-inherit-windows, r1 with
// audio=none, r2 with audio=scream.

#include "m9probe.h"
#include <mmsystem.h>
#include <mmreg.h>
#include <mmddk.h>
#include <tlhelp32.h>
#include <mmdeviceapi.h>
#include <audioclient.h>
#include <audiopolicy.h>

#pragma clang diagnostic ignored "-Wunused-function"

static HMODULE wm_, ole32_, user32_, advapi_, ntdll_, kbase_;

// winmm, resolved at run time (m9probe.h's resolve: a missing export prints
// one "observe missing" line and returns 0).
typedef UINT(WINAPI *version_fn)(void);
#define W(name) ((__typeof__(&name))(void *)resolve(wm_, #name))
#define timeGetDevCaps(...) W(timeGetDevCaps)(__VA_ARGS__)
#define timeGetSystemTime(...) W(timeGetSystemTime)(__VA_ARGS__)
#define timeGetTime(...) W(timeGetTime)(__VA_ARGS__)
#define timeBeginPeriod(...) W(timeBeginPeriod)(__VA_ARGS__)
#define timeEndPeriod(...) W(timeEndPeriod)(__VA_ARGS__)
#define timeSetEvent(...) W(timeSetEvent)(__VA_ARGS__)
#define timeKillEvent(...) W(timeKillEvent)(__VA_ARGS__)
#define waveOutGetNumDevs(...) W(waveOutGetNumDevs)(__VA_ARGS__)
#define waveOutGetDevCapsA(...) W(waveOutGetDevCapsA)(__VA_ARGS__)
#define waveOutGetDevCapsW(...) W(waveOutGetDevCapsW)(__VA_ARGS__)
#define waveOutGetErrorTextA(...) W(waveOutGetErrorTextA)(__VA_ARGS__)
#define waveOutGetErrorTextW(...) W(waveOutGetErrorTextW)(__VA_ARGS__)
#define waveOutOpen(...) W(waveOutOpen)(__VA_ARGS__)
#define waveOutClose(...) W(waveOutClose)(__VA_ARGS__)
#define waveOutPrepareHeader(...) W(waveOutPrepareHeader)(__VA_ARGS__)
#define waveOutUnprepareHeader(...) W(waveOutUnprepareHeader)(__VA_ARGS__)
#define waveOutWrite(...) W(waveOutWrite)(__VA_ARGS__)
#define waveOutPause(...) W(waveOutPause)(__VA_ARGS__)
#define waveOutRestart(...) W(waveOutRestart)(__VA_ARGS__)
#define waveOutReset(...) W(waveOutReset)(__VA_ARGS__)
#define waveOutBreakLoop(...) W(waveOutBreakLoop)(__VA_ARGS__)
#define waveOutGetPosition(...) W(waveOutGetPosition)(__VA_ARGS__)
#define waveOutGetPitch(...) W(waveOutGetPitch)(__VA_ARGS__)
#define waveOutSetPitch(...) W(waveOutSetPitch)(__VA_ARGS__)
#define waveOutGetPlaybackRate(...) W(waveOutGetPlaybackRate)(__VA_ARGS__)
#define waveOutSetPlaybackRate(...) W(waveOutSetPlaybackRate)(__VA_ARGS__)
#define waveOutGetVolume(...) W(waveOutGetVolume)(__VA_ARGS__)
#define waveOutSetVolume(...) W(waveOutSetVolume)(__VA_ARGS__)
#define waveOutGetID(...) W(waveOutGetID)(__VA_ARGS__)
#define waveOutMessage(...) W(waveOutMessage)(__VA_ARGS__)
#define midiOutGetNumDevs(...) W(midiOutGetNumDevs)(__VA_ARGS__)
#define midiOutGetDevCapsA(...) W(midiOutGetDevCapsA)(__VA_ARGS__)
#define midiOutGetDevCapsW(...) W(midiOutGetDevCapsW)(__VA_ARGS__)
#define midiOutGetErrorTextW(...) W(midiOutGetErrorTextW)(__VA_ARGS__)
#define midiOutOpen(...) W(midiOutOpen)(__VA_ARGS__)
#define midiOutClose(...) W(midiOutClose)(__VA_ARGS__)
#define midiOutShortMsg(...) W(midiOutShortMsg)(__VA_ARGS__)
#define midiOutLongMsg(...) W(midiOutLongMsg)(__VA_ARGS__)
#define midiOutPrepareHeader(...) W(midiOutPrepareHeader)(__VA_ARGS__)
#define midiOutUnprepareHeader(...) W(midiOutUnprepareHeader)(__VA_ARGS__)
#define midiOutReset(...) W(midiOutReset)(__VA_ARGS__)
#define midiOutSetVolume(...) W(midiOutSetVolume)(__VA_ARGS__)
#define midiOutGetVolume(...) W(midiOutGetVolume)(__VA_ARGS__)
#define midiOutGetID(...) W(midiOutGetID)(__VA_ARGS__)
#define midiStreamOpen(...) W(midiStreamOpen)(__VA_ARGS__)
#define midiStreamClose(...) W(midiStreamClose)(__VA_ARGS__)
#define midiStreamOut(...) W(midiStreamOut)(__VA_ARGS__)
#define midiStreamPause(...) W(midiStreamPause)(__VA_ARGS__)
#define midiStreamRestart(...) W(midiStreamRestart)(__VA_ARGS__)
#define midiStreamStop(...) W(midiStreamStop)(__VA_ARGS__)
#define midiStreamProperty(...) W(midiStreamProperty)(__VA_ARGS__)
#define midiStreamPosition(...) W(midiStreamPosition)(__VA_ARGS__)
#define PlaySoundW(...) W(PlaySoundW)(__VA_ARGS__)
#define PlaySoundA(...) W(PlaySoundA)(__VA_ARGS__)
#define sndPlaySoundW(...) W(sndPlaySoundW)(__VA_ARGS__)
#define sndPlaySoundA(...) W(sndPlaySoundA)(__VA_ARGS__)

#define OF(name) ((__typeof__(&name))(void *)resolve(ole32_, #name))
#define CoInitializeEx(...) OF(CoInitializeEx)(__VA_ARGS__)
#define CoUninitialize(...) OF(CoUninitialize)(__VA_ARGS__)
#define CoCreateInstance(...) OF(CoCreateInstance)(__VA_ARGS__)
#define CoTaskMemFree(...) OF(CoTaskMemFree)(__VA_ARGS__)

#define UF(name) ((__typeof__(&name))(void *)resolve(user32_, #name))
#define RegisterClassW(...) UF(RegisterClassW)(__VA_ARGS__)
#define CreateWindowExW(...) UF(CreateWindowExW)(__VA_ARGS__)
#define DestroyWindow(...) UF(DestroyWindow)(__VA_ARGS__)
#define DefWindowProcW(...) UF(DefWindowProcW)(__VA_ARGS__)
#define PeekMessageW(...) UF(PeekMessageW)(__VA_ARGS__)
#define DispatchMessageW(...) UF(DispatchMessageW)(__VA_ARGS__)

#define AF(name) ((__typeof__(&name))(void *)resolve(advapi_, #name))
#define RegOpenKeyExW(...) AF(RegOpenKeyExW)(__VA_ARGS__)
#define RegQueryValueExW(...) AF(RegQueryValueExW)(__VA_ARGS__)
#define RegCloseKey(...) AF(RegCloseKey)(__VA_ARGS__)
#define RegCreateKeyExW(...) AF(RegCreateKeyExW)(__VA_ARGS__)
#define RegSetValueExW(...) AF(RegSetValueExW)(__VA_ARGS__)
#define RegDeleteTreeW(...) AF(RegDeleteTreeW)(__VA_ARGS__)

#define N(a) (sizeof(a) / sizeof((a)[0]))
#define M(p, f, ...) ((p)->lpVtbl->f((p), ##__VA_ARGS__))
#define PAT ((void *)(ULONG_PTR)0xccccccccccccccccull)
#define BOGUS ((void *)(ULONG_PTR)0x12345678u)

// ------------------------------------------------------------ GUIDs (Microsoft's headers' values)

#define G(n, a, b, c, d0, d1, d2, d3, d4, d5, d6, d7)                                                                 \
    static const GUID n = {a, b, c, {d0, d1, d2, d3, d4, d5, d6, d7}}
G(g_clsid_enum, 0xBCDE0395, 0xE52F, 0x467C, 0x8E, 0x3D, 0xC4, 0x57, 0x92, 0x91, 0x69, 0x2E);
G(g_iid_enum, 0xA95664D2, 0x9614, 0x4F35, 0xA7, 0x46, 0xDE, 0x8D, 0xB6, 0x36, 0x17, 0xE6);
G(g_iid_client, 0x1CB9AD4C, 0xDBFA, 0x4c32, 0xB1, 0x78, 0xC2, 0xF5, 0x68, 0xA7, 0x03, 0xB2);
G(g_iid_chanvol, 0x1C158861, 0xB533, 0x4B30, 0xB1, 0xCF, 0xE8, 0x53, 0xE5, 0x1C, 0x59, 0xB8);
G(g_iid_sessmgr, 0xBFA971F1, 0x4D5E, 0x40BB, 0x93, 0x5E, 0x96, 0x70, 0x39, 0xBF, 0xBE, 0xE4);
G(g_sub_pcm, 0x00000001, 0x0000, 0x0010, 0x80, 0x00, 0x00, 0xaa, 0x00, 0x38, 0x9b, 0x71);
G(g_sub_float, 0x00000003, 0x0000, 0x0010, 0x80, 0x00, 0x00, 0xaa, 0x00, 0x38, 0x9b, 0x71);
G(g_sub_bogus, 0x12345678, 0x0000, 0x0010, 0x80, 0x00, 0x00, 0xaa, 0x00, 0x38, 0x9b, 0x71);

// DEVINTERFACE_AUDIO_RENDER as text (Microsoft Learn, "DEVINTERFACE_XXX GUIDs").
static const WCHAR render_class[] = L"{e6327cad-dcec-4949-ae8a-991e976a79d2}";

// ------------------------------------------------------------ names, lines, time

static char jb_[16][160];
static unsigned jn_;
static const char *J(const char *a, const char *b) {
    char *d = jb_[jn_++ & 15];
    unsigned k = 0;
    for (unsigned i = 0; a && a[i] && k < 150; i++)
        d[k++] = a[i];
    if (b && *b && k < 150)
        d[k++] = '-';
    for (unsigned i = 0; b && b[i] && k < 158; i++)
        d[k++] = b[i];
    d[k] = 0;
    return d;
}

static const char *outrel(const void *p) {
    return p == PAT ? "untouched" : p ? "set" : "null";
}

static int live(const void *p) {
    return p && p != PAT;
}

static void put16(unsigned char *p, unsigned v) {
    p[0] = (unsigned char)v;
    p[1] = (unsigned char)(v >> 8);
}
static void put32(unsigned char *p, unsigned v) {
    put16(p, v & 0xffff);
    put16(p + 2, v >> 16);
}

static void mr(const char *a, const char *b, MMRESULT r) {
    obs(a, b, (long long)r);
}

/// An MMRESULT, or the exception the call raised.
#define TRYMM(a, b, expr)                                                                                              \
    do {                                                                                                               \
        __try {                                                                                                        \
            mr(a, b, (MMRESULT)(expr));                                                                                \
        } __except (EXCEPTION_EXECUTE_HANDLER) {                                                                       \
            obs_hex(J(a, "exception"), b, GetExceptionCode());                                                         \
        }                                                                                                              \
    } while (0)

/// Text of `n` units at most: printable ASCII as is, other units as \uXXXX.
static void put_text(const WCHAR *s, unsigned n) {
    static const char d[] = "0123456789abcdef";
    for (unsigned i = 0; i < n && s[i]; i++) {
        WCHAR c = s[i];
        if (c >= 0x20 && c < 0x7f) {
            char ch = (char)c;
            out_n(&ch, 1);
        } else {
            char t[6] = {'\\', 'u', d[(c >> 12) & 15], d[(c >> 8) & 15], d[(c >> 4) & 15], d[c & 15]};
            out_n(t, 6);
        }
    }
}

static LARGE_INTEGER qf_;
static long long now_us(void) {
    LARGE_INTEGER c;
    QueryPerformanceCounter(&c);
    return c.QuadPart / qf_.QuadPart * 1000000 + c.QuadPart % qf_.QuadPart * 1000000 / qf_.QuadPart;
}

/// Microseconds as milliseconds with one decimal.
static void put_ms10(long long us) {
    if (us < 0) {
        out("-");
        us = -us;
    }
    long long v = (us + 50) / 100;
    dec(v / 10);
    out(".");
    dec(v % 10);
}

static void obs_ms10(const char *a, const char *b, long long us) {
    head(a, b);
    put_ms10(us);
    out("\n");
}

static int wcontains(const WCHAR *hay, const WCHAR *needle) {
    if (!*needle)
        return 0;
    for (; *hay; hay++) {
        unsigned i = 0;
        while (needle[i] && hay[i]) {
            WCHAR a = hay[i], b = needle[i];
            if (a >= 'A' && a <= 'Z')
                a = (WCHAR)(a + 32);
            if (b >= 'A' && b <= 'Z')
                b = (WCHAR)(b + 32);
            if (a != b)
                break;
            i++;
        }
        if (!needle[i])
            return 1;
    }
    return 0;
}

static void wcopy(WCHAR *d, const WCHAR *s, unsigned cap) {
    unsigned i = 0;
    while (s[i] && i + 1 < cap) {
        d[i] = s[i];
        i++;
    }
    d[i] = 0;
}

/// The shape of a device string: a leading "\\?\" and its bus (the text
/// up to the first '\', '#' or '{', at most 12 units), never the rest.
static void put_prefix(const WCHAR *s) {
    unsigned n = 0;
    if (s[0] == '\\' && s[1] == '\\' && s[2] == '?' && s[3] == '\\')
        n = 4;
    while (s[n] && s[n] != '\\' && s[n] != '#' && s[n] != '{' && n < 16)
        n++;
    put_name(s, n);
}

/// Threads of this process (a count, never ids); -1 without Toolhelp.
/// Resolved at run time, so the probe also runs where it is missing.
#define KF(name) ((__typeof__(&name))(void *)resolve(GetModuleHandleW(L"kernel32.dll"), #name))
static int thread_count(void) {
    if (!has_export(GetModuleHandleW(L"kernel32.dll"), "CreateToolhelp32Snapshot"))
        return -1;
    HANDLE s = KF(CreateToolhelp32Snapshot)(TH32CS_SNAPTHREAD, 0);
    if (s == INVALID_HANDLE_VALUE || !s)
        return -1;
    THREADENTRY32 te;
    te.dwSize = sizeof te;
    int n = 0;
    DWORD pid = GetCurrentProcessId();
    if (KF(Thread32First)(s, &te))
        do {
            if (te.th32OwnerProcessID == pid)
                n++;
            te.dwSize = sizeof te;
        } while (KF(Thread32Next)(s, &te));
    CloseHandle(s);
    return n;
}

// ------------------------------------------------------------ shared state

static UINT ndev_;                    // waveOutGetNumDevs
static UINT pmin_ = 1, pmax_ = 1000000; // timeGetDevCaps
static DWORD(WINAPI *tgt_)(void);
typedef LONG(NTAPI *qres_fn)(PULONG, PULONG, PULONG);
static qres_fn qres_;
typedef void(WINAPI *qit_fn)(PULONGLONG);
static qit_fn qit_, quit_;

static short sil_[44100 * 2];   // one second of 16-bit stereo silence at 44100 Hz (176400 bytes)
#define MS(n) ((DWORD)((n) * 176400ull / 1000) & ~3u) // bytes of n ms at 16-bit stereo 44100 Hz
static WAVEFORMATEX f16_;

static void pcm(WAVEFORMATEX *f, WORD ch, DWORD rate, WORD bits) {
    fill(f, sizeof *f, 0);
    f->wFormatTag = WAVE_FORMAT_PCM;
    f->nChannels = ch;
    f->nSamplesPerSec = rate;
    f->wBitsPerSample = bits;
    f->nBlockAlign = (WORD)(ch * bits / 8);
    f->nAvgBytesPerSec = rate * f->nBlockAlign;
}

static void hdr_init(WAVEHDR *w, void *data, DWORD len) {
    fill(w, sizeof *w, 0);
    w->lpData = data;
    w->dwBufferLength = len;
}

static int wait_done(WAVEHDR *w, int ms) {
    long long end = now_us() + ms * 1000ll;
    while (!(w->dwFlags & WHDR_DONE) && now_us() < end)
        Sleep(2);
    return (w->dwFlags & WHDR_DONE) != 0;
}

static HWAVEOUT open_null(UINT dev, const char *b) {
    HWAVEOUT h = PAT;
    MMRESULT r = waveOutOpen(&h, dev, &f16_, 0, 0, CALLBACK_NULL);
    if (b)
        mr("open", b, r);
    return r == MMSYSERR_NOERROR ? h : 0;
}

static DWORD pos_bytes(HWAVEOUT h) {
    MMTIME mt;
    fill(&mt, sizeof mt, 0);
    mt.wType = TIME_BYTES;
    if (waveOutGetPosition(h, &mt, sizeof mt) != MMSYSERR_NOERROR)
        return 0xffffffff;
    return mt.wType == TIME_BYTES ? mt.u.cb : 0xfffffffe;
}

// ------------------------------------------------------------ loaded modules

static const WCHAR *mods_[] = {L"combase.dll", L"ole32.dll",   L"mmdevapi.dll",  L"audioses.dll", L"user32.dll",
                               L"msacm32.dll", L"wdmaud.drv", L"midimap.dll", L"winmmbase.dll", L"avrt.dll"};
static const char *modn_[] = {"combase", "ole32", "mmdevapi", "audioses", "user32",
                              "msacm32", "wdmaud", "midimap", "winmmbase", "avrt"};

static void loaded(const char *when) {
    for (unsigned i = 0; i < N(mods_); i++)
        obs_s(J("loaded", when), modn_[i], GetModuleHandleW(mods_[i]) ? "yes" : "no");
}

// ------------------------------------------------------------ dlls

/// The export directory of a loaded module (as m9_wasapi_probe's).
static void exports(const char *dll, HMODULE m) {
    if (!m) {
        obs_s("exports", dll, "not-loaded");
        return;
    }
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
        if (fns[i] >= dd->VirtualAddress && fns[i] < dd->VirtualAddress + dd->Size) {
            out(" fwd ");
            out((const char *)(b + fns[i]));
        }
        out("\n");
    }
}

// Task 33's rows (D499): waveOut, time, PlaySound, mmsystemGetVersion and
// the MIDI subset.
static const char *t33_names_[] = {
    "waveOutBreakLoop",      "waveOutClose",          "waveOutGetDevCapsA",     "waveOutGetDevCapsW",
    "waveOutGetErrorTextA",  "waveOutGetErrorTextW",  "waveOutGetID",           "waveOutGetNumDevs",
    "waveOutGetPitch",       "waveOutGetPlaybackRate", "waveOutGetPosition",    "waveOutGetVolume",
    "waveOutMessage",        "waveOutOpen",           "waveOutPause",           "waveOutPrepareHeader",
    "waveOutReset",          "waveOutRestart",        "waveOutSetPitch",        "waveOutSetPlaybackRate",
    "waveOutSetVolume",      "waveOutUnprepareHeader", "waveOutWrite",          "timeBeginPeriod",
    "timeEndPeriod",         "timeGetDevCaps",        "timeGetSystemTime",      "timeGetTime",
    "timeSetEvent",          "timeKillEvent",         "PlaySound",              "PlaySoundA",
    "PlaySoundW",            "sndPlaySoundA",         "sndPlaySoundW",          "mmsystemGetVersion",
    "midiOutClose",          "midiOutGetDevCapsA",    "midiOutGetDevCapsW",     "midiOutGetErrorTextW",
    "midiOutGetNumDevs",     "midiOutLongMsg",        "midiOutOpen",            "midiOutPrepareHeader",
    "midiOutReset",          "midiOutSetVolume",      "midiOutShortMsg",        "midiOutUnprepareHeader",
    "midiStreamClose",       "midiStreamOpen",        "midiStreamOut",          "midiStreamPause",
    "midiStreamProperty",    "midiStreamRestart",     "midiStreamStop"};

static void family_dlls(void) {
    exports("winmm", wm_);
    for (unsigned i = 0; i < N(t33_names_); i++)
        obs_s("has-export", t33_names_[i], has_export(wm_, t33_names_[i]) ? "yes" : "no");
    version_fn v = (version_fn)(void *)resolve(wm_, "mmsystemGetVersion");
    obs_hex("mmsystem-version", "", v());
}

// ------------------------------------------------------------ time-caps

static void family_time_caps(void) {
    static TIMECAPS tc;
    static const UINT sizes[] = {sizeof(TIMECAPS), 0, 4, 7, 12, 16};
    for (unsigned i = 0; i < N(sizes); i++) {
        fill(&tc, sizeof tc, 0xcc);
        MMRESULT r = timeGetDevCaps(&tc, sizes[i]);
        head("timecaps", num(sizes[i]));
        dec(r);
        out(" ");
        if (tc.wPeriodMin == 0xccccccccu && tc.wPeriodMax == 0xccccccccu)
            out("untouched");
        else {
            dec(tc.wPeriodMin);
            out(" ");
            dec(tc.wPeriodMax);
        }
        out("\n");
        if (i == 0 && r == MMSYSERR_NOERROR) {
            pmin_ = tc.wPeriodMin;
            pmax_ = tc.wPeriodMax;
        }
    }
    TRYMM("timecaps", "null", timeGetDevCaps(0, sizeof tc));

    static MMTIME mt;
    static const UINT msz[] = {sizeof(MMTIME), 0, 4, 8, 16};
    static const UINT types[] = {TIME_BYTES, TIME_MS, TIME_SAMPLES, TIME_SMPTE};
    for (unsigned i = 0; i < N(msz); i++)
        for (unsigned t = 0; t < (i == 0 ? N(types) : 1); t++) {
            fill(&mt, sizeof mt, 0xcc);
            mt.wType = types[t];
            DWORD t0 = tgt_();
            MMRESULT r = timeGetSystemTime(&mt, msz[i]);
            DWORD t1 = tgt_();
            head("systime", J(num(msz[i]), num(types[t])));
            dec(r);
            out(" type=");
            dec(mt.wType);
            out(" ");
            if (mt.u.ms == 0xccccccccu)
                out("untouched");
            else
                out(mt.u.ms - t0 <= t1 - t0 ? "within-timeGetTime" : "outside-timeGetTime");
            out("\n");
        }
    TRYMM("systime", "null", timeGetSystemTime(0, sizeof mt));
}

// ------------------------------------------------------------ time-period

static void res_line(const char *b) {
    ULONG mx = 0, mn = 0, cur = 0;
    LONG s = qres_(&mx, &mn, &cur);
    head("period-resolution", b);
    hex((unsigned)s);
    out(" ");
    dec(mx);
    out(" ");
    dec(mn);
    out(" ");
    dec(cur);
    out("\n");
}

#define BP(b, v) mr("period-begin", b, timeBeginPeriod(v))
#define EP(b, v) mr("period-end", b, timeEndPeriod(v))

static void family_time_period(void) {
    res_line("initial");
    BP("0", 0);
    EP("0", 0);
    BP("1", 1);
    res_line("after-begin-1");
    EP("1", 1);
    res_line("after-end-1");
    EP("1-unmatched", 1);
    EP("7-never", 7);
    BP("5-a", 5);
    BP("5-b", 5);
    EP("5-a", 5);
    EP("5-b", 5);
    EP("5-c", 5);
    BP("2", 2);
    BP("10", 10);
    res_line("held-2-10");
    EP("2", 2);
    res_line("held-10");
    EP("10", 10);
    res_line("held-none");
    BP("max", pmax_);
    EP("max", pmax_);
    BP("max+1", pmax_ + 1);
    EP("max+1", pmax_ + 1);
    BP("ffffffff", 0xffffffffu);
    EP("ffffffff", 0xffffffffu);
    // An end past wPeriodMax with no begin (D510 item 8).
    EP("max+1-never", pmax_ + 1);
    EP("ffffffff-never", 0xffffffffu);
    BP("16", 16);
    res_line("held-16");
    EP("16", 16);
    res_line("final");
}

// ------------------------------------------------------------ time-clock

static DWORD qpc_ms(void) {
    LARGE_INTEGER q;
    QueryPerformanceCounter(&q);
    return (DWORD)(q.QuadPart / qf_.QuadPart * 1000 + q.QuadPart % qf_.QuadPart * 1000 / qf_.QuadPart);
}

static void clock_rel(const char *b) {
    ULONGLONG it = 0, ut = 0;
    DWORD t = tgt_();
    DWORD k = GetTickCount();
    DWORD q = qpc_ms();
    qit_(&it);
    quit_(&ut);
    head("clock-rel", b);
    out("tgt-tick=");
    dec((int)(t - k));
    out(" tgt-qpc=");
    dec((int)(t - q));
    out(" tgt-interrupt=");
    dec((int)(t - (DWORD)(it / 10000)));
    out(" tgt-unbiased=");
    dec((int)(t - (DWORD)(ut / 10000)));
    out("\n");
}

/// Distinct values of `f` over 300 ms, and the smallest and largest step.
static void steps(const char *b, DWORD(WINAPI *f)(void)) {
    long long end = now_us() + 300000;
    DWORD prev = f(), distinct = 1, mn = 0xffffffffu, mx = 0;
    while (now_us() < end) {
        DWORD v = f();
        if (v != prev) {
            DWORD d = v - prev;
            distinct++;
            if (d < mn)
                mn = d;
            if (d > mx)
                mx = d;
            prev = v;
        }
    }
    head("clock-steps", b);
    dec(distinct);
    out(" ");
    dec(mn == 0xffffffffu ? 0 : mn);
    out(" ");
    dec(mx);
    out("\n");
}

static void sleep1(const char *b) {
    long long t0 = now_us();
    for (int i = 0; i < 20; i++)
        Sleep(1);
    obs_ms10("clock-sleep1", b, (now_us() - t0) / 20);
}

static void family_time_clock(void) {
    obs("clock-qpc-freq", "", qf_.QuadPart);
    clock_rel("start");
    steps("tgt-noperiod", tgt_);
    steps("tick-noperiod", GetTickCount);
    sleep1("noperiod");
    mr("clock-begin", "1", timeBeginPeriod(1));
    steps("tgt-period1", tgt_);
    steps("tick-period1", GetTickCount);
    sleep1("period1");
    clock_rel("period1");
    mr("clock-end", "1", timeEndPeriod(1));
    // timeGetTime never goes back across 1 s of calls.
    DWORD prev = tgt_(), back = 0;
    long long end = now_us() + 1000000;
    while (now_us() < end) {
        DWORD v = tgt_();
        if ((int)(v - prev) < 0)
            back++;
        prev = v;
    }
    obs("clock-tgt-backwards", "", back);
}

// ------------------------------------------------------------ midi

static MIDIHDR mh_;
static char mdata_[16];
static UINT mn_; // midiOutGetNumDevs

static void midi_handles(const char *b, HMIDIOUT h, HMIDISTRM s) {
    static char nm[64];
    DWORD v = 0;
    UINT id = 0;
    static BYTE prop[8];
    MMTIME mt;
    fill(&mh_, sizeof mh_, 0);
    mh_.lpData = mdata_;
    mh_.dwBufferLength = sizeof mdata_;
    const char *a = J("midi-handle", b);
    for (unsigned k = 0; a[k] && k < 63; k++)
        nm[k] = a[k], nm[k + 1] = 0;
    TRYMM(nm, "short", midiOutShortMsg(h, 0x00007f90));
    TRYMM(nm, "long", midiOutLongMsg(h, &mh_, sizeof mh_));
    TRYMM(nm, "prepare", midiOutPrepareHeader(h, &mh_, sizeof mh_));
    TRYMM(nm, "unprepare", midiOutUnprepareHeader(h, &mh_, sizeof mh_));
    TRYMM(nm, "reset", midiOutReset(h));
    TRYMM(nm, "setvolume", midiOutSetVolume(h, 0xffffffffu));
    TRYMM(nm, "getvolume", midiOutGetVolume(h, &v));
    TRYMM(nm, "getid", midiOutGetID(h, &id));
    TRYMM(nm, "close", midiOutClose(h));
    fill(&mt, sizeof mt, 0);
    mt.wType = TIME_MS;
    TRYMM(nm, "stream-out", midiStreamOut(s, &mh_, sizeof mh_));
    TRYMM(nm, "stream-pause", midiStreamPause(s));
    TRYMM(nm, "stream-restart", midiStreamRestart(s));
    TRYMM(nm, "stream-stop", midiStreamStop(s));
    put32(prop, sizeof prop);
    TRYMM(nm, "stream-property", midiStreamProperty(s, prop, MIDIPROP_GET | MIDIPROP_TEMPO));
    TRYMM(nm, "stream-position", midiStreamPosition(s, &mt, sizeof mt));
    TRYMM(nm, "stream-close", midiStreamClose(s));
}

static void midi_caps(const char *b, UINT_PTR id) {
    static MIDIOUTCAPSW cw;
    static MIDIOUTCAPSA ca;
    fill(&cw, sizeof cw, 0xcc);
    MMRESULT r = midiOutGetDevCapsW(id, &cw, sizeof cw);
    head("midi-caps-w", b);
    dec(r);
    if (r == MMSYSERR_NOERROR) {
        out(" mid=");
        dec(cw.wMid);
        out(" pid=");
        dec(cw.wPid);
        out(" tech=");
        dec(cw.wTechnology);
        out(" voices=");
        dec(cw.wVoices);
        out(" notes=");
        dec(cw.wNotes);
        out(" chmask=");
        hex(cw.wChannelMask);
        out(" support=");
        hex(cw.dwSupport);
        out(" namelen=");
        dec(wlen(cw.szPname));
    }
    out("\n");
    fill(&ca, sizeof ca, 0xcc);
    mr("midi-caps-a", b, midiOutGetDevCapsA(id, &ca, sizeof ca));
    mr("midi-caps-w-size0", b, midiOutGetDevCapsW(id, &cw, 0));
    mr("midi-caps-w-size4", b, midiOutGetDevCapsW(id, &cw, 4));
    TRYMM("midi-caps-w-null", b, midiOutGetDevCapsW(id, 0, sizeof cw));
}

static void midi_open(const char *b, UINT id) {
    HMIDIOUT h = PAT;
    MMRESULT r = midiOutOpen(&h, id, 0, 0, CALLBACK_NULL);
    head("midi-open", b);
    dec(r);
    out(" ");
    out(outrel(h));
    out("\n");
    if (r == MMSYSERR_NOERROR)
        mr("midi-open-close", b, midiOutClose(h)); // nothing is sent: the probe plays no MIDI
    HMIDISTRM s = PAT;
    UINT dev = id;
    r = midiStreamOpen(&s, &dev, 1, 0, 0, CALLBACK_NULL);
    head("midi-stream-open", b);
    dec(r);
    out(" ");
    out(outrel(s));
    out(dev == id ? " id-same" : " id-changed");
    out("\n");
    // What *puDeviceID became (D510 item 8): never an address.
    head("midi-stream-open-id", b);
    if (dev == id)
        out("same");
    else if (dev == 0)
        out("zero");
    else if (dev == MIDI_MAPPER)
        out("mapper");
    else if (dev == mn_)
        out("numdevs");
    else if (dev < 0x10000) {
        out("small ");
        dec(dev);
    } else
        out("other");
    out("\n");
    if (r == MMSYSERR_NOERROR)
        mr("midi-stream-open-close", b, midiStreamClose(s));
}

static void family_midi(void) {
    UINT n = midiOutGetNumDevs();
    mn_ = n;
    obs("midi-numdevs", "", n);
    midi_caps("0", 0);
    midi_caps("numdevs", n);
    midi_caps("mapper", (UINT_PTR)(UINT)MIDI_MAPPER);
    TRYMM("midi-caps-w-size0-null", "", midiOutGetDevCapsW(n, 0, 0)); // D510 item 8
    midi_open("0", 0);
    midi_open("numdevs", n);
    midi_open("mapper", MIDI_MAPPER);
    TRYMM("midi-open", "null-handle", midiOutOpen(0, n, 0, 0, CALLBACK_NULL));
    HMIDIOUT h = PAT;
    TRYMM("midi-open", "bad-window", midiOutOpen(&h, n, (DWORD_PTR)BOGUS, 0, CALLBACK_WINDOW));
    obs_s("midi-open-bad-window-handle", "", outrel(h)); // D510 item 8
    h = PAT;
    TRYMM("midi-open", "bad-flag", midiOutOpen(&h, n, 0, 0, 0x00070000));
    HMIDISTRM s = PAT;
    UINT dev = MIDI_MAPPER;
    TRYMM("midi-stream-open", "cmidi0", midiStreamOpen(&s, &dev, 0, 0, 0, CALLBACK_NULL));
    if (live(s))
        midiStreamClose(s);
    s = PAT;
    dev = MIDI_MAPPER;
    TRYMM("midi-stream-open", "cmidi2", midiStreamOpen(&s, &dev, 2, 0, 0, CALLBACK_NULL));
    if (live(s))
        midiStreamClose(s);
    s = PAT;
    TRYMM("midi-stream-open", "null-id", midiStreamOpen(&s, 0, 1, 0, 0, CALLBACK_NULL));
    if (live(s))
        midiStreamClose(s);
    // midiOutSetVolume also takes a device identifier.
    mr("midi-setvolume-id", "0", midiOutSetVolume((HMIDIOUT)(UINT_PTR)0, 0xffffffffu));
    mr("midi-setvolume-id", "numdevs", midiOutSetVolume((HMIDIOUT)(UINT_PTR)n, 0xffffffffu));
    midi_handles("null", 0, 0);
    midi_handles("bogus", (HMIDIOUT)BOGUS, (HMIDISTRM)BOGUS);
}

// ------------------------------------------------------------ wave-nodevice

static void wave_handles(const char *b, HWAVEOUT h) {
    static WAVEHDR w;
    static char nm[64];
    DWORD v = 0;
    UINT id = 0;
    MMTIME mt;
    const char *a = J("wave-handle", b);
    for (unsigned k = 0; a[k] && k < 63; k++)
        nm[k] = a[k], nm[k + 1] = 0;
    hdr_init(&w, sil_, 64);
    fill(&mt, sizeof mt, 0);
    mt.wType = TIME_BYTES;
    TRYMM(nm, "prepare", waveOutPrepareHeader(h, &w, sizeof w));
    TRYMM(nm, "write", waveOutWrite(h, &w, sizeof w));
    TRYMM(nm, "unprepare", waveOutUnprepareHeader(h, &w, sizeof w));
    TRYMM(nm, "reset", waveOutReset(h));
    TRYMM(nm, "pause", waveOutPause(h));
    TRYMM(nm, "restart", waveOutRestart(h));
    TRYMM(nm, "breakloop", waveOutBreakLoop(h));
    TRYMM(nm, "position", waveOutGetPosition(h, &mt, sizeof mt));
    TRYMM(nm, "getpitch", waveOutGetPitch(h, &v));
    TRYMM(nm, "setpitch", waveOutSetPitch(h, 0x10000));
    TRYMM(nm, "getrate", waveOutGetPlaybackRate(h, &v));
    TRYMM(nm, "setrate", waveOutSetPlaybackRate(h, 0x10000));
    TRYMM(nm, "getvolume", waveOutGetVolume(h, &v));
    TRYMM(nm, "setvolume", waveOutSetVolume(h, 0xffffffffu));
    TRYMM(nm, "getid", waveOutGetID(h, &id));
    TRYMM(nm, "message", waveOutMessage(h, 0x4321, 0, 0));
    TRYMM(nm, "close", waveOutClose(h));
}

static void open_answer(const char *b, UINT id) {
    HWAVEOUT h = PAT;
    MMRESULT r = waveOutOpen(&h, id, &f16_, 0, 0, CALLBACK_NULL);
    head("wave-open", b);
    dec(r);
    out(" ");
    out(outrel(h));
    out("\n");
    if (r == MMSYSERR_NOERROR)
        waveOutClose(h);
    mr("wave-open-query", b, waveOutOpen(0, id, &f16_, 0, 0, WAVE_FORMAT_QUERY));
    static WAVEOUTCAPSW cw;
    mr("wave-caps", b, waveOutGetDevCapsW(id, &cw, sizeof cw));
}

static void family_wave_nodevice(void) {
    ndev_ = waveOutGetNumDevs();
    obs("wave-numdevs", "", ndev_);
    loaded("after-numdevs");
    open_answer("mapper", WAVE_MAPPER);
    open_answer("0", 0);
    open_answer("numdevs", ndev_);
    open_answer("numdevs+1", ndev_ + 1);
    open_answer("fffffffe", 0xfffffffeu);
    HWAVEOUT h = PAT;
    TRYMM("wave-open", "null-format", waveOutOpen(&h, WAVE_MAPPER, 0, 0, 0, CALLBACK_NULL));
    if (live(h))
        waveOutClose(h);
    TRYMM("wave-open", "null-handle", waveOutOpen(0, WAVE_MAPPER, &f16_, 0, 0, CALLBACK_NULL));
    static const DWORD badflags[] = {0x0020, 0x0040, 0x8000, 0x00060000, 0x00070000, 0x80000000u};
    for (unsigned i = 0; i < N(badflags); i++) {
        h = PAT;
        TRYMM("wave-open-flag", numx(badflags[i]), waveOutOpen(&h, WAVE_MAPPER, &f16_, 0, 0, badflags[i]));
        if (live(h))
            waveOutClose(h);
        TRYMM("wave-open-flag-query", numx(badflags[i]),
              waveOutOpen(0, WAVE_MAPPER, &f16_, 0, 0, badflags[i] | WAVE_FORMAT_QUERY));
    }
    DWORD v = 0xcccccccc;
    MMRESULT r = waveOutGetVolume((HWAVEOUT)(UINT_PTR)WAVE_MAPPER, &v);
    head("wave-getvolume-id", "mapper");
    dec(r);
    out(" ");
    hex(v);
    out("\n");
    v = 0xcccccccc;
    r = waveOutGetVolume((HWAVEOUT)(UINT_PTR)0, &v);
    head("wave-getvolume-id", "0");
    dec(r);
    out(" ");
    hex(v);
    out("\n");
    UINT id = 0xcccccccc;
    TRYMM("wave-getid", "null-handle", waveOutGetID(0, &id));
    wave_handles("null", 0);
    wave_handles("bogus", (HWAVEOUT)BOGUS);
}

// ------------------------------------------------------------ wave-devices

static IMMDeviceEnumerator *com_enum(void) {
    IMMDeviceEnumerator *e = 0;
    HRESULT h = CoCreateInstance(&g_clsid_enum, 0, CLSCTX_ALL, &g_iid_enum, (void **)&e);
    return SUCCEEDED(h) ? e : 0;
}

static WCHAR ep_ids_[16][160];
static unsigned ep_n_;

static int ep_index(const WCHAR *s) {
    for (unsigned k = 0; k < ep_n_; k++)
        if (wcontains(s, ep_ids_[k]))
            return (int)k;
    return -1;
}

static int default_index(IMMDeviceEnumerator *en, ERole role) {
    IMMDevice *d = 0;
    int k = -2;
    if (M(en, GetDefaultAudioEndpoint, eRender, role, &d) == S_OK && d) {
        WCHAR *id = 0;
        if (M(d, GetId, &id) == S_OK && id) {
            k = -1;
            for (unsigned i = 0; i < ep_n_; i++)
                if (wcontains(id, ep_ids_[i]) && wcontains(ep_ids_[i], id))
                    k = (int)i;
            CoTaskMemFree(id);
        }
        M(d, Release);
    }
    return k;
}

static void com_endpoints(void) {
    ep_n_ = 0;
    IMMDeviceEnumerator *en = com_enum();
    if (!en) {
        obs_s("com-enumerator", "", "none");
        return;
    }
    IMMDeviceCollection *c = 0;
    if (M(en, EnumAudioEndpoints, eRender, DEVICE_STATE_ACTIVE, &c) == S_OK && c) {
        UINT k = 0;
        M(c, GetCount, &k);
        for (UINT i = 0; i < k && i < 16; i++) {
            IMMDevice *d = 0;
            if (M(c, Item, i, &d) != S_OK || !d)
                continue;
            WCHAR *id = 0;
            if (M(d, GetId, &id) == S_OK && id) {
                wcopy(ep_ids_[ep_n_++], id, 160);
                CoTaskMemFree(id);
            }
            M(d, Release);
        }
        M(c, Release);
    }
    obs("com-render-endpoints", "", ep_n_);
    obs("com-default-index", "console", default_index(en, eConsole));
    obs("com-default-index", "multimedia", default_index(en, eMultimedia));
    obs("com-default-index", "communications", default_index(en, eCommunications));
    M(en, Release);
}

static WCHAR sbuf_[1024];

/// A string query of waveOutMessage: the SIZE message, then the string.
static void msg_string(const char *a, const char *b, HWAVEOUT h, UINT size_msg, UINT msg) {
    ULONG size = 0xcccccccc;
    MMRESULT r = waveOutMessage(h, size_msg, (DWORD_PTR)&size, 0);
    head(J(a, "size"), b);
    dec(r);
    out(" ");
    dec(size);
    out("\n");
    if (r != MMSYSERR_NOERROR || size == 0 || size > sizeof sbuf_)
        return;
    fill(sbuf_, sizeof sbuf_, 0);
    r = waveOutMessage(h, msg, (DWORD_PTR)sbuf_, size);
    head(a, b);
    dec(r);
    if (r == MMSYSERR_NOERROR) {
        out(" len=");
        dec(wlen(sbuf_));
        out(" prefix=");
        put_prefix(sbuf_);
        out(" render-class=");
        out(wcontains(sbuf_, render_class) ? "yes" : "no");
        out(" endpoint-index=");
        dec(ep_index(sbuf_));
    }
    out("\n");
}

static void caps_line(const char *b, UINT_PTR id) {
    static WAVEOUTCAPSW cw;
    static WAVEOUTCAPSA ca;
    fill(&cw, sizeof cw, 0xcc);
    MMRESULT r = waveOutGetDevCapsW(id, &cw, sizeof cw);
    head("caps-w", b);
    dec(r);
    if (r == MMSYSERR_NOERROR) {
        out(" mid=");
        dec(cw.wMid);
        out(" pid=");
        dec(cw.wPid);
        out(" ver=");
        hex(cw.vDriverVersion);
        out(" formats=");
        hex(cw.dwFormats);
        out(" ch=");
        dec(cw.wChannels);
        out(" res1=");
        dec(cw.wReserved1);
        out(" support=");
        hex(cw.dwSupport);
        out(" namelen=");
        dec(wlen(cw.szPname));
    }
    out("\n");
    fill(&ca, sizeof ca, 0xcc);
    MMRESULT ra = waveOutGetDevCapsA(id, &ca, sizeof ca);
    head("caps-a", b);
    dec(ra);
    if (ra == MMSYSERR_NOERROR && r == MMSYSERR_NOERROR)
        out(ca.dwFormats == cw.dwFormats && ca.dwSupport == cw.dwSupport && ca.wChannels == cw.wChannels ? " same-as-w"
                                                                                                          : " other");
    out("\n");
}

static void family_wave_devices(void) {
    if (!ndev_) {
        obs_s("wave-devices", "", "skipped no-device");
        return;
    }
    caps_line("mapper", (UINT_PTR)(UINT)WAVE_MAPPER);
    for (UINT i = 0; i < ndev_ && i < 8; i++)
        caps_line(num(i), i);
    caps_line("numdevs", ndev_);
    static WAVEOUTCAPSW cw;
    static const UINT sizes[] = {0, 4, sizeof(WAVEOUTCAPSW) - 1, sizeof(WAVEOUTCAPS2W)};
    for (unsigned i = 0; i < N(sizes); i++) {
        fill(&cw, sizeof cw, 0xcc);
        mr("caps-w-size", num(sizes[i]), waveOutGetDevCapsW((UINT_PTR)(UINT)WAVE_MAPPER, &cw, sizes[i]));
    }
    TRYMM("caps-w", "null", waveOutGetDevCapsW((UINT_PTR)(UINT)WAVE_MAPPER, 0, sizeof cw));

    // The device list against mmdevapi's render endpoints (D500 item 3).
    ole32_ = LoadLibraryW(L"ole32.dll");
    CoInitializeEx(0, COINIT_MULTITHREADED);
    com_endpoints();
    HWAVEOUT mapper = (HWAVEOUT)(UINT_PTR)WAVE_MAPPER;
    for (UINT i = 0; i < ndev_ && i < 8; i++) {
        HWAVEOUT d = (HWAVEOUT)(UINT_PTR)i;
        msg_string("msg-function-instance", J("dev", num(i)), d, DRV_QUERYFUNCTIONINSTANCEIDSIZE,
                   DRV_QUERYFUNCTIONINSTANCEID);
        msg_string("msg-device-interface", J("dev", num(i)), d, DRV_QUERYDEVICEINTERFACESIZE, DRV_QUERYDEVICEINTERFACE);
        mr("msg-mappable", J("dev", num(i)), waveOutMessage(d, DRV_QUERYMAPPABLE, 0, 0));
    }
    msg_string("msg-function-instance", "mapper", mapper, DRV_QUERYFUNCTIONINSTANCEIDSIZE,
               DRV_QUERYFUNCTIONINSTANCEID);
    msg_string("msg-device-interface", "mapper", mapper, DRV_QUERYDEVICEINTERFACESIZE, DRV_QUERYDEVICEINTERFACE);
    static const UINT mapmsg[] = {DRVM_MAPPER_PREFERRED_GET, DRVM_MAPPER_CONSOLEVOICECOM_GET};
    static const char *mapn[] = {"preferred-get", "consolevoicecom-get"};
    for (unsigned i = 0; i < N(mapmsg); i++) {
        DWORD dev = 0xcccccccc, flags = 0xcccccccc;
        MMRESULT r = waveOutMessage(mapper, mapmsg[i], (DWORD_PTR)&dev, (DWORD_PTR)&flags);
        head("msg", J(mapn[i], "mapper"));
        dec(r);
        out(" dev=");
        dec((int)dev);
        out(" flags=");
        hex(flags);
        out("\n");
        dev = flags = 0xcccccccc;
        mr("msg", J(mapn[i], "dev0"), waveOutMessage((HWAVEOUT)(UINT_PTR)0, mapmsg[i], (DWORD_PTR)&dev, (DWORD_PTR)&flags));
    }
    mr("msg-mappable", "mapper", waveOutMessage(mapper, DRV_QUERYMAPPABLE, 0, 0));
    mr("msg-unknown", "mapper", waveOutMessage(mapper, 0x4321, 0, 0));
    mr("msg-unknown", "dev0", waveOutMessage((HWAVEOUT)(UINT_PTR)0, 0x4321, 0, 0));
    mr("msg-reserved-99", "dev0", waveOutMessage((HWAVEOUT)(UINT_PTR)0, DRV_RESERVED + 99, 0, 0));
    mr("msg-user", "dev0", waveOutMessage((HWAVEOUT)(UINT_PTR)0, DRV_USER, 0, 0));
    CoUninitialize();
    loaded("after-devices");
}

// ------------------------------------------------------------ wave-formats

typedef struct {
    const char *n;
    WORD tag, ch;
    DWORD rate;
    WORD bits, valid;
    DWORD mask;
    BYTE sub;          // extensible subformat: 0 none, 1 PCM, 2 float, 3 unknown
    signed char align; // added to nBlockAlign
    signed char avg;   // added to nAvgBytesPerSec
    short cb;          // cbSize, -1 for the default
} Fc;

#define PCM WAVE_FORMAT_PCM
#define FLT WAVE_FORMAT_IEEE_FLOAT
static const Fc fcs_[] = {
    {"pcm16-2-44100", PCM, 2, 44100, 16, 0, 0, 0, 0, 0, -1},
    {"pcm8-1-22050", PCM, 1, 22050, 8, 0, 0, 0, 0, 0, -1},
    {"pcm8-2-44100", PCM, 2, 44100, 8, 0, 0, 0, 0, 0, -1},
    {"pcm16-1-8000", PCM, 1, 8000, 16, 0, 0, 0, 0, 0, -1},
    {"pcm16-2-11025", PCM, 2, 11025, 16, 0, 0, 0, 0, 0, -1},
    {"pcm16-2-22050", PCM, 2, 22050, 16, 0, 0, 0, 0, 0, -1},
    {"pcm16-2-48000", PCM, 2, 48000, 16, 0, 0, 0, 0, 0, -1},
    {"pcm16-2-88200", PCM, 2, 88200, 16, 0, 0, 0, 0, 0, -1},
    {"pcm16-2-96000", PCM, 2, 96000, 16, 0, 0, 0, 0, 0, -1},
    {"pcm16-2-192000", PCM, 2, 192000, 16, 0, 0, 0, 0, 0, -1},
    {"pcm16-2-384000", PCM, 2, 384000, 16, 0, 0, 0, 0, 0, -1},
    {"pcm16-2-768000", PCM, 2, 768000, 16, 0, 0, 0, 0, 0, -1},
    {"pcm16-2-1000", PCM, 2, 1000, 16, 0, 0, 0, 0, 0, -1},
    {"pcm16-2-999", PCM, 2, 999, 16, 0, 0, 0, 0, 0, -1},
    {"pcm16-2-100", PCM, 2, 100, 16, 0, 0, 0, 0, 0, -1},
    {"pcm16-2-0", PCM, 2, 0, 16, 0, 0, 0, 0, 0, -1},
    {"pcm24-2-48000", PCM, 2, 48000, 24, 0, 0, 0, 0, 0, -1},
    {"pcm32-2-48000", PCM, 2, 48000, 32, 0, 0, 0, 0, 0, -1},
    {"pcm12-2-48000", PCM, 2, 48000, 12, 0, 0, 0, 0, 0, -1},
    {"pcm0-2-48000", PCM, 2, 48000, 0, 0, 0, 0, 0, 0, -1},
    {"pcm64-2-48000", PCM, 2, 48000, 64, 0, 0, 0, 0, 0, -1},
    {"pcm16-3-48000", PCM, 3, 48000, 16, 0, 0, 0, 0, 0, -1},
    {"pcm16-4-48000", PCM, 4, 48000, 16, 0, 0, 0, 0, 0, -1},
    {"pcm16-6-48000", PCM, 6, 48000, 16, 0, 0, 0, 0, 0, -1},
    {"pcm16-8-48000", PCM, 8, 48000, 16, 0, 0, 0, 0, 0, -1},
    {"pcm16-9-48000", PCM, 9, 48000, 16, 0, 0, 0, 0, 0, -1},
    {"pcm16-16-48000", PCM, 16, 48000, 16, 0, 0, 0, 0, 0, -1},
    {"pcm16-0-48000", PCM, 0, 48000, 16, 0, 0, 0, 0, 0, -1},
    {"pcm16-2-align3", PCM, 2, 44100, 16, 0, 0, 0, -1, 0, -1},
    {"pcm16-2-align8", PCM, 2, 44100, 16, 0, 0, 0, 4, 0, -1},
    {"pcm16-2-avg-plus1", PCM, 2, 44100, 16, 0, 0, 0, 0, 1, -1},
    {"pcm16-2-cbsize32", PCM, 2, 44100, 16, 0, 0, 0, 0, 0, 32},
    {"float32-2-48000", FLT, 2, 48000, 32, 0, 0, 0, 0, 0, -1},
    {"float32-1-44100", FLT, 1, 44100, 32, 0, 0, 0, 0, 0, -1},
    {"float64-2-48000", FLT, 2, 48000, 64, 0, 0, 0, 0, 0, -1},
    {"float16-2-48000", FLT, 2, 48000, 16, 0, 0, 0, 0, 0, -1},
    {"ext-pcm16-2", 0, 2, 48000, 16, 16, 3, 1, 0, 0, -1},
    {"ext-pcm24-2", 0, 2, 48000, 24, 24, 3, 1, 0, 0, -1},
    {"ext-pcm24in32-2", 0, 2, 48000, 32, 24, 3, 1, 0, 0, -1},
    {"ext-pcm32-2", 0, 2, 48000, 32, 32, 3, 1, 0, 0, -1},
    {"ext-float32-2", 0, 2, 48000, 32, 32, 3, 2, 0, 0, -1},
    {"ext-float32-2-192000", 0, 2, 192000, 32, 32, 3, 2, 0, 0, -1},
    {"ext-pcm16-6", 0, 6, 48000, 16, 16, 0x3f, 1, 0, 0, -1},
    {"ext-pcm16-8", 0, 8, 48000, 16, 16, 0x63f, 1, 0, 0, -1},
    {"ext-pcm16-2-mask0", 0, 2, 48000, 16, 16, 0, 1, 0, 0, -1},
    {"ext-pcm16-2-mask3bits", 0, 2, 48000, 16, 16, 7, 1, 0, 0, -1},
    {"ext-pcm16-2-valid32", 0, 2, 48000, 16, 32, 3, 1, 0, 0, -1},
    {"ext-pcm16-2-badsub", 0, 2, 48000, 16, 16, 3, 3, 0, 0, -1},
    {"ext-pcm16-2-cb0", 0, 2, 48000, 16, 16, 3, 1, 0, 0, 0},
    {"unknown-tag", 0x1234, 2, 44100, 16, 0, 0, 0, 0, 0, -1},
};

static union {
    WAVEFORMATEXTENSIBLE x;
    unsigned char b[128];
} fb_;

static const WAVEFORMATEX *mkfmt(const Fc *c) {
    fill(&fb_, sizeof fb_, 0);
    WAVEFORMATEX *f = &fb_.x.Format;
    WORD align = (WORD)(c->ch * c->bits / 8);
    f->wFormatTag = c->sub ? WAVE_FORMAT_EXTENSIBLE : c->tag;
    f->nChannels = c->ch;
    f->nSamplesPerSec = c->rate;
    f->wBitsPerSample = c->bits;
    f->nBlockAlign = (WORD)(align + c->align);
    f->nAvgBytesPerSec = c->rate * align + (DWORD)(int)c->avg;
    f->cbSize = c->cb >= 0 ? (WORD)c->cb : c->sub ? 22 : 0;
    if (c->sub) {
        fb_.x.Samples.wValidBitsPerSample = c->valid;
        fb_.x.dwChannelMask = c->mask;
        fb_.x.SubFormat = c->sub == 1 ? g_sub_pcm : c->sub == 2 ? g_sub_float : g_sub_bogus;
    }
    return f;
}

/// The compressed formats of mmreg.h, with their documented layouts:
/// 0 MS ADPCM, 1 IMA ADPCM, 2 GSM 6.10, 3 MPEG layer 3.
static const WAVEFORMATEX *mkcomp(int which) {
    fill(&fb_, sizeof fb_, 0);
    unsigned char *b = fb_.b;
    switch (which) {
    case 0: { // ADPCMWAVEFORMAT, mono 22050 Hz, 512-byte blocks, 7 coefficients
        static const short coef[14] = {256, 0, 512, -256, 0, 0, 192, 64, 240, 0, 460, -208, 392, -232};
        put16(b, WAVE_FORMAT_ADPCM);
        put16(b + 2, 1);
        put32(b + 4, 22050);
        put32(b + 8, 22050 * 512 / 1012);
        put16(b + 12, 512);
        put16(b + 14, 4);
        put16(b + 16, 32);
        put16(b + 18, 1012);
        put16(b + 20, 7);
        for (int i = 0; i < 14; i++)
            put16(b + 22 + 2 * i, (unsigned short)coef[i]);
        break;
    }
    case 1: // IMAADPCMWAVEFORMAT, mono 22050 Hz, 512-byte blocks
        put16(b, WAVE_FORMAT_IMA_ADPCM);
        put16(b + 2, 1);
        put32(b + 4, 22050);
        put32(b + 8, 22050 * 512 / 1017);
        put16(b + 12, 512);
        put16(b + 14, 4);
        put16(b + 16, 2);
        put16(b + 18, 1017);
        break;
    case 2: // GSM610WAVEFORMAT, mono 8000 Hz
        put16(b, WAVE_FORMAT_GSM610);
        put16(b + 2, 1);
        put32(b + 4, 8000);
        put32(b + 8, 1625);
        put16(b + 12, 65);
        put16(b + 14, 0);
        put16(b + 16, 2);
        put16(b + 18, 320);
        break;
    default: // MPEGLAYER3WAVEFORMAT, stereo 44100 Hz, 128 kbit/s
        put16(b, WAVE_FORMAT_MPEGLAYER3);
        put16(b + 2, 2);
        put32(b + 4, 44100);
        put32(b + 8, 16000);
        put16(b + 12, 1);
        put16(b + 14, 0);
        put16(b + 16, 12);
        put16(b + 18, 1);       // MPEGLAYER3_ID_MPEG
        put32(b + 20, 2);       // MPEGLAYER3_FLAG_PADDING_OFF
        put16(b + 24, 417);     // nBlockSize
        put16(b + 26, 1);       // nFramesPerBlock
        put16(b + 28, 1393);    // nCodecDelay
        break;
    }
    return &fb_.x.Format;
}
static const char *compn_[] = {"adpcm", "imaadpcm", "gsm610", "mp3"};

typedef struct {
    const char *n;
    UINT dev; // 0xfffffff0: device 0
    DWORD flags;
} Fs;

static void fmt_set(const Fs *s, int all) {
    UINT dev = s->dev == 0xfffffff0u ? 0 : s->dev;
    unsigned n = all ? N(fcs_) : 1;
    for (unsigned i = 0; i < n; i++)
        TRYMM(J("fmt", s->n), fcs_[i].n, waveOutOpen(0, dev, mkfmt(&fcs_[i]), 0, 0, s->flags));
    for (int c = 0; all && c < 4; c++)
        TRYMM(J("fmt", s->n), compn_[c], waveOutOpen(0, dev, mkcomp(c), 0, 0, s->flags));
}

static void real_open(const char *b, UINT dev, const WAVEFORMATEX *f, DWORD flags) {
    HWAVEOUT h = PAT;
    MMRESULT r = waveOutOpen(&h, dev, f, 0, 0, CALLBACK_NULL | flags);
    head("fmt-open", b);
    dec(r);
    out(" ");
    out(outrel(h));
    out("\n");
    if (r == MMSYSERR_NOERROR)
        mr("fmt-open-close", b, waveOutClose(h));
}

static void family_wave_formats(void) {
    static const Fs sets[] = {
        {"mapper-query", WAVE_MAPPER, WAVE_FORMAT_QUERY},
        {"mapper-query-direct", WAVE_MAPPER, WAVE_FORMAT_QUERY | WAVE_FORMAT_DIRECT},
        {"dev0-query", 0xfffffff0u, WAVE_FORMAT_QUERY},
        {"dev0-query-mapped", 0xfffffff0u, WAVE_FORMAT_QUERY | WAVE_MAPPED},
        {"dev0-query-direct", 0xfffffff0u, WAVE_FORMAT_QUERY | WAVE_FORMAT_DIRECT},
        {"mapper-query-comm", WAVE_MAPPER, WAVE_FORMAT_QUERY | WAVE_MAPPED_DEFAULT_COMMUNICATION_DEVICE},
        {"dev0-query-comm", 0xfffffff0u, WAVE_FORMAT_QUERY | WAVE_MAPPED_DEFAULT_COMMUNICATION_DEVICE},
    };
    for (unsigned i = 0; i < N(sets); i++)
        fmt_set(&sets[i], ndev_ != 0 && i < 5);
    if (!ndev_) {
        obs_s("wave-formats", "", "skipped no-device");
        return;
    }
    static const unsigned real[] = {0, 32, 10, 25, 38};
    for (unsigned i = 0; i < N(real); i++) {
        real_open(J("mapper", fcs_[real[i]].n), WAVE_MAPPER, mkfmt(&fcs_[real[i]]), 0);
        real_open(J("dev0", fcs_[real[i]].n), 0, mkfmt(&fcs_[real[i]]), 0);
    }
    real_open("mapper-adpcm", WAVE_MAPPER, mkcomp(0), 0);
    real_open("dev0-adpcm", 0, mkcomp(0), 0);
    real_open("dev0-mapped-adpcm", 0, mkcomp(0), WAVE_MAPPED);
    real_open("mapper-direct-adpcm", WAVE_MAPPER, mkcomp(0), WAVE_FORMAT_DIRECT);
    real_open("mapper-comm-pcm16", WAVE_MAPPER, &f16_, WAVE_MAPPED_DEFAULT_COMMUNICATION_DEVICE);
    real_open("mapper-allowsync-pcm16", WAVE_MAPPER, &f16_, WAVE_ALLOWSYNC);
}

// ------------------------------------------------------------ wave-header

static WAVEHDR hd_[4];

static void flags_line(const char *b, WAVEHDR *w) {
    obs_hex("hdr-flags", b, w->dwFlags);
}

static void family_wave_header(void) {
    if (!ndev_) {
        obs_s("wave-header", "", "skipped no-device");
        return;
    }
    HWAVEOUT h = open_null(WAVE_MAPPER, "hdr");
    if (!h)
        return;
    WAVEHDR *a = &hd_[0], *z = &hd_[1];
    hdr_init(a, sil_, MS(50));
    mr("hdr-write", "unprepared", waveOutWrite(h, a, sizeof *a));
    flags_line("after-unprepared-write", a);
    mr("hdr-unprepare", "never-prepared", waveOutUnprepareHeader(h, a, sizeof *a));
    mr("hdr-prepare", "size-small", waveOutPrepareHeader(h, a, sizeof *a - 1));
    mr("hdr-prepare", "size-0", waveOutPrepareHeader(h, a, 0));
    flags_line("after-bad-sizes", a);
    MMRESULT r = waveOutPrepareHeader(h, a, sizeof *a + 8);
    mr("hdr-prepare", "size-big", r);
    if (r == MMSYSERR_NOERROR)
        waveOutUnprepareHeader(h, a, sizeof *a);
    TRYMM("hdr-prepare", "null", waveOutPrepareHeader(h, 0, sizeof *a));

    // Flags, dwUser and the reserved fields across the lifecycle.
    hdr_init(a, sil_, MS(50));
    a->dwFlags = 0x80000000u | WHDR_DONE | WHDR_INQUEUE;
    a->dwUser = 0x1234;
    a->lpNext = PAT;
    a->reserved = (DWORD_PTR)PAT;
    mr("hdr-prepare", "preset-flags", waveOutPrepareHeader(h, a, sizeof *a));
    flags_line("after-prepare-preset", a);
    mr("hdr-unprepare", "preset", waveOutUnprepareHeader(h, a, sizeof *a));
    flags_line("after-unprepare-preset", a);
    hdr_init(a, sil_, MS(50));
    a->dwUser = 0x1234;
    a->lpNext = PAT;
    a->reserved = (DWORD_PTR)PAT;
    mr("hdr-prepare", "plain", waveOutPrepareHeader(h, a, sizeof *a));
    flags_line("after-prepare", a);
    obs_s("hdr-lpnext", "after-prepare", outrel(a->lpNext));
    obs_s("hdr-reserved", "after-prepare", a->reserved == (DWORD_PTR)PAT ? "untouched" : "changed");
    mr("hdr-prepare", "twice", waveOutPrepareHeader(h, a, sizeof *a));
    flags_line("after-prepare-twice", a);

    // Zero, NULL and unaligned buffers.
    hdr_init(z, 0, MS(50));
    r = waveOutPrepareHeader(h, z, sizeof *z);
    mr("hdr-prepare", "null-data", r);
    if (r == MMSYSERR_NOERROR)
        waveOutUnprepareHeader(h, z, sizeof *z);
    hdr_init(z, sil_, 0);
    r = waveOutPrepareHeader(h, z, sizeof *z);
    mr("hdr-prepare", "zero-length", r);
    if (r == MMSYSERR_NOERROR) {
        mr("hdr-write", "zero-length", waveOutWrite(h, z, sizeof *z));
        obs_s("hdr-done", "zero-length", wait_done(z, 1000) ? "yes" : "no");
        flags_line("zero-length-done", z);
        waveOutUnprepareHeader(h, z, sizeof *z);
    }
    hdr_init(z, sil_, MS(50) + 1);
    r = waveOutPrepareHeader(h, z, sizeof *z);
    mr("hdr-prepare", "unaligned-length", r);
    if (r == MMSYSERR_NOERROR) {
        DWORD p0 = pos_bytes(h);
        mr("hdr-write", "unaligned-length", waveOutWrite(h, z, sizeof *z));
        obs_s("hdr-done", "unaligned-length", wait_done(z, 2000) ? "yes" : "no");
        obs("hdr-pos-delta", "unaligned-length", (long long)(pos_bytes(h) - p0));
        waveOutUnprepareHeader(h, z, sizeof *z);
    }

    // The queue.
    mr("hdr-write", "size-small", waveOutWrite(h, a, sizeof *a - 1));
    mr("hdr-write", "first", waveOutWrite(h, a, sizeof *a));
    flags_line("after-write", a);
    obs_s("hdr-lpnext", "after-write", outrel(a->lpNext));
    mr("hdr-write", "while-queued", waveOutWrite(h, a, sizeof *a));
    mr("hdr-unprepare", "while-queued", waveOutUnprepareHeader(h, a, sizeof *a));
    mr("hdr-close", "while-queued", waveOutClose(h));
    obs_s("hdr-done", "first", wait_done(a, 2000) ? "yes" : "no");
    flags_line("after-done", a);
    obs_s("hdr-user", "after-done", a->dwUser == 0x1234 ? "same" : "changed");
    obs_s("hdr-reserved", "after-done", a->reserved == (DWORD_PTR)PAT ? "untouched" : "changed");
    mr("hdr-write", "done-again", waveOutWrite(h, a, sizeof *a));
    obs_s("hdr-done", "again", wait_done(a, 2000) ? "yes" : "no");
    mr("hdr-unprepare", "after-done", waveOutUnprepareHeader(h, a, sizeof *a));
    flags_line("after-unprepare", a);
    mr("hdr-unprepare", "not-prepared", waveOutUnprepareHeader(h, a, sizeof *a));
    mr("hdr-write", "after-unprepare", waveOutWrite(h, a, sizeof *a));

    // Reset returns every queued header.
    for (int i = 0; i < 3; i++) {
        hdr_init(&hd_[i], sil_, MS(100));
        waveOutPrepareHeader(h, &hd_[i], sizeof hd_[i]);
        mr("hdr-write", J("reset-queue", num(i)), waveOutWrite(h, &hd_[i], sizeof hd_[i]));
    }
    Sleep(20);
    mr("hdr-reset", "queued", waveOutReset(h));
    for (int i = 0; i < 3; i++)
        flags_line(J("after-reset", num(i)), &hd_[i]);
    obs("hdr-pos", "after-reset", pos_bytes(h));
    mr("hdr-write", "after-reset", waveOutWrite(h, &hd_[0], sizeof hd_[0]));
    obs_s("hdr-done", "after-reset", wait_done(&hd_[0], 2000) ? "yes" : "no");
    obs("hdr-pos", "after-reset-write", pos_bytes(h));
    for (int i = 0; i < 3; i++)
        waveOutUnprepareHeader(h, &hd_[i], sizeof hd_[i]);
    mr("hdr-reset", "idle", waveOutReset(h));
    mr("hdr-close", "idle", waveOutClose(h));
    hdr_init(a, sil_, MS(10));
    TRYMM("hdr-prepare", "closed-handle", waveOutPrepareHeader(h, a, sizeof *a));
    TRYMM("hdr-close", "twice", waveOutClose(h));
}

// ------------------------------------------------------------ wave-callbacks

static HWAVEOUT cb_h_, cb_seen_h_;
static volatile LONG cb_open_returned_;
static DWORD cb_caller_, fn_tid_first_;
static volatile LONG fn_tid_changed_;
static int fn_prio_;
static DWORD done_flags_;
static WAVEHDR *cb_hdr_[4];
static DWORD_PTR cb_inst_;

static const char *hdrrel(DWORD_PTR p) {
    for (int i = 0; i < 4; i++)
        if (p == (DWORD_PTR)cb_hdr_[i])
            return i == 0 ? "h0" : i == 1 ? "h1" : i == 2 ? "h2" : "h3";
    return p ? "other" : "0";
}

static const char *msgname(UINT m) {
    return m == WOM_OPEN ? "open" : m == WOM_DONE ? "done" : m == WOM_CLOSE ? "close" : num(m);
}

static char *cat(char *d, const char *s) {
    while (*s)
        *d++ = *s++;
    *d = 0;
    return d;
}

static void CALLBACK wave_cb(HWAVEOUT h, UINT msg, DWORD_PTR inst, DWORD_PTR p1, DWORD_PTR p2) {
    DWORD tid = GetCurrentThreadId();
    if (!fn_tid_first_) {
        fn_tid_first_ = tid;
        fn_prio_ = GetThreadPriority(GetCurrentThread());
    } else if (tid != fn_tid_first_)
        fn_tid_changed_ = 1;
    if (msg == WOM_OPEN)
        cb_seen_h_ = h;
    if (msg == WOM_DONE && p1 == (DWORD_PTR)cb_hdr_[0])
        done_flags_ = cb_hdr_[0]->dwFlags;
    char t[96], *e = t;
    e = cat(e, msgname(msg));
    e = cat(e, ":");
    e = cat(e, inst == cb_inst_ ? "inst" : "inst?");
    e = cat(e, ":");
    e = cat(e, hdrrel(p1));
    e = cat(e, ":");
    e = cat(e, p2 ? "p2" : "0");
    e = cat(e, ":");
    e = cat(e, tid == cb_caller_ ? "caller" : "other");
    e = cat(e, cb_open_returned_ ? "" : ":in-open");
    tr(t);
}

static HWND cb_hwnd_;
static volatile LONG in_dispatch_;

static LRESULT CALLBACK wnd_proc(HWND w, UINT msg, WPARAM wp, LPARAM lp) {
    if (msg >= WOM_OPEN && msg <= WOM_DONE) {
        char t[96], *e = t;
        e = cat(e, msgname(msg));
        e = cat(e, ":");
        e = cat(e, (HWAVEOUT)wp == cb_h_ ? "h" : wp ? "w?" : "w0");
        e = cat(e, ":");
        e = cat(e, hdrrel((DWORD_PTR)lp));
        e = cat(e, in_dispatch_ ? ":posted" : ":sent");
        e = cat(e, cb_open_returned_ ? "" : ":in-open");
        tr(t);
        return 0;
    }
    return DefWindowProcW(w, msg, wp, lp);
}

static void pump(int ms) {
    long long end = now_us() + ms * 1000ll;
    MSG m;
    do {
        while (PeekMessageW(&m, 0, 0, 0, PM_REMOVE)) {
            in_dispatch_ = 1;
            DispatchMessageW(&m);
            in_dispatch_ = 0;
        }
        Sleep(1);
    } while (now_us() < end);
}

static HANDLE thq_ready_;
static volatile LONG thq_stop_;
static DWORD WINAPI thq_main(void *p) {
    (void)p;
    MSG m;
    PeekMessageW(&m, 0, 0, 0, PM_NOREMOVE);
    SetEvent(thq_ready_);
    while (!thq_stop_) {
        while (PeekMessageW(&m, 0, 0, 0, PM_REMOVE))
            if (m.message >= WOM_OPEN && m.message <= WOM_DONE) {
                char t[96], *e = t;
                e = cat(e, msgname(m.message));
                e = cat(e, ":");
                e = cat(e, (HWAVEOUT)m.wParam == cb_h_ ? "h" : m.wParam ? "w?" : "w0");
                e = cat(e, ":");
                e = cat(e, hdrrel((DWORD_PTR)m.lParam));
                e = cat(e, m.hwnd ? ":hwnd" : ":nohwnd");
                tr(t);
            }
        Sleep(1);
    }
    return 0;
}

static HANDLE cev_;

/// Waits for `w` to be done, pumping messages in window mode.
static int cb_wait(int mode, WAVEHDR *w, int ms) {
    long long end = now_us() + ms * 1000ll;
    while (!(w->dwFlags & WHDR_DONE) && now_us() < end) {
        if (mode == 3)
            pump(5);
        else
            Sleep(2);
    }
    return (w->dwFlags & WHDR_DONE) != 0;
}

/// One callback mode: open, two short headers, two long ones reset, close.
static void cb_mode(const char *b, int mode, DWORD_PTR cb, DWORD flags) {
    tr_clear();
    fn_tid_first_ = 0;
    fn_tid_changed_ = 0;
    done_flags_ = 0;
    cb_seen_h_ = 0;
    cb_open_returned_ = 0;
    cb_caller_ = GetCurrentThreadId();
    cb_inst_ = 0x5a5a;
    for (int i = 0; i < 4; i++) {
        hdr_init(&hd_[i], sil_, MS(i < 2 ? 50 : 300));
        cb_hdr_[i] = &hd_[i];
    }
    HWAVEOUT h = PAT;
    MMRESULT r = waveOutOpen(&h, WAVE_MAPPER, &f16_, cb, cb_inst_, flags);
    cb_open_returned_ = 1;
    cb_h_ = h;
    head("cb-open", b);
    dec(r);
    out(" ");
    out(outrel(h));
    out("\n");
    if (r != MMSYSERR_NOERROR)
        return;
    if (mode == 2)
        obs_s("cb-event", "after-open", WaitForSingleObject(cev_, 0) == WAIT_OBJECT_0 ? "signaled" : "not");
    if (mode == 3)
        pump(50);
    else
        Sleep(50);
    tr("|open-returned");
    for (int i = 0; i < 2; i++) {
        waveOutPrepareHeader(h, &hd_[i], sizeof hd_[i]);
        waveOutWrite(h, &hd_[i], sizeof hd_[i]);
    }
    int wakes = 0;
    if (mode == 2) {
        long long end = now_us() + 2000000;
        while (!(hd_[1].dwFlags & WHDR_DONE) && now_us() < end)
            if (WaitForSingleObject(cev_, 20) == WAIT_OBJECT_0)
                wakes++;
        Sleep(20);
        if (WaitForSingleObject(cev_, 0) == WAIT_OBJECT_0)
            wakes++;
        obs("cb-event", "done-wakes", wakes);
    }
    head("cb-done", b);
    out(cb_wait(mode, &hd_[0], 2000) ? "h0" : "h0-missing");
    out(cb_wait(mode, &hd_[1], 2000) ? " h1" : " h1-missing");
    out("\n");
    if (mode == 3)
        pump(50);
    else
        Sleep(50);
    tr("|done");
    for (int i = 2; i < 4; i++) {
        waveOutPrepareHeader(h, &hd_[i], sizeof hd_[i]);
        waveOutWrite(h, &hd_[i], sizeof hd_[i]);
    }
    Sleep(30);
    mr("cb-reset", b, waveOutReset(h));
    tr("|reset-returned");
    if (mode == 2)
        obs_s("cb-event", "after-reset", WaitForSingleObject(cev_, 200) == WAIT_OBJECT_0 ? "signaled" : "not");
    if (mode == 3)
        pump(100);
    else
        Sleep(100);
    for (int i = 0; i < 4; i++)
        waveOutUnprepareHeader(h, &hd_[i], sizeof hd_[i]);
    mr("cb-close", b, waveOutClose(h));
    tr("|close-returned");
    if (mode == 2)
        obs_s("cb-event", "after-close", WaitForSingleObject(cev_, 200) == WAIT_OBJECT_0 ? "signaled" : "not");
    if (mode == 3)
        pump(200);
    else
        Sleep(200);
    obs_trace(J("cb", b), "trace");
    if (mode == 1) {
        obs_s("cb-function", "open-handle", cb_seen_h_ == h ? "same" : cb_seen_h_ ? "other" : "none");
        obs_s("cb-function", "threads", fn_tid_changed_ ? "several" : "one");
        obs("cb-function", "priority", fn_prio_);
        obs_hex("cb-function", "h0-flags-in-done", done_flags_);
    }
}

static void CALLBACK cb_nop(HWAVEOUT h, UINT msg, DWORD_PTR inst, DWORD_PTR p1, DWORD_PTR p2) {
    (void)h, (void)msg, (void)inst, (void)p1, (void)p2;
}

static void bad_cb(const char *b, DWORD_PTR cb, DWORD flags) {
    HWAVEOUT h = PAT;
    MMRESULT r = waveOutOpen(&h, WAVE_MAPPER, &f16_, cb, 0, flags);
    head("cb-bad", b);
    dec(r);
    out(" ");
    out(outrel(h));
    out("\n");
    if (r == MMSYSERR_NOERROR) {
        Sleep(50);
        waveOutClose(h);
    }
}

static void family_wave_callbacks(void) {
    if (!ndev_) {
        obs_s("wave-callbacks", "", "skipped no-device");
        return;
    }
    user32_ = LoadLibraryW(L"user32.dll");
    cb_mode("null", 0, 0, CALLBACK_NULL);
    cb_mode("function", 1, (DWORD_PTR)wave_cb, CALLBACK_FUNCTION);
    cev_ = CreateEventW(0, FALSE, FALSE, 0);
    cb_mode("event", 2, (DWORD_PTR)cev_, CALLBACK_EVENT);
    static WNDCLASSW wc;
    fill(&wc, sizeof wc, 0);
    wc.lpfnWndProc = wnd_proc;
    wc.hInstance = GetModuleHandleW(0);
    wc.lpszClassName = L"m9winmmprobe";
    RegisterClassW(&wc);
    cb_hwnd_ = CreateWindowExW(0, L"m9winmmprobe", L"", 0, 0, 0, 0, 0, HWND_MESSAGE, 0, wc.hInstance, 0);
    obs_s("cb-window", "created", cb_hwnd_ ? "yes" : "no");
    if (cb_hwnd_)
        cb_mode("window", 3, (DWORD_PTR)cb_hwnd_, CALLBACK_WINDOW);
    thq_ready_ = CreateEventW(0, TRUE, FALSE, 0);
    thq_stop_ = 0;
    DWORD tid = 0;
    HANDLE th = CreateThread(0, 0, thq_main, 0, 0, &tid);
    WaitForSingleObject(thq_ready_, 2000);
    cb_mode("thread", 4, tid, CALLBACK_THREAD);
    // Bad callback targets.
    bad_cb("function-null", 0, CALLBACK_FUNCTION);
    bad_cb("event-null", 0, CALLBACK_EVENT);
    bad_cb("event-thread-handle", (DWORD_PTR)th, CALLBACK_EVENT);
    bad_cb("window-bogus", (DWORD_PTR)BOGUS, CALLBACK_WINDOW);
    bad_cb("window-null", 0, CALLBACK_WINDOW);
    bad_cb("thread-bogus", 0xfffffff0u, CALLBACK_THREAD);
    bad_cb("thread-0", 0, CALLBACK_THREAD);
    bad_cb("null-with-pointer", (DWORD_PTR)cb_nop, CALLBACK_NULL);
    bad_cb("function-with-allowsync", (DWORD_PTR)cb_nop, CALLBACK_FUNCTION | WAVE_ALLOWSYNC);
    thq_stop_ = 1;
    WaitForSingleObject(th, 2000);
    CloseHandle(th);
    if (cb_hwnd_)
        DestroyWindow(cb_hwnd_);
    CloseHandle(cev_);
}

// ------------------------------------------------------------ wave-control

static void pos_line(const char *b, HWAVEOUT h, UINT type, UINT size) {
    static MMTIME mt;
    fill(&mt, sizeof mt, 0xcc);
    mt.wType = type;
    MMRESULT r = waveOutGetPosition(h, &mt, size);
    head("pos", b);
    dec(r);
    out(" type=");
    dec(mt.wType);
    out(" v=");
    if (r != MMSYSERR_NOERROR)
        out("-");
    else if (mt.wType == TIME_SMPTE) {
        dec(mt.u.smpte.hour);
        out(":");
        dec(mt.u.smpte.min);
        out(":");
        dec(mt.u.smpte.sec);
        out(":");
        dec(mt.u.smpte.frame);
        out(" fps=");
        dec(mt.u.smpte.fps);
    } else
        dec(mt.u.cb);
    out("\n");
}

static ISimpleAudioVolume *sv_;
static IChannelAudioVolume *cv_;
static IAudioClient *vc_;

static void com_volumes(void) {
    IMMDeviceEnumerator *en = com_enum();
    IMMDevice *d = 0;
    if (!en || M(en, GetDefaultAudioEndpoint, eRender, eConsole, &d) != S_OK || !d) {
        obs_s("vol-com", "", "no-default");
        if (en)
            M(en, Release);
        return;
    }
    IAudioSessionManager *sm = 0;
    HRESULT hr = M(d, Activate, &g_iid_sessmgr, CLSCTX_ALL, 0, (void **)&sm);
    if (hr == S_OK && sm) {
        hr = M(sm, GetSimpleAudioVolume, 0, FALSE, &sv_);
        obs_hex("vol-com", "simple", (unsigned)hr);
        M(sm, Release);
    }
    // A client of this process in the default session, for its channel volumes.
    hr = M(d, Activate, &g_iid_client, CLSCTX_ALL, 0, (void **)&vc_);
    if (hr == S_OK && vc_) {
        WAVEFORMATEX *mix = 0;
        if (M(vc_, GetMixFormat, &mix) == S_OK && mix) {
            hr = M(vc_, Initialize, AUDCLNT_SHAREMODE_SHARED, 0, 1000000, 0, mix, 0);
            obs_hex("vol-com", "client-init", (unsigned)hr);
            if (hr == S_OK) {
                hr = M(vc_, GetService, &g_iid_chanvol, (void **)&cv_);
                obs_hex("vol-com", "channel", (unsigned)hr);
            }
            CoTaskMemFree(mix);
        }
    }
    M(d, Release);
    M(en, Release);
}

static void vol_line(const char *b, HWAVEOUT h) {
    DWORD v = 0xcccccccc;
    MMRESULT r = waveOutGetVolume(h, &v);
    head("vol", b);
    out("wave=");
    dec(r);
    out(",");
    hex(v);
    if (sv_) {
        float f = -1;
        M(sv_, GetMasterVolume, &f);
        out(" master=");
        dec((int)(f * 1000 + 0.5f));
    }
    if (cv_) {
        float c0 = -1, c1 = -1;
        UINT n = 0;
        M(cv_, GetChannelCount, &n);
        M(cv_, GetChannelVolume, 0, &c0);
        if (n > 1)
            M(cv_, GetChannelVolume, 1, &c1);
        out(" channels=");
        dec(n);
        out(" ch0=");
        dec((int)(c0 * 1000 + 0.5f));
        out(" ch1=");
        dec((int)(c1 * 1000 + 0.5f));
    }
    out("\n");
}

static void family_wave_control(void) {
    if (!ndev_) {
        obs_s("wave-control", "", "skipped no-device");
        return;
    }
    HWAVEOUT h = open_null(WAVE_MAPPER, "control");
    if (!h)
        return;
    WAVEHDR *a = &hd_[0], *b2 = &hd_[1], *c = &hd_[2];

    // Pause before writing, then restart.
    mr("pause", "first", waveOutPause(h));
    mr("pause", "second", waveOutPause(h));
    hdr_init(a, sil_, MS(50));
    hdr_init(b2, sil_, MS(50));
    waveOutPrepareHeader(h, a, sizeof *a);
    waveOutPrepareHeader(h, b2, sizeof *b2);
    waveOutWrite(h, a, sizeof *a);
    waveOutWrite(h, b2, sizeof *b2);
    Sleep(200);
    obs_hex("pause-flags", "h0-while-paused", a->dwFlags);
    obs("pause-pos", "while-paused", pos_bytes(h));
    long long t0 = now_us();
    mr("restart", "paused", waveOutRestart(h));
    wait_done(a, 2000);
    int ok = wait_done(b2, 2000);
    head("restart-done", "");
    out(ok ? "yes " : "no ");
    put_ms10(now_us() - t0);
    out("\n");
    obs("restart-pos", "after-done", pos_bytes(h));
    mr("restart", "not-paused", waveOutRestart(h));

    // Positions in each TIME_* type, after 100 ms written and played.
    static const UINT types[] = {TIME_MS, TIME_SAMPLES, TIME_BYTES, TIME_SMPTE, TIME_MIDI, TIME_TICKS, 0, 64};
    for (unsigned i = 0; i < N(types); i++)
        pos_line(num(types[i]), h, types[i], sizeof(MMTIME));
    pos_line("size0", h, TIME_BYTES, 0);
    pos_line("size4", h, TIME_BYTES, 4);
    pos_line("size16", h, TIME_BYTES, 16);
    TRYMM("pos", "null", waveOutGetPosition(h, 0, sizeof(MMTIME)));

    // Position while playing: its granularity, and pause mid-play.
    hdr_init(c, sil_, MS(500));
    waveOutPrepareHeader(h, c, sizeof *c);
    DWORD base = pos_bytes(h), prev = base, distinct = 0, minstep = 0xffffffffu, back = 0;
    waveOutWrite(h, c, sizeof *c);
    for (int i = 0; i < 25; i++) {
        Sleep(10);
        DWORD p = pos_bytes(h);
        if (p != prev) {
            if (p < prev)
                back++;
            else if (p - prev < minstep)
                minstep = p - prev;
            distinct++;
            prev = p;
        }
    }
    mr("pause", "mid-play", waveOutPause(h));
    DWORD p1 = pos_bytes(h);
    Sleep(100);
    DWORD p2 = pos_bytes(h);
    head("pos-granularity", "");
    dec(distinct);
    out(" minstep=");
    dec(minstep == 0xffffffffu ? 0 : minstep);
    out(" backwards=");
    dec(back);
    out("\n");
    obs_s("pause-mid", "position", p1 == p2 ? "stable" : "moves");
    mr("restart", "mid-play", waveOutRestart(h));
    wait_done(c, 2000);
    obs("pos-after-done", "delta", (long long)(pos_bytes(h) - base));

    // Reset while paused: is the handle still paused afterwards?
    waveOutPause(h);
    hdr_init(a, sil_, MS(50));
    waveOutPrepareHeader(h, a, sizeof *a);
    waveOutWrite(h, a, sizeof *a);
    mr("reset", "while-paused", waveOutReset(h));
    obs_hex("reset-flags", "h0", a->dwFlags);
    obs("reset-pos", "after", pos_bytes(h));
    hdr_init(b2, sil_, MS(50));
    waveOutPrepareHeader(h, b2, sizeof *b2);
    waveOutWrite(h, b2, sizeof *b2);
    Sleep(300);
    obs_s("reset", "unpauses", b2->dwFlags & WHDR_DONE ? "yes" : "no");
    if (!(b2->dwFlags & WHDR_DONE)) {
        waveOutRestart(h);
        wait_done(b2, 2000);
    }
    waveOutUnprepareHeader(h, a, sizeof *a);
    waveOutUnprepareHeader(h, b2, sizeof *b2);
    waveOutUnprepareHeader(h, c, sizeof *c);

    // Loops (20 ms headers).
    DWORD L = MS(20);
    waveOutReset(h);
    hdr_init(a, sil_, L);
    a->dwFlags = WHDR_BEGINLOOP | WHDR_ENDLOOP;
    a->dwLoops = 3;
    mr("loop-prepare", "begin-end", waveOutPrepareHeader(h, a, sizeof *a));
    obs_hex("loop-flags", "after-prepare", a->dwFlags);
    DWORD p0 = pos_bytes(h);
    t0 = now_us();
    waveOutWrite(h, a, sizeof *a);
    ok = wait_done(a, 3000);
    head("loop", "begin-end-3");
    out(ok ? "done " : "missing ");
    put_ms10(now_us() - t0);
    out(" plays=");
    dec((pos_bytes(h) - p0) / L);
    out("\n");
    waveOutUnprepareHeader(h, a, sizeof *a);
    // A loop over two headers.
    hdr_init(a, sil_, L);
    hdr_init(b2, sil_, L);
    a->dwFlags = WHDR_BEGINLOOP;
    a->dwLoops = 2;
    b2->dwFlags = WHDR_ENDLOOP;
    waveOutPrepareHeader(h, a, sizeof *a);
    waveOutPrepareHeader(h, b2, sizeof *b2);
    p0 = pos_bytes(h);
    tr_clear();
    t0 = now_us();
    waveOutWrite(h, a, sizeof *a);
    waveOutWrite(h, b2, sizeof *b2);
    int da = 0, db = 0;
    while ((!da || !db) && now_us() - t0 < 3000000) {
        if (!da && (a->dwFlags & WHDR_DONE)) {
            da = 1;
            trv("h0", 1, (now_us() - t0) / 1000, 0, 0);
        }
        if (!db && (b2->dwFlags & WHDR_DONE)) {
            db = 1;
            trv("h1", 1, (now_us() - t0) / 1000, 0, 0);
        }
        Sleep(1);
    }
    obs_trace("loop-two-headers", "done-ms");
    obs("loop-two-headers", "plays", (pos_bytes(h) - p0) / L);
    waveOutUnprepareHeader(h, a, sizeof *a);
    waveOutUnprepareHeader(h, b2, sizeof *b2);
    // dwLoops 0, and ENDLOOP alone.
    static const DWORD lf[] = {WHDR_BEGINLOOP | WHDR_ENDLOOP, WHDR_ENDLOOP, WHDR_BEGINLOOP};
    static const DWORD ln[] = {0, 5, 5};
    static const char *lnm[] = {"loops0", "end-only-5", "begin-only-5"};
    for (unsigned i = 0; i < N(lf); i++) {
        hdr_init(a, sil_, L);
        a->dwFlags = lf[i];
        a->dwLoops = ln[i];
        waveOutPrepareHeader(h, a, sizeof *a);
        p0 = pos_bytes(h);
        waveOutWrite(h, a, sizeof *a);
        ok = wait_done(a, 3000);
        head("loop", lnm[i]);
        out(ok ? "done" : "missing");
        out(" plays=");
        dec((pos_bytes(h) - p0) / L);
        out("\n");
        if (!ok)
            waveOutReset(h);
        waveOutUnprepareHeader(h, a, sizeof *a);
    }
    // waveOutBreakLoop.
    mr("breakloop", "idle", waveOutBreakLoop(h));
    hdr_init(a, sil_, L);
    a->dwFlags = WHDR_BEGINLOOP | WHDR_ENDLOOP;
    a->dwLoops = 1000;
    waveOutPrepareHeader(h, a, sizeof *a);
    waveOutWrite(h, a, sizeof *a);
    Sleep(100);
    t0 = now_us();
    mr("breakloop", "looping", waveOutBreakLoop(h));
    ok = wait_done(a, 2000);
    head("breakloop", "to-done");
    out(ok ? "done " : "missing ");
    put_ms10(now_us() - t0);
    out("\n");
    if (!ok)
        waveOutReset(h);
    waveOutUnprepareHeader(h, a, sizeof *a);

    // Volume (D500 item 5): the handle, the session, a second handle.
    ole32_ = ole32_ ? ole32_ : LoadLibraryW(L"ole32.dll");
    CoInitializeEx(0, COINIT_MULTITHREADED);
    com_volumes();
    vol_line("initial", h);
    mr("vol-set", "h-4000c000", waveOutSetVolume(h, 0x4000c000u));
    vol_line("after-set-h", h);
    HWAVEOUT h2 = open_null(WAVE_MAPPER, "control-second");
    if (h2)
        vol_line("second-handle", h2);
    mr("vol-set", "id0-80008000", waveOutSetVolume((HWAVEOUT)(UINT_PTR)0, 0x80008000u));
    vol_line("after-set-id0", h);
    mr("vol-set", "mapper-20002000", waveOutSetVolume((HWAVEOUT)(UINT_PTR)WAVE_MAPPER, 0x20002000u));
    vol_line("after-set-mapper", h);
    if (sv_) {
        obs_hex("vol-session-set", "master-250", (unsigned)M(sv_, SetMasterVolume, 0.25f, 0));
        vol_line("after-session-master", h);
    }
    if (cv_) {
        obs_hex("vol-session-set", "ch0-500", (unsigned)M(cv_, SetChannelVolume, 0, 0.5f, 0));
        vol_line("after-session-channel", h);
    }
    TRYMM("vol-get", "null", waveOutGetVolume(h, 0));
    if (sv_)
        M(sv_, SetMasterVolume, 1.0f, 0);
    if (cv_) {
        UINT n = 0;
        M(cv_, GetChannelCount, &n);
        for (UINT i = 0; i < n && i < 8; i++)
            M(cv_, SetChannelVolume, i, 1.0f, 0);
    }
    waveOutSetVolume(h, 0xffffffffu);
    vol_line("restored", h);
    if (h2)
        waveOutClose(h2);
    if (cv_)
        M(cv_, Release);
    if (sv_)
        M(sv_, Release);
    if (vc_)
        M(vc_, Release);
    cv_ = 0;
    sv_ = 0;
    vc_ = 0;
    CoUninitialize();

    // Pitch and playback rate.
    DWORD v = 0xcccccccc;
    MMRESULT r = waveOutGetPitch(h, &v);
    head("pitch-get", "");
    dec(r);
    out(" ");
    hex(v);
    out("\n");
    mr("pitch-set", "10000", waveOutSetPitch(h, 0x10000));
    mr("pitch-set", "8000", waveOutSetPitch(h, 0x8000));
    v = 0xcccccccc;
    r = waveOutGetPlaybackRate(h, &v);
    head("rate-get", "");
    dec(r);
    out(" ");
    hex(v);
    out("\n");
    mr("rate-set", "10000", waveOutSetPlaybackRate(h, 0x10000));
    mr("rate-set", "8000", waveOutSetPlaybackRate(h, 0x8000));
    mr("rate-set", "20000", waveOutSetPlaybackRate(h, 0x20000));

    // waveOutGetID, waveOutMessage and the caps on an open handle.
    UINT id = 0xcccccccc;
    r = waveOutGetID(h, &id);
    head("getid", "mapper-handle");
    dec(r);
    out(" ");
    dec((int)id);
    out("\n");
    TRYMM("getid", "null", waveOutGetID(h, 0));
    HWAVEOUT d0 = open_null(0, "control-dev0");
    if (d0) {
        id = 0xcccccccc;
        r = waveOutGetID(d0, &id);
        head("getid", "dev0-handle");
        dec(r);
        out(" ");
        dec((int)id);
        out("\n");
        ULONG size = 0xcccccccc;
        r = waveOutMessage(d0, DRV_QUERYFUNCTIONINSTANCEIDSIZE, (DWORD_PTR)&size, 0);
        head("msg-handle", "dev0-function-instance-size");
        dec(r);
        out(" ");
        out(size && size != 0xcccccccc ? "nonzero" : "zero");
        out("\n");
        waveOutClose(d0);
    }
    ULONG size = 0xcccccccc;
    r = waveOutMessage(h, DRV_QUERYFUNCTIONINSTANCEIDSIZE, (DWORD_PTR)&size, 0);
    head("msg-handle", "mapper-function-instance-size");
    dec(r);
    out(" ");
    out(size && size != 0xcccccccc ? "nonzero" : "zero");
    out("\n");
    DWORD dev = 0xcccccccc, fl = 0xcccccccc;
    mr("msg-handle", "mapper-preferred-get", waveOutMessage(h, DRVM_MAPPER_PREFERRED_GET, (DWORD_PTR)&dev, (DWORD_PTR)&fl));
    mr("msg-handle", "unknown", waveOutMessage(h, 0x4321, 0, 0));
    static WAVEOUTCAPSW cw;
    mr("caps-handle", "mapper", waveOutGetDevCapsW((UINT_PTR)h, &cw, sizeof cw));
    mr("control-close", "", waveOutClose(h));
}

// ------------------------------------------------------------ wave-errors

static const UINT codes_[] = {0,  1,  2,  3,  4,  5,  6,  7,  8,  9,  10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21,
                              32, 33, 34, 35, 36, 64, 65, 66, 67, 68, 69, 70, 71, 72, 96, 97, 98, 255, 1000};

static void family_wave_errors(void) {
    static WCHAR w[300];
    static char a[300];
    for (unsigned i = 0; i < N(codes_); i++) {
        fill(w, sizeof w, 0);
        MMRESULT r = waveOutGetErrorTextW(codes_[i], w, MAXERRORLENGTH);
        head("errtext-wave-w", num(codes_[i]));
        dec(r);
        out(" ");
        put_text(w, MAXERRORLENGTH);
        out("\n");
        fill(a, sizeof a, 0);
        MMRESULT ra = waveOutGetErrorTextA(codes_[i], a, MAXERRORLENGTH);
        int same = 1;
        for (unsigned k = 0; k < MAXERRORLENGTH && (a[k] || w[k]); k++)
            if ((WCHAR)(unsigned char)a[k] != w[k])
                same = 0;
        head("errtext-wave-a", num(codes_[i]));
        dec(ra);
        out(same ? " same-as-w" : " other");
        out("\n");
        fill(w, sizeof w, 0);
        r = midiOutGetErrorTextW(codes_[i], w, MAXERRORLENGTH);
        head("errtext-midi-w", num(codes_[i]));
        dec(r);
        out(" ");
        put_text(w, MAXERRORLENGTH);
        out("\n");
    }
    static const UINT sizes[] = {0, 1, 5};
    for (unsigned i = 0; i < N(sizes); i++) {
        fill(w, sizeof w, 0xcc);
        MMRESULT r = waveOutGetErrorTextW(MMSYSERR_BADDEVICEID, w, sizes[i]);
        head("errtext-size", num(sizes[i]));
        dec(r);
        out(" ");
        if (w[0] == 0xcccc)
            out("untouched");
        else
            put_text(w, sizes[i]);
        out("\n");
    }
    TRYMM("errtext", "null", waveOutGetErrorTextW(MMSYSERR_BADDEVICEID, 0, MAXERRORLENGTH));
    // D510 item 8: NULL with size 0, and the buffer after a code with no text.
    TRYMM("errtext-size0-null", "", waveOutGetErrorTextW(MMSYSERR_BADDEVICEID, 0, 0));
    fill(w, sizeof w, 0xcc);
    MMRESULT rb = waveOutGetErrorTextW(21, w, MAXERRORLENGTH);
    head("errtext-bad-fill", "");
    dec(rb);
    out(" ");
    if (w[0] == 0xcccc)
        out("untouched");
    else if (w[0] == 0)
        out("empty");
    else
        put_text(w, MAXERRORLENGTH);
    out("\n");
    TRYMM("errtext-midi", "null", midiOutGetErrorTextW(MMSYSERR_BADDEVICEID, 0, MAXERRORLENGTH));
}

// ------------------------------------------------------------ playsound

static unsigned char wav_[44 + 4410];

static void mkwav(void) {
    unsigned char *b = wav_;
    b[0] = 'R', b[1] = 'I', b[2] = 'F', b[3] = 'F';
    put32(b + 4, 36 + 4410);
    b[8] = 'W', b[9] = 'A', b[10] = 'V', b[11] = 'E';
    b[12] = 'f', b[13] = 'm', b[14] = 't', b[15] = ' ';
    put32(b + 16, 16);
    put16(b + 20, WAVE_FORMAT_PCM);
    put16(b + 22, 1);
    put32(b + 24, 22050);
    put32(b + 28, 44100);
    put16(b + 32, 2);
    put16(b + 34, 16);
    b[36] = 'd', b[37] = 'a', b[38] = 't', b[39] = 'a';
    put32(b + 40, 4410);
}

static void reg_len(const char *b, const WCHAR *path) {
    HKEY k = 0;
    LONG r = RegOpenKeyExW(HKEY_CURRENT_USER, path, 0, KEY_READ, &k);
    DWORD type = 0, size = 0;
    LONG q = r ? -1 : RegQueryValueExW(k, 0, 0, &type, 0, &size);
    if (!r)
        RegCloseKey(k);
    head("ps-registry", b);
    dec(r);
    out(" ");
    dec(q);
    out(" type=");
    dec(type);
    out(" bytes=");
    dec(size);
    out("\n");
}

#define PS(b, expr)                                                                                                    \
    do {                                                                                                               \
        long long t0_ = now_us();                                                                                      \
        SetLastError(0);                                                                                               \
        long long r_ = (long long)(expr);                                                                              \
        DWORD e_ = GetLastError();                                                                                     \
        long long d_ = now_us() - t0_;                                                                                 \
        head("ps", b);                                                                                                 \
        dec(r_);                                                                                                       \
        out(" ");                                                                                                      \
        dec(e_);                                                                                                       \
        out(" ");                                                                                                      \
        put_ms10(d_);                                                                                                  \
        out("\n");                                                                                                     \
    } while (0)

// The lines added for native run r5 (D518): each settles one of D518's
// "to check" points. They play silence only, and write and delete
// temporary HKCU\AppEvents\Schemes keys of their own (D518 amends D503
// item 1).

static unsigned char long_[44 + 88200]; // 2 s of 22050 Hz mono 16-bit silence
static unsigned char img_[1024];
static unsigned char chunks_[1024];
static unsigned nc_;
static long long th_r_, th_ms10_;

static void chunk(const char *t, const void *body, unsigned n) {
    for (int i = 0; i < 4; i++)
        chunks_[nc_ + i] = (unsigned char)t[i];
    put32(chunks_ + nc_ + 4, n);
    for (unsigned i = 0; i < n; i++)
        chunks_[nc_ + 8 + i] = body ? ((const unsigned char *)body)[i] : 0;
    nc_ += 8 + n + (n & 1);
}

static void fmt_chunk(unsigned tag, unsigned ch, unsigned rate, unsigned bits, unsigned size) {
    unsigned char f[40];
    fill(f, sizeof f, 0);
    unsigned align = ch * (bits / 8);
    put16(f, tag);
    put16(f + 2, ch);
    put32(f + 4, rate);
    put32(f + 8, rate * align);
    put16(f + 12, align);
    put16(f + 14, bits);
    chunk("fmt ", f, size);
}

/// PlaySound of the image made of chunks_, from memory, synchronously.
static BOOL ps_img(void) {
    img_[0] = 'R', img_[1] = 'I', img_[2] = 'F', img_[3] = 'F';
    put32(img_ + 4, 4 + nc_);
    img_[8] = 'W', img_[9] = 'A', img_[10] = 'V', img_[11] = 'E';
    for (unsigned i = 0; i < nc_; i++)
        img_[12 + i] = chunks_[i];
    return PlaySoundW((LPCWSTR)img_, 0, SND_MEMORY | SND_SYNC | SND_NODEFAULT);
}

static DWORD WINAPI ps_loop_sync(LPVOID p) {
    (void)p;
    long long t0 = now_us();
    th_r_ = PlaySoundW((LPCWSTR)wav_, 0, SND_MEMORY | SND_LOOP | SND_NODEFAULT);
    th_ms10_ = now_us() - t0;
    return 0;
}

static DWORD WINAPI ps_sync_long(LPVOID p) {
    (void)p;
    long long t0 = now_us();
    th_r_ = PlaySoundW((LPCWSTR)long_, 0, SND_MEMORY | SND_SYNC | SND_NODEFAULT);
    th_ms10_ = now_us() - t0;
    return 0;
}

/// Run `f` on a helper thread; stop the sound if it has not returned in
/// 1.5 s. Prints whether it returned by itself, its result and duration.
static void ps_thread(const char *b, LPTHREAD_START_ROUTINE f, int stop_after_ms) {
    th_r_ = -1;
    th_ms10_ = 0;
    HANDLE t = CreateThread(0, 0, f, 0, 0, 0);
    int by_itself = 1;
    if (stop_after_ms) {
        Sleep(stop_after_ms);
        PlaySoundW(0, 0, 0);
        by_itself = 0;
    } else if (WaitForSingleObject(t, 1500) != WAIT_OBJECT_0) {
        by_itself = 0;
        PlaySoundW(0, 0, 0);
    }
    WaitForSingleObject(t, 10000);
    CloseHandle(t);
    head("ps", b);
    out(by_itself ? "by-itself " : "stopped ");
    dec(th_r_);
    out(" ");
    put_ms10(th_ms10_);
    out("\n");
}

static int set_alias(const WCHAR *key, DWORD type, const WCHAR *value) {
    HKEY k = 0;
    if (RegCreateKeyExW(HKEY_CURRENT_USER, key, 0, 0, 0, KEY_ALL_ACCESS, 0, &k, 0))
        return 0;
    DWORD n = 0;
    while (value[n])
        n++;
    LONG r = RegSetValueExW(k, 0, 0, type, (const BYTE *)value, 2 * (n + 1));
    RegCloseKey(k);
    return r == 0;
}

static void playsound_r5(void) {
    head("ps", "export-bare-is-a");
    out(resolve(wm_, "PlaySound") == resolve(wm_, "PlaySoundA") ? "yes\n" : "no\n");
    PS("purge-name-nodefault", PlaySoundW(L"MinwineNoSuchAlias", 0, SND_PURGE | SND_NODEFAULT));
    PS("alias-missing-async-nodefault", PlaySoundW(L"MinwineNoSuchAlias", 0, SND_ALIAS | SND_ASYNC | SND_NODEFAULT));
    Sleep(100);
    PS("file-missing-async-nodefault",
       PlaySoundW(L"minwine-no-such-file.wav", 0, SND_FILENAME | SND_ASYNC | SND_NODEFAULT));
    Sleep(100);
    static unsigned char junk[64];
    fill(junk, sizeof junk, 'J');
    PS("mem-junk-async", PlaySoundW((LPCWSTR)junk, 0, SND_MEMORY | SND_ASYNC | SND_NODEFAULT));
    Sleep(100);
    PS("unknown-id-nodefault", PlaySoundW((LPCWSTR)(ULONG_PTR)0x1234, 0, SND_ALIAS_ID | SND_SYNC | SND_NODEFAULT));
    static WCHAR longname[301];
    for (int i = 0; i < 300; i++)
        longname[i] = L'a';
    PS("long-name-nodefault", PlaySoundW(longname, 0, SND_SYNC | SND_NODEFAULT));
    // Flags with the probe's 100 ms of silence.
    PS("nowait", PlaySoundW((LPCWSTR)wav_, 0, SND_MEMORY | SND_SYNC | SND_NOWAIT | SND_NODEFAULT));
    PS("sentry", PlaySoundW((LPCWSTR)wav_, 0, SND_MEMORY | SND_SYNC | SND_SENTRY | SND_NODEFAULT));
    PS("system", PlaySoundW((LPCWSTR)wav_, 0, SND_MEMORY | SND_SYNC | SND_SYSTEM | SND_NODEFAULT));
    PS("ring", PlaySoundW((LPCWSTR)wav_, 0, SND_MEMORY | SND_SYNC | SND_RING | SND_NODEFAULT));
    PS("purge-mem", PlaySoundW((LPCWSTR)wav_, 0, SND_MEMORY | SND_SYNC | SND_PURGE | SND_NODEFAULT));
    // The RIFF parser's cases (D518 item 6), all silence.
    nc_ = 0;
    fmt_chunk(WAVE_FORMAT_PCM, 2, 44100, 16, 16);
    chunk("data", 0, 400);
    put32(chunks_ + 28, 401);
    PS("mem-data-past-riff", ps_img());
    nc_ = 0;
    chunk("LIST", "INFOISFT\x05\0\0\0abcd\0\0", 18);
    chunk("data", 0, 400);
    chunk("junk", "abc", 3);
    fmt_chunk(WAVE_FORMAT_PCM, 2, 44100, 16, 16);
    PS("mem-list-order", ps_img());
    nc_ = 0;
    chunk("data", 0, 400);
    PS("mem-no-fmt", ps_img());
    nc_ = 0;
    fmt_chunk(WAVE_FORMAT_PCM, 2, 44100, 16, 16);
    PS("mem-no-data", ps_img());
    nc_ = 0;
    fmt_chunk(WAVE_FORMAT_PCM, 2, 44100, 16, 14);
    chunk("data", 0, 400);
    PS("mem-short-fmt", ps_img());
    nc_ = 0;
    fmt_chunk(WAVE_FORMAT_PCM, 1, 8000, 12, 16);
    chunk("data", 0, 400);
    PS("mem-bits-12", ps_img());
    nc_ = 0;
    fmt_chunk(WAVE_FORMAT_PCM, 2, 44100, 16, 16);
    chunk("data", 0, 0);
    PS("mem-empty-data", ps_img());
    nc_ = 0;
    fmt_chunk(WAVE_FORMAT_IEEE_FLOAT, 2, 48000, 32, 16);
    chunk("data", 0, 800);
    PS("mem-float", ps_img());
    nc_ = 0;
    fmt_chunk(WAVE_FORMAT_PCM, 1, 999, 16, 16);
    chunk("data", 0, 200);
    PS("mem-rate-999", ps_img());
    nc_ = 0;
    {
        unsigned char f[20];
        fill(f, sizeof f, 0);
        put16(f, WAVE_FORMAT_ADPCM);
        put16(f + 2, 1);
        put32(f + 4, 22050);
        put32(f + 8, 11155);
        put16(f + 12, 256);
        put16(f + 14, 4);
        put16(f + 16, 2);
        put16(f + 18, 500);
        chunk("fmt ", f, 20);
        chunk("data", 0, 256);
    }
    PS("mem-adpcm", ps_img());
    // One sound at a time.
    long_[0] = 'R', long_[1] = 'I', long_[2] = 'F', long_[3] = 'F';
    for (int i = 4; i < 44; i++)
        long_[i] = wav_[i];
    put32(long_ + 4, 36 + 88200);
    put32(long_ + 40, 88200);
    PS("missing-stops-async-long", PlaySoundW((LPCWSTR)long_, 0, SND_MEMORY | SND_ASYNC | SND_NODEFAULT));
    Sleep(100);
    PS("missing-stops-async-missing", PlaySoundW(L"MinwineNoSuchAlias", 0, SND_ALIAS | SND_SYNC | SND_NODEFAULT));
    PS("missing-stops-async-nostop", PlaySoundW((LPCWSTR)wav_, 0, SND_MEMORY | SND_ASYNC | SND_NOSTOP | SND_NODEFAULT));
    PS("missing-stops-async-stop", PlaySoundW(0, 0, 0));
    ps_thread("loop-sync", ps_loop_sync, 0);
    ps_thread("sync-stopped", ps_sync_long, 300);
    // Files: no extension added, SND_ALIAS with an existing file, a file
    // cut inside its data.
    HANDLE f = CreateFileW(L"m9winmm.wav", GENERIC_WRITE, 0, 0, CREATE_ALWAYS, 0, 0);
    if (f != INVALID_HANDLE_VALUE) {
        DWORD wr = 0;
        WriteFile(f, wav_, sizeof wav_, &wr, 0);
        CloseHandle(f);
        PS("file-noext", PlaySoundW(L"m9winmm", 0, SND_FILENAME | SND_SYNC | SND_NODEFAULT));
        PS("alias-and-file-existing", PlaySoundW(L"m9winmm.wav", 0, SND_ALIAS | SND_FILENAME | SND_SYNC | SND_NODEFAULT));
        // Registry aliases of the probe's own, naming that file.
        WCHAR full[MAX_PATH];
        DWORD n = GetFullPathNameW(L"m9winmm.wav", MAX_PATH, full, 0);
        if (advapi_ && n > 0 && n < MAX_PATH) {
            const WCHAR *k1 = L"AppEvents\\Schemes\\Apps\\.Default\\MinwineProbeAlias\\.Current";
            const WCHAR *k2 = L"AppEvents\\Schemes\\Apps\\m9_winmm_probe\\MinwineProbeAppAlias\\.Current";
            const WCHAR *k3 = L"AppEvents\\Schemes\\Apps\\.Default\\MinwineProbeExpand\\.Current";
            head("ps", "own-alias-written");
            out(set_alias(k1, REG_SZ, full) ? "yes\n" : "no\n");
            PS("own-alias", PlaySoundW(L"MinwineProbeAlias", 0, SND_ALIAS | SND_SYNC | SND_NODEFAULT));
            PS("own-alias-noflag", PlaySoundW(L"MinwineProbeAlias", 0, SND_SYNC | SND_NODEFAULT));
            head("ps", "app-alias-written");
            out(set_alias(k2, REG_SZ, full) ? "yes\n" : "no\n");
            PS("app-alias", PlaySoundW(L"MinwineProbeAppAlias", 0, SND_ALIAS | SND_APPLICATION | SND_SYNC | SND_NODEFAULT));
            PS("app-alias-without-flag", PlaySoundW(L"MinwineProbeAppAlias", 0, SND_ALIAS | SND_SYNC | SND_NODEFAULT));
            WCHAR dir[MAX_PATH];
            GetCurrentDirectoryW(MAX_PATH, dir);
            SetEnvironmentVariableW(L"MINWINE_PS_DIR", dir);
            head("ps", "expand-alias-written");
            out(set_alias(k3, REG_EXPAND_SZ, L"%MINWINE_PS_DIR%\\m9winmm.wav") ? "yes\n" : "no\n");
            PS("expand-alias", PlaySoundW(L"MinwineProbeExpand", 0, SND_ALIAS | SND_SYNC | SND_NODEFAULT));
            RegDeleteTreeW(HKEY_CURRENT_USER, L"AppEvents\\Schemes\\Apps\\.Default\\MinwineProbeAlias");
            RegDeleteTreeW(HKEY_CURRENT_USER, L"AppEvents\\Schemes\\Apps\\.Default\\MinwineProbeExpand");
            RegDeleteTreeW(HKEY_CURRENT_USER, L"AppEvents\\Schemes\\Apps\\m9_winmm_probe");
            PS("own-alias-deleted", PlaySoundW(L"MinwineProbeAlias", 0, SND_ALIAS | SND_SYNC | SND_NODEFAULT));
        }
        f = CreateFileW(L"m9winmm.wav", GENERIC_WRITE, 0, 0, CREATE_ALWAYS, 0, 0);
        if (f != INVALID_HANDLE_VALUE) {
            WriteFile(f, wav_, 44 + 100, &wr, 0);
            CloseHandle(f);
            PS("file-cut", PlaySoundW(L"m9winmm.wav", 0, SND_FILENAME | SND_SYNC | SND_NODEFAULT));
        }
        DeleteFileW(L"m9winmm.wav");
    }
    PS("final-stop-r5", PlaySoundW(0, 0, 0));
}

// The lines added for native run r6 (D520): the not-found code's rule (2,
// or 3 after a sound from memory until PlaySound(NULL)), the bare export's
// form, a new sound against a synchronous one on another thread, a LIST
// before the fmt chunk and a data chunk far past the RIFF size. Silence
// only.

typedef BOOL(WINAPI *bare_fn)(const void *, HMODULE, DWORD);

static void playsound_r6(void) {
    head("ps", "export-bare-is-w");
    out(resolve(wm_, "PlaySound") == resolve(wm_, "PlaySoundW") ? "yes\n" : "no\n");
    HANDLE f = CreateFileW(L"m9winmm.wav", GENERIC_WRITE, 0, 0, CREATE_ALWAYS, 0, 0);
    DWORD wr = 0;
    int file = f != INVALID_HANDLE_VALUE && WriteFile(f, wav_, sizeof wav_, &wr, 0) && wr == sizeof wav_;
    if (f != INVALID_HANDLE_VALUE)
        CloseHandle(f);
    bare_fn bare = (bare_fn)(void *)resolve(wm_, "PlaySound");
    if (file && bare) {
        PS("bare-ansi-name", bare("m9winmm.wav", 0, SND_FILENAME | SND_SYNC | SND_NODEFAULT));
        PS("bare-wide-name", bare(L"m9winmm.wav", 0, SND_FILENAME | SND_SYNC | SND_NODEFAULT));
    }
    // The not-found code after each kind of sound.
    PS("r6-null", PlaySoundW(0, 0, 0));
    PS("r6-missing-first", PlaySoundW(L"MinwineNoSuchAlias", 0, SND_ALIAS | SND_SYNC | SND_NODEFAULT));
    PS("r6-mem-sync", PlaySoundW((LPCWSTR)wav_, 0, SND_MEMORY | SND_SYNC | SND_NODEFAULT));
    PS("r6-missing-after-mem", PlaySoundW(L"MinwineNoSuchAlias", 0, SND_ALIAS | SND_SYNC | SND_NODEFAULT));
    PS("r6-missing-file-after-mem",
       PlaySoundW(L"minwine-no-such-file.wav", 0, SND_FILENAME | SND_SYNC | SND_NODEFAULT));
    PS("r6-missing-async-after-mem", PlaySoundW(L"MinwineNoSuchAlias", 0, SND_ALIAS | SND_ASYNC | SND_NODEFAULT));
    PS("r6-null-after-mem", PlaySoundW(0, 0, 0));
    PS("r6-missing-after-null", PlaySoundW(L"MinwineNoSuchAlias", 0, SND_ALIAS | SND_SYNC | SND_NODEFAULT));
    PS("r6-mem-sync-again", PlaySoundW((LPCWSTR)wav_, 0, SND_MEMORY | SND_SYNC | SND_NODEFAULT));
    static unsigned char junk[64];
    fill(junk, sizeof junk, 'J');
    PS("r6-junk-after-mem", PlaySoundW((LPCWSTR)junk, 0, SND_MEMORY | SND_SYNC | SND_NODEFAULT));
    PS("r6-missing-after-junk", PlaySoundW(L"MinwineNoSuchAlias", 0, SND_ALIAS | SND_SYNC | SND_NODEFAULT));
    if (file) {
        PS("r6-file-sync", PlaySoundW(L"m9winmm.wav", 0, SND_FILENAME | SND_SYNC | SND_NODEFAULT));
        PS("r6-missing-after-file", PlaySoundW(L"MinwineNoSuchAlias", 0, SND_ALIAS | SND_SYNC | SND_NODEFAULT));
    }
    PS("r6-mem-async", PlaySoundW((LPCWSTR)wav_, 0, SND_MEMORY | SND_ASYNC | SND_NODEFAULT));
    Sleep(400);
    PS("r6-missing-after-async-ended", PlaySoundW(L"MinwineNoSuchAlias", 0, SND_ALIAS | SND_SYNC | SND_NODEFAULT));
    PS("r6-unknown-id-after-mem", PlaySoundW((LPCWSTR)(ULONG_PTR)0x1234, 0, SND_ALIAS_ID | SND_SYNC | SND_NODEFAULT));
    PS("r6-unknown-id-async", PlaySoundW((LPCWSTR)(ULONG_PTR)0x1234, 0, SND_ALIAS_ID | SND_ASYNC | SND_NODEFAULT));
    // A refused image while a sound plays: does it stop it?
    PS("r6-junk-while-async-long", PlaySoundW((LPCWSTR)long_, 0, SND_MEMORY | SND_ASYNC | SND_NODEFAULT));
    Sleep(100);
    PS("r6-junk-while-async", PlaySoundW((LPCWSTR)junk, 0, SND_MEMORY | SND_SYNC | SND_NODEFAULT));
    PS("r6-junk-while-async-nostop",
       PlaySoundW((LPCWSTR)wav_, 0, SND_MEMORY | SND_ASYNC | SND_NOSTOP | SND_NODEFAULT));
    PS("r6-junk-while-async-stop", PlaySoundW(0, 0, 0));
    // A new asynchronous sound while a synchronous one plays on another
    // thread: does it stop it, wait, or play beside it?
    th_r_ = -1;
    th_ms10_ = 0;
    HANDLE t = CreateThread(0, 0, ps_sync_long, 0, 0, 0);
    Sleep(300);
    PS("sync-then-async", PlaySoundW((LPCWSTR)wav_, 0, SND_MEMORY | SND_ASYNC | SND_NODEFAULT));
    if (t) {
        WaitForSingleObject(t, 10000);
        CloseHandle(t);
    }
    head("ps", "sync-then-async-thread");
    dec(th_r_);
    out(" ");
    put_ms10(th_ms10_);
    out("\n");
    // RIFF: a LIST before the fmt chunk; a data chunk 40,000 bytes past.
    nc_ = 0;
    chunk("LIST", "INFOISFT\x05\0\0\0abcd\0\0", 18);
    fmt_chunk(WAVE_FORMAT_PCM, 2, 44100, 16, 16);
    chunk("data", 0, 400);
    PS("mem-list-first", ps_img());
    // r6 also played a data chunk 40,000 bytes past the RIFF size here,
    // which faulted (`family-exception-playsound 0xc0000005`): it is now the
    // last line of playsound_r7 (D523).
    DeleteFileW(L"m9winmm.wav");
    PS("final-stop-r6", PlaySoundW(0, 0, 0));
}

// The lines added for native run r7 (D523): how long PlaySound(NULL) waits
// for a synchronous sound on another thread; whether an asynchronous sound
// started beside it waits for it (SND_NOSTOP right after it ended: FALSE
// if it did); a second synchronous sound beside it; whether an
// asynchronous name not found forgets the memory sound; whether a refused
// file stops the playing sound; FindResource's error asynchronously; and,
// last because it faults on Windows, a data chunk far past the RIFF size.
// Silence only.

static long long th_end_us_;

static DWORD WINAPI ps_sync_long_end(LPVOID p) {
    (void)p;
    long long t0 = now_us();
    th_r_ = PlaySoundW((LPCWSTR)long_, 0, SND_MEMORY | SND_SYNC | SND_NODEFAULT);
    th_end_us_ = now_us();
    th_ms10_ = th_end_us_ - t0;
    return 0;
}

/// "<result> <duration>" of the helper thread's 2 s synchronous sound.
static void ps_thread_line(const char *b) {
    head("ps", b);
    dec(th_r_);
    out(" ");
    put_ms10(th_ms10_);
    out("\n");
}

static void playsound_r7(void) {
    PS("r7-null", PlaySoundW(0, 0, 0));
    // PlaySound(NULL) 300 ms into a 2 s synchronous sound on another
    // thread: its own duration, then whether it returned once the sound
    // ended (its end minus the thread's, in 0.1 ms).
    th_r_ = -1;
    HANDLE t = CreateThread(0, 0, ps_sync_long_end, 0, 0, 0);
    Sleep(300);
    PS("r7-null-during-sync", PlaySoundW(0, 0, 0));
    long long null_end = now_us();
    if (t) {
        WaitForSingleObject(t, 10000);
        CloseHandle(t);
    }
    ps_thread_line("r7-null-during-sync-thread");
    head("ps", "r7-null-during-sync-end-minus-thread-end");
    put_ms10(null_end - th_end_us_);
    out("\n");
    // An asynchronous 100 ms sound 300 ms into it; SND_NOSTOP right after
    // the thread's sound ended.
    th_r_ = -1;
    t = CreateThread(0, 0, ps_sync_long_end, 0, 0, 0);
    Sleep(300);
    PS("r7-sync-then-async", PlaySoundW((LPCWSTR)wav_, 0, SND_MEMORY | SND_ASYNC | SND_NODEFAULT));
    if (t) {
        WaitForSingleObject(t, 10000);
        CloseHandle(t);
    }
    ps_thread_line("r7-sync-then-async-thread");
    PS("r7-sync-then-async-queued", PlaySoundW((LPCWSTR)wav_, 0, SND_MEMORY | SND_ASYNC | SND_NOSTOP | SND_NODEFAULT));
    PS("r7-sync-then-async-stop", PlaySoundW(0, 0, 0));
    // A second synchronous sound 300 ms into it.
    th_r_ = -1;
    t = CreateThread(0, 0, ps_sync_long_end, 0, 0, 0);
    Sleep(300);
    PS("r7-sync-then-sync", PlaySoundW((LPCWSTR)wav_, 0, SND_MEMORY | SND_SYNC | SND_NODEFAULT));
    if (t) {
        WaitForSingleObject(t, 10000);
        CloseHandle(t);
    }
    ps_thread_line("r7-sync-then-sync-thread");
    // An asynchronous name not found after a sound from memory, then a
    // synchronous one: 3 if the asynchronous call left the memory sound.
    PS("r7-mem-sync", PlaySoundW((LPCWSTR)wav_, 0, SND_MEMORY | SND_SYNC | SND_NODEFAULT));
    PS("r7-missing-async", PlaySoundW(L"MinwineNoSuchAlias", 0, SND_ALIAS | SND_ASYNC | SND_NODEFAULT));
    Sleep(100);
    PS("r7-missing-after-async-missing", PlaySoundW(L"MinwineNoSuchAlias", 0, SND_ALIAS | SND_SYNC | SND_NODEFAULT));
    // A refused file while an asynchronous sound plays: SND_NOSTOP after it.
    HANDLE f = CreateFileW(L"m9winmm.wav", GENERIC_WRITE, 0, 0, CREATE_ALWAYS, 0, 0);
    DWORD wr = 0;
    int cut = f != INVALID_HANDLE_VALUE && WriteFile(f, wav_, 44 + 100, &wr, 0) && wr == 44 + 100;
    if (f != INVALID_HANDLE_VALUE)
        CloseHandle(f);
    if (cut) {
        PS("r7-file-cut-while-async-long", PlaySoundW((LPCWSTR)long_, 0, SND_MEMORY | SND_ASYNC | SND_NODEFAULT));
        Sleep(100);
        PS("r7-file-cut-while-async", PlaySoundW(L"m9winmm.wav", 0, SND_FILENAME | SND_SYNC | SND_NODEFAULT));
        PS("r7-file-cut-while-async-nostop",
           PlaySoundW((LPCWSTR)wav_, 0, SND_MEMORY | SND_ASYNC | SND_NOSTOP | SND_NODEFAULT));
        PS("r7-file-cut-while-async-stop", PlaySoundW(0, 0, 0));
    }
    DeleteFileW(L"m9winmm.wav");
    // FindResource's error, synchronously and asynchronously (the probe has
    // no resources).
    PS("r7-resource-missing", PlaySoundW(L"NOSUCH", 0, SND_RESOURCE | SND_SYNC | SND_NODEFAULT));
    PS("r7-resource-missing-async", PlaySoundW(L"NOSUCH", 0, SND_RESOURCE | SND_ASYNC | SND_NODEFAULT));
    PS("final-stop-r7", PlaySoundW(0, 0, 0));
    // Last: a data chunk 40,000 bytes past the RIFF size (r6: an access
    // violation inside the call; the family's exception line follows).
    nc_ = 0;
    fmt_chunk(WAVE_FORMAT_PCM, 2, 44100, 16, 16);
    chunk("data", 0, 400);
    put32(chunks_ + 28, 40400);
    PS("mem-data-far-past-riff", ps_img());
}

static void family_playsound(void) {
    advapi_ = LoadLibraryW(L"advapi32.dll");
    reg_len("schemes", L"AppEvents\\Schemes");
    reg_len("asterisk-current", L"AppEvents\\Schemes\\Apps\\.Default\\SystemAsterisk\\.Current");
    reg_len("default-current", L"AppEvents\\Schemes\\Apps\\.Default\\.Default\\.Current");
    mkwav();
    static unsigned char junk[64];
    fill(junk, sizeof junk, 'J');
    PS("null", PlaySoundW(0, 0, 0));
    PS("purge", PlaySoundW(0, 0, SND_PURGE));
    PS("mem-sync", PlaySoundW((LPCWSTR)wav_, 0, SND_MEMORY | SND_SYNC | SND_NODEFAULT));
    PS("mem-sync-a", PlaySoundA((LPCSTR)wav_, 0, SND_MEMORY | SND_SYNC | SND_NODEFAULT));
    PS("mem-async", PlaySoundW((LPCWSTR)wav_, 0, SND_MEMORY | SND_ASYNC | SND_NODEFAULT));
    Sleep(300);
    PS("mem-async-loop", PlaySoundW((LPCWSTR)wav_, 0, SND_MEMORY | SND_ASYNC | SND_LOOP | SND_NODEFAULT));
    Sleep(50);
    PS("mem-nostop-while-looping", PlaySoundW((LPCWSTR)wav_, 0, SND_MEMORY | SND_ASYNC | SND_NOSTOP | SND_NODEFAULT));
    PS("stop-loop", PlaySoundW(0, 0, 0));
    PS("mem-junk", PlaySoundW((LPCWSTR)junk, 0, SND_MEMORY | SND_SYNC | SND_NODEFAULT));
    PS("alias-missing-nodefault", PlaySoundW(L"MinwineNoSuchAlias", 0, SND_ALIAS | SND_SYNC | SND_NODEFAULT));
    PS("alias-missing-default", PlaySoundW(L"MinwineNoSuchAlias", 0, SND_ALIAS | SND_SYNC));
    PS("alias-asterisk", PlaySoundW(L"SystemAsterisk", 0, SND_ALIAS | SND_SYNC | SND_NODEFAULT));
    PS("alias-id-asterisk",
       PlaySoundW((LPCWSTR)(ULONG_PTR)SND_ALIAS_SYSTEMASTERISK, 0, SND_ALIAS_ID | SND_SYNC | SND_NODEFAULT));
    PS("noflag-missing-nodefault", PlaySoundW(L"MinwineNoSuchAlias", 0, SND_SYNC | SND_NODEFAULT));
    PS("file-missing-nodefault", PlaySoundW(L"minwine-no-such-file.wav", 0, SND_FILENAME | SND_SYNC | SND_NODEFAULT));
    PS("file-missing-default", PlaySoundW(L"minwine-no-such-file.wav", 0, SND_FILENAME | SND_SYNC));
    // A real file in the working directory (run.ps1 gives each program a fresh one).
    HANDLE f = CreateFileW(L"m9winmm.wav", GENERIC_WRITE, 0, 0, CREATE_ALWAYS, 0, 0);
    if (f != INVALID_HANDLE_VALUE) {
        DWORD wr = 0;
        WriteFile(f, wav_, sizeof wav_, &wr, 0);
        CloseHandle(f);
        PS("file-sync", PlaySoundW(L"m9winmm.wav", 0, SND_FILENAME | SND_SYNC | SND_NODEFAULT));
        PS("file-async", PlaySoundW(L"m9winmm.wav", 0, SND_FILENAME | SND_ASYNC | SND_NODEFAULT));
        Sleep(300);
        PS("file-noflag", PlaySoundW(L"m9winmm.wav", 0, SND_SYNC | SND_NODEFAULT));
        DeleteFileW(L"m9winmm.wav");
    }
    PS("resource-missing", PlaySoundW(L"NOSUCH", GetModuleHandleW(0), SND_RESOURCE | SND_SYNC | SND_NODEFAULT));
    PS("alias-and-file", PlaySoundW(L"MinwineNoSuchAlias", 0, SND_ALIAS | SND_FILENAME | SND_SYNC | SND_NODEFAULT));
    PS("snd-null", sndPlaySoundW(0, 0));
    PS("snd-missing-nodefault", sndPlaySoundW(L"MinwineNoSuchAlias", SND_NODEFAULT));
    PS("snd-mem", sndPlaySoundW((LPCWSTR)wav_, SND_MEMORY | SND_NODEFAULT));
    PS("snd-mem-a", sndPlaySoundA((LPCSTR)wav_, SND_MEMORY | SND_NODEFAULT));
    PS("snd-bad-flag", sndPlaySoundW(L"MinwineNoSuchAlias", SND_NODEFAULT | SND_ALIAS_ID));
    PS("final-stop", PlaySoundW(0, 0, 0));
    playsound_r5();
    playsound_r6();
    playsound_r7();
}

// ------------------------------------------------------------ time-event

typedef struct {
    volatile LONG count;
    UINT id, id_seen, msg;
    DWORD_PTR user, dw1, dw2;
    DWORD tid_first;
    volatile LONG tid_changed;
    int prio;
    long long t[16];
    int slow_first_ms, slow_all_ms, kill_at;
    MMRESULT kill_r;
    volatile LONG in_cb;
    void *other;
    volatile LONG saw_other;
} Ev;
static Ev evs_[2];
static DWORD first_cb_tid_;

static void CALLBACK ev_cb(UINT id, UINT msg, DWORD_PTR user, DWORD_PTR dw1, DWORD_PTR dw2) {
    Ev *e = (Ev *)user;
    InterlockedExchange(&e->in_cb, 1);
    LONG n = InterlockedIncrement(&e->count);
    if (n <= 16)
        e->t[n - 1] = now_us();
    DWORD tid = GetCurrentThreadId();
    if (n == 1) {
        e->id_seen = id;
        e->msg = msg;
        e->user = user;
        e->dw1 = dw1;
        e->dw2 = dw2;
        e->tid_first = tid;
        e->prio = GetThreadPriority(GetCurrentThread());
    } else if (tid != e->tid_first)
        InterlockedExchange(&e->tid_changed, 1);
    if (e->other && ((Ev *)e->other)->in_cb)
        InterlockedExchange(&e->saw_other, 1);
    if (n == 1 && e->slow_first_ms)
        Sleep(e->slow_first_ms);
    if (e->slow_all_ms)
        Sleep(e->slow_all_ms);
    if (e->kill_at && n == e->kill_at)
        e->kill_r = timeKillEvent(id);
    InterlockedExchange(&e->in_cb, 0);
}

static UINT set_ev(Ev *e, UINT delay, UINT res, UINT flags) {
    e->id = timeSetEvent(delay, res, ev_cb, (DWORD_PTR)e, flags);
    return e->id;
}

static void wait_count(Ev *e, LONG n, int ms) {
    long long end = now_us() + ms * 1000ll;
    while (e->count < n && now_us() < end)
        Sleep(1);
}

static void bad_event(const char *b, UINT delay, UINT res, UINT flags, LPTIMECALLBACK proc) {
    Ev *e = &evs_[0];
    fill(e, sizeof *e, 0);
    UINT id = timeSetEvent(delay, res, proc, (DWORD_PTR)e, flags);
    head("event-bad", b);
    out(id ? "id" : "null");
    if (id) {
        out(" kill=");
        dec(timeKillEvent(id));
    }
    out("\n");
    Sleep(20);
}

static HANDLE pulse_ev_;
static DWORD pulse_res_;
static DWORD WINAPI pulse_waiter(void *p) {
    (void)p;
    pulse_res_ = WaitForSingleObject(pulse_ev_, 1000);
    return 0;
}

static void kill_case(const char *b, UINT flags) {
    Ev *e = &evs_[0];
    fill(e, sizeof *e, 0);
    e->slow_all_ms = 60;
    UINT id = set_ev(e, 10, 1, TIME_PERIODIC | flags);
    long long end = now_us() + 1000000;
    while (!e->in_cb && now_us() < end)
        Sleep(1);
    long long k0 = now_us();
    MMRESULT r = timeKillEvent(id);
    long long k1 = now_us();
    LONG inside = e->in_cb;
    LONG c1 = e->count;
    Sleep(200);
    head("event-kill", b);
    dec(r);
    out(" waited=");
    out(inside ? "no" : "yes");
    out(" took=");
    put_ms10(k1 - k0);
    out(" later-calls=");
    dec(e->count - c1);
    out("\n");
}

/// A change in this process's thread count, or "unknown" without Toolhelp.
static void threads_line(const char *b, int now, int before) {
    if (now < 0 || before < 0)
        obs_s("event-threads", b, "unknown");
    else
        obs("event-threads", b, now - before);
}

static void family_time_event(void) {
    DWORD caller = GetCurrentThreadId();
    int th0 = thread_count();
    Ev *e = &evs_[0], *f = &evs_[1];
    loaded("before-events");

    bad_event("delay0-periodic", 0, 1, TIME_PERIODIC, ev_cb);
    bad_event("delay0-oneshot", 0, 1, TIME_ONESHOT, ev_cb);
    bad_event("delay-min", pmin_, 1, TIME_ONESHOT, ev_cb);
    bad_event("delay-max", pmax_, 1, TIME_ONESHOT, ev_cb);
    bad_event("delay-max+1", pmax_ + 1, 1, TIME_ONESHOT, ev_cb);
    bad_event("delay-ffffffff", 0xffffffffu, 1, TIME_ONESHOT, ev_cb);
    bad_event("res0", 10, 0, TIME_ONESHOT, ev_cb);
    bad_event("res-big", 10, 1000000, TIME_ONESHOT, ev_cb);
    bad_event("null-proc", 10, 1, TIME_ONESHOT, 0);
    bad_event("flag-0004", 10, 1, TIME_ONESHOT | 0x4, ev_cb);
    bad_event("flag-0200", 10, 1, TIME_ONESHOT | 0x200, ev_cb);
    bad_event("flag-8000", 10, 1, TIME_ONESHOT | 0x8000, ev_cb);
    bad_event("event-set-null", 10, 1, TIME_ONESHOT | TIME_CALLBACK_EVENT_SET, 0);
    HANDLE me = CreateEventW(0, TRUE, FALSE, 0);
    bad_event("set-and-pulse", 10, 1, TIME_ONESHOT | TIME_CALLBACK_EVENT_SET | TIME_CALLBACK_EVENT_PULSE,
              (LPTIMECALLBACK)me);
    bad_event("event-set-bogus", 10, 1, TIME_ONESHOT | TIME_CALLBACK_EVENT_SET, (LPTIMECALLBACK)BOGUS);
    loaded("after-events");

    // One-shot: the callback's arguments, thread and priority.
    fill(e, sizeof *e, 0);
    long long t0 = now_us();
    UINT id = set_ev(e, 20, 1, TIME_ONESHOT | TIME_CALLBACK_FUNCTION);
    wait_count(e, 1, 1000);
    Sleep(100);
    head("event-oneshot", "");
    out(id ? "id" : "null");
    out(" calls=");
    dec(e->count);
    out("\n");
    if (e->count) {
        first_cb_tid_ = e->tid_first;
        obs_s("event-callback", "id", e->id_seen == id ? "same" : "other");
        obs("event-callback", "msg", e->msg);
        obs_s("event-callback", "user", e->user == (DWORD_PTR)e ? "same" : "other");
        obs_s("event-callback", "dw1", e->dw1 ? "nonzero" : "zero");
        obs_s("event-callback", "dw2", e->dw2 ? "nonzero" : "zero");
        obs_s("event-callback", "thread", e->tid_first == caller ? "caller" : "other");
        obs("event-callback", "priority", e->prio);
        obs_ms10("event-oneshot", "delay", e->t[0] - t0);
    }
    mr("event-oneshot", "kill-after-fire", timeKillEvent(id));

    // Periodic, 10 ms: count, cadence, thread, kill without waiting.
    fill(e, sizeof *e, 0);
    t0 = now_us();
    id = set_ev(e, 10, 1, TIME_PERIODIC);
    Sleep(50);
    int th1 = thread_count();
    Sleep(450);
    LONG n = e->count;
    MMRESULT kr = timeKillEvent(id);
    Sleep(30);
    LONG n1 = e->count;
    Sleep(100);
    head("event-periodic", "");
    dec(n);
    out(" kill=");
    dec(kr);
    out(" after-kill=");
    dec(e->count - n1);
    out("\n");
    obs_s("event-periodic", "thread", e->tid_changed ? "changes" : "same");
    obs_s("event-periodic", "thread-vs-oneshot", e->tid_first == first_cb_tid_ ? "same" : "other");
    obs("event-periodic", "priority", e->prio);
    if (e->count)
        obs_ms10("event-periodic", "first-delay", e->t[0] - t0);
    if (n >= 16)
        obs_ms10("event-periodic", "mean-period", (e->t[15] - e->t[0]) / 15);
    threads_line("during", th1, th0);
    Sleep(500);
    threads_line("after-kill", thread_count(), th0);

    // The resolution argument (evidence: the cadence with a coarse one).
    fill(e, sizeof *e, 0);
    id = set_ev(e, 10, 50, TIME_PERIODIC | TIME_KILL_SYNCHRONOUS);
    Sleep(300);
    timeKillEvent(id);
    if (e->count >= 16)
        obs_ms10("event-res50", "mean-period", (e->t[15] - e->t[0]) / 15);
    obs("event-res50", "calls-300ms", e->count);

    // Two timers: one thread? Concurrent callbacks?
    fill(e, sizeof *e, 0);
    fill(f, sizeof *f, 0);
    e->slow_first_ms = 40;
    f->other = e;
    UINT ia = set_ev(e, 10, 1, TIME_PERIODIC | TIME_KILL_SYNCHRONOUS);
    UINT ib = set_ev(f, 5, 1, TIME_PERIODIC | TIME_KILL_SYNCHRONOUS);
    Sleep(200);
    timeKillEvent(ia);
    timeKillEvent(ib);
    obs_s("event-two", "thread", e->tid_first == f->tid_first ? "same" : "other");
    obs_s("event-two", "concurrent", f->saw_other ? "yes" : "no");
    obs_s("event-two", "thread-vs-oneshot", e->tid_first == first_cb_tid_ ? "same" : "other");
    obs("event-id", "delta-two", (long long)(int)(ib - ia));

    // Ids: non-zero, reuse after kill.
    UINT i1 = set_ev(e, 1000, 1, TIME_ONESHOT);
    timeKillEvent(i1);
    UINT i2 = set_ev(e, 1000, 1, TIME_ONESHOT);
    timeKillEvent(i2);
    obs_s("event-id", "nonzero", i1 && i2 ? "yes" : "no");
    obs("event-id", "delta-after-kill", (long long)(int)(i2 - i1));
    mr("event-kill", "twice", timeKillEvent(i2));
    mr("event-kill", "zero", timeKillEvent(0));
    mr("event-kill", "bogus", timeKillEvent(0x12345678u));

    // Overdue: a 10 ms period whose first callback takes 45 ms.
    fill(e, sizeof *e, 0);
    e->slow_first_ms = 45;
    t0 = now_us();
    id = set_ev(e, 10, 1, TIME_PERIODIC | TIME_KILL_SYNCHRONOUS);
    while (now_us() - t0 < 300000)
        Sleep(5);
    LONG c300 = e->count;
    timeKillEvent(id);
    head("event-overdue", "intervals");
    for (int i = 1; i < 10 && i < c300; i++) {
        put_ms10(e->t[i] - e->t[i - 1]);
        out(" ");
    }
    out("\n");
    obs("event-overdue", "calls-300ms", c300);

    // TIME_CALLBACK_EVENT_SET and _PULSE.
    id = timeSetEvent(20, 1, (LPTIMECALLBACK)me, 0, TIME_ONESHOT | TIME_CALLBACK_EVENT_SET);
    DWORD w = WaitForSingleObject(me, 1000);
    Sleep(10);
    DWORD w2 = WaitForSingleObject(me, 0);
    head("event-set", "manual");
    out(id ? "id" : "null");
    out(" wait=");
    dec(w);
    out(" after=");
    dec(w2);
    out("\n");
    timeKillEvent(id);
    HANDLE ae = CreateEventW(0, FALSE, FALSE, 0);
    id = timeSetEvent(10, 1, (LPTIMECALLBACK)ae, 0, TIME_PERIODIC | TIME_CALLBACK_EVENT_SET);
    int wakes = 0;
    long long end = now_us() + 200000;
    while (now_us() < end)
        if (WaitForSingleObject(ae, 50) == WAIT_OBJECT_0)
            wakes++;
    timeKillEvent(id);
    obs("event-set", "auto-periodic-wakes-200ms", wakes);
    pulse_ev_ = CreateEventW(0, TRUE, FALSE, 0);
    pulse_res_ = 0xffffffffu;
    HANDLE wt = CreateThread(0, 0, pulse_waiter, 0, 0, 0);
    Sleep(30);
    id = timeSetEvent(20, 1, (LPTIMECALLBACK)pulse_ev_, 0, TIME_ONESHOT | TIME_CALLBACK_EVENT_PULSE);
    WaitForSingleObject(wt, 2000);
    CloseHandle(wt);
    head("event-pulse", "");
    out(id ? "id" : "null");
    out(" waiter=");
    dec(pulse_res_);
    out(" after=");
    dec(WaitForSingleObject(pulse_ev_, 0));
    out("\n");
    timeKillEvent(id);
    CloseHandle(ae);
    CloseHandle(pulse_ev_);
    // SET with PULSE: which one fires (D510 item 8)? A manual-reset event
    // stays set after a SetEvent and is reset after a PulseEvent.
    ResetEvent(me);
    id = timeSetEvent(20, 1, (LPTIMECALLBACK)me, 0, TIME_ONESHOT | TIME_CALLBACK_EVENT_SET | TIME_CALLBACK_EVENT_PULSE);
    Sleep(100);
    head("event-set-and-pulse-fires", "");
    out(id ? "id " : "null ");
    out(WaitForSingleObject(me, 0) == WAIT_OBJECT_0 ? "set" : "reset");
    out("\n");
    if (id)
        timeKillEvent(id);
    CloseHandle(me);

    // Kill while a callback runs, with and without TIME_KILL_SYNCHRONOUS.
    kill_case("sync", TIME_KILL_SYNCHRONOUS);
    kill_case("async", 0);

    // Kill from inside the callback (last: it might not return).
    fill(e, sizeof *e, 0);
    e->kill_at = 3;
    id = set_ev(e, 10, 1, TIME_PERIODIC);
    Sleep(300);
    head("event-kill-self", "async");
    dec(e->kill_r);
    out(" calls=");
    dec(e->count);
    out("\n");
    mr("event-kill-self", "async-again", timeKillEvent(id));
    fill(e, sizeof *e, 0);
    e->kill_at = 3;
    id = set_ev(e, 10, 1, TIME_PERIODIC | TIME_KILL_SYNCHRONOUS);
    Sleep(300);
    head("event-kill-self", "sync");
    dec(e->kill_r);
    out(" calls=");
    dec(e->count);
    out("\n");
    mr("event-kill-self", "sync-again", timeKillEvent(id));
    Sleep(500);
    threads_line("end", thread_count(), th0);
}

// ------------------------------------------------------------ entry

void entry(void) {
    QueryPerformanceFrequency(&qf_);
    tr_init();
    ntdll_ = GetModuleHandleW(L"ntdll.dll");
    kbase_ = GetModuleHandleW(L"kernelbase.dll");
    qres_ = (qres_fn)(void *)resolve(ntdll_, "NtQueryTimerResolution");
    qit_ = (qit_fn)(void *)resolve(kbase_, "QueryInterruptTime");
    quit_ = (qit_fn)(void *)resolve(kbase_, "QueryUnbiasedInterruptTime");
    pcm(&f16_, 2, 44100, 16);
    loaded("before");
    SetLastError(0);
    wm_ = LoadLibraryW(L"winmm.dll");
    obs("load-winmm", "", wm_ ? 0 : (long long)GetLastError());
    loaded("at-load");
    tgt_ = (DWORD(WINAPI *)(void))(void *)resolve(wm_, "timeGetTime");
    if (fam("dlls", family_dlls) && fam("time-caps", family_time_caps) && fam("time-period", family_time_period) &&
        fam("time-clock", family_time_clock) && fam("midi", family_midi) &&
        fam("wave-nodevice", family_wave_nodevice) && fam("wave-devices", family_wave_devices) &&
        fam("wave-formats", family_wave_formats) && fam("wave-header", family_wave_header) &&
        fam("wave-callbacks", family_wave_callbacks) && fam("wave-control", family_wave_control) &&
        fam("wave-errors", family_wave_errors) && fam("playsound", family_playsound) &&
        fam("time-event", family_time_event))
        out("observe done\n");
    ExitProcess(0);
}
