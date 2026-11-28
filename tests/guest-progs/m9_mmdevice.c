// level: kernel32-only
// cflags: -ffreestanding -fno-builtin -fms-extensions -fasynchronous-unwind-tables -Wno-c23-extensions -D_WIN32_WINNT=0x0A00
//
// M9 Task 32 slice 3 (D477, D479 to D482; slice 4's D483 for Activate):
// mmdevapi's device half through COM, self-checking (oracle = no: Wine's
// mmdevapi is not Windows', and the native probe m9_wasapi_probe has not
// run yet, D477 item 2). It checks only what Microsoft's documentation
// states and what D479 to D481 decided; the points those entries mark "to
// check" are left alone.
//
// Case m9_mmdevice runs it under the audio-loopback profile (D470, D476),
// inside the profile's own PipeWire instance, whose playback default is
// `minwine test sink` and whose capture default is `minwine test mic`. No
// sound is played or recorded.
//
// Families: create, enumerate, defaults, ids, getdevice, state, endpoint,
// properties, activate, unload, notify. Each prints "<family>: ok" or
// "FAIL <family> <detail>" (the first failure's detail), then
// "m9 mmdevice: pass|fail"; the exit code is the failures (at most 255).
// Names, IDs and pointers are compared, never printed. ole32 is loaded at
// run time and its functions found with GetProcAddress.
//
// D507 (native runs r1 46173802511 and r2 46174330441): the answers those
// runs settled are checked as Windows' (one enumerator per process, a mask
// of 0, a role out of range leaving the pointer untouched, GetDevice's
// malformed IDs, DllCanUnloadNow while only the enumerator lives).
//
// D512 (native run r3 46177838678 of this program, against r2's): Windows'
// DllCanUnloadNow answered differently for the same program state in r2
// and r3, so natively the unload family only observes it ("observe
// unload-<point> <hr>", again after a second at two points) and never
// fails; under minwine it checks D512's settled rule (S_OK unless an object
// other than the enumerator is alive: neither the worker nor a
// registration counts). Natively, with no endpoint of a flow, the checks
// that need one are skipped ("observe no-default-render",
// "observe no-default-capture") and the defaults want E_NOTFOUND with NULL
// written (D507), instead of failing.
//
// D516 (native run r4 46186161982, the first with an endpoint: VB-CABLE's):
// OpenPropertyStore gives the store for STGM_WRITE and STGM_READWRITE too;
// SetValue answers E_ACCESSDENIED and Commit S_OK; Activate with a NULL IID
// faults (checked under __try); IAudioMeterInformation and
// IAudioEndpointVolume activate on Windows but stay left out of minwine
// (D477 item 1), so natively they are observed ("observe activate-meter
// <hr>") instead of checked; DllCanUnloadNow counts the program's
// references to the enumerator (S_FALSE while it holds it), which the
// unload family now checks under minwine at the same points it observes
// natively.
//
// Native mode (D496 item 2, for the m9-inherit-windows workflow with
// audio=vbcable since D511, audio=scream before): without minwine's combase
// export `minwine_com_set_pump` the program prints "observe native yes", uses
// the default endpoints instead of the profile's named ones, prints every
// failed check as "differs <family> <what> got <x> want <y>", and skips what
// needs the audio-loopback harness. Under minwine nothing changes.

#include "k32.h"
#include <mmdeviceapi.h>
#include <propsys.h>

void *memset(void *dst, int v, size_t n) {
    volatile unsigned char *d = dst;
    for (size_t i = 0; i < n; i++)
        d[i] = (unsigned char)v;
    return dst;
}
void *memcpy(void *dst, const void *src, size_t n) {
    volatile unsigned char *d = dst;
    const volatile unsigned char *s = src;
    for (size_t i = 0; i < n; i++)
        d[i] = s[i];
    return dst;
}

// ------------------------------------------------------------ GUIDs and keys (Microsoft's headers' values)

#define G(n, a, b, c, d0, d1, d2, d3, d4, d5, d6, d7)                                                                 \
    static const GUID n = {a, b, c, {d0, d1, d2, d3, d4, d5, d6, d7}}
G(g_clsid_enum, 0xBCDE0395, 0xE52F, 0x467C, 0x8E, 0x3D, 0xC4, 0x57, 0x92, 0x91, 0x69, 0x2E);
G(g_iid_unknown, 0x00000000, 0x0000, 0x0000, 0xC0, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x46);
G(g_iid_marshal, 0x00000003, 0x0000, 0x0000, 0xC0, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x46);
G(g_iid_enum, 0xA95664D2, 0x9614, 0x4F35, 0xA7, 0x46, 0xDE, 0x8D, 0xB6, 0x36, 0x17, 0xE6);
G(g_iid_device, 0xD666063F, 0x1587, 0x4E43, 0x81, 0xF1, 0xB9, 0x48, 0xE8, 0x07, 0x36, 0x3F);
G(g_iid_endpoint, 0x1BE09788, 0x6894, 0x4089, 0x85, 0x86, 0x9A, 0x2A, 0x6C, 0x26, 0x5A, 0xC5);
G(g_iid_collection, 0x0BD7A1BE, 0x7A1A, 0x44DB, 0x83, 0x97, 0xCC, 0x53, 0x92, 0x38, 0x7B, 0x5E);
G(g_iid_notify, 0x7991EEC9, 0x7E89, 0x4D85, 0x83, 0x90, 0x6C, 0x70, 0x3C, 0xEC, 0x60, 0xC0);
G(g_iid_props, 0x886d8eeb, 0x8cf2, 0x4446, 0x8d, 0x02, 0xcd, 0xba, 0x1d, 0xbd, 0xcf, 0x99);
G(g_iid_client, 0x1CB9AD4C, 0xDBFA, 0x4c32, 0xB1, 0x78, 0xC2, 0xF5, 0x68, 0xA7, 0x03, 0xB2);
G(g_iid_sessmgr, 0xBFA971F1, 0x4D5E, 0x40BB, 0x93, 0x5E, 0x96, 0x70, 0x39, 0xBF, 0xBE, 0xE4);
G(g_iid_sessmgr2, 0x77AA99A0, 0x1BD6, 0x484F, 0x8B, 0xC7, 0x2C, 0x65, 0x4C, 0x9A, 0x9B, 0x6F);
G(g_iid_meter, 0xC02216F6, 0x8C67, 0x4B5B, 0x9D, 0x00, 0xD0, 0x08, 0xE7, 0x3E, 0x00, 0x64);
G(g_iid_epvol, 0x5CDF2C82, 0x841E, 0x4546, 0x97, 0x22, 0x0C, 0xF7, 0x40, 0x78, 0x22, 0x9A);
G(g_iid_random, 0x12345678, 0x1234, 0x5678, 0x9a, 0xbc, 0xde, 0xf0, 0x12, 0x34, 0x56, 0x78);
static const PROPERTYKEY k_friendly = {{0xa45c254e, 0xdf1c, 0x4efd, {0x80, 0x20, 0x67, 0xd1, 0x46, 0xa8, 0x50, 0xe0}}, 14};
static const PROPERTYKEY k_bogus = {{0x12345678, 0x1234, 0x5678, {1, 2, 3, 4, 5, 6, 7, 8}}, 99};

#define M(p, f, ...) ((p)->lpVtbl->f((p), ##__VA_ARGS__))
#define PAT ((void *)(ULONG_PTR)0xccccccccccccccccull)
#define E_NOTFOUND_ ((HRESULT)0x80070490)
#define E_ACCESSDENIED_ ((HRESULT)0x80070005)

// ------------------------------------------------------------ ole32 at run time

typedef HRESULT(WINAPI *co_init_fn)(void *, DWORD);
typedef void(WINAPI *co_uninit_fn)(void);
typedef HRESULT(WINAPI *co_create_fn)(REFCLSID, IUnknown *, DWORD, REFIID, void **);
typedef void(WINAPI *co_free_fn)(void *);
typedef HRESULT(WINAPI *pv_clear_fn)(PROPVARIANT *);
typedef HRESULT(WINAPI *unload_fn)(void);
static co_init_fn co_init;
static co_uninit_fn co_uninit;
static co_create_fn co_create;
static co_free_fn co_free;
static pv_clear_fn pv_clear;

// ------------------------------------------------------------ families

typedef struct {
    const char *name;
    volatile LONG failures, noted;
    char detail[160];
} Family;

static Family create_ = {"create"}, enumerate_ = {"enumerate"}, defaults_ = {"defaults"}, ids_ = {"ids"},
              getdevice_ = {"getdevice"}, state_ = {"state"}, endpoint_ = {"endpoint"},
              properties_ = {"properties"}, activate_ = {"activate"}, unload_ = {"unload"}, notify_ = {"notify"};
static Family *const families[] = {&create_, &enumerate_, &defaults_, &ids_,      &getdevice_, &state_,
                                   &endpoint_, &properties_, &activate_, &unload_, &notify_};

/// Running on Windows, not minwine: combase lacks minwine's private
/// `minwine_com_set_pump` (D496 item 2).
static int native_;
/// Natively, no endpoint of the flow the families need: they are skipped.
static const char *native_skip_;

static unsigned append(char *b, unsigned n, unsigned cap, const char *s) {
    while (*s && n + 1 < cap)
        b[n++] = *s++;
    b[n] = 0;
    return n;
}

static unsigned append_hex(char *b, unsigned n, unsigned cap, unsigned long long v) {
    static const char hx[] = "0123456789abcdef";
    n = append(b, n, cap, "0x");
    int started = 0;
    for (int s = 60; s >= 0; s -= 4) {
        unsigned d = (unsigned)(v >> s) & 15;
        if (d || started || s == 0) {
            started = 1;
            if (n + 1 < cap)
                b[n++] = hx[d];
        }
    }
    b[n] = 0;
    return n;
}

/// Record a failure; the first one's detail is printed. Values appear only
/// in FAIL lines, never in a passing run.
static int native_skipped(const Family *f) {
    (void)f;
    return 0;
}

static void fail(Family *f, const char *what, unsigned long long got, unsigned long long want) {
    InterlockedIncrement(&f->failures);
    if (native_) {
        // Natively every failure is evidence: one line each (D496 item 2).
        char line[200];
        unsigned k = append(line, 0, sizeof line, "differs ");
        k = append(line, k, sizeof line, f->name);
        k = append(line, k, sizeof line, " ");
        k = append(line, k, sizeof line, what);
        k = append(line, k, sizeof line, " got ");
        k = append_hex(line, k, sizeof line, got);
        k = append(line, k, sizeof line, " want ");
        k = append_hex(line, k, sizeof line, want);
        append(line, k, sizeof line, "\n");
        out(line);
    }
    if (InterlockedExchange(&f->noted, 1))
        return;
    unsigned n = append(f->detail, 0, sizeof f->detail, what);
    n = append(f->detail, n, sizeof f->detail, " got ");
    n = append_hex(f->detail, n, sizeof f->detail, got);
    n = append(f->detail, n, sizeof f->detail, " want ");
    append_hex(f->detail, n, sizeof f->detail, want);
}

/// HRESULTs, states, counts and flags: 32-bit values (an HRESULT constant
/// is a signed LONG, so both sides are cut to 32 bits).
static void is(Family *f, const char *what, unsigned long long got, unsigned long long want) {
    if ((unsigned)got != (unsigned)want)
        fail(f, what, (unsigned)got, (unsigned)want);
}

static void yes(Family *f, const char *what, int cond) {
    if (!cond)
        fail(f, what, 0, 1);
}

static int live(const void *p) {
    return p && p != PAT;
}

static ULONG rel(void *p) {
    IUnknown *u = p;
    return live(u) ? M(u, Release) : 0;
}

static int weq(const WCHAR *a, const WCHAR *b) {
    if (!a || !b)
        return 0;
    unsigned i = 0;
    for (; a[i] && a[i] == b[i]; i++)
        ;
    return a[i] == b[i];
}

static int weq_ascii(const WCHAR *a, const char *b) {
    if (!a)
        return 0;
    unsigned i = 0;
    for (; a[i] && b[i] && a[i] == (WCHAR)(unsigned char)b[i]; i++)
        ;
    return a[i] == 0 && b[i] == 0;
}

static unsigned wlen_(const WCHAR *s) {
    unsigned n = 0;
    while (s && s[n])
        n++;
    return n;
}

static int geq(const void *a, const void *b, unsigned n) {
    const unsigned char *x = a, *y = b;
    for (unsigned i = 0; i < n; i++)
        if (x[i] != y[i])
            return 0;
    return 1;
}

// ------------------------------------------------------------ helpers

static IMMDeviceEnumerator *mkenum(void) {
    IMMDeviceEnumerator *e = PAT;
    HRESULT h = co_create(&g_clsid_enum, 0, CLSCTX_INPROC_SERVER, &g_iid_enum, (void **)&e);
    return h == S_OK && live(e) ? e : 0;
}

/// The device's FriendlyName (a CoTaskMem string the caller frees with
/// PropVariantClear through `v`), or NULL.
static const WCHAR *friendly(IMMDevice *d, PROPVARIANT *v) {
    memset(v, 0, sizeof *v);
    IPropertyStore *s = 0;
    if (M(d, OpenPropertyStore, STGM_READ, &s) != S_OK || !s)
        return 0;
    HRESULT h = M(s, GetValue, &k_friendly, v);
    M(s, Release);
    return h == S_OK && v->vt == VT_LPWSTR ? v->pwszVal : 0;
}

/// The active endpoint of `flow` named `name` (a new reference), or NULL.
/// Natively the default of `flow` stands for it (D496 item 2).
static IMMDevice *by_name(IMMDeviceEnumerator *e, EDataFlow flow, const char *name) {
    if (native_) {
        IMMDevice *d = 0;
        return M(e, GetDefaultAudioEndpoint, flow, eConsole, &d) == S_OK ? d : 0;
    }
    IMMDeviceCollection *c = 0;
    if (M(e, EnumAudioEndpoints, flow, DEVICE_STATE_ACTIVE, &c) != S_OK || !c)
        return 0;
    UINT n = 0;
    M(c, GetCount, &n);
    IMMDevice *found = 0;
    for (UINT i = 0; i < n && !found; i++) {
        IMMDevice *d = 0;
        if (M(c, Item, i, &d) != S_OK || !d)
            continue;
        PROPVARIANT v;
        if (weq_ascii(friendly(d, &v), name))
            found = d;
        else
            M(d, Release);
        pv_clear(&v);
    }
    M(c, Release);
    return found;
}

/// The device's ID (CoTaskMem; free with co_free), or NULL.
static WCHAR *id_of(IMMDevice *d) {
    WCHAR *id = PAT;
    HRESULT h = M(d, GetId, &id);
    return h == S_OK && live(id) ? id : 0;
}

// ------------------------------------------------------------ create

typedef struct {
    DWORD coinit;
    HRESULT init, create;
    int marshal, wrong_iid, same;
} CreateRun;

static DWORD WINAPI create_thread(void *arg) {
    CreateRun *r = arg;
    r->init = co_init(0, r->coinit);
    IMMDeviceEnumerator *e = PAT;
    r->create = co_create(&g_clsid_enum, 0, CLSCTX_INPROC_SERVER, &g_iid_enum, (void **)&e);
    if (r->create == S_OK && live(e)) {
        IUnknown *m = PAT;
        r->marshal = M(e, QueryInterface, &g_iid_marshal, (void **)&m) == S_OK && live(m);
        rel(m);
        // One enumerator per process (D507: r1 and r2 `cocreate-*-second same`).
        IMMDeviceEnumerator *e2 = PAT;
        HRESULT h2 = co_create(&g_clsid_enum, 0, CLSCTX_INPROC_SERVER, &g_iid_enum, (void **)&e2);
        r->same = h2 == S_OK && e2 == e;
        rel(e2);
        M(e, Release);
    }
    IUnknown *w = PAT;
    r->wrong_iid = co_create(&g_clsid_enum, 0, CLSCTX_INPROC_SERVER, &g_iid_device, (void **)&w) == E_NOINTERFACE;
    rel(w);
    if (SUCCEEDED(r->init))
        co_uninit();
    return 0;
}

static void family_create(void) {
    Family *f = &create_;
    static const DWORD modes[] = {COINIT_APARTMENTTHREADED, COINIT_MULTITHREADED};
    for (unsigned i = 0; i < 2; i++) {
        CreateRun r = {modes[i], E_FAIL, E_FAIL, 0, 0, 0};
        HANDLE t = CreateThread(0, 0, create_thread, &r, 0, 0);
        yes(f, "thread", t != 0);
        if (!t)
            continue;
        WaitForSingleObject(t, 20000);
        CloseHandle(t);
        is(f, i ? "mta init" : "sta init", (unsigned)r.init, S_OK);
        is(f, i ? "mta create" : "sta create", (unsigned)r.create, S_OK);
        yes(f, "IMarshal through the free-threaded marshaler (D479)", r.marshal);
        yes(f, "CoCreateInstance for IMMDevice is E_NOINTERFACE", r.wrong_iid);
        yes(f, "the same enumerator twice (D507)", r.same);
    }
}

// ------------------------------------------------------------ the families on one MTA thread

static IMMDeviceEnumerator *enum_;
static IMMDevice *sink_, *mic_;

/// Natively: is there a render, a capture default? (Always under minwine.)
static int has_render_ = 1, has_capture_ = 1;

static void family_enumerate(void) {
    Family *f = &enumerate_;
    // Natively the defaults stand for the named endpoints (D496 item 2);
    // with none of a flow, its checks are skipped (D512).
    if (has_render_)
        yes(f, "sink found by FriendlyName", sink_ != 0);
    if (has_capture_)
        yes(f, "mic found by FriendlyName", mic_ != 0);
    UINT counts[3] = {0, 0, 0};
    for (int fl = 0; fl < 3; fl++) {
        IMMDeviceCollection *c = PAT;
        HRESULT h = M(enum_, EnumAudioEndpoints, (EDataFlow)fl, DEVICE_STATE_ACTIVE, &c);
        is(f, "enumerate active", (unsigned)h, S_OK);
        if (h != S_OK || !live(c))
            continue;
        UINT n = 12345;
        is(f, "GetCount", (unsigned)M(c, GetCount, &n), S_OK);
        counts[fl] = n;
        IMMDevice *d = PAT;
        is(f, "Item past the end", (unsigned)M(c, Item, n, &d), E_INVALIDARG);
        yes(f, "Item past the end writes NULL", d == 0);
        is(f, "Item NULL out", (unsigned)M(c, Item, 0, 0), E_POINTER);
        is(f, "GetCount NULL", (unsigned)M(c, GetCount, 0), E_POINTER);
        IUnknown *u = PAT;
        is(f, "collection QI IMMDeviceCollection", (unsigned)M(c, QueryInterface, &g_iid_collection, (void **)&u),
           S_OK);
        rel(u);
        M(c, Release);
    }
    if (has_render_)
        yes(f, "a playback endpoint", counts[0] >= 1);
    if (has_capture_)
        yes(f, "a capture endpoint", counts[1] >= 1);
    is(f, "eAll is both", counts[2], counts[0] + counts[1]);
    IMMDeviceCollection *c = PAT;
    is(f, "a mask bit above 0xF", (unsigned)M(enum_, EnumAudioEndpoints, eRender, 0x10, &c), E_INVALIDARG);
    yes(f, "a refused enumeration writes NULL", c == 0);
    c = PAT;
    is(f, "a mask of 0 (D507)", (unsigned)M(enum_, EnumAudioEndpoints, eAll, 0, &c), E_INVALIDARG);
    yes(f, "a mask of 0 writes NULL", c == 0);
    c = PAT;
    is(f, "flow 3", (unsigned)M(enum_, EnumAudioEndpoints, (EDataFlow)3, DEVICE_STATE_ACTIVE, &c), E_INVALIDARG);
    rel(c);
    is(f, "NULL out", (unsigned)M(enum_, EnumAudioEndpoints, eRender, DEVICE_STATE_ACTIVE, 0), E_POINTER);
    // Every state: at least the active ones.
    c = 0;
    if (M(enum_, EnumAudioEndpoints, eAll, DEVICE_STATEMASK_ALL, &c) == S_OK && c) {
        UINT n = 0;
        M(c, GetCount, &n);
        yes(f, "every state includes the active", n >= counts[2]);
        M(c, Release);
    } else {
        fail(f, "enumerate every state", 0, 1);
    }
}

static void family_defaults(void) {
    Family *f = &defaults_;
    WCHAR *want[2] = {sink_ ? id_of(sink_) : 0, mic_ ? id_of(mic_) : 0};
    for (int fl = 0; fl < 2; fl++)
        for (int role = 0; role < 3; role++) {
            IMMDevice *d = PAT;
            HRESULT h = M(enum_, GetDefaultAudioEndpoint, (EDataFlow)fl, (ERole)role, &d);
            if (!(fl ? has_capture_ : has_render_)) {
                // No endpoint of the flow natively: E_NOTFOUND, NULL
                // written (D507: r1 and r2 `default-*`; D512).
                is(f, fl ? "no capture default" : "no playback default", (unsigned)h, E_NOTFOUND_);
                yes(f, "no default writes NULL", d == 0);
                rel(d);
                continue;
            }
            is(f, fl ? "capture default" : "playback default", (unsigned)h, S_OK);
            if (h == S_OK && live(d)) {
                WCHAR *id = id_of(d);
                yes(f, fl ? "the mic answers every role" : "the sink answers every role", weq(id, want[fl]));
                co_free(id);
                M(d, Release);
            }
        }
    IMMDevice *d = PAT;
    is(f, "eAll", (unsigned)M(enum_, GetDefaultAudioEndpoint, eAll, eConsole, &d), E_INVALIDARG);
    yes(f, "a refusal writes NULL", d == 0);
    d = PAT;
    is(f, "role 3", (unsigned)M(enum_, GetDefaultAudioEndpoint, eRender, (ERole)3, &d), E_INVALIDARG);
    yes(f, "role 3 leaves the pointer untouched (D507)", d == PAT);
    rel(d);
    is(f, "NULL out", (unsigned)M(enum_, GetDefaultAudioEndpoint, eRender, eConsole, 0), E_POINTER);
    co_free(want[0]);
    co_free(want[1]);
}

/// D480 item 1's shape: the prefix of `flow`, 55 units, lower-case hex.
static int id_shape(const WCHAR *id, int capture) {
    static const char *pre[2] = {"{0.0.0.00000000}.{", "{0.0.1.00000000}.{"};
    if (wlen_(id) != 55)
        return 0;
    for (unsigned i = 0; pre[capture][i]; i++)
        if (id[i] != (WCHAR)pre[capture][i])
            return 0;
    for (unsigned i = 18; i < 54; i++) {
        WCHAR c = id[i];
        int ok = (c >= '0' && c <= '9') || (c >= 'a' && c <= 'f') || (c == '-' && (i == 26 || i == 31 || i == 36 || i == 41));
        if (!ok)
            return 0;
    }
    return id[54] == '}';
}

static void family_ids(void) {
    Family *f = &ids_;
    IMMDevice *devs[2] = {sink_, mic_};
    for (int k = 0; k < 2; k++) {
        if (!devs[k])
            continue;
        WCHAR *id = id_of(devs[k]);
        yes(f, k ? "mic id shape (D480)" : "sink id shape (D480)", id_shape(id, k));
        // A second enumeration finds the same ID (stable within the process).
        IMMDevice *again = by_name(enum_, k ? eCapture : eRender, k ? "minwine test mic" : "minwine test sink");
        WCHAR *id2 = again ? id_of(again) : 0;
        yes(f, "the same id from a second enumeration", weq(id, id2));
        yes(f, "a fresh CoTaskMem string each call", id && id2 && id != id2);
        co_free(id);
        co_free(id2);
        rel(again);
        is(f, "GetId NULL", (unsigned)M(devs[k], GetId, 0), E_POINTER);
    }
    if (sink_ && mic_) {
        WCHAR *a = id_of(sink_), *b = id_of(mic_);
        yes(f, "sink and mic ids differ", a && b && !weq(a, b));
        co_free(a);
        co_free(b);
    }
}

static void family_getdevice(void) {
    Family *f = &getdevice_;
    if (sink_) {
        WCHAR *id = id_of(sink_);
        IMMDevice *d = PAT;
        is(f, "by its own id", (unsigned)M(enum_, GetDevice, id, &d), S_OK);
        if (live(d)) {
            WCHAR *id2 = id_of(d);
            yes(f, "the same id back", weq(id, id2));
            co_free(id2);
            M(d, Release);
        }
        // The same ID with one hex digit of the GUID changed names no endpoint.
        if (id) {
            id[20] = id[20] == '0' ? '1' : '0';
            d = PAT;
            is(f, "an unknown endpoint", (unsigned)M(enum_, GetDevice, id, &d), E_NOTFOUND_);
            yes(f, "an unknown endpoint writes NULL", d == 0);
        }
        co_free(id);
    }
    IMMDevice *d = PAT;
    // D507: a malformed ID is E_INVALIDARG (r1 and r2 `getdevice-bogus`).
    is(f, "a bad id", (unsigned)M(enum_, GetDevice, L"bogus", &d), E_INVALIDARG);
    yes(f, "a bad id writes NULL", d == 0);
    d = PAT;
    is(f, "an empty id", (unsigned)M(enum_, GetDevice, L"", &d), E_INVALIDARG);
    rel(d);
    d = PAT;
    is(f, "a well-formed id of no endpoint",
       (unsigned)M(enum_, GetDevice, L"{0.0.0.00000000}.{00000000-0000-0000-0000-000000000000}", &d), E_NOTFOUND_);
    yes(f, "an id of no endpoint writes NULL", d == 0);
    d = PAT;
    is(f, "a NULL id", (unsigned)M(enum_, GetDevice, 0, &d), E_POINTER);
    rel(d);
    is(f, "NULL out", (unsigned)M(enum_, GetDevice, L"bogus", 0), E_POINTER);
}

static void family_state(void) {
    Family *f = &state_;
    IMMDevice *devs[2] = {sink_, mic_};
    for (int k = 0; k < 2; k++) {
        if (!devs[k])
            continue;
        DWORD st = 0xcccccccc;
        is(f, "GetState", (unsigned)M(devs[k], GetState, &st), S_OK);
        is(f, "active", st, DEVICE_STATE_ACTIVE);
        is(f, "GetState NULL", (unsigned)M(devs[k], GetState, 0), E_POINTER);
    }
}

static void family_endpoint(void) {
    Family *f = &endpoint_;
    IMMDevice *devs[2] = {sink_, mic_};
    for (int k = 0; k < 2; k++) {
        if (!devs[k])
            continue;
        IMMEndpoint *ep = PAT;
        is(f, "QI IMMEndpoint", (unsigned)M(devs[k], QueryInterface, &g_iid_endpoint, (void **)&ep), S_OK);
        if (!live(ep))
            continue;
        EDataFlow fl = (EDataFlow)77;
        is(f, "GetDataFlow", (unsigned)M(ep, GetDataFlow, &fl), S_OK);
        is(f, "the flow", (unsigned)fl, k ? eCapture : eRender);
        is(f, "GetDataFlow NULL", (unsigned)M(ep, GetDataFlow, 0), E_POINTER);
        IUnknown *u1 = 0, *u2 = 0;
        M(ep, QueryInterface, &g_iid_unknown, (void **)&u1);
        M(devs[k], QueryInterface, &g_iid_unknown, (void **)&u2);
        yes(f, "one IUnknown for both interfaces", u1 && u1 == u2);
        rel(u1);
        rel(u2);
        IUnknown *x = PAT;
        is(f, "QI another interface", (unsigned)M(ep, QueryInterface, &g_iid_random, (void **)&x), E_NOINTERFACE);
        yes(f, "a refused QI writes NULL", x == 0);
        M(ep, Release);
    }
}

static void family_properties(void) {
    Family *f = &properties_;
    IMMDevice *devs[2] = {sink_, mic_};
    static const char *names[2] = {"minwine test sink", "minwine test mic"};
    for (int k = 0; k < 2; k++) {
        if (!devs[k])
            continue;
        IPropertyStore *s = PAT;
        is(f, "OpenPropertyStore read", (unsigned)M(devs[k], OpenPropertyStore, STGM_READ, &s), S_OK);
        if (!live(s))
            continue;
        IPropertyStore *bad = PAT;
        is(f, "an invalid access mode", (unsigned)M(devs[k], OpenPropertyStore, 0xff, &bad), E_INVALIDARG);
        yes(f, "an invalid access mode writes NULL", bad == 0);
        is(f, "OpenPropertyStore NULL", (unsigned)M(devs[k], OpenPropertyStore, STGM_READ, 0), E_POINTER);
        // D516: the write modes give the store too (r4 `props-*-open-write`).
        for (DWORD mode = STGM_WRITE; mode <= STGM_READWRITE; mode++) {
            IPropertyStore *w = PAT;
            is(f, "OpenPropertyStore write or read/write (D516)", (unsigned)M(devs[k], OpenPropertyStore, mode, &w),
               S_OK);
            yes(f, "a store for a write mode", live(w));
            rel(w);
        }
        DWORD n = 0;
        is(f, "GetCount", (unsigned)M(s, GetCount, &n), S_OK);
        yes(f, "at least one property", n >= 1);
        int seen = 0;
        for (DWORD i = 0; i < n; i++) {
            PROPERTYKEY key;
            memset(&key, 0, sizeof key);
            if (M(s, GetAt, i, &key) == S_OK && geq(&key, &k_friendly, sizeof key))
                seen = 1;
        }
        yes(f, "GetAt lists PKEY_Device_FriendlyName", seen);
        PROPERTYKEY key;
        is(f, "GetAt past the end", (unsigned)M(s, GetAt, n, &key), E_INVALIDARG);
        PROPVARIANT v;
        memset(&v, 0xcc, sizeof v);
        is(f, "GetValue FriendlyName", (unsigned)M(s, GetValue, &k_friendly, &v), S_OK);
        is(f, "VT_LPWSTR", v.vt, VT_LPWSTR);
        yes(f, "the name", v.vt == VT_LPWSTR && (native_ || weq_ascii(v.pwszVal, names[k])));
        is(f, "PropVariantClear frees it", (unsigned)pv_clear(&v), S_OK);
        is(f, "cleared to VT_EMPTY", v.vt, VT_EMPTY);
        memset(&v, 0xcc, sizeof v);
        is(f, "an unknown key", (unsigned)M(s, GetValue, &k_bogus, &v), S_OK);
        is(f, "an unknown key is VT_EMPTY", v.vt, VT_EMPTY);
        PROPVARIANT w;
        memset(&w, 0, sizeof w);
        w.vt = VT_UI4;
        is(f, "SetValue on the read-only store (D516)", (unsigned)M(s, SetValue, &k_bogus, &w), E_ACCESSDENIED_);
        is(f, "Commit on the read-only store (D516)", (unsigned)M(s, Commit), S_OK);
        IUnknown *u = PAT;
        is(f, "store QI IPropertyStore", (unsigned)M(s, QueryInterface, &g_iid_props, (void **)&u), S_OK);
        rel(u);
        M(s, Release);
    }
}

/// Activate with a NULL IID, under __try: the exception code, 0 when none
/// (D516: Windows faults, r4 `family-exception-device 0xc0000005`).
static DWORD null_iid_fault(IMMDevice *d) {
    DWORD code = 0;
    IUnknown *u = PAT;
    __try {
        M(d, Activate, 0, CLSCTX_ALL, 0, (void **)&u);
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        code = GetExceptionCode();
    }
    return code;
}

/// A left-out interface (D477 item 1): E_NOINTERFACE with NULL under
/// minwine; natively observed, since Windows activates it (D516, r4
/// `render-activate-meter 0x0 set`, `-epvol`).
static void left_out(Family *f, const char *what, const char *point, const GUID *iid) {
    IUnknown *u = PAT;
    HRESULT h = M(sink_, Activate, iid, CLSCTX_ALL, 0, (void **)&u);
    if (native_) {
        char line[80];
        unsigned k = append(line, 0, sizeof line, "observe activate-");
        k = append(line, k, sizeof line, point);
        k = append(line, k, sizeof line, " ");
        k = append_hex(line, k, sizeof line, (unsigned)h);
        append(line, k, sizeof line, "\n");
        out(line);
    } else {
        is(f, what, (unsigned)h, E_NOINTERFACE);
        yes(f, "a refused Activate writes NULL", u == 0);
    }
    rel(u);
}

static void family_activate(void) {
    Family *f = &activate_;
    if (!sink_)
        return;
    IUnknown *u = PAT;
    // IAudioClient is slice 4's (D483 item 1); m9_wasapi checks it.
    is(f, "IAudioClient (D483)", (unsigned)M(sink_, Activate, &g_iid_client, CLSCTX_ALL, 0, (void **)&u), S_OK);
    yes(f, "a client", live(u));
    rel(u);
    u = PAT;
    // The session managers since slice 5 (D489 item 8); m9_wasapi_session
    // checks them.
    is(f, "IAudioSessionManager (D489)", (unsigned)M(sink_, Activate, &g_iid_sessmgr, CLSCTX_ALL, 0, (void **)&u),
       S_OK);
    yes(f, "a session manager", live(u));
    rel(u);
    u = PAT;
    is(f, "IAudioSessionManager2 (D489)",
       (unsigned)M(sink_, Activate, &g_iid_sessmgr2, CLSCTX_ALL, 0, (void **)&u), S_OK);
    yes(f, "a session manager 2", live(u));
    rel(u);
    left_out(f, "IAudioMeterInformation is left out (D477)", "meter", &g_iid_meter);
    left_out(f, "IAudioEndpointVolume is left out (D477)", "epvol", &g_iid_epvol);
    u = PAT;
    is(f, "an unknown interface", (unsigned)M(sink_, Activate, &g_iid_random, CLSCTX_ALL, 0, (void **)&u),
       E_NOINTERFACE);
    rel(u);
    is(f, "NULL out", (unsigned)M(sink_, Activate, &g_iid_client, CLSCTX_ALL, 0, 0), E_POINTER);
    is(f, "a NULL IID faults (D516)", null_iid_fault(sink_), EXCEPTION_ACCESS_VIOLATION);
}

// ------------------------------------------------------------ notify

typedef struct {
    IMMNotificationClientVtbl *lpVtbl;
    volatile LONG refs;
} Note;

static HRESULT STDMETHODCALLTYPE n_qi(IMMNotificationClient *t, REFIID iid, void **o) {
    if (geq(iid, &g_iid_unknown, 16) || geq(iid, &g_iid_notify, 16)) {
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
static HRESULT STDMETHODCALLTYPE n_state(IMMNotificationClient *t, LPCWSTR id, DWORD st) {
    (void)t, (void)id, (void)st;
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
static HRESULT STDMETHODCALLTYPE n_default(IMMNotificationClient *t, EDataFlow fl, ERole r, LPCWSTR id) {
    (void)t, (void)fl, (void)r, (void)id;
    return S_OK;
}
static HRESULT STDMETHODCALLTYPE n_prop(IMMNotificationClient *t, LPCWSTR id, const PROPERTYKEY k) {
    (void)t, (void)id, (void)k;
    return S_OK;
}
static IMMNotificationClientVtbl note_vt_ = {n_qi, n_add, n_rel, n_state, n_added, n_removed, n_default, n_prop};

static void check_unload(const char *point, const char *what, HRESULT want, int again);

static void family_notify(void) {
    Family *f = &notify_;
    static Note a = {&note_vt_, 1}, b = {&note_vt_, 1};
    IMMNotificationClient *na = (IMMNotificationClient *)&a, *nb = (IMMNotificationClient *)&b;
    is(f, "Register NULL", (unsigned)M(enum_, RegisterEndpointNotificationCallback, 0), E_POINTER);
    is(f, "Unregister NULL", (unsigned)M(enum_, UnregisterEndpointNotificationCallback, 0), E_POINTER);
    is(f, "Unregister one never registered", (unsigned)M(enum_, UnregisterEndpointNotificationCallback, nb),
       E_NOTFOUND_);
    is(f, "Register", (unsigned)M(enum_, RegisterEndpointNotificationCallback, na), S_OK);
    is(f, "no AddRef at Register", (unsigned)a.refs, 1);
    // The program holds the enumerator here: S_FALSE (D516; whether the
    // registration itself counts is to check, D512 does not count it).
    check_unload("registered", "S_FALSE while the enumerator is held (D516)", S_FALSE, 0);
    is(f, "Unregister", (unsigned)M(enum_, UnregisterEndpointNotificationCallback, na), S_OK);
    is(f, "no Release at Unregister", (unsigned)a.refs, 1);
    is(f, "Unregister again", (unsigned)M(enum_, UnregisterEndpointNotificationCallback, na), E_NOTFOUND_);
    is(f, "Register again", (unsigned)M(enum_, RegisterEndpointNotificationCallback, na), S_OK);
    is(f, "Unregister again after Register", (unsigned)M(enum_, UnregisterEndpointNotificationCallback, na), S_OK);
    is(f, "the reference count never moved", (unsigned)a.refs, 1);
}

// ------------------------------------------------------------ unload

static unload_fn can_unload(void) {
    HMODULE m = GetModuleHandleA("mmdevapi.dll");
    return m ? (unload_fn)(void *)GetProcAddress(m, "DllCanUnloadNow") : 0;
}

/// DllCanUnloadNow at `point`: natively an observation only, since Windows'
/// answer for one state differs between runs (D512), again after a second
/// when `again`; under minwine the check `what` against `want`.
static void check_unload(const char *point, const char *what, HRESULT want, int again) {
    Family *f = &unload_;
    unload_fn fn = can_unload();
    yes(f, "mmdevapi.dll loaded with DllCanUnloadNow", fn != 0);
    if (!fn)
        return;
    HRESULT h = fn();
    if (!native_) {
        is(f, what, (unsigned)h, (unsigned)want);
        return;
    }
    char line[120];
    unsigned k = append(line, 0, sizeof line, "observe unload-");
    k = append(line, k, sizeof line, point);
    k = append(line, k, sizeof line, " ");
    k = append_hex(line, k, sizeof line, (unsigned)h);
    append(line, k, sizeof line, "\n");
    out(line);
    if (again) {
        Sleep(1000);
        k = append(line, 0, sizeof line, "observe unload-");
        k = append(line, k, sizeof line, point);
        k = append(line, k, sizeof line, "-after-1s ");
        k = append_hex(line, k, sizeof line, (unsigned)fn());
        append(line, k, sizeof line, "\n");
        out(line);
    }
}

static DWORD WINAPI mta_families(void *arg) {
    (void)arg;
    HRESULT h = co_init(0, COINIT_MULTITHREADED);
    is(&create_, "families' MTA", (unsigned)h, S_OK);
    enum_ = mkenum();
    yes(&create_, "an enumerator", enum_ != 0);
    if (!enum_)
        return 0;
    // D516: S_FALSE while the program holds the enumerator (natively run r3
    // and run r4, twice, right after this CoCreateInstance; run r2's S_OK
    // after two GetDefaultAudioEndpoint calls stays unexplained).
    check_unload("only-enumerator", "S_FALSE while the program holds the enumerator (D516)", S_FALSE, 1);
    sink_ = by_name(enum_, eRender, "minwine test sink");
    mic_ = by_name(enum_, eCapture, "minwine test mic");
    if (native_) {
        has_render_ = sink_ != 0;
        has_capture_ = mic_ != 0;
        if (!has_render_)
            out("observe no-default-render\n");
        if (!has_capture_)
            out("observe no-default-capture\n");
    }
    // Devices alive: minwine's S_FALSE (D479; Windows' answer is to check).
    if (sink_ || mic_)
        check_unload("devices", "S_FALSE while devices live (D479)", S_FALSE, 0);
    family_enumerate();
    family_defaults();
    family_ids();
    family_getdevice();
    family_state();
    family_endpoint();
    family_properties();
    family_activate();
    rel(sink_);
    rel(mic_);
    M(enum_, Release);
    sink_ = mic_ = 0;
    // Everything released and no worker yet: the DLL may unload (S_OK in
    // r2 and r3).
    check_unload("nothing-alive", "S_OK with nothing alive", S_OK, 0);
    enum_ = mkenum();
    if (enum_) {
        family_notify();
        M(enum_, Release);
        // The worker started at the first registration, every client
        // unregistered: S_FALSE in r2, S_OK in r3; minwine's S_OK (D512).
        check_unload("after-notify", "S_OK once the worker started and nothing is registered (D512)", S_OK, 1);
    }
    co_uninit();
    return 0;
}

void entry(void) {
    HMODULE combase = LoadLibraryA("combase.dll");
    native_ = !(combase && GetProcAddress(combase, "minwine_com_set_pump"));
    if (native_)
        out("observe native yes\n");
    HMODULE ole = LoadLibraryA("ole32.dll");
    co_init = (co_init_fn)(void *)GetProcAddress(ole, "CoInitializeEx");
    co_uninit = (co_uninit_fn)(void *)GetProcAddress(ole, "CoUninitialize");
    co_create = (co_create_fn)(void *)GetProcAddress(ole, "CoCreateInstance");
    co_free = (co_free_fn)(void *)GetProcAddress(ole, "CoTaskMemFree");
    pv_clear = (pv_clear_fn)(void *)GetProcAddress(ole, "PropVariantClear");
    if (!co_init || !co_uninit || !co_create || !co_free || !pv_clear) {
        out("FAIL create ole32 functions missing\nm9 mmdevice: fail\n");
        ExitProcess(1);
    }
    family_create();
    HANDLE t = CreateThread(0, 0, mta_families, 0, 0, 0);
    if (t) {
        WaitForSingleObject(t, 40000);
        CloseHandle(t);
    } else {
        fail(&create_, "families' thread", 0, 1);
    }
    unsigned total = 0;
    for (unsigned i = 0; i < sizeof families / sizeof families[0]; i++) {
        Family *f = families[i];
        total += (unsigned)f->failures;
        if (f->failures) {
            out("FAIL ");
            out(f->name);
            out(" ");
            out(f->detail);
            out("\n");
        } else if (native_skip_ || native_skipped(f)) {
            out(f->name);
            out(native_skip_ ? native_skip_ : ": skipped native (needs the audio-loopback harness)\n");
        } else {
            out(f->name);
            out(": ok\n");
        }
    }
    out(total ? "m9 mmdevice: fail\n" : "m9 mmdevice: pass\n");
    ExitProcess(total > 255 ? 255 : total);
}
