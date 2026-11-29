// level: kernel32-only
// cflags: -ffreestanding -fno-builtin -fms-extensions -Wno-c23-extensions -D_WIN32_WINNT=0x0A00
//
// M9 Task 32 (D529 item 3): the physical session's WASAPI tones, for the
// supervised run of D477 item 3 and for the audio-loopback profile.
// Self-checking with documented calls only (oracle = no: Wine's mmdevapi
// is not Windows'). The program uses the render default
// (GetDefaultAudioEndpoint(eRender, eConsole)) and no device name, so it
// runs unchanged in the user's PipeWire session, whose default is the
// output the user selected, and in the owned instance, whose default is
// `minwine test sink`.
//
// Two shared-mode, event-driven clients on that endpoint, one after the
// other:
// - tone A: left 880 Hz at 0.5, right silent, 600 ms, in the mix format
//   (32-bit float at 48000 Hz, D484; the program writes the left speaker
//   position, channel 0, and silence on every other channel);
// - tone B: right 1320 Hz at 0.25, left silent, 600 ms, from a 44100 Hz
//   16-bit stereo client through AUTOCONVERTPCM | SRC_DEFAULT_QUALITY.
// xtask records the tones: the sink's monitor in audio-loopback (D476),
// the analog input through the cable in physical-audio (D529 item 5).
// Each client stops and releases as soon as its padding reaches 0: what
// the engine has read still plays on Windows, so the recorded tones must
// be whole (D531: before it, the immediate Release left tone B 1154
// frames short).
//
// Families: tone-a, tone-b. Each prints "<family>: ok" or "FAIL <family>
// <what>" for its first failed check (names only, no values), then
// "m9 wasapi physical: pass|fail"; the exit code is the failures.

#include "k32.h"
#include <mmdeviceapi.h>
#include <audioclient.h>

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

static int memcmp_(const void *a, const void *b, unsigned n) {
    const unsigned char *x = a, *y = b;
    for (unsigned i = 0; i < n; i++)
        if (x[i] != y[i])
            return 1;
    return 0;
}

// ------------------------------------------------------------ GUIDs (Microsoft's headers' values)

#define G(n, a, b, c, d0, d1, d2, d3, d4, d5, d6, d7)                                                                 \
    static const GUID n = {a, b, c, {d0, d1, d2, d3, d4, d5, d6, d7}}
G(g_clsid_enum, 0xBCDE0395, 0xE52F, 0x467C, 0x8E, 0x3D, 0xC4, 0x57, 0x92, 0x91, 0x69, 0x2E);
G(g_iid_enum, 0xA95664D2, 0x9614, 0x4F35, 0xA7, 0x46, 0xDE, 0x8D, 0xB6, 0x36, 0x17, 0xE6);
G(g_iid_client, 0x1CB9AD4C, 0xDBFA, 0x4c32, 0xB1, 0x78, 0xC2, 0xF5, 0x68, 0xA7, 0x03, 0xB2);
G(g_iid_render, 0xF294ACFC, 0x3146, 0x4483, 0xA7, 0xBF, 0xAD, 0xDC, 0xA7, 0xC2, 0x60, 0xE2);
G(g_sub_float, 0x00000003, 0x0000, 0x0010, 0x80, 0x00, 0x00, 0xaa, 0x00, 0x38, 0x9b, 0x71);

#define M(p, f, ...) ((p)->lpVtbl->f((p), ##__VA_ARGS__))
#define SF_EVENT 0x00040000u
#define SF_AUTOCONVERT 0x80000000u
#define SF_SRC_DEFAULT 0x08000000u

typedef HRESULT(WINAPI *co_init_fn)(void *, DWORD);
typedef void(WINAPI *co_uninit_fn)(void);
typedef HRESULT(WINAPI *co_create_fn)(REFCLSID, IUnknown *, DWORD, REFIID, void **);
typedef void(WINAPI *co_free_fn)(void *);
static co_init_fn co_init;
static co_uninit_fn co_uninit;
static co_create_fn co_create;
static co_free_fn co_free;

// ------------------------------------------------------------ checks

typedef struct {
    const char *name;
    int failures;
    const char *first;
} Family;

static Family tone_a_ = {"tone-a"}, tone_b_ = {"tone-b"};

static void yes(Family *f, const char *what, int cond) {
    if (cond)
        return;
    if (!f->failures++)
        f->first = what;
}

static void ok(Family *f, const char *what, HRESULT h) {
    yes(f, what, h == S_OK);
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

#define A_RATE 48000
#define A_FRAMES (A_RATE * 600 / 1000)
#define A_MAX_CH 8
#define B_RATE 44100
#define B_FRAMES (B_RATE * 600 / 1000)
static float tone_a_buf_[A_MAX_CH * A_FRAMES];
static short tone_b_buf_[2 * B_FRAMES];

/// Tone A for `ch` channels: left (channel 0) 880 Hz at 0.5. Tone B:
/// right 1320 Hz at 0.25, 16-bit stereo. A rotation by a fixed angle per
/// sample, in double, from phase 0.
static void make_tones(unsigned ch) {
    double w = 2 * PI * 880 / A_RATE, cw = cosine(w), sw = sine(w), x = 1, y = 0;
    for (int i = 0; i < A_FRAMES; i++) {
        for (unsigned c = 0; c < ch; c++)
            tone_a_buf_[ch * i + c] = c == 0 ? (float)(0.5 * y) : 0.0f;
        double nx = x * cw - y * sw, ny = y * cw + x * sw;
        x = nx, y = ny;
    }
    w = 2 * PI * 1320 / B_RATE, cw = cosine(w), sw = sine(w), x = 1, y = 0;
    for (int i = 0; i < B_FRAMES; i++) {
        double v = 0.25 * 32767 * y;
        tone_b_buf_[2 * i] = 0;
        tone_b_buf_[2 * i + 1] = (short)(v < 0 ? v - 0.5 : v + 0.5);
        double nx = x * cw - y * sw, ny = y * cw + x * sw;
        x = nx, y = ny;
    }
}

// ------------------------------------------------------------ one tone

static IMMDevice *dev_;

/// Play `frames` of `src` (`align` bytes each) on a fresh shared-mode,
/// event-driven client in `fmt`, refilling on each event, then wait for
/// the padding to drain, then stop and release at once (D531).
static void play(Family *f, const WAVEFORMATEX *fmt, DWORD flags, const BYTE *src, UINT32 frames, UINT32 align) {
    IAudioClient *c = 0;
    IAudioRenderClient *rc = 0;
    HANDLE ev = CreateEventW(0, FALSE, FALSE, 0);
    ok(f, "Activate", M(dev_, Activate, &g_iid_client, CLSCTX_ALL, 0, (void **)&c));
    if (!c)
        return;
    ok(f, "Initialize", M(c, Initialize, AUDCLNT_SHAREMODE_SHARED, SF_EVENT | flags, 0, 0, fmt, 0));
    ok(f, "SetEventHandle", M(c, SetEventHandle, ev));
    ok(f, "IAudioRenderClient", M(c, GetService, &g_iid_render, (void **)&rc));
    UINT32 cap = 0, written = 0, pad = 0;
    ok(f, "GetBufferSize", M(c, GetBufferSize, &cap));
    if (!rc || !cap || f->failures) {
        if (rc)
            M(rc, Release);
        M(c, Release);
        CloseHandle(ev);
        return;
    }
    unsigned timeouts = 0;
    for (int first = 1; written < frames; first = 0) {
        if (!first && WaitForSingleObject(ev, 2000) != WAIT_OBJECT_0) {
            timeouts++;
            break;
        }
        if (M(c, GetCurrentPadding, &pad) != S_OK) {
            yes(f, "GetCurrentPadding", 0);
            break;
        }
        UINT32 n = cap - pad, left = frames - written;
        if (n > left)
            n = left;
        BYTE *p = 0;
        if (n) {
            if (M(rc, GetBuffer, n, &p) != S_OK || !p) {
                yes(f, "GetBuffer", 0);
                break;
            }
            memcpy(p, src + (size_t)written * align, (size_t)n * align);
            ok(f, "ReleaseBuffer", M(rc, ReleaseBuffer, n, 0));
            written += n;
        }
        if (first)
            ok(f, "Start", M(c, Start));
    }
    yes(f, "no wait timed out", timeouts == 0);
    yes(f, "every frame written", written == frames);
    for (unsigned i = 0; i < 200; i++) {
        if (M(c, GetCurrentPadding, &pad) != S_OK || pad == 0)
            break;
        if (WaitForSingleObject(ev, 2000) != WAIT_OBJECT_0)
            break;
    }
    yes(f, "the padding drained", pad == 0);
    // No wait: what the engine has read plays after Stop and Release
    // (D531), and the recording checks it.
    ok(f, "Stop", M(c, Stop));
    M(rc, Release);
    M(c, Release);
    CloseHandle(ev);
}

static void tone_a(void) {
    Family *f = &tone_a_;
    IAudioClient *probe = 0;
    WAVEFORMATEX *mix = 0;
    ok(f, "Activate for the mix format", M(dev_, Activate, &g_iid_client, CLSCTX_ALL, 0, (void **)&probe));
    if (!probe)
        return;
    ok(f, "GetMixFormat", M(probe, GetMixFormat, &mix));
    M(probe, Release);
    if (!mix)
        return;
    const WAVEFORMATEXTENSIBLE *x = (const WAVEFORMATEXTENSIBLE *)mix;
    int fl = mix->wFormatTag == WAVE_FORMAT_IEEE_FLOAT ||
             (mix->wFormatTag == WAVE_FORMAT_EXTENSIBLE && mix->cbSize >= 22 &&
              !memcmp_(&x->SubFormat, &g_sub_float, sizeof(GUID)));
    yes(f, "the mix format is 32-bit float at 48000 Hz (D484)",
        fl && mix->wBitsPerSample == 32 && mix->nSamplesPerSec == A_RATE);
    yes(f, "the mix format has two to eight channels", mix->nChannels >= 2 && mix->nChannels <= A_MAX_CH);
    if (!f->failures) {
        make_tones(mix->nChannels);
        play(f, mix, 0, (const BYTE *)tone_a_buf_, A_FRAMES, mix->nBlockAlign);
    }
    co_free(mix);
}

static void tone_b(void) {
    WAVEFORMATEX w;
    memset(&w, 0, sizeof w);
    w.wFormatTag = WAVE_FORMAT_PCM;
    w.nChannels = 2;
    w.nSamplesPerSec = B_RATE;
    w.wBitsPerSample = 16;
    w.nBlockAlign = 4;
    w.nAvgBytesPerSec = B_RATE * 4;
    play(&tone_b_, &w, SF_AUTOCONVERT | SF_SRC_DEFAULT, (const BYTE *)tone_b_buf_, B_FRAMES, 4);
}

static DWORD WINAPI run(void *arg) {
    (void)arg;
    ok(&tone_a_, "CoInitializeEx (MTA)", co_init(0, COINIT_MULTITHREADED));
    IMMDeviceEnumerator *e = 0;
    ok(&tone_a_, "the enumerator", co_create(&g_clsid_enum, 0, CLSCTX_INPROC_SERVER, &g_iid_enum, (void **)&e));
    if (e)
        ok(&tone_a_, "the render default", M(e, GetDefaultAudioEndpoint, eRender, eConsole, &dev_));
    if (dev_) {
        tone_a();
        Sleep(300);
        tone_b();
        M(dev_, Release);
    } else {
        yes(&tone_b_, "the render default", 0);
    }
    if (e)
        M(e, Release);
    co_uninit();
    return 0;
}

void entry(void) {
    HMODULE ole = LoadLibraryA("ole32.dll");
    co_init = (co_init_fn)(void *)GetProcAddress(ole, "CoInitializeEx");
    co_uninit = (co_uninit_fn)(void *)GetProcAddress(ole, "CoUninitialize");
    co_create = (co_create_fn)(void *)GetProcAddress(ole, "CoCreateInstance");
    co_free = (co_free_fn)(void *)GetProcAddress(ole, "CoTaskMemFree");
    if (!co_init || !co_uninit || !co_create || !co_free) {
        out("FAIL tone-a ole32 functions missing\nm9 wasapi physical: fail\n");
        ExitProcess(1);
    }
    make_tones(2);
    HANDLE t = CreateThread(0, 0, run, 0, 0, 0);
    if (!t || WaitForSingleObject(t, 30000) != WAIT_OBJECT_0)
        yes(&tone_b_, "the tones finished within 30 s", 0);
    if (t)
        CloseHandle(t);
    Family *fams[] = {&tone_a_, &tone_b_};
    int total = 0;
    for (int i = 0; i < 2; i++) {
        total += fams[i]->failures;
        out(fams[i]->failures ? "FAIL " : "");
        out(fams[i]->name);
        if (fams[i]->failures) {
            out(" ");
            out(fams[i]->first);
            out("\n");
        } else {
            out(": ok\n");
        }
    }
    out(total ? "m9 wasapi physical: fail\n" : "m9 wasapi physical: pass\n");
    ExitProcess(total > 255 ? 255 : total);
}
