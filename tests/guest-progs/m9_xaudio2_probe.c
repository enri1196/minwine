// level: kernel32-only
// cflags: -ffreestanding -fno-builtin -fms-extensions -fasynchronous-unwind-tables -D_WIN32_WINNT=0x0A00
//
// M9 Task 34 (D552 item 2; not run yet): an observation-only probe of
// XAudio2 2.9 (xaudio2_9.dll) on native Windows, for what Microsoft's
// documentation leaves open in D549 and D550: the DLL's exports and
// ordinals, XAudio2Create's flags and processors, QueryInterface answers,
// mastering voices by device ID, the session XAudio2's output joins, the
// source format matrix, buffer and loop region errors, the order and
// thread of every callback, operation sets, parameter limits, voice and
// engine lifetimes, the built-in effects and a program's own XAPO,
// GetPerformanceData, and X3DAudio reference values. No verdict and no
// golden: every line is "observe <family>-<key> <value...>" and the
// program exits 0.
//
// Line conventions (as m9_wasapi_probe's):
// - HRESULTs and flags print in hex, counts and sizes in decimal, floats
//   with 6 decimals ("big:<bits>" past 1e15).
// - Pointers, handles and thread ids never print: an out-pointer is filled
//   with a pattern before the call and prints as "null", "untouched" or
//   "set"; threads print as t0 (the family's own thread) and t1, t2... in
//   the order first seen; a buffer context prints as the number the probe
//   gave it.
// - Endpoint IDs print as their index in IMMDeviceEnumerator's active
//   render list only.
// - Timing prints rounded to 0.1 ms and is evidence only.
//
// Families, each in its own thread (m9probe.h's runner, at most 60 s,
// exceptions caught): exports, com (D557: before any family initializes
// COM), create, mastering, session, formats, buffers, callbacks, opsets,
// params, lifetime, effects, perf, adpcm2 (D556), matrix, filter, graph,
// perf2 (D558), x3daudio, custom-xapo, followup (D561, D563),
// lifetime-callback. The slice-4
// families (com, adpcm2 to perf2) were added after run r1; the others'
// keys are unchanged, so r1 and later runs compare. The families that need a mastering
// voice print "skipped no-master <hr>" without one, which is what a runner
// without an audio device shows. custom-xapo and lifetime-callback are
// last: a program's XAPO and calls made from inside callbacks are the
// likeliest to hang; lifetime-callback has its own watchdog that prints
// and ends the process after 8 s.
//
// Sound: silence, except a 440 Hz tone at amplitude 0.05 for 200 ms in the
// effects family (the volume meter needs a signal). It plays on the CI
// runner's virtual cable only.
//
// COM is declared through llvm-mingw's xaudio2.h and xapo.h (mingw-w64's
// headers); a slot order that differed from Windows' would show here as
// wrong answers or faults (D549 item 1). X3DAudio's structures come from
// llvm-mingw's x3daudio.h; for the members used here their layout is the
// same packed or not.
//
// Runs (D552 item 2): m9-inherit-windows with programs=m9_xaudio2_probe,
// audio=none and audio=vbcable, each with the user's yes.

#include "m9probe.h"
#include <mmdeviceapi.h>
#include <audioclient.h>
#include <audiopolicy.h>
#include <xaudio2.h>
#include <xapo.h>
#include <x3daudio.h>

#pragma clang diagnostic ignored "-Wunused-function"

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

#define N(a) (sizeof(a) / sizeof((a)[0]))
#define M(p, f, ...) ((p)->lpVtbl->f((p), ##__VA_ARGS__))
#define PAT ((void *)(ULONG_PTR)0xccccccccccccccccull)

#ifndef XAUDIO2_NO_VIRTUAL_AUDIO_CLIENT
#define XAUDIO2_NO_VIRTUAL_AUDIO_CLIENT 0x10000
#endif
#ifndef XAUDIO2_1024_QUANTUM
#define XAUDIO2_1024_QUANTUM 0x8000
#endif
#define PROC_DEFAULT ((XAUDIO2_PROCESSOR)XAUDIO2_DEFAULT_PROCESSOR)

static HMODULE xa_, ole32_;

#define OF(name) ((__typeof__(&name))(void *)resolve(ole32_, #name))
#define CoInitializeEx(...) OF(CoInitializeEx)(__VA_ARGS__)
#define CoUninitialize(...) OF(CoUninitialize)(__VA_ARGS__)
#define CoCreateInstance(...) OF(CoCreateInstance)(__VA_ARGS__)
#define CoTaskMemFree(...) OF(CoTaskMemFree)(__VA_ARGS__)
#define CoTaskMemAlloc(...) OF(CoTaskMemAlloc)(__VA_ARGS__)

typedef HRESULT(WINAPI *create_fn)(IXAudio2 **, UINT32, XAUDIO2_PROCESSOR);
typedef HRESULT(WINAPI *createv_fn)(IXAudio2 **, UINT32, XAUDIO2_PROCESSOR, DWORD);
typedef HRESULT(WINAPI *fx_fn)(IUnknown **);
typedef HRESULT(WINAPI *createfx_fn)(REFCLSID, IUnknown **, const void *, UINT32);
typedef HRESULT(WINAPI *x3dinit_fn)(UINT32, float, BYTE *);
typedef void(WINAPI *x3dcalc_fn)(const BYTE *, const X3DAUDIO_LISTENER *, const X3DAUDIO_EMITTER *, UINT32,
                                 X3DAUDIO_DSP_SETTINGS *);
static create_fn create_;
static createv_fn createv_;

// ------------------------------------------------------------ GUIDs (Microsoft's headers' values)

#define G(n, a, b, c, d0, d1, d2, d3, d4, d5, d6, d7)                                                                 \
    static const GUID n = {a, b, c, {d0, d1, d2, d3, d4, d5, d6, d7}}
G(g_iid_unknown, 0x00000000, 0x0000, 0x0000, 0xC0, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x46);
G(g_iid_marshal, 0x00000003, 0x0000, 0x0000, 0xC0, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x46);
G(g_iid_agile, 0x94ea2b94, 0xe9cc, 0x49e0, 0xc0, 0xff, 0xee, 0x64, 0xca, 0x8f, 0x5b, 0x90);
G(g_iid_xa29, 0x2b02e3cf, 0x2e0b, 0x4ec3, 0xbe, 0x45, 0x1b, 0x2a, 0x3f, 0xe7, 0x21, 0x0d);
G(g_iid_xa28, 0x60d8dac8, 0x5aa1, 0x4e8e, 0xb5, 0x97, 0x2f, 0x5e, 0x28, 0x83, 0xd4, 0x84);
G(g_iid_xa27, 0x8bcf1f58, 0x9fe7, 0x4583, 0x8a, 0xc6, 0xe2, 0xad, 0xc4, 0x65, 0xc8, 0xbb);
G(g_iid_xaext, 0x84ac29bb, 0xd619, 0x44d2, 0xb1, 0x97, 0xe4, 0xac, 0xf7, 0xdf, 0x3e, 0xd6);
G(g_iid_xapo, 0xa410b984, 0x9839, 0x4819, 0xa0, 0xbe, 0x28, 0x56, 0xae, 0x6b, 0x3a, 0xdb);
G(g_iid_xapoparams, 0x26d95c66, 0x80f2, 0x499a, 0xad, 0x54, 0x5a, 0xe7, 0xf0, 0x1c, 0x6d, 0x98);
G(g_iid_xapo27, 0xa90bc001, 0xe897, 0xe897, 0x55, 0xe4, 0x9e, 0x47, 0x00, 0x00, 0x00, 0x00);
G(g_clsid_fxeq, 0xf5e01117, 0xd6c4, 0x485a, 0xa3, 0xf5, 0x69, 0x51, 0x96, 0xf3, 0xdb, 0xfa);
G(g_clsid_fxlimiter, 0xc4137916, 0x2be1, 0x46fd, 0x85, 0x99, 0x44, 0x15, 0x36, 0xf4, 0x98, 0x56);
G(g_clsid_fxreverb, 0x7d9aca56, 0xcb68, 0x4807, 0xb6, 0x32, 0xb1, 0x37, 0x35, 0x2e, 0x85, 0x96);
G(g_clsid_fxecho, 0x5039d740, 0xf736, 0x449a, 0x84, 0xd3, 0xa5, 0x62, 0x02, 0x55, 0x7b, 0x87);
G(g_clsid_fxeq27, 0xa90bc001, 0xe897, 0xe897, 0x74, 0x39, 0x43, 0x55, 0x00, 0x00, 0x00, 0x00);
G(g_clsid_enum, 0xBCDE0395, 0xE52F, 0x467C, 0x8E, 0x3D, 0xC4, 0x57, 0x92, 0x91, 0x69, 0x2E);
G(g_iid_enum, 0xA95664D2, 0x9614, 0x4F35, 0xA7, 0x46, 0xDE, 0x8D, 0xB6, 0x36, 0x17, 0xE6);
G(g_iid_sessmgr2, 0x77AA99A0, 0x1BD6, 0x484F, 0x8B, 0xC7, 0x2C, 0x65, 0x4C, 0x9A, 0x9B, 0x6F);
G(g_iid_session2, 0xbfb7ff88, 0x7239, 0x4fc9, 0x8f, 0xa2, 0x07, 0xc9, 0x50, 0xbe, 0x9c, 0x6d);
G(g_iid_random, 0x12345678, 0x1234, 0x5678, 0x9a, 0xbc, 0xde, 0xf0, 0x12, 0x34, 0x56, 0x78);
G(g_sub_pcm, 0x00000001, 0x0000, 0x0010, 0x80, 0x00, 0x00, 0xaa, 0x00, 0x38, 0x9b, 0x71);
G(g_sub_float, 0x00000003, 0x0000, 0x0010, 0x80, 0x00, 0x00, 0xaa, 0x00, 0x38, 0x9b, 0x71);
G(g_sub_adpcm, 0x00000002, 0x0000, 0x0010, 0x80, 0x00, 0x00, 0xaa, 0x00, 0x38, 0x9b, 0x71);
G(g_sub_wma2, 0x00000161, 0x0000, 0x0010, 0x80, 0x00, 0x00, 0xaa, 0x00, 0x38, 0x9b, 0x71);

static int geq(const GUID *a, const GUID *b) {
    const unsigned char *x = (const unsigned char *)a, *y = (const unsigned char *)b;
    for (int i = 0; i < 16; i++)
        if (x[i] != y[i])
            return 0;
    return 1;
}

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

/// A float with 6 decimals; past 1e15 its bits.
static void put_f(float f) {
    double v = f;
    if (v != v) {
        out("nan");
        return;
    }
    if (v < 0) {
        out("-");
        v = -v;
    }
    if (v > 1e15) {
        union {
            float f;
            unsigned u;
        } b = {f};
        out("big:");
        hex(b.u);
        return;
    }
    long long ip = (long long)v;
    long long f6 = (long long)((v - (double)ip) * 1000000.0 + 0.5);
    if (f6 >= 1000000) {
        ip++;
        f6 -= 1000000;
    }
    dec(ip);
    out(".");
    char t[6];
    for (int i = 5; i >= 0; i--) {
        t[i] = (char)('0' + f6 % 10);
        f6 /= 10;
    }
    out_n(t, 6);
}
static void obs_f(const char *a, const char *b, float f) {
    head(a, b);
    put_f(f);
    out("\n");
}

/// A call that may fault, under __try: "<hr>" or "fault <code>".
#define TRY_HR(name, expr)                                                                                            \
    do {                                                                                                               \
        DWORD c_ = 0;                                                                                                  \
        HRESULT h_ = 0;                                                                                                \
        __try {                                                                                                        \
            h_ = (expr);                                                                                               \
        } __except (EXCEPTION_EXECUTE_HANDLER) {                                                                       \
            c_ = GetExceptionCode();                                                                                   \
        }                                                                                                              \
        head(name, "");                                                                                                \
        if (c_) {                                                                                                      \
            out("fault ");                                                                                             \
            hex(c_);                                                                                                   \
        } else {                                                                                                       \
            hex((unsigned)h_);                                                                                         \
        }                                                                                                              \
        out("\n");                                                                                                     \
    } while (0)

/// A void call that may fault: "ok" or "fault <code>".
#define TRY_VOID(name, stmt)                                                                                          \
    do {                                                                                                               \
        DWORD c_ = 0;                                                                                                  \
        __try {                                                                                                        \
            stmt;                                                                                                      \
        } __except (EXCEPTION_EXECUTE_HANDLER) {                                                                       \
            c_ = GetExceptionCode();                                                                                   \
        }                                                                                                              \
        head(name, "");                                                                                                \
        if (c_) {                                                                                                      \
            out("fault ");                                                                                             \
            hex(c_);                                                                                                   \
        } else {                                                                                                       \
            out("ok");                                                                                                 \
        }                                                                                                              \
        out("\n");                                                                                                     \
    } while (0)

static LARGE_INTEGER qf_;
static LONGLONG qpc(void) {
    LARGE_INTEGER t;
    QueryPerformanceCounter(&t);
    return t.QuadPart;
}
static long long tenth_ms(LONGLONG d) {
    return qf_.QuadPart ? d * 10000 / qf_.QuadPart : -1;
}

// ------------------------------------------------------------ threads as relations

static DWORD tids_[16];
static unsigned ntids_;
static CRITICAL_SECTION tidlock_;

/// t0 is the family's own thread (set by tid_reset); others in order seen.
static unsigned tid_index(DWORD id) {
    EnterCriticalSection(&tidlock_);
    unsigned i = 0;
    for (; i < ntids_; i++)
        if (tids_[i] == id)
            break;
    if (i == ntids_ && ntids_ < 16)
        tids_[ntids_++] = id;
    LeaveCriticalSection(&tidlock_);
    return i;
}
static void tid_reset(void) {
    EnterCriticalSection(&tidlock_);
    ntids_ = 1;
    tids_[0] = GetCurrentThreadId();
    LeaveCriticalSection(&tidlock_);
}
static unsigned tid_count(void) {
    return ntids_;
}

// ------------------------------------------------------------ formats and data

static void pcm(WAVEFORMATEX *f, WORD tag, unsigned ch, unsigned rate, unsigned bits) {
    zero(f, sizeof *f);
    f->wFormatTag = tag;
    f->nChannels = (WORD)ch;
    f->nSamplesPerSec = rate;
    f->wBitsPerSample = (WORD)bits;
    f->nBlockAlign = (WORD)(ch * bits / 8);
    f->nAvgBytesPerSec = rate * f->nBlockAlign;
}

static void ext(WAVEFORMATEXTENSIBLE *x, const GUID *sub, unsigned ch, unsigned rate, unsigned bits, unsigned valid,
                DWORD mask) {
    zero(x, sizeof *x);
    pcm(&x->Format, WAVE_FORMAT_EXTENSIBLE, ch, rate, bits);
    x->Format.cbSize = 22;
    x->Samples.wValidBitsPerSample = (WORD)valid;
    x->dwChannelMask = mask;
    x->SubFormat = *sub;
}

/// MS-ADPCM's format with the seven standard coefficient pairs.
typedef struct {
    WAVEFORMATEX wfx;
    WORD samples_per_block;
    WORD num_coef;
    short coef[14];
} Adpcm;

static void adpcm(Adpcm *a, unsigned ch, unsigned rate, unsigned block, unsigned spb) {
    static const short c[14] = {256, 0, 512, -256, 0, 0, 192, 64, 240, 0, 460, -208, 392, -232};
    zero(a, sizeof *a);
    a->wfx.wFormatTag = WAVE_FORMAT_ADPCM;
    a->wfx.nChannels = (WORD)ch;
    a->wfx.nSamplesPerSec = rate;
    a->wfx.nBlockAlign = (WORD)block;
    a->wfx.nAvgBytesPerSec = rate * block / spb;
    a->wfx.wBitsPerSample = 4;
    a->wfx.cbSize = 32;
    a->samples_per_block = (WORD)spb;
    a->num_coef = 7;
    for (int i = 0; i < 14; i++)
        a->coef[i] = c[i];
}

static short silence_[48000];   // 1 s of 16-bit mono silence at 48 kHz
static short tone_[9600];       // 200 ms of 440 Hz at 0.05, 16-bit mono 48 kHz
static unsigned char adpcm_[4096];  // silent MS-ADPCM blocks (zero deltas)

static void make_tone(void) {
    // A rotation by the per-sample angle, its sine and cosine by series.
    double x = 2.0 * 3.14159265358979 * 440.0 / 48000.0, x2 = x * x;
    double s = x * (1 - x2 / 6 * (1 - x2 / 20 * (1 - x2 / 42)));
    double c = 1 - x2 / 2 * (1 - x2 / 12 * (1 - x2 / 30));
    double re = 1, im = 0;
    for (unsigned i = 0; i < N(tone_); i++) {
        tone_[i] = (short)(im * 0.05 * 32767.0);
        double r = re * c - im * s;
        im = re * s + im * c;
        re = r;
    }
}

static void mkbuf(XAUDIO2_BUFFER *b, const void *data, UINT32 bytes, UINT32 ctx) {
    zero(b, sizeof *b);
    b->AudioBytes = bytes;
    b->pAudioData = (const BYTE *)data;
    b->pContext = (void *)(ULONG_PTR)ctx;
}

// ------------------------------------------------------------ callbacks

/// A voice callback that records what it is called with, and on which
/// thread. Pass callbacks are counted; the rest go to the trace.
typedef struct {
    IXAudio2VoiceCallback iface;
    volatile LONG pass_start, pass_end, buf_start, buf_end, loop_end, stream_end, errors;
    volatile LONG last_bytes;
    unsigned seq_full;  // trace every call while below this count
    volatile LONG calls;
    HANDLE ended;       // set at OnStreamEnd
    IXAudio2SourceVoice *destroy_on_end;  // lifetime-callback
    volatile LONG destroy_done;
    volatile LONGLONG destroy_ticks;
    volatile LONG after_destroy;  // calls after DestroyVoice returned
} VCB;

static volatile LONG engine_passes_;  // OnProcessingPassStart count of the current engine callback

static void vtrace(VCB *v, const char *kind, long long arg) {
    LONG n = InterlockedIncrement(&v->calls);
    if (v->destroy_done)
        InterlockedIncrement(&v->after_destroy);
    int pass = !kind[0] || (kind[0] == 'v' && kind[1] == 'p');
    if (pass && (unsigned)n > v->seq_full)
        return;
    char t[64];
    unsigned k = 0;
    while (*kind)
        t[k++] = *kind++;
    if (arg >= 0) {
        t[k++] = ':';
        const char *s = num(arg);
        while (*s)
            t[k++] = *s++;
    }
    t[k++] = '@';
    t[k++] = 't';
    const char *s = num(tid_index(GetCurrentThreadId()));
    while (*s)
        t[k++] = *s++;
    t[k++] = '#';
    s = num(engine_passes_);
    while (*s)
        t[k++] = *s++;
    t[k] = 0;
    tr(t);
}

static VCB *vcb(IXAudio2VoiceCallback *i) {
    return (VCB *)i;
}
static void STDMETHODCALLTYPE vcb_pass_start(IXAudio2VoiceCallback *i, UINT32 bytes) {
    InterlockedIncrement(&vcb(i)->pass_start);
    vcb(i)->last_bytes = (LONG)bytes;
    vtrace(vcb(i), "vps", bytes);
}
static void STDMETHODCALLTYPE vcb_pass_end(IXAudio2VoiceCallback *i) {
    InterlockedIncrement(&vcb(i)->pass_end);
    vtrace(vcb(i), "vpe", -1);
}
static void STDMETHODCALLTYPE vcb_stream_end(IXAudio2VoiceCallback *i) {
    InterlockedIncrement(&vcb(i)->stream_end);
    vtrace(vcb(i), "se", -1);
    if (vcb(i)->ended)
        SetEvent(vcb(i)->ended);
}
static void STDMETHODCALLTYPE vcb_buf_start(IXAudio2VoiceCallback *i, void *ctx) {
    InterlockedIncrement(&vcb(i)->buf_start);
    vtrace(vcb(i), "bs", (long long)(ULONG_PTR)ctx);
}
static void STDMETHODCALLTYPE vcb_buf_end(IXAudio2VoiceCallback *i, void *ctx) {
    VCB *v = vcb(i);
    InterlockedIncrement(&v->buf_end);
    vtrace(v, "be", (long long)(ULONG_PTR)ctx);
    if (v->destroy_on_end) {
        IXAudio2SourceVoice *s = v->destroy_on_end;
        v->destroy_on_end = 0;
        LONGLONG t0 = qpc();
        M(s, DestroyVoice);
        v->destroy_ticks = qpc() - t0;
        v->destroy_done = 1;
    }
}
static void STDMETHODCALLTYPE vcb_loop_end(IXAudio2VoiceCallback *i, void *ctx) {
    InterlockedIncrement(&vcb(i)->loop_end);
    vtrace(vcb(i), "le", (long long)(ULONG_PTR)ctx);
}
static void STDMETHODCALLTYPE vcb_error(IXAudio2VoiceCallback *i, void *ctx, HRESULT e) {
    InterlockedIncrement(&vcb(i)->errors);
    vtrace(vcb(i), "ve", (long long)(unsigned)e);
    (void)ctx;
}
static IXAudio2VoiceCallbackVtbl vcb_vt_ = {vcb_pass_start, vcb_pass_end, vcb_stream_end, vcb_buf_start,
                                            vcb_buf_end,    vcb_loop_end, vcb_error};

static void vcb_init(VCB *v, unsigned full) {
    zero(v, sizeof *v);
    v->iface.lpVtbl = &vcb_vt_;
    v->seq_full = full;
}

/// An engine callback: counts, the trace of the first calls, and an
/// optional engine to release from inside OnProcessingPassEnd.
typedef struct {
    IXAudio2EngineCallback iface;
    volatile LONG starts, ends, errors;
    volatile LONG last_error;
    unsigned trace_first;
    IXAudio2 *release_in_pass;
    volatile LONG release_done;
    volatile LONG release_result;
    volatile LONG after_release;
    volatile LONG register_in_pass;  // 1: call RegisterForCallbacks inside, then the HRESULT
    IXAudio2 *engine;
    volatile LONG register_hr;
} ECB;

static ECB *ecb(IXAudio2EngineCallback *i) {
    return (ECB *)i;
}
static void etrace(ECB *e, const char *kind, LONG n) {
    if ((unsigned)n > e->trace_first)
        return;
    char t[48];
    unsigned k = 0;
    while (*kind)
        t[k++] = *kind++;
    t[k++] = '@';
    t[k++] = 't';
    const char *s = num(tid_index(GetCurrentThreadId()));
    while (*s)
        t[k++] = *s++;
    t[k] = 0;
    tr(t);
}
static void STDMETHODCALLTYPE ecb_start(IXAudio2EngineCallback *i) {
    ECB *e = ecb(i);
    if (e->release_done)
        InterlockedIncrement(&e->after_release);
    LONG n = InterlockedIncrement(&e->starts);
    engine_passes_ = n;
    etrace(e, "ps", n);
    if (e->register_in_pass == 1 && e->engine) {
        e->register_in_pass = 2;
        e->register_hr = M(e->engine, RegisterForCallbacks, i);
    }
}
static void STDMETHODCALLTYPE ecb_end(IXAudio2EngineCallback *i) {
    ECB *e = ecb(i);
    LONG n = InterlockedIncrement(&e->ends);
    etrace(e, "pe", n);
    if (e->release_in_pass) {
        IXAudio2 *x = e->release_in_pass;
        e->release_in_pass = 0;
        e->release_result = (LONG)M(x, Release);
        e->release_done = 1;
    }
}
static void STDMETHODCALLTYPE ecb_error(IXAudio2EngineCallback *i, HRESULT h) {
    InterlockedIncrement(&ecb(i)->errors);
    ecb(i)->last_error = h;
    etrace(ecb(i), "ce", 0);
}
static IXAudio2EngineCallbackVtbl ecb_vt_ = {ecb_start, ecb_end, ecb_error};

static void ecb_init(ECB *e, unsigned first) {
    zero(e, sizeof *e);
    e->iface.lpVtbl = &ecb_vt_;
    e->trace_first = first;
}

// ------------------------------------------------------------ engine helpers

static IXAudio2 *engine(void) {
    IXAudio2 *x = 0;
    if (!create_ || create_(&x, 0, PROC_DEFAULT) != S_OK)
        return 0;
    return x;
}

static HRESULT master_hr_;
static IXAudio2MasteringVoice *master(IXAudio2 *x) {
    IXAudio2MasteringVoice *m = 0;
    master_hr_ = M(x, CreateMasteringVoice, &m, 0, 0, 0, 0, 0, AudioCategory_GameEffects);
    return master_hr_ == S_OK ? m : 0;
}

/// An engine with a default mastering voice, or a "skipped" line.
static IXAudio2 *x_;
static IXAudio2MasteringVoice *m_;
static int setup(const char *fam) {
    x_ = engine();
    if (!x_) {
        obs_s(fam, "", "skipped no-engine");
        return 0;
    }
    m_ = master(x_);
    if (!m_) {
        head(fam, "");
        out("skipped no-master ");
        hex((unsigned)master_hr_);
        out("\n");
        M(x_, Release);
        x_ = 0;
        return 0;
    }
    return 1;
}
static void teardown(void) {
    if (m_)
        M(m_, DestroyVoice);
    if (x_)
        M(x_, Release);
    m_ = 0;
    x_ = 0;
}

static IXAudio2SourceVoice *src16(IXAudio2 *x, unsigned rate, IXAudio2VoiceCallback *cb, HRESULT *hr) {
    WAVEFORMATEX f;
    pcm(&f, WAVE_FORMAT_PCM, 1, rate, 16);
    IXAudio2SourceVoice *s = 0;
    HRESULT h = M(x, CreateSourceVoice, &s, &f, 0, XAUDIO2_DEFAULT_FREQ_RATIO, cb, 0, 0);
    if (hr)
        *hr = h;
    return h == S_OK ? s : 0;
}

static void details(const char *n, IXAudio2Voice *v) {
    XAUDIO2_VOICE_DETAILS d;
    fill(&d, sizeof d, 0xcc);
    M(v, GetVoiceDetails, &d);
    head(n, "");
    out("flags=");
    hex(d.CreationFlags);
    out(" active=");
    hex(d.ActiveFlags);
    out(" ch=");
    dec(d.InputChannels);
    out(" rate=");
    dec(d.InputSampleRate);
    out("\n");
}

static void state(const char *n, IXAudio2SourceVoice *s, UINT32 flags) {
    XAUDIO2_VOICE_STATE st;
    fill(&st, sizeof st, 0xcc);
    M(s, GetState, &st, flags);
    head(n, "");
    out("ctx=");
    if (st.pCurrentBufferContext == PAT)
        out("untouched");
    else
        dec((long long)(ULONG_PTR)st.pCurrentBufferContext);
    out(" queued=");
    dec(st.BuffersQueued);
    out(" played=");
    if (st.SamplesPlayed == 0xccccccccccccccccull)
        out("untouched");
    else
        dec((long long)st.SamplesPlayed);
    out("\n");
}

static void com_mta(void) {
    CoInitializeEx(0, COINIT_MULTITHREADED);
}

// ------------------------------------------------------------ exports

static void exports_dir(const char *dll, HMODULE m) {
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

static void family_exports(void) {
    static const char *names[] = {"XAudio2Create",          "XAudio2CreateWithVersionInfo",
                                  "XAudio2CreateV2_9",      "XAudio2CreateWithSharedContexts",
                                  "CreateAudioReverb",      "CreateAudioReverbV2_8",
                                  "CreateAudioVolumeMeter", "CreateFX",
                                  "X3DAudioInitialize",     "X3DAudioCalculate",
                                  "DllGetClassObject",      "DllCanUnloadNow"};
    // Presence only for the undocumented ones: their signatures are not
    // documented, so they are never called.
    for (unsigned i = 0; i < N(names); i++)
        obs_s("has-export", names[i], has_export(xa_, names[i]) ? "yes" : "no");
    exports_dir("xaudio2_9", xa_);
    HMODULE others[] = {LoadLibraryW(L"xaudio2_8.dll"), LoadLibraryW(L"xaudio2_7.dll"),
                        LoadLibraryW(L"x3daudio1_7.dll"), LoadLibraryW(L"xapofx1_5.dll")};
    static const char *on[] = {"xaudio2_8", "xaudio2_7", "x3daudio1_7", "xapofx1_5"};
    for (unsigned i = 0; i < N(others); i++)
        obs_s("loads", on[i], others[i] ? "yes" : "no");
}

// ------------------------------------------------------------ create

static void create_case(const char *n, UINT32 flags, XAUDIO2_PROCESSOR proc) {
    IXAudio2 *x = PAT;
    HRESULT h = create_ ? create_(&x, flags, proc) : E_NOTIMPL;
    hro(n, h, x);
    if (live(x) && h == S_OK)
        M(x, Release);
}

static void qi(const char *n, IUnknown *u, const GUID *iid) {
    IUnknown *r = PAT;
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

static void family_create(void) {
    if (!create_) {
        obs_s("create", "", "skipped no-export");
        return;
    }
    // Without COM on this thread first.
    create_case("create-nocom", 0, PROC_DEFAULT);
    com_mta();
    create_case("create-flags-0", 0, PROC_DEFAULT);
    create_case("create-flags-debug", 1, PROC_DEFAULT);
    create_case("create-flags-1024", XAUDIO2_1024_QUANTUM, PROC_DEFAULT);
    create_case("create-flags-novirtual", XAUDIO2_NO_VIRTUAL_AUDIO_CLIENT, PROC_DEFAULT);
    create_case("create-flags-2", 2, PROC_DEFAULT);
    create_case("create-flags-high", 0x80000000u, PROC_DEFAULT);
    create_case("create-proc-0", 0, (XAUDIO2_PROCESSOR)0);
    create_case("create-proc-1", 0, (XAUDIO2_PROCESSOR)1);
    create_case("create-proc-any", 0, (XAUDIO2_PROCESSOR)0xffffffffu);
    create_case("create-proc-32", 0, (XAUDIO2_PROCESSOR)0x80000000u);
    TRY_HR("create-null-out", create_(0, 0, PROC_DEFAULT));
    if (createv_) {
        static const DWORD v[] = {0, 0x06020000, 0x0A000000, 0x0A000006, 0x0A00000C, 0xFFFFFFFF};
        for (unsigned i = 0; i < N(v); i++) {
            IXAudio2 *x = PAT;
            HRESULT h = createv_(&x, 0, PROC_DEFAULT, v[i]);
            hro(J("createv", numx(v[i])), h, x);
            if (live(x) && h == S_OK)
                M(x, Release);
        }
    } else {
        obs_s("createv", "", "skipped no-export");
    }
    IXAudio2 *x = engine();
    if (!x) {
        obs_s("create-engine", "", "none");
        CoUninitialize();
        return;
    }
    IUnknown *u = (IUnknown *)x;
    qi("qi-xaudio2-29", u, &g_iid_xa29);
    qi("qi-xaudio2-28", u, &g_iid_xa28);
    qi("qi-xaudio2-27", u, &g_iid_xa27);
    qi("qi-unknown", u, &g_iid_unknown);
    qi("qi-extension", u, &g_iid_xaext);
    qi("qi-marshal", u, &g_iid_marshal);
    qi("qi-agile", u, &g_iid_agile);
    qi("qi-random", u, &g_iid_random);
    TRY_HR("qi-null-out", M(u, QueryInterface, &g_iid_xa29, 0));
    IXAudio2Extension *e = 0;
    if (M(u, QueryInterface, &g_iid_xaext, (void **)&e) == S_OK && e) {
        UINT32 num_ = 0xcccccccc, den = 0xcccccccc;
        TRY_VOID("ext-quantum-no-master", M(e, GetProcessingQuantum, &num_, &den));
        obs2("ext-quantum-no-master", "values", num_, den);
        XAUDIO2_PROCESSOR p = (XAUDIO2_PROCESSOR)0xcccccccc;
        TRY_VOID("ext-processor", M(e, GetProcessor, &p));
        obs_hex("ext-processor", "value", (unsigned)p);
        M(e, Release);
    }
    obs("refs-addref", "", M(x, AddRef));
    obs("refs-addref2", "", M(x, AddRef));
    obs("refs-release", "", M(x, Release));
    obs("refs-release2", "", M(x, Release));
    // Engine callbacks with no mastering voice: passes?
    ECB e1;
    ecb_init(&e1, 0);
    hrl("register", M(x, RegisterForCallbacks, &e1.iface));
    hrl("register-again", M(x, RegisterForCallbacks, &e1.iface));
    TRY_HR("register-null", M(x, RegisterForCallbacks, 0));
    Sleep(100);
    obs("passes-no-master", "", e1.starts);
    hrl("stop-engine-no-master", (M(x, StopEngine), S_OK));
    hrl("start-engine-no-master", M(x, StartEngine));
    M(x, UnregisterForCallbacks, &e1.iface);
    M(x, UnregisterForCallbacks, &e1.iface);
    TRY_VOID("unregister-null", M(x, UnregisterForCallbacks, 0));
    TRY_VOID("unregister-unknown", M(x, UnregisterForCallbacks, &e1.iface));
    XAUDIO2_DEBUG_CONFIGURATION dc;
    zero(&dc, sizeof dc);
    dc.TraceMask = 1;
    TRY_VOID("debug-config", M(x, SetDebugConfiguration, &dc, 0));
    TRY_VOID("debug-config-null", M(x, SetDebugConfiguration, 0, 0));
    hrl("commit-no-master", M(x, CommitChanges, XAUDIO2_COMMIT_ALL));
    obs("refs-final", "", M(x, Release));
    CoUninitialize();
}

// ------------------------------------------------------------ mastering

static IMMDeviceEnumerator *mmenum(void) {
    IMMDeviceEnumerator *e = 0;
    if (CoCreateInstance(&g_clsid_enum, 0, CLSCTX_INPROC_SERVER, &g_iid_enum, (void **)&e) != S_OK)
        return 0;
    return e;
}

static void master_case(IXAudio2 *x, const char *n, UINT32 ch, UINT32 rate, UINT32 flags, const WCHAR *id,
                        AUDIO_STREAM_CATEGORY cat) {
    IXAudio2MasteringVoice *m = PAT;
    HRESULT h = M(x, CreateMasteringVoice, &m, ch, rate, flags, id, 0, cat);
    hro(n, h, m);
    if (h == S_OK && live(m)) {
        details(J(n, "details"), (IXAudio2Voice *)m);
        DWORD mask = 0xcccccccc;
        HRESULT hm = M(m, GetChannelMask, &mask);
        head(J(n, "mask"), "");
        hex((unsigned)hm);
        out(" ");
        hex(mask);
        out("\n");
        M(m, DestroyVoice);
    }
}

static void family_mastering(void) {
    com_mta();
    IXAudio2 *x = engine();
    if (!x) {
        obs_s("mastering", "", "skipped no-engine");
        CoUninitialize();
        return;
    }
    master_case(x, "master-default", 0, 0, 0, 0, AudioCategory_GameEffects);
    IXAudio2MasteringVoice *m = master(x);
    if (m) {
        IXAudio2MasteringVoice *m2 = PAT;
        hro("master-second", M(x, CreateMasteringVoice, &m2, 0, 0, 0, 0, 0, AudioCategory_GameEffects), m2);
        if (live(m2) && m2)
            M(m2, DestroyVoice);
        IXAudio2Extension *e = 0;
        if (M(x, QueryInterface, &g_iid_xaext, (void **)&e) == S_OK && e) {
            UINT32 a = 0, b = 0;
            M(e, GetProcessingQuantum, &a, &b);
            obs2("ext-quantum", "", a, b);
            M(e, Release);
        }
        TRY_VOID("master-details-null", M(m, GetVoiceDetails, 0));
        TRY_HR("master-mask-null", M(m, GetChannelMask, 0));
        M(m, DestroyVoice);
    } else {
        obs_hex("master-none", "", (unsigned)master_hr_);
    }
    master_case(x, "master-novirtual", 0, 0, XAUDIO2_NO_VIRTUAL_AUDIO_CLIENT, 0, AudioCategory_GameEffects);
    master_case(x, "master-flags-1", 0, 0, 1, 0, AudioCategory_GameEffects);
    master_case(x, "master-flags-high", 0, 0, 0x80000000u, 0, AudioCategory_GameEffects);
    master_case(x, "master-empty-id", 0, 0, 0, L"", AudioCategory_GameEffects);
    master_case(x, "master-bogus-id", 0, 0, 0, L"{0.0.0.00000000}.{00000000-0000-0000-0000-000000000000}",
                AudioCategory_GameEffects);
    master_case(x, "master-text-id", 0, 0, 0, L"xyz", AudioCategory_GameEffects);
    master_case(x, "master-digit-id", 0, 0, 0, L"1", AudioCategory_GameEffects);
    master_case(x, "master-ch-1", 1, 48000, 0, 0, AudioCategory_GameEffects);
    master_case(x, "master-ch-6", 6, 48000, 0, 0, AudioCategory_GameEffects);
    master_case(x, "master-ch-64", 64, 48000, 0, 0, AudioCategory_GameEffects);
    master_case(x, "master-ch-65", 65, 48000, 0, 0, AudioCategory_GameEffects);
    master_case(x, "master-rate-999", 2, 999, 0, 0, AudioCategory_GameEffects);
    master_case(x, "master-rate-1000", 2, 1000, 0, 0, AudioCategory_GameEffects);
    master_case(x, "master-rate-44100", 2, 44100, 0, 0, AudioCategory_GameEffects);
    master_case(x, "master-rate-44101", 2, 44101, 0, 0, AudioCategory_GameEffects);
    master_case(x, "master-rate-22050", 2, 22050, 0, 0, AudioCategory_GameEffects);
    master_case(x, "master-rate-200000", 2, 200000, 0, 0, AudioCategory_GameEffects);
    master_case(x, "master-rate-200100", 2, 200100, 0, 0, AudioCategory_GameEffects);
    master_case(x, "master-cat-other", 0, 0, 0, 0, AudioCategory_Other);
    master_case(x, "master-cat-bad", 0, 0, 0, 0, (AUDIO_STREAM_CATEGORY)0xff);
    TRY_HR("master-null-out", M(x, CreateMasteringVoice, 0, 0, 0, 0, 0, 0, AudioCategory_GameEffects));
    // Every active endpoint by its ID, and a capture endpoint's.
    IMMDeviceEnumerator *en = mmenum();
    if (!en) {
        obs_s("master-endpoints", "", "no-enumerator");
    } else {
        IMMDeviceCollection *c = 0;
        UINT n = 0;
        if (M(en, EnumAudioEndpoints, eRender, DEVICE_STATE_ACTIVE, &c) == S_OK && c)
            M(c, GetCount, &n);
        obs("master-endpoints", "count", n);
        IMMDevice *dflt = 0;
        WCHAR *did = 0;
        if (M(en, GetDefaultAudioEndpoint, eRender, eConsole, &dflt) == S_OK && dflt)
            M(dflt, GetId, &did);
        for (UINT i = 0; i < n && i < 8; i++) {
            IMMDevice *d = 0;
            WCHAR *id = 0;
            if (M(c, Item, i, &d) != S_OK || !d)
                continue;
            if (M(d, GetId, &id) == S_OK && id) {
                const char *b = J("master-endpoint", num(i));
                obs_s(b, "is-default", did && weq(id, did) ? "yes" : "no");
                master_case(x, b, 0, 0, 0, id, AudioCategory_GameEffects);
                static WCHAR up[300];
                unsigned k = 0;
                for (; id[k] && k < 299; k++)
                    up[k] = id[k] >= 'a' && id[k] <= 'z' ? (WCHAR)(id[k] - 32) : id[k];
                up[k] = 0;
                master_case(x, J(b, "upper"), 0, 0, 0, up, AudioCategory_GameEffects);
                master_case(x, J(b, "novirtual"), 0, 0, XAUDIO2_NO_VIRTUAL_AUDIO_CLIENT, id,
                            AudioCategory_GameEffects);
                CoTaskMemFree(id);
            }
            M(d, Release);
        }
        if (c)
            M(c, Release);
        if (did)
            CoTaskMemFree(did);
        if (dflt)
            M(dflt, Release);
        IMMDevice *cap = 0;
        WCHAR *cid = 0;
        if (M(en, GetDefaultAudioEndpoint, eCapture, eConsole, &cap) == S_OK && cap &&
            M(cap, GetId, &cid) == S_OK && cid) {
            master_case(x, "master-capture-id", 0, 0, 0, cid, AudioCategory_GameEffects);
            CoTaskMemFree(cid);
        } else {
            obs_s("master-capture-id", "", "skipped no-capture");
        }
        if (cap)
            M(cap, Release);
        M(en, Release);
    }
    M(x, Release);
    CoUninitialize();
}

// ------------------------------------------------------------ session

/// The process's sessions on the default render endpoint: how many sessions
/// have this process id, and their state.
static void sessions(const char *n) {
    IMMDeviceEnumerator *en = mmenum();
    IMMDevice *d = 0;
    IAudioSessionManager2 *sm = 0;
    IAudioSessionEnumerator *se = 0;
    if (!en || M(en, GetDefaultAudioEndpoint, eRender, eConsole, &d) != S_OK || !d ||
        M(d, Activate, &g_iid_sessmgr2, CLSCTX_ALL, 0, (void **)&sm) != S_OK || !sm ||
        M(sm, GetSessionEnumerator, &se) != S_OK || !se) {
        obs_s(n, "", "no-session-enumerator");
    } else {
        int count = 0, mine = 0, active = 0;
        M(se, GetCount, &count);
        for (int i = 0; i < count && i < 64; i++) {
            IAudioSessionControl *c = 0;
            IAudioSessionControl2 *c2 = 0;
            if (M(se, GetSession, i, &c) != S_OK || !c)
                continue;
            if (M(c, QueryInterface, &g_iid_session2, (void **)&c2) == S_OK && c2) {
                DWORD pid = 0;
                M(c2, GetProcessId, &pid);
                if (pid == GetCurrentProcessId()) {
                    mine++;
                    AudioSessionState s = (AudioSessionState)77;
                    M(c, GetState, &s);
                    if (s == AudioSessionStateActive)
                        active++;
                    // Is it the process's default session (GUID_NULL,
                    // not cross-process)? The same session instance?
                    IAudioSessionControl *dc = 0;
                    WCHAR *a = 0, *b = 0;
                    if (M(sm, GetAudioSessionControl, 0, 0, &dc) == S_OK && dc) {
                        IAudioSessionControl2 *dc2 = 0;
                        if (M(dc, QueryInterface, &g_iid_session2, (void **)&dc2) == S_OK && dc2) {
                            M(c2, GetSessionInstanceIdentifier, &a);
                            M(dc2, GetSessionInstanceIdentifier, &b);
                            M(dc2, Release);
                        }
                        M(dc, Release);
                    }
                    obs_s(J(n, "is-default-session"), num(mine), a && b ? (weq(a, b) ? "yes" : "no") : "unknown");
                    if (a)
                        CoTaskMemFree(a);
                    if (b)
                        CoTaskMemFree(b);
                }
                M(c2, Release);
            }
            M(c, Release);
        }
        head(n, "");
        out("mine=");
        dec(mine);
        out(" active=");
        dec(active);
        out("\n");
    }
    if (se)
        M(se, Release);
    if (sm)
        M(sm, Release);
    if (d)
        M(d, Release);
    if (en)
        M(en, Release);
}

/// The process's default session volume (ISimpleAudioVolume through
/// IAudioSessionManager2::GetSimpleAudioVolume(NULL, FALSE)).
static ISimpleAudioVolume *session_volume(void) {
    IMMDeviceEnumerator *en = mmenum();
    IMMDevice *d = 0;
    IAudioSessionManager2 *sm = 0;
    ISimpleAudioVolume *v = 0;
    if (en && M(en, GetDefaultAudioEndpoint, eRender, eConsole, &d) == S_OK && d &&
        M(d, Activate, &g_iid_sessmgr2, CLSCTX_ALL, 0, (void **)&sm) == S_OK && sm)
        M(sm, GetSimpleAudioVolume, 0, 0, &v);
    if (sm)
        M(sm, Release);
    if (d)
        M(d, Release);
    if (en)
        M(en, Release);
    return v;
}

static void family_session(void) {
    com_mta();
    sessions("session-before");
    IXAudio2 *x = engine();
    if (!x) {
        obs_s("session", "", "skipped no-engine");
        CoUninitialize();
        return;
    }
    sessions("session-engine");
    IXAudio2MasteringVoice *m = master(x);
    if (!m) {
        head("session", "");
        out("skipped no-master ");
        hex((unsigned)master_hr_);
        out("\n");
        M(x, Release);
        CoUninitialize();
        return;
    }
    sessions("session-master");
    IXAudio2SourceVoice *s = src16(x, 48000, 0, 0);
    XAUDIO2_BUFFER b;
    mkbuf(&b, silence_, sizeof silence_, 1);
    if (s) {
        M(s, SubmitSourceBuffer, &b, 0);
        M(s, Start, 0, 0);
    }
    Sleep(200);
    sessions("session-playing");
    ISimpleAudioVolume *v = session_volume();
    if (v) {
        float before = -1;
        M(v, GetMasterVolume, &before);
        obs_f("session-volume", "before", before);
        hrl("session-volume-set", M(v, SetMasterVolume, 0.5f, 0));
        float after = -1;
        M(v, GetMasterVolume, &after);
        obs_f("session-volume", "after", after);
        // XAudio2's own volumes do not show the session volume.
        float mv = -1;
        M(m, GetVolume, &mv);
        obs_f("session-master-volume", "", mv);
        M(v, SetMasterVolume, before, 0);
        M(v, Release);
    } else {
        obs_s("session-volume", "", "none");
    }
    M(x, StopEngine);
    Sleep(200);
    sessions("session-engine-stopped");
    M(x, StartEngine);
    if (s)
        M(s, DestroyVoice);
    M(m, DestroyVoice);
    Sleep(200);
    sessions("session-master-destroyed");
    // A mastering voice on the default endpoint's ID and one with
    // XAUDIO2_NO_VIRTUAL_AUDIO_CLIENT.
    m = 0;
    M(x, CreateMasteringVoice, &m, 0, 0, XAUDIO2_NO_VIRTUAL_AUDIO_CLIENT, 0, 0, AudioCategory_GameEffects);
    if (m) {
        Sleep(200);
        sessions("session-novirtual");
        M(m, DestroyVoice);
    }
    M(x, Release);
    Sleep(200);
    sessions("session-released");
    CoUninitialize();
}

// ------------------------------------------------------------ formats

static void src_case(IXAudio2 *x, const char *n, const WAVEFORMATEX *f, UINT32 flags, float ratio,
                     const XAUDIO2_VOICE_SENDS *sends) {
    IXAudio2SourceVoice *s = PAT;
    HRESULT h;
    DWORD code = 0;
    __try {
        h = M(x, CreateSourceVoice, &s, f, flags, ratio, 0, sends, 0);
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        code = GetExceptionCode();
        h = 0;
    }
    if (code) {
        head(n, "");
        out("fault ");
        hex(code);
        out("\n");
        return;
    }
    hro(n, h, s);
    if (h == S_OK && live(s)) {
        details(J(n, "details"), (IXAudio2Voice *)s);
        float r = -1;
        M(s, GetFrequencyRatio, &r);
        obs_f(J(n, "ratio"), "", r);
        M(s, DestroyVoice);
    }
}

static void family_formats(void) {
    com_mta();
    if (!setup("formats")) {
        CoUninitialize();
        return;
    }
    IXAudio2 *x = x_;
    WAVEFORMATEX f;
    static const struct {
        const char *n;
        WORD tag;
        unsigned ch, rate, bits;
    } plain[] = {
        {"pcm8", WAVE_FORMAT_PCM, 1, 44100, 8},         {"pcm16", WAVE_FORMAT_PCM, 2, 48000, 16},
        {"pcm24", WAVE_FORMAT_PCM, 2, 48000, 24},       {"pcm32", WAVE_FORMAT_PCM, 2, 48000, 32},
        {"pcm12", WAVE_FORMAT_PCM, 1, 48000, 12},       {"float32", WAVE_FORMAT_IEEE_FLOAT, 2, 48000, 32},
        {"float64", WAVE_FORMAT_IEEE_FLOAT, 2, 48000, 64}, {"float16", WAVE_FORMAT_IEEE_FLOAT, 1, 48000, 16},
        {"pcm16-ch0", WAVE_FORMAT_PCM, 0, 48000, 16},   {"pcm16-ch64", WAVE_FORMAT_PCM, 64, 48000, 16},
        {"pcm16-ch65", WAVE_FORMAT_PCM, 65, 48000, 16}, {"pcm16-rate999", WAVE_FORMAT_PCM, 1, 999, 16},
        {"pcm16-rate1000", WAVE_FORMAT_PCM, 1, 1000, 16}, {"pcm16-rate200000", WAVE_FORMAT_PCM, 1, 200000, 16},
        {"pcm16-rate200001", WAVE_FORMAT_PCM, 1, 200001, 16}, {"tag-ffff", 0xFFFF, 1, 48000, 16},
        {"tag-0", 0, 1, 48000, 16},
    };
    for (unsigned i = 0; i < N(plain); i++) {
        pcm(&f, plain[i].tag, plain[i].ch, plain[i].rate, plain[i].bits);
        src_case(x, J("src", plain[i].n), &f, 0, XAUDIO2_DEFAULT_FREQ_RATIO, 0);
    }
    pcm(&f, WAVE_FORMAT_PCM, 2, 48000, 16);
    f.nBlockAlign = 3;
    src_case(x, "src-pcm16-badalign", &f, 0, XAUDIO2_DEFAULT_FREQ_RATIO, 0);
    pcm(&f, WAVE_FORMAT_PCM, 2, 48000, 16);
    f.nAvgBytesPerSec = 1;
    src_case(x, "src-pcm16-badavg", &f, 0, XAUDIO2_DEFAULT_FREQ_RATIO, 0);
    WAVEFORMATEXTENSIBLE e;
    ext(&e, &g_sub_pcm, 2, 48000, 16, 16, SPEAKER_FRONT_LEFT | SPEAKER_FRONT_RIGHT);
    src_case(x, "src-ext-pcm16", &e.Format, 0, XAUDIO2_DEFAULT_FREQ_RATIO, 0);
    ext(&e, &g_sub_float, 2, 48000, 32, 32, SPEAKER_FRONT_LEFT | SPEAKER_FRONT_RIGHT);
    src_case(x, "src-ext-float", &e.Format, 0, XAUDIO2_DEFAULT_FREQ_RATIO, 0);
    ext(&e, &g_sub_pcm, 2, 48000, 32, 24, SPEAKER_FRONT_LEFT | SPEAKER_FRONT_RIGHT);
    src_case(x, "src-ext-pcm24in32", &e.Format, 0, XAUDIO2_DEFAULT_FREQ_RATIO, 0);
    ext(&e, &g_sub_pcm, 2, 48000, 24, 24, SPEAKER_FRONT_LEFT | SPEAKER_FRONT_RIGHT);
    src_case(x, "src-ext-pcm24", &e.Format, 0, XAUDIO2_DEFAULT_FREQ_RATIO, 0);
    ext(&e, &g_sub_pcm, 2, 48000, 16, 16, SPEAKER_FRONT_CENTER);
    src_case(x, "src-ext-mask-short", &e.Format, 0, XAUDIO2_DEFAULT_FREQ_RATIO, 0);
    ext(&e, &g_sub_pcm, 2, 48000, 16, 16, 0);
    src_case(x, "src-ext-mask-0", &e.Format, 0, XAUDIO2_DEFAULT_FREQ_RATIO, 0);
    ext(&e, &g_sub_pcm, 6, 48000, 16, 16, SPEAKER_5POINT1);
    src_case(x, "src-ext-51", &e.Format, 0, XAUDIO2_DEFAULT_FREQ_RATIO, 0);
    ext(&e, &g_sub_adpcm, 1, 22050, 4, 4, SPEAKER_FRONT_CENTER);
    src_case(x, "src-ext-adpcm-sub", &e.Format, 0, XAUDIO2_DEFAULT_FREQ_RATIO, 0);
    ext(&e, &g_iid_random, 2, 48000, 16, 16, SPEAKER_FRONT_LEFT | SPEAKER_FRONT_RIGHT);
    src_case(x, "src-ext-unknown-sub", &e.Format, 0, XAUDIO2_DEFAULT_FREQ_RATIO, 0);
    ext(&e, &g_sub_pcm, 2, 48000, 16, 16, SPEAKER_FRONT_LEFT | SPEAKER_FRONT_RIGHT);
    e.Format.cbSize = 10;
    src_case(x, "src-ext-cbsize-10", &e.Format, 0, XAUDIO2_DEFAULT_FREQ_RATIO, 0);
    ext(&e, &g_sub_wma2, 2, 44100, 16, 16, SPEAKER_FRONT_LEFT | SPEAKER_FRONT_RIGHT);
    src_case(x, "src-ext-wma2-sub", &e.Format, 0, XAUDIO2_DEFAULT_FREQ_RATIO, 0);
    Adpcm a;
    adpcm(&a, 1, 22050, 512, 1012);
    src_case(x, "src-adpcm-mono", &a.wfx, 0, XAUDIO2_DEFAULT_FREQ_RATIO, 0);
    adpcm(&a, 2, 44100, 1024, 1012);
    src_case(x, "src-adpcm-stereo", &a.wfx, 0, XAUDIO2_DEFAULT_FREQ_RATIO, 0);
    adpcm(&a, 1, 22050, 512, 1000);
    src_case(x, "src-adpcm-badspb", &a.wfx, 0, XAUDIO2_DEFAULT_FREQ_RATIO, 0);
    adpcm(&a, 3, 22050, 1536, 1012);
    src_case(x, "src-adpcm-3ch", &a.wfx, 0, XAUDIO2_DEFAULT_FREQ_RATIO, 0);
    adpcm(&a, 1, 22050, 512, 1012);
    a.num_coef = 3;
    src_case(x, "src-adpcm-3coef", &a.wfx, 0, XAUDIO2_DEFAULT_FREQ_RATIO, 0);
    // xWMA (WAVEFORMATEX, tag 0x161 and 0x162) and XMA2 (0x166).
    pcm(&f, 0x0161, 2, 44100, 16);
    f.nAvgBytesPerSec = 6000;
    f.nBlockAlign = 2230;
    src_case(x, "src-xwma2", &f, 0, XAUDIO2_DEFAULT_FREQ_RATIO, 0);
    pcm(&f, 0x0162, 2, 44100, 16);
    f.nAvgBytesPerSec = 6000;
    f.nBlockAlign = 2230;
    src_case(x, "src-xwma3", &f, 0, XAUDIO2_DEFAULT_FREQ_RATIO, 0);
    static unsigned char xma2[18 + 34];
    zero(xma2, sizeof xma2);
    WAVEFORMATEX *xf = (WAVEFORMATEX *)xma2;
    pcm(xf, 0x0166, 2, 48000, 16);
    xf->cbSize = 34;
    src_case(x, "src-xma2", xf, 0, XAUDIO2_DEFAULT_FREQ_RATIO, 0);
    src_case(x, "src-null", 0, 0, XAUDIO2_DEFAULT_FREQ_RATIO, 0);
    // MaxFrequencyRatio and flags on PCM16 mono 48 kHz.
    pcm(&f, WAVE_FORMAT_PCM, 1, 48000, 16);
    static const struct {
        const char *n;
        float r;
    } ratios[] = {{"0", 0.0f},          {"min", 1.0f / 1024.0f}, {"below-min", 1.0f / 2048.0f}, {"1", 1.0f},
                  {"max", 1024.0f},     {"above-max", 1025.0f},  {"neg", -1.0f}};
    for (unsigned i = 0; i < N(ratios); i++)
        src_case(x, J("src-maxratio", ratios[i].n), &f, 0, ratios[i].r, 0);
    static const struct {
        const char *n;
        UINT32 v;
    } flags[] = {{"nopitch", XAUDIO2_VOICE_NOPITCH},
                 {"nosrc", XAUDIO2_VOICE_NOSRC},
                 {"usefilter", XAUDIO2_VOICE_USEFILTER},
                 {"music", XAUDIO2_VOICE_MUSIC},
                 {"nosamplesplayed", XAUDIO2_VOICE_NOSAMPLESPLAYED},
                 {"playtails", XAUDIO2_PLAY_TAILS},
                 {"high", 0x80000000u}};
    for (unsigned i = 0; i < N(flags); i++)
        src_case(x, J("src-flag", flags[i].n), &f, flags[i].v, XAUDIO2_DEFAULT_FREQ_RATIO, 0);
    pcm(&f, WAVE_FORMAT_PCM, 1, 44100, 16);
    src_case(x, "src-flag-nosrc-44100", &f, XAUDIO2_VOICE_NOSRC, XAUDIO2_DEFAULT_FREQ_RATIO, 0);
    // Sends.
    pcm(&f, WAVE_FORMAT_PCM, 1, 48000, 16);
    IXAudio2SubmixVoice *sub = 0;
    hrl("submix-create", M(x, CreateSubmixVoice, &sub, 2, 48000, 0, 0, 0, 0));
    if (sub) {
        XAUDIO2_SEND_DESCRIPTOR d = {0, (IXAudio2Voice *)sub};
        XAUDIO2_VOICE_SENDS ss = {1, &d};
        src_case(x, "src-send-submix", &f, 0, XAUDIO2_DEFAULT_FREQ_RATIO, &ss);
        d.Flags = XAUDIO2_SEND_USEFILTER;
        src_case(x, "src-send-submix-usefilter", &f, 0, XAUDIO2_DEFAULT_FREQ_RATIO, &ss);
        d.Flags = 1;
        src_case(x, "src-send-badflag", &f, 0, XAUDIO2_DEFAULT_FREQ_RATIO, &ss);
        XAUDIO2_SEND_DESCRIPTOR two[2] = {{0, (IXAudio2Voice *)sub}, {0, (IXAudio2Voice *)m_}};
        XAUDIO2_VOICE_SENDS s2 = {2, two};
        src_case(x, "src-send-two", &f, 0, XAUDIO2_DEFAULT_FREQ_RATIO, &s2);
        two[1].pOutputVoice = (IXAudio2Voice *)sub;
        src_case(x, "src-send-twice", &f, 0, XAUDIO2_DEFAULT_FREQ_RATIO, &s2);
    }
    XAUDIO2_SEND_DESCRIPTOR dm = {0, (IXAudio2Voice *)m_};
    XAUDIO2_VOICE_SENDS sm = {1, &dm};
    src_case(x, "src-send-master", &f, 0, XAUDIO2_DEFAULT_FREQ_RATIO, &sm);
    XAUDIO2_VOICE_SENDS none = {0, 0};
    src_case(x, "src-send-none", &f, 0, XAUDIO2_DEFAULT_FREQ_RATIO, &none);
    XAUDIO2_VOICE_SENDS nul = {1, 0};
    src_case(x, "src-send-null-list", &f, 0, XAUDIO2_DEFAULT_FREQ_RATIO, &nul);
    IXAudio2SourceVoice *other_src = src16(x, 48000, 0, 0);
    if (other_src) {
        XAUDIO2_SEND_DESCRIPTOR ds = {0, (IXAudio2Voice *)other_src};
        XAUDIO2_VOICE_SENDS sv = {1, &ds};
        src_case(x, "src-send-source", &f, 0, XAUDIO2_DEFAULT_FREQ_RATIO, &sv);
        M(other_src, DestroyVoice);
    }
    // A send to another engine's mastering voice.
    IXAudio2 *x2 = engine();
    IXAudio2MasteringVoice *m2 = x2 ? master(x2) : 0;
    obs_s("src-send-other-engine", "setup", m2 ? "yes" : "no");
    if (m2) {
        XAUDIO2_SEND_DESCRIPTOR dx = {0, (IXAudio2Voice *)m2};
        XAUDIO2_VOICE_SENDS sx = {1, &dx};
        src_case(x, "src-send-other-engine", &f, 0, XAUDIO2_DEFAULT_FREQ_RATIO, &sx);
        M(m2, DestroyVoice);
    }
    if (x2)
        M(x2, Release);
    // Submix voices.
    static const struct {
        const char *n;
        UINT32 ch, rate, flags, stage;
    } subs[] = {{"ch0", 0, 48000, 0, 0},           {"ch64", 64, 48000, 0, 0},         {"ch65", 65, 48000, 0, 0},
                {"rate999", 2, 999, 0, 0},         {"rate44100", 2, 44100, 0, 0},      {"rate44101", 2, 44101, 0, 0},
                {"rate200001", 2, 200001, 0, 0},   {"usefilter", 2, 48000, XAUDIO2_VOICE_USEFILTER, 0},
                {"nopitch", 2, 48000, XAUDIO2_VOICE_NOPITCH, 0}, {"stage-1", 2, 48000, 0, 1},
                {"stage-max", 2, 48000, 0, 0xffffffffu}};
    for (unsigned i = 0; i < N(subs); i++) {
        IXAudio2SubmixVoice *v = PAT;
        HRESULT h = M(x, CreateSubmixVoice, &v, subs[i].ch, subs[i].rate, subs[i].flags, subs[i].stage, 0, 0);
        hro(J("submix", subs[i].n), h, v);
        if (h == S_OK && live(v)) {
            details(J(J("submix", subs[i].n), "details"), (IXAudio2Voice *)v);
            M(v, DestroyVoice);
        }
    }
    if (sub)
        M(sub, DestroyVoice);
    teardown();
    CoUninitialize();
}

// ------------------------------------------------------------ buffers

static void submit(IXAudio2SourceVoice *s, const char *n, XAUDIO2_BUFFER *b) {
    TRY_HR(n, M(s, SubmitSourceBuffer, b, 0));
}

static void family_buffers(void) {
    com_mta();
    if (!setup("buffers")) {
        CoUninitialize();
        return;
    }
    IXAudio2 *x = x_;
    IXAudio2SourceVoice *s = src16(x, 48000, 0, 0);
    if (!s) {
        obs_s("buffers", "", "no-source");
        teardown();
        CoUninitialize();
        return;
    }
    XAUDIO2_BUFFER b;
    state("buf-state-fresh", s, 0);
    // The queue limit: submits until one fails.
    int ok = 0;
    HRESULT last = S_OK;
    for (int i = 0; i < 80; i++) {
        mkbuf(&b, silence_, 960, (UINT32)(i + 1));
        last = M(s, SubmitSourceBuffer, &b, 0);
        if (last != S_OK)
            break;
        ok++;
    }
    obs("buf-queue-limit", "ok", ok);
    hrl("buf-queue-limit-next", last);
    state("buf-state-full", s, 0);
    state("buf-state-full-nosamples", s, XAUDIO2_VOICE_NOSAMPLESPLAYED);
    hrl("buf-flush-stopped", M(s, FlushSourceBuffers));
    state("buf-state-after-flush", s, 0);
    Sleep(50);
    state("buf-state-after-flush-50ms", s, 0);
    // Sizes and pointers.
    mkbuf(&b, silence_, 0, 100);
    submit(s, "buf-bytes-0", &b);
    mkbuf(&b, 0, 0, 101);
    submit(s, "buf-null-data-0", &b);
    mkbuf(&b, 0, 960, 102);
    submit(s, "buf-null-data", &b);
    mkbuf(&b, silence_, 3, 103);
    submit(s, "buf-bytes-odd", &b);
    mkbuf(&b, silence_, 0x80000001u, 104);
    submit(s, "buf-bytes-over-max", &b);
    mkbuf(&b, silence_, 960, 105);
    b.Flags = 1;
    submit(s, "buf-flags-1", &b);
    mkbuf(&b, silence_, 960, 106);
    b.Flags = XAUDIO2_END_OF_STREAM;
    submit(s, "buf-flags-eos", &b);
    TRY_HR("buf-null", M(s, SubmitSourceBuffer, 0, 0));
    XAUDIO2_BUFFER_WMA w = {0, 0};
    mkbuf(&b, silence_, 960, 107);
    TRY_HR("buf-wma-on-pcm", M(s, SubmitSourceBuffer, &b, &w));
    // Play and loop regions (480 samples in the buffer).
    static const struct {
        const char *n;
        UINT32 pb, pl, lb, ll, lc;
    } r[] = {
        {"play-0-0", 0, 0, 0, 0, 0},         {"play-10-0", 10, 0, 0, 0, 0},      {"play-0-480", 0, 480, 0, 0, 0},
        {"play-0-481", 0, 481, 0, 0, 0},     {"play-470-10", 470, 10, 0, 0, 0},  {"play-470-20", 470, 20, 0, 0, 0},
        {"play-480-0", 480, 0, 0, 0, 0},     {"play-480-1", 480, 1, 0, 0, 0},    {"loop-lb-no-count", 0, 0, 10, 0, 0},
        {"loop-ll-no-count", 0, 0, 0, 10, 0}, {"loop-whole-1", 0, 0, 0, 0, 1},   {"loop-10-100-1", 0, 0, 10, 100, 1},
        {"loop-past-end", 0, 0, 400, 100, 1}, {"loop-254", 0, 0, 0, 0, 254},     {"loop-255", 0, 0, 0, 0, 255},
        {"loop-256", 0, 0, 0, 0, 256},       {"loop-before-play", 100, 200, 50, 100, 1},
        {"loop-end-past-play", 100, 200, 150, 200, 1}, {"loop-end-at-play", 100, 200, 0, 100, 1},
    };
    for (unsigned i = 0; i < N(r); i++) {
        mkbuf(&b, silence_, 960, 200 + i);
        b.PlayBegin = r[i].pb;
        b.PlayLength = r[i].pl;
        b.LoopBegin = r[i].lb;
        b.LoopLength = r[i].ll;
        b.LoopCount = r[i].lc;
        submit(s, J("buf", r[i].n), &b);
    }
    hrl("buf-flush", M(s, FlushSourceBuffers));
    hrl("buf-discontinuity", M(s, Discontinuity));
    hrl("buf-exitloop", M(s, ExitLoop, XAUDIO2_COMMIT_NOW));
    hrl("buf-exitloop-opset", M(s, ExitLoop, 3));
    hrl("buf-commit", M(x, CommitChanges, 3));
    // Playing: SamplesPlayed after 100 ms of silence, then a flush while
    // playing.
    Sleep(50);
    state("buf-state-before-play", s, 0);
    mkbuf(&b, silence_, 48000 * 2 / 5, 300);  // 200 ms
    M(s, SubmitSourceBuffer, &b, 0);
    mkbuf(&b, silence_, 48000 * 2 / 5, 301);
    M(s, SubmitSourceBuffer, &b, 0);
    hrl("buf-start", M(s, Start, 0, XAUDIO2_COMMIT_NOW));
    Sleep(100);
    state("buf-state-playing", s, 0);
    state("buf-state-playing-nosamples", s, XAUDIO2_VOICE_NOSAMPLESPLAYED);
    hrl("buf-flush-playing", M(s, FlushSourceBuffers));
    state("buf-state-after-flush-playing", s, 0);
    Sleep(50);
    state("buf-state-after-flush-playing-50ms", s, 0);
    hrl("buf-stop", M(s, Stop, 0, XAUDIO2_COMMIT_NOW));
    hrl("buf-stop-tails", M(s, Stop, XAUDIO2_PLAY_TAILS, XAUDIO2_COMMIT_NOW));
    hrl("buf-stop-badflag", M(s, Stop, 1, XAUDIO2_COMMIT_NOW));
    hrl("buf-start-badflag", M(s, Start, 1, XAUDIO2_COMMIT_NOW));
    M(s, DestroyVoice);
    // MS-ADPCM's play region rule (multiples of wSamplesPerBlock).
    Adpcm a;
    adpcm(&a, 1, 22050, 512, 1012);
    IXAudio2SourceVoice *sa = 0;
    HRESULT ha = M(x, CreateSourceVoice, &sa, &a.wfx, 0, XAUDIO2_DEFAULT_FREQ_RATIO, 0, 0, 0);
    hrl("buf-adpcm-voice", ha);
    if (sa) {
        mkbuf(&b, adpcm_, 1024, 400);
        submit(sa, "buf-adpcm-2-blocks", &b);
        mkbuf(&b, adpcm_, 1000, 401);
        submit(sa, "buf-adpcm-partial-block", &b);
        mkbuf(&b, adpcm_, 1024, 402);
        b.PlayLength = 1012;
        submit(sa, "buf-adpcm-play-1-block", &b);
        mkbuf(&b, adpcm_, 1024, 403);
        b.PlayLength = 1000;
        submit(sa, "buf-adpcm-play-unaligned", &b);
        M(sa, DestroyVoice);
    }
    teardown();
    CoUninitialize();
}

// ------------------------------------------------------------ callbacks

static void family_callbacks(void) {
    com_mta();
    tid_reset();
    tr_clear();
    IXAudio2 *x = engine();
    if (!x) {
        obs_s("callbacks", "", "skipped no-engine");
        CoUninitialize();
        return;
    }
    ECB e;
    ecb_init(&e, 6);
    M(x, RegisterForCallbacks, &e.iface);
    Sleep(100);
    obs("cb-passes-before-master", "", e.starts);
    IXAudio2MasteringVoice *m = master(x);
    if (!m) {
        head("callbacks", "");
        out("skipped no-master ");
        hex((unsigned)master_hr_);
        out("\n");
        M(x, Release);
        CoUninitialize();
        return;
    }
    LONGLONG t0 = qpc();
    while (!e.starts && tenth_ms(qpc() - t0) < 20000)
        Sleep(1);
    obs("cb-first-pass-after-master-0.1ms", "", e.starts ? tenth_ms(qpc() - t0) : -1);
    obs_trace("cb-engine-first", "");
    // One voice: buffer 1 (100 ms), buffer 2 (50 ms, the whole looped
    // twice, end of stream).
    VCB v;
    vcb_init(&v, 10);
    v.ended = CreateEventW(0, TRUE, FALSE, 0);
    IXAudio2SourceVoice *s = src16(x, 48000, &v.iface, 0);
    if (!s) {
        obs_s("callbacks", "", "no-source");
    } else {
        XAUDIO2_BUFFER b1, b2;
        mkbuf(&b1, silence_, 9600, 1);
        mkbuf(&b2, silence_, 4800, 2);
        b2.LoopCount = 2;
        b2.Flags = XAUDIO2_END_OF_STREAM;
        hrl("cb-submit-1", M(s, SubmitSourceBuffer, &b1, 0));
        hrl("cb-submit-2", M(s, SubmitSourceBuffer, &b2, 0));
        Sleep(50);
        obs("cb-calls-before-start", "", v.calls);
        engine_passes_ = 0;
        e.starts = 0;
        e.ends = 0;
        tr_clear();
        LONGLONG ts = qpc();
        hrl("cb-start", M(s, Start, 0, XAUDIO2_COMMIT_NOW));
        DWORD w = WaitForSingleObject(v.ended, 3000);
        obs("cb-stream-end-wait", "", w);
        obs("cb-stream-end-0.1ms", "", tenth_ms(qpc() - ts));
        Sleep(100);
        obs_trace("cb-sequence", "");
        head("cb-counts", "");
        out("vps=");
        dec(v.pass_start);
        out(" vpe=");
        dec(v.pass_end);
        out(" bs=");
        dec(v.buf_start);
        out(" be=");
        dec(v.buf_end);
        out(" le=");
        dec(v.loop_end);
        out(" se=");
        dec(v.stream_end);
        out(" ve=");
        dec(v.errors);
        out(" ps=");
        dec(e.starts);
        out(" pe=");
        dec(e.ends);
        out("\n");
        obs("cb-last-bytes-required", "", v.last_bytes);
        obs("cb-threads", "", tid_count());
        state("cb-state-after-end", s, 0);
        // After StopEngine: do callbacks stop?
        M(x, StopEngine);
        LONG ps = e.starts, vc = v.calls;
        Sleep(100);
        obs2("cb-after-stop-engine", "", e.starts - ps, v.calls - vc);
        hrl("cb-start-engine", M(x, StartEngine));
        Sleep(100);
        obs("cb-after-start-engine-passes", "", e.starts - ps);
        // Flushed buffers on a stopped voice: when and where OnBufferEnd
        // comes.
        M(s, Stop, 0, XAUDIO2_COMMIT_NOW);
        tr_clear();
        XAUDIO2_BUFFER b3;
        mkbuf(&b3, silence_, 9600, 3);
        M(s, SubmitSourceBuffer, &b3, 0);
        mkbuf(&b3, silence_, 9600, 4);
        M(s, SubmitSourceBuffer, &b3, 0);
        LONG be = v.buf_end;
        hrl("cb-flush-stopped", M(s, FlushSourceBuffers));
        obs("cb-flush-stopped-ends-at-return", "", v.buf_end - be);
        Sleep(100);
        obs("cb-flush-stopped-ends-100ms", "", v.buf_end - be);
        obs_trace("cb-flush-stopped-trace", "");
        // The same with the engine stopped.
        M(x, StopEngine);
        tr_clear();
        mkbuf(&b3, silence_, 9600, 5);
        M(s, SubmitSourceBuffer, &b3, 0);
        be = v.buf_end;
        hrl("cb-flush-engine-stopped", M(s, FlushSourceBuffers));
        Sleep(100);
        obs("cb-flush-engine-stopped-ends-100ms", "", v.buf_end - be);
        M(x, StartEngine);
        Sleep(100);
        obs("cb-flush-engine-restarted-ends", "", v.buf_end - be);
        obs_trace("cb-flush-engine-stopped-trace", "");
        // A submit from inside OnVoiceProcessingPassStart is not tried:
        // the order above is what m9_xaudio2 checks.
        LONGLONG td = qpc();
        M(s, DestroyVoice);
        obs("cb-destroy-0.1ms", "", tenth_ms(qpc() - td));
        LONG after = v.calls;
        Sleep(50);
        obs("cb-calls-after-destroy", "", v.calls - after);
    }
    // Unregister, then no engine callback.
    M(x, UnregisterForCallbacks, &e.iface);
    LONG ps = e.starts;
    Sleep(50);
    obs("cb-passes-after-unregister", "", e.starts - ps);
    // RegisterForCallbacks from inside a callback (documented
    // XAUDIO2_E_INVALID_CALL).
    ECB e2;
    ecb_init(&e2, 0);
    e2.engine = x;
    e2.register_in_pass = 1;
    M(x, RegisterForCallbacks, &e2.iface);
    Sleep(100);
    obs_hex("cb-register-in-callback", "", (unsigned)e2.register_hr);
    M(x, UnregisterForCallbacks, &e2.iface);
    M(x, UnregisterForCallbacks, &e2.iface);
    M(m, DestroyVoice);
    M(x, Release);
    CloseHandle(v.ended);
    CoUninitialize();
}

// ------------------------------------------------------------ operation sets

static void vol(const char *n, IXAudio2Voice *v) {
    float f = -1;
    M(v, GetVolume, &f);
    obs_f(n, "", f);
}

static void family_opsets(void) {
    com_mta();
    if (!setup("opsets")) {
        CoUninitialize();
        return;
    }
    IXAudio2 *x = x_;
    IXAudio2SourceVoice *s = src16(x, 48000, 0, 0);
    if (!s) {
        teardown();
        CoUninitialize();
        return;
    }
    IXAudio2Voice *v = (IXAudio2Voice *)s;
    hrl("op-setvolume-5", M(v, SetVolume, 0.5f, 5));
    vol("op-volume-before-commit", v);
    hrl("op-commit-5", M(x, CommitChanges, 5));
    vol("op-volume-at-commit", v);
    Sleep(50);
    vol("op-volume-50ms", v);
    hrl("op-setvolume-6", M(v, SetVolume, 0.25f, 6));
    hrl("op-commit-other", M(x, CommitChanges, 7));
    Sleep(50);
    vol("op-volume-other-commit", v);
    hrl("op-commit-all", M(x, CommitChanges, XAUDIO2_COMMIT_ALL));
    Sleep(50);
    vol("op-volume-commit-all", v);
    hrl("op-setvolume-8", M(v, SetVolume, 0.125f, 8));
    M(x, StopEngine);
    vol("op-volume-after-stop-engine", v);
    hrl("op-commit-8-stopped", M(x, CommitChanges, 8));
    vol("op-volume-commit-stopped", v);
    Sleep(50);
    vol("op-volume-commit-stopped-50ms", v);
    hrl("op-setvolume-now-stopped", M(v, SetVolume, 0.75f, XAUDIO2_COMMIT_NOW));
    vol("op-volume-now-stopped", v);
    M(x, StartEngine);
    // Start with an operation set, then GetState before and after commit.
    XAUDIO2_BUFFER b;
    mkbuf(&b, silence_, 9600, 1);
    M(s, SubmitSourceBuffer, &b, 0);
    hrl("op-start-9", M(s, Start, 0, 9));
    Sleep(50);
    state("op-state-start-uncommitted", s, 0);
    M(x, CommitChanges, 9);
    Sleep(50);
    state("op-state-start-committed", s, 0);
    // The same set number on two voices, and an invalid set.
    hrl("op-setvolume-invalid-set", M(v, SetVolume, 0.5f, XAUDIO2_INVALID_OPSET));
    hrl("op-commit-invalid-set", M(x, CommitChanges, XAUDIO2_INVALID_OPSET));
    hrl("op-ratio-10", M(s, SetFrequencyRatio, 1.5f, 10));
    float r = -1;
    M(s, GetFrequencyRatio, &r);
    obs_f("op-ratio-before-commit", "", r);
    M(x, CommitChanges, 10);
    Sleep(50);
    M(s, GetFrequencyRatio, &r);
    obs_f("op-ratio-after-commit", "", r);
    // A pending set when the voice is destroyed, then committed.
    hrl("op-setvolume-11", M(v, SetVolume, 0.5f, 11));
    M(s, DestroyVoice);
    hrl("op-commit-11-after-destroy", M(x, CommitChanges, 11));
    teardown();
    CoUninitialize();
}

// ------------------------------------------------------------ parameters

static void family_params(void) {
    com_mta();
    if (!setup("params")) {
        CoUninitialize();
        return;
    }
    IXAudio2 *x = x_;
    WAVEFORMATEX f;
    pcm(&f, WAVE_FORMAT_PCM, 1, 48000, 16);
    IXAudio2SourceVoice *s = 0;
    M(x, CreateSourceVoice, &s, &f, 0, 2.0f, 0, 0, 0);
    if (!s) {
        teardown();
        CoUninitialize();
        return;
    }
    IXAudio2Voice *v = (IXAudio2Voice *)s;
    static const struct {
        const char *n;
        float f;
    } vols[] = {{"0", 0.0f},          {"1", 1.0f},
                {"neg1", -1.0f},      {"max", 16777216.0f},
                {"neg-max", -16777216.0f}, {"above-max", 16777218.0f * 2.0f}};
    for (unsigned i = 0; i < N(vols); i++) {
        hrl(J("par-volume", vols[i].n), M(v, SetVolume, vols[i].f, 0));
        vol(J(J("par-volume", vols[i].n), "get"), v);
    }
    static const struct {
        const char *n;
        float f;
    } ratios[] = {{"1", 1.0f}, {"2", 2.0f}, {"3", 3.0f}, {"min", 1.0f / 1024.0f}, {"tiny", 1.0f / 4096.0f},
                  {"0", 0.0f}, {"neg", -1.0f}};
    for (unsigned i = 0; i < N(ratios); i++) {
        hrl(J("par-ratio", ratios[i].n), M(s, SetFrequencyRatio, ratios[i].f, 0));
        float r = -1;
        M(s, GetFrequencyRatio, &r);
        obs_f(J(J("par-ratio", ratios[i].n), "get"), "", r);
    }
    hrl("par-srcrate-0", M(s, SetSourceSampleRate, 0));
    hrl("par-srcrate-44100", M(s, SetSourceSampleRate, 44100));
    details("par-srcrate-44100-details", v);
    hrl("par-srcrate-300000", M(s, SetSourceSampleRate, 300000));
    // Channel volumes: count 1 on a mono voice, then a mismatch.
    float cv[4] = {0.5f, 0.5f, 0.5f, 0.5f};
    hrl("par-chvol-1", M(v, SetChannelVolumes, 1, cv, 0));
    hrl("par-chvol-2", M(v, SetChannelVolumes, 2, cv, 0));
    hrl("par-chvol-0", M(v, SetChannelVolumes, 0, cv, 0));
    TRY_HR("par-chvol-null", M(v, SetChannelVolumes, 1, 0, 0));
    float g[4] = {-1, -1, -1, -1};
    M(v, GetChannelVolumes, 1, g);
    obs_f("par-chvol-get", "", g[0]);
    // Output matrix to the mastering voice (mono to its channels).
    XAUDIO2_VOICE_DETAILS md;
    M(m_, GetVoiceDetails, &md);
    float mx[64];
    for (int i = 0; i < 64; i++)
        mx[i] = 0.5f;
    hrl("par-matrix-null-dest", M(v, SetOutputMatrix, 0, 1, md.InputChannels, mx, 0));
    hrl("par-matrix-master", M(v, SetOutputMatrix, (IXAudio2Voice *)m_, 1, md.InputChannels, mx, 0));
    hrl("par-matrix-wrong-src", M(v, SetOutputMatrix, (IXAudio2Voice *)m_, 2, md.InputChannels, mx, 0));
    hrl("par-matrix-wrong-dst", M(v, SetOutputMatrix, (IXAudio2Voice *)m_, 1, md.InputChannels + 1, mx, 0));
    float gm[64];
    fill(gm, sizeof gm, 0xcc);
    TRY_VOID("par-matrix-get", M(v, GetOutputMatrix, (IXAudio2Voice *)m_, 1, md.InputChannels, gm));
    obs_f("par-matrix-get-0", "", gm[0]);
    IXAudio2SubmixVoice *sub = 0;
    M(x, CreateSubmixVoice, &sub, 2, 48000, 0, 0, 0, 0);
    hrl("par-matrix-not-a-send", M(v, SetOutputMatrix, (IXAudio2Voice *)sub, 1, 2, mx, 0));
    // Filters without and with XAUDIO2_VOICE_USEFILTER.
    XAUDIO2_FILTER_PARAMETERS fp = {LowPassFilter, 0.5f, 1.0f};
    hrl("par-filter-nouse", M(v, SetFilterParameters, &fp, 0));
    XAUDIO2_FILTER_PARAMETERS gf;
    fill(&gf, sizeof gf, 0xcc);
    TRY_VOID("par-filter-get-nouse", M(v, GetFilterParameters, &gf));
    head("par-filter-get-nouse", "values");
    dec(gf.Type);
    out(" ");
    put_f(gf.Frequency);
    out(" ");
    put_f(gf.OneOverQ);
    out("\n");
    IXAudio2SourceVoice *sf = 0;
    M(x, CreateSourceVoice, &sf, &f, XAUDIO2_VOICE_USEFILTER, 2.0f, 0, 0, 0);
    if (sf) {
        IXAudio2Voice *vf = (IXAudio2Voice *)sf;
        static const struct {
            const char *n;
            int type;
            float fr, q;
        } fs[] = {{"lp", LowPassFilter, 0.5f, 1.0f},  {"freq-max", LowPassFilter, 1.0f, 1.0f},
                  {"freq-over", LowPassFilter, 1.5f, 1.0f}, {"freq-neg", LowPassFilter, -0.1f, 1.0f},
                  {"q-0", LowPassFilter, 0.5f, 0.0f},  {"q-max", LowPassFilter, 0.5f, 1.5f},
                  {"q-over", LowPassFilter, 0.5f, 2.0f}, {"type-6", 6, 0.5f, 1.0f},
                  {"type-5", 5, 0.5f, 1.0f}};
        for (unsigned i = 0; i < N(fs); i++) {
            XAUDIO2_FILTER_PARAMETERS p = {(XAUDIO2_FILTER_TYPE)fs[i].type, fs[i].fr, fs[i].q};
            hrl(J("par-filter", fs[i].n), M(vf, SetFilterParameters, &p, 0));
        }
        M(vf, GetFilterParameters, &gf);
        head("par-filter-get", "");
        dec(gf.Type);
        out(" ");
        put_f(gf.Frequency);
        out(" ");
        put_f(gf.OneOverQ);
        out("\n");
        M(sf, DestroyVoice);
    }
    hrl("par-outfilter-nouse", M(v, SetOutputFilterParameters, (IXAudio2Voice *)m_, &fp, 0));
    // SetOutputVoices.
    XAUDIO2_SEND_DESCRIPTOR d = {0, (IXAudio2Voice *)sub};
    XAUDIO2_VOICE_SENDS ss = {1, &d};
    hrl("par-outputs-submix", M(v, SetOutputVoices, &ss));
    hrl("par-outputs-null", M(v, SetOutputVoices, 0));
    XAUDIO2_VOICE_SENDS none = {0, 0};
    hrl("par-outputs-none", M(v, SetOutputVoices, &none));
    d.pOutputVoice = v;
    hrl("par-outputs-self", M(v, SetOutputVoices, &ss));
    if (sub) {
        IXAudio2SubmixVoice *sub2 = 0;
        M(x, CreateSubmixVoice, &sub2, 2, 48000, 0, 0, 0, 0);
        if (sub2) {
            XAUDIO2_SEND_DESCRIPTOR a2 = {0, (IXAudio2Voice *)sub2};
            XAUDIO2_VOICE_SENDS sa = {1, &a2};
            hrl("par-outputs-submix-to-submix-same-stage", M(sub, SetOutputVoices, &sa));
            XAUDIO2_SEND_DESCRIPTOR b2 = {0, (IXAudio2Voice *)sub};
            XAUDIO2_VOICE_SENDS sb = {1, &b2};
            hrl("par-outputs-cycle", M(sub2, SetOutputVoices, &sb));
            M(sub, SetOutputVoices, 0);
            M(sub2, SetOutputVoices, 0);
            M(sub2, DestroyVoice);
        }
        IXAudio2SourceVoice *s2 = src16(x, 48000, 0, 0);
        if (s2) {
            XAUDIO2_SEND_DESCRIPTOR a3 = {0, (IXAudio2Voice *)s2};
            XAUDIO2_VOICE_SENDS s3 = {1, &a3};
            hrl("par-outputs-to-source", M(sub, SetOutputVoices, &s3));
            M(s2, DestroyVoice);
        }
    }
    hrl("par-master-volume", M((IXAudio2Voice *)m_, SetVolume, 0.5f, 0));
    vol("par-master-volume-get", (IXAudio2Voice *)m_);
    M((IXAudio2Voice *)m_, SetVolume, 1.0f, 0);
    hrl("par-master-outputs", M((IXAudio2Voice *)m_, SetOutputVoices, 0));
    M(s, DestroyVoice);
    if (sub)
        M(sub, DestroyVoice);
    teardown();
    CoUninitialize();
}

// ------------------------------------------------------------ lifetime

static void perf_counts(const char *n, IXAudio2 *x) {
    XAUDIO2_PERFORMANCE_DATA p;
    zero(&p, sizeof p);
    M(x, GetPerformanceData, &p);
    head(n, "");
    out("active-src=");
    dec(p.ActiveSourceVoiceCount);
    out(" total-src=");
    dec(p.TotalSourceVoiceCount);
    out(" active-submix=");
    dec(p.ActiveSubmixVoiceCount);
    out("\n");
}

static void family_lifetime(void) {
    com_mta();
    if (!setup("lifetime")) {
        CoUninitialize();
        return;
    }
    IXAudio2 *x = x_;
    IXAudio2SubmixVoice *sub = 0;
    M(x, CreateSubmixVoice, &sub, 1, 48000, 0, 0, 0, 0);
    IXAudio2SourceVoice *s = 0;
    if (sub) {
        XAUDIO2_SEND_DESCRIPTOR d = {0, (IXAudio2Voice *)sub};
        XAUDIO2_VOICE_SENDS ss = {1, &d};
        WAVEFORMATEX f;
        pcm(&f, WAVE_FORMAT_PCM, 1, 48000, 16);
        M(x, CreateSourceVoice, &s, &f, 0, 2.0f, 0, &ss, 0);
    }
    perf_counts("life-counts-start", x);
    if (sub && s) {
        // DestroyVoice of a send target "fails": the submix stays.
        TRY_VOID("life-destroy-send-target", M(sub, DestroyVoice));
        perf_counts("life-counts-after-destroy-target", x);
        // Still usable? A call that reads its state.
        TRY_HR("life-target-setvolume", M((IXAudio2Voice *)sub, SetVolume, 0.5f, 0));
        // DestroyVoice of the mastering voice with voices alive.
        TRY_VOID("life-destroy-master-with-voices", M(m_, DestroyVoice));
        IXAudio2SourceVoice *s2 = PAT;
        WAVEFORMATEX f;
        pcm(&f, WAVE_FORMAT_PCM, 1, 48000, 16);
        hro("life-create-after-master-destroy", M(x, CreateSourceVoice, &s2, &f, 0, 2.0f, 0, 0, 0), s2);
        if (live(s2) && s2)
            M(s2, DestroyVoice);
        M(s, DestroyVoice);
        M(sub, DestroyVoice);
        perf_counts("life-counts-end", x);
    }
    // Release with live voices: the voices go with the engine.
    obs("life-addref", "", M(x, AddRef));
    obs("life-release-1", "", M(x, Release));
    IXAudio2SourceVoice *keep = src16(x, 48000, 0, 0);
    obs_s("life-voice-before-release", "", keep ? "yes" : "no");
    LONGLONG t0 = qpc();
    obs("life-release-last", "", M(x, Release));
    obs("life-release-last-0.1ms", "", tenth_ms(qpc() - t0));
    x_ = 0;
    m_ = 0;
    // Create and destroy voices repeatedly while one plays.
    IXAudio2 *y = engine();
    IXAudio2MasteringVoice *my = y ? master(y) : 0;
    if (my) {
        IXAudio2SourceVoice *p = src16(y, 48000, 0, 0);
        XAUDIO2_BUFFER b;
        mkbuf(&b, silence_, sizeof silence_, 1);
        b.LoopCount = XAUDIO2_LOOP_INFINITE;
        if (p) {
            M(p, SubmitSourceBuffer, &b, 0);
            M(p, Start, 0, 0);
        }
        int fails = 0;
        LONGLONG tc = qpc(), worst = 0;
        for (int i = 0; i < 200; i++) {
            LONGLONG ti = qpc();
            HRESULT h;
            IXAudio2SourceVoice *q = src16(y, 44100, 0, &h);
            if (!q) {
                fails++;
                continue;
            }
            mkbuf(&b, silence_, 960, 2);
            M(q, SubmitSourceBuffer, &b, 0);
            M(q, Start, 0, 0);
            M(q, DestroyVoice);
            if (qpc() - ti > worst)
                worst = qpc() - ti;
        }
        obs("life-churn-fails", "", fails);
        obs("life-churn-total-0.1ms", "", tenth_ms(qpc() - tc));
        obs("life-churn-worst-0.1ms", "", tenth_ms(worst));
        if (p)
            M(p, DestroyVoice);
        M(my, DestroyVoice);
    }
    if (y)
        M(y, Release);
    CoUninitialize();
}

// ------------------------------------------------------------ effects

/// The sizes 0..128 that GetEffectParameters accepts for effect 0 of `v`.
/// The buffer starts with a packed XAUDIO2FX_VOLUMEMETER_LEVELS whose
/// arrays are real (r1 and r3 ended in an access violation here on the
/// volume meter, which writes through them; D560 item 5).
static void param_sizes(const char *n, IXAudio2Voice *v) {
    static unsigned char buf[256];
    static float lv_peak[64], lv_rms[64];
    float *pp = lv_peak, *pr = lv_rms;
    UINT32 one = 1;
    memcpy(buf, &pp, 8);
    memcpy(buf + 8, &pr, 8);
    memcpy(buf + 16, &one, 4);
    head(n, "");
    int any = 0;
    for (UINT32 i = 0; i <= 128; i++) {
        if (M(v, GetEffectParameters, 0, buf, i) == S_OK) {
            if (any)
                out(",");
            dec(i);
            any = 1;
        }
    }
    if (!any)
        out("none");
    out("\n");
}

static void reg_props(const char *n, IUnknown *u) {
    IXAPO *x = 0;
    if (M(u, QueryInterface, &g_iid_xapo, (void **)&x) != S_OK || !x) {
        obs_s(n, "", "no-ixapo");
        return;
    }
    XAPO_REGISTRATION_PROPERTIES *p = PAT;
    HRESULT h = M(x, GetRegistrationProperties, &p);
    head(n, "");
    hex((unsigned)h);
    if (h == S_OK && live(p)) {
        out(" name=");
        unsigned k = 0;
        while (k < 256 && p->FriendlyName[k])
            k++;
        put_name(p->FriendlyName, k);
        out(" copyright-len=");
        k = 0;
        while (k < 256 && p->CopyrightInfo[k])
            k++;
        dec(k);
        out(" ver=");
        dec(p->MajorVersion);
        out(".");
        dec(p->MinorVersion);
        out(" flags=");
        hex(p->Flags);
        out(" in=");
        dec(p->MinInputBufferCount);
        out("-");
        dec(p->MaxInputBufferCount);
        out(" out=");
        dec(p->MinOutputBufferCount);
        out("-");
        dec(p->MaxOutputBufferCount);
        out(" clsid=");
        put_hexbytes((const unsigned char *)&p->clsid, 16);
        CoTaskMemFree(p);
    }
    out("\n");
    WAVEFORMATEX in, outf, *sup = PAT;
    pcm(&in, WAVE_FORMAT_IEEE_FLOAT, 2, 48000, 32);
    pcm(&outf, WAVE_FORMAT_IEEE_FLOAT, 2, 48000, 32);
    hro(J(n, "input-float"), M(x, IsInputFormatSupported, &outf, &in, &sup), sup);
    if (live(sup))
        CoTaskMemFree(sup);
    sup = PAT;
    pcm(&in, WAVE_FORMAT_PCM, 2, 48000, 16);
    hro(J(n, "input-pcm16"), M(x, IsInputFormatSupported, &outf, &in, &sup), sup);
    if (live(sup))
        CoTaskMemFree(sup);
    obs(J(n, "calc-input-480"), "", M(x, CalcInputFrames, 480));
    obs(J(n, "calc-output-480"), "", M(x, CalcOutputFrames, 480));
    M(x, Release);
}

static void effect_obj(const char *n, HRESULT h, IUnknown *u) {
    hro(n, h, u);
    if (h != S_OK || !live(u))
        return;
    qi(J(n, "qi-xapo"), u, &g_iid_xapo);
    qi(J(n, "qi-xapo-params"), u, &g_iid_xapoparams);
    qi(J(n, "qi-xapo27"), u, &g_iid_xapo27);
    qi(J(n, "qi-unknown"), u, &g_iid_unknown);
    qi(J(n, "qi-random"), u, &g_iid_random);
    reg_props(J(n, "reg"), u);
}

/// Put `u` in a one-effect chain of a new submix (2 ch, 48 kHz), and list
/// its parameter sizes.
static void effect_chain(IXAudio2 *x, const char *n, IUnknown *u, UINT32 out_ch) {
    IXAudio2SubmixVoice *sub = 0;
    M(x, CreateSubmixVoice, &sub, 2, 48000, 0, 0, 0, 0);
    if (!sub)
        return;
    XAUDIO2_EFFECT_DESCRIPTOR d = {u, TRUE, out_ch};
    XAUDIO2_EFFECT_CHAIN c = {1, &d};
    HRESULT h = M((IXAudio2Voice *)sub, SetEffectChain, &c);
    hrl(J(n, "chain"), h);
    if (h == S_OK) {
        param_sizes(J(n, "param-sizes"), (IXAudio2Voice *)sub);
        BOOL en = 7;
        M((IXAudio2Voice *)sub, GetEffectState, 0, &en);
        obs(J(n, "enabled"), "", en);
        hrl(J(n, "disable"), M((IXAudio2Voice *)sub, DisableEffect, 0, 0));
        hrl(J(n, "enable-1"), M((IXAudio2Voice *)sub, EnableEffect, 1, 0));
        hrl(J(n, "chain-null"), M((IXAudio2Voice *)sub, SetEffectChain, 0));
    }
    M(sub, DestroyVoice);
}

static void family_effects(void) {
    com_mta();
    fx_fn reverb = (fx_fn)(void *)GetProcAddress(xa_, "CreateAudioReverb");
    fx_fn reverb28 = (fx_fn)(void *)GetProcAddress(xa_, "CreateAudioReverbV2_8");
    fx_fn meter = (fx_fn)(void *)GetProcAddress(xa_, "CreateAudioVolumeMeter");
    createfx_fn cfx = (createfx_fn)(void *)GetProcAddress(xa_, "CreateFX");
    IUnknown *u_reverb = PAT, *u_reverb28 = PAT, *u_meter = PAT;
    if (reverb)
        effect_obj("fx-reverb", reverb(&u_reverb), u_reverb);
    if (reverb28)
        effect_obj("fx-reverb28", reverb28(&u_reverb28), u_reverb28);
    else
        obs_s("fx-reverb28", "", "no-export");
    if (meter)
        effect_obj("fx-meter", meter(&u_meter), u_meter);
    if (reverb)
        TRY_HR("fx-reverb-null-out", reverb(0));
    static const struct {
        const char *n;
        const GUID *g;
    } fx[] = {{"eq", &g_clsid_fxeq},       {"limiter", &g_clsid_fxlimiter}, {"reverb", &g_clsid_fxreverb},
              {"echo", &g_clsid_fxecho},   {"eq27", &g_clsid_fxeq27},       {"random", &g_iid_random}};
    IUnknown *u_fx[6];
    for (unsigned i = 0; i < N(fx); i++) {
        u_fx[i] = PAT;
        if (cfx)
            effect_obj(J("fx-create", fx[i].n), cfx(fx[i].g, &u_fx[i], 0, 0), u_fx[i]);
    }
    if (cfx) {
        static unsigned char init[64];
        IUnknown *t = PAT;
        HRESULT h = cfx(&g_clsid_fxecho, &t, init, 3);
        hro("fx-create-echo-short-init", h, t);
        if (h == S_OK && live(t))
            M(t, Release);
        TRY_HR("fx-create-null-out", cfx(&g_clsid_fxeq, 0, 0, 0));
    }
    if (!setup("effects")) {
        CoUninitialize();
        return;
    }
    IXAudio2 *x = x_;
    if (live(u_reverb) && u_reverb)
        effect_chain(x, "fx-reverb", u_reverb, 2);
    if (live(u_reverb28) && u_reverb28)
        effect_chain(x, "fx-reverb28", u_reverb28, 2);
    for (unsigned i = 0; i < 4; i++)
        if (live(u_fx[i]) && u_fx[i])
            effect_chain(x, J("fx-create", fx[i].n), u_fx[i], 2);
    // The volume meter on a mono source voice playing a short quiet tone.
    if (live(u_meter) && u_meter) {
        XAUDIO2_EFFECT_DESCRIPTOR d = {u_meter, TRUE, 1};
        XAUDIO2_EFFECT_CHAIN c = {1, &d};
        WAVEFORMATEX f;
        pcm(&f, WAVE_FORMAT_PCM, 1, 48000, 16);
        IXAudio2SourceVoice *s = 0;
        hrl("fx-meter-source", M(x, CreateSourceVoice, &s, &f, 0, 2.0f, 0, 0, &c));
        if (s) {
            param_sizes("fx-meter-param-sizes", (IXAudio2Voice *)s);
            XAUDIO2_BUFFER b;
            mkbuf(&b, tone_, sizeof tone_, 1);
            M(s, SubmitSourceBuffer, &b, 0);
            M(s, Start, 0, 0);
            Sleep(120);
            struct {
                float *peak, *rms;
                UINT32 ch;
            } lv;
            float peak = -1, rms = -1;
            lv.peak = &peak;
            lv.rms = &rms;
            lv.ch = 1;
            HRESULT h = M((IXAudio2Voice *)s, GetEffectParameters, 0, &lv, sizeof lv);
            head("fx-meter-levels", "");
            hex((unsigned)h);
            out(" peak=");
            put_f(peak);
            out(" rms=");
            put_f(rms);
            out("\n");
            lv.ch = 2;
            hrl("fx-meter-levels-wrong-ch", M((IXAudio2Voice *)s, GetEffectParameters, 0, &lv, sizeof lv));
            hrl("fx-meter-set", M((IXAudio2Voice *)s, SetEffectParameters, 0, &lv, sizeof lv, 0));
            Sleep(150);
            M(s, DestroyVoice);
        }
        // An effect whose output channels differ from the voice's.
        d.OutputChannels = 3;
        IXAudio2SourceVoice *s3 = PAT;
        hro("fx-meter-outch-3", M(x, CreateSourceVoice, &s3, &f, 0, 2.0f, 0, 0, &c), s3);
        if (live(s3) && s3)
            M(s3, DestroyVoice);
        // The same object in two voices at once.
        d.OutputChannels = 1;
        IXAudio2SourceVoice *sa = 0, *sb = PAT;
        M(x, CreateSourceVoice, &sa, &f, 0, 2.0f, 0, 0, &c);
        hro("fx-meter-shared", M(x, CreateSourceVoice, &sb, &f, 0, 2.0f, 0, 0, &c), sb);
        if (live(sb) && sb)
            M(sb, DestroyVoice);
        if (sa)
            M(sa, DestroyVoice);
        // The mastering voice's chain.
        d.OutputChannels = 0;
        XAUDIO2_VOICE_DETAILS md;
        M(m_, GetVoiceDetails, &md);
        d.OutputChannels = md.InputChannels;
        hrl("fx-meter-on-master", M((IXAudio2Voice *)m_, SetEffectChain, &c));
        M((IXAudio2Voice *)m_, SetEffectChain, 0);
        // Not an effect at all: the engine object.
        d.pEffect = (IUnknown *)x;
        TRY_HR("fx-chain-not-an-effect", M(x, CreateSourceVoice, &s3, &f, 0, 2.0f, 0, 0, &c));
    }
    // An effect chain entry with a NULL effect, and a count without a list.
    XAUDIO2_EFFECT_DESCRIPTOR dn = {0, TRUE, 1};
    XAUDIO2_EFFECT_CHAIN cn = {1, &dn};
    WAVEFORMATEX f;
    pcm(&f, WAVE_FORMAT_PCM, 1, 48000, 16);
    IXAudio2SourceVoice *sn = PAT;
    TRY_HR("fx-chain-null-effect", M(x, CreateSourceVoice, &sn, &f, 0, 2.0f, 0, 0, &cn));
    XAUDIO2_EFFECT_CHAIN cl = {1, 0};
    TRY_HR("fx-chain-null-list", M(x, CreateSourceVoice, &sn, &f, 0, 2.0f, 0, 0, &cl));
    teardown();
    if (live(u_reverb) && u_reverb)
        obs("fx-reverb-release", "", M(u_reverb, Release));
    if (live(u_reverb28) && u_reverb28)
        M(u_reverb28, Release);
    if (live(u_meter) && u_meter)
        obs("fx-meter-release", "", M(u_meter, Release));
    for (unsigned i = 0; i < N(fx); i++)
        if (live(u_fx[i]) && u_fx[i])
            M(u_fx[i], Release);
    CoUninitialize();
}

// ------------------------------------------------------------ performance data

static void family_perf(void) {
    com_mta();
    if (!setup("perf")) {
        CoUninitialize();
        return;
    }
    IXAudio2 *x = x_;
    IXAudio2SourceVoice *s = src16(x, 44100, 0, 0);
    XAUDIO2_BUFFER b;
    mkbuf(&b, silence_, 44100 / 5 * 2, 1);
    if (s) {
        M(s, SubmitSourceBuffer, &b, 0);
        M(s, Start, 0, 0);
    }
    Sleep(150);
    XAUDIO2_PERFORMANCE_DATA p;
    fill(&p, sizeof p, 0xcc);
    M(x, GetPerformanceData, &p);
    head("perf-cycles", "");
    out(p.AudioCyclesSinceLastQuery ? "nonzero " : "zero ");
    out(p.TotalCyclesSinceLastQuery ? "nonzero " : "zero ");
    out(p.MinimumCyclesPerQuantum ? "nonzero " : "zero ");
    out(p.MaximumCyclesPerQuantum ? "nonzero\n" : "zero\n");
    obs_s("perf-memory", "", p.MemoryUsageInBytes ? "nonzero" : "zero");
    obs("perf-latency-samples", "", p.CurrentLatencyInSamples);
    obs("perf-glitches", "", p.GlitchesSinceEngineStarted);
    obs("perf-active-src", "", p.ActiveSourceVoiceCount);
    obs("perf-total-src", "", p.TotalSourceVoiceCount);
    obs("perf-active-submix", "", p.ActiveSubmixVoiceCount);
    obs("perf-resamplers", "", p.ActiveResamplerCount);
    obs("perf-matrix-mix", "", p.ActiveMatrixMixCount);
    obs("perf-xma-voices", "", p.ActiveXmaSourceVoices);
    obs("perf-xma-streams", "", p.ActiveXmaStreams);
    TRY_VOID("perf-null", M(x, GetPerformanceData, 0));
    if (s)
        M(s, DestroyVoice);
    teardown();
    CoUninitialize();
}

// ------------------------------------------------------------ X3DAudio

static void dsp_line(const char *n, const X3DAUDIO_DSP_SETTINGS *d, unsigned nm) {
    head(n, "");
    out("m=");
    for (unsigned i = 0; i < nm; i++) {
        if (i)
            out(",");
        put_f(d->pMatrixCoefficients[i]);
    }
    out(" doppler=");
    put_f(d->DopplerFactor);
    out(" lpfd=");
    put_f(d->LPFDirectCoefficient);
    out(" lpfr=");
    put_f(d->LPFReverbCoefficient);
    out(" rev=");
    put_f(d->ReverbLevel);
    out(" angle=");
    put_f(d->EmitterToListenerAngle);
    out(" dist=");
    put_f(d->EmitterToListenerDistance);
    out(" ev=");
    put_f(d->EmitterVelocityComponent);
    out(" lv=");
    put_f(d->ListenerVelocityComponent);
    if (d->pDelayTimes) {
        out(" delay=");
        put_f(d->pDelayTimes[0]);
        out(",");
        put_f(d->pDelayTimes[1]);
    }
    out("\n");
}

static void family_x3daudio(void) {
    x3dinit_fn init = (x3dinit_fn)(void *)GetProcAddress(xa_, "X3DAudioInitialize");
    x3dcalc_fn calc = (x3dcalc_fn)(void *)GetProcAddress(xa_, "X3DAudioCalculate");
    if (!init || !calc) {
        obs_s("x3d", "", "skipped no-export");
        return;
    }
    static BYTE h[X3DAUDIO_HANDLE_BYTESIZE + 12];
    static const struct {
        const char *n;
        UINT32 mask;
        float speed;
    } cases[] = {{"stereo", SPEAKER_STEREO, 343.5f}, {"mono", SPEAKER_MONO, 343.5f},
                 {"51", SPEAKER_5POINT1, 343.5f},    {"71", SPEAKER_7POINT1_SURROUND, 343.5f},
                 {"mask-0", 0, 343.5f},             {"speed-0", SPEAKER_STEREO, 0.0f},
                 {"speed-neg", SPEAKER_STEREO, -1.0f}, {"speed-min", SPEAKER_STEREO, 1.175494351e-38f}};
    for (unsigned i = 0; i < N(cases); i++) {
        fill(h, sizeof h, 0xcc);
        HRESULT r = init(cases[i].mask, cases[i].speed, h);
        head(J("x3d-init", cases[i].n), "");
        hex((unsigned)r);
        out(" ");
        put_hexbytes(h, X3DAUDIO_HANDLE_BYTESIZE);
        out(" tail=");
        out(h[X3DAUDIO_HANDLE_BYTESIZE] == 0xcc ? "untouched" : "written");
        out("\n");
    }
    TRY_HR("x3d-init-null", init(SPEAKER_STEREO, 343.5f, 0));
    // Configuration 1: stereo output, mono emitter one metre right and
    // one ahead, approaching at 10 m/s along -z; listener at the origin.
    init(SPEAKER_STEREO, 343.5f, h);
    X3DAUDIO_LISTENER l;
    zero(&l, sizeof l);
    l.OrientFront.z = 1;
    l.OrientTop.y = 1;
    X3DAUDIO_EMITTER e;
    zero(&e, sizeof e);
    e.OrientFront.z = 1;
    e.OrientTop.y = 1;
    e.Position.x = 1;
    e.Position.z = 1;
    e.Velocity.z = -10;
    e.ChannelCount = 1;
    e.CurveDistanceScaler = 1;
    e.DopplerScaler = 1;
    static float mtx[16], delay[2];
    X3DAUDIO_DSP_SETTINGS d;
    zero(&d, sizeof d);
    d.pMatrixCoefficients = mtx;
    d.pDelayTimes = delay;
    d.SrcChannelCount = 1;
    d.DstChannelCount = 2;
    UINT32 all = X3DAUDIO_CALCULATE_MATRIX | X3DAUDIO_CALCULATE_DELAY | X3DAUDIO_CALCULATE_LPF_DIRECT |
                 X3DAUDIO_CALCULATE_LPF_REVERB | X3DAUDIO_CALCULATE_REVERB | X3DAUDIO_CALCULATE_DOPPLER |
                 X3DAUDIO_CALCULATE_EMITTER_ANGLE;
    TRY_VOID("x3d-calc-1", calc(h, &l, &e, all, &d));
    dsp_line("x3d-calc-1-out", &d, 2);
    // Configuration 2: 5.1 output, stereo emitter with azimuths, behind
    // and left, ZEROCENTER and REDIRECT_TO_LFE.
    init(SPEAKER_5POINT1, 343.5f, h);
    static float az[2] = {-0.5f, 0.5f};
    e.Position.x = -2;
    e.Position.z = -3;
    e.Velocity.z = 0;
    e.ChannelCount = 2;
    e.ChannelRadius = 1;
    e.pChannelAzimuths = az;
    e.InnerRadius = 0.5f;
    e.InnerRadiusAngle = 0.25f;
    zero(&d, sizeof d);
    d.pMatrixCoefficients = mtx;
    d.SrcChannelCount = 2;
    d.DstChannelCount = 6;
    UINT32 f2 = X3DAUDIO_CALCULATE_MATRIX | X3DAUDIO_CALCULATE_LPF_DIRECT | X3DAUDIO_CALCULATE_REVERB |
                X3DAUDIO_CALCULATE_ZEROCENTER | X3DAUDIO_CALCULATE_REDIRECT_TO_LFE | X3DAUDIO_CALCULATE_EMITTER_ANGLE;
    TRY_VOID("x3d-calc-2", calc(h, &l, &e, f2, &d));
    dsp_line("x3d-calc-2-out", &d, 12);
    // A listener cone (front 90 degrees) and the emitter behind.
    X3DAUDIO_CONE cone = {1.5707964f, 3.1415927f, 1.0f, 0.5f, 0.0f, 0.25f, 1.0f, 0.5f};
    l.pCone = &cone;
    e.ChannelCount = 1;
    e.pChannelAzimuths = 0;
    e.Position.x = 0;
    e.Position.z = -2;
    init(SPEAKER_STEREO, 343.5f, h);
    zero(&d, sizeof d);
    d.pMatrixCoefficients = mtx;
    d.SrcChannelCount = 1;
    d.DstChannelCount = 2;
    TRY_VOID("x3d-calc-cone", calc(h, &l, &e, X3DAUDIO_CALCULATE_MATRIX | X3DAUDIO_CALCULATE_LPF_DIRECT |
                                                   X3DAUDIO_CALCULATE_REVERB, &d));
    dsp_line("x3d-calc-cone-out", &d, 2);
    // A matrix without a coefficient array.
    d.pMatrixCoefficients = 0;
    TRY_VOID("x3d-calc-null-matrix", calc(h, &l, &e, X3DAUDIO_CALCULATE_MATRIX, &d));
}

// ------------------------------------------------------------ a program's own XAPO

/// A pass-through XAPO: in place, float, any channels; it records which
/// methods the engine calls and on which thread.
typedef struct {
    IXAPO iface;
    IXAPOParameters params;
    volatile LONG refs;
    volatile LONG process, lock, unlock, reset, init, input_q, output_q, calc_in, calc_out, regprops;
    volatile LONG qi_params, qi_other;
} MyApo;

static MyApo *apo(IXAPO *i) {
    return (MyApo *)i;
}
static void apo_tr(const char *k) {
    char t[48];
    unsigned n = 0;
    while (*k)
        t[n++] = *k++;
    t[n++] = '@';
    t[n++] = 't';
    const char *s = num(tid_index(GetCurrentThreadId()));
    while (*s)
        t[n++] = *s++;
    t[n] = 0;
    tr(t);
}
static HRESULT STDMETHODCALLTYPE apo_qi(IXAPO *i, REFIID iid, void **out) {
    if (geq(iid, &g_iid_unknown) || geq(iid, &g_iid_xapo)) {
        *out = i;
        InterlockedIncrement(&apo(i)->refs);
        return S_OK;
    }
    if (geq(iid, &g_iid_xapoparams)) {
        InterlockedIncrement(&apo(i)->qi_params);
        *out = &apo(i)->params;
        InterlockedIncrement(&apo(i)->refs);
        return S_OK;
    }
    InterlockedIncrement(&apo(i)->qi_other);
    *out = 0;
    return E_NOINTERFACE;
}
static ULONG STDMETHODCALLTYPE apo_addref(IXAPO *i) {
    return (ULONG)InterlockedIncrement(&apo(i)->refs);
}
static ULONG STDMETHODCALLTYPE apo_release(IXAPO *i) {
    return (ULONG)InterlockedDecrement(&apo(i)->refs);  // static object: never freed
}
static HRESULT STDMETHODCALLTYPE apo_regprops(IXAPO *i, XAPO_REGISTRATION_PROPERTIES **p) {
    InterlockedIncrement(&apo(i)->regprops);
    apo_tr("reg");
    XAPO_REGISTRATION_PROPERTIES *r = CoTaskMemAlloc(sizeof *r);
    if (!r)
        return E_OUTOFMEMORY;
    zero(r, sizeof *r);
    r->clsid = g_iid_random;
    r->FriendlyName[0] = 'p';
    r->MajorVersion = 1;
    r->Flags = XAPO_FLAG_CHANNELS_MUST_MATCH | XAPO_FLAG_FRAMERATE_MUST_MATCH | XAPO_FLAG_BITSPERSAMPLE_MUST_MATCH |
               XAPO_FLAG_BUFFERCOUNT_MUST_MATCH | XAPO_FLAG_INPLACE_SUPPORTED;
    r->MinInputBufferCount = r->MaxInputBufferCount = 1;
    r->MinOutputBufferCount = r->MaxOutputBufferCount = 1;
    *p = r;
    return S_OK;
}
static HRESULT STDMETHODCALLTYPE apo_inq(IXAPO *i, const WAVEFORMATEX *o, const WAVEFORMATEX *in,
                                        WAVEFORMATEX **sup) {
    InterlockedIncrement(&apo(i)->input_q);
    apo_tr("inq");
    (void)o, (void)in;
    if (sup)
        *sup = 0;
    return S_OK;
}
static HRESULT STDMETHODCALLTYPE apo_outq(IXAPO *i, const WAVEFORMATEX *in, const WAVEFORMATEX *o,
                                         WAVEFORMATEX **sup) {
    InterlockedIncrement(&apo(i)->output_q);
    apo_tr("outq");
    (void)o, (void)in;
    if (sup)
        *sup = 0;
    return S_OK;
}
static HRESULT STDMETHODCALLTYPE apo_init(IXAPO *i, const void *d, UINT32 n) {
    InterlockedIncrement(&apo(i)->init);
    apo_tr("init");
    (void)d, (void)n;
    return S_OK;
}
static void STDMETHODCALLTYPE apo_reset(IXAPO *i) {
    InterlockedIncrement(&apo(i)->reset);
    apo_tr("reset");
}
static HRESULT STDMETHODCALLTYPE apo_lock(IXAPO *i, UINT32 ni, const XAPO_LOCKFORPROCESS_BUFFER_PARAMETERS *ip,
                                         UINT32 no, const XAPO_LOCKFORPROCESS_BUFFER_PARAMETERS *op) {
    InterlockedIncrement(&apo(i)->lock);
    apo_tr("lock");
    (void)ni, (void)ip, (void)no, (void)op;
    return S_OK;
}
static void STDMETHODCALLTYPE apo_unlock(IXAPO *i) {
    InterlockedIncrement(&apo(i)->unlock);
    apo_tr("unlock");
}
static void STDMETHODCALLTYPE apo_process(IXAPO *i, UINT32 ni, const XAPO_PROCESS_BUFFER_PARAMETERS *ip, UINT32 no,
                                         XAPO_PROCESS_BUFFER_PARAMETERS *op, BOOL enabled) {
    LONG n = InterlockedIncrement(&apo(i)->process);
    if (n <= 2)
        apo_tr("process");
    if (ni && no && ip && op) {
        op[0].BufferFlags = ip[0].BufferFlags;
        op[0].ValidFrameCount = ip[0].ValidFrameCount;
    }
    (void)enabled;
}
static UINT32 STDMETHODCALLTYPE apo_calc_in(IXAPO *i, UINT32 f) {
    InterlockedIncrement(&apo(i)->calc_in);
    return f;
}
static UINT32 STDMETHODCALLTYPE apo_calc_out(IXAPO *i, UINT32 f) {
    InterlockedIncrement(&apo(i)->calc_out);
    return f;
}
static IXAPOVtbl apo_vt_ = {apo_qi,   apo_addref, apo_release, apo_regprops, apo_inq,     apo_outq,   apo_init,
                            apo_reset, apo_lock,  apo_unlock,  apo_process,  apo_calc_in, apo_calc_out};

static MyApo *params_apo(IXAPOParameters *p) {
    return (MyApo *)((char *)p - (char *)&((MyApo *)0)->params);
}
static HRESULT STDMETHODCALLTYPE par_qi(IXAPOParameters *p, REFIID iid, void **out) {
    return apo_qi(&params_apo(p)->iface, iid, out);
}
static ULONG STDMETHODCALLTYPE par_addref(IXAPOParameters *p) {
    return apo_addref(&params_apo(p)->iface);
}
static ULONG STDMETHODCALLTYPE par_release(IXAPOParameters *p) {
    return apo_release(&params_apo(p)->iface);
}
static void STDMETHODCALLTYPE par_set(IXAPOParameters *p, const void *d, UINT32 n) {
    apo_tr("pset");
    (void)p, (void)d, (void)n;
}
static void STDMETHODCALLTYPE par_get(IXAPOParameters *p, void *d, UINT32 n) {
    apo_tr("pget");
    (void)p, (void)d, (void)n;
}
static IXAPOParametersVtbl par_vt_ = {par_qi, par_addref, par_release, par_set, par_get};

static MyApo apo_;

static void family_custom_xapo(void) {
    com_mta();
    tid_reset();
    tr_clear();
    zero(&apo_, sizeof apo_);
    apo_.iface.lpVtbl = &apo_vt_;
    apo_.params.lpVtbl = &par_vt_;
    apo_.refs = 1;
    if (!setup("custom-xapo")) {
        CoUninitialize();
        return;
    }
    IXAudio2 *x = x_;
    XAUDIO2_EFFECT_DESCRIPTOR d = {(IUnknown *)&apo_.iface, TRUE, 1};
    XAUDIO2_EFFECT_CHAIN c = {1, &d};
    WAVEFORMATEX f;
    pcm(&f, WAVE_FORMAT_PCM, 1, 48000, 16);
    IXAudio2SourceVoice *s = PAT;
    HRESULT h = M(x, CreateSourceVoice, &s, &f, 0, 2.0f, 0, 0, &c);
    hro("xapo-source", h, s);
    obs("xapo-refs-after-create", "", apo_.refs);
    obs_trace("xapo-create-trace", "");
    if (h == S_OK && live(s)) {
        XAUDIO2_BUFFER b;
        mkbuf(&b, silence_, 9600, 1);
        M(s, SubmitSourceBuffer, &b, 0);
        M(s, Start, 0, 0);
        Sleep(150);
        obs_trace("xapo-play-trace", "");
        obs("xapo-process-calls", "", apo_.process > 0 ? 1 : 0);
        static unsigned char pb[8];
        hrl("xapo-set-params", M((IXAudio2Voice *)s, SetEffectParameters, 0, pb, 4, 0));
        hrl("xapo-get-params", M((IXAudio2Voice *)s, GetEffectParameters, 0, pb, 4));
        Sleep(50);
        obs_trace("xapo-params-trace", "");
        M(s, DestroyVoice);
        obs_trace("xapo-destroy-trace", "");
    }
    head("xapo-counts", "");
    out("reg=");
    dec(apo_.regprops);
    out(" inq=");
    dec(apo_.input_q);
    out(" outq=");
    dec(apo_.output_q);
    out(" init=");
    dec(apo_.init);
    out(" lock=");
    dec(apo_.lock);
    out(" unlock=");
    dec(apo_.unlock);
    out(" reset=");
    dec(apo_.reset);
    out(" calcin=");
    dec(apo_.calc_in);
    out(" calcout=");
    dec(apo_.calc_out);
    out(" qi-params=");
    dec(apo_.qi_params);
    out(" qi-other=");
    dec(apo_.qi_other);
    out("\n");
    obs("xapo-threads", "", tid_count());
    teardown();
    obs("xapo-refs-end", "", apo_.refs);
    CoUninitialize();
}


// ------------------------------------------------------------ slice 4 (D556, D557, D558)

/// "observe <n> v0 v1 ..." for `count` floats.
static void floats(const char *n, const float *v, unsigned count) {
    head(n, "");
    for (unsigned i = 0; i < count; i++) {
        if (i)
            out(" ");
        put_f(v[i]);
    }
    out("\n");
}

static void filt(const char *n, const XAUDIO2_FILTER_PARAMETERS *f) {
    head(n, "");
    if (*(const UINT32 *)&f->Type == 0xccccccccu) {
        out("untouched\n");
        return;
    }
    dec(f->Type);
    out(" ");
    put_f(f->Frequency);
    out(" ");
    put_f(f->OneOverQ);
    out("\n");
}

static void perf_line(const char *n, IXAudio2 *x) {
    XAUDIO2_PERFORMANCE_DATA p;
    zero(&p, sizeof p);
    M(x, GetPerformanceData, &p);
    head(n, "");
    out("active-src=");
    dec(p.ActiveSourceVoiceCount);
    out(" total-src=");
    dec(p.TotalSourceVoiceCount);
    out(" active-submix=");
    dec(p.ActiveSubmixVoiceCount);
    out(" resamplers=");
    dec(p.ActiveResamplerCount);
    out(" matrix-mix=");
    dec(p.ActiveMatrixMixCount);
    out("\n");
}

// --- com (D557): before any family initializes COM, so no MTA exists yet.

static HANDLE com_go_, com_done_;
static IXAudio2 *com_x_;
static IXAudio2MasteringVoice *com_m_;
static HRESULT com_hr_;

/// An STA thread: the mastering voice of `com_x_`, then it waits (no COM
/// call is made into it).
static DWORD WINAPI com_sta(void *p) {
    (void)p;
    CoInitializeEx(0, COINIT_APARTMENTTHREADED);
    com_m_ = 0;
    com_hr_ = M(com_x_, CreateMasteringVoice, &com_m_, 0, 0, 0, 0, 0, AudioCategory_GameEffects);
    SetEvent(com_go_);
    WaitForSingleObject(com_done_, 20000);
    if (com_m_)
        M(com_m_, DestroyVoice);
    CoUninitialize();
    return 0;
}

/// An MTA thread that holds the MTA until told.
static DWORD WINAPI com_mta_holder(void *p) {
    (void)p;
    com_hr_ = CoInitializeEx(0, COINIT_MULTITHREADED);
    SetEvent(com_go_);
    WaitForSingleObject(com_done_, 20000);
    CoUninitialize();
    return 0;
}

static void family_com(void) {
    com_go_ = CreateEventW(0, FALSE, FALSE, 0);
    com_done_ = CreateEventW(0, TRUE, FALSE, 0);
    // This thread has no COM and nothing in the process holds the MTA.
    IXAudio2 *x = 0;
    hrl("com-create", create_ ? create_(&x, 0, PROC_DEFAULT) : E_FAIL);
    if (!x) {
        CloseHandle(com_go_);
        CloseHandle(com_done_);
        return;
    }
    IXAudio2MasteringVoice *m = PAT;
    hro("com-master-flags-1", M(x, CreateMasteringVoice, &m, 0, 0, 1, 0, 0, AudioCategory_GameEffects), m);
    hro("com-master-cat-bad", M(x, CreateMasteringVoice, &m, 0, 0, 0, 0, 0, (AUDIO_STREAM_CATEGORY)0xff), m);
    hro("com-master", M(x, CreateMasteringVoice, &m, 0, 0, 0, 0, 0, AudioCategory_GameEffects), m);
    if (live(m))
        M(m, DestroyVoice);
    // A mastering voice made on an STA thread; this thread still has no COM
    // and no MTA exists.
    com_x_ = x;
    HANDLE t = CreateThread(0, 0, com_sta, 0, 0, 0);
    WaitForSingleObject(com_go_, 10000);
    hrl("com-master-sta", com_hr_);
    if (com_m_) {
        m = PAT;
        hro("com-master-second-nocom", M(x, CreateMasteringVoice, &m, 0, 0, 0, 0, 0, AudioCategory_GameEffects), m);
        WAVEFORMATEX f;
        pcm(&f, WAVE_FORMAT_PCM, 1, 48000, 16);
        IXAudio2SourceVoice *s = PAT;
        hro("com-source-nocom", M(x, CreateSourceVoice, &s, &f, 0, 2.0f, 0, 0, 0), s);
        IXAudio2SubmixVoice *sub = PAT;
        hro("com-submix-nocom", M(x, CreateSubmixVoice, &sub, 2, 48000, 0, 0, 0, 0), sub);
        if (live(s)) {
            hrl("com-setvolume-nocom", M((IXAudio2Voice *)s, SetVolume, 0.5f, 0));
            XAUDIO2_BUFFER b;
            mkbuf(&b, silence_, 960, 1);
            hrl("com-submit-nocom", M(s, SubmitSourceBuffer, &b, 0));
            hrl("com-start-nocom", M(s, Start, 0, 0));
            Sleep(50);
            state("com-state-nocom", s, 0);
            M(s, DestroyVoice);
        }
        if (live(sub))
            M(sub, DestroyVoice);
        hrl("com-startengine-nocom", M(x, StartEngine));
    }
    SetEvent(com_done_);
    if (t) {
        WaitForSingleObject(t, 10000);
        CloseHandle(t);
    }
    M(x, Release);
    // The implicit MTA: another thread holds the MTA, this one has no COM.
    ResetEvent(com_done_);
    t = CreateThread(0, 0, com_mta_holder, 0, 0, 0);
    WaitForSingleObject(com_go_, 10000);
    IXAudio2 *y = engine();
    if (y) {
        m = PAT;
        hro("com-master-implicit-mta", M(y, CreateMasteringVoice, &m, 0, 0, 0, 0, 0, AudioCategory_GameEffects), m);
        if (live(m))
            M(m, DestroyVoice);
        M(y, Release);
    }
    SetEvent(com_done_);
    if (t) {
        WaitForSingleObject(t, 10000);
        CloseHandle(t);
    }
    CloseHandle(com_go_);
    CloseHandle(com_done_);
}

// --- adpcm2 (D556)

static void family_adpcm2(void) {
    com_mta();
    if (!setup("adpcm2")) {
        CoUninitialize();
        return;
    }
    IXAudio2 *x = x_;
    static const unsigned spbs[] = {32, 64, 100, 128, 256, 500, 512};
    Adpcm a;
    for (unsigned c = 1; c <= 2; c++) {
        for (unsigned i = 0; i < N(spbs); i++) {
            unsigned spb = spbs[i];
            adpcm(&a, c, 22050, (spb + 12) * c / 2, spb);
            const char *n = J(c == 1 ? "adpcm2-mono" : "adpcm2-stereo", num(spb));
            src_case(x, n, &a.wfx, 0, XAUDIO2_DEFAULT_FREQ_RATIO, 0);
        }
    }
    adpcm(&a, 1, 22050, 512, 1012);
    src_case(x, "adpcm2-mono-1012", &a.wfx, 0, XAUDIO2_DEFAULT_FREQ_RATIO, 0);
    adpcm(&a, 1, 22050, 263, 512);
    src_case(x, "adpcm2-align-off", &a.wfx, 0, XAUDIO2_DEFAULT_FREQ_RATIO, 0);
    adpcm(&a, 1, 22050, 262, 512);
    a.num_coef = 6;
    src_case(x, "adpcm2-coef-6", &a.wfx, 0, XAUDIO2_DEFAULT_FREQ_RATIO, 0);
    adpcm(&a, 1, 22050, 262, 512);
    a.num_coef = 8;
    src_case(x, "adpcm2-coef-8", &a.wfx, 0, XAUDIO2_DEFAULT_FREQ_RATIO, 0);
    adpcm(&a, 1, 22050, 262, 512);
    a.coef[0] = 255;
    src_case(x, "adpcm2-coef-changed", &a.wfx, 0, XAUDIO2_DEFAULT_FREQ_RATIO, 0);
    adpcm(&a, 1, 22050, 262, 512);
    a.wfx.cbSize = 30;
    src_case(x, "adpcm2-cbsize-30", &a.wfx, 0, XAUDIO2_DEFAULT_FREQ_RATIO, 0);
    a.wfx.cbSize = 34;
    src_case(x, "adpcm2-cbsize-34", &a.wfx, 0, XAUDIO2_DEFAULT_FREQ_RATIO, 0);
    adpcm(&a, 1, 22050, 262, 512);
    a.wfx.wBitsPerSample = 0;
    src_case(x, "adpcm2-bits-0", &a.wfx, 0, XAUDIO2_DEFAULT_FREQ_RATIO, 0);
    a.wfx.wBitsPerSample = 16;
    src_case(x, "adpcm2-bits-16", &a.wfx, 0, XAUDIO2_DEFAULT_FREQ_RATIO, 0);
    adpcm(&a, 1, 22050, 262, 512);
    a.wfx.nAvgBytesPerSec = 1;
    src_case(x, "adpcm2-avg-wrong", &a.wfx, 0, XAUDIO2_DEFAULT_FREQ_RATIO, 0);
    adpcm(&a, 3, 22050, 786, 512);
    src_case(x, "adpcm2-3ch-512", &a.wfx, 0, XAUDIO2_DEFAULT_FREQ_RATIO, 0);
    // Buffers on a mono 512-sample voice (blocks of 262 bytes).
    VCB v;
    vcb_init(&v, 0);
    v.ended = CreateEventW(0, TRUE, FALSE, 0);
    adpcm(&a, 1, 22050, 262, 512);
    IXAudio2SourceVoice *s = 0;
    hrl("adpcm2-voice", M(x, CreateSourceVoice, &s, &a.wfx, 0, XAUDIO2_DEFAULT_FREQ_RATIO, &v.iface, 0, 0));
    if (s) {
        static const struct {
            const char *n;
            UINT32 bytes, pb, pl, lb, ll, lc;
        } bs[] = {
            {"adpcm2-buf-2-blocks", 524, 0, 0, 0, 0, 0},
            {"adpcm2-buf-partial", 300, 0, 0, 0, 0, 0},
            {"adpcm2-buf-play-512", 524, 0, 512, 0, 0, 0},
            {"adpcm2-buf-play-500", 524, 0, 500, 0, 0, 0},
            {"adpcm2-buf-begin-10", 524, 10, 0, 0, 0, 0},
            {"adpcm2-buf-loop-512", 524, 0, 0, 0, 512, 1},
            {"adpcm2-buf-loop-100", 524, 0, 0, 0, 100, 1},
            {"adpcm2-buf-loopbegin-10", 524, 0, 0, 10, 0, 1},
        };
        XAUDIO2_BUFFER b;
        for (unsigned i = 0; i < N(bs); i++) {
            mkbuf(&b, adpcm_, bs[i].bytes, 500 + i);
            b.PlayBegin = bs[i].pb;
            b.PlayLength = bs[i].pl;
            b.LoopBegin = bs[i].lb;
            b.LoopLength = bs[i].ll;
            b.LoopCount = bs[i].lc;
            hrl(bs[i].n, M(s, SubmitSourceBuffer, &b, 0));
        }
        M(s, FlushSourceBuffers);
        Sleep(50);
        // A silent buffer of eight blocks played to its end.
        mkbuf(&b, adpcm_, 8 * 262, 600);
        b.Flags = XAUDIO2_END_OF_STREAM;
        hrl("adpcm2-play-submit", M(s, SubmitSourceBuffer, &b, 0));
        LONG be = v.buf_end;
        M(s, Start, 0, 0);
        obs("adpcm2-play-stream-end", "", WaitForSingleObject(v.ended, 3000) == WAIT_OBJECT_0);
        obs("adpcm2-play-buffer-ends", "", v.buf_end - be);
        state("adpcm2-play-state", s, 0);
        M(s, DestroyVoice);
    }
    CloseHandle(v.ended);
    teardown();
    CoUninitialize();
}

// --- matrix (D558 item 4)

static void matrix_default(IXAudio2 *x, const char *n, unsigned src_ch, IXAudio2Voice *dest, unsigned dst_ch) {
    WAVEFORMATEX f;
    pcm(&f, WAVE_FORMAT_PCM, src_ch, 48000, 16);
    XAUDIO2_SEND_DESCRIPTOR d = {0, dest};
    XAUDIO2_VOICE_SENDS ss = {1, &d};
    IXAudio2SourceVoice *s = 0;
    HRESULT h = M(x, CreateSourceVoice, &s, &f, 0, 2.0f, 0, &ss, 0);
    if (h != S_OK) {
        hrl(n, h);
        return;
    }
    float m[64];
    fill(m, sizeof m, 0xcc);
    M((IXAudio2Voice *)s, GetOutputMatrix, dest, src_ch, dst_ch, m);
    floats(n, m, src_ch * dst_ch);
    M(s, DestroyVoice);
}

static void family_matrix(void) {
    com_mta();
    if (!setup("matrix")) {
        CoUninitialize();
        return;
    }
    IXAudio2 *x = x_;
    XAUDIO2_VOICE_DETAILS md;
    M((IXAudio2Voice *)m_, GetVoiceDetails, &md);
    obs("matrix-master-channels", "", md.InputChannels);
    IXAudio2SubmixVoice *s6 = 0, *s1 = 0;
    M(x, CreateSubmixVoice, &s6, 6, 48000, 0, 0, 0, 0);
    M(x, CreateSubmixVoice, &s1, 1, 48000, 0, 0, 0, 0);
    matrix_default(x, "matrix-default-1-2", 1, (IXAudio2Voice *)m_, md.InputChannels);
    matrix_default(x, "matrix-default-2-2", 2, (IXAudio2Voice *)m_, md.InputChannels);
    matrix_default(x, "matrix-default-6-2", 6, (IXAudio2Voice *)m_, md.InputChannels);
    if (s6) {
        matrix_default(x, "matrix-default-1-6", 1, (IXAudio2Voice *)s6, 6);
        matrix_default(x, "matrix-default-2-6", 2, (IXAudio2Voice *)s6, 6);
    }
    if (s1)
        matrix_default(x, "matrix-default-2-1", 2, (IXAudio2Voice *)s1, 1);
    // Level limits.
    IXAudio2SourceVoice *s = src16(x, 48000, 0, 0);
    if (s) {
        IXAudio2Voice *v = (IXAudio2Voice *)s;
        float big[2] = {33554432.0f, 33554432.0f}, nan[2], ok[2] = {16777216.0f, -16777216.0f};
        union {
            unsigned u;
            float f;
        } q = {0x7fc00000u};
        nan[0] = nan[1] = q.f;
        hrl("matrix-chvol-max", M(v, SetChannelVolumes, 1, ok, 0));
        hrl("matrix-chvol-above-max", M(v, SetChannelVolumes, 1, big, 0));
        hrl("matrix-chvol-nan", M(v, SetChannelVolumes, 1, nan, 0));
        hrl("matrix-level-max", M(v, SetOutputMatrix, 0, 1, md.InputChannels, ok, 0));
        hrl("matrix-level-above-max", M(v, SetOutputMatrix, 0, 1, md.InputChannels, big, 0));
        hrl("matrix-level-nan", M(v, SetOutputMatrix, 0, 1, md.InputChannels, nan, 0));
        float g[2];
        fill(g, sizeof g, 0xcc);
        M(v, GetOutputMatrix, (IXAudio2Voice *)m_, 1, md.InputChannels, g);
        floats("matrix-level-get", g, 2);
        hrl("matrix-volume-nan", M(v, SetVolume, q.f, 0));
        hrl("matrix-ratio-nan", M(s, SetFrequencyRatio, q.f, 0));
        M(s, DestroyVoice);
    }
    float cv[8] = {0.5f, 0.5f, 0.5f, 0.5f, 0.5f, 0.5f, 0.5f, 0.5f}, g[8];
    TRY_HR("matrix-master-chvol", M((IXAudio2Voice *)m_, SetChannelVolumes, md.InputChannels, cv, 0));
    fill(g, sizeof g, 0xcc);
    TRY_VOID("matrix-master-chvol-get", M((IXAudio2Voice *)m_, GetChannelVolumes, md.InputChannels, g));
    floats("matrix-master-chvol-values", g, md.InputChannels < 8 ? md.InputChannels : 8);
    TRY_HR("matrix-master-matrix", M((IXAudio2Voice *)m_, SetOutputMatrix, 0, md.InputChannels, md.InputChannels, cv, 0));
    if (s6)
        M(s6, DestroyVoice);
    if (s1)
        M(s1, DestroyVoice);
    teardown();
    CoUninitialize();
}

// --- filter (D558 item 6)

static void filter_get(const char *n, IXAudio2Voice *v) {
    XAUDIO2_FILTER_PARAMETERS g;
    fill(&g, sizeof g, 0xcc);
    M(v, GetFilterParameters, &g);
    filt(n, &g);
}

static void family_filter(void) {
    com_mta();
    if (!setup("filter")) {
        CoUninitialize();
        return;
    }
    IXAudio2 *x = x_;
    WAVEFORMATEX f;
    pcm(&f, WAVE_FORMAT_PCM, 1, 48000, 16);
    IXAudio2SourceVoice *s = 0;
    M(x, CreateSourceVoice, &s, &f, XAUDIO2_VOICE_USEFILTER, 2.0f, 0, 0, 0);
    if (s) {
        IXAudio2Voice *v = (IXAudio2Voice *)s;
        filter_get("filter-fresh", v);
        static const struct {
            const char *n;
            int type;
            float fr, q;
        } fs[] = {{"lp", 0, 0.5f, 1.0f},   {"freq-max", 0, 1.0f, 1.0f}, {"q-max", 0, 0.5f, 1.5f},
                  {"onepole-lp", 4, 0.3f, 0.7f}, {"onepole-hp", 5, 0.3f, 0.7f}, {"bp", 1, 0.25f, 0.5f},
                  {"type-5", 5, 0.5f, 1.0f}};
        for (unsigned i = 0; i < N(fs); i++) {
            XAUDIO2_FILTER_PARAMETERS p = {(XAUDIO2_FILTER_TYPE)fs[i].type, fs[i].fr, fs[i].q};
            hrl(J("filter-set", fs[i].n), M(v, SetFilterParameters, &p, 0));
            filter_get(J("filter-get-now", fs[i].n), v);
            Sleep(50);
            filter_get(J("filter-get-50ms", fs[i].n), v);
        }
        // r1's params sequence, then one read after a pass.
        static const struct {
            int type;
            float fr, q;
        } r1[] = {{0, 0.5f, 1.0f}, {0, 1.0f, 1.0f}, {0, 1.5f, 1.0f}, {0, -0.1f, 1.0f}, {0, 0.5f, 0.0f},
                  {0, 0.5f, 1.5f}, {0, 0.5f, 2.0f}, {6, 0.5f, 1.0f}, {5, 0.5f, 1.0f}};
        for (unsigned i = 0; i < N(r1); i++) {
            XAUDIO2_FILTER_PARAMETERS p = {(XAUDIO2_FILTER_TYPE)r1[i].type, r1[i].fr, r1[i].q};
            M(v, SetFilterParameters, &p, 0);
        }
        filter_get("filter-r1-sequence-now", v);
        Sleep(50);
        filter_get("filter-r1-sequence-50ms", v);
        XAUDIO2_FILTER_PARAMETERS d = {LowPassFilter, 0.25f, 1.0f};
        hrl("filter-set-deferred", M(v, SetFilterParameters, &d, 12));
        Sleep(50);
        filter_get("filter-get-deferred-before-commit", v);
        M(x, CommitChanges, 12);
        Sleep(50);
        filter_get("filter-get-deferred-after-commit", v);
        M(s, DestroyVoice);
    }
    // Output filters: a send with and one without XAUDIO2_SEND_USEFILTER.
    IXAudio2SubmixVoice *sub = 0;
    M(x, CreateSubmixVoice, &sub, 2, 48000, 0, 0, 0, 0);
    if (sub) {
        XAUDIO2_SEND_DESCRIPTOR sd[2] = {{XAUDIO2_SEND_USEFILTER, (IXAudio2Voice *)m_}, {0, (IXAudio2Voice *)sub}};
        XAUDIO2_VOICE_SENDS ss = {2, sd};
        IXAudio2SourceVoice *o = 0;
        hrl("filter-out-voice", M(x, CreateSourceVoice, &o, &f, 0, 2.0f, 0, &ss, 0));
        if (o) {
            IXAudio2Voice *v = (IXAudio2Voice *)o;
            XAUDIO2_FILTER_PARAMETERS g, p = {HighPassFilter, 0.3f, 0.8f}, p4 = {(XAUDIO2_FILTER_TYPE)4, 0.3f, 1.0f};
            fill(&g, sizeof g, 0xcc);
            M(v, GetOutputFilterParameters, (IXAudio2Voice *)m_, &g);
            filt("filter-out-fresh", &g);
            hrl("filter-out-set", M(v, SetOutputFilterParameters, (IXAudio2Voice *)m_, &p, 0));
            Sleep(50);
            fill(&g, sizeof g, 0xcc);
            M(v, GetOutputFilterParameters, (IXAudio2Voice *)m_, &g);
            filt("filter-out-get", &g);
            hrl("filter-out-set-onepole", M(v, SetOutputFilterParameters, (IXAudio2Voice *)m_, &p4, 0));
            hrl("filter-out-set-nouse", M(v, SetOutputFilterParameters, (IXAudio2Voice *)sub, &p, 0));
            fill(&g, sizeof g, 0xcc);
            M(v, GetOutputFilterParameters, (IXAudio2Voice *)sub, &g);
            filt("filter-out-get-nouse", &g);
            hrl("filter-out-set-null-dest", M(v, SetOutputFilterParameters, 0, &p, 0));
            M(o, DestroyVoice);
        }
        M(sub, DestroyVoice);
    }
    teardown();
    CoUninitialize();
}

// --- graph (D558 items 2, 3, 5 and 7)

static void family_graph(void) {
    com_mta();
    if (!setup("graph")) {
        CoUninitialize();
        return;
    }
    IXAudio2 *x = x_;
    WAVEFORMATEX f;
    pcm(&f, WAVE_FORMAT_PCM, 1, 48000, 16);
    IXAudio2SubmixVoice *s44 = 0, *st2 = 0, *st1 = 0;
    M(x, CreateSubmixVoice, &s44, 2, 44100, 0, 0, 0, 0);
    M(x, CreateSubmixVoice, &st2, 2, 48000, 0, 2, 0, 0);
    M(x, CreateSubmixVoice, &st1, 2, 48000, 0, 1, 0, 0);
    if (s44) {
        XAUDIO2_SEND_DESCRIPTOR sd[2] = {{0, (IXAudio2Voice *)s44}, {0, (IXAudio2Voice *)m_}};
        XAUDIO2_VOICE_SENDS ss = {2, sd};
        IXAudio2SourceVoice *q = PAT;
        hro("graph-send-two-rates", M(x, CreateSourceVoice, &q, &f, 0, 2.0f, 0, &ss, 0), q);
        if (live(q))
            M(q, DestroyVoice);
        XAUDIO2_VOICE_SENDS one = {1, sd};
        q = PAT;
        hro("graph-nosrc-to-44100", M(x, CreateSourceVoice, &q, &f, XAUDIO2_VOICE_NOSRC, 2.0f, 0, &one, 0), q);
        if (live(q))
            M(q, DestroyVoice);
        q = PAT;
        hro("graph-to-44100", M(x, CreateSourceVoice, &q, &f, 0, 2.0f, 0, &one, 0), q);
        if (live(q)) {
            details("graph-to-44100-details", (IXAudio2Voice *)q);
            M(q, DestroyVoice);
        }
    }
    if (st2 && st1) {
        XAUDIO2_SEND_DESCRIPTOR d = {0, (IXAudio2Voice *)st1};
        XAUDIO2_VOICE_SENDS ss = {1, &d};
        hrl("graph-stage-2-to-1", M((IXAudio2Voice *)st2, SetOutputVoices, &ss));
        d.pOutputVoice = (IXAudio2Voice *)st2;
        hrl("graph-stage-1-to-2", M((IXAudio2Voice *)st1, SetOutputVoices, &ss));
        TRY_VOID("graph-destroy-submix-target", M(st2, DestroyVoice));
        perf_line("graph-counts-after-destroy-target", x);
        M((IXAudio2Voice *)st1, SetOutputVoices, 0);
    }
    // SetSourceSampleRate with a buffer queued, and on a NOSRC voice.
    IXAudio2SourceVoice *s = src16(x, 48000, 0, 0);
    if (s) {
        XAUDIO2_BUFFER b;
        mkbuf(&b, silence_, 960, 1);
        M(s, SubmitSourceBuffer, &b, 0);
        hrl("graph-srcrate-queued", M(s, SetSourceSampleRate, 44100));
        M(s, FlushSourceBuffers);
        Sleep(50);
        hrl("graph-srcrate-after-flush", M(s, SetSourceSampleRate, 44100));
        M(s, DestroyVoice);
    }
    IXAudio2SourceVoice *n = 0;
    M(x, CreateSourceVoice, &n, &f, XAUDIO2_VOICE_NOSRC, 2.0f, 0, 0, 0);
    if (n) {
        hrl("graph-srcrate-nosrc-44100", M(n, SetSourceSampleRate, 44100));
        M(n, DestroyVoice);
    }
    // StopEngine with a pending operation set.
    s = src16(x, 48000, 0, 0);
    if (s) {
        float r = -1;
        hrl("graph-ratio-set-7", M(s, SetFrequencyRatio, 1.5f, 7));
        Sleep(50);
        M(s, GetFrequencyRatio, &r);
        obs_f("graph-ratio-before-stop", "", r);
        M(x, StopEngine);
        Sleep(20);
        hrl("graph-start-engine", M(x, StartEngine));
        Sleep(50);
        M(s, GetFrequencyRatio, &r);
        obs_f("graph-ratio-after-stop-start", "", r);
        M(x, CommitChanges, 7);
        Sleep(50);
        M(s, GetFrequencyRatio, &r);
        obs_f("graph-ratio-after-commit", "", r);
        // GetFrequencyRatio right after a COMMIT_NOW set, then after a pass.
        M(s, SetFrequencyRatio, 1.25f, 0);
        M(s, GetFrequencyRatio, &r);
        obs_f("graph-ratio-now", "", r);
        Sleep(50);
        M(s, GetFrequencyRatio, &r);
        obs_f("graph-ratio-now-50ms", "", r);
        M(s, DestroyVoice);
    }
    if (st1)
        M(st1, DestroyVoice);
    if (st2)
        M(st2, DestroyVoice);
    if (s44)
        M(s44, DestroyVoice);
    teardown();
    CoUninitialize();
}

// --- perf2 (D558 item 8)

static void family_perf2(void) {
    com_mta();
    if (!setup("perf2")) {
        CoUninitialize();
        return;
    }
    IXAudio2 *x = x_;
    XAUDIO2_BUFFER b;
    mkbuf(&b, silence_, sizeof silence_, 1);
    b.LoopCount = XAUDIO2_LOOP_INFINITE;
    perf_line("perf2-empty", x);
    IXAudio2SourceVoice *s = src16(x, 48000, 0, 0);
    if (s) {
        M(s, SubmitSourceBuffer, &b, 0);
        perf_line("perf2-48000-stopped", x);
        M(s, Start, 0, 0);
        Sleep(60);
        perf_line("perf2-48000-ratio-1", x);
        M(s, SetFrequencyRatio, 1.5f, 0);
        Sleep(60);
        perf_line("perf2-48000-ratio-1.5", x);
        M(s, Stop, 0, 0);
        Sleep(60);
        perf_line("perf2-48000-stopped-again", x);
        M(s, DestroyVoice);
    }
    IXAudio2SubmixVoice *sub = 0;
    M(x, CreateSubmixVoice, &sub, 2, 48000, 0, 0, 0, 0);
    if (sub) {
        perf_line("perf2-submix-alone", x);
        XAUDIO2_SEND_DESCRIPTOR d[2] = {{0, (IXAudio2Voice *)sub}, {0, (IXAudio2Voice *)m_}};
        XAUDIO2_VOICE_SENDS ss = {2, d};
        WAVEFORMATEX f;
        pcm(&f, WAVE_FORMAT_PCM, 1, 48000, 16);
        IXAudio2SourceVoice *t = 0;
        M(x, CreateSourceVoice, &t, &f, 0, 2.0f, 0, &ss, 0);
        if (t) {
            M(t, SubmitSourceBuffer, &b, 0);
            M(t, Start, 0, 0);
            Sleep(60);
            perf_line("perf2-two-sends-and-submix", x);
            M(t, DestroyVoice);
        }
        M(sub, DestroyVoice);
    }
    teardown();
    CoUninitialize();
}

// --- followup (D561): what native runs r3 and r4 left open.

static void followup_meter(IXAudio2 *x, fx_fn meter) {
    IUnknown *u = 0;
    if (!meter || meter(&u) != S_OK || !u)
        return;
    XAUDIO2_EFFECT_DESCRIPTOR d = {u, TRUE, 1};
    XAUDIO2_EFFECT_CHAIN c = {1, &d};
    WAVEFORMATEX f;
    pcm(&f, WAVE_FORMAT_PCM, 1, 48000, 16);
    IXAudio2SourceVoice *s = 0;
    if (M(x, CreateSourceVoice, &s, &f, 0, 2.0f, 0, 0, &c) == S_OK && s) {
        XAUDIO2_BUFFER b;
        mkbuf(&b, tone_, sizeof tone_, 1);
        M(s, SubmitSourceBuffer, &b, 0);
        M(s, Start, 0, 0);
        Sleep(120);
        // Two levels asked of a mono meter, into arrays of four with
        // sentinels: how many Windows writes.
        float pk[4] = {-7, -7, -7, -7}, rm[4] = {-7, -7, -7, -7};
        struct {
            float *peak, *rms;
            UINT32 ch;
        } lv = {pk, rm, 2};
        TRY_HR("followup-meter-2ch", M((IXAudio2Voice *)s, GetEffectParameters, 0, &lv, sizeof lv));
        floats("followup-meter-2ch-peaks", pk, 4);
        floats("followup-meter-2ch-rms", rm, 4);
        // `followup-meter-set` is no longer asked: r5 answered S_OK and the
        // process then ended with STATUS_BREAKPOINT (D563).
        M(s, DestroyVoice);
    }
    M(u, Release);
}

static void family_followup(void) {
    com_mta();
    if (!setup("followup")) {
        CoUninitialize();
        return;
    }
    IXAudio2 *x = x_;
    // MS-ADPCM block sizes that are multiples of 32 but not powers of two.
    static const unsigned spbs[] = {96, 160, 192, 480};
    Adpcm a;
    for (unsigned i = 0; i < N(spbs); i++) {
        adpcm(&a, 1, 22050, (spbs[i] + 12) / 2, spbs[i]);
        src_case(x, J("followup-adpcm-mono", num(spbs[i])), &a.wfx, 0, XAUDIO2_DEFAULT_FREQ_RATIO, 0);
    }
    // More default matrices into the stereo mastering voice and a mono
    // submix.
    XAUDIO2_VOICE_DETAILS md;
    M((IXAudio2Voice *)m_, GetVoiceDetails, &md);
    static const unsigned srcs[] = {3, 4, 5, 7, 8};
    for (unsigned i = 0; i < N(srcs); i++)
        matrix_default(x, J("followup-matrix-default-2", num(srcs[i])), srcs[i], (IXAudio2Voice *)m_, md.InputChannels);
    IXAudio2SubmixVoice *s1 = 0, *s6 = 0;
    M(x, CreateSubmixVoice, &s1, 1, 48000, 0, 0, 0, 0);
    M(x, CreateSubmixVoice, &s6, 6, 48000, 0, 0, 0, 0);
    if (s1)
        matrix_default(x, "followup-matrix-default-6-1", 6, (IXAudio2Voice *)s1, 1);
    if (s6) {
        matrix_default(x, "followup-matrix-default-6-6", 6, (IXAudio2Voice *)s6, 6);
        matrix_default(x, "followup-matrix-default-4-6", 4, (IXAudio2Voice *)s6, 6);
    }
    // A started voice's filter, and a submix's.
    WAVEFORMATEX f;
    pcm(&f, WAVE_FORMAT_PCM, 1, 48000, 16);
    IXAudio2SourceVoice *s = 0;
    M(x, CreateSourceVoice, &s, &f, XAUDIO2_VOICE_USEFILTER, 2.0f, 0, 0, 0);
    if (s) {
        XAUDIO2_BUFFER b;
        mkbuf(&b, silence_, sizeof silence_, 1);
        b.LoopCount = XAUDIO2_LOOP_INFINITE;
        M(s, SubmitSourceBuffer, &b, 0);
        M(s, Start, 0, 0);
        XAUDIO2_FILTER_PARAMETERS p = {LowPassFilter, 0.5f, 1.0f}, g;
        hrl("followup-filter-started-set", M((IXAudio2Voice *)s, SetFilterParameters, &p, 0));
        fill(&g, sizeof g, 0xcc);
        M((IXAudio2Voice *)s, GetFilterParameters, &g);
        filt("followup-filter-started-now", &g);
        Sleep(60);
        fill(&g, sizeof g, 0xcc);
        M((IXAudio2Voice *)s, GetFilterParameters, &g);
        filt("followup-filter-started-60ms", &g);
        M(s, DestroyVoice);
    }
    IXAudio2SubmixVoice *sf = 0;
    M(x, CreateSubmixVoice, &sf, 2, 48000, XAUDIO2_VOICE_USEFILTER, 0, 0, 0);
    if (sf) {
        XAUDIO2_FILTER_PARAMETERS p = {HighPassFilter, 0.25f, 0.5f}, g;
        fill(&g, sizeof g, 0xcc);
        M((IXAudio2Voice *)sf, GetFilterParameters, &g);
        filt("followup-filter-submix-fresh", &g);
        M((IXAudio2Voice *)sf, SetFilterParameters, &p, 0);
        Sleep(60);
        fill(&g, sizeof g, 0xcc);
        M((IXAudio2Voice *)sf, GetFilterParameters, &g);
        filt("followup-filter-submix-60ms", &g);
        M(sf, DestroyVoice);
    }
    // Effects: FXEcho's initial data, a short and an out-of-range set, the
    // state after DisableEffect on a submix and on a never-started source.
    createfx_fn cfx = (createfx_fn)(void *)GetProcAddress(xa_, "CreateFX");
    fx_fn reverb = (fx_fn)(void *)GetProcAddress(xa_, "CreateAudioReverb");
    fx_fn meter = (fx_fn)(void *)GetProcAddress(xa_, "CreateAudioVolumeMeter");
    static const float maxdelays[] = {0.25f, 100.0f, 1000.0f};
    for (unsigned i = 0; cfx && i < N(maxdelays); i++) {
        IUnknown *u = 0;
        if (cfx(&g_clsid_fxecho, &u, &maxdelays[i], 4) != S_OK || !u)
            continue;
        XAUDIO2_EFFECT_DESCRIPTOR d = {u, TRUE, 2};
        XAUDIO2_EFFECT_CHAIN c = {1, &d};
        IXAudio2SubmixVoice *sub = 0;
        if (M(x, CreateSubmixVoice, &sub, 2, 48000, 0, 0, 0, &c) == S_OK && sub) {
            float e[3] = {-1, -1, -1};
            Sleep(30);
            M((IXAudio2Voice *)sub, GetEffectParameters, 0, e, sizeof e);
            floats(J("followup-echo-init-maxdelay", num((unsigned)maxdelays[i])), e, 3);
            if (i == 1) {
                float e2[3] = {0.75f, 0.25f, 300.0f};
                hrl("followup-echo-set-11", M((IXAudio2Voice *)sub, SetEffectParameters, 0, e2, 11, 0));
                Sleep(30);
                M((IXAudio2Voice *)sub, GetEffectParameters, 0, e, sizeof e);
                floats("followup-echo-after-11", e, 3);
                // Within MaxDelay (100): r5 sent Delay 300, which Windows'
                // echo overruns when it processes it (D563).
                float e3[4] = {0.75f, 0.25f, 50.0f, 0};
                hrl("followup-echo-set-13", M((IXAudio2Voice *)sub, SetEffectParameters, 0, e3, 13, 0));
                hrl("followup-disable", M((IXAudio2Voice *)sub, DisableEffect, 0, 0));
                BOOL en = 7;
                M((IXAudio2Voice *)sub, GetEffectState, 0, &en);
                obs("followup-disabled-now", "", en);
                Sleep(60);
                en = 7;
                M((IXAudio2Voice *)sub, GetEffectState, 0, &en);
                obs("followup-disabled-60ms", "", en);
            }
            M(sub, DestroyVoice);
        }
        M(u, Release);
    }
    IUnknown *ur = 0;
    if (reverb && reverb(&ur) == S_OK && ur) {
        XAUDIO2_EFFECT_DESCRIPTOR d = {ur, TRUE, 1};
        XAUDIO2_EFFECT_CHAIN c = {1, &d};
        IXAudio2SourceVoice *q = 0;
        if (M(x, CreateSourceVoice, &q, &f, 0, 2.0f, 0, 0, &c) == S_OK && q) {
            unsigned char rp[57];
            fill(rp, sizeof rp, 0);
            M((IXAudio2Voice *)q, GetEffectParameters, 0, rp, sizeof rp);
            rp[4] = 0x2d;  // ReflectionsDelay 301
            rp[5] = 1;
            rp[6] = rp[7] = 0;
            hrl("followup-reverb-set-301", M((IXAudio2Voice *)q, SetEffectParameters, 0, rp, sizeof rp, 0));
            Sleep(60);
            fill(rp, sizeof rp, 0);
            M((IXAudio2Voice *)q, GetEffectParameters, 0, rp, sizeof rp);
            obs("followup-reverb-get-reflections-delay", "", rp[4] | rp[5] << 8);
            hrl("followup-src-disable", M((IXAudio2Voice *)q, DisableEffect, 0, 0));
            Sleep(60);
            BOOL en = 7;
            M((IXAudio2Voice *)q, GetEffectState, 0, &en);
            obs("followup-src-unstarted-disabled-60ms", "", en);
            M(q, DestroyVoice);
        }
        M(ur, Release);
    }
    followup_meter(x, meter);
    if (s1)
        M(s1, DestroyVoice);
    if (s6)
        M(s6, DestroyVoice);
    teardown();
    CoUninitialize();
}

// ------------------------------------------------------------ calls from inside callbacks (last)

static HANDLE lc_done_;
static DWORD WINAPI lc_watchdog(void *p) {
    (void)p;
    if (WaitForSingleObject(lc_done_, 8000) != WAIT_OBJECT_0) {
        out("observe lifetime-cb-watchdog timeout\n");
        ExitProcess(0);
    }
    return 0;
}

static void family_lifetime_callback(void) {
    com_mta();
    tid_reset();
    lc_done_ = CreateEventW(0, TRUE, FALSE, 0);
    HANDLE wd = CreateThread(0, 0, lc_watchdog, 0, 0, 0);
    // DestroyVoice from OnBufferEnd (documented as invalid).
    if (setup("lifetime-cb")) {
        VCB v;
        vcb_init(&v, 0);
        IXAudio2SourceVoice *s = src16(x_, 48000, &v.iface, 0);
        if (s) {
            v.destroy_on_end = s;
            XAUDIO2_BUFFER b;
            mkbuf(&b, silence_, 960, 1);
            M(s, SubmitSourceBuffer, &b, 0);
            mkbuf(&b, silence_, 960, 2);
            M(s, SubmitSourceBuffer, &b, 0);
            M(s, Start, 0, 0);
            LONGLONG t0 = qpc();
            while (!v.destroy_done && tenth_ms(qpc() - t0) < 30000)
                Sleep(5);
            obs("lifetime-cb-destroy-returned", "", v.destroy_done);
            obs("lifetime-cb-destroy-0.1ms", "", tenth_ms(v.destroy_ticks));
            Sleep(100);
            obs("lifetime-cb-calls-after-destroy", "", v.after_destroy);
            perf_counts("lifetime-cb-counts", x_);
        }
        teardown();
    }
    // The engine's last Release from OnProcessingPassEnd (documented as
    // invalid).
    IXAudio2 *y = engine();
    IXAudio2MasteringVoice *my = y ? master(y) : 0;
    if (my) {
        ECB e;
        ecb_init(&e, 0);
        M(y, RegisterForCallbacks, &e.iface);
        // The mastering voice is left: Release takes it with the engine.
        e.release_in_pass = y;
        LONGLONG t0 = qpc();
        while (!e.release_done && tenth_ms(qpc() - t0) < 30000)
            Sleep(5);
        obs("lifetime-cb-release-returned", "", e.release_done);
        obs("lifetime-cb-release-result", "", e.release_result);
        Sleep(100);
        obs("lifetime-cb-passes-after-release", "", e.after_release);
    } else if (y) {
        M(y, Release);
    }
    SetEvent(lc_done_);
    if (wd) {
        WaitForSingleObject(wd, 1000);
        CloseHandle(wd);
    }
    CoUninitialize();
}

// ------------------------------------------------------------ entry

void entry(void) {
    QueryPerformanceFrequency(&qf_);
    InitializeCriticalSection(&tidlock_);
    tr_init();
    make_tone();
    ole32_ = LoadLibraryW(L"ole32.dll");
    SetLastError(0);
    xa_ = LoadLibraryW(L"xaudio2_9.dll");
    obs("load-xaudio2_9", "", xa_ ? 0 : (long long)GetLastError());
    if (xa_) {
        create_ = (create_fn)(void *)GetProcAddress(xa_, "XAudio2Create");
        createv_ = (createv_fn)(void *)GetProcAddress(xa_, "XAudio2CreateWithVersionInfo");
    }
    if (fam("exports", family_exports) && fam("com", family_com) && fam("create", family_create) &&
        fam("mastering", family_mastering) &&
        fam("session", family_session) && fam("formats", family_formats) && fam("buffers", family_buffers) &&
        fam("callbacks", family_callbacks) && fam("opsets", family_opsets) && fam("params", family_params) &&
        fam("lifetime", family_lifetime) && fam("effects", family_effects) && fam("perf", family_perf) &&
        fam("adpcm2", family_adpcm2) && fam("matrix", family_matrix) && fam("filter", family_filter) &&
        fam("graph", family_graph) && fam("perf2", family_perf2) &&
        fam("x3daudio", family_x3daudio) && fam("custom-xapo", family_custom_xapo) &&
        fam("followup", family_followup) &&
        fam("lifetime-callback", family_lifetime_callback))
        out("observe done\n");
    ExitProcess(0);
}
