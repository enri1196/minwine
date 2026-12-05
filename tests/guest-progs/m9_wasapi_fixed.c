// level: kernel32-only
// cflags: -ffreestanding -fno-builtin -fms-extensions -Wno-c23-extensions -D_WIN32_WINNT=0x0A00
//
// M9 Task 32 (D497): a *fixed* render client stays on its endpoint when the
// default device changes, self-checking (oracle = no). Microsoft's
// "Automatic Stream Routing" page: only a client made from the default
// device interface paths follows the default (D494); a client from
// IMMDevice::Activate is bound to that endpoint (D483).
//
// Case m9_wasapi_fixed runs it under the audio-loopback profile (D470,
// D476), inside the profile's own PipeWire instance, whose render default
// is `minwine test sink`. The program activates an IAudioClient on that
// sink through IMMDevice::Activate and plays one 5 s tone (left 880 Hz at
// 0.5) from the event loop. While it plays, the harness adds `minwine
// hotplug sink` (audio-hotplug, D491) and makes it the default
// (audio-default, D495); it makes the test sink the default again and
// removes the hotplug sink after the tone. xtask records the test sink's
// monitor and finds the whole tone, unbroken: the stream never left the
// test sink.
//
// Since step 7 (D688 rule 13), the `properties` family checks, before the
// tone, minwine's answers that pin what mmdevapi reads from and writes to
// the program's memory where no other case looks: IAudioClient2's
// SetClientProperties (D483 item 6: `cbSize`, `bIsOffload` and `Options`
// of AudioClientProperties) and the endpoint store's
// PKEY_AudioEngine_DeviceFormat (D490 item 3: GetAt's second key, and a
// VT_BLOB PROPVARIANT holding a 40-byte WAVEFORMATEXTENSIBLE).
//
// Families: setup, properties, fixed. Each prints "<family>: ok" or
// "FAIL <family> <detail>" (the first failure's detail), then "m9 wasapi
// fixed: pass|fail"; the exit code is the failures (at most 255). Names,
// pointers, times and counts are compared, never printed. ole32 is loaded
// at run time. Natively (combase's `minwine_com_set_pump` absent) there is
// no harness to move the default: the program prints "observe native yes"
// and skips every family.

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
G(g_iid_client2, 0x726778CD, 0xF60A, 0x4EDA, 0x82, 0xDE, 0xE4, 0x76, 0x10, 0xCD, 0x78, 0xAA);
G(g_iid_render, 0xF294ACFC, 0x3146, 0x4483, 0xA7, 0xBF, 0xAD, 0xDC, 0xA7, 0xC2, 0x60, 0xE2);
G(g_sub_float, 0x00000003, 0x0000, 0x0010, 0x80, 0x00, 0x00, 0xaa, 0x00, 0x38, 0x9b, 0x71);
static const PROPERTYKEY k_friendly = {{0xa45c254e, 0xdf1c, 0x4efd, {0x80, 0x20, 0x67, 0xd1, 0x46, 0xa8, 0x50, 0xe0}}, 14};
/// PKEY_AudioEngine_DeviceFormat.
static const PROPERTYKEY k_devfmt = {{0xf19f064d, 0x082c, 0x4e27, {0xbc, 0x73, 0x68, 0x82, 0xa1, 0xbb, 0x8e, 0x4c}}, 0};

#define M(p, f, ...) ((p)->lpVtbl->f((p), ##__VA_ARGS__))
#define PAT ((void *)(ULONG_PTR)0xccccccccccccccccull)
#define SF_EVENT 0x00040000u
#define E_OFFLOAD_NOT_CAPABLE_ ((HRESULT)0x88890022)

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

static Family setup_ = {"setup"}, properties_ = {"properties"}, fixed_ = {"fixed"};
static Family *const families[] = {&setup_, &properties_, &fixed_};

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

// ------------------------------------------------------------ endpoints

static IMMDeviceEnumerator *enum_;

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

/// `minwine test sink`, found by its name among the active render
/// endpoints (not through GetDefaultAudioEndpoint).
static IMMDevice *find_sink(void) {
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

// ------------------------------------------------------------ the tone

#define RATE 48000
/// 5 s: the default moves at 3 s on the case clock, mid-tone.
#define TONE_FRAMES (RATE * 5)
/// The default must have moved with at least this much of the tone left.
#define LEFT_AFTER_MOVE (RATE * 1)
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

/// A rotating phasor: left 880 Hz at 0.5, the right channel silent.
static struct {
    double cw, sw, x, y;
} osc_;

static void osc_start(void) {
    double w = 2 * PI * 880 / RATE;
    osc_.cw = cosine(w);
    osc_.sw = sine(w);
    osc_.x = 1;
    osc_.y = 0;
}

static void osc_fill(float *p, UINT32 frames) {
    for (UINT32 i = 0; i < frames; i++) {
        p[2 * i] = (float)(0.5 * osc_.y);
        p[2 * i + 1] = 0;
        double nx = osc_.x * osc_.cw - osc_.y * osc_.sw, ny = osc_.y * osc_.cw + osc_.x * osc_.sw;
        osc_.x = nx, osc_.y = ny;
    }
}

// ------------------------------------------------------------ properties

/// SetClientProperties on a fresh client (D483 item 6): each refusal pins
/// the field mmdevapi reads for it; Windows 8's 12-byte form ignores
/// `Options`. `eCategory` is kept and never read back.
static void client_properties(Family *f, IMMDevice *sink) {
    IAudioClient *c = PAT;
    is(f, "IMMDevice::Activate(IAudioClient)", (unsigned)M(sink, Activate, &g_iid_client, CLSCTX_ALL, 0, (void **)&c),
       S_OK);
    if (!live(c))
        return;
    IAudioClient2 *c2 = PAT;
    is(f, "QI IAudioClient2", (unsigned)M(c, QueryInterface, &g_iid_client2, (void **)&c2), S_OK);
    if (live(c2)) {
        AudioClientProperties p;
        is(f, "SetClientProperties(NULL)", (unsigned)M(c2, SetClientProperties, 0), E_POINTER);
        memset(&p, 0, sizeof p);
        p.cbSize = sizeof p;
        p.eCategory = AudioCategory_GameMedia;
        is(f, "SetClientProperties", (unsigned)M(c2, SetClientProperties, &p), S_OK);
        p.Options = (AUDCLNT_STREAMOPTIONS)3;
        is(f, "SetClientProperties RAW and MATCH_FORMAT", (unsigned)M(c2, SetClientProperties, &p), S_OK);
        p.Options = (AUDCLNT_STREAMOPTIONS)4;
        is(f, "SetClientProperties with another option", (unsigned)M(c2, SetClientProperties, &p), E_INVALIDARG);
        p.cbSize = 12;
        is(f, "Windows 8's 12 bytes ignore Options", (unsigned)M(c2, SetClientProperties, &p), S_OK);
        p.cbSize = 20;
        p.Options = (AUDCLNT_STREAMOPTIONS)0;
        is(f, "SetClientProperties of 20 bytes", (unsigned)M(c2, SetClientProperties, &p), E_INVALIDARG);
        p.cbSize = sizeof p;
        p.bIsOffload = TRUE;
        is(f, "SetClientProperties with offload", (unsigned)M(c2, SetClientProperties, &p), E_OFFLOAD_NOT_CAPABLE_);
        p.cbSize = 12;
        is(f, "SetClientProperties of 12 bytes with offload", (unsigned)M(c2, SetClientProperties, &p),
           E_OFFLOAD_NOT_CAPABLE_);
        M(c2, Release);
    }
    is(f, "the client's last Release", M(c, Release), 0);
}

/// PKEY_AudioEngine_DeviceFormat in the endpoint's store (D490 item 3).
static void device_format(Family *f, IMMDevice *sink) {
    IPropertyStore *s = PAT;
    is(f, "OpenPropertyStore", (unsigned)M(sink, OpenPropertyStore, STGM_READ, &s), S_OK);
    if (!live(s))
        return;
    PROPERTYKEY key;
    memset(&key, 0xcc, sizeof key);
    is(f, "GetAt(1)", (unsigned)M(s, GetAt, 1, &key), S_OK);
    yes(f, "GetAt(1) is PKEY_AudioEngine_DeviceFormat",
        geq(&key.fmtid, &k_devfmt.fmtid) && key.pid == k_devfmt.pid);
    PROPVARIANT v;
    memset(&v, 0xcc, sizeof v);
    is(f, "GetValue DeviceFormat", (unsigned)M(s, GetValue, &k_devfmt, &v), S_OK);
    is(f, "VT_BLOB", v.vt, VT_BLOB);
    is(f, "the blob's 40 bytes", v.blob.cbSize, 40);
    const unsigned char *b = v.blob.pBlobData;
    yes(f, "a WAVEFORMATEXTENSIBLE (tag 0xFFFE, cbSize 22)",
        live(b) && (b[0] | b[1] << 8) == 0xFFFE && (b[16] | b[17] << 8) == 22);
    is(f, "PropVariantClear frees the blob", (unsigned)pv_clear(&v), S_OK);
    is(f, "cleared to VT_EMPTY", v.vt, VT_EMPTY);
    M(s, Release);
}

static void family_properties(IMMDevice *sink) {
    client_properties(&properties_, sink);
    device_format(&properties_, sink);
}

// ------------------------------------------------------------ fixed

static void family_fixed(IMMDevice *sink) {
    Family *f = &fixed_;
    IAudioClient *c = PAT;
    is(f, "IMMDevice::Activate(IAudioClient)", (unsigned)M(sink, Activate, &g_iid_client, CLSCTX_ALL, 0, (void **)&c),
       S_OK);
    if (!live(c))
        return;
    WAVEFORMATEX *mix = 0;
    is(f, "GetMixFormat", (unsigned)M(c, GetMixFormat, &mix), S_OK);
    if (!mix) {
        M(c, Release);
        return;
    }
    const WAVEFORMATEXTENSIBLE *x = (const WAVEFORMATEXTENSIBLE *)mix;
    yes(f, "the mix format is 48000 Hz float stereo",
        mix->nSamplesPerSec == RATE && mix->nChannels == 2 && mix->wFormatTag == WAVE_FORMAT_EXTENSIBLE &&
            geq(&x->SubFormat, &g_sub_float));
    is(f, "Initialize", (unsigned)M(c, Initialize, AUDCLNT_SHAREMODE_SHARED, SF_EVENT, 0, 0, mix, 0), S_OK);
    co_free(mix);
    HANDLE ev = CreateEventW(0, FALSE, FALSE, 0);
    UINT32 cap = 0;
    IAudioRenderClient *rc = 0;
    is(f, "SetEventHandle", (unsigned)M(c, SetEventHandle, ev), S_OK);
    is(f, "GetBufferSize", (unsigned)M(c, GetBufferSize, &cap), S_OK);
    is(f, "IAudioRenderClient", (unsigned)M(c, GetService, &g_iid_render, (void **)&rc), S_OK);
    if (!rc || !cap) {
        rel(rc);
        CloseHandle(ev);
        M(c, Release);
        return;
    }
    is(f, "Start", (unsigned)M(c, Start), S_OK);
    osc_start();
    UINT32 written = 0, moved_at = 0;
    unsigned timeouts = 0, polls = 0;
    int moved = 0;
    while (written < TONE_FRAMES) {
        UINT32 pad = 0;
        HRESULT h = M(c, GetCurrentPadding, &pad);
        is(f, "GetCurrentPadding (never invalidated)", (unsigned)h, S_OK);
        if (h != S_OK)
            break;
        UINT32 n = cap - pad, left = TONE_FRAMES - written;
        if (n > left)
            n = left;
        BYTE *p = 0;
        if (n && M(rc, GetBuffer, n, &p) == S_OK && p) {
            osc_fill((float *)p, n);
            is(f, "ReleaseBuffer", (unsigned)M(rc, ReleaseBuffer, n, 0), S_OK);
            written += n;
        }
        // About every 50 ms, look whether the harness moved the default.
        if (!moved && ++polls % 5 == 0 && default_is("minwine hotplug sink")) {
            moved = 1;
            moved_at = written;
        }
        if (written < TONE_FRAMES && WaitForSingleObject(ev, 2000) != WAIT_OBJECT_0)
            timeouts++;
        if (timeouts > 2)
            break;
    }
    is(f, "every frame written", written, TONE_FRAMES);
    yes(f, "the default moved to the hotplug sink while the tone played", moved);
    yes(f, "at least 1 s of the tone was written after the move", moved && moved_at + LEFT_AFTER_MOVE <= TONE_FRAMES);
    UINT32 pad = 1;
    for (int i = 0; i < 200 && pad; i++) {
        if (M(c, GetCurrentPadding, &pad) != S_OK)
            break;
        if (pad && WaitForSingleObject(ev, 2000) != WAIT_OBJECT_0)
            timeouts++;
    }
    is(f, "the padding drained", pad, 0);
    is(f, "no event wait timed out", timeouts, 0);
    is(f, "Stop", (unsigned)M(c, Stop), S_OK);
    M(rc, Release);
    CloseHandle(ev);
    M(c, Release);
}

// ------------------------------------------------------------ main

static DWORD WINAPI run_families(void *arg) {
    (void)arg;
    is(&setup_, "families' MTA", (unsigned)co_init(0, COINIT_MULTITHREADED), S_OK);
    IMMDeviceEnumerator *e = PAT;
    co_create(&g_clsid_enum, 0, CLSCTX_INPROC_SERVER, &g_iid_enum, (void **)&e);
    if (!live(e)) {
        fail(&setup_, "an enumerator", 0, 1);
        return 0;
    }
    enum_ = e;
    IMMDevice *sink = find_sink();
    yes(&setup_, "minwine test sink", sink != 0);
    yes(&setup_, "the sink is the render default", default_is("minwine test sink"));
    if (sink) {
        family_properties(sink);
        family_fixed(sink);
    } else {
        fail(&properties_, "a sink", 0, 1);
        fail(&fixed_, "a sink to play on", 0, 1);
    }
    rel(sink);
    M(enum_, Release);
    co_uninit();
    return 0;
}

void entry(void) {
    HMODULE cb = LoadLibraryA("combase.dll");
    if (!(cb && GetProcAddress(cb, "minwine_com_set_pump"))) {
        out("observe native yes\nsetup: skipped native (needs the audio-loopback harness)\n"
            "properties: skipped native (needs the audio-loopback harness)\n"
            "fixed: skipped native (needs the audio-loopback harness)\nm9 wasapi fixed: pass\n");
        ExitProcess(0);
    }
    HMODULE ole = LoadLibraryA("ole32.dll");
    co_init = (co_init_fn)(void *)GetProcAddress(ole, "CoInitializeEx");
    co_uninit = (co_uninit_fn)(void *)GetProcAddress(ole, "CoUninitialize");
    co_create = (co_create_fn)(void *)GetProcAddress(ole, "CoCreateInstance");
    co_free = (co_free_fn)(void *)GetProcAddress(ole, "CoTaskMemFree");
    pv_clear = (pv_clear_fn)(void *)GetProcAddress(ole, "PropVariantClear");
    if (!co_init || !co_uninit || !co_create || !co_free || !pv_clear) {
        out("FAIL setup ole32 functions missing\nm9 wasapi fixed: fail\n");
        ExitProcess(1);
    }
    HANDLE t = CreateThread(0, 0, run_families, 0, 0, 0);
    if (t) {
        if (WaitForSingleObject(t, 50000) != WAIT_OBJECT_0)
            fail(&fixed_, "the families finished within 50 s", 0, 1);
        CloseHandle(t);
    } else {
        fail(&setup_, "families' thread", 0, 1);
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
    out(total ? "m9 wasapi fixed: fail\n" : "m9 wasapi fixed: pass\n");
    ExitProcess(total > 255 ? 255 : total);
}
