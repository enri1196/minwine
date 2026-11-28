// level: kernel32-only
// cflags: -ffreestanding -fno-builtin -fms-extensions -Wno-c23-extensions -D_WIN32_WINNT=0x0A00
//
// M9 Task 32 slice 5 (D489, D490; the fixture's rules are D492 item 2):
// WASAPI's audio sessions through COM only, self-checking (oracle = no:
// Wine's mmdevapi is not Windows', and the native probe m9_wasapi_probe has
// not run yet, D477 item 2). It checks what Microsoft's pages state and
// what D489 decided; points D489 marks "to check" are minwine's decisions,
// never Windows' observed behaviour.
//
// Case m9_wasapi_session runs it under the audio-loopback profile (D470,
// D476), inside the profile's own PipeWire instance, whose render default
// is `minwine test sink`. xtask records the sink's monitor: left 660 Hz at
// 0.5 (written at 1.0 with the session's master volume at 0.5), then right
// 990 Hz at 0.25 (written at 1.0 with the session's right channel at
// 0.25), then nothing more: a third tone written while the session is
// muted must not reach the sink.
//
// Families: tone, objects, events. Each prints "<family>: ok" or "FAIL
// <family> <detail>" (the first failure's detail), then "m9 wasapi session:
// pass|fail"; the exit code is the failures (at most 255). Names, pointers,
// times, ids and counts are compared, never printed.
//
// D517 (native run r4 46186161982): a NULL value pointer to the session
// objects' methods is HRESULT_FROM_WIN32(RPC_X_NULL_REF_POINTER); a session
// that never had a stream is inactive; the grouping parameter is not
// GUID_NULL before it is set. The session enumerator, which Windows gives
// and minwine leaves out (D477 item 1, D489 item 8), and the session
// events' counts and NULL context, which r4 does not settle, are observed
// natively ("observe ...") instead of checked.
//
// D519 (native run r5 46196453484): GetDisplayName(NULL) and
// GetIconPath(NULL) are E_POINTER; every SetMasterVolume gets an event, an
// unchanged level too (Windows calls twice per call, minwine once: the counts
// are still observed natively); a NULL event context reaches the callback as
// a pointer (minwine's points to GUID_NULL; Windows' value is observed).
//
// Native mode (D496 item 2, for the m9-inherit-windows workflow with
// audio=vbcable since D511, audio=scream before): without minwine's combase
// export `minwine_com_set_pump` the program prints "observe native yes", uses
// the default endpoints instead of the profile's named ones, prints every
// failed check as "differs <family> <what> got <x> want <y>", and skips what
// needs the audio-loopback harness. Under minwine nothing changes.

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
G(g_iid_client, 0x1CB9AD4C, 0xDBFA, 0x4c32, 0xB1, 0x78, 0xC2, 0xF5, 0x68, 0xA7, 0x03, 0xB2);
G(g_iid_render, 0xF294ACFC, 0x3146, 0x4483, 0xA7, 0xBF, 0xAD, 0xDC, 0xA7, 0xC2, 0x60, 0xE2);
G(g_iid_simplevol, 0x87CE5498, 0x68D6, 0x44E5, 0x92, 0x15, 0x6D, 0xA4, 0x7E, 0xF8, 0x83, 0xD8);
G(g_iid_chanvol, 0x1C158861, 0xB533, 0x4B30, 0xB1, 0xCF, 0xE8, 0x53, 0xE5, 0x1C, 0x59, 0xB8);
G(g_iid_session, 0xF4B1A599, 0x7266, 0x4319, 0xA8, 0xCA, 0xE7, 0x0A, 0xCB, 0x11, 0xE8, 0xCD);
G(g_iid_session2, 0xBFB7FF88, 0x7239, 0x4FC9, 0x8F, 0xA2, 0x07, 0xC9, 0x50, 0xBE, 0x9C, 0x6D);
G(g_iid_events, 0x24918ACC, 0x64B3, 0x37C1, 0x8C, 0xA9, 0x74, 0xA6, 0x6E, 0x99, 0x57, 0xA8);
G(g_iid_sessmgr, 0xBFA971F1, 0x4D5E, 0x40BB, 0x93, 0x5E, 0x96, 0x70, 0x39, 0xBF, 0xBE, 0xE4);
G(g_iid_sessmgr2, 0x77AA99A0, 0x1BD6, 0x484F, 0x8B, 0xC7, 0x2C, 0x65, 0x4C, 0x9A, 0x9B, 0x6F);
G(g_other_session, 0x5e55107e, 0x1111, 0x2222, 0x33, 0x33, 0x44, 0x44, 0x55, 0x55, 0x66, 0x66);
G(g_ctx_a, 0xc0c0a000, 0x0001, 0x0002, 0x03, 0x04, 0x05, 0x06, 0x07, 0x08, 0x09, 0x0a);
G(g_ctx_b, 0xc0c0b000, 0x0001, 0x0002, 0x03, 0x04, 0x05, 0x06, 0x07, 0x08, 0x09, 0x0b);
G(g_group, 0x6a0b0c0d, 0x1234, 0x5678, 0x9a, 0xbc, 0xde, 0xf0, 0x11, 0x22, 0x33, 0x44);
static const PROPERTYKEY k_friendly = {{0xa45c254e, 0xdf1c, 0x4efd, {0x80, 0x20, 0x67, 0xd1, 0x46, 0xa8, 0x50, 0xe0}}, 14};

#define M(p, f, ...) ((p)->lpVtbl->f((p), ##__VA_ARGS__))
#define PAT ((void *)(ULONG_PTR)0xccccccccccccccccull)
#define SF_EVENT 0x00040000u
#define E_NOTFOUND_ ((HRESULT)0x80070490)
#define RPC_NULL_ ((HRESULT)0x800706F4)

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

static Family tone_ = {"tone"}, objects_ = {"objects"}, events_ = {"events"};
static Family *const families[] = {&tone_, &objects_, &events_};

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

static int native_skipped(const Family *f) {
    (void)f;
    return 0;
}

/// "observe <what> <hex>" (natively only).
static void observe_hex(const char *what, unsigned long long v) {
    char line[120];
    unsigned k = append(line, 0, sizeof line, "observe ");
    k = append(line, k, sizeof line, what);
    k = append(line, k, sizeof line, " ");
    k = append_hex(line, k, sizeof line, v);
    append(line, k, sizeof line, "\n");
    out(line);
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

/// Is `a` a proper prefix of `b`?
static int wprefix(const WCHAR *a, const WCHAR *b) {
    if (!a || !b)
        return 0;
    unsigned i = 0;
    while (a[i] && a[i] == b[i])
        i++;
    return a[i] == 0 && b[i] != 0;
}

// ------------------------------------------------------------ helpers

static IMMDeviceEnumerator *enum_;
static IMMDevice *sink_;
static DWORD main_tid_;

static const WCHAR *friendly(IMMDevice *d, PROPVARIANT *v) {
    memset(v, 0, sizeof *v);
    IPropertyStore *s = 0;
    if (M(d, OpenPropertyStore, STGM_READ, &s) != S_OK || !s)
        return 0;
    HRESULT h = M(s, GetValue, &k_friendly, v);
    M(s, Release);
    return h == S_OK && v->vt == VT_LPWSTR ? v->pwszVal : 0;
}

static IAudioClient *mkclient(void) {
    IAudioClient *c = PAT;
    HRESULT h = M(sink_, Activate, &g_iid_client, CLSCTX_ALL, 0, (void **)&c);
    return h == S_OK && live(c) ? c : 0;
}

// ------------------------------------------------------------ the tones

#define PI 3.14159265358979323846
#define RATE 48000
#define FRAMES (RATE * 500 / 1000)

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

/// Left 660 Hz and right 990 Hz, each at 1.0 on its channel only.
static float left_[2 * FRAMES], right_[2 * FRAMES];

static void make(float *dst, int ch, double hz) {
    double w = 2 * PI * hz / RATE, cw = cosine(w), sw = sine(w), x = 1, y = 0;
    for (int i = 0; i < FRAMES; i++) {
        dst[2 * i + ch] = (float)y;
        dst[2 * i + 1 - ch] = 0;
        double nx = x * cw - y * sw, ny = y * cw + x * sw;
        x = nx, y = ny;
    }
}

/// Play `src` (FRAMES of 48000 Hz float stereo) event-driven on `c`, then
/// wait for the padding to drain.
static void play(Family *f, IAudioClient *c, IAudioRenderClient *rc, HANDLE ev, const float *src) {
    UINT32 cap = 0, pad = 0, written = 0;
    M(c, GetBufferSize, &cap);
    is(f, "Start", (unsigned)M(c, Start), S_OK);
    while (written < FRAMES) {
        if (M(c, GetCurrentPadding, &pad) != S_OK) {
            fail(f, "GetCurrentPadding", 0, 1);
            break;
        }
        UINT32 n = cap - pad, left = FRAMES - written;
        if (n > left)
            n = left;
        if (n) {
            BYTE *p = 0;
            if (M(rc, GetBuffer, n, &p) != S_OK || !p) {
                fail(f, "GetBuffer", 0, 1);
                break;
            }
            memcpy(p, src + 2 * written, (size_t)n * 8);
            M(rc, ReleaseBuffer, n, 0);
            written += n;
        }
        if (WaitForSingleObject(ev, 2000) != WAIT_OBJECT_0) {
            fail(f, "an event within 2 s", 0, 1);
            break;
        }
    }
    for (unsigned i = 0; i < 200; i++) {
        if (M(c, GetCurrentPadding, &pad) != S_OK || pad == 0)
            break;
        if (WaitForSingleObject(ev, 2000) != WAIT_OBJECT_0)
            break;
    }
    is(f, "the padding drained", pad, 0);
    // SDL has taken everything: its gain was applied as it did.
    Sleep(60);
    is(f, "Stop", (unsigned)M(c, Stop), S_OK);
    is(f, "Reset", (unsigned)M(c, Reset), S_OK);
}

static ISimpleAudioVolume *sv_;
static IChannelAudioVolume *cv_;

static void family_tone(void) {
    Family *f = &tone_;
    make(left_, 0, 660);
    make(right_, 1, 990);
    IAudioClient *c = mkclient();
    WAVEFORMATEX *mix = 0;
    if (!c || M(c, GetMixFormat, &mix) != S_OK) {
        fail(f, "a client and its mix format", 0, 1);
        rel(c);
        return;
    }
    is(f, "Initialize in the default session",
       (unsigned)M(c, Initialize, AUDCLNT_SHAREMODE_SHARED, SF_EVENT, 0, 0, mix, 0), S_OK);
    HANDLE ev = CreateEventW(0, FALSE, FALSE, 0);
    M(c, SetEventHandle, ev);
    IAudioRenderClient *rc = 0;
    is(f, "IAudioRenderClient", (unsigned)M(c, GetService, &g_iid_render, (void **)&rc), S_OK);
    is(f, "ISimpleAudioVolume", (unsigned)M(c, GetService, &g_iid_simplevol, (void **)&sv_), S_OK);
    is(f, "IChannelAudioVolume", (unsigned)M(c, GetService, &g_iid_chanvol, (void **)&cv_), S_OK);
    if (rc && sv_ && cv_ && mix->nChannels == 2) {
        is(f, "the master at 0.5", (unsigned)M(sv_, SetMasterVolume, 0.5f, 0), S_OK);
        play(f, c, rc, ev, left_);
        is(f, "the master back at 1.0", (unsigned)M(sv_, SetMasterVolume, 1.0f, 0), S_OK);
        is(f, "the session's right channel at 0.25", (unsigned)M(cv_, SetChannelVolume, 1, 0.25f, 0), S_OK);
        play(f, c, rc, ev, right_);
        is(f, "the right channel back at 1.0", (unsigned)M(cv_, SetChannelVolume, 1, 1.0f, 0), S_OK);
        is(f, "muted", (unsigned)M(sv_, SetMute, TRUE, 0), S_OK);
        play(f, c, rc, ev, left_);
        is(f, "unmuted", (unsigned)M(sv_, SetMute, FALSE, 0), S_OK);
    } else {
        fail(f, "the services and a stereo mix format", 0, 1);
    }
    rel(rc);
    M(c, Release);
    co_free(mix);
    CloseHandle(ev);
}

// ------------------------------------------------------------ objects

static WCHAR ident_[512];

static void family_objects(void) {
    Family *f = &objects_;
    if (!sv_ || !cv_) {
        fail(f, "the tone family's volume objects", 0, 1);
        return;
    }
    IAudioClient *c = mkclient();
    WAVEFORMATEX *mix = 0;
    if (!c || M(c, GetMixFormat, &mix) != S_OK) {
        fail(f, "a client", 0, 1);
        rel(c);
        return;
    }
    IUnknown *u = PAT;
    is(f, "a session object before Initialize", (unsigned)M(c, GetService, &g_iid_session, (void **)&u),
       AUDCLNT_E_NOT_INITIALIZED);
    is(f, "Initialize", (unsigned)M(c, Initialize, AUDCLNT_SHAREMODE_SHARED, 0, 2000000, 0, mix, 0), S_OK);
    IAudioSessionControl *sc = 0;
    IAudioSessionControl2 *sc2 = 0;
    is(f, "IAudioSessionControl", (unsigned)M(c, GetService, &g_iid_session, (void **)&sc), S_OK);
    if (!sc) {
        M(c, Release);
        co_free(mix);
        return;
    }
    is(f, "QI IAudioSessionControl2", (unsigned)M(sc, QueryInterface, &g_iid_session2, (void **)&sc2), S_OK);
    yes(f, "the same object", (void *)sc2 == (void *)sc);
    // Defaults and state (D489 items 2 to 6).
    float lv = -1;
    BOOL mute = 7;
    is(f, "GetMasterVolume", (unsigned)M(sv_, GetMasterVolume, &lv), S_OK);
    yes(f, "master 1.0", lv == 1.0f);
    is(f, "GetMute", (unsigned)M(sv_, GetMute, &mute), S_OK);
    is(f, "unmuted", (unsigned)mute, FALSE);
    UINT32 n = 0;
    float levels[2] = {0, 0};
    is(f, "GetChannelCount", (unsigned)M(cv_, GetChannelCount, &n), S_OK);
    is(f, "the mix format's channels", n, mix->nChannels);
    is(f, "GetAllVolumes", (unsigned)M(cv_, GetAllVolumes, 2, levels), S_OK);
    yes(f, "1.0 each", levels[0] == 1.0f && levels[1] == 1.0f);
    AudioSessionState st = (AudioSessionState)77;
    is(f, "GetState", (unsigned)M(sc, GetState, &st), S_OK);
    is(f, "inactive: a stream, none running", st, AudioSessionStateInactive);
    LPWSTR name = PAT;
    is(f, "GetDisplayName", (unsigned)M(sc, GetDisplayName, &name), S_OK);
    yes(f, "an empty display name", live(name) && name[0] == 0);
    if (live(name))
        co_free(name);
    LPWSTR icon = PAT;
    is(f, "GetIconPath", (unsigned)M(sc, GetIconPath, &icon), S_OK);
    yes(f, "an empty icon path", live(icon) && icon[0] == 0);
    if (live(icon))
        co_free(icon);
    GUID g;
    memset(&g, 0xcc, sizeof g);
    static const GUID null_guid;
    is(f, "GetGroupingParam", (unsigned)M(sc, GetGroupingParam, &g), S_OK);
    yes(f, "not GUID_NULL before it is set (D517)", !geq(&g, &null_guid, sizeof g));
    // Refusals.
    is(f, "SetMasterVolume(1.5)", (unsigned)M(sv_, SetMasterVolume, 1.5f, 0), E_INVALIDARG);
    is(f, "SetMasterVolume(-0.5)", (unsigned)M(sv_, SetMasterVolume, -0.5f, 0), E_INVALIDARG);
    is(f, "GetMasterVolume(NULL) (D517)", (unsigned)M(sv_, GetMasterVolume, 0), RPC_NULL_);
    is(f, "SetChannelVolume past the count", (unsigned)M(cv_, SetChannelVolume, 2, 0.5f, 0), E_INVALIDARG);
    is(f, "SetChannelVolume(0, 1.5)", (unsigned)M(cv_, SetChannelVolume, 0, 1.5f, 0), E_INVALIDARG);
    is(f, "SetAllVolumes with a wrong count", (unsigned)M(cv_, SetAllVolumes, 3, levels, 0), E_INVALIDARG);
    is(f, "SetAllVolumes(NULL) (D517)", (unsigned)M(cv_, SetAllVolumes, 2, 0, 0), RPC_NULL_);
    is(f, "SetDisplayName(NULL) (D517)", (unsigned)M(sc, SetDisplayName, 0, 0), RPC_NULL_);
    is(f, "GetState(NULL) (D517)", (unsigned)M(sc, GetState, 0), RPC_NULL_);
    is(f, "GetDisplayName(NULL) (D519)", (unsigned)M(sc, GetDisplayName, 0), E_POINTER);
    is(f, "GetIconPath(NULL) (D519)", (unsigned)M(sc, GetIconPath, 0), E_POINTER);
    is(f, "Register NULL", (unsigned)M(sc, RegisterAudioSessionNotification, 0), E_POINTER);
    is(f, "Unregister NULL", (unsigned)M(sc, UnregisterAudioSessionNotification, 0), E_POINTER);
    // IAudioSessionControl2 (D489 item 6).
    LPWSTR id = 0, inst = 0;
    is(f, "GetSessionIdentifier", (unsigned)M(sc2, GetSessionIdentifier, &id), S_OK);
    is(f, "GetSessionInstanceIdentifier", (unsigned)M(sc2, GetSessionInstanceIdentifier, &inst), S_OK);
    yes(f, "the identifier is a prefix of the instance identifier", wprefix(id, inst));
    unsigned i = 0;
    for (; id && id[i] && i + 1 < 512; i++)
        ident_[i] = id[i];
    ident_[i] = 0;
    co_free(id);
    co_free(inst);
    DWORD pid = 0;
    is(f, "GetProcessId", (unsigned)M(sc2, GetProcessId, &pid), S_OK);
    is(f, "the program's process id", pid, GetCurrentProcessId());
    is(f, "IsSystemSoundsSession", (unsigned)M(sc2, IsSystemSoundsSession), S_FALSE);
    is(f, "SetDuckingPreference", (unsigned)M(sc2, SetDuckingPreference, TRUE), S_OK);
    // The session manager (D489 item 8).
    IAudioSessionManager2 *sm = PAT;
    is(f, "Activate(IAudioSessionManager2)",
       (unsigned)M(sink_, Activate, &g_iid_sessmgr2, CLSCTX_ALL, 0, (void **)&sm), S_OK);
    if (live(sm)) {
        IUnknown *m1 = 0;
        is(f, "QI IAudioSessionManager", (unsigned)M(sm, QueryInterface, &g_iid_sessmgr, (void **)&m1), S_OK);
        yes(f, "the same manager", (void *)m1 == (void *)sm);
        rel(m1);
        IAudioSessionControl *d = PAT;
        is(f, "GetAudioSessionControl(NULL)", (unsigned)M(sm, GetAudioSessionControl, 0, 0, &d), S_OK);
        IAudioSessionControl2 *d2 = 0;
        if (live(d) && M(d, QueryInterface, &g_iid_session2, (void **)&d2) == S_OK) {
            LPWSTR x = 0;
            M(d2, GetSessionIdentifier, &x);
            yes(f, "GUID_NULL names the client's default session", weq(x, ident_));
            co_free(x);
            rel(d2);
        }
        rel(d);
        IAudioSessionControl *o = PAT;
        is(f, "GetAudioSessionControl(another GUID)",
           (unsigned)M(sm, GetAudioSessionControl, &g_other_session, 0, &o), S_OK);
        IAudioSessionControl2 *o2 = 0;
        if (live(o) && M(o, QueryInterface, &g_iid_session2, (void **)&o2) == S_OK) {
            LPWSTR x = 0;
            M(o2, GetSessionIdentifier, &x);
            yes(f, "another session", x && !weq(x, ident_));
            co_free(x);
            AudioSessionState os = (AudioSessionState)77;
            M(o2, GetState, &os);
            is(f, "a session without a stream is inactive (D517)", os, AudioSessionStateInactive);
            rel(o2);
        }
        rel(o);
        ISimpleAudioVolume *v2 = PAT;
        is(f, "GetSimpleAudioVolume(NULL)", (unsigned)M(sm, GetSimpleAudioVolume, 0, FALSE, &v2), S_OK);
        if (live(v2)) {
            M(sv_, SetMasterVolume, 0.75f, 0);
            float x = 0;
            M(v2, GetMasterVolume, &x);
            yes(f, "the same session's volume", x == 0.75f);
            M(sv_, SetMasterVolume, 1.0f, 0);
            rel(v2);
        }
        is(f, "GetAudioSessionControl NULL out", (unsigned)M(sm, GetAudioSessionControl, 0, 0, 0), E_POINTER);
        IAudioSessionEnumerator *e = PAT;
        HRESULT he = M(sm, GetSessionEnumerator, &e);
        if (native_) {
            // Windows gives one (r4); minwine leaves it out (D489 item 8).
            observe_hex("session-enumerator", (unsigned)he);
            rel(e);
        } else {
            is(f, "GetSessionEnumerator is left out (D489 item 8)", (unsigned)he, E_NOTIMPL);
            yes(f, "NULL for it", e == 0);
        }
        M(sm, Release);
    }
    rel(sc2);
    M(sc, Release);
    M(c, Release);
    co_free(mix);
}

// ------------------------------------------------------------ events

typedef struct {
    IAudioSessionEventsVtbl *lpVtbl;
    volatile LONG refs, calls, simple, channel, state, name, disconnected, off_thread;
    float level;
    BOOL mute;
    DWORD changed, count, last_state;
    float levels[2];
    GUID ctx;
    int has_ctx, name_ok;
    HANDLE ev;
} Events;

static void got(Events *e, LPCGUID ctx) {
    e->has_ctx = ctx != 0;
    if (ctx)
        e->ctx = *ctx;
    if (GetCurrentThreadId() != main_tid_)
        InterlockedIncrement(&e->off_thread);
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
static HRESULT STDMETHODCALLTYPE e_name(IAudioSessionEvents *t, LPCWSTR n, LPCGUID ctx) {
    Events *e = (Events *)t;
    e->name_ok = weq_ascii(n, "minwine session");
    InterlockedIncrement(&e->name);
    got(e, ctx);
    return S_OK;
}
static HRESULT STDMETHODCALLTYPE e_icon(IAudioSessionEvents *t, LPCWSTR n, LPCGUID ctx) {
    (void)n;
    got((Events *)t, ctx);
    return S_OK;
}
static HRESULT STDMETHODCALLTYPE e_simple(IAudioSessionEvents *t, float level, BOOL mute, LPCGUID ctx) {
    Events *e = (Events *)t;
    e->level = level;
    e->mute = mute;
    InterlockedIncrement(&e->simple);
    got(e, ctx);
    return S_OK;
}
static HRESULT STDMETHODCALLTYPE e_channel(IAudioSessionEvents *t, DWORD count, float *levels, DWORD changed,
                                           LPCGUID ctx) {
    Events *e = (Events *)t;
    e->count = count;
    e->changed = changed;
    if (count >= 2) {
        e->levels[0] = levels[0];
        e->levels[1] = levels[1];
    }
    InterlockedIncrement(&e->channel);
    got(e, ctx);
    return S_OK;
}
static HRESULT STDMETHODCALLTYPE e_group(IAudioSessionEvents *t, LPCGUID g, LPCGUID ctx) {
    (void)g;
    got((Events *)t, ctx);
    return S_OK;
}
static HRESULT STDMETHODCALLTYPE e_state(IAudioSessionEvents *t, AudioSessionState s) {
    Events *e = (Events *)t;
    e->last_state = s;
    InterlockedIncrement(&e->state);
    got(e, 0);
    return S_OK;
}
static HRESULT STDMETHODCALLTYPE e_disc(IAudioSessionEvents *t, AudioSessionDisconnectReason r) {
    (void)r;
    Events *e = (Events *)t;
    InterlockedIncrement(&e->disconnected);
    got(e, 0);
    return S_OK;
}
static IAudioSessionEventsVtbl events_vt_ = {e_qi,     e_add,     e_rel,   e_name, e_icon,
                                             e_simple, e_channel, e_group, e_state, e_disc};

/// Wait for `*counter` to pass `from`, within 2 s.
static int wait_for(Events *e, volatile LONG *counter, LONG from) {
    for (unsigned i = 0; i < 40 && *counter <= from; i++)
        WaitForSingleObject(e->ev, 50);
    return *counter > from;
}

static void family_events(void) {
    Family *f = &events_;
    static Events e = {&events_vt_, 1};
    e.ev = CreateEventW(0, FALSE, FALSE, 0);
    IAudioSessionEvents *ne = (IAudioSessionEvents *)&e;
    IAudioClient *c = mkclient();
    WAVEFORMATEX *mix = 0;
    if (!c || M(c, GetMixFormat, &mix) != S_OK) {
        fail(f, "a client", 0, 1);
        rel(c);
        return;
    }
    is(f, "Initialize", (unsigned)M(c, Initialize, AUDCLNT_SHAREMODE_SHARED, SF_EVENT, 0, 0, mix, 0), S_OK);
    HANDLE cev = CreateEventW(0, FALSE, FALSE, 0);
    M(c, SetEventHandle, cev);
    IAudioSessionControl *sc = 0;
    ISimpleAudioVolume *sv = 0;
    IChannelAudioVolume *cv = 0;
    M(c, GetService, &g_iid_session, (void **)&sc);
    M(c, GetService, &g_iid_simplevol, (void **)&sv);
    M(c, GetService, &g_iid_chanvol, (void **)&cv);
    if (!sc || !sv || !cv) {
        fail(f, "the session objects", 0, 1);
        goto done;
    }
    is(f, "Unregister one never registered", (unsigned)M(sc, UnregisterAudioSessionNotification, ne), E_NOTFOUND_);
    is(f, "Register", (unsigned)M(sc, RegisterAudioSessionNotification, ne), S_OK);
    is(f, "Register calls AddRef (D489 item 6)", (unsigned)e.refs, 2);
    LONG s0 = e.simple;
    is(f, "SetMasterVolume(0.5, ctx)", (unsigned)M(sv, SetMasterVolume, 0.5f, &g_ctx_a), S_OK);
    yes(f, "OnSimpleVolumeChanged within 2 s", wait_for(&e, &e.simple, s0));
    yes(f, "its level and mute", e.level == 0.5f && e.mute == FALSE);
    yes(f, "its context's value", e.has_ctx && geq(&e.ctx, &g_ctx_a, sizeof e.ctx));
    s0 = e.simple;
    is(f, "the same level again", (unsigned)M(sv, SetMasterVolume, 0.5f, &g_ctx_a), S_OK);
    // D519: an event for an unchanged level too (r5 `sess2-events-same-level
    // 2`).
    yes(f, "an event for the same level (D519)", wait_for(&e, &e.simple, s0));
    Sleep(300);
    if (native_) {
        // r4: three more after three; r5: two more after two (D519: minwine
        // calls once).
        observe_hex("events-simple-before-same-level", (unsigned)s0);
        observe_hex("events-simple-after-same-level", (unsigned)e.simple);
    } else {
        is(f, "one event per call (D519)", (unsigned)e.simple, (unsigned)s0 + 1);
    }
    s0 = e.simple;
    is(f, "SetMasterVolume(1.0, NULL)", (unsigned)M(sv, SetMasterVolume, 1.0f, 0), S_OK);
    yes(f, "OnSimpleVolumeChanged again", wait_for(&e, &e.simple, s0));
    Sleep(300);
    yes(f, "a context pointer for a NULL one (D519)", e.has_ctx);
    static const GUID zero_ctx;
    if (native_)
        observe_hex("events-null-context-value-null", (unsigned)geq(&e.ctx, &zero_ctx, sizeof e.ctx));
    else
        yes(f, "GUID_NULL for a NULL context (D519)", geq(&e.ctx, &zero_ctx, sizeof e.ctx));
    LONG c0 = e.channel;
    is(f, "SetChannelVolume(1, 0.5, ctx)", (unsigned)M(cv, SetChannelVolume, 1, 0.5f, &g_ctx_b), S_OK);
    yes(f, "OnChannelVolumeChanged within 2 s", wait_for(&e, &e.channel, c0));
    yes(f, "its count, channel and levels", e.count == 2 && e.changed == 1 && e.levels[1] == 0.5f);
    yes(f, "its context", e.has_ctx && geq(&e.ctx, &g_ctx_b, sizeof e.ctx));
    c0 = e.channel;
    float all[2] = {1.0f, 1.0f};
    is(f, "SetAllVolumes", (unsigned)M(cv, SetAllVolumes, 2, all, 0), S_OK);
    yes(f, "OnChannelVolumeChanged for all", wait_for(&e, &e.channel, c0));
    is(f, "ChangedChannel (DWORD)-1", e.changed, 0xFFFFFFFFu);
    LONG n0 = e.name;
    is(f, "SetDisplayName", (unsigned)M(sc, SetDisplayName, L"minwine session", 0), S_OK);
    yes(f, "OnDisplayNameChanged within 2 s", wait_for(&e, &e.name, n0));
    yes(f, "the new name", e.name_ok);
    LPWSTR nm = 0;
    M(sc, GetDisplayName, &nm);
    yes(f, "GetDisplayName reads it back", weq_ascii(nm, "minwine session"));
    co_free(nm);
    is(f, "SetGroupingParam", (unsigned)M(sc, SetGroupingParam, &g_group, 0), S_OK);
    LONG t0 = e.state;
    is(f, "Start", (unsigned)M(c, Start), S_OK);
    yes(f, "OnStateChanged at Start", wait_for(&e, &e.state, t0));
    is(f, "active", e.last_state, AudioSessionStateActive);
    t0 = e.state;
    is(f, "Stop", (unsigned)M(c, Stop), S_OK);
    yes(f, "OnStateChanged at Stop", wait_for(&e, &e.state, t0));
    is(f, "inactive", e.last_state, AudioSessionStateInactive);
    yes(f, "every callback on another thread (D490)", e.off_thread == e.calls && e.calls > 0);
    is(f, "Unregister", (unsigned)M(sc, UnregisterAudioSessionNotification, ne), S_OK);
    is(f, "Unregister calls Release", (unsigned)e.refs, 1);
    LONG all0 = e.calls;
    M(sv, SetMasterVolume, 0.25f, &g_ctx_a);
    M(cv, SetChannelVolume, 0, 0.5f, 0);
    Sleep(300);
    is(f, "no callback after Unregister returned", (unsigned)e.calls, (unsigned)all0);
    is(f, "Unregister again", (unsigned)M(sc, UnregisterAudioSessionNotification, ne), E_NOTFOUND_);
    M(sv, SetMasterVolume, 1.0f, 0);
    M(cv, SetChannelVolume, 0, 1.0f, 0);
done:
    rel(cv);
    rel(sv);
    rel(sc);
    M(c, Release);
    co_free(mix);
    CloseHandle(cev);
    CloseHandle(e.ev);
}

static DWORD WINAPI run_families(void *arg) {
    (void)arg;
    main_tid_ = GetCurrentThreadId();
    is(&tone_, "families' MTA", (unsigned)co_init(0, COINIT_MULTITHREADED), S_OK);
    IMMDeviceEnumerator *e = PAT;
    co_create(&g_clsid_enum, 0, CLSCTX_INPROC_SERVER, &g_iid_enum, (void **)&e);
    if (!live(e)) {
        fail(&tone_, "an enumerator", 0, 1);
        return 0;
    }
    enum_ = e;
    IMMDeviceCollection *col = 0;
    if (M(enum_, EnumAudioEndpoints, eRender, DEVICE_STATE_ACTIVE, &col) == S_OK && col) {
        UINT n = 0;
        M(col, GetCount, &n);
        for (UINT i = 0; i < n && !sink_; i++) {
            IMMDevice *d = 0;
            if (M(col, Item, i, &d) != S_OK || !d)
                continue;
            PROPVARIANT v;
            if (weq_ascii(friendly(d, &v), "minwine test sink"))
                sink_ = d;
            else
                M(d, Release);
            pv_clear(&v);
        }
        M(col, Release);
    }
    if (native_ && !sink_ && M(enum_, GetDefaultAudioEndpoint, eRender, eConsole, &sink_) != S_OK)
        sink_ = 0;
    if (native_ && !sink_)
        native_skip_ = ": skipped native no-default-render\n";
    else
        yes(&tone_, native_ ? "a render default" : "minwine test sink", sink_ != 0);
    if (sink_) {
        family_tone();
        family_objects();
        family_events();
    }
    rel(cv_);
    rel(sv_);
    rel(sink_);
    rel(enum_);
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
        out("FAIL tone ole32 functions missing\nm9 wasapi session: fail\n");
        ExitProcess(1);
    }
    HANDLE t = CreateThread(0, 0, run_families, 0, 0, 0);
    if (t) {
        if (WaitForSingleObject(t, 50000) != WAIT_OBJECT_0)
            fail(&events_, "the families finished within 50 s", 0, 1);
        CloseHandle(t);
    } else {
        fail(&tone_, "families' thread", 0, 1);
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
    out(total ? "m9 wasapi session: fail\n" : "m9 wasapi session: pass\n");
    ExitProcess(total > 255 ? 255 : total);
}
