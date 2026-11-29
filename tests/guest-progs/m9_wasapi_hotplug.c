// level: kernel32-only
// cflags: -ffreestanding -fno-builtin -fms-extensions -Wno-c23-extensions -D_WIN32_WINNT=0x0A00
//
// M9 Task 32 slice 5 (D481, D486, D489, D490; the fixture's rules are D492
// item 3): a device that arrives and goes while the program runs, through
// COM only, self-checking (oracle = no: Wine's mmdevapi is not Windows',
// and the native probe m9_wasapi_probe has no hotplug, D477 item 2). It
// checks what Microsoft's pages state and what D481, D486, D489 and D490
// decided; points they mark "to check" are minwine's decisions, never
// Windows' observed behaviour.
//
// Case m9_wasapi_hotplug runs it under the audio-loopback profile (D470,
// D476) with `audio-hotplug` (D491): `minwine hotplug sink` is added at
// 1500 ms, removed at 4500 ms, added again at 7500 ms and removed again at
// 9000 ms, inside the profile's own PipeWire instance.
//
// Families: notify, loss, unregister. Each prints "<family>: ok" or "FAIL
// <family> <detail>" (the first failure's detail), then "m9 wasapi hotplug:
// pass|fail"; the exit code is the failures (at most 255). Names, IDs,
// pointers, times and counts are compared, never printed.

#include "k32.h"
#include <mmdeviceapi.h>
#include <audioclient.h>
#include <audiopolicy.h>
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

#define G(n, a, b, c, d0, d1, d2, d3, d4, d5, d6, d7)                                                                 \
    static const GUID n = {a, b, c, {d0, d1, d2, d3, d4, d5, d6, d7}}
G(g_clsid_enum, 0xBCDE0395, 0xE52F, 0x467C, 0x8E, 0x3D, 0xC4, 0x57, 0x92, 0x91, 0x69, 0x2E);
G(g_iid_unknown, 0x00000000, 0x0000, 0x0000, 0xC0, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x46);
G(g_iid_enum, 0xA95664D2, 0x9614, 0x4F35, 0xA7, 0x46, 0xDE, 0x8D, 0xB6, 0x36, 0x17, 0xE6);
G(g_iid_notify, 0x7991EEC9, 0x7E89, 0x4D85, 0x83, 0x90, 0x6C, 0x70, 0x3C, 0xEC, 0x60, 0xC0);
G(g_iid_client, 0x1CB9AD4C, 0xDBFA, 0x4c32, 0xB1, 0x78, 0xC2, 0xF5, 0x68, 0xA7, 0x03, 0xB2);
G(g_iid_render, 0xF294ACFC, 0x3146, 0x4483, 0xA7, 0xBF, 0xAD, 0xDC, 0xA7, 0xC2, 0x60, 0xE2);
G(g_iid_session, 0xF4B1A599, 0x7266, 0x4319, 0xA8, 0xCA, 0xE7, 0x0A, 0xCB, 0x11, 0xE8, 0xCD);
G(g_iid_events, 0x24918ACC, 0x64B3, 0x37C1, 0x8C, 0xA9, 0x74, 0xA6, 0x6E, 0x99, 0x57, 0xA8);
static const PROPERTYKEY k_friendly = {{0xa45c254e, 0xdf1c, 0x4efd, {0x80, 0x20, 0x67, 0xd1, 0x46, 0xa8, 0x50, 0xe0}}, 14};

#define M(p, f, ...) ((p)->lpVtbl->f((p), ##__VA_ARGS__))
#define PAT ((void *)(ULONG_PTR)0xccccccccccccccccull)
#define SF_EVENT 0x00040000u
#define E_INVALIDATED_ ((HRESULT)0x88890004)

typedef HRESULT(WINAPI *co_init_fn)(void *, DWORD);
typedef void(WINAPI *co_uninit_fn)(void);
typedef HRESULT(WINAPI *co_create_fn)(REFCLSID, IUnknown *, DWORD, REFIID, void **);
typedef void(WINAPI *co_free_fn)(void *);
typedef HRESULT(WINAPI *pv_clear_fn)(PROPVARIANT *);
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

static Family notify_ = {"notify"}, loss_ = {"loss"}, unregister_ = {"unregister"};
static Family *const families[] = {&notify_, &loss_, &unregister_};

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

static void fail(Family *f, const char *what, unsigned long long got, unsigned long long want) {
    InterlockedIncrement(&f->failures);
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

static int geq(const void *a, const void *b, unsigned n) {
    const unsigned char *x = a, *y = b;
    for (unsigned i = 0; i < n; i++)
        if (x[i] != y[i])
            return 0;
    return 1;
}

static int weq(const WCHAR *a, const WCHAR *b) {
    if (!a || !b)
        return 0;
    unsigned i = 0;
    while (a[i] && a[i] == b[i])
        i++;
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

static IMMDeviceEnumerator *enum_;
static DWORD prog_tid_;

static const WCHAR *friendly(IMMDevice *d, PROPVARIANT *v) {
    memset(v, 0, sizeof *v);
    IPropertyStore *s = 0;
    if (M(d, OpenPropertyStore, STGM_READ, &s) != S_OK || !s)
        return 0;
    HRESULT h = M(s, GetValue, &k_friendly, v);
    M(s, Release);
    return h == S_OK && v->vt == VT_LPWSTR ? v->pwszVal : 0;
}

// ------------------------------------------------------------ the notification client

/// What the client saw, in order. Each callback writes its own record with
/// the ID copied; the program reads them afterwards.
#define MAX_SEEN 64
typedef struct {
    int kind; // 1 added, 2 state, 3 removed, 4 default, 5 property
    DWORD value;
    WCHAR id[64];
} Seen;

typedef struct {
    IMMNotificationClientVtbl *lpVtbl;
    volatile LONG refs, n, off_thread, after;
    volatile LONG closed;
    Seen seen[MAX_SEEN];
    HANDLE ev;
} Note;

static void note(Note *t, int kind, DWORD value, LPCWSTR id) {
    if (t->closed)
        InterlockedIncrement(&t->after);
    if (GetCurrentThreadId() != prog_tid_)
        InterlockedIncrement(&t->off_thread);
    LONG i = InterlockedIncrement(&t->n) - 1;
    if (i < MAX_SEEN) {
        Seen *s = &t->seen[i];
        s->kind = kind;
        s->value = value;
        unsigned k = 0;
        for (; id && id[k] && k + 1 < 64; k++)
            s->id[k] = id[k];
        s->id[k] = 0;
    }
    SetEvent(t->ev);
}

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
    note((Note *)t, 2, st, id);
    return S_OK;
}
static HRESULT STDMETHODCALLTYPE n_added(IMMNotificationClient *t, LPCWSTR id) {
    note((Note *)t, 1, 0, id);
    return S_OK;
}
static HRESULT STDMETHODCALLTYPE n_removed(IMMNotificationClient *t, LPCWSTR id) {
    note((Note *)t, 3, 0, id);
    return S_OK;
}
static HRESULT STDMETHODCALLTYPE n_default(IMMNotificationClient *t, EDataFlow fl, ERole r, LPCWSTR id) {
    note((Note *)t, 4, (DWORD)fl << 8 | (DWORD)r, id);
    return S_OK;
}
static HRESULT STDMETHODCALLTYPE n_prop(IMMNotificationClient *t, LPCWSTR id, const PROPERTYKEY k) {
    (void)k;
    note((Note *)t, 5, 0, id);
    return S_OK;
}
static IMMNotificationClientVtbl note_vt_ = {n_qi, n_add, n_rel, n_state, n_added, n_removed, n_default, n_prop};
static Note note_ = {&note_vt_, 1};

// ------------------------------------------------------------ the session events client

typedef struct {
    IAudioSessionEventsVtbl *lpVtbl;
    volatile LONG refs, calls, disconnected, after, closed;
    DWORD reason;
    HANDLE ev;
} Events;

static void e_got(Events *e) {
    if (e->closed)
        InterlockedIncrement(&e->after);
    InterlockedIncrement(&e->calls);
    SetEvent(e->ev);
}
static HRESULT STDMETHODCALLTYPE e_qi(IAudioSessionEvents *t, REFIID iid, void **o) {
    if (geq(iid, &g_iid_unknown, 16) || geq(iid, &g_iid_events, 16)) {
        *o = t;
        InterlockedIncrement(&((Events *)t)->refs);
        return S_OK;
    }
    *o = 0;
    return E_NOINTERFACE;
}
static ULONG STDMETHODCALLTYPE e_add(IAudioSessionEvents *t) {
    return (ULONG)InterlockedIncrement(&((Events *)t)->refs);
}
static ULONG STDMETHODCALLTYPE e_rel(IAudioSessionEvents *t) {
    return (ULONG)InterlockedDecrement(&((Events *)t)->refs);
}
static HRESULT STDMETHODCALLTYPE e_text(IAudioSessionEvents *t, LPCWSTR n, LPCGUID ctx) {
    (void)n, (void)ctx;
    e_got((Events *)t);
    return S_OK;
}
static HRESULT STDMETHODCALLTYPE e_simple(IAudioSessionEvents *t, float l, BOOL m, LPCGUID ctx) {
    (void)l, (void)m, (void)ctx;
    e_got((Events *)t);
    return S_OK;
}
static HRESULT STDMETHODCALLTYPE e_channel(IAudioSessionEvents *t, DWORD c, float *l, DWORD ch, LPCGUID ctx) {
    (void)c, (void)l, (void)ch, (void)ctx;
    e_got((Events *)t);
    return S_OK;
}
static HRESULT STDMETHODCALLTYPE e_group(IAudioSessionEvents *t, LPCGUID g, LPCGUID ctx) {
    (void)g, (void)ctx;
    e_got((Events *)t);
    return S_OK;
}
static HRESULT STDMETHODCALLTYPE e_state(IAudioSessionEvents *t, AudioSessionState s) {
    (void)s;
    e_got((Events *)t);
    return S_OK;
}
static HRESULT STDMETHODCALLTYPE e_disc(IAudioSessionEvents *t, AudioSessionDisconnectReason r) {
    Events *e = (Events *)t;
    e->reason = (DWORD)r;
    InterlockedIncrement(&e->disconnected);
    e_got(e);
    return S_OK;
}
static IAudioSessionEventsVtbl events_vt_ = {e_qi,     e_add,     e_rel,   e_text,  e_text,
                                             e_simple, e_channel, e_group, e_state, e_disc};
static Events events_ = {&events_vt_, 1};

// ------------------------------------------------------------ families

static WCHAR hot_id_[64];
static IMMDevice *hot_;
static IAudioClient *client_;
static IAudioRenderClient *rc_;
static IAudioSessionControl *sc_;
static WAVEFORMATEX *mix_;
static HANDLE cev_;

/// The index of the first record of `kind` (and `value`, unless `any`) for
/// the hotplug sink's ID at or after `from`; -1 if none.
static int find_seen(int kind, DWORD value, int any, int from) {
    LONG n = note_.n < MAX_SEEN ? note_.n : MAX_SEEN;
    for (int i = from; i < n; i++)
        if (note_.seen[i].kind == kind && (any || note_.seen[i].value == value) && weq(note_.seen[i].id, hot_id_))
            return i;
    return -1;
}

/// Wait until the notification client saw an added endpoint named
/// `minwine hotplug sink`; its ID goes to hot_id_.
static int wait_added(DWORD ms) {
    DWORD t0 = GetTickCount();
    LONG checked = 0;
    while (GetTickCount() - t0 < ms) {
        WaitForSingleObject(note_.ev, 100);
        LONG n = note_.n < MAX_SEEN ? note_.n : MAX_SEEN;
        for (; checked < n; checked++) {
            Seen *s = &note_.seen[checked];
            if (s->kind != 1)
                continue;
            IMMDevice *d = 0;
            if (M(enum_, GetDevice, s->id, &d) != S_OK || !d)
                continue;
            PROPVARIANT v;
            if (weq_ascii(friendly(d, &v), "minwine hotplug sink")) {
                unsigned k = 0;
                for (; s->id[k] && k + 1 < 64; k++)
                    hot_id_[k] = s->id[k];
                hot_id_[k] = 0;
                hot_ = d;
                pv_clear(&v);
                return 1;
            }
            pv_clear(&v);
            M(d, Release);
        }
    }
    return 0;
}

static void family_notify(void) {
    Family *f = &notify_;
    is(f, "Register", (unsigned)M(enum_, RegisterEndpointNotificationCallback, (IMMNotificationClient *)&note_), S_OK);
    if (!wait_added(6000)) {
        fail(f, "OnDeviceAdded for minwine hotplug sink within 6 s", 0, 1);
        return;
    }
    Sleep(200);
    int a = find_seen(1, 0, 1, 0), s = find_seen(2, DEVICE_STATE_ACTIVE, 0, 0);
    yes(f, "OnDeviceAdded, then OnDeviceStateChanged(ACTIVE) (D481)", a >= 0 && s > a);
    DWORD st = 0;
    is(f, "GetState", (unsigned)M(hot_, GetState, &st), S_OK);
    is(f, "active", st, DEVICE_STATE_ACTIVE);
    // A running stream on it, with a session events client.
    is(f, "Activate(IAudioClient)", (unsigned)M(hot_, Activate, &g_iid_client, CLSCTX_ALL, 0, (void **)&client_), S_OK);
    if (!client_)
        return;
    is(f, "GetMixFormat", (unsigned)M(client_, GetMixFormat, &mix_), S_OK);
    is(f, "Initialize", (unsigned)M(client_, Initialize, AUDCLNT_SHAREMODE_SHARED, SF_EVENT, 0, 0, mix_, 0), S_OK);
    cev_ = CreateEventW(0, FALSE, FALSE, 0);
    is(f, "SetEventHandle", (unsigned)M(client_, SetEventHandle, cev_), S_OK);
    is(f, "IAudioRenderClient", (unsigned)M(client_, GetService, &g_iid_render, (void **)&rc_), S_OK);
    is(f, "IAudioSessionControl", (unsigned)M(client_, GetService, &g_iid_session, (void **)&sc_), S_OK);
    if (sc_)
        is(f, "RegisterAudioSessionNotification",
           (unsigned)M(sc_, RegisterAudioSessionNotification, (IAudioSessionEvents *)&events_), S_OK);
    is(f, "Start", (unsigned)M(client_, Start), S_OK);
}

static void family_loss(void) {
    Family *f = &loss_;
    if (!client_ || !rc_ || !sc_) {
        fail(f, "the notify family's client and services", 0, 1);
        return;
    }
    DWORD t0 = GetTickCount();
    int gone = -1;
    while (GetTickCount() - t0 < 6000 && (gone = find_seen(2, DEVICE_STATE_NOTPRESENT, 0, 0)) < 0)
        WaitForSingleObject(note_.ev, 100);
    yes(f, "OnDeviceStateChanged(NOTPRESENT) within 6 s (D481)", gone >= 0);
    t0 = GetTickCount();
    while (GetTickCount() - t0 < 3000 && !events_.disconnected)
        WaitForSingleObject(events_.ev, 100);
    is(f, "OnSessionDisconnected once (D490 item 2)", (unsigned)events_.disconnected, 1);
    is(f, "DisconnectReasonDeviceRemoval", events_.reason, DisconnectReasonDeviceRemoval);
    is(f, "OnDeviceRemoved never (D481)", (unsigned)(find_seen(3, 0, 1, 0) >= 0), 0);
    UINT32 pad = 0;
    is(f, "GetCurrentPadding", (unsigned)M(client_, GetCurrentPadding, &pad), E_INVALIDATED_);
    BYTE *p = PAT;
    is(f, "GetBuffer", (unsigned)M(rc_, GetBuffer, 16, &p), E_INVALIDATED_);
    is(f, "Start", (unsigned)M(client_, Start), E_INVALIDATED_);
    is(f, "Stop succeeds (D483 item 3)", (unsigned)M(client_, Stop), S_OK);
    AudioSessionState st = (AudioSessionState)77;
    is(f, "the session's GetState (D489 item 10)", (unsigned)M(sc_, GetState, &st), E_INVALIDATED_);
    IMMDevice *d = 0;
    is(f, "GetDevice with the ID", (unsigned)M(enum_, GetDevice, hot_id_, &d), S_OK);
    if (d) {
        DWORD ds = 0;
        M(d, GetState, &ds);
        is(f, "not present (D480 item 2)", ds, DEVICE_STATE_NOTPRESENT);
        IUnknown *u = PAT;
        is(f, "Activate on it", (unsigned)M(d, Activate, &g_iid_client, CLSCTX_ALL, 0, (void **)&u), E_INVALIDATED_);
        yes(f, "NULL after it", u == 0);
        M(d, Release);
    }
    // Default changes, if any, come once per role (D481).
    LONG n = note_.n < MAX_SEEN ? note_.n : MAX_SEEN, defaults = 0;
    for (LONG i = 0; i < n; i++)
        if (note_.seen[i].kind == 4)
            defaults++;
    is(f, "OnDefaultDeviceChanged in threes", (unsigned)(defaults % 3), 0);
    yes(f, "every callback on the worker (D481)", note_.off_thread == note_.n && events_.calls > 0);
}

static void family_unregister(void) {
    Family *f = &unregister_;
    is(f, "Unregister the notification client",
       (unsigned)M(enum_, UnregisterEndpointNotificationCallback, (IMMNotificationClient *)&note_), S_OK);
    note_.closed = 1;
    if (sc_) {
        is(f, "Unregister the session events client",
           (unsigned)M(sc_, UnregisterAudioSessionNotification, (IAudioSessionEvents *)&events_), S_OK);
        is(f, "its Release", (unsigned)events_.refs, 1);
    }
    events_.closed = 1;
    rel(sc_);
    rel(rc_);
    rel(client_);
    sc_ = 0, rc_ = 0, client_ = 0;
    if (!hot_) {
        fail(f, "the hotplug sink", 0, 1);
        return;
    }
    // The device comes back (the same ID, D472) and goes again.
    DWORD t0 = GetTickCount(), st = 0;
    while (GetTickCount() - t0 < 6000) {
        if (M(hot_, GetState, &st) == S_OK && st == DEVICE_STATE_ACTIVE)
            break;
        Sleep(100);
    }
    is(f, "the device came back with its ID", st, DEVICE_STATE_ACTIVE);
    t0 = GetTickCount();
    while (GetTickCount() - t0 < 4000) {
        if (M(hot_, GetState, &st) == S_OK && st == DEVICE_STATE_NOTPRESENT)
            break;
        Sleep(100);
    }
    is(f, "and went again", st, DEVICE_STATE_NOTPRESENT);
    Sleep(300);
    is(f, "no endpoint callback after Unregister returned", (unsigned)note_.after, 0);
    is(f, "no session callback after Unregister returned", (unsigned)events_.after, 0);
    is(f, "the notification client's references never moved", (unsigned)note_.refs, 1);
}

static DWORD WINAPI run_families(void *arg) {
    (void)arg;
    prog_tid_ = GetCurrentThreadId();
    is(&notify_, "families' MTA", (unsigned)co_init(0, COINIT_MULTITHREADED), S_OK);
    IMMDeviceEnumerator *e = PAT;
    co_create(&g_clsid_enum, 0, CLSCTX_INPROC_SERVER, &g_iid_enum, (void **)&e);
    if (!live(e)) {
        fail(&notify_, "an enumerator", 0, 1);
        return 0;
    }
    enum_ = e;
    note_.ev = CreateEventW(0, FALSE, FALSE, 0);
    events_.ev = CreateEventW(0, FALSE, FALSE, 0);
    family_notify();
    family_loss();
    family_unregister();
    co_free(mix_);
    rel(hot_);
    rel(enum_);
    if (cev_)
        CloseHandle(cev_);
    co_uninit();
    return 0;
}

void entry(void) {
    HMODULE ole = LoadLibraryA("ole32.dll");
    co_init = (co_init_fn)(void *)GetProcAddress(ole, "CoInitializeEx");
    co_uninit = (co_uninit_fn)(void *)GetProcAddress(ole, "CoUninitialize");
    co_create = (co_create_fn)(void *)GetProcAddress(ole, "CoCreateInstance");
    co_free = (co_free_fn)(void *)GetProcAddress(ole, "CoTaskMemFree");
    pv_clear = (pv_clear_fn)(void *)GetProcAddress(ole, "PropVariantClear");
    if (!co_init || !co_uninit || !co_create || !co_free || !pv_clear) {
        out("FAIL notify ole32 functions missing\nm9 wasapi hotplug: fail\n");
        ExitProcess(1);
    }
    HANDLE t = CreateThread(0, 0, run_families, 0, 0, 0);
    if (t) {
        if (WaitForSingleObject(t, 50000) != WAIT_OBJECT_0)
            fail(&unregister_, "the families finished within 50 s", 0, 1);
        CloseHandle(t);
    } else {
        fail(&notify_, "families' thread", 0, 1);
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
        } else {
            out(f->name);
            out(": ok\n");
        }
    }
    out(total ? "m9 wasapi hotplug: fail\n" : "m9 wasapi hotplug: pass\n");
    ExitProcess(total > 255 ? 255 : total);
}
