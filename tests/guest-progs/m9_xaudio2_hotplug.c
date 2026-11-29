// level: kernel32-only
// cflags: -ffreestanding -fno-builtin -fms-extensions -Wno-c23-extensions -D_WIN32_WINNT=0x0A00
//
// M9 Task 34 slice 6 (D550 item 2, D561): XAudio2 2.9 when its device goes
// and when the default moves, through our xaudio2_9.dll, self-checking
// (oracle = no). Microsoft's pages state that XAUDIO2_E_DEVICE_INVALIDATED
// means the audio device became unusable (unplugged or the like) and that
// IXAudio2EngineCallback::OnCriticalError reports an error after which
// XAudio2 must be torn down and made again; what calls answer afterwards,
// and whether a default-following engine reports anything when the
// default moves, are not observed on Windows (no hotplug on the native
// runner, D477 item 2): those checks are minwine's decisions (D561), not
// Windows' observed behaviour. The program has no native mode.
//
// Case m9_xaudio2_hotplug runs it under the audio-loopback profile (D470,
// D476) with `audio-hotplug` and `audio-default` (D491, D495): `minwine
// hotplug sink` is added at 1000 ms and removed at 2500 ms, added again at
// 4500 ms, made the default at 5200 ms, the test sink made the default
// again at 7200 ms, and removed at 9600 ms. Families:
// - loss: two engines on the hotplug sink's endpoint ID (fixed clients).
//   When it goes, each registered engine callback gets OnCriticalError
//   (XAUDIO2_E_DEVICE_INVALIDATED) once, off the program's thread; no pass
//   runs afterwards; StartEngine answers XAUDIO2_E_DEVICE_INVALIDATED;
//   GetState, DestroyVoice and Release still work, in bounded time. The
//   second engine is released from inside its OnCriticalError.
// - follow: an engine made with the default device (a virtual client that
//   follows the default) plays left 440 Hz at 0.5 for 1 s at 3.2 s (to the
//   test sink), left 550 Hz at 5.8 s (to the hotplug sink, the default
//   then: the test sink stays silent) and left 660 Hz at 8.0 s (back on
//   the test sink); it gets no OnCriticalError and keeps its passes.
// xtask records the test sink's monitor and checks the 440 and 660 Hz
// tones and the silence around them. Each family prints "<family>: ok" or
// "FAIL <family> <what> <got>", then "m9 xaudio2 hotplug: pass|fail"; the
// exit code is the failures. IDs, pointers and times are compared, never
// printed.

#include "k32.h"
#include <mmdeviceapi.h>
#include <propsys.h>
#include <xaudio2.h>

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

#define M(p, f, ...) ((p)->lpVtbl->f((p), ##__VA_ARGS__))
#define RATE 48000
#define DEVICE_INVALIDATED ((HRESULT)0x88960004)

static const GUID g_clsid_enum = {0xBCDE0395, 0xE52F, 0x467C, {0x8E, 0x3D, 0xC4, 0x57, 0x92, 0x91, 0x69, 0x2E}};
static const GUID g_iid_enum = {0xA95664D2, 0x9614, 0x4F35, {0xA7, 0x46, 0xDE, 0x8D, 0xB6, 0x36, 0x17, 0xE6}};
static const PROPERTYKEY k_friendly = {{0xa45c254e, 0xdf1c, 0x4efd, {0x80, 0x20, 0x67, 0xd1, 0x46, 0xa8, 0x50, 0xe0}}, 14};

typedef HRESULT(WINAPI *create_fn)(IXAudio2 **, UINT32, XAUDIO2_PROCESSOR);
typedef HRESULT(WINAPI *co_init_fn)(void *, DWORD);
typedef HRESULT(WINAPI *co_create_fn)(REFCLSID, IUnknown *, DWORD, REFIID, void **);
typedef void(WINAPI *co_free_fn)(void *);
typedef HRESULT(WINAPI *pv_clear_fn)(PROPVARIANT *);
static create_fn create_;
static co_create_fn co_create_;
static co_free_fn co_free_;
static pv_clear_fn pv_clear_;
static int failures, fam_failures;
static const char *fam_;
static ULONGLONG t0_;
static DWORD main_tid_;

static void begin(const char *f) {
    fam_ = f;
    fam_failures = 0;
}

static void eq(const char *what, long long got, long long want) {
    if (got == want)
        return;
    failures++;
    fam_failures++;
    out("FAIL ");
    out(fam_);
    out(" ");
    out(what);
    out(" ");
    dec(got);
    out("\n");
}

#define EQ(w, g, v) eq(w, (long long)(g), (long long)(v))
#define HR(w, g, v) eq(w, (long long)(unsigned)(g), (long long)(unsigned)(v))
#define YES(w, c) eq(w, (c) ? 1 : 0, 1)

static void end(void) {
    if (!fam_failures) {
        out(fam_);
        out(": ok\n");
    }
}

static void at_ms(ULONGLONG ms) {
    while (GetTickCount64() - t0_ < ms)
        Sleep(1);
}

static double sine(double x) {
    const double pi = 3.14159265358979323846;
    while (x > pi)
        x -= 2 * pi;
    while (x < -pi)
        x += 2 * pi;
    double t = x, s = x;
    for (int n = 1; n < 12; n++) {
        t *= -x * x / ((2 * n) * (2 * n + 1));
        s += t;
    }
    return s;
}

static short silence_[RATE / 2];
static short tones_[3][RATE];  // 440, 550 and 660 Hz at 0.5, 1 s, mono

static void make_tones(void) {
    static const double hz[3] = {440, 550, 660};
    for (int k = 0; k < 3; k++)
        for (int i = 0; i < RATE; i++) {
            double v = 0.5 * 32767 * sine(2 * 3.14159265358979323846 * hz[k] * i / RATE);
            tones_[k][i] = (short)(v < 0 ? v - 0.5 : v + 0.5);
        }
}

static WAVEFORMATEX pcm16(void) {
    WAVEFORMATEX f = {WAVE_FORMAT_PCM, 1, RATE, RATE * 2u, 2, 16, 0};
    return f;
}

// ------------------------------------------------------------ engine callbacks

typedef struct {
    IXAudio2EngineCallback iface;
    volatile LONG passes, errors, error_off_thread, late;
    volatile HRESULT error;
    volatile LONG passes_at_error;
    IXAudio2 *release;  // released from OnCriticalError
    volatile LONG closed;
    HANDLE ev;
} ECB;

static void WINAPI e_start(IXAudio2EngineCallback *i) {
    ECB *e = (ECB *)i;
    InterlockedIncrement(&e->passes);
    if (e->closed)
        InterlockedIncrement(&e->late);
}
static void WINAPI e_end(IXAudio2EngineCallback *i) {
    ECB *e = (ECB *)i;
    if (e->closed)
        InterlockedIncrement(&e->late);
}
static void WINAPI e_error(IXAudio2EngineCallback *i, HRESULT h) {
    ECB *e = (ECB *)i;
    if (e->closed)
        InterlockedIncrement(&e->late);
    e->error = h;
    e->passes_at_error = e->passes;
    if (GetCurrentThreadId() != main_tid_)
        InterlockedIncrement(&e->error_off_thread);
    InterlockedIncrement(&e->errors);
    if (e->release) {
        IXAudio2 *x = e->release;
        e->release = 0;
        M(x, Release);
        e->closed = 1;
    }
    SetEvent(e->ev);
}
static IXAudio2EngineCallbackVtbl ecb_vtbl_ = {e_start, e_end, e_error};

static void ecb_init(ECB *e) {
    memset(e, 0, sizeof *e);
    e->iface.lpVtbl = &ecb_vtbl_;
    e->ev = CreateEventW(0, TRUE, FALSE, 0);
}

// ------------------------------------------------------------ endpoints

static IMMDeviceEnumerator *enum_;

static int weq_ascii(const WCHAR *a, const char *b) {
    if (!a)
        return 0;
    unsigned i = 0;
    for (; a[i] && b[i] && a[i] == (WCHAR)(unsigned char)b[i]; i++)
        ;
    return a[i] == 0 && b[i] == 0;
}

/// The active render endpoint named `minwine hotplug sink`: its ID into
/// `id` (64 units).
static int find_hotplug(WCHAR *id) {
    IMMDeviceCollection *c = 0;
    if (M(enum_, EnumAudioEndpoints, eRender, DEVICE_STATE_ACTIVE, &c) != S_OK || !c)
        return 0;
    UINT n = 0;
    M(c, GetCount, &n);
    int found = 0;
    for (UINT i = 0; i < n && !found; i++) {
        IMMDevice *d = 0;
        if (M(c, Item, i, &d) != S_OK || !d)
            continue;
        IPropertyStore *s = 0;
        PROPVARIANT v;
        memset(&v, 0, sizeof v);
        if (M(d, OpenPropertyStore, STGM_READ, &s) == S_OK && s) {
            if (M(s, GetValue, &k_friendly, &v) == S_OK && v.vt == VT_LPWSTR &&
                weq_ascii(v.pwszVal, "minwine hotplug sink")) {
                LPWSTR w = 0;
                if (M(d, GetId, &w) == S_OK && w) {
                    unsigned k = 0;
                    for (; w[k] && k + 1 < 64; k++)
                        id[k] = w[k];
                    id[k] = 0;
                    co_free_(w);
                    found = 1;
                }
            }
            pv_clear_(&v);
            M(s, Release);
        }
        M(d, Release);
    }
    M(c, Release);
    return found;
}

// ------------------------------------------------------------ families

static ECB lost_[2], released_, follow_;
static IXAudio2 *fx_;
static IXAudio2SourceVoice *fs_;

/// The default-following engine (follow), made first so it sits on the
/// test sink before anything moves.
static void follow_setup(void) {
    fx_ = 0;
    if (create_(&fx_, 0, XAUDIO2_DEFAULT_PROCESSOR) != S_OK || !fx_)
        return;
    IXAudio2MasteringVoice *m = 0;
    if (M(fx_, CreateMasteringVoice, &m, 0, 0, 0, 0, 0, AudioCategory_GameEffects) != S_OK || !m)
        return;
    ecb_init(&follow_);
    M(fx_, RegisterForCallbacks, &follow_.iface);
    WAVEFORMATEX f = pcm16();
    if (M(fx_, CreateSourceVoice, &fs_, &f, 0, 2.0f, 0, 0, 0) == S_OK && fs_) {
        float mx[2] = {1.0f, 0.0f};
        M((IXAudio2Voice *)fs_, SetOutputMatrix, 0, 1, 2, mx, 0);
        M(fs_, Start, 0, 0);
    }
}

static void play(int k, ULONGLONG at) {
    XAUDIO2_BUFFER b;
    memset(&b, 0, sizeof b);
    b.AudioBytes = sizeof tones_[k];
    b.pAudioData = (const BYTE *)tones_[k];
    at_ms(at);
    if (fs_)
        M(fs_, SubmitSourceBuffer, &b, 0);
}

static void family_loss(void) {
    begin("loss");
    WCHAR id[64];
    int found = 0;
    while (!found && GetTickCount64() - t0_ < 2300) {
        found = find_hotplug(id);
        if (!found)
            Sleep(50);
    }
    YES("hotplug-sink-found", found);
    if (!found) {
        end();
        return;
    }
    IXAudio2 *x = 0, *r = 0;
    IXAudio2MasteringVoice *m = 0, *rm = 0;
    HR("create", create_(&x, 0, XAUDIO2_DEFAULT_PROCESSOR), S_OK);
    HR("create-2", create_(&r, 0, XAUDIO2_DEFAULT_PROCESSOR), S_OK);
    if (!x || !r) {
        end();
        return;
    }
    HR("master", M(x, CreateMasteringVoice, &m, 0, 0, 0, id, 0, AudioCategory_GameEffects), S_OK);
    HR("master-2", M(r, CreateMasteringVoice, &rm, 0, 0, 0, id, 0, AudioCategory_GameEffects), S_OK);
    ecb_init(&lost_[0]);
    ecb_init(&lost_[1]);
    ecb_init(&released_);
    released_.release = r;
    HR("register-1", M(x, RegisterForCallbacks, &lost_[0].iface), S_OK);
    HR("register-2", M(x, RegisterForCallbacks, &lost_[1].iface), S_OK);
    HR("register-r", M(r, RegisterForCallbacks, &released_.iface), S_OK);
    WAVEFORMATEX f = pcm16();
    IXAudio2SourceVoice *s = 0;
    HR("source", M(x, CreateSourceVoice, &s, &f, 0, 2.0f, 0, 0, 0), S_OK);
    if (s) {
        XAUDIO2_BUFFER b;
        memset(&b, 0, sizeof b);
        b.AudioBytes = sizeof silence_;
        b.pAudioData = (const BYTE *)silence_;
        b.LoopCount = XAUDIO2_LOOP_INFINITE;
        M(s, SubmitSourceBuffer, &b, 0);
        M(s, Start, 0, 0);
    }
    Sleep(200);
    YES("passes-before", lost_[0].passes > 0);
    // The sink goes at 2500 ms on the case clock.
    HANDLE evs[3] = {lost_[0].ev, lost_[1].ev, released_.ev};
    EQ("errors-within-3s", WaitForMultipleObjects(3, evs, TRUE, 3000), WAIT_OBJECT_0);
    Sleep(300);
    for (int i = 0; i < 2; i++) {
        EQ("error-once", lost_[i].errors, 1);
        HR("error-code", lost_[i].error, DEVICE_INVALIDATED);
        EQ("error-off-thread", lost_[i].error_off_thread, 1);
        EQ("no-pass-after", lost_[i].passes, lost_[i].passes_at_error);
    }
    EQ("r-error-once", released_.errors, 1);
    EQ("r-late", released_.late, 0);
    HR("startengine", M(x, StartEngine), DEVICE_INVALIDATED);
    if (s) {
        XAUDIO2_VOICE_STATE st;
        memset(&st, 0xcc, sizeof st);
        M(s, GetState, &st, 0);
        EQ("state-queued", st.BuffersQueued, 1);
        M(s, DestroyVoice);
    }
    ULONGLONG t = GetTickCount64();
    M(m, DestroyVoice);
    EQ("release", M(x, Release), 0);
    YES("teardown-bounded-2s", GetTickCount64() - t < 2000);
    lost_[0].closed = lost_[1].closed = 1;
    Sleep(100);
    EQ("late", lost_[0].late + lost_[1].late + released_.late, 0);
    end();
}

static void family_follow(void) {
    begin("follow");
    YES("setup", fs_ != 0);
    play(0, 3200);   // to the test sink
    Sleep(1200);
    LONG before = follow_.passes;
    play(1, 5800);   // the hotplug sink is the default now
    Sleep(1200);
    LONG during = follow_.passes;
    play(2, 8000);   // back on the test sink
    Sleep(1300);
    LONG after = follow_.passes;
    YES("passes-while-moved", during > before);
    YES("passes-after", after > during);
    EQ("no-critical-error", follow_.errors, 0);
    if (fs_)
        M(fs_, DestroyVoice);
    if (fx_)
        EQ("release", M(fx_, Release), 0);
    follow_.closed = 1;
    end();
}

void entry(void) {
    t0_ = GetTickCount64();
    main_tid_ = GetCurrentThreadId();
    make_tones();
    HMODULE ole32 = LoadLibraryW(L"ole32.dll");
    co_init_fn co_init = ole32 ? (co_init_fn)(void *)GetProcAddress(ole32, "CoInitializeEx") : 0;
    co_create_ = ole32 ? (co_create_fn)(void *)GetProcAddress(ole32, "CoCreateInstance") : 0;
    co_free_ = ole32 ? (co_free_fn)(void *)GetProcAddress(ole32, "CoTaskMemFree") : 0;
    pv_clear_ = ole32 ? (pv_clear_fn)(void *)GetProcAddress(ole32, "PropVariantClear") : 0;
    HMODULE xa = LoadLibraryW(L"xaudio2_9.dll");
    create_ = xa ? (create_fn)(void *)GetProcAddress(xa, "XAudio2Create") : 0;
    if (!create_ || !co_init || !co_create_ || !co_free_ || !pv_clear_ || co_init(0, COINIT_MULTITHREADED) != S_OK ||
        co_create_(&g_clsid_enum, 0, CLSCTX_ALL, &g_iid_enum, (void **)&enum_) != S_OK) {
        out("FAIL setup\nm9 xaudio2 hotplug: fail\n");
        ExitProcess(1);
    }
    follow_setup();
    family_loss();
    family_follow();
    out(failures ? "m9 xaudio2 hotplug: fail\n" : "m9 xaudio2 hotplug: pass\n");
    ExitProcess(failures > 255 ? 255 : failures);
}
