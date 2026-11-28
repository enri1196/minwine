// level: kernel32-only
// cflags: -ffreestanding -fno-builtin -fms-extensions -fasynchronous-unwind-tables -Wno-c23-extensions -D_WIN32_WINNT=0x0A00
//
// M9 Task 32 slice 6 (D493, D494; the fixture's rules are D496):
// ActivateAudioInterfaceAsync and the following clients it makes from the
// default device interfaces, self-checking (oracle = no: Wine's mmdevapi is
// not Windows', and the native probe m9_wasapi_probe has not run yet, D477
// item 2). It checks what Microsoft's pages state and what D493 and D494
// decided; points those entries mark "to check" are minwine's decisions,
// never Windows' observed behaviour.
//
// Case m9_wasapi_activate runs it under the audio-loopback profile (D470,
// D476), inside the profile's own PipeWire instance, whose render default
// is `minwine test sink`. The harness adds `minwine hotplug sink` and makes
// it the default (audio-hotplug, audio-default, D491, D495), removes it,
// and makes the test sink the default again. A following client plays tone
// A (left 880 Hz at 0.5) on the test sink, tone B (left 660 Hz at 0.5)
// while the hotplug sink is the default, and tone C (right 1320 Hz at 0.25)
// once the test sink is the default again; xtask records the test sink's
// monitor and finds A and C, and no left-channel sample outside A, so B
// went with the default.
//
// Families: complete, call, paths, interfaces, params, capture, follow.
// Each prints "<family>: ok" or "FAIL <family> <detail>" (the first
// failure's detail), then "m9 wasapi activate: pass|fail"; the exit code is
// the failures (at most 255). Names, pointers, times and counts are
// compared, never printed. ole32 and mmdevapi are loaded at run time.
//
// D507 (native runs r1 46173802511 and r2 46174330441 of m9_wasapi_probe):
// the answers those runs settled are checked as Windows' (the NULL
// arguments' E_INVALIDARG and the NULL IID's access violation, a handler
// that is not agile, an early GetActivateResult, the refused paths'
// ERROR_FILE_NOT_FOUND, the refused interfaces' E_INVALIDARG, and the
// device answered before the parameters).
//
// D516 (native run r4 46186161982, with VB-CABLE's endpoints): the
// activation parameters are not judged on a device path; only a blob that
// cannot be copied fails, at the call (D512).
//
// Native mode (D496 item 2, D507): without minwine's combase export
// `minwine_com_set_pump` the program runs on Windows. It prints
// "observe native yes", uses the default endpoints, prints every failed
// check as "differs <family> <what> got <x> want <y>", and skips the
// follow family, which needs the harness. With no render default it wants
// E_NOTFOUND wherever a device would be activated, skips what needs a
// client or an endpoint ID, and never makes the calls no run has observed
// on Windows (GetActivateResult with a NULL pointer, a NULL operation
// pointer), which may fault there (run r2 ended with an access violation in
// the complete family, D507).
//
// D512 (native run r3 46177838678 of this program and of m9_wasapi_probe):
// the operation's IUnknown is another pointer than the operation; a NULL
// operation pointer is E_POINTER; the NULL IID faults with the handler's
// reference held; GetActivateResult faults on a NULL pointer, the result
// untouched when the interface's is NULL; an unknown IID is E_NOINTERFACE
// before the device; a blob with a size and no data fails the call with
// STG_E_INVALIDPARAMETER. Each activation's call line names its case
// ("<case>: the call S_OK"). Natively, what r3 did not settle is printed as
// "observe" lines, never as a failure.

#include "k32.h"
#include <mmdeviceapi.h>
#include <audioclient.h>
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
G(g_iid_agile, 0x94ea2b94, 0xe9cc, 0x49e0, 0xc0, 0xff, 0xee, 0x64, 0xca, 0x8f, 0x5b, 0x90);
G(g_iid_enum, 0xA95664D2, 0x9614, 0x4F35, 0xA7, 0x46, 0xDE, 0x8D, 0xB6, 0x36, 0x17, 0xE6);
G(g_iid_client, 0x1CB9AD4C, 0xDBFA, 0x4c32, 0xB1, 0x78, 0xC2, 0xF5, 0x68, 0xA7, 0x03, 0xB2);
G(g_iid_client2, 0x726778CD, 0xF60A, 0x4EDA, 0x82, 0xDE, 0xE4, 0x76, 0x10, 0xCD, 0x78, 0xAA);
G(g_iid_client3, 0x7ED4EE07, 0x8E67, 0x4CD4, 0x8C, 0x1A, 0x2B, 0x7A, 0x59, 0x87, 0xAD, 0x42);
G(g_iid_render, 0xF294ACFC, 0x3146, 0x4483, 0xA7, 0xBF, 0xAD, 0xDC, 0xA7, 0xC2, 0x60, 0xE2);
G(g_iid_capture, 0xC8ADBD64, 0xE71E, 0x48A0, 0xA4, 0xDE, 0x18, 0x5C, 0x39, 0x5C, 0xD3, 0x17);
G(g_iid_clock, 0xCD63314F, 0x3FBA, 0x4A1B, 0x81, 0x2C, 0xEF, 0x96, 0x35, 0x87, 0x28, 0xE7);
G(g_iid_sessmgr, 0xBFA971F1, 0x4D5E, 0x40BB, 0x93, 0x5E, 0x96, 0x70, 0x39, 0xBF, 0xBE, 0xE4);
G(g_iid_epvol, 0x5CDF2C82, 0x841E, 0x4546, 0x97, 0x22, 0x0C, 0xF7, 0x40, 0x78, 0x22, 0x9A);
G(g_iid_random, 0x12345678, 0x1234, 0x5678, 0x9a, 0xbc, 0xde, 0xf0, 0x12, 0x34, 0x56, 0x78);
G(g_iid_operation, 0x72A22D78, 0xCDE4, 0x431D, 0xB8, 0xCC, 0x84, 0x3A, 0x71, 0x19, 0x9B, 0x6D);
G(g_iid_handler, 0x41D949AB, 0x9862, 0x444A, 0x80, 0xF6, 0xC2, 0x61, 0x33, 0x4D, 0xA5, 0xEB);
G(g_sub_float, 0x00000003, 0x0000, 0x0010, 0x80, 0x00, 0x00, 0xaa, 0x00, 0x38, 0x9b, 0x71);
static const PROPERTYKEY k_friendly = {{0xa45c254e, 0xdf1c, 0x4efd, {0x80, 0x20, 0x67, 0xd1, 0x46, 0xa8, 0x50, 0xe0}}, 14};

#define M(p, f, ...) ((p)->lpVtbl->f((p), ##__VA_ARGS__))
#define PAT ((void *)(ULONG_PTR)0xccccccccccccccccull)
#define SF_EVENT 0x00040000u
#define E_ILLEGAL_CALL_ ((HRESULT)0x8000000E)
#define E_NOTFOUND_ ((HRESULT)0x80070490)
#define E_FILE_NOT_FOUND_ ((HRESULT)0x80070002)
#define E_INVALIDATED_ ((HRESULT)0x88890004)
#define APT_MTA 1
#define VT_BLOB_ 65
#define VT_I4_ 3
#define STG_E_INVALIDPARAMETER_ ((HRESULT)0x80030057)

// The device interface paths (D493 item 6).
static const WCHAR render_if[] = L"{E6327CAD-DCEC-4949-AE8A-991E976A79D2}";
static const WCHAR render_if_lower[] = L"{e6327cad-dcec-4949-ae8a-991e976a79d2}";
static const WCHAR render_if_nobraces[] = L"E6327CAD-DCEC-4949-AE8A-991E976A79D2";
static const WCHAR capture_if[] = L"{2EEF81BE-33FA-4800-9670-1CD474972C3F}";
static const WCHAR loopback_path[] = L"VAD\\Process_Loopback";

// ------------------------------------------------------------ ole32 and mmdevapi at run time

typedef HRESULT(WINAPI *co_init_fn)(void *, DWORD);
typedef void(WINAPI *co_uninit_fn)(void);
typedef HRESULT(WINAPI *co_create_fn)(REFCLSID, IUnknown *, DWORD, REFIID, void **);
typedef void(WINAPI *co_free_fn)(void *);
typedef HRESULT(WINAPI *pv_clear_fn)(PROPVARIANT *);
typedef HRESULT(WINAPI *apt_fn)(APTTYPE *, APTTYPEQUALIFIER *);
typedef HRESULT(WINAPI *activate_fn)(LPCWSTR, REFIID, PROPVARIANT *, IActivateAudioInterfaceCompletionHandler *,
                                     IActivateAudioInterfaceAsyncOperation **);
static co_init_fn co_init;
static co_uninit_fn co_uninit;
static co_create_fn co_create;
static co_free_fn co_free;
static pv_clear_fn pv_clear;
static apt_fn co_apt;
static activate_fn activate_async;

/// Running on Windows, not minwine (D496 item 2).
static int native_;

// ------------------------------------------------------------ families

typedef struct {
    const char *name;
    volatile LONG failures, noted, skipped;
    char detail[160];
} Family;

static Family complete_ = {"complete"}, call_ = {"call"}, paths_ = {"paths"}, interfaces_ = {"interfaces"},
              params_ = {"params"}, capture_ = {"capture"}, follow_ = {"follow"};
static Family *const families[] = {&complete_, &call_, &paths_, &interfaces_, &params_, &capture_, &follow_};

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

/// Record a failure; the first one's detail is printed at the end.
/// Natively every failure is printed as it happens (D496 item 2).
static void fail(Family *f, const char *what, unsigned long long got, unsigned long long want) {
    InterlockedIncrement(&f->failures);
    if (native_) {
        char line[200];
        unsigned n = append(line, 0, sizeof line, "differs ");
        n = append(line, n, sizeof line, f->name);
        n = append(line, n, sizeof line, " ");
        n = append(line, n, sizeof line, what);
        n = append(line, n, sizeof line, " got ");
        n = append_hex(line, n, sizeof line, got);
        n = append(line, n, sizeof line, " want ");
        n = append_hex(line, n, sizeof line, want);
        append(line, n, sizeof line, "\n");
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

static int geq(const GUID *a, const GUID *b) {
    const unsigned char *x = (const unsigned char *)a, *y = (const unsigned char *)b;
    for (unsigned i = 0; i < 16; i++)
        if (x[i] != y[i])
            return 0;
    return 1;
}

static int weq_ascii(const WCHAR *a, const char *b) {
    if (!a)
        return 0;
    unsigned i = 0;
    for (; a[i] && b[i] && a[i] == (WCHAR)(unsigned char)b[i]; i++)
        ;
    return a[i] == 0 && b[i] == 0;
}

static WCHAR *wput(WCHAR *d, const WCHAR *s) {
    while (*s)
        *d++ = *s++;
    *d = 0;
    return d;
}

// ------------------------------------------------------------ the completion handler

typedef struct {
    IActivateAudioInterfaceCompletionHandlerVtbl *lpVtbl;
    volatile LONG refs, calls;
    int not_agile;
    HANDLE done;
    DWORD thread;
    APTTYPE apt;
    HRESULT get_hr, result;
    IUnknown *iface;
} Done;

static HRESULT STDMETHODCALLTYPE d_qi(IActivateAudioInterfaceCompletionHandler *t, REFIID iid, void **o) {
    // Agile by declaration, as the handler's page asks (an object of the
    // program's, never marshaled), unless the call family's check of a
    // handler that is not agile asks otherwise (D507).
    if (geq(iid, &g_iid_unknown) || geq(iid, &g_iid_handler) ||
        (!((Done *)t)->not_agile && geq(iid, &g_iid_agile))) {
        *o = t;
        InterlockedIncrement(&((Done *)t)->refs);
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
    APTTYPEQUALIFIER q;
    d->apt = (APTTYPE)-1;
    if (co_apt)
        co_apt(&d->apt, &q);
    IUnknown *u = 0;
    d->get_hr = M(op, GetActivateResult, &d->result, &u);
    d->iface = u;
    SetEvent(d->done);
    return S_OK;
}
static IActivateAudioInterfaceCompletionHandlerVtbl done_vt_ = {d_qi, d_add, d_rel, d_done};

static Done done_;

static void done_reset(void) {
    if (!done_.done)
        done_.done = CreateEventW(0, TRUE, FALSE, 0);
    ResetEvent(done_.done);
    done_.lpVtbl = &done_vt_;
    done_.refs = 1;
    done_.calls = 0;
    done_.not_agile = 0;
    done_.thread = 0;
    done_.apt = (APTTYPE)-1;
    done_.get_hr = done_.result = (HRESULT)0x12345678;
    done_.iface = 0;
}

/// The handler's references back to the program's one within 1 s: the
/// operation holds one until it is freed (D493 item 4).
static int handler_released(void) {
    for (int i = 0; i < 100 && done_.refs != 1; i++)
        Sleep(10);
    return done_.refs == 1;
}

/// One activation: the call, its one completion, the result `want`, and
/// the interface iff it succeeded. The interface into `keep` (or released).
static void run(Family *f, const char *what, const WCHAR *path, const GUID *iid, PROPVARIANT *params, HRESULT want,
                IUnknown **keep) {
    done_reset();
    IActivateAudioInterfaceAsyncOperation *op = PAT;
    HRESULT h = activate_async(path, iid, params, (IActivateAudioInterfaceCompletionHandler *)&done_, &op);
    // Named by its case (D512: r3's one `params the call S_OK` line did not
    // say which case it was).
    char call[120];
    append(call, append(call, 0, sizeof call, what), sizeof call, ": the call S_OK");
    is(f, call, (unsigned)h, S_OK);
    if (h != S_OK || !live(op))
        return;
    yes(f, "one completion within 3 s", WaitForSingleObject(done_.done, 3000) == WAIT_OBJECT_0);
    is(f, "GetActivateResult in the handler", (unsigned)done_.get_hr, S_OK);
    is(f, what, (unsigned)done_.result, (unsigned)want);
    yes(f, "an interface exactly when the activation succeeded", (done_.iface != 0) == SUCCEEDED(want));
    M(op, Release);
    yes(f, "the operation released the handler", handler_released());
    is(f, "one completion", (unsigned)done_.calls, 1);
    if (keep && done_.iface)
        *keep = done_.iface;
    else
        rel(done_.iface);
}

// ------------------------------------------------------------ endpoints

static IMMDeviceEnumerator *enum_;
static IMMDevice *sink_;
/// Natively: is there a capture default? (Always assumed under minwine.)
static int has_capture_ = 1;

/// The result `h` of a render activation, or E_NOTFOUND natively with no
/// render default (D507: Windows answers the device before the
/// parameters).
static HRESULT dev(HRESULT h) {
    return native_ && !sink_ ? E_NOTFOUND_ : h;
}

static const WCHAR *friendly(IMMDevice *d, PROPVARIANT *v) {
    memset(v, 0, sizeof *v);
    IPropertyStore *s = 0;
    if (M(d, OpenPropertyStore, STGM_READ, &s) != S_OK || !s)
        return 0;
    HRESULT h = M(s, GetValue, &k_friendly, v);
    M(s, Release);
    return h == S_OK && v->vt == VT_LPWSTR ? v->pwszVal : 0;
}

/// Is the render default now the endpoint called `name`?
static int default_is(const char *name) {
    IMMDevice *d = 0;
    if (M(enum_, GetDefaultAudioEndpoint, eRender, eConsole, &d) != S_OK || !d)
        return 0;
    PROPVARIANT v;
    int r = weq_ascii(friendly(d, &v), name);
    pv_clear(&v);
    M(d, Release);
    return r;
}

/// The render endpoint the families use: `minwine test sink` under
/// minwine, the render default natively (D496 item 2).
static IMMDevice *find_sink(void) {
    if (native_) {
        IMMDevice *d = 0;
        return M(enum_, GetDefaultAudioEndpoint, eRender, eConsole, &d) == S_OK ? d : 0;
    }
    IMMDevice *found = 0;
    IMMDeviceCollection *col = 0;
    if (M(enum_, EnumAudioEndpoints, eRender, DEVICE_STATE_ACTIVE, &col) == S_OK && col) {
        UINT n = 0;
        M(col, GetCount, &n);
        for (UINT i = 0; i < n && !found; i++) {
            IMMDevice *d = 0;
            if (M(col, Item, i, &d) != S_OK || !d)
                continue;
            PROPVARIANT v;
            if (weq_ascii(friendly(d, &v), "minwine test sink"))
                found = d;
            else
                M(d, Release);
            pv_clear(&v);
        }
        M(col, Release);
    }
    return found;
}

// ------------------------------------------------------------ complete

/// The exception code of GetActivateResult(`r`, `i`), 0 when it returns
/// (D512: Windows faults on a NULL pointer, run r3).
static DWORD get_fault(IActivateAudioInterfaceAsyncOperation *op, HRESULT *r, IUnknown **i) {
    DWORD code = 0;
    __try {
        M(op, GetActivateResult, r, i);
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        code = GetExceptionCode();
    }
    return code;
}


static IAudioClient *following_;

static void family_complete(void) {
    Family *f = &complete_;
    HRESULT want = dev(S_OK);
    done_reset();
    IActivateAudioInterfaceAsyncOperation *op = PAT;
    HRESULT h = activate_async(render_if, &g_iid_client, 0, (IActivateAudioInterfaceCompletionHandler *)&done_, &op);
    // Right after the call: either not complete yet, with the interface
    // NULL and the result untouched (D507: r1 and r2
    // `async-render-default-early-get`), or already complete.
    HRESULT r = (HRESULT)0x12345678;
    IUnknown *u = PAT;
    HRESULT early = live(op) ? M(op, GetActivateResult, &r, &u) : E_FAIL;
    is(f, "the call S_OK", (unsigned)h, S_OK);
    yes(f, "an operation", live(op));
    if (!live(op))
        return;
    if (early == E_ILLEGAL_CALL_) {
        yes(f, "an early GetActivateResult writes NULL and leaves the result (D507)",
            r == (HRESULT)0x12345678 && u == 0);
    } else {
        is(f, "an early GetActivateResult is E_ILLEGAL_METHOD_CALL or S_OK", (unsigned)early, S_OK);
        if (early == S_OK)
            rel(u);
    }
    yes(f, "the completion within 3 s", WaitForSingleObject(done_.done, 3000) == WAIT_OBJECT_0);
    yes(f, "the handler on another thread", done_.thread != 0 && done_.thread != GetCurrentThreadId());
    is(f, "the handler in the MTA", (unsigned)done_.apt, APT_MTA);
    is(f, "GetActivateResult in the handler", (unsigned)done_.get_hr, S_OK);
    is(f, "the activation's result", (unsigned)done_.result, (unsigned)want);
    yes(f, "an interface in the handler exactly on success", (done_.iface != 0) == SUCCEEDED(want));
    yes(f, "the operation holds the handler", done_.refs >= 2);
    IUnknown *a = PAT, *b = PAT;
    r = E_FAIL;
    is(f, "GetActivateResult after", (unsigned)M(op, GetActivateResult, &r, &a), S_OK);
    is(f, "the result after", (unsigned)r, (unsigned)want);
    is(f, "GetActivateResult again", (unsigned)M(op, GetActivateResult, &r, &b), S_OK);
    if (SUCCEEDED(want))
        yes(f, "the same object each time", live(a) && a == b && a == done_.iface);
    else
        yes(f, "no interface after a failed activation", a == 0 && b == 0);
    rel(a);
    rel(b);
    // D512: NULL pointers fault (run r3 `async-getresult-null-result`,
    // `-null-interface`), the result untouched when the interface's is NULL.
    a = PAT;
    is(f, "GetActivateResult(NULL, p) faults (D512)", get_fault(op, 0, &a), EXCEPTION_ACCESS_VIOLATION);
    if (native_) {
        out(a == PAT ? "observe complete-getresult-null-result-interface untouched\n"
                     : "observe complete-getresult-null-result-interface set\n");
    } else {
        // minwine writes the interface first (D512).
        yes(f, "the interface written before the NULL result", a != PAT);
    }
    if (live(a))
        rel(a);
    r = (HRESULT)0x12345678;
    is(f, "GetActivateResult(p, NULL) faults (D512)", get_fault(op, &r, 0), EXCEPTION_ACCESS_VIOLATION);
    yes(f, "the result untouched after the NULL interface's fault (D512)", r == (HRESULT)0x12345678);
    IUnknown *q = 0;
    is(f, "QI IUnknown", (unsigned)M(op, QueryInterface, &g_iid_unknown, (void **)&q), S_OK);
    // D512: Windows' IUnknown is another pointer than the operation (r3).
    yes(f, "IUnknown is another pointer than the operation (D512)", live(q) && (void *)q != (void *)op);
    IUnknown *m = 0, *q2 = 0;
    if (M(op, QueryInterface, &g_iid_marshal, (void **)&m) == S_OK && m) {
        is(f, "QI IUnknown through IMarshal", (unsigned)M(m, QueryInterface, &g_iid_unknown, (void **)&q2), S_OK);
        yes(f, "one IUnknown through either interface", q2 == q);
        rel(q2);
        rel(m);
    }
    rel(q);
    q = 0;
    is(f, "QI the operation's IID", (unsigned)M(op, QueryInterface, &g_iid_operation, (void **)&q), S_OK);
    rel(q);
    q = 0;
    is(f, "QI IMarshal (agile, D493 item 4)", (unsigned)M(op, QueryInterface, &g_iid_marshal, (void **)&q), S_OK);
    rel(q);
    q = PAT;
    is(f, "QI IAgileObject (r1 and r2: E_NOINTERFACE)", (unsigned)M(op, QueryInterface, &g_iid_agile, (void **)&q),
       E_NOINTERFACE);
    yes(f, "NULL with E_NOINTERFACE for IAgileObject", q == 0);
    q = PAT;
    is(f, "QI another IID", (unsigned)M(op, QueryInterface, &g_iid_random, (void **)&q), E_NOINTERFACE);
    yes(f, "NULL with E_NOINTERFACE", q == 0);
    Sleep(300);
    is(f, "exactly one completion", (unsigned)done_.calls, 1);
    ULONG last = M(op, Release);
    if (!native_)
        is(f, "the operation's last Release", last, 0);
    yes(f, "the handler released with the operation", handler_released());
    // The client is the program's now: the handler's reference.
    IAudioClient *c = 0;
    if (done_.iface) {
        is(f, "QI IAudioClient on the result", (unsigned)M(done_.iface, QueryInterface, &g_iid_client, (void **)&c),
           S_OK);
        M(done_.iface, Release);
    }
    following_ = c;
    if (SUCCEEDED(want))
        yes(f, "a following client", c != 0);
}

// ------------------------------------------------------------ call

/// The handler's references after the call at `point`: under minwine the
/// check against `want` (D512); natively an observation, since r3 settled
/// only that one of the NULL path and the NULL IID keeps one ("observe
/// call-handler-refs-<point> <n>"). The count is put back to the program's
/// one either way (the handler is static and never freed).
static void refs_after(Family *f, const char *point, LONG want) {
    char line[100];
    unsigned k = append(line, 0, sizeof line, "the handler's references after ");
    append(line, k, sizeof line, point);
    if (native_) {
        k = append(line, 0, sizeof line, "observe call-handler-refs-");
        k = append(line, k, sizeof line, point);
        k = append(line, k, sizeof line, " ");
        k = append_hex(line, k, sizeof line, (unsigned)done_.refs);
        append(line, k, sizeof line, "\n");
        out(line);
    } else {
        is(f, line, (unsigned)done_.refs, (unsigned)want);
    }
    done_.refs = 1;
}

/// Does ActivateAudioInterfaceAsync fault on a NULL IID? (D507: it does on
/// Windows, r1 and r2 `family-exception-activate-async 0xc0000005` at
/// `async-null-iid`, and minwine reads the IID the same way.)
static DWORD null_iid_fault(IActivateAudioInterfaceCompletionHandler *hd, IActivateAudioInterfaceAsyncOperation **op) {
    DWORD code = 0;
    __try {
        activate_async(render_if, 0, 0, hd, op);
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        code = GetExceptionCode();
    }
    return code;
}

static void family_call(void) {
    Family *f = &call_;
    done_reset();
    IActivateAudioInterfaceCompletionHandler *hd = (IActivateAudioInterfaceCompletionHandler *)&done_;
    IActivateAudioInterfaceAsyncOperation *op = PAT;
    // D507: r1 and r2 `async-null-path`, `async-null-handler`.
    is(f, "a NULL path", (unsigned)activate_async(0, &g_iid_client, 0, hd, &op), E_INVALIDARG);
    yes(f, "no operation written for a NULL path", op == PAT);
    refs_after(f, "null-path", 1);
    op = PAT;
    is(f, "a NULL handler", (unsigned)activate_async(render_if, &g_iid_client, 0, 0, &op), E_INVALIDARG);
    yes(f, "no operation written for a NULL handler", op == PAT);
    // D512: r3 `async-null-operation 0x80004003`, no reference kept.
    is(f, "a NULL operation pointer (D512)", (unsigned)activate_async(render_if, &g_iid_client, 0, hd, 0), E_POINTER);
    refs_after(f, "null-operation", 1);
    op = PAT;
    is(f, "a NULL IID faults", null_iid_fault(hd, &op), EXCEPTION_ACCESS_VIOLATION);
    // D512: the fault leaves the handler's reference (r3
    // `async-null-handler-refs-after 2` after the NULL path, operation and
    // IID; r3's own call family got 2 after the NULL path, handler and IID
    // and a refused handler, which keeps none).
    refs_after(f, "null-iid", 2);
    // A handler that is not agile (D507: `async-render-default-not-agile`).
    done_.not_agile = 1;
    op = PAT;
    is(f, "a handler that is not agile", (unsigned)activate_async(render_if, &g_iid_client, 0, hd, &op),
       E_ILLEGAL_CALL_);
    yes(f, "no operation for a handler that is not agile", op == 0);
    done_.not_agile = 0;
    Sleep(300);
    is(f, "no completion after a refused call", (unsigned)done_.calls, 0);
    is(f, "the handler not kept", (unsigned)done_.refs, 1);
}

// ------------------------------------------------------------ paths

static WCHAR swd_[200], swd_upper_[200], swd_wrong_[200], bare_[100];

static WCHAR upper(WCHAR c) {
    return c >= 'a' && c <= 'z' ? (WCHAR)(c - 32) : c;
}

static void family_paths(void) {
    Family *f = &paths_;
    run(f, "the render GUID in lower case", render_if_lower, &g_iid_client, 0, dev(S_OK), 0);
    IUnknown *cap = 0;
    run(f, "the capture GUID", capture_if, &g_iid_client, 0, has_capture_ ? S_OK : E_NOTFOUND_, &cap);
    rel(cap);
    LPWSTR id = 0;
    if (native_ && !sink_) {
        // No endpoint ID to build a path from.
    } else if (sink_ && M(sink_, GetId, &id) == S_OK && id) {
        WCHAR *p = wput(swd_, L"\\\\?\\SWD#MMDEVAPI#");
        p = wput(p, id);
        wput(p, L"#{e6327cad-dcec-4949-ae8a-991e976a79d2}");
        for (unsigned i = 0; (swd_upper_[i] = upper(swd_[i])) != 0; i++)
            ;
        p = wput(swd_wrong_, L"\\\\?\\SWD#MMDEVAPI#");
        p = wput(p, id);
        wput(p, L"#{2eef81be-33fa-4800-9670-1cd474972c3f}");
        wput(bare_, id);
        co_free(id);
        IUnknown *fixed = 0;
        run(f, "the sink's SWD path", swd_, &g_iid_client, 0, S_OK, &fixed);
        if (fixed) {
            // A fixed client initialises on its endpoint (D483).
            IAudioClient *c = 0;
            WAVEFORMATEX *mix = 0;
            if (M(fixed, QueryInterface, &g_iid_client, (void **)&c) == S_OK && c) {
                is(f, "the fixed client's mix format", (unsigned)M(c, GetMixFormat, &mix), S_OK);
                if (mix)
                    is(f, "the fixed client's Initialize",
                       (unsigned)M(c, Initialize, AUDCLNT_SHAREMODE_SHARED, 0, 2000000, 0, mix, 0), S_OK);
                co_free(mix);
                M(c, Release);
            }
            M(fixed, Release);
        }
        run(f, "the SWD path in upper case", swd_upper_, &g_iid_client, 0, S_OK, 0);
        run(f, "the SWD path with the capture class", swd_wrong_, &g_iid_client, 0, E_FILE_NOT_FOUND_, 0);
        run(f, "a bare endpoint ID", bare_, &g_iid_client, 0, E_FILE_NOT_FOUND_, 0);
    } else {
        fail(f, "the sink's ID", 0, 1);
    }
    // D507: r1 and r2 `async-render-default-nobraces`, `async-bogus`.
    run(f, "the render GUID without braces", render_if_nobraces, &g_iid_client, 0, E_FILE_NOT_FOUND_, 0);
    run(f, "a bogus path", L"bogus", &g_iid_client, 0, E_FILE_NOT_FOUND_, 0);
    run(f, "an empty path", L"", &g_iid_client, 0, E_FILE_NOT_FOUND_, 0);
    run(f, "the process-loopback device", loopback_path, &g_iid_client, 0, E_INVALIDARG, 0);
}

// ------------------------------------------------------------ interfaces

static void family_interfaces(void) {
    Family *f = &interfaces_;
    const GUID *ids[2] = {&g_iid_client2, &g_iid_client3};
    for (int i = 0; i < 2; i++) {
        IUnknown *u = 0;
        run(f, i ? "IAudioClient3" : "IAudioClient2", render_if, ids[i], 0, dev(S_OK), &u);
        if (u) {
            IUnknown *a = 0, *b = 0;
            M(u, QueryInterface, &g_iid_unknown, (void **)&a);
            M(u, QueryInterface, &g_iid_client, (void **)&b);
            yes(f, "one object for the client interfaces", a && b);
            rel(a);
            rel(b);
            M(u, Release);
        }
    }
    // D507: r1 and r2 `async-render-default-sessmgr`, `-epvol` (before the device).
    run(f, "IAudioSessionManager", render_if, &g_iid_sessmgr, 0, E_INVALIDARG, 0);
    run(f, "IAudioEndpointVolume", render_if, &g_iid_epvol, 0, E_INVALIDARG, 0);
    // D512: r3's `m9_wasapi_activate`, before the device.
    run(f, "an unknown IID", render_if, &g_iid_random, 0, E_NOINTERFACE, 0);
}

// ------------------------------------------------------------ params

static struct {
    DWORD type, pid, mode;
} ap_;

static void family_params(void) {
    Family *f = &params_;
    // D507: the device is answered before the parameters (r1 and r2
    // `async-params-*`): with no render default every case is E_NOTFOUND.
    // D516: with a device every parameter is accepted on a device path (r4
    // `async-params-*` and this family's r4 lines: the process-loopback
    // type, an unknown type, a blob of 8 bytes and VT_I4 all activate).
    HRESULT taken = dev(S_OK);
    PROPVARIANT pv;
    memset(&pv, 0, sizeof pv);
    run(f, "VT_EMPTY", render_if, &g_iid_client, &pv, dev(S_OK), 0);
    pv.vt = VT_BLOB_;
    pv.blob.cbSize = 12;
    pv.blob.pBlobData = (BYTE *)&ap_;
    ap_.type = 0;
    run(f, "AUDIOCLIENT_ACTIVATION_TYPE_DEFAULT", render_if, &g_iid_client, &pv, dev(S_OK), 0);
    ap_.type = 1;
    ap_.pid = GetCurrentProcessId();
    run(f, "AUDIOCLIENT_ACTIVATION_TYPE_PROCESS_LOOPBACK", render_if, &g_iid_client, &pv, taken, 0);
    ap_.type = 7;
    run(f, "an unknown activation type", render_if, &g_iid_client, &pv, taken, 0);
    ap_.type = 0;
    pv.blob.cbSize = 8;
    run(f, "a blob of 8 bytes", render_if, &g_iid_client, &pv, taken, 0);
    // D512: the call itself refuses a blob it cannot copy (r3's one
    // `params the call S_OK got 0x80030057`).
    pv.blob.cbSize = 12;
    pv.blob.pBlobData = 0;
    done_reset();
    IActivateAudioInterfaceAsyncOperation *op = PAT;
    HRESULT h = activate_async(render_if, &g_iid_client, &pv, (IActivateAudioInterfaceCompletionHandler *)&done_, &op);
    is(f, "a blob without data: the call STG_E_INVALIDPARAMETER (D512)", (unsigned)h, STG_E_INVALIDPARAMETER_);
    if (h == S_OK && live(op)) {
        WaitForSingleObject(done_.done, 3000);
        M(op, Release);
    }
    Sleep(300);
    is(f, "a blob without data: no completion", (unsigned)done_.calls, 0);
    if (native_) {
        char line[80];
        unsigned k = append(line, 0, sizeof line, "observe params-blob-without-data-handler-refs ");
        k = append_hex(line, k, sizeof line, (unsigned)done_.refs);
        append(line, k, sizeof line, "\n");
        out(line);
    } else {
        is(f, "a blob without data: the handler not kept", (unsigned)done_.refs, 1);
    }
    memset(&pv, 0, sizeof pv);
    pv.vt = VT_I4_;
    pv.lVal = 1;
    run(f, "VT_I4", render_if, &g_iid_client, &pv, taken, 0);
    // The process-loopback device with its parameters: Windows activates a
    // client (r1 to r4 `async-process-loopback`); minwine leaves loopback
    // capture out (D477 item 1) and logs the restriction the case wants.
    memset(&pv, 0, sizeof pv);
    pv.vt = VT_BLOB_;
    pv.blob.cbSize = 12;
    pv.blob.pBlobData = (BYTE *)&ap_;
    ap_.type = 1;
    ap_.pid = GetCurrentProcessId();
    ap_.mode = 0;
    run(f, "the process-loopback device with its parameters", loopback_path, &g_iid_client, &pv,
        native_ ? S_OK : E_INVALIDARG, 0);
}

// ------------------------------------------------------------ capture

static void family_capture(void) {
    Family *f = &capture_;
    IUnknown *u = 0;
    done_reset();
    IActivateAudioInterfaceAsyncOperation *op = PAT;
    HRESULT h = activate_async(capture_if, &g_iid_client, 0, (IActivateAudioInterfaceCompletionHandler *)&done_, &op);
    is(f, "the call S_OK", (unsigned)h, S_OK);
    if (h != S_OK || !live(op))
        return;
    yes(f, "the completion within 3 s", WaitForSingleObject(done_.done, 3000) == WAIT_OBJECT_0);
    M(op, Release);
    if (native_ && done_.result == E_NOTFOUND_) {
        InterlockedExchange(&f->skipped, 1);
        return;
    }
    is(f, "the capture default activates", (unsigned)done_.result, S_OK);
    u = done_.iface;
    IAudioClient *c = 0;
    if (!u || M(u, QueryInterface, &g_iid_client, (void **)&c) != S_OK || !c) {
        fail(f, "a capture client", 0, 1);
        rel(u);
        return;
    }
    M(u, Release);
    WAVEFORMATEX *mix = 0;
    is(f, "GetMixFormat", (unsigned)M(c, GetMixFormat, &mix), S_OK);
    HANDLE ev = CreateEventW(0, FALSE, FALSE, 0);
    IAudioCaptureClient *cc = 0;
    if (mix) {
        is(f, "Initialize", (unsigned)M(c, Initialize, AUDCLNT_SHAREMODE_SHARED, SF_EVENT, 0, 0, mix, 0), S_OK);
        is(f, "SetEventHandle", (unsigned)M(c, SetEventHandle, ev), S_OK);
        is(f, "IAudioCaptureClient", (unsigned)M(c, GetService, &g_iid_capture, (void **)&cc), S_OK);
    }
    if (cc) {
        is(f, "Start", (unsigned)M(c, Start), S_OK);
        int got = 0;
        DWORD t0 = GetTickCount();
        while (!got && GetTickCount() - t0 < 2000) {
            if (WaitForSingleObject(ev, 2000) != WAIT_OBJECT_0)
                break;
            UINT32 n = 0;
            if (M(cc, GetNextPacketSize, &n) != S_OK || n == 0)
                continue;
            BYTE *p = 0;
            UINT32 frames = 0;
            DWORD flags = 0;
            if (M(cc, GetBuffer, &p, &frames, &flags, 0, 0) == S_OK) {
                got = frames != 0;
                M(cc, ReleaseBuffer, frames);
            }
        }
        yes(f, "a packet within 2 s", got);
        is(f, "Stop", (unsigned)M(c, Stop), S_OK);
        M(cc, Release);
    }
    co_free(mix);
    CloseHandle(ev);
    M(c, Release);
}

// ------------------------------------------------------------ follow (D494)

#define RATE 48000
#define TONE_FRAMES (RATE / 2)
static float tone_[2 * TONE_FRAMES];

#define PI 3.14159265358979323846

static double cosine(double x) {
    double term = 1, sum = 1;
    for (int k = 1; k < 20; k++) {
        term *= -x * x / ((2 * k - 1) * (2 * k));
        sum += term;
    }
    return sum;
}
static double sine(double x) {
    double term = x, sum = x;
    for (int k = 1; k < 20; k++) {
        term *= -x * x / ((2 * k) * (2 * k + 1));
        sum += term;
    }
    return sum;
}

/// 500 ms of `hz` at `peak` on channel `ch`, the other channel silent.
static void make_tone(int ch, double hz, double peak) {
    double w = 2 * PI * hz / RATE, cw = cosine(w), sw = sine(w), x = 1, y = 0;
    for (int i = 0; i < TONE_FRAMES; i++) {
        tone_[2 * i + ch] = (float)(peak * y);
        tone_[2 * i + 1 - ch] = 0;
        double nx = x * cw - y * sw, ny = y * cw + x * sw;
        x = nx, y = ny;
    }
}

typedef struct {
    IAudioClient *c;
    IAudioRenderClient *rc;
    IAudioClock *k;
    HANDLE ev;
    UINT32 cap;
    unsigned long long prev;
} Player;

static Player pl_;

/// The stream's padding; every call during the moves must succeed (D494
/// item 2), and the clock never goes back.
static UINT32 padding(Family *f) {
    UINT32 pad = 0;
    HRESULT h = M(pl_.c, GetCurrentPadding, &pad);
    is(f, "GetCurrentPadding (never invalidated)", (unsigned)h, S_OK);
    unsigned long long pos = 0;
    if (M(pl_.k, GetPosition, &pos, 0) == S_OK) {
        yes(f, "the position never decreases", pos >= pl_.prev);
        pl_.prev = pos;
    }
    return h == S_OK ? pad : 0;
}

/// Write the tone through the events, then wait until the padding drained.
static void play(Family *f) {
    UINT32 written = 0;
    unsigned timeouts = 0;
    while (written < TONE_FRAMES) {
        UINT32 n = pl_.cap - padding(f), left = TONE_FRAMES - written;
        if (n > left)
            n = left;
        BYTE *p = 0;
        if (n && M(pl_.rc, GetBuffer, n, &p) == S_OK && p) {
            memcpy(p, tone_ + 2 * written, (size_t)n * 8);
            is(f, "ReleaseBuffer", (unsigned)M(pl_.rc, ReleaseBuffer, n, 0), S_OK);
            written += n;
        }
        if (written < TONE_FRAMES && WaitForSingleObject(pl_.ev, 2000) != WAIT_OBJECT_0)
            timeouts++;
        if (timeouts > 2)
            break;
    }
    is(f, "every frame written", written, TONE_FRAMES);
    UINT32 pad = 1;
    for (int i = 0; i < 200 && pad; i++) {
        pad = padding(f);
        if (pad && WaitForSingleObject(pl_.ev, 2000) != WAIT_OBJECT_0)
            timeouts++;
    }
    is(f, "the padding drained", pad, 0);
    is(f, "no event wait timed out", timeouts, 0);
}

/// Poll the render default until it is `name` (at most 10 s), checking
/// the stream all along; then 500 ms more for SDL's move.
static void await_default(Family *f, const char *name, const char *what) {
    int seen = 0;
    for (int i = 0; i < 200 && !seen; i++) {
        seen = default_is(name);
        padding(f);
        if (!seen)
            Sleep(50);
    }
    yes(f, what, seen);
    for (int i = 0; i < 10; i++) {
        padding(f);
        Sleep(50);
    }
}

/// Tone A on the test sink, right away (D496 item 1).
static void follow_begin(void) {
    Family *f = &follow_;
    IAudioClient *c = following_;
    if (!c) {
        fail(f, "the complete family's following client", 0, 1);
        return;
    }
    WAVEFORMATEX *mix = 0;
    is(f, "GetMixFormat", (unsigned)M(c, GetMixFormat, &mix), S_OK);
    if (!mix)
        return;
    const WAVEFORMATEXTENSIBLE *x = (const WAVEFORMATEXTENSIBLE *)mix;
    yes(f, "the mix format is 48000 Hz float stereo",
        mix->nSamplesPerSec == RATE && mix->nChannels == 2 && mix->wFormatTag == WAVE_FORMAT_EXTENSIBLE &&
            geq(&x->SubFormat, &g_sub_float));
    is(f, "Initialize", (unsigned)M(c, Initialize, AUDCLNT_SHAREMODE_SHARED, SF_EVENT, 0, 0, mix, 0), S_OK);
    co_free(mix);
    pl_.c = c;
    pl_.ev = CreateEventW(0, FALSE, FALSE, 0);
    is(f, "SetEventHandle", (unsigned)M(c, SetEventHandle, pl_.ev), S_OK);
    is(f, "GetBufferSize", (unsigned)M(c, GetBufferSize, &pl_.cap), S_OK);
    is(f, "IAudioRenderClient", (unsigned)M(c, GetService, &g_iid_render, (void **)&pl_.rc), S_OK);
    is(f, "IAudioClock", (unsigned)M(c, GetService, &g_iid_clock, (void **)&pl_.k), S_OK);
    if (!pl_.rc || !pl_.k || !pl_.cap) {
        pl_.c = 0;
        return;
    }
    is(f, "Start", (unsigned)M(c, Start), S_OK);
    make_tone(0, 880, 0.5);
    play(f);
}

/// Tone B with the hotplug sink as the default, tone C back on the test
/// sink, the stream never invalidated in between (D494 item 2).
static void follow_end(void) {
    Family *f = &follow_;
    if (pl_.c) {
        await_default(f, "minwine hotplug sink", "the default moved to the hotplug sink within 10 s");
        make_tone(0, 660, 0.5);
        play(f);
        await_default(f, "minwine test sink", "the default came back to the test sink within 10 s");
        make_tone(1, 1320, 0.25);
        play(f);
        is(f, "Stop", (unsigned)M(pl_.c, Stop), S_OK);
    }
    rel(pl_.k);
    rel(pl_.rc);
    if (pl_.ev)
        CloseHandle(pl_.ev);
}

// ------------------------------------------------------------ main

static DWORD WINAPI run_families(void *arg) {
    (void)arg;
    is(&complete_, "families' MTA", (unsigned)co_init(0, COINIT_MULTITHREADED), S_OK);
    IMMDeviceEnumerator *e = PAT;
    co_create(&g_clsid_enum, 0, CLSCTX_INPROC_SERVER, &g_iid_enum, (void **)&e);
    if (!live(e)) {
        fail(&complete_, "an enumerator", 0, 1);
        return 0;
    }
    enum_ = e;
    sink_ = find_sink();
    if (native_) {
        IMMDevice *c = 0;
        has_capture_ = M(enum_, GetDefaultAudioEndpoint, eCapture, eConsole, &c) == S_OK && c;
        rel(c);
    }
    // Natively a runner may have no render default: what needs one is then
    // skipped or wants E_NOTFOUND (D507), never a failure of its own.
    if (native_ && !sink_)
        out("observe no-default-render\n");
    else
        yes(&complete_, native_ ? "a render default" : "minwine test sink", sink_ != 0);
    if (!native_)
        yes(&complete_, "the sink is the render default", default_is("minwine test sink"));
    family_complete();
    if (native_) {
        InterlockedExchange(&follow_.skipped, 1);
    } else {
        follow_begin();
    }
    family_call();
    family_paths();
    family_interfaces();
    family_params();
    family_capture();
    if (!native_)
        follow_end();
    rel(following_);
    rel(sink_);
    M(enum_, Release);
    co_uninit();
    return 0;
}

void entry(void) {
    HMODULE cb = LoadLibraryA("combase.dll");
    native_ = !(cb && GetProcAddress(cb, "minwine_com_set_pump"));
    if (native_)
        out("observe native yes\n");
    HMODULE ole = LoadLibraryA("ole32.dll");
    HMODULE mm = LoadLibraryA("mmdevapi.dll");
    co_init = (co_init_fn)(void *)GetProcAddress(ole, "CoInitializeEx");
    co_uninit = (co_uninit_fn)(void *)GetProcAddress(ole, "CoUninitialize");
    co_create = (co_create_fn)(void *)GetProcAddress(ole, "CoCreateInstance");
    co_free = (co_free_fn)(void *)GetProcAddress(ole, "CoTaskMemFree");
    pv_clear = (pv_clear_fn)(void *)GetProcAddress(ole, "PropVariantClear");
    co_apt = (apt_fn)(void *)GetProcAddress(ole, "CoGetApartmentType");
    activate_async = mm ? (activate_fn)(void *)GetProcAddress(mm, "ActivateAudioInterfaceAsync") : 0;
    if (!co_init || !co_uninit || !co_create || !co_free || !pv_clear || !co_apt || !activate_async) {
        out("FAIL complete ole32 or mmdevapi functions missing\nm9 wasapi activate: fail\n");
        ExitProcess(1);
    }
    HANDLE t = CreateThread(0, 0, run_families, 0, 0, 0);
    if (t) {
        if (WaitForSingleObject(t, 50000) != WAIT_OBJECT_0)
            fail(&follow_, "the families finished within 50 s", 0, 1);
        CloseHandle(t);
    } else {
        fail(&complete_, "families' thread", 0, 1);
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
        } else if (f->skipped) {
            out(f->name);
            out(f == &capture_ ? ": skipped native no-default-capture\n"
                               : ": skipped native (needs the audio-loopback harness)\n");
        } else {
            out(f->name);
            out(": ok\n");
        }
    }
    out(total ? "m9 wasapi activate: fail\n" : "m9 wasapi activate: pass\n");
    ExitProcess(total > 255 ? 255 : total);
}
