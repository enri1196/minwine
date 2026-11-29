// level: kernel32-only
// cflags: -ffreestanding -fno-builtin -fms-extensions -Wno-c23-extensions -D_WIN32_WINNT=0x0A00
//
// M9 Task 32 slice 4 (D483 to D487; the fixture's rules are D487, updated by
// D492 item 4): WASAPI's
// shared-mode render half through COM only, self-checking (oracle = no:
// Wine's mmdevapi is not Windows', and the native probe m9_wasapi_probe
// has not run yet, D477 item 2). It checks what Microsoft's pages state and
// what D483 to D486 decided; points those entries mark "to check" are
// minwine's decisions, never Windows' observed behaviour.
//
// Case m9_wasapi runs it under the audio-loopback profile (D470, D476),
// inside the profile's own PipeWire instance, whose render default is
// `minwine test sink`. xtask records the sink's monitor and checks two
// tones: left 880 Hz at 0.5 (written at 1.0 by a 48000 Hz float client
// whose left stream volume is 0.5), then right 1320 Hz at 0.25 (written by
// a 44100 Hz 16-bit client through AUTOCONVERTPCM); each client's other
// channel is silent.
//
// Families: activate, format, initialize, buffer, tone, convert, release.
// Each prints "<family>: ok" or "FAIL <family> <detail>" (the first
// failure's detail), then "m9 wasapi: pass|fail"; the exit code is the
// failures (at most 255). Names, pointers, times and counts are compared,
// never printed. ole32 is loaded at run time and its functions found with
// GetProcAddress. Every wait is on the client's event (D485): no timer
// paces the refill.
//
// D517 (native run r4 46186161982, VB-CABLE's endpoints): an unknown
// IsFormatSupported mode and exclusive-mode Initialize are
// AUDCLNT_E_UNSUPPORTED_FORMAT; an unknown stream flag
// AUDCLNT_E_INVALID_STREAM_FLAG, SRC_DEFAULT_QUALITY alone and a negative
// duration E_INVALIDARG; GetBuffer(0) writes NULL; a second SetEventHandle
// is E_UNEXPECTED; GetService gives the same render client while it lives
// and E_INVALIDARG for IAudioClockAdjustment; the client answers
// IAgileObject; GetCharacteristics is 1; GetDevicePosition is S_OK before
// Start. Windows accepts the loopback flag on a render endpoint, which
// minwine leaves out (D477 item 1): natively the program observes that
// answer ("observe initialize-loopback <hr>") and goes on with a fresh
// client, so the checks after it see an uninitialised one as under
// minwine; natively the stream latency is observed, not checked (VB-CABLE
// reports 0).
//
// D519 (native run r5 46196453484): Reset is S_OK on a fresh stream and
// again after a Reset. Natively the loopback flag is no longer tried in the
// initialize family: r5's client, activated from the same IMMDevice right
// after a loopback client was released, answered AUDCLNT_E_DEVICE_INVALIDATED
// from GetStreamLatency and AUDCLNT_E_NOT_INITIALIZED from GetService for
// ISimpleAudioVolume and IAudioClockAdjustment (as r4's loopback client
// itself did), a state minwine never reaches (loopback is refused, D477
// item 1). The loopback answer is observed last ("observe
// initialize-loopback"), followed by what a fresh client of the same device
// answers ("observe after-loopback-*").
//
// D522 (native run r6 46200099519): r6 refuted D519's reading. A fresh
// client after the loopback one answers as minwine does; r4 to r6's four
// lines came from the checked client itself, on which six Initialize calls
// had been refused before its 200 ms Initialize (Microsoft: after a failed
// Initialize, release the client and activate a new one). The initialize
// family now checks a client no refusal touched; the refusals run last
// ("refused", part of the initialize family) on a client of their own,
// whose later answers, and those of the client activated after it, are
// checked under minwine and observed natively ("observe refused-then-*",
// "observe refused-next-*").
//
// D524 (native run r7 46203353579): r7 refuted D522's reading. The checked
// client, which no refusal touched, gave the same four lines; the probe's
// `refused-state` clients were all clean. The two clients that gave them
// (r7's checked client, `refused-then` in r6 and r7) had both of two things
// no clean client had: calls refused with AUDCLNT_E_NOT_INITIALIZED before
// their Initialize, and a second Initialize after it. Which one does it is
// unexplained (the probe's `fixture-replay` family asks). The initialize
// family now makes those calls on a client of its own, whose answers after
// them are checked under minwine and observed natively ("observe
// again-then-*"), and checks a client that only had Initialize 200 ms.
//
// D526 (native run r8 46205436371, this program's run passed): the probe's
// `fixture-replay` lines settle it. The second Initialize, answered
// AUDCLNT_E_ALREADY_INITIALIZED (with a NULL format too), alone leaves the
// client answering GetStreamLatency AUDCLNT_E_DEVICE_INVALIDATED and
// GetService(ISimpleAudioVolume, IAudioClockAdjustment)
// AUDCLNT_E_NOT_INITIALIZED; the calls refused before Initialize have no
// part in it. minwine reproduces those three answers, so the
// `again-then-*` and `refused-then-*` lines are checks in both modes with
// Windows' answers, and `refused-next-*` checks the next, clean client;
// natively the "observe" lines are still printed.
//
// D527 (native run r9 46243657325, built from 80e65e8): r9 passed (exit 0,
// no differs line), but its "observe" lines printed raw HRESULTs (0x plus
// eight hex digits), which the native-windows replay refuses as absolute
// values, so the case could not claim it. The native output now prints
// relations and names only: the `again-then-*`, `refused-then-*` and
// `refused-next-*` answers are checks alone (a pass records they matched);
// the loopback flag's answers, observed in r4 to r9, are native checks
// (Initialize with SF_LOOPBACK S_OK, r4 to r9; a fresh client after it
// Initialize S_OK, then `after-loopback-*` S_OK, S_OK, E_INVALIDARG as a
// clean client, r6 to r9); the stream latency, still observed, prints as
// "observe stream-latency zero|positive" (VB-CABLE's was zero in r8 and r9).
//
// D528 (native run r10 46244797197, built from 9b6d785, exit 1): r10's one
// differs line was mmdevapi's DllCanUnloadNow at the end, S_FALSE where r4
// to r9 answered S_OK. Natively this program makes the same COM calls in
// the same order as r9's version (slice 14 changed only what it prints) and
// releases everything it made; the answer reads (an inference, cause not
// pinned) as the transient D512 found in m9_mmdevice, and D512 ruled out
// checking Windows' answer at a fixed point. Natively the answer is now
// observed, "observe unload-end s-ok|s-false", and again a second later
// ("unload-end-after-1s"); under minwine the S_OK check stays (D512's
// deterministic rule).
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
G(g_iid_enum, 0xA95664D2, 0x9614, 0x4F35, 0xA7, 0x46, 0xDE, 0x8D, 0xB6, 0x36, 0x17, 0xE6);
G(g_iid_client, 0x1CB9AD4C, 0xDBFA, 0x4c32, 0xB1, 0x78, 0xC2, 0xF5, 0x68, 0xA7, 0x03, 0xB2);
G(g_iid_client2, 0x726778CD, 0xF60A, 0x4EDA, 0x82, 0xDE, 0xE4, 0x76, 0x10, 0xCD, 0x78, 0xAA);
G(g_iid_client3, 0x7ED4EE07, 0x8E67, 0x4CD4, 0x8C, 0x1A, 0x2B, 0x7A, 0x59, 0x87, 0xAD, 0x42);
G(g_iid_render, 0xF294ACFC, 0x3146, 0x4483, 0xA7, 0xBF, 0xAD, 0xDC, 0xA7, 0xC2, 0x60, 0xE2);
G(g_iid_capture, 0xC8ADBD64, 0xE71E, 0x48A0, 0xA4, 0xDE, 0x18, 0x5C, 0x39, 0x5C, 0xD3, 0x17);
G(g_iid_clock, 0xCD63314F, 0x3FBA, 0x4A1B, 0x81, 0x2C, 0xEF, 0x96, 0x35, 0x87, 0x28, 0xE7);
G(g_iid_clock2, 0x6F49FF73, 0x6727, 0x49AC, 0xA0, 0x08, 0xD9, 0x8C, 0xF5, 0xE7, 0x00, 0x48);
G(g_iid_streamvol, 0x93014887, 0x242D, 0x4068, 0x8A, 0x15, 0xCF, 0x5E, 0x93, 0xB9, 0x0F, 0xE3);
G(g_iid_simplevol, 0x87CE5498, 0x68D6, 0x44E5, 0x92, 0x15, 0x6D, 0xA4, 0x7E, 0xF8, 0x83, 0xD8);
G(g_iid_agile, 0x94EA2B94, 0xE9CC, 0x49E0, 0xC0, 0xFF, 0xEE, 0x64, 0xCA, 0x8F, 0x5B, 0x90);
G(g_iid_clockadj, 0xF6E4C0A0, 0x46D9, 0x4FB8, 0xBE, 0x21, 0x57, 0xA3, 0xEF, 0x2B, 0x62, 0x6C);
G(g_iid_random, 0x12345678, 0x1234, 0x5678, 0x9a, 0xbc, 0xde, 0xf0, 0x12, 0x34, 0x56, 0x78);
G(g_sub_float, 0x00000003, 0x0000, 0x0010, 0x80, 0x00, 0x00, 0xaa, 0x00, 0x38, 0x9b, 0x71);
G(g_sub_pcm, 0x00000001, 0x0000, 0x0010, 0x80, 0x00, 0x00, 0xaa, 0x00, 0x38, 0x9b, 0x71);
static const PROPERTYKEY k_friendly = {{0xa45c254e, 0xdf1c, 0x4efd, {0x80, 0x20, 0x67, 0xd1, 0x46, 0xa8, 0x50, 0xe0}}, 14};

#define M(p, f, ...) ((p)->lpVtbl->f((p), ##__VA_ARGS__))
#define PAT ((void *)(ULONG_PTR)0xccccccccccccccccull)
#define SF_EVENT 0x00040000u
#define SF_LOOPBACK 0x00020000u
#define SF_AUTOCONVERT 0x80000000u
#define SF_SRC_DEFAULT 0x08000000u
#define BF_SILENT 2u
#define E_ALREADY_INIT_ ((HRESULT)0x88890002)
#define E_NOT_INIT_ ((HRESULT)0x88890001)
#define E_INVALIDATED_ ((HRESULT)0x88890004)
#define E_WRONG_TYPE_ ((HRESULT)0x88890003)
#define E_NOT_STOPPED_ ((HRESULT)0x88890005)
#define E_TOO_LARGE_ ((HRESULT)0x88890006)
#define E_OUT_OF_ORDER_ ((HRESULT)0x88890007)
#define E_UNSUPPORTED_ ((HRESULT)0x88890008)
#define E_INVALID_SIZE_ ((HRESULT)0x88890009)
#define E_EVENT_NOT_EXPECTED_ ((HRESULT)0x88890011)
#define E_EVENT_NOT_SET_ ((HRESULT)0x88890014)
#define E_INVALID_FLAG_ ((HRESULT)0x88890021)
#define E_UNEXPECTED_ ((HRESULT)0x8000FFFF)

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

static Family activate_ = {"activate"}, format_ = {"format"}, initialize_ = {"initialize"}, buffer_ = {"buffer"},
              tone_ = {"tone"}, convert_ = {"convert"}, release_ = {"release"};
static Family *const families[] = {&activate_, &format_, &initialize_, &buffer_, &tone_, &convert_, &release_};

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

/// "observe <what> <relation>" (natively only): a relation or a name, never
/// a raw value (D527).
static void observe(const char *what, const char *relation) {
    char line[120];
    unsigned k = append(line, 0, sizeof line, "observe ");
    k = append(line, k, sizeof line, what);
    k = append(line, k, sizeof line, " ");
    k = append(line, k, sizeof line, relation);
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

/// HRESULTs, counts and flags as 32-bit values.
static void is(Family *f, const char *what, unsigned long long got, unsigned long long want) {
    if ((unsigned)got != (unsigned)want)
        fail(f, what, (unsigned)got, (unsigned)want);
}

static void is64(Family *f, const char *what, unsigned long long got, unsigned long long want) {
    if (got != want)
        fail(f, what, got, want);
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

static int weq_ascii(const WCHAR *a, const char *b) {
    if (!a)
        return 0;
    unsigned i = 0;
    for (; a[i] && b[i] && a[i] == (WCHAR)(unsigned char)b[i]; i++)
        ;
    return a[i] == 0 && b[i] == 0;
}

static int geq(const void *a, const void *b, unsigned n) {
    const unsigned char *x = a, *y = b;
    for (unsigned i = 0; i < n; i++)
        if (x[i] != y[i])
            return 0;
    return 1;
}

/// QueryPerformanceCounter in 100 ns units, the unit IAudioClock's QPC
/// position uses.
static unsigned long long qpc_hns(void) {
    LARGE_INTEGER v, f;
    QueryPerformanceCounter(&v);
    QueryPerformanceFrequency(&f);
    unsigned long long r = (unsigned long long)v.QuadPart, q = (unsigned long long)f.QuadPart;
    return r / q * 10000000ull + r % q * 10000000ull / q;
}

// ------------------------------------------------------------ helpers

static IMMDeviceEnumerator *mkenum(void) {
    IMMDeviceEnumerator *e = PAT;
    HRESULT h = co_create(&g_clsid_enum, 0, CLSCTX_INPROC_SERVER, &g_iid_enum, (void **)&e);
    return h == S_OK && live(e) ? e : 0;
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

static IMMDeviceEnumerator *enum_;
static IMMDevice *sink_;

static IAudioClient *mkclient(void) {
    IAudioClient *c = PAT;
    HRESULT h = M(sink_, Activate, &g_iid_client, CLSCTX_ALL, 0, (void **)&c);
    return h == S_OK && live(c) ? c : 0;
}

/// A format: plain WAVEFORMATEX (`ext` 0) or WAVEFORMATEXTENSIBLE.
static void mkfmt(WAVEFORMATEXTENSIBLE *x, int ext, int fl, unsigned ch, unsigned rate, unsigned bits, unsigned mask) {
    memset(x, 0, sizeof *x);
    x->Format.wFormatTag = ext ? WAVE_FORMAT_EXTENSIBLE : fl ? WAVE_FORMAT_IEEE_FLOAT : WAVE_FORMAT_PCM;
    x->Format.nChannels = (WORD)ch;
    x->Format.nSamplesPerSec = rate;
    x->Format.wBitsPerSample = (WORD)bits;
    x->Format.nBlockAlign = (WORD)(ch * bits / 8);
    x->Format.nAvgBytesPerSec = rate * x->Format.nBlockAlign;
    if (ext) {
        x->Format.cbSize = 22;
        x->Samples.wValidBitsPerSample = (WORD)bits;
        x->dwChannelMask = mask;
        x->SubFormat = fl ? g_sub_float : g_sub_pcm;
    }
}

static HANDLE event_(void) {
    return CreateEventW(0, FALSE, FALSE, 0);
}

// ------------------------------------------------------------ signals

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

/// Tone A: 48000 Hz float stereo, left 880 Hz at 1.0, right silent, 600 ms.
/// Tone B: 44100 Hz 16-bit stereo, left silent, right 1320 Hz at 0.25,
/// 600 ms. A rotation by a fixed angle per sample, in double.
#define A_RATE 48000
#define A_FRAMES (A_RATE * 600 / 1000)
#define B_RATE 44100
#define B_FRAMES (B_RATE * 600 / 1000)
static float tone_a_[2 * A_FRAMES];
static short tone_b_[2 * B_FRAMES];

static void make_tones(void) {
    double w = 2 * PI * 880 / A_RATE, cw = cosine(w), sw = sine(w), x = 1, y = 0;
    for (int i = 0; i < A_FRAMES; i++) {
        tone_a_[2 * i] = (float)y;
        tone_a_[2 * i + 1] = 0;
        double nx = x * cw - y * sw, ny = y * cw + x * sw;
        x = nx, y = ny;
    }
    w = 2 * PI * 1320 / B_RATE, cw = cosine(w), sw = sine(w), x = 1, y = 0;
    for (int i = 0; i < B_FRAMES; i++) {
        double v = 0.25 * 32767 * y;
        tone_b_[2 * i] = 0;
        tone_b_[2 * i + 1] = (short)(v < 0 ? v - 0.5 : v + 0.5);
        double nx = x * cw - y * sw, ny = y * cw + x * sw;
        x = nx, y = ny;
    }
}

// ------------------------------------------------------------ activate

static void family_activate(void) {
    Family *f = &activate_;
    IAudioClient *c = mkclient();
    yes(f, "Activate(IAudioClient) on the sink", c != 0);
    if (!c)
        return;
    IUnknown *u2 = PAT, *u3 = PAT, *uu = PAT;
    is(f, "QI IAudioClient2", (unsigned)M(c, QueryInterface, &g_iid_client2, (void **)&u2), S_OK);
    is(f, "QI IAudioClient3", (unsigned)M(c, QueryInterface, &g_iid_client3, (void **)&u3), S_OK);
    is(f, "QI IUnknown", (unsigned)M(c, QueryInterface, &g_iid_unknown, (void **)&uu), S_OK);
    yes(f, "one object for the three versions (D483 item 2)", (void *)u2 == (void *)c && (void *)u3 == (void *)c);
    rel(u2);
    rel(u3);
    rel(uu);
    IUnknown *r = PAT;
    is(f, "QI an unknown IID", (unsigned)M(c, QueryInterface, &g_iid_random, (void **)&r), E_NOINTERFACE);
    yes(f, "a refused QI writes NULL", r == 0);
    IUnknown *ag = PAT;
    is(f, "QI IAgileObject (D517)", (unsigned)M(c, QueryInterface, &g_iid_agile, (void **)&ag), S_OK);
    yes(f, "IAgileObject is another pointer (D517)", live(ag) && (void *)ag != (void *)c);
    rel(ag);
    IUnknown *c2 = PAT;
    is(f, "Activate(IAudioClient3)", (unsigned)M(sink_, Activate, &g_iid_client3, CLSCTX_ALL, 0, (void **)&c2), S_OK);
    yes(f, "a new client each time", live(c2) && (void *)c2 != (void *)c);
    rel(c2);
    is(f, "the last Release", M(c, Release), 0);
}

// ------------------------------------------------------------ format

static void family_format(void) {
    Family *f = &format_;
    IAudioClient *c = mkclient();
    if (!c) {
        fail(f, "client", 0, 1);
        return;
    }
    WAVEFORMATEX *m1 = PAT, *m2 = PAT;
    is(f, "GetMixFormat", (unsigned)M(c, GetMixFormat, &m1), S_OK);
    is(f, "GetMixFormat again", (unsigned)M(c, GetMixFormat, &m2), S_OK);
    is(f, "GetMixFormat(NULL)", (unsigned)M(c, GetMixFormat, 0), E_POINTER);
    yes(f, "two fresh blocks", live(m1) && live(m2) && m1 != m2);
    if (live(m1)) {
        WAVEFORMATEXTENSIBLE *x = (WAVEFORMATEXTENSIBLE *)m1;
        is(f, "mix tag EXTENSIBLE", m1->wFormatTag, WAVE_FORMAT_EXTENSIBLE);
        is(f, "mix cbSize", m1->cbSize, 22);
        is(f, "mix channels", m1->nChannels, 2);
        is(f, "mix rate 48000 (D484)", m1->nSamplesPerSec, 48000);
        is(f, "mix bits", m1->wBitsPerSample, 32);
        is(f, "mix block align", m1->nBlockAlign, 8);
        is(f, "mix bytes per second", m1->nAvgBytesPerSec, 384000);
        is(f, "mix valid bits", x->Samples.wValidBitsPerSample, 32);
        is(f, "mix mask FL FR", x->dwChannelMask, 3);
        yes(f, "mix subformat IEEE float", geq(&x->SubFormat, &g_sub_float, 16));
        WAVEFORMATEX *cl = PAT;
        is(f, "the mix format is supported", (unsigned)M(c, IsFormatSupported, AUDCLNT_SHAREMODE_SHARED, m1, &cl),
           S_OK);
        yes(f, "no closest match for it", cl == 0);
        is(f, "exclusive mode", (unsigned)M(c, IsFormatSupported, AUDCLNT_SHAREMODE_EXCLUSIVE, m1, 0),
           E_UNSUPPORTED_);
        is(f, "shared with NULL closest", (unsigned)M(c, IsFormatSupported, AUDCLNT_SHAREMODE_SHARED, m1, 0),
           E_POINTER);
        cl = PAT;
        is(f, "a bad mode (D517)", (unsigned)M(c, IsFormatSupported, (AUDCLNT_SHAREMODE)2, m1, &cl), E_UNSUPPORTED_);
    }
    if (live(m1))
        co_free(m1);
    if (live(m2))
        co_free(m2);
    static WAVEFORMATEXTENSIBLE x;
    mkfmt(&x, 0, 0, 2, 48000, 16, 0);
    x.Format.wFormatTag = 2; // ADPCM
    WAVEFORMATEX *cl = PAT;
    is(f, "ADPCM", (unsigned)M(c, IsFormatSupported, AUDCLNT_SHAREMODE_SHARED, &x.Format, &cl), E_UNSUPPORTED_);
    yes(f, "ADPCM: closest NULL", cl == 0);
    mkfmt(&x, 0, 0, 2, 44100, 16, 0);
    cl = PAT;
    is(f, "44100 Hz 16-bit", (unsigned)M(c, IsFormatSupported, AUDCLNT_SHAREMODE_SHARED, &x.Format, &cl), S_FALSE);
    yes(f, "a fresh closest match", live(cl));
    if (live(cl)) {
        is(f, "closest at the mix rate", cl->nSamplesPerSec, 48000);
        is(f, "closest with the mix channels", cl->nChannels, 2);
        co_free(cl);
    }
    mkfmt(&x, 0, 0, 2, 48000, 16, 0);
    cl = PAT;
    is(f, "48000 Hz 16-bit stereo (D484 item 3)",
       (unsigned)M(c, IsFormatSupported, AUDCLNT_SHAREMODE_SHARED, &x.Format, &cl), S_OK);
    cl = PAT;
    is(f, "NULL format", (unsigned)M(c, IsFormatSupported, AUDCLNT_SHAREMODE_SHARED, 0, &cl), E_POINTER);
    M(c, Release);
}

// ------------------------------------------------------------ initialize and buffer

static void after_refusals(Family *f, const char *b, IAudioClient *c, int again);

static void family_initialize(IAudioClient **keep) {
    Family *f = &initialize_;
    IAudioClient *p = mkclient();
    if (!p) {
        fail(f, "client", 0, 1);
        return;
    }
    UINT32 n = 0;
    REFERENCE_TIME t = 0, d = 0, mn = 0;
    HANDLE ev = event_();
    IUnknown *u = PAT;
    // The calls refused before Initialize and the second Initialize run on a
    // client of their own, which the later checks never use (D524: in r4 to
    // r7 natively the one client that had both gave the four lines).
    is(f, "GetBufferSize before Initialize", (unsigned)M(p, GetBufferSize, &n), E_NOT_INIT_);
    is(f, "GetCurrentPadding before Initialize", (unsigned)M(p, GetCurrentPadding, &n), E_NOT_INIT_);
    is(f, "GetStreamLatency before Initialize", (unsigned)M(p, GetStreamLatency, &t), E_NOT_INIT_);
    is(f, "Start before Initialize", (unsigned)M(p, Start), E_NOT_INIT_);
    is(f, "Stop before Initialize", (unsigned)M(p, Stop), E_NOT_INIT_);
    is(f, "Reset before Initialize", (unsigned)M(p, Reset), E_NOT_INIT_);
    is(f, "SetEventHandle before Initialize", (unsigned)M(p, SetEventHandle, ev), E_NOT_INIT_);
    is(f, "GetService before Initialize", (unsigned)M(p, GetService, &g_iid_render, (void **)&u), E_NOT_INIT_);
    yes(f, "a refused GetService writes NULL", u == 0);
    is(f, "GetDevicePeriod before Initialize", (unsigned)M(p, GetDevicePeriod, &d, &mn), S_OK);
    yes(f, "a default period", d > 0);
    yes(f, "minimum at most the default", mn > 0 && mn <= d);
    is(f, "GetDevicePeriod(NULL, NULL)", (unsigned)M(p, GetDevicePeriod, 0, 0), E_POINTER);
    is(f, "GetDevicePeriod(default only)", (unsigned)M(p, GetDevicePeriod, &t, 0), S_OK);
    WAVEFORMATEX *mix = 0;
    M(p, GetMixFormat, &mix);
    is(f, "Initialize 200 ms after the calls before it",
       (unsigned)M(p, Initialize, AUDCLNT_SHAREMODE_SHARED, 0, 2000000, 0, mix, 0), S_OK);
    is(f, "Initialize again", (unsigned)M(p, Initialize, AUDCLNT_SHAREMODE_SHARED, 0, 2000000, 0, mix, 0),
       E_ALREADY_INIT_);
    // Windows' answers after a second Initialize (D526), checked in both
    // modes (D527: no longer printed natively).
    after_refusals(f, "again-then", p, 1);
    M(p, Release);

    // The checked client: activated, then Initialize 200 ms and nothing
    // refused before the checks. The refused Initialize calls run last, on
    // a client of their own (family_refused, D522).
    IAudioClient *c = mkclient();
    if (!c) {
        fail(f, "the checked client", 0, 1);
        co_free(mix);
        CloseHandle(ev);
        return;
    }
    is(f, "Initialize 200 ms", (unsigned)M(c, Initialize, AUDCLNT_SHAREMODE_SHARED, 0, 2000000, 0, mix, 0), S_OK);
    n = 0;
    is(f, "GetBufferSize", (unsigned)M(c, GetBufferSize, &n), S_OK);
    yes(f, "at least the 200 ms asked", n >= 9600);
    t = 0;
    is(f, "GetStreamLatency", (unsigned)M(c, GetStreamLatency, &t), S_OK);
    if (native_)
        observe("stream-latency", t > 0 ? "positive" : t == 0 ? "zero" : "negative");
    else
        yes(f, "a positive latency", t > 0);
    is(f, "SetEventHandle without the flag", (unsigned)M(c, SetEventHandle, ev), E_EVENT_NOT_EXPECTED_);
    is(f, "Reset on a fresh stream (D519)", (unsigned)M(c, Reset), S_OK);
    *keep = c;

    IAudioClient *e = mkclient();
    if (e) {
        // The open client above holds SDL's device in its format now, so the
        // period stays put until this client's Initialize.
        is(f, "GetDevicePeriod with a stream open", (unsigned)M(e, GetDevicePeriod, &d, 0), S_OK);
        is(f, "event-driven Initialize", (unsigned)M(e, Initialize, AUDCLNT_SHAREMODE_SHARED, SF_EVENT, 0, 0, mix, 0),
           S_OK);
        n = 0;
        M(e, GetBufferSize, &n);
        // At least the period plus the latency (D483 item 5), one frame of
        // rounding allowed per period.
        yes(f, "at least two periods", (unsigned long long)n * 10000000ull + 2 * 10000000ull >=
                                           2ull * (unsigned long long)d * 48000ull);
        is(f, "Start without an event", (unsigned)M(e, Start), E_EVENT_NOT_SET_);
        is(f, "SetEventHandle(NULL)", (unsigned)M(e, SetEventHandle, 0), E_INVALIDARG);
        HANDLE ev2 = event_();
        is(f, "SetEventHandle", (unsigned)M(e, SetEventHandle, ev2), S_OK);
        is(f, "SetEventHandle again (D517)", (unsigned)M(e, SetEventHandle, ev2), E_UNEXPECTED_);
        CloseHandle(ev2);
        M(e, Release);
    }
    co_free(mix);
    CloseHandle(ev);
}

static void family_buffer(IAudioClient *c) {
    Family *f = &buffer_;
    IUnknown *u = PAT;
    is(f, "GetService(NULL out)", (unsigned)M(c, GetService, &g_iid_render, 0), E_POINTER);
    is(f, "a capture client on a render endpoint", (unsigned)M(c, GetService, &g_iid_capture, (void **)&u),
       E_WRONG_TYPE_);
    yes(f, "NULL after a refusal", u == 0);
    u = PAT;
    // A session's volume since slice 5 (D489 item 9); m9_wasapi_session
    // checks it.
    is(f, "ISimpleAudioVolume (D489)", (unsigned)M(c, GetService, &g_iid_simplevol, (void **)&u), S_OK);
    yes(f, "a session volume", live(u));
    rel(u);
    u = PAT;
    is(f, "an unknown service", (unsigned)M(c, GetService, &g_iid_random, (void **)&u), E_NOINTERFACE);
    yes(f, "NULL for it", u == 0);
    u = PAT;
    is(f, "IAudioClockAdjustment (D517)", (unsigned)M(c, GetService, &g_iid_clockadj, (void **)&u), E_INVALIDARG);
    yes(f, "NULL for it", u == 0);
    IAudioRenderClient *rc = 0;
    is(f, "IAudioRenderClient", (unsigned)M(c, GetService, &g_iid_render, (void **)&rc), S_OK);
    if (!rc)
        return;
    IAudioRenderClient *rc2 = 0;
    is(f, "IAudioRenderClient again", (unsigned)M(c, GetService, &g_iid_render, (void **)&rc2), S_OK);
    yes(f, "the same render client while it lives (D517)", rc2 == rc);
    rel(rc2);
    UINT32 cap = 0, pad = 77;
    M(c, GetBufferSize, &cap);
    BYTE *p = PAT;
    is(f, "more than the free space", (unsigned)M(rc, GetBuffer, cap + 1, &p), E_TOO_LARGE_);
    p = PAT;
    is(f, "GetBuffer(0)", (unsigned)M(rc, GetBuffer, 0, &p), S_OK);
    yes(f, "GetBuffer(0) writes NULL (D517)", p == 0);
    is(f, "ReleaseBuffer(0) after GetBuffer(0)", (unsigned)M(rc, ReleaseBuffer, 0, 0), S_OK);
    is(f, "ReleaseBuffer without GetBuffer", (unsigned)M(rc, ReleaseBuffer, 16, 0), E_OUT_OF_ORDER_);
    p = PAT;
    is(f, "GetBuffer(16)", (unsigned)M(rc, GetBuffer, 16, &p), S_OK);
    yes(f, "a buffer", live(p));
    BYTE *p2 = PAT;
    is(f, "GetBuffer twice", (unsigned)M(rc, GetBuffer, 16, &p2), E_OUT_OF_ORDER_);
    is(f, "ReleaseBuffer of more", (unsigned)M(rc, ReleaseBuffer, 17, 0), E_INVALID_SIZE_);
    is(f, "ReleaseBuffer with a bad flag", (unsigned)M(rc, ReleaseBuffer, 16, 0x80), E_INVALIDARG);
    is(f, "a partial silent release", (unsigned)M(rc, ReleaseBuffer, 8, BF_SILENT), S_OK);
    is(f, "GetCurrentPadding", (unsigned)M(c, GetCurrentPadding, &pad), S_OK);
    is(f, "padding 8 after the partial release", pad, 8);
    is(f, "GetBuffer(NULL)", (unsigned)M(rc, GetBuffer, 8, 0), E_POINTER);
    is(f, "Reset while stopped", (unsigned)M(c, Reset), S_OK);
    pad = 77;
    M(c, GetCurrentPadding, &pad);
    is(f, "padding 0 after Reset", pad, 0);
    is(f, "Reset again (D519)", (unsigned)M(c, Reset), S_OK);
    M(rc, Release);
}

// ------------------------------------------------------------ the tones

typedef struct {
    Family *f;
    IAudioClient *c;
    IAudioRenderClient *rc;
    IAudioClock *k;
    IAudioClock2 *k2;
    HANDLE ev;
    UINT32 cap, align, total, written;
    const BYTE *src;
    unsigned long long freq;
} Feed;

/// Copy `n` frames of the source into a fresh packet and release it.
static int put(Feed *d, UINT32 n) {
    BYTE *p = 0;
    if (M(d->rc, GetBuffer, n, &p) != S_OK || !p) {
        fail(d->f, "GetBuffer of the free space", 0, 1);
        return 0;
    }
    memcpy(p, d->src + (size_t)d->written * d->align, (size_t)n * d->align);
    if (M(d->rc, ReleaseBuffer, n, 0) != S_OK) {
        fail(d->f, "ReleaseBuffer of the free space", 0, 1);
        return 0;
    }
    d->written += n;
    return 1;
}

/// The clock's relations at one wake (D486 item 3).
static void clock_check(Feed *d, unsigned long long *prev) {
    unsigned long long pos = 0, q = 0, before = qpc_hns();
    HRESULT h = M(d->k, GetPosition, &pos, &q);
    unsigned long long after = qpc_hns();
    is(d->f, "GetPosition", (unsigned)h, S_OK);
    yes(d->f, "the position never decreases", pos >= *prev);
    yes(d->f, "the position never passes what was written", pos <= (unsigned long long)d->written * d->align);
    yes(d->f, "the position is whole frames", pos % d->align == 0);
    yes(d->f, "the QPC position within the call, give or take 1 ms (D471)",
        q + 10000 >= before && q <= after + 10000);
    *prev = pos;
}

/// Event-driven refill of the whole source, then the drain (D485 item 4).
static void feed(Feed *d) {
    Family *f = d->f;
    unsigned long long prev = 0, pos = 0;
    is(f, "GetBufferSize", (unsigned)M(d->c, GetBufferSize, &d->cap), S_OK);
    unsigned long long fq = 0;
    is(f, "GetFrequency", (unsigned)M(d->k, GetFrequency, &fq), S_OK);
    is64(f, "frequency in bytes per second (D486)", fq, d->freq);
    UINT64 dp = 7;
    is(f, "GetDevicePosition before Start (D517)", (unsigned)M(d->k2, GetDevicePosition, &dp, 0), S_OK);
    DWORD ch = 7;
    is(f, "GetCharacteristics", (unsigned)M(d->k, GetCharacteristics, &ch), S_OK);
    is(f, "AUDIOCLOCK_CHARACTERISTIC_FIXED_FREQ (D517)", ch, 1);
    if (!put(d, d->cap < d->total ? d->cap : d->total))
        return;
    is(f, "Start", (unsigned)M(d->c, Start), S_OK);
    is(f, "Start again", (unsigned)M(d->c, Start), E_NOT_STOPPED_);
    is(f, "Reset while running", (unsigned)M(d->c, Reset), E_NOT_STOPPED_);
    unsigned wakes = 0, drops = 0, timeouts = 0;
    UINT32 level = d->cap, pad = 0;
    while (d->written < d->total) {
        if (WaitForSingleObject(d->ev, 2000) != WAIT_OBJECT_0) {
            timeouts++;
            break;
        }
        wakes++;
        if (M(d->c, GetCurrentPadding, &pad) != S_OK) {
            fail(f, "GetCurrentPadding", 0, 1);
            break;
        }
        if (pad < level)
            drops++;
        UINT32 n = d->cap - pad, left = d->total - d->written;
        if (n > left)
            n = left;
        if (n && !put(d, n))
            break;
        level = pad + n;
        clock_check(d, &prev);
    }
    is(f, "no wait timed out", timeouts, 0);
    is(f, "every frame written", d->written, d->total);
    yes(f, "event wakes", wakes >= 10);
    yes(f, "padding dropped at three quarters of the wakes", drops * 4 >= wakes * 3);
    // The drain: SDL takes the rest, the relay flushes what it holds (D473).
    for (unsigned i = 0; i < 200; i++) {
        if (M(d->c, GetCurrentPadding, &pad) != S_OK || pad == 0)
            break;
        if (WaitForSingleObject(d->ev, 2000) != WAIT_OBJECT_0) {
            timeouts++;
            break;
        }
    }
    is(f, "padding drained to 0", pad, 0);
    is(f, "GetDevicePosition after Start", (unsigned)M(d->k2, GetDevicePosition, &dp, 0), S_OK);
    is(f, "Stop", (unsigned)M(d->c, Stop), S_OK);
    is(f, "Stop again", (unsigned)M(d->c, Stop), S_FALSE);
    unsigned long long p1 = 0, p2 = 1;
    M(d->k, GetPosition, &p1, 0);
    Sleep(50);
    M(d->k, GetPosition, &p2, 0);
    is64(f, "the position frozen while stopped", p2, p1);
    is64(f, "the position is every byte written", p1, (unsigned long long)d->written * d->align);
    is(f, "Reset", (unsigned)M(d->c, Reset), S_OK);
    pos = 7;
    M(d->k, GetPosition, &pos, 0);
    is64(f, "the position 0 after Reset", pos, 0);
}

/// A client on the sink in `fmt`, event-driven with a duration of 0, and
/// its render client and clocks. 0 on failure (recorded).
static IAudioClient *open_feed(Feed *d, const WAVEFORMATEX *fmt, DWORD flags) {
    Family *f = d->f;
    IAudioClient *c = mkclient();
    if (!c) {
        fail(f, "client", 0, 1);
        return 0;
    }
    is(f, "Initialize", (unsigned)M(c, Initialize, AUDCLNT_SHAREMODE_SHARED, SF_EVENT | flags, 0, 0, fmt, 0), S_OK);
    d->ev = event_();
    is(f, "SetEventHandle", (unsigned)M(c, SetEventHandle, d->ev), S_OK);
    is(f, "IAudioRenderClient", (unsigned)M(c, GetService, &g_iid_render, (void **)&d->rc), S_OK);
    is(f, "IAudioClock", (unsigned)M(c, GetService, &g_iid_clock, (void **)&d->k), S_OK);
    if (d->k)
        is(f, "QI IAudioClock2", (unsigned)M(d->k, QueryInterface, &g_iid_clock2, (void **)&d->k2), S_OK);
    if (!d->rc || !d->k || !d->k2) {
        rel(d->k2);
        rel(d->k);
        rel(d->rc);
        M(c, Release);
        return 0;
    }
    d->c = c;
    return c;
}

static void close_feed(Feed *d) {
    rel(d->k2);
    rel(d->k);
    rel(d->rc);
    rel(d->c);
    CloseHandle(d->ev);
}

static void family_tone(void) {
    Family *f = &tone_;
    Feed d = {f};
    WAVEFORMATEX *mix = 0;
    IAudioClient *probe = mkclient();
    if (!probe || M(probe, GetMixFormat, &mix) != S_OK) {
        fail(f, "the mix format", 0, 1);
        rel(probe);
        return;
    }
    M(probe, Release);
    if (!open_feed(&d, mix, 0)) {
        co_free(mix);
        return;
    }
    IAudioStreamVolume *sv = 0;
    is(f, "IAudioStreamVolume", (unsigned)M(d.c, GetService, &g_iid_streamvol, (void **)&sv), S_OK);
    if (sv) {
        UINT32 n = 0;
        float v = 0, all[3] = {1, 1, 1};
        is(f, "GetChannelCount", (unsigned)M(sv, GetChannelCount, &n), S_OK);
        is(f, "two channels", n, 2);
        is(f, "SetChannelVolume(0, 0.5)", (unsigned)M(sv, SetChannelVolume, 0, 0.5f), S_OK);
        is(f, "GetChannelVolume(0)", (unsigned)M(sv, GetChannelVolume, 0, &v), S_OK);
        yes(f, "0.5 read back", v == 0.5f);
        is(f, "a channel past the count", (unsigned)M(sv, SetChannelVolume, 2, 0.5f), E_INVALIDARG);
        is(f, "a level of 1.5", (unsigned)M(sv, SetChannelVolume, 1, 1.5f), E_INVALIDARG);
        is(f, "SetAllVolumes with a wrong count", (unsigned)M(sv, SetAllVolumes, 3, all), E_INVALIDARG);
        is(f, "SetAllVolumes(NULL)", (unsigned)M(sv, SetAllVolumes, 2, 0), E_POINTER);
        is(f, "GetAllVolumes", (unsigned)M(sv, GetAllVolumes, 2, all), S_OK);
        yes(f, "left 0.5 and right 1.0", all[0] == 0.5f && all[1] == 1.0f);
        is(f, "GetAllVolumes with a wrong count", (unsigned)M(sv, GetAllVolumes, 1, all), E_INVALIDARG);
    }
    d.align = mix->nBlockAlign;
    d.total = A_FRAMES;
    d.src = (const BYTE *)tone_a_;
    d.freq = mix->nAvgBytesPerSec;
    feed(&d);
    rel(sv);
    close_feed(&d);
    co_free(mix);
}

static void family_convert(IAudioClient **keep, IAudioRenderClient **keep_rc, IAudioClock **keep_k) {
    Family *f = &convert_;
    Feed d = {f};
    static WAVEFORMATEXTENSIBLE x;
    mkfmt(&x, 0, 0, 2, B_RATE, 16, 0);
    if (!open_feed(&d, &x.Format, SF_AUTOCONVERT | SF_SRC_DEFAULT))
        return;
    d.align = 4;
    d.total = B_FRAMES;
    d.src = (const BYTE *)tone_b_;
    d.freq = B_RATE * 4;
    feed(&d);
    // The release family takes the client and two services over.
    *keep = d.c;
    *keep_rc = d.rc;
    *keep_k = d.k;
    rel(d.k2);
    CloseHandle(d.ev);
}

// ------------------------------------------------------------ refused Initialize calls

/// GetStreamLatency, GetService(ISimpleAudioVolume) and
/// GetService(IAudioClockAdjustment) of an initialised client, checked in
/// both modes as "<b>-latency|-simplevol|-clockadj" (D526, native run r8;
/// printed natively until D527, r9): after a second
/// Initialize (`again`) AUDCLNT_E_DEVICE_INVALIDATED,
/// AUDCLNT_E_NOT_INITIALIZED, AUDCLNT_E_NOT_INITIALIZED; otherwise S_OK,
/// S_OK, E_INVALIDARG, with a positive latency under minwine (VB-CABLE
/// reports 0 natively). A refused Initialize leaves nothing behind (D483,
/// D524).
static void after_refusals(Family *f, const char *b, IAudioClient *c, int again) {
    REFERENCE_TIME t = 0;
    IUnknown *u = PAT;
    HRESULT lat = M(c, GetStreamLatency, &t);
    HRESULT sv = M(c, GetService, &g_iid_simplevol, (void **)&u);
    rel(u);
    u = PAT;
    HRESULT ca = M(c, GetService, &g_iid_clockadj, (void **)&u);
    rel(u);
    char n[3][48];
    static const char *const sfx[3] = {"-latency", "-simplevol", "-clockadj"};
    for (unsigned i = 0; i < 3; i++)
        append(n[i], append(n[i], 0, sizeof n[i], b), sizeof n[i], sfx[i]);
    if (again) {
        is(f, n[0], (unsigned)lat, E_INVALIDATED_);
        is(f, n[1], (unsigned)sv, E_NOT_INIT_);
        is(f, n[2], (unsigned)ca, E_NOT_INIT_);
    } else {
        is(f, n[0], (unsigned)lat, S_OK);
        if (!native_)
            yes(f, "a positive latency after refusals", t > 0);
        is(f, n[1], (unsigned)sv, S_OK);
        is(f, n[2], (unsigned)ca, E_INVALIDARG);
    }
}

/// The refused Initialize calls (D517; D477 for the loopback flag under
/// minwine), last and on a client of their own (D522): their codes, that a
/// refused call leaves the client uninitialised, a later Initialize, then
/// the client's answers and those of a client activated at once after it.
static void family_refused(void) {
    Family *f = &initialize_;
    IAudioClient *c = mkclient();
    if (!c) {
        fail(f, "a client for the refusals", 0, 1);
        return;
    }
    UINT32 n = 0;
    WAVEFORMATEX *mix = 0;
    if (M(c, GetMixFormat, &mix) != S_OK || !mix) {
        fail(f, "the mix format for the refusals", 0, 1);
        M(c, Release);
        return;
    }
    static WAVEFORMATEXTENSIBLE x;
    mkfmt(&x, 0, 0, 2, 44100, 16, 0);
    is(f, "exclusive mode (D517)", (unsigned)M(c, Initialize, AUDCLNT_SHAREMODE_EXCLUSIVE, 0, 0, 0, mix, 0),
       E_UNSUPPORTED_);
    is(f, "an unknown stream flag (D517)", (unsigned)M(c, Initialize, AUDCLNT_SHAREMODE_SHARED, 0x1, 0, 0, mix, 0),
       E_INVALID_FLAG_);
    is(f, "SRC_DEFAULT_QUALITY alone (D517)",
       (unsigned)M(c, Initialize, AUDCLNT_SHAREMODE_SHARED, SF_SRC_DEFAULT, 0, 0, mix, 0), E_INVALIDARG);
    is(f, "a negative duration (D517)", (unsigned)M(c, Initialize, AUDCLNT_SHAREMODE_SHARED, 0, -1, 0, mix, 0),
       E_INVALIDARG);
    is(f, "NULL format", (unsigned)M(c, Initialize, AUDCLNT_SHAREMODE_SHARED, 0, 0, 0, 0, 0), E_POINTER);
    is(f, "44100 Hz without AUTOCONVERTPCM",
       (unsigned)M(c, Initialize, AUDCLNT_SHAREMODE_SHARED, 0, 2000000, 0, &x.Format, 0), E_UNSUPPORTED_);
    // Windows takes the loopback flag (D517); natively it is tried last, in
    // native_loopback (D519, a check since D527).
    if (!native_)
        is(f, "the loopback flag (D477)",
           (unsigned)M(c, Initialize, AUDCLNT_SHAREMODE_SHARED, SF_LOOPBACK, 0, 0, mix, 0), E_INVALIDARG);
    is(f, "a failed Initialize leaves it uninitialised", (unsigned)M(c, GetBufferSize, &n), E_NOT_INIT_);
    is(f, "Initialize 200 ms after refusals",
       (unsigned)M(c, Initialize, AUDCLNT_SHAREMODE_SHARED, 0, 2000000, 0, mix, 0), S_OK);
    is(f, "Initialize again after refusals",
       (unsigned)M(c, Initialize, AUDCLNT_SHAREMODE_SHARED, 0, 2000000, 0, mix, 0), E_ALREADY_INIT_);
    after_refusals(f, "refused-then", c, 1);
    M(c, Release);
    IAudioClient *d = mkclient();
    if (d) {
        is(f, "Initialize 200 ms after the refused client",
           (unsigned)M(d, Initialize, AUDCLNT_SHAREMODE_SHARED, 0, 2000000, 0, mix, 0), S_OK);
        after_refusals(f, "refused-next", d, 0);
        M(d, Release);
    } else {
        fail(f, "a client after the refused one", 0, 1);
    }
    co_free(mix);
}

// ------------------------------------------------------------ the loopback flag, natively

/// Natively, after every checked family (D519), part of the initialize
/// family: the loopback flag on a client of the sink, which Windows takes
/// (`initialize-loopback`, S_OK in r4 to r9; minwine refuses it, D477 item
/// 1), then a fresh client of the same IMMDevice once that one was
/// released, which answers as a clean client (`after-loopback-initialize`
/// S_OK, `-latency` S_OK, `-simplevol` S_OK, `-clockadj` E_INVALIDARG in r6
/// to r9; D522 item 1). Observed until D527, checked since.
static void native_loopback(void) {
    Family *f = &initialize_;
    IAudioClient *c = mkclient();
    WAVEFORMATEX *mix = 0;
    if (!c || M(c, GetMixFormat, &mix) != S_OK || !mix) {
        fail(f, "a client for the loopback flag", 0, 1);
        rel(c);
        return;
    }
    is(f, "initialize-loopback (D517, r4 to r9)",
       (unsigned)M(c, Initialize, AUDCLNT_SHAREMODE_SHARED, SF_LOOPBACK, 0, 0, mix, 0), S_OK);
    M(c, Release);
    IAudioClient *d = mkclient();
    if (d) {
        is(f, "after-loopback-initialize (D522, r6 to r9)",
           (unsigned)M(d, Initialize, AUDCLNT_SHAREMODE_SHARED, 0, 2000000, 0, mix, 0), S_OK);
        after_refusals(f, "after-loopback", d, 0);
        M(d, Release);
    } else {
        fail(f, "a client after the loopback one", 0, 1);
    }
    co_free(mix);
}

// ------------------------------------------------------------ release

static unload_fn can_unload(void) {
    HMODULE m = GetModuleHandleA("mmdevapi.dll");
    return m ? (unload_fn)(void *)GetProcAddress(m, "DllCanUnloadNow") : 0;
}

/// The services keep the client (D486 item 2).
static void family_release(IAudioClient *c, IAudioRenderClient *rc, IAudioClock *k) {
    Family *f = &release_;
    if (!c || !rc || !k) {
        fail(f, "the convert family's client and services", 0, 1);
        rel(rc);
        rel(k);
        rel(c);
        return;
    }
    yes(f, "the last IAudioClient Release leaves the services' references", M(c, Release) != 0);
    BYTE *p = 0;
    is(f, "the render client still works", (unsigned)M(rc, GetBuffer, 16, &p), S_OK);
    is(f, "a silent release on it", (unsigned)M(rc, ReleaseBuffer, 16, BF_SILENT), S_OK);
    unsigned long long fq = 0;
    is(f, "the clock still works", (unsigned)M(k, GetFrequency, &fq), S_OK);
    is(f, "the render client's last Release", M(rc, Release), 0);
    is(f, "the clock's last Release", M(k, Release), 0);
}

/// Natively, "observe <what> s-ok|s-false" for a DllCanUnloadNow answer
/// (D528); any other answer fails the release family, since the page allows
/// only those two.
static void observe_unload(const char *what, HRESULT h) {
    yes(&release_, "DllCanUnloadNow answers S_OK or S_FALSE", h == S_OK || h == S_FALSE);
    observe(what, h == S_OK ? "s-ok" : h == S_FALSE ? "s-false" : "other");
}

static DWORD WINAPI run_families(void *arg) {
    (void)arg;
    HRESULT h = co_init(0, COINIT_MULTITHREADED);
    is(&activate_, "families' MTA", (unsigned)h, S_OK);
    enum_ = mkenum();
    yes(&activate_, "an enumerator", enum_ != 0);
    if (!enum_)
        return 0;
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
        yes(&activate_, native_ ? "a render default" : "minwine test sink", sink_ != 0);
    IMMDevice *def = 0;
    if (sink_ && M(enum_, GetDefaultAudioEndpoint, eRender, eConsole, &def) == S_OK && def) {
        LPWSTR a = 0, b = 0;
        M(sink_, GetId, &a);
        M(def, GetId, &b);
        unsigned i = 0;
        while (a && b && a[i] && a[i] == b[i])
            i++;
        yes(&activate_, "the sink is the render default", a && b && a[i] == b[i]);
        co_free(a);
        co_free(b);
        M(def, Release);
    }
    IAudioClient *kept = 0, *conv = 0;
    IAudioRenderClient *conv_rc = 0;
    IAudioClock *conv_k = 0;
    if (sink_) {
        family_activate();
        family_format();
        family_initialize(&kept);
        if (kept) {
            family_buffer(kept);
            M(kept, Release);
        } else {
            fail(&buffer_, "the initialize family's client", 0, 1);
        }
        family_tone();
        family_convert(&conv, &conv_rc, &conv_k);
        family_release(conv, conv_rc, conv_k);
        family_refused();
        if (native_)
            native_loopback();
        M(sink_, Release);
    }
    M(enum_, Release);
    unload_fn fn = can_unload();
    yes(&release_, "mmdevapi.dll with DllCanUnloadNow", fn != 0);
    if (fn) {
        HRESULT h = fn();
        if (!native_) {
            is(&release_, "S_OK once everything is released (no worker, D481)", (unsigned)h, S_OK);
        } else {
            // Natively observed, never checked (D512, D528: r4 to r9 S_OK,
            // r10 S_FALSE after the same calls), and asked again a second
            // later, as m9_mmdevice does.
            observe_unload("unload-end", h);
            Sleep(1000);
            observe_unload("unload-end-after-1s", fn());
        }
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
        out("FAIL activate ole32 functions missing\nm9 wasapi: fail\n");
        ExitProcess(1);
    }
    make_tones();
    HANDLE t = CreateThread(0, 0, run_families, 0, 0, 0);
    if (t) {
        if (WaitForSingleObject(t, 50000) != WAIT_OBJECT_0)
            fail(&release_, "the families finished within 50 s", 0, 1);
        CloseHandle(t);
    } else {
        fail(&activate_, "families' thread", 0, 1);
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
    out(total ? "m9 wasapi: fail\n" : "m9 wasapi: pass\n");
    ExitProcess(total > 255 ? 255 : total);
}
