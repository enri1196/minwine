// level: kernel32-only
// cflags: -ffreestanding -fno-builtin -fms-extensions -fasynchronous-unwind-tables -D_WIN32_WINNT=0x0A00
//
// M9 Task 32 (D477 item 2; not run yet): an observation-only probe of
// mmdevapi and WASAPI shared mode on native Windows, for what Microsoft's
// documentation leaves open: mmdevapi.dll's exports and ordinals, the
// MMDeviceEnumerator class registration, the enumerator with and without
// endpoints, endpoint ID strings and properties (types and sizes, never
// names), IAudioClient's answers before and after Initialize, the
// shared-mode format matrix with and without AUTOCONVERTPCM (closest
// matches included), buffer sizes against the requested duration, the
// device period, GetBuffer/ReleaseBuffer sequencing, the event cadence,
// IAudioClock's units, the session and volume interfaces, notification
// registration and ActivateAudioInterfaceAsync. No verdict and no golden:
// every line is "observe <name> <value...>" and the program exits 0.
//
// Line conventions (as m9_dinput_probe's):
// - HRESULTs print in hex, sizes, counts and durations (100 ns units) in
//   decimal.
// - Pointers and handles never print. An out-pointer is filled with a
//   pattern before the call and prints as "null", "untouched" or "set";
//   two interface pointers print as "same" or "other".
// - Endpoint ID strings print as their shape only: the text before the
//   second '{', the length, and whether the GUID part is lower case. Names
//   and device strings print as lengths only. A format prints its fields
//   (tag, channels, rate, bits, block, bytes per second, cbSize, valid
//   bits, mask, subformat name).
// - Timing prints rounded to 0.1 ms and is evidence only.
//
// Families, each in its own thread (m9probe.h's runner, at most 60 s,
// exceptions caught): dlls, undocumented, registry, enumerator, device,
// properties, client, formats, initialize, render, clock, capture, sessions,
// notify, activate-async. The families that need an endpoint print "skipped
// no-default-render" (or capture) when there is none, which is what a
// runner without an audio device shows. The probe plays silence only.
//
// Task 32 slice 6 (D493 item 10) added observation lines to the
// activate-async family: the NULL arguments, an early GetActivateResult,
// the completion's apartment and count, the operation's IMarshal and
// IAgileObject, more device interface paths and the activation parameters
// (AUDIOCLIENT_ACTIVATION_PARAMS, defined here: mingw-w64 lacks its header).
//
// D507 (after runs r1 and r2): a call that may fault runs under __try and
// prints "fault <code>" instead of ending its family: the NULL IID (r1 and
// r2 ended the activate-async family with an access violation there), now
// last, after the NULL operation pointer, which they never reached; and
// GetActivateResult with a NULL pointer (`async-getresult-null-*`). The
// class name and the server path print once more in their own case and
// unexpanded form (`reg-enumerator-default-exact`,
// `reg-enumerator-inproc-raw`): r1 and r2 printed them lower case and as a
// file name only.
//
// D516/D517 (after run r4, the first with endpoints: VB-CABLE's): the NULL
// IID to IMMDevice::Activate faulted and ended the device family before the
// capture endpoint's lines and `default-again`; it now runs under __try
// (`render-activate-null-iid fault <code>`). New lines for what r4 left
// open: every active endpoint's flow, mix format, periods, engine periods
// and device format (the `endpoints` family: VB-CABLE's "16 Ch" endpoint
// among them); Reset on a fresh stream (`render-reset-fresh`); GetService
// twice for the clock and the capture client; the first capture packet with
// DATA_DISCONTINUITY (`capture-discontinuity-first`); and the `sessions2`
// family: the grouping parameter of two sessions, the state after a
// session's last stream went, the NULL answers of the other session
// methods, and the session events one registration gets per call.
//
// D519 (after run r5): the `loopback-state` family, last, asks on a
// timer-driven 200 ms client what m9_wasapi's native run r5 got after a
// loopback stream (GetStreamLatency, ISimpleAudioVolume,
// IAudioClockAdjustment, and Reset on a fresh stream and twice): on a clean
// device object (`clean-*`), on the same IMMDevice right after a loopback
// client was released (`loopback-then-*`), and on another IMMDevice object
// of the same endpoint (`loopback-then-other-device-*`); and
// `sess2-events-null-context-value-null` says whether a NULL context reaches
// the session callback as GUID_NULL.
//
// D522 (after run r6): the `refused-state` family, last, isolates what
// m9_wasapi's checked client met in r4 to r6 (GetStreamLatency
// AUDCLNT_E_DEVICE_INVALIDATED, ISimpleAudioVolume and
// IAudioClockAdjustment AUDCLNT_E_NOT_INITIALIZED after six refused
// Initialize calls and a successful one): for each refusal on a fresh
// client, its code, then on the same client Initialize 200 ms, the
// latency, the two services and Reset (`refused-<kind>-self-*`), a client
// activated at once after its release (`-next-*`) and one a second later
// (`-later-*`); the exclusive-mode attempt last; then the six refusals on one
// client, as m9_wasapi made them (`refused-all-*`).
//
// D524 (after run r7): every `refused-state` client was clean, and
// m9_wasapi's initialize client, which no refusal touched in r7, gave the
// four lines again. What it shares with r4 to r6's client, and no clean
// client had: calls refused with AUDCLNT_E_NOT_INITIALIZED before its
// Initialize, and a second Initialize after it. The `fixture-replay`
// family, last, replays that client's calls step by step and without each
// of the two (`replay-*`), so a run can tell which one, if either, leaves
// the state.
//
// Runs (D477): r1 on a plain windows-2025 runner through
// m9-inherit-windows (programs=m9_wasapi_probe); r2 through the same
// workflow with audio=scream, after the job has installed the pinned
// Scream 4.0 virtual driver. The interfaces D477 leaves out
// (IAudioEndpointVolume, the meter, the topology, IAudioClockAdjustment,
// loopback capture) are still asked for here, to record what Windows
// answers for them.

#include "m9probe.h"
#include <mmdeviceapi.h>
#include <audioclient.h>
#include <audiopolicy.h>
#include <endpointvolume.h>
#include <propsys.h>

#pragma clang diagnostic ignored "-Wunused-function"

static HMODULE ole32_, mmdev_, advapi_;

#define OF(name) ((__typeof__(&name))(void *)resolve(ole32_, #name))
#define CoInitializeEx(...) OF(CoInitializeEx)(__VA_ARGS__)
#define CoUninitialize(...) OF(CoUninitialize)(__VA_ARGS__)
#define CoCreateInstance(...) OF(CoCreateInstance)(__VA_ARGS__)
#define CoTaskMemFree(...) OF(CoTaskMemFree)(__VA_ARGS__)
#define PropVariantClear(...) OF(PropVariantClear)(__VA_ARGS__)
#define AF(name) ((__typeof__(&name))(void *)resolve(advapi_, #name))
#define RegOpenKeyExW(...) AF(RegOpenKeyExW)(__VA_ARGS__)
#define RegQueryValueExW(...) AF(RegQueryValueExW)(__VA_ARGS__)
#define RegQueryInfoKeyW(...) AF(RegQueryInfoKeyW)(__VA_ARGS__)
#define RegCloseKey(...) AF(RegCloseKey)(__VA_ARGS__)

#define N(a) (sizeof(a) / sizeof((a)[0]))
#define M(p, f, ...) ((p)->lpVtbl->f((p), ##__VA_ARGS__))
#define PAT ((void *)(ULONG_PTR)0xccccccccccccccccull)

// ------------------------------------------------------------ GUIDs (Microsoft's headers' values)

#define G(n, a, b, c, d0, d1, d2, d3, d4, d5, d6, d7)                                                                 \
    static const GUID n = {a, b, c, {d0, d1, d2, d3, d4, d5, d6, d7}}
G(g_clsid_enum, 0xBCDE0395, 0xE52F, 0x467C, 0x8E, 0x3D, 0xC4, 0x57, 0x92, 0x91, 0x69, 0x2E);
G(g_iid_unknown, 0x00000000, 0x0000, 0x0000, 0xC0, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x46);
G(g_iid_marshal, 0x00000003, 0x0000, 0x0000, 0xC0, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x46);
G(g_iid_agile, 0x94ea2b94, 0xe9cc, 0x49e0, 0xc0, 0xff, 0xee, 0x64, 0xca, 0x8f, 0x5b, 0x90);
G(g_iid_enum, 0xA95664D2, 0x9614, 0x4F35, 0xA7, 0x46, 0xDE, 0x8D, 0xB6, 0x36, 0x17, 0xE6);
G(g_iid_device, 0xD666063F, 0x1587, 0x4E43, 0x81, 0xF1, 0xB9, 0x48, 0xE8, 0x07, 0x36, 0x3F);
G(g_iid_endpoint, 0x1BE09788, 0x6894, 0x4089, 0x85, 0x86, 0x9A, 0x2A, 0x6C, 0x26, 0x5A, 0xC5);
G(g_iid_collection, 0x0BD7A1BE, 0x7A1A, 0x44DB, 0x83, 0x97, 0xCC, 0x53, 0x92, 0x38, 0x7B, 0x5E);
G(g_iid_notify, 0x7991EEC9, 0x7E89, 0x4D85, 0x83, 0x90, 0x6C, 0x70, 0x3C, 0xEC, 0x60, 0xC0);
G(g_iid_props, 0x886d8eeb, 0x8cf2, 0x4446, 0x8d, 0x02, 0xcd, 0xba, 0x1d, 0xbd, 0xcf, 0x99);
G(g_iid_client, 0x1CB9AD4C, 0xDBFA, 0x4c32, 0xB1, 0x78, 0xC2, 0xF5, 0x68, 0xA7, 0x03, 0xB2);
G(g_iid_client2, 0x726778CD, 0xF60A, 0x4eda, 0x82, 0xDE, 0xE4, 0x76, 0x10, 0xCD, 0x78, 0xAA);
G(g_iid_client3, 0x7ED4EE07, 0x8E67, 0x4CD4, 0x8C, 0x1A, 0x2B, 0x7A, 0x59, 0x87, 0xAD, 0x42);
G(g_iid_render, 0xF294ACFC, 0x3146, 0x4483, 0xA7, 0xBF, 0xAD, 0xDC, 0xA7, 0xC2, 0x60, 0xE2);
G(g_iid_capture, 0xC8ADBD64, 0xE71E, 0x48a0, 0xA4, 0xDE, 0x18, 0x5C, 0x39, 0x5C, 0xD3, 0x17);
G(g_iid_clock, 0xCD63314F, 0x3FBA, 0x4a1b, 0x81, 0x2C, 0xEF, 0x96, 0x35, 0x87, 0x28, 0xE7);
G(g_iid_clock2, 0x6f49ff73, 0x6727, 0x49ac, 0xa0, 0x08, 0xd9, 0x8c, 0xf5, 0xe7, 0x00, 0x48);
G(g_iid_clockadj, 0xf6e4c0a0, 0x46d9, 0x4fb8, 0xbe, 0x21, 0x57, 0xa3, 0xef, 0x2b, 0x62, 0x6c);
G(g_iid_simplevol, 0x87CE5498, 0x68D6, 0x44E5, 0x92, 0x15, 0x6D, 0xA4, 0x7E, 0xF8, 0x83, 0xD8);
G(g_iid_streamvol, 0x93014887, 0x242D, 0x4068, 0x8A, 0x15, 0xCF, 0x5E, 0x93, 0xB9, 0x0F, 0xE3);
G(g_iid_chanvol, 0x1C158861, 0xB533, 0x4B30, 0xB1, 0xCF, 0xE8, 0x53, 0xE5, 0x1C, 0x59, 0xB8);
G(g_iid_session, 0xF4B1A599, 0x7266, 0x4319, 0xA8, 0xCA, 0xE7, 0x0A, 0xCB, 0x11, 0xE8, 0xCD);
G(g_iid_session2, 0xbfb7ff88, 0x7239, 0x4fc9, 0x8f, 0xa2, 0x07, 0xc9, 0x50, 0xbe, 0x9c, 0x6d);
G(g_iid_sessmgr, 0xBFA971F1, 0x4D5E, 0x40BB, 0x93, 0x5E, 0x96, 0x70, 0x39, 0xBF, 0xBE, 0xE4);
G(g_iid_sessmgr2, 0x77AA99A0, 0x1BD6, 0x484F, 0x8B, 0xC7, 0x2C, 0x65, 0x4C, 0x9A, 0x9B, 0x6F);
G(g_iid_epvol, 0x5CDF2C82, 0x841E, 0x4546, 0x97, 0x22, 0x0C, 0xF7, 0x40, 0x78, 0x22, 0x9A);
G(g_iid_meter, 0xC02216F6, 0x8C67, 0x4B5B, 0x9D, 0x00, 0xD0, 0x08, 0xE7, 0x3E, 0x00, 0x64);
G(g_iid_topology, 0x2A07407E, 0x6497, 0x4A18, 0x97, 0x87, 0x32, 0xF7, 0x9B, 0xD0, 0xD9, 0x8F);
G(g_iid_random, 0x12345678, 0x1234, 0x5678, 0x9a, 0xbc, 0xde, 0xf0, 0x12, 0x34, 0x56, 0x78);
G(g_iid_done_handler, 0x41D949AB, 0x9862, 0x444A, 0x80, 0xF6, 0xC2, 0x61, 0x33, 0x4D, 0xA5, 0xEB);
G(g_sub_pcm, 0x00000001, 0x0000, 0x0010, 0x80, 0x00, 0x00, 0xaa, 0x00, 0x38, 0x9b, 0x71);
G(g_sub_float, 0x00000003, 0x0000, 0x0010, 0x80, 0x00, 0x00, 0xaa, 0x00, 0x38, 0x9b, 0x71);
G(g_null, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0);

static int geq(const GUID *a, const GUID *b) {
    const unsigned char *x = (const unsigned char *)a, *y = (const unsigned char *)b;
    for (int i = 0; i < 16; i++)
        if (x[i] != y[i])
            return 0;
    return 1;
}

static const char *subname(const GUID *g) {
    return geq(g, &g_sub_pcm) ? "pcm" : geq(g, &g_sub_float) ? "float" : geq(g, &g_null) ? "null" : "other";
}

// AUDCLNT_STREAMFLAGS_* (Microsoft Learn, "AUDCLNT_STREAMFLAGS_XXX Constants").
#define SF_LOOPBACK 0x00020000u
#define SF_EVENTCALLBACK 0x00040000u
#define SF_NOPERSIST 0x00080000u
#define SF_SRC_DEFAULT_QUALITY 0x08000000u
#define SF_AUTOCONVERTPCM 0x80000000u
#define BF_SILENT 0x2u

// ------------------------------------------------------------ names and lines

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

static int live(const void *p) {
    return p && p != PAT;
}
static const char *outrel(const void *p) {
    return p == PAT ? "untouched" : p ? "set" : "null";
}
static void hrl(const char *n, HRESULT h) {
    head(n, "");
    hex((unsigned)h);
    out("\n");
}
static void hro(const char *n, HRESULT h, const void *p) {
    head(n, "");
    hex((unsigned)h);
    out(" ");
    out(outrel(p));
    out("\n");
}
static ULONG urel(void *p) {
    IUnknown *u = p;
    return live(u) ? M(u, Release) : 0;
}

/// QueryInterface for `iid`: "<hr> <null|set> [same|other]" against `p`.
static void qi(const char *n, void *p, const GUID *iid) {
    IUnknown *u = p, *r = PAT;
    HRESULT h = M(u, QueryInterface, iid, (void **)&r);
    head(n, "");
    hex((unsigned)h);
    out(" ");
    out(outrel(r));
    if (live(r)) {
        out(r == u ? " same" : " other");
        M(r, Release);
    }
    out("\n");
}

static void fmt_line(const char *n, const WAVEFORMATEX *f) {
    head(n, "");
    if (!live(f)) {
        out(outrel(f));
        out("\n");
        return;
    }
    out("tag=");
    hex(f->wFormatTag);
    out(" ch=");
    dec(f->nChannels);
    out(" rate=");
    dec(f->nSamplesPerSec);
    out(" bits=");
    dec(f->wBitsPerSample);
    out(" align=");
    dec(f->nBlockAlign);
    out(" bps=");
    dec(f->nAvgBytesPerSec);
    out(" cb=");
    dec(f->cbSize);
    if (f->wFormatTag == WAVE_FORMAT_EXTENSIBLE && f->cbSize >= 22) {
        const WAVEFORMATEXTENSIBLE *x = (const WAVEFORMATEXTENSIBLE *)f;
        out(" valid=");
        dec(x->Samples.wValidBitsPerSample);
        out(" mask=");
        hex(x->dwChannelMask);
        out(" sub=");
        out(subname(&x->SubFormat));
    }
    out("\n");
}

/// A format: `ext` 1 for WAVEFORMATEXTENSIBLE.
static void mkfmt(WAVEFORMATEXTENSIBLE *x, int ext, int fl, unsigned ch, unsigned rate, unsigned bits,
                  unsigned valid, unsigned mask) {
    fill(x, sizeof *x, 0);
    WAVEFORMATEX *f = &x->Format;
    f->wFormatTag = ext ? WAVE_FORMAT_EXTENSIBLE : fl ? WAVE_FORMAT_IEEE_FLOAT : WAVE_FORMAT_PCM;
    f->nChannels = (WORD)ch;
    f->nSamplesPerSec = rate;
    f->wBitsPerSample = (WORD)bits;
    f->nBlockAlign = (WORD)(ch * bits / 8);
    f->nAvgBytesPerSec = rate * f->nBlockAlign;
    f->cbSize = ext ? 22 : 0;
    if (ext) {
        x->Samples.wValidBitsPerSample = (WORD)valid;
        x->dwChannelMask = mask;
        x->SubFormat = fl ? g_sub_float : g_sub_pcm;
    }
}

static LARGE_INTEGER qf_;
static LONGLONG qpc(void) {
    LARGE_INTEGER t;
    QueryPerformanceCounter(&t);
    return t.QuadPart;
}
/// A QPC interval in 0.1 ms.
static long long tenth_ms(LONGLONG d) {
    return qf_.QuadPart ? d * 10000 / qf_.QuadPart : -1;
}

// ------------------------------------------------------------ COM setup

static IMMDeviceEnumerator *mkenum(const char *n) {
    IMMDeviceEnumerator *e = PAT;
    HRESULT h = CoCreateInstance(&g_clsid_enum, 0, CLSCTX_INPROC_SERVER, &g_iid_enum, (void **)&e);
    if (n)
        hro(n, h, e);
    return live(e) && h == S_OK ? e : 0;
}

static IMMDevice *dflt(IMMDeviceEnumerator *e, EDataFlow f) {
    IMMDevice *d = 0;
    HRESULT h = M(e, GetDefaultAudioEndpoint, f, eConsole, &d);
    return h == S_OK ? d : 0;
}

static IAudioClient *mkclient(IMMDevice *d, const GUID *iid) {
    IAudioClient *c = 0;
    HRESULT h = M(d, Activate, iid ? iid : &g_iid_client, CLSCTX_ALL, 0, (void **)&c);
    return h == S_OK ? c : 0;
}

/// Each family runs in its own MTA thread.
static IMMDeviceEnumerator *enum_;
static IMMDevice *render_, *capture_;

static void com_begin(void) {
    CoInitializeEx(0, COINIT_MULTITHREADED);
    enum_ = mkenum(0);
    render_ = enum_ ? dflt(enum_, eRender) : 0;
    capture_ = enum_ ? dflt(enum_, eCapture) : 0;
}

static void com_end(void) {
    urel(render_);
    urel(capture_);
    urel(enum_);
    render_ = capture_ = 0;
    enum_ = 0;
    CoUninitialize();
}

// ------------------------------------------------------------ dlls

/// The export directory of a loaded module (as m9_dinput_probe's).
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

static void family_dlls(void) {
    exports("mmdevapi", mmdev_);
    HMODULE a = LoadLibraryW(L"audioses.dll");
    exports("audioses", a);
    HMODULE v = LoadLibraryW(L"avrt.dll");
    exports("avrt", v);
}

// ------------------------------------------------------------ registry

static void reg_sz(const char *n, HKEY k, const WCHAR *name, int filename) {
    static WCHAR v[512];
    DWORD type = 0, size = sizeof v - 2;
    LONG r = RegQueryValueExW(k, name, 0, &type, (BYTE *)v, &size);
    head(n, "");
    dec(r);
    out(" ");
    dec(type);
    out(" ");
    if (r) {
        out("-\n");
        return;
    }
    v[size / 2] = 0;
    const WCHAR *s = v;
    if (filename)
        for (const WCHAR *p = v; *p; p++)
            if (*p == '\\')
                s = p + 1;
    for (; *s; s++) {
        WCHAR c = *s >= 'A' && *s <= 'Z' ? (WCHAR)(*s + 32) : *s;
        char t = c < 128 ? (char)c : '?';
        out_n(&t, 1);
    }
    out("\n");
}

static void reg_count(const char *n, HKEY root, const WCHAR *path) {
    HKEY k = 0;
    LONG r = RegOpenKeyExW(root, path, 0, KEY_READ, &k);
    DWORD subkeys = 0, values = 0;
    if (!r)
        RegQueryInfoKeyW(k, 0, 0, 0, &subkeys, 0, 0, &values, 0, 0, 0, 0);
    head(n, "");
    dec(r);
    out(" subkeys=");
    dec(subkeys);
    out(" values=");
    dec(values);
    out("\n");
    if (!r)
        RegCloseKey(k);
}

/// A REG_SZ/REG_EXPAND_SZ value as stored: in its own case, and only when it
/// is a class name or a path that starts with an environment variable (no
/// host path is printed; anything else prints "literal").
static void reg_exact(const char *n, HKEY k, const WCHAR *name, int path) {
    static WCHAR v[512];
    DWORD type = 0, size = sizeof v - 2;
    LONG r = RegQueryValueExW(k, name, 0, &type, (BYTE *)v, &size);
    head(n, "");
    dec(r);
    out(" ");
    dec(type);
    out(" ");
    if (r) {
        out("-\n");
        return;
    }
    v[size / 2] = 0;
    if (path && v[0] != '%') {
        out("literal\n");
        return;
    }
    for (const WCHAR *c = v; *c; c++) {
        char t = *c < 128 ? (char)*c : '?';
        out_n(&t, 1);
    }
    out("\n");
}

static void family_registry(void) {
    HKEY k = 0;
    LONG r = RegOpenKeyExW(HKEY_CLASSES_ROOT, L"CLSID\\{BCDE0395-E52F-467C-8E3D-C4579291692E}", 0, KEY_READ, &k);
    obs("reg-enumerator", "open", r);
    if (!r) {
        reg_sz("reg-enumerator-default", k, 0, 0);
        reg_exact("reg-enumerator-default-exact", k, 0, 0);
        HKEY s = 0;
        r = RegOpenKeyExW(k, L"InprocServer32", 0, KEY_READ, &s);
        obs("reg-enumerator", "inproc-open", r);
        if (!r) {
            reg_sz("reg-enumerator-inproc-default", s, 0, 1);
            reg_exact("reg-enumerator-inproc-raw", s, 0, 1);
            reg_sz("reg-enumerator-threading", s, L"ThreadingModel", 0);
            RegCloseKey(s);
        }
        RegCloseKey(k);
    }
    reg_count("reg-mmdevices-render", HKEY_LOCAL_MACHINE,
              L"SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\MMDevices\\Audio\\Render");
    reg_count("reg-mmdevices-capture", HKEY_LOCAL_MACHINE,
              L"SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\MMDevices\\Audio\\Capture");
}

// ------------------------------------------------------------ enumerator

static DWORD WINAPI cocreate_thread(void *arg) {
    int mode = (int)(ULONG_PTR)arg;
    const char *b = mode == 0 ? "cocreate-none" : mode == 1 ? "cocreate-sta" : "cocreate-mta";
    if (mode)
        hrl(J(b, "init"), CoInitializeEx(0, mode == 1 ? COINIT_APARTMENTTHREADED : COINIT_MULTITHREADED));
    IMMDeviceEnumerator *e = mkenum(b);
    if (e) {
        qi(J(b, "qi-unknown"), e, &g_iid_unknown);
        qi(J(b, "qi-agile"), e, &g_iid_agile);
        qi(J(b, "qi-marshal"), e, &g_iid_marshal);
        qi(J(b, "qi-device"), e, &g_iid_device);
        qi(J(b, "qi-collection"), e, &g_iid_collection);
        IMMDeviceEnumerator *e2 = mkenum(0);
        head(b, "second");
        out(e2 == e ? "same\n" : e2 ? "other\n" : "failed\n");
        urel(e2);
        obs(b, "release", urel(e));
    }
    if (mode)
        CoUninitialize();
    return 0;
}

static void enum_count(const char *n, EDataFlow f, DWORD mask) {
    IMMDeviceCollection *c = PAT;
    HRESULT h = M(enum_, EnumAudioEndpoints, f, mask, &c);
    head(n, "");
    hex((unsigned)h);
    out(" ");
    out(outrel(c));
    if (live(c) && h == S_OK) {
        UINT k = 12345;
        HRESULT g = M(c, GetCount, &k);
        out(" count ");
        hex((unsigned)g);
        out(" ");
        dec(k);
        IMMDevice *d = PAT;
        g = M(c, Item, k, &d);
        out(" item-past ");
        hex((unsigned)g);
        out(" ");
        out(outrel(d));
        urel(d);
        M(c, Release);
    }
    out("\n");
}

static void family_enumerator(void) {
    for (int mode = 0; mode < 3; mode++) {
        HANDLE t = CreateThread(0, 0, cocreate_thread, (void *)(ULONG_PTR)mode, 0, 0);
        if (t) {
            WaitForSingleObject(t, 20000);
            CloseHandle(t);
        }
    }
    com_begin();
    if (!enum_) {
        obs_s("enumerator", "", "skipped no-enumerator");
        com_end();
        return;
    }
    static const char *flows[] = {"render", "capture", "all", "bad3"};
    static const DWORD masks[] = {DEVICE_STATE_ACTIVE, DEVICE_STATEMASK_ALL, 0, 0x10, 0xFFFFFFFF};
    static const char *mnames[] = {"active", "all", "zero", "0x10", "ffffffff"};
    for (int f = 0; f < 4; f++)
        for (unsigned m = 0; m < N(masks); m++)
            enum_count(J(J("enum", flows[f]), mnames[m]), (EDataFlow)f, masks[m]);
    hrl("enum-null-out", M(enum_, EnumAudioEndpoints, eRender, DEVICE_STATE_ACTIVE, 0));
    static const char *roles[] = {"console", "multimedia", "communications", "bad3"};
    for (int f = 0; f < 4; f++)
        for (int r = 0; r < 4; r++) {
            IMMDevice *d = PAT;
            HRESULT h = M(enum_, GetDefaultAudioEndpoint, (EDataFlow)f, (ERole)r, &d);
            hro(J(J("default", flows[f]), roles[r]), h, d);
            urel(d);
        }
    hrl("default-null-out", M(enum_, GetDefaultAudioEndpoint, eRender, eConsole, 0));
    IMMDevice *d = PAT;
    hro("getdevice-bogus", M(enum_, GetDevice, L"bogus", &d), d);
    urel(d);
    d = PAT;
    hro("getdevice-null", M(enum_, GetDevice, 0, &d), d);
    urel(d);
    d = PAT;
    hro("getdevice-shape-unknown",
        M(enum_, GetDevice, L"{0.0.0.00000000}.{00000000-0000-0000-0000-000000000000}", &d), d);
    urel(d);
    com_end();
}

// ------------------------------------------------------------ device

static void id_shape(const char *n, const WCHAR *id) {
    head(n, "");
    if (!id) {
        out("null\n");
        return;
    }
    unsigned len = 0, braces = 0, lower = 0, upper = 0;
    for (; id[len]; len++) {
        if (id[len] == '{')
            braces++;
        if (braces >= 2) {
            if (id[len] >= 'a' && id[len] <= 'f')
                lower++;
            if (id[len] >= 'A' && id[len] <= 'F')
                upper++;
        }
    }
    unsigned k = 0;
    braces = 0;
    for (; id[k]; k++) {
        if (id[k] == '{' && ++braces == 2)
            break;
        char t = id[k] < 128 ? (char)id[k] : '?';
        out_n(&t, 1);
    }
    out(" len=");
    dec(len);
    out(lower && !upper ? " lower" : upper && !lower ? " upper" : " mixed");
    out("\n");
}

static void device_family(const char *b, IMMDevice *d, EDataFlow flow) {
    WCHAR *id = PAT;
    HRESULT h = M(d, GetId, &id);
    hro(J(b, "getid"), h, id);
    if (h == S_OK && live(id)) {
        id_shape(J(b, "id"), id);
        IMMDevice *again = PAT;
        HRESULT g = M(enum_, GetDevice, id, &again);
        head(b, "getdevice-own-id");
        hex((unsigned)g);
        out(again == d ? " same\n" : live(again) ? " other\n" : " none\n");
        if (live(again)) {
            WCHAR *id2 = 0;
            M(again, GetId, &id2);
            obs_s(b, "getdevice-own-id-equal", id2 && weq(id, id2) ? "yes" : "no");
            CoTaskMemFree(id2);
            urel(again);
        }
        // The device interface path ActivateAudioInterfaceAsync takes.
        CoTaskMemFree(id);
    }
    hrl(J(b, "getid-null"), M(d, GetId, 0));
    DWORD st = 0xcccccccc;
    hrl(J(b, "state-hr"), M(d, GetState, &st));
    obs_hex(b, "state", st);
    qi(J(b, "qi-endpoint"), d, &g_iid_endpoint);
    qi(J(b, "qi-agile"), d, &g_iid_agile);
    qi(J(b, "qi-marshal"), d, &g_iid_marshal);
    qi(J(b, "qi-props"), d, &g_iid_props);
    IMMEndpoint *ep = 0;
    if (M(d, QueryInterface, &g_iid_endpoint, (void **)&ep) == S_OK) {
        EDataFlow f = (EDataFlow)77;
        hrl(J(b, "dataflow-hr"), M(ep, GetDataFlow, &f));
        obs(b, "dataflow", f);
        obs_s(b, "dataflow-matches", f == flow ? "yes" : "no");
        M(ep, Release);
    }
    static const struct {
        const char *n;
        const GUID *iid;
    } acts[] = {
        {"client", &g_iid_client},     {"client2", &g_iid_client2},   {"client3", &g_iid_client3},
        {"sessmgr", &g_iid_sessmgr},   {"sessmgr2", &g_iid_sessmgr2}, {"epvol", &g_iid_epvol},
        {"meter", &g_iid_meter},       {"topology", &g_iid_topology}, {"render", &g_iid_render},
        {"random", &g_iid_random},     {"unknown", &g_iid_unknown},
    };
    for (unsigned i = 0; i < N(acts); i++) {
        IUnknown *u = PAT;
        HRESULT a = M(d, Activate, acts[i].iid, CLSCTX_ALL, 0, (void **)&u);
        hro(J(J(b, "activate"), acts[i].n), a, u);
        urel(u);
    }
    IUnknown *u = PAT;
    hro(J(b, "activate-local-server"), M(d, Activate, &g_iid_client, CLSCTX_LOCAL_SERVER, 0, (void **)&u), u);
    urel(u);
    hrl(J(b, "activate-null-out"), M(d, Activate, &g_iid_client, CLSCTX_ALL, 0, 0));
    // r4 faulted here (D516): under __try now, so the family goes on.
    DWORD code = 0;
    u = PAT;
    __try {
        M(d, Activate, 0, CLSCTX_ALL, 0, (void **)&u);
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        code = GetExceptionCode();
    }
    head(J(b, "activate-null-iid"), "");
    out("fault ");
    hex(code);
    out("\n");
}

static void family_device(void) {
    com_begin();
    if (render_)
        device_family("render", render_, eRender);
    else
        obs_s("render", "", "skipped no-default-render");
    if (capture_)
        device_family("capture", capture_, eCapture);
    else
        obs_s("capture", "", "skipped no-default-capture");
    if (render_) {
        IMMDevice *m = dflt(enum_, eRender);
        obs_s("default-again", "", m == render_ ? "same" : m ? "other" : "none");
        urel(m);
    }
    com_end();
}

// ------------------------------------------------------------ properties

static void prop_value(const char *n, const PROPVARIANT *v) {
    head(n, "");
    out("vt=");
    dec(v->vt);
    switch (v->vt) {
    case VT_LPWSTR: {
        unsigned k = 0;
        while (v->pwszVal && v->pwszVal[k])
            k++;
        out(" len=");
        dec(k);
        break;
    }
    case VT_UI4:
        out(" ");
        dec(v->ulVal);
        break;
    case VT_BOOL:
        out(" ");
        dec(v->boolVal);
        break;
    case VT_BLOB:
        out(" size=");
        dec(v->blob.cbSize);
        break;
    case VT_CLSID:
        out(" clsid");
        break;
    default:
        break;
    }
    out("\n");
    if (v->vt == VT_BLOB && v->blob.cbSize >= sizeof(WAVEFORMATEX))
        fmt_line(J(n, "format"), (const WAVEFORMATEX *)v->blob.pBlobData);
}

static void props_of(const char *b, IMMDevice *d) {
    static const struct {
        const char *n;
        DWORD mode;
    } modes[] = {{"read", STGM_READ}, {"write", STGM_WRITE}, {"readwrite", STGM_READWRITE}, {"bad", 0xff}};
    for (unsigned i = 0; i < N(modes); i++) {
        IPropertyStore *s = PAT;
        HRESULT h = M(d, OpenPropertyStore, modes[i].mode, &s);
        hro(J(J(b, "open"), modes[i].n), h, s);
        urel(s);
    }
    IPropertyStore *s = 0;
    if (M(d, OpenPropertyStore, STGM_READ, &s) != S_OK)
        return;
    DWORD count = 0;
    hrl(J(b, "count-hr"), M(s, GetCount, &count));
    obs(b, "count", count);
    for (DWORD i = 0; i < count && i < 64; i++) {
        PROPERTYKEY k;
        fill(&k, sizeof k, 0);
        if (M(s, GetAt, i, &k) != S_OK)
            continue;
        head(b, "key");
        put_hexbytes((const unsigned char *)&k.fmtid, 16);
        out(" ");
        dec(k.pid);
        out("\n");
        PROPVARIANT v;
        fill(&v, sizeof v, 0);
        HRESULT g = M(s, GetValue, &k, &v);
        head(b, "value-hr");
        hex((unsigned)g);
        out("\n");
        prop_value(J(b, "value"), &v);
        PropVariantClear(&v);
    }
    PROPERTYKEY bogus = {{0x12345678, 0x1234, 0x5678, {1, 2, 3, 4, 5, 6, 7, 8}}, 99};
    PROPVARIANT v;
    fill(&v, sizeof v, 0xcc);
    hrl(J(b, "unknown-key-hr"), M(s, GetValue, &bogus, &v));
    obs(b, "unknown-key-vt", v.vt);
    PROPERTYKEY k;
    hrl(J(b, "getat-past"), M(s, GetAt, count, &k));
    PROPVARIANT w;
    fill(&w, sizeof w, 0);
    w.vt = VT_UI4;
    hrl(J(b, "setvalue-read-store"), M(s, SetValue, &bogus, &w));
    M(s, Release);
}

static void family_properties(void) {
    com_begin();
    if (render_)
        props_of("props-render", render_);
    else
        obs_s("props-render", "", "skipped no-default-render");
    if (capture_)
        props_of("props-capture", capture_);
    com_end();
}

// ------------------------------------------------------------ client

static void family_client(void) {
    com_begin();
    if (!render_) {
        obs_s("client", "", "skipped no-default-render");
        com_end();
        return;
    }
    IAudioClient *c = mkclient(render_, 0);
    if (!c) {
        obs_s("client", "", "skipped no-client");
        com_end();
        return;
    }
    WAVEFORMATEX *mix = PAT;
    HRESULT h = M(c, GetMixFormat, &mix);
    hro("mix-hr", h, mix);
    if (h == S_OK)
        fmt_line("mix", mix);
    hrl("mix-null", M(c, GetMixFormat, 0));
    REFERENCE_TIME def = -1, min = -1;
    hrl("period-hr", M(c, GetDevicePeriod, &def, &min));
    obs2("period", "", def, min);
    hrl("period-null-default", M(c, GetDevicePeriod, 0, &min));
    hrl("period-null-both", M(c, GetDevicePeriod, 0, 0));
    UINT32 frames = 12345;
    hrl("uninit-buffersize", M(c, GetBufferSize, &frames));
    obs("uninit-buffersize", "frames", frames);
    hrl("uninit-padding", M(c, GetCurrentPadding, &frames));
    REFERENCE_TIME lat = -1;
    hrl("uninit-latency", M(c, GetStreamLatency, &lat));
    hrl("uninit-start", M(c, Start));
    hrl("uninit-stop", M(c, Stop));
    hrl("uninit-reset", M(c, Reset));
    HANDLE ev = CreateEventW(0, FALSE, FALSE, 0);
    hrl("uninit-seteventhandle", M(c, SetEventHandle, ev));
    IUnknown *u = PAT;
    hro("uninit-getservice", M(c, GetService, &g_iid_render, (void **)&u), u);
    urel(u);
    qi("client-qi-client2", c, &g_iid_client2);
    qi("client-qi-client3", c, &g_iid_client3);
    qi("client-qi-agile", c, &g_iid_agile);
    qi("client-qi-marshal", c, &g_iid_marshal);
    qi("client-qi-clock", c, &g_iid_clock);
    IAudioClient3 *c3 = 0;
    if (M(c, QueryInterface, &g_iid_client3, (void **)&c3) == S_OK && live(mix)) {
        UINT32 dp = 0, fu = 0, mn = 0, mx = 0;
        hrl("client3-engine-period-hr", M(c3, GetSharedModeEnginePeriod, mix, &dp, &fu, &mn, &mx));
        head("client3-engine-period", "");
        dec(dp);
        out(" ");
        dec(fu);
        out(" ");
        dec(mn);
        out(" ");
        dec(mx);
        out("\n");
        BOOL off = 7;
        hrl("client3-offload-hr", M(c3, IsOffloadCapable, AudioCategory_GameEffects, &off));
        obs("client3-offload", "", off);
        M(c3, Release);
    }
    if (live(mix))
        CoTaskMemFree(mix);
    CloseHandle(ev);
    obs("client-release", "", M(c, Release));
    com_end();
}

// ------------------------------------------------------------ formats

static const struct {
    const char *n;
    int ext, fl;
    unsigned ch, rate, bits, valid, mask;
} formats_[] = {
    {"f32-48k-2-ext", 1, 1, 2, 48000, 32, 32, 3},    {"f32-48k-2", 0, 1, 2, 48000, 32, 0, 0},
    {"s16-48k-2", 0, 0, 2, 48000, 16, 0, 0},         {"s16-48k-2-ext", 1, 0, 2, 48000, 16, 16, 3},
    {"s16-44k-2", 0, 0, 2, 44100, 16, 0, 0},         {"f32-44k-2", 0, 1, 2, 44100, 32, 0, 0},
    {"s16-48k-1", 0, 0, 1, 48000, 16, 0, 0},         {"f32-48k-1-ext", 1, 1, 1, 48000, 32, 32, 4},
    {"f32-48k-6-ext", 1, 1, 6, 48000, 32, 32, 0x3f}, {"f32-48k-8-ext", 1, 1, 8, 48000, 32, 32, 0x63f},
    {"u8-22k-1", 0, 0, 1, 22050, 8, 0, 0},           {"s24-48k-2-ext", 1, 0, 2, 48000, 24, 24, 3},
    {"s24in32-48k-2-ext", 1, 0, 2, 48000, 32, 24, 3}, {"s32-48k-2-ext", 1, 0, 2, 48000, 32, 32, 3},
    {"f32-96k-2-ext", 1, 1, 2, 96000, 32, 32, 3},    {"f32-8k-2-ext", 1, 1, 2, 8000, 32, 32, 3},
    {"f32-48k-2-mask0", 1, 1, 2, 48000, 32, 32, 0},  {"f32-48k-2-maskfl", 1, 1, 2, 48000, 32, 32, 1},
    {"f32-48k-2-mask7", 1, 1, 2, 48000, 32, 32, 7},  {"f64-48k-2", 0, 1, 2, 48000, 64, 0, 0},
};

static void family_formats(void) {
    com_begin();
    IAudioClient *c = render_ ? mkclient(render_, 0) : 0;
    if (!c) {
        obs_s("formats", "", "skipped no-default-render");
        com_end();
        return;
    }
    static WAVEFORMATEXTENSIBLE x;
    for (unsigned i = 0; i < N(formats_); i++) {
        mkfmt(&x, formats_[i].ext, formats_[i].fl, formats_[i].ch, formats_[i].rate, formats_[i].bits,
              formats_[i].valid, formats_[i].mask);
        WAVEFORMATEX *closest = PAT;
        HRESULT h = M(c, IsFormatSupported, AUDCLNT_SHAREMODE_SHARED, &x.Format, &closest);
        hro(J("fs-shared", formats_[i].n), h, closest);
        if (live(closest)) {
            fmt_line(J("fs-shared-closest", formats_[i].n), closest);
            CoTaskMemFree(closest);
        }
        h = M(c, IsFormatSupported, AUDCLNT_SHAREMODE_EXCLUSIVE, &x.Format, 0);
        hrl(J("fs-exclusive", formats_[i].n), h);
    }
    // Malformed formats.
    mkfmt(&x, 0, 0, 2, 48000, 16, 0, 0);
    x.Format.nBlockAlign = 3;
    WAVEFORMATEX *cl = PAT;
    hro("fs-bad-align", M(c, IsFormatSupported, AUDCLNT_SHAREMODE_SHARED, &x.Format, &cl), cl);
    if (live(cl))
        CoTaskMemFree(cl);
    mkfmt(&x, 0, 0, 2, 48000, 16, 0, 0);
    x.Format.nAvgBytesPerSec = 1;
    cl = PAT;
    hro("fs-bad-bps", M(c, IsFormatSupported, AUDCLNT_SHAREMODE_SHARED, &x.Format, &cl), cl);
    if (live(cl))
        CoTaskMemFree(cl);
    mkfmt(&x, 1, 1, 2, 48000, 32, 32, 3);
    x.Format.cbSize = 0;
    cl = PAT;
    hro("fs-ext-cb0", M(c, IsFormatSupported, AUDCLNT_SHAREMODE_SHARED, &x.Format, &cl), cl);
    if (live(cl))
        CoTaskMemFree(cl);
    mkfmt(&x, 0, 0, 0, 48000, 16, 0, 0);
    cl = PAT;
    hro("fs-ch0", M(c, IsFormatSupported, AUDCLNT_SHAREMODE_SHARED, &x.Format, &cl), cl);
    if (live(cl))
        CoTaskMemFree(cl);
    mkfmt(&x, 0, 0, 2, 48000, 16, 0, 0);
    x.Format.wFormatTag = 2;
    cl = PAT;
    hro("fs-adpcm", M(c, IsFormatSupported, AUDCLNT_SHAREMODE_SHARED, &x.Format, &cl), cl);
    if (live(cl))
        CoTaskMemFree(cl);
    mkfmt(&x, 0, 0, 2, 44100, 16, 0, 0);
    hrl("fs-shared-null-closest", M(c, IsFormatSupported, AUDCLNT_SHAREMODE_SHARED, &x.Format, 0));
    cl = PAT;
    hro("fs-null-format", M(c, IsFormatSupported, AUDCLNT_SHAREMODE_SHARED, 0, &cl), cl);
    hrl("fs-bad-mode", M(c, IsFormatSupported, (AUDCLNT_SHAREMODE)2, &x.Format, 0));
    M(c, Release);
    com_end();
}

// ------------------------------------------------------------ initialize

/// One Initialize on a fresh client: "<hr> frames=<n> latency=<hns>".
static void init_case(const char *n, DWORD flags, REFERENCE_TIME dur, REFERENCE_TIME per, const WAVEFORMATEX *f) {
    IAudioClient *c = mkclient(render_, 0);
    if (!c)
        return;
    WAVEFORMATEX *mix = 0;
    if (!f) {
        M(c, GetMixFormat, &mix);
        f = mix;
    }
    HRESULT h = M(c, Initialize, AUDCLNT_SHAREMODE_SHARED, flags, dur, per, f, 0);
    UINT32 frames = 0;
    REFERENCE_TIME lat = -1;
    if (h == S_OK) {
        M(c, GetBufferSize, &frames);
        M(c, GetStreamLatency, &lat);
    }
    head(n, "");
    hex((unsigned)h);
    out(" frames=");
    dec(frames);
    out(" latency=");
    dec(lat);
    out("\n");
    if (h == S_OK)
        hrl(J(n, "again"), M(c, Initialize, AUDCLNT_SHAREMODE_SHARED, flags, dur, per, f, 0));
    if (mix)
        CoTaskMemFree(mix);
    M(c, Release);
}

static void family_initialize(void) {
    com_begin();
    if (!render_) {
        obs_s("initialize", "", "skipped no-default-render");
        com_end();
        return;
    }
    static const REFERENCE_TIME durs[] = {0, 10000, 30000, 100000, 200000, 300000, 1000000, 5000000,
                                          10000000, 20000000, 20000001, 30000000, 100000000};
    for (unsigned i = 0; i < N(durs); i++) {
        init_case(J("init-mix", num(durs[i])), 0, durs[i], 0, 0);
        init_case(J("init-mix-event", num(durs[i])), SF_EVENTCALLBACK, durs[i], 0, 0);
    }
    init_case("init-mix-periodicity", 0, 200000, 100000, 0);
    init_case("init-mix-event-periodicity-equal", SF_EVENTCALLBACK, 200000, 200000, 0);
    init_case("init-mix-negative", 0, -1, 0, 0);
    init_case("init-mix-loopback", SF_LOOPBACK, 0, 0, 0);
    init_case("init-mix-nopersist", SF_NOPERSIST, 0, 0, 0);
    init_case("init-mix-badflag", 0x00000001, 0, 0, 0);
    static WAVEFORMATEXTENSIBLE x;
    for (unsigned i = 0; i < N(formats_); i++) {
        mkfmt(&x, formats_[i].ext, formats_[i].fl, formats_[i].ch, formats_[i].rate, formats_[i].bits,
              formats_[i].valid, formats_[i].mask);
        init_case(J("init-plain", formats_[i].n), 0, 200000, 0, &x.Format);
        init_case(J("init-autoconvert", formats_[i].n), SF_AUTOCONVERTPCM, 200000, 0, &x.Format);
        init_case(J("init-autoconvert-src", formats_[i].n), SF_AUTOCONVERTPCM | SF_SRC_DEFAULT_QUALITY, 200000,
                  0, &x.Format);
        init_case(J("init-src-only", formats_[i].n), SF_SRC_DEFAULT_QUALITY, 200000, 0, &x.Format);
    }
    com_end();
}

// ------------------------------------------------------------ render

static void family_render(void) {
    com_begin();
    IAudioClient *c = render_ ? mkclient(render_, 0) : 0;
    if (!c) {
        obs_s("render", "", "skipped no-default-render");
        com_end();
        return;
    }
    WAVEFORMATEX *mix = 0;
    M(c, GetMixFormat, &mix);
    HRESULT h = M(c, Initialize, AUDCLNT_SHAREMODE_SHARED, SF_EVENTCALLBACK, 0, 0, mix, 0);
    hrl("render-init", h);
    if (h != S_OK) {
        CoTaskMemFree(mix);
        M(c, Release);
        com_end();
        return;
    }
    UINT32 cap = 0, pad = 0;
    M(c, GetBufferSize, &cap);
    obs("render-capacity", "", cap);
    hrl("render-reset-fresh", M(c, Reset));
    hrl("render-start-no-event", M(c, Start));
    M(c, Stop);
    HANDLE ev = CreateEventW(0, FALSE, FALSE, 0);
    hrl("render-seteventhandle-null", M(c, SetEventHandle, 0));
    hrl("render-seteventhandle", M(c, SetEventHandle, ev));
    hrl("render-seteventhandle-again", M(c, SetEventHandle, ev));
    static const struct {
        const char *n;
        const GUID *iid;
    } svcs[] = {
        {"render", &g_iid_render},     {"capture", &g_iid_capture},   {"clock", &g_iid_clock},
        {"clock2", &g_iid_clock2},     {"clockadj", &g_iid_clockadj}, {"simplevol", &g_iid_simplevol},
        {"streamvol", &g_iid_streamvol}, {"chanvol", &g_iid_chanvol}, {"session", &g_iid_session},
        {"session2", &g_iid_session2}, {"random", &g_iid_random},
    };
    for (unsigned i = 0; i < N(svcs); i++) {
        IUnknown *u = PAT;
        HRESULT g = M(c, GetService, svcs[i].iid, (void **)&u);
        hro(J("render-getservice", svcs[i].n), g, u);
        urel(u);
    }
    hrl("render-getservice-null-out", M(c, GetService, &g_iid_render, 0));
    IAudioRenderClient *rc = 0;
    M(c, GetService, &g_iid_render, (void **)&rc);
    if (!rc) {
        CoTaskMemFree(mix);
        M(c, Release);
        com_end();
        return;
    }
    IAudioRenderClient *rc2 = 0;
    M(c, GetService, &g_iid_render, (void **)&rc2);
    obs_s("render-getservice-twice", "", rc2 == rc ? "same" : "other");
    urel(rc2);
    BYTE *p = PAT;
    hro("render-getbuffer-too-large", M(rc, GetBuffer, cap + 1, &p), p);
    p = PAT;
    hro("render-getbuffer-zero", M(rc, GetBuffer, 0, &p), p);
    hrl("render-release-zero-after-zero", M(rc, ReleaseBuffer, 0, 0));
    hrl("render-release-without-get", M(rc, ReleaseBuffer, 16, 0));
    p = PAT;
    hro("render-getbuffer-16", M(rc, GetBuffer, 16, &p), p);
    p = PAT;
    hro("render-getbuffer-twice", M(rc, GetBuffer, 16, &p), p);
    hrl("render-release-more", M(rc, ReleaseBuffer, 17, 0));
    hrl("render-release-badflags", M(rc, ReleaseBuffer, 16, 0x80));
    hrl("render-release-silent-8", M(rc, ReleaseBuffer, 8, BF_SILENT));
    M(c, GetCurrentPadding, &pad);
    obs("render-padding-after-8", "", pad);
    hrl("render-getbuffer-null", M(rc, GetBuffer, 8, 0));
    p = 0;
    if (M(rc, GetBuffer, cap - pad, &p) == S_OK)
        hrl("render-fill-silent", M(rc, ReleaseBuffer, cap - pad, BF_SILENT));
    M(c, GetCurrentPadding, &pad);
    obs("render-padding-full", "", pad);
    hrl("render-reset-stopped", M(c, Reset));
    M(c, GetCurrentPadding, &pad);
    obs("render-padding-after-reset", "", pad);
    if (M(rc, GetBuffer, cap, &p) == S_OK)
        M(rc, ReleaseBuffer, cap, BF_SILENT);
    hrl("render-start", M(c, Start));
    hrl("render-start-again", M(c, Start));
    hrl("render-reset-running", M(c, Reset));
    // The event cadence and the refill, about 1 s of silence.
    unsigned waits = 0, timeouts = 0, short_ = 0;
    LONGLONG t0 = qpc(), last = t0, maxgap = 0;
    while (tenth_ms(qpc() - t0) < 10000 && waits < 1000) {
        DWORD w = WaitForSingleObject(ev, 2000);
        if (w != WAIT_OBJECT_0) {
            timeouts++;
            break;
        }
        LONGLONG now = qpc();
        if (now - last > maxgap)
            maxgap = now - last;
        last = now;
        waits++;
        if (M(c, GetCurrentPadding, &pad) != S_OK)
            break;
        if (cap - pad == 0)
            short_++;
        else if (M(rc, GetBuffer, cap - pad, &p) == S_OK)
            M(rc, ReleaseBuffer, cap - pad, BF_SILENT);
    }
    LONGLONG total = qpc() - t0;
    obs("render-events", "", waits);
    obs("render-event-timeouts", "", timeouts);
    obs("render-events-full", "", short_);
    obs("render-event-mean-0.1ms", "", waits ? tenth_ms(total) / waits : -1);
    obs("render-event-maxgap-0.1ms", "", tenth_ms(maxgap));
    hrl("render-stop", M(c, Stop));
    hrl("render-stop-again", M(c, Stop));
    M(c, GetCurrentPadding, &pad);
    obs("render-padding-stopped", "", pad);
    hrl("render-reset", M(c, Reset));
    M(c, GetCurrentPadding, &pad);
    obs("render-padding-reset", "", pad);
    M(rc, Release);
    CloseHandle(ev);
    CoTaskMemFree(mix);
    obs("render-client-release", "", M(c, Release));
    com_end();
}

// ------------------------------------------------------------ clock

static void family_clock(void) {
    com_begin();
    IAudioClient *c = render_ ? mkclient(render_, 0) : 0;
    if (!c) {
        obs_s("clock", "", "skipped no-default-render");
        com_end();
        return;
    }
    WAVEFORMATEX *mix = 0;
    M(c, GetMixFormat, &mix);
    if (M(c, Initialize, AUDCLNT_SHAREMODE_SHARED, 0, 2000000, 0, mix, 0) != S_OK) {
        CoTaskMemFree(mix);
        M(c, Release);
        com_end();
        return;
    }
    IAudioClock *k = 0;
    IAudioRenderClient *rc = 0;
    M(c, GetService, &g_iid_clock, (void **)&k);
    M(c, GetService, &g_iid_render, (void **)&rc);
    if (!k || !rc) {
        urel(k);
        urel(rc);
        CoTaskMemFree(mix);
        M(c, Release);
        com_end();
        return;
    }
    IAudioClock *k_again = 0;
    M(c, GetService, &g_iid_clock, (void **)&k_again);
    obs_s("clock-getservice-twice", "", k_again == k ? "same" : k_again ? "other" : "none");
    urel(k_again);
    UINT64 freq = 0, pos = 7, q = 7;
    hrl("clock-freq-hr", M(k, GetFrequency, &freq));
    head("clock-freq", "");
    dec((long long)freq);
    out(freq == mix->nAvgBytesPerSec  ? " bytes-per-second"
        : freq == mix->nSamplesPerSec ? " frames-per-second"
        : freq == 10000000            ? " hns"
                                      : " other");
    out("\n");
    DWORD ch = 77;
    hrl("clock-characteristics-hr", M(k, GetCharacteristics, &ch));
    obs("clock-characteristics", "", ch);
    hrl("clock-position-initial-hr", M(k, GetPosition, &pos, &q));
    obs("clock-position-initial", "", (long long)pos);
    obs_s("clock-position-initial-qpc", "", q == 7 ? "untouched" : q == 0 ? "zero" : "set");
    hrl("clock-position-null-qpc", M(k, GetPosition, &pos, 0));
    hrl("clock-position-null", M(k, GetPosition, 0, 0));
    UINT32 cap = 0, pad = 0;
    M(c, GetBufferSize, &cap);
    BYTE *p = 0;
    if (M(rc, GetBuffer, cap, &p) == S_OK)
        M(rc, ReleaseBuffer, cap, BF_SILENT);
    M(c, Start);
    Sleep(100);
    LONGLONG before = qpc();
    UINT64 pos1 = 0, q1 = 0;
    M(k, GetPosition, &pos1, &q1);
    LONGLONG after = qpc();
    M(c, GetCurrentPadding, &pad);
    obs_s("clock-qpc-relation", "",
          (LONGLONG)q1 < before ? "before-call" : (LONGLONG)q1 > after ? "after-call" : "within-call");
    obs("clock-qpc-before-call-0.1ms", "", (LONGLONG)q1 < before ? tenth_ms(before - (LONGLONG)q1) : 0);
    // Units: the position against the frames taken (cap - padding).
    UINT64 taken = cap - pad;
    head("clock-position-unit", "");
    out(pos1 == taken * mix->nBlockAlign ? "bytes-taken"
        : pos1 == taken                  ? "frames-taken"
        : pos1 < taken * mix->nBlockAlign ? "bytes-below-taken"
                                          : "other");
    out("\n");
    UINT64 prev = pos1, prevq = q1;
    unsigned back = 0, qback = 0;
    for (int i = 0; i < 200; i++) {
        UINT64 a = 0, b = 0;
        M(k, GetPosition, &a, &b);
        if (a < prev)
            back++;
        if (b < prevq)
            qback++;
        prev = a;
        prevq = b;
        Sleep(1);
    }
    obs("clock-position-decreases", "", back);
    obs("clock-qpc-decreases", "", qback);
    M(c, Stop);
    UINT64 s1 = 0, s2 = 0;
    M(k, GetPosition, &s1, 0);
    Sleep(50);
    M(k, GetPosition, &s2, 0);
    obs_s("clock-frozen-when-stopped", "", s1 == s2 ? "yes" : "no");
    M(c, Reset);
    M(k, GetPosition, &s1, 0);
    obs("clock-after-reset", "", (long long)s1);
    IAudioClock2 *k2 = 0;
    if (M(k, QueryInterface, &g_iid_clock2, (void **)&k2) == S_OK) {
        UINT64 dp = 7, dq = 7;
        hrl("clock2-device-position-hr", M(k2, GetDevicePosition, &dp, &dq));
        obs("clock2-device-position", "", (long long)dp);
        M(k2, Release);
    } else
        obs_s("clock2", "", "no-qi");
    M(k, Release);
    M(rc, Release);
    CoTaskMemFree(mix);
    M(c, Release);
    com_end();
}

// ------------------------------------------------------------ capture

static void family_capture(void) {
    com_begin();
    IAudioClient *c = capture_ ? mkclient(capture_, 0) : 0;
    if (!c) {
        obs_s("capture", "", "skipped no-default-capture");
        com_end();
        return;
    }
    WAVEFORMATEX *mix = 0;
    hrl("capture-mix-hr", M(c, GetMixFormat, &mix));
    fmt_line("capture-mix", mix);
    REFERENCE_TIME def = -1, min = -1;
    M(c, GetDevicePeriod, &def, &min);
    obs2("capture-period", "", def, min);
    HRESULT h = M(c, Initialize, AUDCLNT_SHAREMODE_SHARED, SF_EVENTCALLBACK, 0, 0, mix, 0);
    hrl("capture-init", h);
    IAudioCaptureClient *cc = 0;
    IUnknown *u = PAT;
    hro("capture-getservice-render", M(c, GetService, &g_iid_render, (void **)&u), u);
    urel(u);
    M(c, GetService, &g_iid_capture, (void **)&cc);
    HANDLE ev = CreateEventW(0, FALSE, FALSE, 0);
    if (h != S_OK || !cc) {
        urel(cc);
        CoTaskMemFree(mix);
        M(c, Release);
        CloseHandle(ev);
        com_end();
        return;
    }
    UINT32 cap = 0;
    M(c, GetBufferSize, &cap);
    obs("capture-capacity", "", cap);
    IAudioCaptureClient *cc_again = 0;
    M(c, GetService, &g_iid_capture, (void **)&cc_again);
    obs_s("capture-getservice-twice", "", cc_again == cc ? "same" : cc_again ? "other" : "none");
    urel(cc_again);
    M(c, SetEventHandle, ev);
    UINT32 next = 77;
    hrl("capture-nextpacket-stopped-hr", M(cc, GetNextPacketSize, &next));
    obs("capture-nextpacket-stopped", "", next);
    BYTE *p = PAT;
    UINT32 n = 77;
    DWORD fl = 77;
    hro("capture-getbuffer-empty", M(cc, GetBuffer, &p, &n, &fl, 0, 0), p);
    obs2("capture-getbuffer-empty-frames-flags", "", n, fl);
    M(c, Start);
    unsigned packets = 0, empty = 0, disc = 0, silent = 0, first_disc = 0;
    UINT32 minp = 0xffffffff, maxp = 0;
    LONGLONG t0 = qpc();
    while (tenth_ms(qpc() - t0) < 5000) {
        if (WaitForSingleObject(ev, 2000) != WAIT_OBJECT_0)
            break;
        for (;;) {
            if (M(cc, GetNextPacketSize, &next) != S_OK || next == 0)
                break;
            UINT64 dpos = 0, qp = 0;
            if (M(cc, GetBuffer, &p, &n, &fl, &dpos, &qp) != S_OK)
                break;
            packets++;
            if (n < minp)
                minp = n;
            if (n > maxp)
                maxp = n;
            if (fl & AUDCLNT_BUFFERFLAGS_DATA_DISCONTINUITY) {
                disc++;
                if (!first_disc)
                    first_disc = packets;
            }
            if (fl & AUDCLNT_BUFFERFLAGS_SILENT)
                silent++;
            if (packets == 3) {
                hrl("capture-release-partial", M(cc, ReleaseBuffer, n > 1 ? n - 1 : 0));
                BYTE *p2 = PAT;
                UINT32 n2 = 0;
                hro("capture-getbuffer-twice", M(cc, GetBuffer, &p2, &n2, &fl, 0, 0), p2);
            }
            M(cc, ReleaseBuffer, n);
        }
        empty++;
    }
    obs("capture-wakes", "", empty);
    obs("capture-packets", "", packets);
    obs2("capture-packet-min-max", "", minp, maxp);
    obs("capture-discontinuities", "", disc);
    obs("capture-discontinuity-first", "", first_disc);
    obs("capture-silent", "", silent);
    hrl("capture-release-without-get", M(cc, ReleaseBuffer, 0));
    M(c, Stop);
    M(cc, Release);
    CoTaskMemFree(mix);
    CloseHandle(ev);
    M(c, Release);
    com_end();
}

// ------------------------------------------------------------ sessions and volume

static void family_sessions(void) {
    com_begin();
    if (!render_) {
        obs_s("sessions", "", "skipped no-default-render");
        com_end();
        return;
    }
    IAudioSessionManager2 *sm = 0;
    HRESULT h = M(render_, Activate, &g_iid_sessmgr2, CLSCTX_ALL, 0, (void **)&sm);
    hrl("sess-manager2", h);
    if (sm) {
        ISimpleAudioVolume *v = PAT;
        hro("sess-simplevol-default", M(sm, GetSimpleAudioVolume, 0, FALSE, &v), v);
        if (live(v)) {
            float lv = -1;
            hrl("sess-simplevol-get-hr", M(v, GetMasterVolume, &lv));
            obs("sess-simplevol-get-x1000", "", (long long)(lv * 1000));
            hrl("sess-simplevol-set-1.5", M(v, SetMasterVolume, 1.5f, 0));
            hrl("sess-simplevol-set-neg", M(v, SetMasterVolume, -0.5f, 0));
            BOOL mute = 7;
            hrl("sess-simplevol-mute-hr", M(v, GetMute, &mute));
            obs("sess-simplevol-mute", "", mute);
            M(v, Release);
        }
        IAudioSessionControl *sc = PAT;
        hro("sess-control-default", M(sm, GetAudioSessionControl, 0, 0, &sc), sc);
        if (live(sc)) {
            AudioSessionState st = (AudioSessionState)77;
            hrl("sess-control-state-hr", M(sc, GetState, &st));
            obs("sess-control-state", "", st);
            qi("sess-control-qi2", sc, &g_iid_session2);
            hrl("sess-control-register-null", M(sc, RegisterAudioSessionNotification, 0));
            hrl("sess-control-unregister-null", M(sc, UnregisterAudioSessionNotification, 0));
            M(sc, Release);
        }
        M(sm, Release);
    }
    IAudioClient *c = mkclient(render_, 0);
    if (c) {
        WAVEFORMATEX *mix = 0;
        M(c, GetMixFormat, &mix);
        if (M(c, Initialize, AUDCLNT_SHAREMODE_SHARED, 0, 2000000, 0, mix, 0) == S_OK) {
            IAudioStreamVolume *sv = 0;
            if (M(c, GetService, &g_iid_streamvol, (void **)&sv) == S_OK) {
                UINT32 n = 0;
                hrl("streamvol-count-hr", M(sv, GetChannelCount, &n));
                obs("streamvol-count", "", n);
                hrl("streamvol-set-out-of-range", M(sv, SetChannelVolume, n, 0.5f));
                hrl("streamvol-set-1.1", M(sv, SetChannelVolume, 0, 1.1f));
                hrl("streamvol-set-0.5", M(sv, SetChannelVolume, 0, 0.5f));
                float lv = -1;
                M(sv, GetChannelVolume, 0, &lv);
                obs("streamvol-get-x1000", "", (long long)(lv * 1000));
                hrl("streamvol-setall-wrong-count", M(sv, SetAllVolumes, n + 1, &lv));
                M(sv, Release);
            }
            IAudioSessionControl *sc = 0;
            if (M(c, GetService, &g_iid_session, (void **)&sc) == S_OK) {
                AudioSessionState st = (AudioSessionState)77;
                M(sc, GetState, &st);
                obs("client-session-state-stopped", "", st);
                M(c, Start);
                M(sc, GetState, &st);
                obs("client-session-state-started", "", st);
                M(c, Stop);
                M(sc, Release);
            }
        }
        CoTaskMemFree(mix);
        M(c, Release);
    }
    IAudioEndpointVolume *ev = 0;
    h = M(render_, Activate, &g_iid_epvol, CLSCTX_ALL, 0, (void **)&ev);
    hrl("epvol-activate", h);
    if (h == S_OK && ev) {
        UINT ch = 0;
        hrl("epvol-count-hr", M(ev, GetChannelCount, &ch));
        obs("epvol-count", "", ch);
        float mn = 0, mx = 0, inc = 0;
        hrl("epvol-range-hr", M(ev, GetVolumeRange, &mn, &mx, &inc));
        DWORD mask = 0;
        hrl("epvol-support-hr", M(ev, QueryHardwareSupport, &mask));
        obs_hex("epvol-support", "", mask);
        M(ev, Release);
    }
    com_end();
}

// ------------------------------------------------------------ every endpoint (D517)

static const PROPERTYKEY k_devfmt = {{0xf19f064d, 0x082c, 0x4e27, {0xbc, 0x73, 0x68, 0x82, 0xa1, 0xbb, 0x8e, 0x4c}}, 0};

/// Each active endpoint, in EnumAudioEndpoints(eAll) order: its flow, mix
/// format, periods, IAudioClient3 engine periods and device format.
static void family_endpoints(void) {
    com_begin();
    IMMDeviceCollection *all = 0;
    if (!enum_ || M(enum_, EnumAudioEndpoints, eAll, DEVICE_STATE_ACTIVE, &all) != S_OK || !all) {
        obs_s("endpoints", "", "none");
        com_end();
        return;
    }
    UINT n = 0;
    M(all, GetCount, &n);
    obs("endpoints-count", "", n);
    for (UINT i = 0; i < n && i < 8; i++) {
        IMMDevice *d = 0;
        if (M(all, Item, i, &d) != S_OK || !d)
            continue;
        const char *b = J("endpoint", num(i));
        IMMEndpoint *ep = 0;
        EDataFlow f = (EDataFlow)77;
        if (M(d, QueryInterface, &g_iid_endpoint, (void **)&ep) == S_OK) {
            M(ep, GetDataFlow, &f);
            M(ep, Release);
        }
        obs(b, "flow", f);
        IAudioClient *c = mkclient(d, 0);
        if (c) {
            WAVEFORMATEX *mix = 0;
            if (M(c, GetMixFormat, &mix) == S_OK && mix) {
                fmt_line(J(b, "mix"), mix);
                REFERENCE_TIME def = -1, mn = -1;
                M(c, GetDevicePeriod, &def, &mn);
                obs2(b, "period", def, mn);
                IAudioClient3 *c3 = 0;
                if (M(c, QueryInterface, &g_iid_client3, (void **)&c3) == S_OK) {
                    UINT32 dp = 0, fu = 0, lo = 0, hi = 0;
                    HRESULT h = M(c3, GetSharedModeEnginePeriod, mix, &dp, &fu, &lo, &hi);
                    head(J(b, "engine-period"), "");
                    hex((unsigned)h);
                    out(" ");
                    out(num(dp));
                    out(" ");
                    out(num(fu));
                    out(" ");
                    out(num(lo));
                    out(" ");
                    out(num(hi));
                    out("\n");
                    M(c3, Release);
                }
                CoTaskMemFree(mix);
            }
            M(c, Release);
        }
        IPropertyStore *ps = 0;
        if (M(d, OpenPropertyStore, STGM_READ, &ps) == S_OK && ps) {
            PROPVARIANT v;
            fill(&v, sizeof v, 0);
            if (M(ps, GetValue, &k_devfmt, &v) == S_OK && v.vt == VT_BLOB && v.blob.cbSize >= sizeof(WAVEFORMATEX))
                fmt_line(J(b, "device-format"), (const WAVEFORMATEX *)v.blob.pBlobData);
            PropVariantClear(&v);
            M(ps, Release);
        }
        M(d, Release);
    }
    M(all, Release);
    com_end();
}

// ------------------------------------------------------------ sessions, second part (D517)

typedef struct {
    IAudioSessionEventsVtbl *lpVtbl;
    volatile LONG refs, simple, ctx_given, state, last_state, ctx_null;
} Sev;

static HRESULT STDMETHODCALLTYPE sv_qi(IAudioSessionEvents *t, REFIID iid, void **o) {
    (void)iid;
    *o = t;
    InterlockedIncrement(&((Sev *)t)->refs);
    return S_OK;
}
static ULONG STDMETHODCALLTYPE sv_add(IAudioSessionEvents *t) {
    return (ULONG)InterlockedIncrement(&((Sev *)t)->refs);
}
static ULONG STDMETHODCALLTYPE sv_rel(IAudioSessionEvents *t) {
    return (ULONG)InterlockedDecrement(&((Sev *)t)->refs);
}
static HRESULT STDMETHODCALLTYPE sv_name(IAudioSessionEvents *t, LPCWSTR n, LPCGUID c) {
    (void)t, (void)n, (void)c;
    return S_OK;
}
static HRESULT STDMETHODCALLTYPE sv_simple(IAudioSessionEvents *t, float l, BOOL m, LPCGUID c) {
    (void)l, (void)m;
    Sev *e = (Sev *)t;
    InterlockedExchange(&e->ctx_given, c != 0);
    InterlockedExchange(&e->ctx_null, c != 0 && geq(c, &g_null));
    InterlockedIncrement(&e->simple);
    return S_OK;
}
static HRESULT STDMETHODCALLTYPE sv_chan(IAudioSessionEvents *t, DWORD n, float *l, DWORD ch, LPCGUID c) {
    (void)t, (void)n, (void)l, (void)ch, (void)c;
    return S_OK;
}
static HRESULT STDMETHODCALLTYPE sv_group(IAudioSessionEvents *t, LPCGUID g, LPCGUID c) {
    (void)t, (void)g, (void)c;
    return S_OK;
}
static HRESULT STDMETHODCALLTYPE sv_state(IAudioSessionEvents *t, AudioSessionState st) {
    Sev *e = (Sev *)t;
    InterlockedExchange(&e->last_state, st);
    InterlockedIncrement(&e->state);
    return S_OK;
}
static HRESULT STDMETHODCALLTYPE sv_disc(IAudioSessionEvents *t, AudioSessionDisconnectReason r) {
    (void)t, (void)r;
    return S_OK;
}
static IAudioSessionEventsVtbl sev_vt_ = {sv_qi, sv_add, sv_rel, sv_name, sv_name, sv_simple, sv_chan, sv_group,
                                          sv_state, sv_disc};

G(g_session_a, 0x6d696e77, 0x696e, 0x5f61, 0x75, 0x64, 0x69, 0x6f, 0x5f, 0x73, 0x5f, 0x61);
G(g_session_b, 0x6d696e77, 0x696e, 0x5f61, 0x75, 0x64, 0x69, 0x6f, 0x5f, 0x73, 0x5f, 0x62);
G(g_ctx, 0x11111111, 0x2222, 0x3333, 0x44, 0x44, 0x55, 0x55, 0x55, 0x55, 0x55, 0x55);

static void family_sessions2(void) {
    com_begin();
    IAudioSessionManager2 *sm = 0;
    if (!render_ || M(render_, Activate, &g_iid_sessmgr2, CLSCTX_ALL, 0, (void **)&sm) != S_OK || !sm) {
        obs_s("sessions2", "", "skipped no-default-render");
        com_end();
        return;
    }
    // The grouping parameter: GUID_NULL or not, and one per session or not.
    IAudioSessionControl *a = 0, *b = 0;
    M(sm, GetAudioSessionControl, &g_session_a, 0, &a);
    M(sm, GetAudioSessionControl, &g_session_b, 0, &b);
    if (a && b) {
        GUID ga = g_null, gb = g_null;
        hrl("sess2-grouping-hr", M(a, GetGroupingParam, &ga));
        M(b, GetGroupingParam, &gb);
        obs_s("sess2-grouping", "", geq(&ga, &g_null) ? "null" : "set");
        obs_s("sess2-grouping-two-sessions", "", geq(&ga, &gb) ? "same" : "other");
        // The NULL answers of the methods r4 did not ask.
        hrl("sess2-null-getdisplayname", M(a, GetDisplayName, 0));
        hrl("sess2-null-geticonpath", M(a, GetIconPath, 0));
        hrl("sess2-null-seticonpath", M(a, SetIconPath, 0, 0));
        hrl("sess2-null-getgrouping", M(a, GetGroupingParam, 0));
        hrl("sess2-null-setgrouping", M(a, SetGroupingParam, 0, 0));
        IAudioSessionControl2 *a2 = 0;
        if (M(a, QueryInterface, &g_iid_session2, (void **)&a2) == S_OK) {
            hrl("sess2-null-identifier", M(a2, GetSessionIdentifier, 0));
            hrl("sess2-null-instance-identifier", M(a2, GetSessionInstanceIdentifier, 0));
            hrl("sess2-null-processid", M(a2, GetProcessId, 0));
            M(a2, Release);
        }
        ISimpleAudioVolume *sv = 0;
        if (M(sm, GetSimpleAudioVolume, &g_session_a, FALSE, &sv) == S_OK) {
            hrl("sess2-null-getmute", M(sv, GetMute, 0));
            M(sv, Release);
        }
        // The state while the control lives and the session's one stream
        // comes and goes.
        AudioSessionState st = (AudioSessionState)77;
        M(a, GetState, &st);
        obs("sess2-state-no-stream", "", st);
        IAudioClient *c = mkclient(render_, 0);
        WAVEFORMATEX *mix = 0;
        if (c && M(c, GetMixFormat, &mix) == S_OK &&
            M(c, Initialize, AUDCLNT_SHAREMODE_SHARED, 0, 2000000, 0, mix, &g_session_a) == S_OK) {
            M(a, GetState, &st);
            obs("sess2-state-one-stream", "", st);
            IChannelAudioVolume *cv = 0;
            if (M(c, GetService, &g_iid_chanvol, (void **)&cv) == S_OK) {
                hrl("sess2-null-chan-count", M(cv, GetChannelCount, 0));
                hrl("sess2-null-chan-get", M(cv, GetChannelVolume, 0, 0));
                hrl("sess2-null-chan-getall", M(cv, GetAllVolumes, 2, 0));
                M(cv, Release);
            }
            // Session events per call, with one registration.
            static Sev e = {&sev_vt_, 1};
            ISimpleAudioVolume *v = 0;
            M(c, GetService, &g_iid_simplevol, (void **)&v);
            hrl("sess2-register", M(a, RegisterAudioSessionNotification, (IAudioSessionEvents *)&e));
            if (v) {
                LONG s0 = e.simple;
                M(v, SetMasterVolume, 0.5f, &g_ctx);
                Sleep(500);
                obs("sess2-events-changed", "", e.simple - s0);
                s0 = e.simple;
                M(v, SetMasterVolume, 0.5f, &g_ctx);
                Sleep(500);
                obs("sess2-events-same-level", "", e.simple - s0);
                s0 = e.simple;
                M(v, SetMasterVolume, 1.0f, 0);
                Sleep(500);
                obs("sess2-events-null-context", "", e.simple - s0);
                obs("sess2-events-null-context-given", "", e.ctx_given);
                obs("sess2-events-null-context-value-null", "", e.ctx_null);
                M(v, Release);
            }
            LONG t0 = e.state;
            M(c, Release);
            c = 0;
            Sleep(500);
            M(a, GetState, &st);
            obs("sess2-state-after-last-stream", "", st);
            obs("sess2-state-events-at-release", "", e.state - t0);
            obs("sess2-state-event-last", "", e.last_state);
            hrl("sess2-unregister", M(a, UnregisterAudioSessionNotification, (IAudioSessionEvents *)&e));
        }
        if (mix)
            CoTaskMemFree(mix);
        urel(c);
    }
    urel(a);
    urel(b);
    M(sm, Release);
    com_end();
}

// ------------------------------------------------------------ the state after a loopback stream (D519)

/// A timer-driven 200 ms client of `d`: "<b>-<what> <hr>" for its
/// Initialize, GetStreamLatency, GetService(ISimpleAudioVolume),
/// GetService(IAudioClockAdjustment), and Reset on the fresh stream, twice.
static void timer_client(const char *b, IMMDevice *d) {
    IAudioClient *c = mkclient(d, 0);
    if (!c) {
        obs_s(b, "", "no-client");
        return;
    }
    WAVEFORMATEX *mix = 0;
    M(c, GetMixFormat, &mix);
    hrl(J(b, "init"), M(c, Initialize, AUDCLNT_SHAREMODE_SHARED, 0, 2000000, 0, mix, 0));
    REFERENCE_TIME lat = -1;
    hrl(J(b, "latency"), M(c, GetStreamLatency, &lat));
    IUnknown *u = 0;
    hrl(J(b, "simplevol"), M(c, GetService, &g_iid_simplevol, (void **)&u));
    urel(u);
    u = 0;
    hrl(J(b, "clockadj"), M(c, GetService, &g_iid_clockadj, (void **)&u));
    urel(u);
    hrl(J(b, "reset-fresh"), M(c, Reset));
    hrl(J(b, "reset-twice"), M(c, Reset));
    if (mix)
        CoTaskMemFree(mix);
    M(c, Release);
}

static void family_loopback_state(void) {
    com_begin();
    if (!render_) {
        obs_s("loopback-state", "", "skipped no-default-render");
        com_end();
        return;
    }
    timer_client("clean", render_);
    IAudioClient *lb = mkclient(render_, 0);
    WAVEFORMATEX *mix = 0;
    if (lb && M(lb, GetMixFormat, &mix) == S_OK && mix) {
        hrl("loopback-init", M(lb, Initialize, AUDCLNT_SHAREMODE_SHARED, SF_LOOPBACK, 0, 0, mix, 0));
        CoTaskMemFree(mix);
    }
    urel(lb);
    timer_client("loopback-then", render_);
    IMMDevice *other = dflt(enum_, eRender);
    if (other) {
        timer_client("loopback-then-other-device", other);
        urel(other);
    }
    com_end();
}

// ------------------------------------------------------------ the state after refused Initialize calls (D522)

/// Initialize 200 ms on the existing client `c`, then its latency, the two
/// services and Reset: "<b>-<what> <hr>".
static void after_init(const char *b, IAudioClient *c, const WAVEFORMATEX *mix) {
    hrl(J(b, "init"), M(c, Initialize, AUDCLNT_SHAREMODE_SHARED, 0, 2000000, 0, mix, 0));
    REFERENCE_TIME lat = -1;
    hrl(J(b, "latency"), M(c, GetStreamLatency, &lat));
    IUnknown *u = 0;
    hrl(J(b, "simplevol"), M(c, GetService, &g_iid_simplevol, (void **)&u));
    urel(u);
    u = 0;
    hrl(J(b, "clockadj"), M(c, GetService, &g_iid_clockadj, (void **)&u));
    urel(u);
    hrl(J(b, "reset"), M(c, Reset));
}

/// Refusal `k` on the client `c`: 0 an unknown stream flag, 1
/// SRC_DEFAULT_QUALITY alone, 2 a negative duration, 3 a NULL format, 4
/// 44100 Hz 16-bit without AUTOCONVERTPCM, 5 exclusive mode with the mix
/// format (m9_wasapi's six); "<b> <hr>".
static void refuse(const char *b, unsigned k, IAudioClient *c, const WAVEFORMATEX *mix) {
    static WAVEFORMATEXTENSIBLE x;
    mkfmt(&x, 0, 0, 2, 44100, 16, 16, 0);
    HRESULT h;
    switch (k) {
    case 0:
        h = M(c, Initialize, AUDCLNT_SHAREMODE_SHARED, 0x1, 0, 0, mix, 0);
        break;
    case 1:
        h = M(c, Initialize, AUDCLNT_SHAREMODE_SHARED, SF_SRC_DEFAULT_QUALITY, 0, 0, mix, 0);
        break;
    case 2:
        h = M(c, Initialize, AUDCLNT_SHAREMODE_SHARED, 0, -1, 0, mix, 0);
        break;
    case 3:
        h = M(c, Initialize, AUDCLNT_SHAREMODE_SHARED, 0, 0, 0, 0, 0);
        break;
    case 4:
        h = M(c, Initialize, AUDCLNT_SHAREMODE_SHARED, 0, 2000000, 0, &x.Format, 0);
        break;
    default:
        h = M(c, Initialize, AUDCLNT_SHAREMODE_EXCLUSIVE, 0, 0, 0, mix, 0);
        break;
    }
    hrl(b, h);
}

static void family_refused_state(void) {
    com_begin();
    if (!render_) {
        obs_s("refused-state", "", "skipped no-default-render");
        com_end();
        return;
    }
    // m9_wasapi's order is exclusive mode first; alone, it runs last here.
    static const char *const kinds[] = {"badflag", "srconly", "negative", "nullformat", "unsupported", "exclusive",
                                        "all"};
    for (unsigned k = 0; k < N(kinds); k++) {
        const char *b = J("refused", kinds[k]);
        char base[48];
        unsigned n = 0;
        for (; b[n] && n + 1 < sizeof base; n++)
            base[n] = b[n];
        base[n] = 0;
        IAudioClient *c = mkclient(render_, 0);
        WAVEFORMATEX *mix = 0;
        if (!c || M(c, GetMixFormat, &mix) != S_OK || !mix) {
            obs_s(base, "", "no-client");
            urel(c);
            continue;
        }
        if (k == 6) {
            // As m9_wasapi did: exclusive mode first, then the other five.
            refuse(J(base, "0"), 5, c, mix);
            for (unsigned i = 0; i < 5; i++)
                refuse(J(base, num(i + 1)), i, c, mix);
        } else {
            refuse(base, k, c, mix);
        }
        after_init(J(base, "self"), c, mix);
        M(c, Release);
        IAudioClient *d = mkclient(render_, 0);
        if (d) {
            after_init(J(base, "next"), d, mix);
            M(d, Release);
        }
        Sleep(1000);
        IAudioClient *e = mkclient(render_, 0);
        if (e) {
            after_init(J(base, "later"), e, mix);
            M(e, Release);
        }
        CoTaskMemFree(mix);
        Sleep(1000);
    }
    com_end();
}

// ------------------------------------------------------------ m9_wasapi's initialize client, replayed (D524)

/// What a replay does besides GetMixFormat, Initialize 200 ms and the
/// answers after it.
#define RP_UNINIT 0x01u    /* the eight calls m9_wasapi made before Initialize, each refused */
#define RP_PERIOD 0x02u    /* GetDevicePeriod three times before Initialize, as m9_wasapi */
#define RP_BUFSIZE 0x04u   /* GetBufferSize alone before Initialize */
#define RP_AGAIN 0x08u     /* Initialize again, as the first, after it succeeded */
#define RP_AGAIN_NULL 0x10u /* a second Initialize with a NULL format instead */
#define RP_EARLY 0x20u     /* the latency and the two services between the two Initialize calls */
#define RP_TAIL 0x40u      /* m9_wasapi's own order after Initialize (below) */
#define RP_EXACT (RP_UNINIT | RP_PERIOD | RP_AGAIN | RP_TAIL)

/// GetStreamLatency, GetService(ISimpleAudioVolume) and
/// GetService(IAudioClockAdjustment): "<b>-latency|-simplevol|-clockadj <hr>".
static void replay_answers(const char *b, IAudioClient *c) {
    REFERENCE_TIME lat = -1;
    hrl(J(b, "latency"), M(c, GetStreamLatency, &lat));
    IUnknown *u = 0;
    hrl(J(b, "simplevol"), M(c, GetService, &g_iid_simplevol, (void **)&u));
    urel(u);
    u = 0;
    hrl(J(b, "clockadj"), M(c, GetService, &g_iid_clockadj, (void **)&u));
    urel(u);
}

/// One replay on a fresh client of the default render endpoint: every
/// call's HRESULT as "<b>-<step> <hr>". With RP_TAIL the calls after
/// Initialize follow m9_wasapi's initialize and buffer families as built
/// at f91dfce (GetBufferSize, GetStreamLatency, SetEventHandle without the
/// flag, Reset, then GetService for a NULL out pointer, the capture client,
/// ISimpleAudioVolume, an unknown IID, IAudioClockAdjustment and the render
/// client); without it, the latency and the two services come straight
/// after the last Initialize, as m9_wasapi's `refused-then` asked them.
static void replay(const char *b, unsigned what) {
    IAudioClient *c = mkclient(render_, 0);
    if (!c) {
        obs_s(b, "", "no-client");
        return;
    }
    HANDLE ev = CreateEventW(0, FALSE, FALSE, 0);
    UINT32 n = 0;
    REFERENCE_TIME t = 0, d = 0, mn = 0;
    IUnknown *u = 0;
    if (what & RP_UNINIT) {
        hrl(J(b, "uninit-buffersize"), M(c, GetBufferSize, &n));
        hrl(J(b, "uninit-padding"), M(c, GetCurrentPadding, &n));
        hrl(J(b, "uninit-latency"), M(c, GetStreamLatency, &t));
        hrl(J(b, "uninit-start"), M(c, Start));
        hrl(J(b, "uninit-stop"), M(c, Stop));
        hrl(J(b, "uninit-reset"), M(c, Reset));
        hrl(J(b, "uninit-seteventhandle"), M(c, SetEventHandle, ev));
        hrl(J(b, "uninit-getservice"), M(c, GetService, &g_iid_render, (void **)&u));
        urel(u);
        u = 0;
    }
    if (what & RP_BUFSIZE)
        hrl(J(b, "uninit-buffersize"), M(c, GetBufferSize, &n));
    if (what & RP_PERIOD) {
        hrl(J(b, "period"), M(c, GetDevicePeriod, &d, &mn));
        hrl(J(b, "period-null"), M(c, GetDevicePeriod, 0, 0));
        hrl(J(b, "period-default"), M(c, GetDevicePeriod, &t, 0));
    }
    WAVEFORMATEX *mix = 0;
    M(c, GetMixFormat, &mix);
    hrl(J(b, "init"), M(c, Initialize, AUDCLNT_SHAREMODE_SHARED, 0, 2000000, 0, mix, 0));
    if (what & RP_EARLY)
        replay_answers(J(b, "early"), c);
    if (what & RP_AGAIN)
        hrl(J(b, "again"), M(c, Initialize, AUDCLNT_SHAREMODE_SHARED, 0, 2000000, 0, mix, 0));
    if (what & RP_AGAIN_NULL)
        hrl(J(b, "again-null"), M(c, Initialize, AUDCLNT_SHAREMODE_SHARED, 0, 2000000, 0, 0, 0));
    if (what & RP_TAIL) {
        hrl(J(b, "buffersize"), M(c, GetBufferSize, &n));
        REFERENCE_TIME lat = -1;
        hrl(J(b, "latency"), M(c, GetStreamLatency, &lat));
        hrl(J(b, "seteventhandle"), M(c, SetEventHandle, ev));
        hrl(J(b, "reset"), M(c, Reset));
        hrl(J(b, "getservice-null"), M(c, GetService, &g_iid_render, 0));
        hrl(J(b, "capture"), M(c, GetService, &g_iid_capture, (void **)&u));
        urel(u);
        u = 0;
        hrl(J(b, "simplevol"), M(c, GetService, &g_iid_simplevol, (void **)&u));
        urel(u);
        u = 0;
        hrl(J(b, "random"), M(c, GetService, &g_iid_random, (void **)&u));
        urel(u);
        u = 0;
        hrl(J(b, "clockadj"), M(c, GetService, &g_iid_clockadj, (void **)&u));
        urel(u);
        u = 0;
        hrl(J(b, "render"), M(c, GetService, &g_iid_render, (void **)&u));
        urel(u);
    } else {
        replay_answers(b, c);
    }
    if (mix)
        CoTaskMemFree(mix);
    CloseHandle(ev);
    M(c, Release);
}

/// D524: m9_wasapi's initialize client, which answered GetStreamLatency
/// AUDCLNT_E_DEVICE_INVALIDATED and GetService(ISimpleAudioVolume,
/// IAudioClockAdjustment) AUDCLNT_E_NOT_INITIALIZED in r4 to r7 although
/// Initialize had succeeded, replayed step by step: its exact sequence
/// (`replay-exact`), the same without the second Initialize
/// (`replay-no-again`), without the calls refused before Initialize
/// (`replay-no-uninit`), without either (`replay-neither`), each candidate
/// alone (`replay-again-only`, `replay-buffersize-only`), the answers before
/// and after the second Initialize on one client (`replay-steps-early-*`,
/// `replay-steps-*`), a second Initialize with a NULL format
/// (`replay-again-null`), and the exact sequence once more last
/// (`replay-exact-last`). Half a second between replays.
static void family_fixture_replay(void) {
    com_begin();
    if (!render_) {
        obs_s("fixture-replay", "", "skipped no-default-render");
        com_end();
        return;
    }
    static const struct {
        const char *n;
        unsigned what;
    } r[] = {
        {"replay-exact", RP_EXACT},
        {"replay-no-again", RP_EXACT & ~RP_AGAIN},
        {"replay-no-uninit", RP_EXACT & ~RP_UNINIT},
        {"replay-neither", RP_EXACT & ~(RP_AGAIN | RP_UNINIT)},
        {"replay-again-only", RP_AGAIN},
        {"replay-buffersize-only", RP_BUFSIZE},
        {"replay-steps", RP_EARLY | RP_AGAIN},
        {"replay-again-null", RP_AGAIN_NULL},
        {"replay-exact-last", RP_EXACT},
    };
    for (unsigned i = 0; i < N(r); i++) {
        replay(r[i].n, r[i].what);
        Sleep(500);
    }
    com_end();
}

// ------------------------------------------------------------ notify

typedef struct {
    IMMNotificationClientVtbl *lpVtbl;
    volatile LONG refs;
} Note;

static HRESULT STDMETHODCALLTYPE n_qi(IMMNotificationClient *t, REFIID iid, void **o) {
    if (geq(iid, &g_iid_unknown) || geq(iid, &g_iid_notify)) {
        *o = t;
        InterlockedIncrement(&((Note *)t)->refs);
        return S_OK;
    }
    *o = 0;
    return E_NOINTERFACE;
}
static ULONG STDMETHODCALLTYPE n_add(IMMNotificationClient *t) {
    return (ULONG)InterlockedIncrement(&((Note *)t)->refs);
}
static ULONG STDMETHODCALLTYPE n_rel(IMMNotificationClient *t) {
    return (ULONG)InterlockedDecrement(&((Note *)t)->refs);
}
static HRESULT STDMETHODCALLTYPE n_state(IMMNotificationClient *t, LPCWSTR id, DWORD s) {
    (void)t, (void)id, (void)s;
    return S_OK;
}
static HRESULT STDMETHODCALLTYPE n_added(IMMNotificationClient *t, LPCWSTR id) {
    (void)t, (void)id;
    return S_OK;
}
static HRESULT STDMETHODCALLTYPE n_removed(IMMNotificationClient *t, LPCWSTR id) {
    (void)t, (void)id;
    return S_OK;
}
static HRESULT STDMETHODCALLTYPE n_default(IMMNotificationClient *t, EDataFlow f, ERole r, LPCWSTR id) {
    (void)t, (void)f, (void)r, (void)id;
    return S_OK;
}
static HRESULT STDMETHODCALLTYPE n_prop(IMMNotificationClient *t, LPCWSTR id, const PROPERTYKEY k) {
    (void)t, (void)id, (void)k;
    return S_OK;
}
static IMMNotificationClientVtbl note_vt_ = {n_qi, n_add, n_rel, n_state, n_added, n_removed, n_default, n_prop};

static void family_notify(void) {
    com_begin();
    if (!enum_) {
        obs_s("notify", "", "skipped no-enumerator");
        com_end();
        return;
    }
    static Note a = {&note_vt_, 1}, b = {&note_vt_, 1};
    IMMNotificationClient *na = (IMMNotificationClient *)&a, *nb = (IMMNotificationClient *)&b;
    hrl("notify-register-null", M(enum_, RegisterEndpointNotificationCallback, 0));
    hrl("notify-unregister-null", M(enum_, UnregisterEndpointNotificationCallback, 0));
    hrl("notify-unregister-unknown", M(enum_, UnregisterEndpointNotificationCallback, nb));
    hrl("notify-register", M(enum_, RegisterEndpointNotificationCallback, na));
    obs("notify-refs-after-register", "", a.refs);
    hrl("notify-register-twice", M(enum_, RegisterEndpointNotificationCallback, na));
    obs("notify-refs-after-twice", "", a.refs);
    IMMDeviceEnumerator *e2 = mkenum(0);
    if (e2) {
        hrl("notify-unregister-other-enumerator", M(e2, UnregisterEndpointNotificationCallback, na));
        obs("notify-refs-after-other", "", a.refs);
        urel(e2);
    }
    hrl("notify-unregister", M(enum_, UnregisterEndpointNotificationCallback, na));
    obs("notify-refs-after-unregister", "", a.refs);
    hrl("notify-unregister-again", M(enum_, UnregisterEndpointNotificationCallback, na));
    obs("notify-refs-after-again", "", a.refs);
    hrl("notify-register-b", M(enum_, RegisterEndpointNotificationCallback, nb));
    obs("notify-refs-b", "", b.refs);
    obs("notify-enum-release", "", M(enum_, Release));
    enum_ = 0;
    obs("notify-refs-b-after-enum-release", "", b.refs);
    com_end();
}

// ------------------------------------------------------------ activate-async

typedef struct {
    IActivateAudioInterfaceCompletionHandlerVtbl *lpVtbl;
    volatile LONG refs, calls;
    int agile;
    HANDLE done;
    DWORD thread;
    HRESULT get_hr, result;
    int has_unknown, apartment;
} Done;

static HRESULT STDMETHODCALLTYPE d_qi(IActivateAudioInterfaceCompletionHandler *t, REFIID iid, void **o) {
    Done *d = (Done *)t;
    if (geq(iid, &g_iid_unknown) || geq(iid, &g_iid_done_handler) || (d->agile && geq(iid, &g_iid_agile))) {
        *o = t;
        InterlockedIncrement(&d->refs);
        return S_OK;
    }
    *o = 0;
    return E_NOINTERFACE;
}
static ULONG STDMETHODCALLTYPE d_add(IActivateAudioInterfaceCompletionHandler *t) {
    return (ULONG)InterlockedIncrement(&((Done *)t)->refs);
}
static ULONG STDMETHODCALLTYPE d_rel(IActivateAudioInterfaceCompletionHandler *t) {
    return (ULONG)InterlockedDecrement(&((Done *)t)->refs);
}
static HRESULT STDMETHODCALLTYPE d_done(IActivateAudioInterfaceCompletionHandler *t,
                                        IActivateAudioInterfaceAsyncOperation *op) {
    Done *d = (Done *)t;
    InterlockedIncrement(&d->calls);
    d->thread = GetCurrentThreadId();
    // D493 item 5: the completion's apartment (the page: the MTA).
    APTTYPE apt = (APTTYPE)-1;
    APTTYPEQUALIFIER q;
    d->apartment = OF(CoGetApartmentType)(&apt, &q) == S_OK ? (int)apt : -2;
    IUnknown *u = 0;
    d->get_hr = M(op, GetActivateResult, &d->result, &u);
    d->has_unknown = u != 0;
    if (u)
        M(u, Release);
    SetEvent(d->done);
    return S_OK;
}
static IActivateAudioInterfaceCompletionHandlerVtbl done_vt_ = {d_qi, d_add, d_rel, d_done};

typedef HRESULT(WINAPI *activate_fn)(LPCWSTR, REFIID, PROPVARIANT *, IActivateAudioInterfaceCompletionHandler *,
                                     IActivateAudioInterfaceAsyncOperation **);

/// AUDIOCLIENT_ACTIVATION_PARAMS (`<audioclientactivationparams.h>`, which
/// mingw-w64 lacks): the activation type, then the process-loopback union.
typedef struct {
    DWORD type, pid, mode;
} ActParams;

static Done d_;

/// One activation: the call, an early GetActivateResult (when `early`),
/// the completion, its thread, apartment and count, and the result.
static void async_case_p(activate_fn f, const char *n, const WCHAR *path, const GUID *iid, int agile, PROPVARIANT *pv,
                         int early) {
    Done *d = &d_;
    HANDLE ev = d->done ? d->done : CreateEventW(0, TRUE, FALSE, 0);
    fill(d, sizeof *d, 0);
    d->lpVtbl = &done_vt_;
    d->refs = 1;
    d->agile = agile;
    d->done = ev;
    ResetEvent(ev);
    IActivateAudioInterfaceAsyncOperation *op = PAT;
    HRESULT h = f(path, iid, pv, (IActivateAudioInterfaceCompletionHandler *)d, &op);
    if (early && live(op)) {
        // D493 item 4: right after the call (it may already be complete).
        HRESULT r = (HRESULT)0x12345678;
        IUnknown *u = PAT;
        HRESULT g = M(op, GetActivateResult, &r, &u);
        head(n, "early-get");
        hex((unsigned)g);
        out(r == (HRESULT)0x12345678 ? " result-untouched " : " result-set ");
        out(outrel(u));
        out(d->calls ? " after-completion\n" : " before-completion\n");
        if (live(u))
            M(u, Release);
    }
    hro(J(n, "call"), h, op);
    DWORD w = WaitForSingleObject(d->done, 3000);
    head(n, "completed");
    out(w == WAIT_OBJECT_0 ? "yes" : "no");
    if (w == WAIT_OBJECT_0) {
        out(d->thread == GetCurrentThreadId() ? " same-thread" : " other-thread");
        out(" get=");
        hex((unsigned)d->get_hr);
        out(" result=");
        hex((unsigned)d->result);
        out(d->has_unknown ? " interface" : " no-interface");
        out(" apt=");
        hex((unsigned)d->apartment);
    }
    out("\n");
    if (early && live(op)) {
        qi(J(n, "op-qi-agile"), op, &g_iid_agile);
        qi(J(n, "op-qi-marshal"), op, &g_iid_marshal);
    }
    if (live(op))
        M(op, Release);
    Sleep(w == WAIT_OBJECT_0 ? 300 : 0);
    obs(n, "completions", d->calls);
    obs(n, "handler-refs-after", d->refs);
}

static void async_case(activate_fn f, const char *n, const WCHAR *path, const GUID *iid, int agile) {
    async_case_p(f, n, path, iid, agile, 0, 0);
}

static WCHAR *wupper(WCHAR *s) {
    for (WCHAR *p = s; *p; p++)
        if (*p >= 'a' && *p <= 'z')
            *p = (WCHAR)(*p - 32);
    return s;
}

/// ActivateAudioInterfaceAsync under __try: "<hresult> <op>" or "fault
/// <code>" (D507).
static void guarded_call(activate_fn f, const char *n, const WCHAR *path, const GUID *iid,
                         IActivateAudioInterfaceCompletionHandler *hd, IActivateAudioInterfaceAsyncOperation **op) {
    HRESULT h = 0;
    DWORD code = 0;
    __try {
        h = f(path, iid, 0, hd, op);
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        code = GetExceptionCode();
    }
    head(n, "");
    if (code) {
        out("fault ");
        hex(code);
        out("\n");
    } else if (op) {
        hex((unsigned)h);
        out(" ");
        out(outrel(*op));
        out("\n");
    } else {
        hex((unsigned)h);
        out("\n");
    }
}

/// GetActivateResult under __try: "<hresult> <interface>" or "fault
/// <code>" (D507).
static void guarded_get(IActivateAudioInterfaceAsyncOperation *op, const char *n, HRESULT *r, IUnknown **u) {
    HRESULT h = 0;
    DWORD code = 0;
    __try {
        h = M(op, GetActivateResult, r, u);
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        code = GetExceptionCode();
    }
    head(n, "");
    if (code) {
        out("fault ");
        hex(code);
    } else {
        hex((unsigned)h);
        if (u) {
            out(" ");
            out(outrel(*u));
        }
    }
    out("\n");
}

static void family_activate_async(void) {
    com_begin();
    activate_fn f = mmdev_ ? (activate_fn)(void *)GetProcAddress(mmdev_, "ActivateAudioInterfaceAsync") : 0;
    if (!f) {
        obs_s("async", "", "skipped missing");
        com_end();
        return;
    }
    static const WCHAR render_if[] = L"{E6327CAD-DCEC-4949-AE8A-991E976A79D2}";
    static const WCHAR render_if_lower[] = L"{e6327cad-dcec-4949-ae8a-991e976a79d2}";
    static const WCHAR render_if_nobraces[] = L"E6327CAD-DCEC-4949-AE8A-991E976A79D2";
    static const WCHAR capture_if[] = L"{2EEF81BE-33FA-4800-9670-1CD474972C3F}";
    static const WCHAR render_class[] = L"#{e6327cad-dcec-4949-ae8a-991e976a79d2}";
    static const WCHAR capture_class[] = L"#{2eef81be-33fa-4800-9670-1cd474972c3f}";
    async_case_p(f, "async-render-default", render_if, &g_iid_client, 1, 0, 1);
    async_case(f, "async-render-default-lower", render_if_lower, &g_iid_client, 1);
    async_case(f, "async-render-default-nobraces", render_if_nobraces, &g_iid_client, 1);
    async_case(f, "async-render-default-client3", render_if, &g_iid_client3, 1);
    async_case(f, "async-render-default-sessmgr", render_if, &g_iid_sessmgr, 1);
    async_case(f, "async-render-default-epvol", render_if, &g_iid_epvol, 1);
    async_case(f, "async-render-default-not-agile", render_if, &g_iid_client, 0);
    async_case(f, "async-capture-default", capture_if, &g_iid_client, 1);
    async_case(f, "async-bogus", L"bogus", &g_iid_client, 1);
    // D493 item 6: the process-loopback virtual device, with and without
    // its parameters (this process, include its tree); the client is
    // released unstarted.
    static ActParams ap;
    PROPVARIANT pv;
    fill(&pv, sizeof pv, 0);
    async_case(f, "async-process-loopback-noparams", L"VAD\\Process_Loopback", &g_iid_client, 1);
    ap.type = 1;
    ap.pid = GetCurrentProcessId();
    ap.mode = 0;
    pv.vt = VT_BLOB;
    pv.blob.cbSize = sizeof ap;
    pv.blob.pBlobData = (BYTE *)&ap;
    async_case_p(f, "async-process-loopback", L"VAD\\Process_Loopback", &g_iid_client, 1, &pv, 0);
    // D493 item 8: the activation parameters on the render default.
    async_case_p(f, "async-params-loopback", render_if, &g_iid_client, 1, &pv, 0);
    ap.type = 0;
    async_case_p(f, "async-params-default", render_if, &g_iid_client, 1, &pv, 0);
    pv.blob.cbSize = 8;
    async_case_p(f, "async-params-badsize", render_if, &g_iid_client, 1, &pv, 0);
    fill(&pv, sizeof pv, 0);
    async_case_p(f, "async-params-empty", render_if, &g_iid_client, 1, &pv, 0);
    // The device interface path built from the default endpoint's ID, the
    // form MediaDevice::GetDefaultAudioRenderId gives
    // ("\\?\SWD#MMDEVAPI#<endpoint id>#{e6327cad-...}").
    if (render_) {
        WCHAR *id = 0;
        if (M(render_, GetId, &id) == S_OK && id) {
            static WCHAR path[400];
            WCHAR *p = wput(path, L"\\\\?\\SWD#MMDEVAPI#");
            p = wput(p, id);
            p = wput(p, render_class);
            async_case(f, "async-render-swd-path", path, &g_iid_client, 1);
            async_case(f, "async-render-swd-upper", wupper(path), &g_iid_client, 1);
            p = wput(path, L"\\\\?\\SWD#MMDEVAPI#");
            p = wput(p, id);
            p = wput(p, capture_class);
            async_case(f, "async-render-swd-wrong-class", path, &g_iid_client, 1);
            p = wput(path, id);
            async_case(f, "async-render-endpoint-id", path, &g_iid_client, 1);
            CoTaskMemFree(id);
        }
    }
    if (capture_) {
        WCHAR *id = 0;
        if (M(capture_, GetId, &id) == S_OK && id) {
            static WCHAR path[400];
            WCHAR *p = wput(path, L"\\\\?\\SWD#MMDEVAPI#");
            p = wput(p, id);
            p = wput(p, capture_class);
            async_case(f, "async-capture-swd-path", path, &g_iid_client, 1);
            CoTaskMemFree(id);
        }
    } else {
        obs_s("async-capture-swd-path", "", "skipped no-default-capture");
    }
    // D493 item 2: the call's own answers for NULL pointers. Each call that
    // may fault runs under __try (D507).
    Done *d = &d_;
    d->refs = 1;
    d->calls = 0;
    IActivateAudioInterfaceCompletionHandler *hd = (IActivateAudioInterfaceCompletionHandler *)d;
    IActivateAudioInterfaceAsyncOperation *op = PAT;
    hro("async-null-handler", f(render_if, &g_iid_client, 0, 0, &op), op);
    if (live(op))
        M(op, Release);
    op = PAT;
    hro("async-null-path", f(0, &g_iid_client, 0, hd, &op), op);
    if (live(op))
        M(op, Release);
    guarded_call(f, "async-null-operation", render_if, &g_iid_client, hd, 0);
    op = PAT;
    guarded_call(f, "async-null-iid", render_if, 0, hd, &op);
    if (live(op))
        M(op, Release);
    Sleep(300);
    obs("async-null", "completions", d->calls);
    obs("async-null", "handler-refs-after", d->refs);
    // GetActivateResult with a NULL pointer on a completed operation.
    HANDLE ev = d->done ? d->done : CreateEventW(0, TRUE, FALSE, 0);
    fill(d, sizeof *d, 0);
    d->lpVtbl = &done_vt_;
    d->refs = 1;
    d->agile = 1;
    d->done = ev;
    ResetEvent(ev);
    op = PAT;
    if (f(render_if, &g_iid_client, 0, hd, &op) == S_OK && live(op)) {
        WaitForSingleObject(d->done, 3000);
        HRESULT r = (HRESULT)0x12345678;
        IUnknown *u = PAT;
        guarded_get(op, "async-getresult-null-result", 0, &u);
        if (live(u))
            M(u, Release);
        guarded_get(op, "async-getresult-null-interface", &r, 0);
        head("async-getresult-null-interface", "result");
        out(r == (HRESULT)0x12345678 ? "untouched\n" : "set\n");
        M(op, Release);
    } else {
        obs_s("async-getresult-null", "", "skipped no-operation");
    }
    com_end();
}

// ------------------------------------------------------------ undocumented exports

static void family_undocumented(void) {
    static const char *names[] = {"MMDeviceGetDeviceEnumerator",        "MMDeviceCreateRegistryPropertyStore",
                                  "GetClassFromEndpointId",             "GetEndpointIdFromDeviceInterfaceId",
                                  "GetEndpointGuidFromEndpointId",      "GetSessionIdFromEndpointId",
                                  "GetNeverSetAsDefaultProperty",       "DllGetClassObject",
                                  "DllCanUnloadNow",                    "ActivateAudioInterfaceAsync"};
    // Presence only: their signatures are undocumented, so none is called.
    for (unsigned i = 0; i < N(names); i++)
        obs_s("has-export", names[i], has_export(mmdev_, names[i]) ? "yes" : "no");
}

// ------------------------------------------------------------ entry

void entry(void) {
    QueryPerformanceFrequency(&qf_);
    ole32_ = LoadLibraryW(L"ole32.dll");
    advapi_ = LoadLibraryW(L"advapi32.dll");
    SetLastError(0);
    mmdev_ = LoadLibraryW(L"mmdevapi.dll");
    obs("load-mmdevapi", "", mmdev_ ? 0 : (long long)GetLastError());
    if (fam("dlls", family_dlls) && fam("undocumented", family_undocumented) && fam("registry", family_registry) &&
        fam("enumerator", family_enumerator) && fam("device", family_device) &&
        fam("properties", family_properties) && fam("endpoints", family_endpoints) &&
        fam("client", family_client) && fam("formats", family_formats) &&
        fam("initialize", family_initialize) && fam("render", family_render) && fam("clock", family_clock) &&
        fam("capture", family_capture) && fam("sessions", family_sessions) &&
        fam("sessions2", family_sessions2) && fam("notify", family_notify) &&
        fam("activate-async", family_activate_async) && fam("loopback-state", family_loopback_state) &&
        fam("refused-state", family_refused_state) && fam("fixture-replay", family_fixture_replay))
        out("observe done\n");
    ExitProcess(0);
}
