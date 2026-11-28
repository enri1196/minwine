// level: kernel32-only
// cflags: -ffreestanding -fno-builtin -fms-extensions -Wno-c23-extensions -D_WIN32_WINNT=0x0A00
//
// M9 Task 32 slice 5 (D488; the fixture's rules are D492 item 1): WASAPI's
// shared-mode capture through COM only, self-checking (oracle = no: Wine's
// mmdevapi is not Windows', and the native probe m9_wasapi_probe has not
// run yet, D477 item 2). It checks what Microsoft's pages state and what
// D488 decided; points D488 marks "to check" are minwine's decisions, never
// Windows' observed behaviour.
//
// Case m9_wasapi_capture runs it under the audio-loopback profile (D470,
// D476), inside the profile's own PipeWire instance, whose capture default
// is `minwine test mic`. The harness injects left 1000 Hz at 0.5, then
// right 1500 Hz at 0.5, each 800 ms, into `minwine mic feed`, which the mic
// carries. The program captures them event-driven with its right channel's
// stream volume at 0.5, and finds each tone itself: duration, frequency
// (zero crossings refined by a Goertzel scan), peak (0.5 left, 0.25 right)
// and the silence around it.
//
// Families: client, sequence, capture, tone. Each prints "<family>: ok" or
// "FAIL <family> <detail>" (the first failure's detail), then
// "m9 wasapi capture: pass|fail"; the exit code is the failures (at most
// 255). Names, pointers, times and counts are compared, never printed.
//
// D517 (native run r4 46186161982): an empty GetBuffer
// (AUDCLNT_S_BUFFER_EMPTY) writes 0 frames and NULL data and leaves the
// flags untouched; ReleaseBuffer(0) with nothing checked out is S_OK at any
// time.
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

#define G(n, a, b, c, d0, d1, d2, d3, d4, d5, d6, d7)                                                                 \
    static const GUID n = {a, b, c, {d0, d1, d2, d3, d4, d5, d6, d7}}
G(g_clsid_enum, 0xBCDE0395, 0xE52F, 0x467C, 0x8E, 0x3D, 0xC4, 0x57, 0x92, 0x91, 0x69, 0x2E);
G(g_iid_enum, 0xA95664D2, 0x9614, 0x4F35, 0xA7, 0x46, 0xDE, 0x8D, 0xB6, 0x36, 0x17, 0xE6);
G(g_iid_client, 0x1CB9AD4C, 0xDBFA, 0x4c32, 0xB1, 0x78, 0xC2, 0xF5, 0x68, 0xA7, 0x03, 0xB2);
G(g_iid_render, 0xF294ACFC, 0x3146, 0x4483, 0xA7, 0xBF, 0xAD, 0xDC, 0xA7, 0xC2, 0x60, 0xE2);
G(g_iid_capture, 0xC8ADBD64, 0xE71E, 0x48A0, 0xA4, 0xDE, 0x18, 0x5C, 0x39, 0x5C, 0xD3, 0x17);
G(g_iid_clock, 0xCD63314F, 0x3FBA, 0x4A1B, 0x81, 0x2C, 0xEF, 0x96, 0x35, 0x87, 0x28, 0xE7);
G(g_iid_streamvol, 0x93014887, 0x242D, 0x4068, 0x8A, 0x15, 0xCF, 0x5E, 0x93, 0xB9, 0x0F, 0xE3);
static const PROPERTYKEY k_friendly = {{0xa45c254e, 0xdf1c, 0x4efd, {0x80, 0x20, 0x67, 0xd1, 0x46, 0xa8, 0x50, 0xe0}}, 14};

#define M(p, f, ...) ((p)->lpVtbl->f((p), ##__VA_ARGS__))
#define PAT ((void *)(ULONG_PTR)0xccccccccccccccccull)
#define SF_EVENT 0x00040000u
#define BF_DISC 1u
#define BF_SILENT 2u
#define BF_TSERR 4u
#define S_EMPTY_ ((HRESULT)0x08890001)
#define E_WRONG_TYPE_ ((HRESULT)0x88890003)
#define E_OUT_OF_ORDER_ ((HRESULT)0x88890007)
#define E_INVALID_SIZE_ ((HRESULT)0x88890009)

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

static Family client_ = {"client"}, sequence_ = {"sequence"}, capture_ = {"capture"}, tone_ = {"tone"};
static Family *const families[] = {&client_, &sequence_, &capture_, &tone_};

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

/// The injected-tone analysis needs the harness (D496 item 2).
static int native_skipped(const Family *f) {
    return native_ && f == &tone_;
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

// ------------------------------------------------------------ helpers

static IMMDeviceEnumerator *enum_;
static IMMDevice *mic_;

static const WCHAR *friendly(IMMDevice *d, PROPVARIANT *v) {
    memset(v, 0, sizeof *v);
    IPropertyStore *s = 0;
    if (M(d, OpenPropertyStore, STGM_READ, &s) != S_OK || !s)
        return 0;
    HRESULT h = M(s, GetValue, &k_friendly, v);
    M(s, Release);
    return h == S_OK && v->vt == VT_LPWSTR ? v->pwszVal : 0;
}

// ------------------------------------------------------------ signal analysis (no libm)

#define PI 3.14159265358979323846
#define RATE 48000
#define KEEP_FRAMES (RATE * 7)

static double cosine(double x) {
    while (x > PI)
        x -= 2 * PI;
    while (x < -PI)
        x += 2 * PI;
    double term = 1, sum = 1;
    for (int k = 1; k < 24; k++) {
        term *= -x * x / ((2 * k - 1) * (2 * k));
        sum += term;
    }
    return sum;
}

static float kept_[2 * KEEP_FRAMES];
static unsigned kept_frames_;

static float at(unsigned i, int ch) {
    return kept_[2 * i + ch];
}

static double fabs_(double x) {
    return x < 0 ? -x : x;
}

/// Goertzel power of channel `ch` over [a, b) at `hz`.
static double goertzel(unsigned a, unsigned b, int ch, double hz) {
    double coeff = 2 * cosine(2 * PI * hz / RATE), s1 = 0, s2 = 0;
    for (unsigned i = a; i < b; i++) {
        double s0 = at(i, ch) + coeff * s1 - s2;
        s2 = s1;
        s1 = s0;
    }
    return s1 * s1 + s2 * s2 - coeff * s1 * s2;
}

/// Find and check the tone on channel `ch` (D492 item 1).
static void check_tone(Family *f, int ch, double hz, double peak, const char *label) {
    const unsigned win = RATE / 1000;
    double active = 0.25 * peak * 0.25 * peak / 2; // the mean square of a quarter of the tone's RMS
    unsigned first_w = 0, last_w = 0, any = 0;
    for (unsigned w = 0; (w + 1) * win <= kept_frames_; w++) {
        double ms = 0;
        for (unsigned i = w * win; i < (w + 1) * win; i++)
            ms += (double)at(i, ch) * at(i, ch);
        if (ms / win >= active) {
            if (!any)
                first_w = w;
            last_w = w;
            any = 1;
        }
    }
    if (!any) {
        fail(f, label, 0, 1);
        return;
    }
    unsigned first = first_w * win, last = (last_w + 1) * win - 1;
    while (first < last && fabs_(at(first, ch)) < 0.1 * peak)
        first++;
    while (last > first && fabs_(at(last, ch)) < 0.1 * peak)
        last--;
    unsigned dur = last - first + 1, want = RATE * 800 / 1000;
    yes(f, "the tone lasts 800 ms within 50 ms", dur + RATE / 20 >= want && dur <= want + RATE / 20);
    // Frequency: rising zero crossings, refined by a Goertzel scan of
    // +-1 % in twentieths of a bin.
    unsigned a = first + RATE / 100, b = last > RATE / 100 ? last - RATE / 100 : last;
    double c0 = -1, c1 = -1;
    unsigned crossings = 0;
    for (unsigned i = a + 1; i < b; i++) {
        float x0 = at(i - 1, ch), x1 = at(i, ch);
        if (x0 < 0 && x1 >= 0) {
            double t = (i - 1) + (double)(-x0) / (x1 - x0);
            if (c0 < 0)
                c0 = t;
            c1 = t;
            crossings++;
        }
    }
    if (crossings < 2 || c1 <= c0) {
        fail(f, "the tone has zero crossings", crossings, 2);
        return;
    }
    double est = (crossings - 1) * (double)RATE / (c1 - c0), best = est, bp = goertzel(a, b, ch, est);
    double step = (double)RATE / (b - a) / 20;
    for (double g = est * 0.99; g <= est * 1.01; g += step) {
        double p = goertzel(a, b, ch, g);
        if (p > bp)
            bp = p, best = g;
    }
    yes(f, "the frequency within 0.5 %", fabs_(best - hz) <= hz * 0.005);
    // The peak 10 ms inside each end, within 0.5 dB.
    double pk = 0;
    for (unsigned i = a; i < b; i++)
        if (fabs_(at(i, ch)) > pk)
            pk = fabs_(at(i, ch));
    yes(f, "the peak within 0.5 dB", pk >= peak * 0.94406 && pk <= peak * 1.05925);
    // Silence outside, 5 ms clear of each edge.
    unsigned guard = RATE / 200, loud = 0;
    for (unsigned i = 0; i < kept_frames_; i++) {
        if (i + guard >= first && i <= last + guard)
            continue;
        if (fabs_(at(i, ch)) >= 0.001)
            loud++;
    }
    is(f, "silence outside the tone", loud, 0);
}

// ------------------------------------------------------------ families

static IAudioClient *client_c_;
static IAudioCaptureClient *cc_;
static WAVEFORMATEX *mix_;
static HANDLE ev_;

static void family_client(void) {
    Family *f = &client_;
    IAudioClient *c = PAT;
    is(f, "Activate(IAudioClient) on the mic", (unsigned)M(mic_, Activate, &g_iid_client, CLSCTX_ALL, 0, (void **)&c),
       S_OK);
    if (!live(c))
        return;
    is(f, "GetMixFormat", (unsigned)M(c, GetMixFormat, &mix_), S_OK);
    if (!mix_) {
        M(c, Release);
        return;
    }
    yes(f, "the mix format is 48000 Hz float stereo",
        mix_->nSamplesPerSec == RATE && mix_->nChannels == 2 && mix_->wBitsPerSample == 32);
    is(f, "Initialize", (unsigned)M(c, Initialize, AUDCLNT_SHAREMODE_SHARED, SF_EVENT, 0, 0, mix_, 0), S_OK);
    IUnknown *u = PAT;
    is(f, "IAudioRenderClient on a capture client", (unsigned)M(c, GetService, &g_iid_render, (void **)&u),
       E_WRONG_TYPE_);
    yes(f, "NULL after it", u == 0);
    is(f, "IAudioCaptureClient", (unsigned)M(c, GetService, &g_iid_capture, (void **)&cc_), S_OK);
    if (!live(cc_)) {
        cc_ = 0;
        M(c, Release);
        return;
    }
    client_c_ = c;
}

static void family_sequence(void) {
    Family *f = &sequence_;
    UINT32 next = 77, pad = 77, n = 77;
    DWORD fl = 77;
    BYTE *p = PAT;
    is(f, "GetNextPacketSize before Start", (unsigned)M(cc_, GetNextPacketSize, &next), S_OK);
    is(f, "GetCurrentPadding before Start", (unsigned)M(client_c_, GetCurrentPadding, &pad), S_OK);
    is(f, "the padding is the next packet (D488 item 3)", pad, next);
    is(f, "no packet before Start", next, 0);
    is(f, "an empty GetBuffer", (unsigned)M(cc_, GetBuffer, &p, &n, &fl, 0, 0), S_EMPTY_);
    yes(f, "0 frames and the flags untouched (D517)", n == 0 && fl == 77);
    yes(f, "NULL data (D517)", p == 0);
    is(f, "ReleaseBuffer(0) after an empty packet", (unsigned)M(cc_, ReleaseBuffer, 0), S_OK);
    is(f, "ReleaseBuffer(0) again (D517)", (unsigned)M(cc_, ReleaseBuffer, 0), S_OK);
    is(f, "ReleaseBuffer(1) with nothing out", (unsigned)M(cc_, ReleaseBuffer, 1), E_OUT_OF_ORDER_);
    is(f, "GetBuffer NULL data", (unsigned)M(cc_, GetBuffer, 0, &n, &fl, 0, 0), E_POINTER);
    is(f, "GetBuffer NULL frames", (unsigned)M(cc_, GetBuffer, &p, 0, &fl, 0, 0), E_POINTER);
    is(f, "GetBuffer NULL flags", (unsigned)M(cc_, GetBuffer, &p, &n, 0, 0, 0), E_POINTER);
    is(f, "GetNextPacketSize NULL", (unsigned)M(cc_, GetNextPacketSize, 0), E_POINTER);
}

static BYTE saved_[4096 * 8];

static void family_capture(void) {
    Family *f = &capture_;
    IAudioStreamVolume *sv = 0;
    IAudioClock *k = 0;
    is(f, "IAudioStreamVolume", (unsigned)M(client_c_, GetService, &g_iid_streamvol, (void **)&sv), S_OK);
    if (sv) {
        is(f, "the right channel at 0.5 (D488 item 9)", (unsigned)M(sv, SetChannelVolume, 1, 0.5f), S_OK);
        M(sv, Release);
    }
    is(f, "IAudioClock", (unsigned)M(client_c_, GetService, &g_iid_clock, (void **)&k), S_OK);
    REFERENCE_TIME period = 0;
    M(client_c_, GetDevicePeriod, &period, 0);
    UINT32 period_frames = (UINT32)((period * RATE + 9999999) / 10000000);
    yes(f, "a period", period_frames > 0);
    ev_ = CreateEventW(0, FALSE, FALSE, 0);
    is(f, "SetEventHandle", (unsigned)M(client_c_, SetEventHandle, ev_), S_OK);
    is(f, "Start", (unsigned)M(client_c_, Start), S_OK);
    DWORD t0 = GetTickCount();
    unsigned packets = 0, timeouts = 0, kept_ok = 0, sized_ok = 0;
    UINT64 expect = 0, clock_prev = 0;
    int have_expect = 0;
    UINT32 align = mix_->nBlockAlign;
    while (GetTickCount() - t0 < 5500) {
        if (WaitForSingleObject(ev_, 2000) != WAIT_OBJECT_0) {
            timeouts++;
            break;
        }
        for (;;) {
            UINT32 next = 0, pad = 0, n = 0;
            DWORD fl = 0;
            BYTE *p = 0;
            UINT64 pos = 0, q = 0;
            // The padding is the next packet (D488 item 3). Data an SDL
            // callback delivers between two calls can only make a partial
            // packet longer, never past one period: each later answer is at
            // least the earlier one, and equal once the earlier was a whole
            // period.
            M(client_c_, GetCurrentPadding, &pad);
            if (M(cc_, GetNextPacketSize, &next) != S_OK) {
                fail(f, "GetNextPacketSize", 0, 1);
                break;
            }
            if (next < pad || (pad == period_frames && next != pad))
                fail(f, "GetNextPacketSize after GetCurrentPadding", next, pad);
            if (next == 0)
                break;
            HRESULT h = M(cc_, GetBuffer, &p, &n, &fl, &pos, &q);
            if (h != S_OK || !p) {
                fail(f, "GetBuffer of a ready packet", (unsigned)h, S_OK);
                break;
            }
            packets++;
            if (n < next || (next == period_frames && n != next))
                fail(f, "GetBuffer after GetNextPacketSize", n, next);
            yes(f, "a packet is at most one period (D488 item 2)", n <= period_frames);
            yes(f, "no SILENT flag (D488 item 4)", !(fl & BF_SILENT));
            if (have_expect) {
                if (fl & (BF_DISC | BF_TSERR))
                    yes(f, "a discontinuity moves the position on", pos > expect);
                else if (pos != expect)
                    fail(f, "packets follow each other", pos, expect);
            }
            if (packets == 5 && n * align <= sizeof saved_) {
                memcpy(saved_, p, (size_t)n * align);
                is(f, "ReleaseBuffer(0) keeps the packet", (unsigned)M(cc_, ReleaseBuffer, 0), S_OK);
                UINT32 n2 = 0;
                DWORD fl2 = 77;
                BYTE *p2 = 0;
                UINT64 pos2 = 1, q2 = 0;
                is(f, "GetBuffer of the kept packet", (unsigned)M(cc_, GetBuffer, &p2, &n2, &fl2, &pos2, &q2), S_OK);
                int same = n2 == n && fl2 == fl && pos2 == pos && q2 == q && p2;
                for (UINT32 i = 0; same && i < n * align; i++)
                    same = p2[i] == saved_[i];
                yes(f, "the same packet again: frames, flags, positions and samples", same);
                kept_ok = same;
                p = p2;
            }
            if (packets == 8 && n > 1) {
                is(f, "ReleaseBuffer of another size", (unsigned)M(cc_, ReleaseBuffer, n - 1), E_INVALID_SIZE_);
                BYTE *p3 = 0;
                UINT32 n3 = 0;
                DWORD fl3 = 0;
                is(f, "GetBuffer while one is out", (unsigned)M(cc_, GetBuffer, &p3, &n3, &fl3, 0, 0), E_OUT_OF_ORDER_);
                sized_ok = 1;
            }
            for (UINT32 i = 0; i < n && kept_frames_ < KEEP_FRAMES; i++, kept_frames_++) {
                const float *s = (const float *)(p + (size_t)i * align);
                kept_[2 * kept_frames_] = s[0];
                kept_[2 * kept_frames_ + 1] = s[1];
            }
            is(f, "ReleaseBuffer of the packet", (unsigned)M(cc_, ReleaseBuffer, n), S_OK);
            expect = pos + n;
            have_expect = 1;
            if (k) {
                UINT64 c = 0;
                M(k, GetPosition, &c, 0);
                yes(f, "the capture clock never decreases", c >= clock_prev);
                clock_prev = c;
            }
        }
    }
    is(f, "no wait timed out", timeouts, 0);
    yes(f, "packets were captured", packets >= 20);
    yes(f, "the kept-packet check ran", kept_ok);
    yes(f, "the wrong-size check ran", sized_ok);
    is(f, "Stop", (unsigned)M(client_c_, Stop), S_OK);
    rel(k);
}

static void family_tone(void) {
    Family *f = &tone_;
    // Natively nothing injects the tones (D496 item 2).
    if (native_)
        return;
    yes(f, "at least 5 s captured", kept_frames_ >= RATE * 5);
    check_tone(f, 0, 1000, 0.5, "the left tone");
    check_tone(f, 1, 1500, 0.25, "the right tone, halved by the stream volume");
}

static DWORD WINAPI run_families(void *arg) {
    (void)arg;
    is(&client_, "families' MTA", (unsigned)co_init(0, COINIT_MULTITHREADED), S_OK);
    IMMDeviceEnumerator *e = PAT;
    co_create(&g_clsid_enum, 0, CLSCTX_INPROC_SERVER, &g_iid_enum, (void **)&e);
    if (!live(e)) {
        fail(&client_, "an enumerator", 0, 1);
        return 0;
    }
    enum_ = e;
    IMMDeviceCollection *col = 0;
    if (M(enum_, EnumAudioEndpoints, eCapture, DEVICE_STATE_ACTIVE, &col) == S_OK && col) {
        UINT n = 0;
        M(col, GetCount, &n);
        for (UINT i = 0; i < n && !mic_; i++) {
            IMMDevice *d = 0;
            if (M(col, Item, i, &d) != S_OK || !d)
                continue;
            PROPVARIANT v;
            if (weq_ascii(friendly(d, &v), "minwine test mic"))
                mic_ = d;
            else
                M(d, Release);
            pv_clear(&v);
        }
        M(col, Release);
    }
    if (native_ && !mic_ && M(enum_, GetDefaultAudioEndpoint, eCapture, eConsole, &mic_) != S_OK)
        mic_ = 0;
    if (native_ && !mic_)
        native_skip_ = ": skipped native no-default-capture\n";
    else
        yes(&client_, native_ ? "a capture default" : "minwine test mic", mic_ != 0);
    IMMDevice *def = 0;
    if (mic_ && M(enum_, GetDefaultAudioEndpoint, eCapture, eConsole, &def) == S_OK && def) {
        LPWSTR a = 0, b = 0;
        M(mic_, GetId, &a);
        M(def, GetId, &b);
        yes(&client_, "the mic is the capture default", weq(a, b));
        co_free(a);
        co_free(b);
        M(def, Release);
    }
    if (mic_)
        family_client();
    if (client_c_ && cc_) {
        family_sequence();
        family_capture();
        family_tone();
    } else if (!native_skip_) {
        fail(&sequence_, "the client family's capture client", 0, 1);
    }
    rel(cc_);
    rel(client_c_);
    co_free(mix_);
    rel(mic_);
    rel(enum_);
    if (ev_)
        CloseHandle(ev_);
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
        out("FAIL client ole32 functions missing\nm9 wasapi capture: fail\n");
        ExitProcess(1);
    }
    HANDLE t = CreateThread(0, 0, run_families, 0, 0, 0);
    if (t) {
        if (WaitForSingleObject(t, 50000) != WAIT_OBJECT_0)
            fail(&tone_, "the families finished within 50 s", 0, 1);
        CloseHandle(t);
    } else {
        fail(&client_, "families' thread", 0, 1);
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
    out(total ? "m9 wasapi capture: fail\n" : "m9 wasapi capture: pass\n");
    ExitProcess(total > 255 ? 255 : total);
}
