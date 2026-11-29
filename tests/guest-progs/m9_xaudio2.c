// level: kernel32-only
// cflags: -ffreestanding -fno-builtin -fms-extensions -D_WIN32_WINNT=0x0A00
//
// M9 Task 34 slices 3 and 4 (D550, D551, D552, D554, D556 to D558):
// XAudio2 2.9 through our xaudio2_9.dll over FAudio's core, self-checking
// (oracle = no: Wine's XAudio2 is not Windows'). Every expected value is
// Windows' answer from native run r1 of m9_xaudio2_probe (run 46284068247,
// docs/m9-evidence/task34-xaudio2-probe-r1-windows/, D554), native run r2
// of this program (run 46290147775, D557) or Microsoft's documentation as
// D556 and D558 cite it, except the lines marked [minwine], which check
// minwine's recorded differences or answers still to check, and are only
// observed natively.
//
// Case m9_xaudio2 runs it under the audio-loopback profile (D470, D476),
// inside the profile's own PipeWire instance, whose render default is
// `minwine test sink`. xtask records the sink's monitor and checks six
// tones, each at 0.5 (the program starts each at a fixed time after its
// own start, so their windows are apart):
// - tone: left 440 Hz and right 660 Hz for 1.5 s, one 16-bit stereo 48000
//   Hz source voice through the default mastering voice (the
//   stereo-to-stereo default matrix keeps each channel on its own);
// - route (at 3.3 s): right 550 Hz for 1 s, a full-scale mono source sent
//   to a stereo submix whose output matrix puts it on the right only and
//   whose volume is 0.5;
// - ratio (at 4.6 s): left 660 Hz for 1 s, a 440 Hz buffer at a frequency
//   ratio of 1.5, put on the left by its matrix;
// - opset (at 6.8 s): left 770 Hz and right 990 Hz for 1 s, a full-scale
//   stereo source whose Start and channel volumes of 0.5 wait in operation
//   set 5 until CommitChanges(5);
// - adpcm (at 9.4 s): right 330 Hz for 1 s, MS-ADPCM blocks of 512 samples
//   encoded here, put on the right by its matrix.
// Every other family plays silence.
//
// Families: nocom (D557: CreateMasteringVoice without COM, before the
// program initializes it), create, mastering, tone (with the callback order and threads
// of r1's `cb-sequence`, `cb-counts`, `cb-threads`), sequence (r1's buffer
// shape), buffers, control (StopEngine, Stop/Start, flush timing, GetState,
// DestroyVoice), lifetime (calls from callbacks), exit-thread (ExitThread
// in a callback, minwine only), the tone families route, ratio, opset and
// adpcm, and params (r1's `params`, `submix`, `lifetime` and `perf`
// answers); the process then ends from inside an
// engine callback with ExitProcess(failures). Each prints
// "<family>: ok" or one "FAIL <family> <what> <got>" line per failed check
// ("differs <family> <what> got <x> want <y>" natively), then "m9 xaudio2:
// pass|fail"; the exit code is the failures (at most 255). Pointers,
// thread ids and times are compared, never printed.
//
// Native mode (D496 item 2): without minwine's combase export
// `minwine_com_set_pump` the program prints "observe native yes" and
// observes the [minwine] lines. COM comes from llvm-mingw's xaudio2.h,
// whose slot order D554 found to be Windows'.

#include "k32.h"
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
#define PAT ((void *)(ULONG_PTR)0xccccccccccccccccull)
#define INVALID_CALL ((HRESULT)0x88960001)
#define NOT_INITIALIZED ((HRESULT)0x800401F0)
#ifndef XAUDIO2_NO_VIRTUAL_AUDIO_CLIENT
#define XAUDIO2_NO_VIRTUAL_AUDIO_CLIENT 0x10000
#endif

typedef HRESULT(WINAPI *create_fn)(IXAudio2 **, UINT32, XAUDIO2_PROCESSOR);
static create_fn create_;
typedef HRESULT(WINAPI *coinit_fn)(void *, DWORD);
static ULONGLONG t0_;

/// Wait until `ms` after the program's start (the tones' schedule).
static void at_ms(ULONGLONG ms) {
    while (GetTickCount64() - t0_ < ms)
        Sleep(1);
}

static const GUID iid_xa29 = {0x2b02e3cf, 0x2e0b, 0x4ec3, {0xbe, 0x45, 0x1b, 0x2a, 0x3f, 0xe7, 0x21, 0x0d}};
static const GUID iid_xa28 = {0x60d8dac8, 0x5aa1, 0x4e8e, {0xb5, 0x97, 0x2f, 0x5e, 0x28, 0x83, 0xd4, 0x84}};
static const GUID iid_unknown = {0, 0, 0, {0xC0, 0, 0, 0, 0, 0, 0, 0x46}};
static const GUID iid_ext = {0x84ac29bb, 0xd619, 0x44d2, {0xb1, 0x97, 0xe4, 0xac, 0xf7, 0xdf, 0x3e, 0xd6}};

static int failures, fam_failures, native_;
static const char *fam_;
static DWORD main_tid_;

static void begin(const char *fam) {
    fam_ = fam;
    fam_failures = 0;
}

static void chk(const char *what, long long got, long long want, int ok) {
    if (ok)
        return;
    failures++;
    fam_failures++;
    out(native_ ? "differs " : "FAIL ");
    out(fam_);
    out(" ");
    out(what);
    out(native_ ? " got " : " ");
    dec(got);
    if (native_) {
        out(" want ");
        dec(want);
    }
    out("\n");
}

static void eq(const char *what, long long got, long long want) {
    chk(what, got, want, got == want);
}

#define EQ(what, got, want) eq(what, (long long)(got), (long long)(want))
#define HR(what, got, want) eq(what, (long long)(unsigned)(got), (long long)(unsigned)(want))
#define YES(what, cond) eq(what, (cond) ? 1 : 0, 1)

static void end(void) {
    if (!fam_failures) {
        out(fam_);
        out(": ok\n");
    }
}

/// A [minwine] value: checked under minwine, observed natively.
static void mw(const char *what, long long got, long long want) {
    if (native_) {
        out("observe ");
        out(fam_);
        out(" ");
        out(what);
        out(" ");
        dec(got);
        out("\n");
    } else {
        EQ(what, got, want);
    }
}

// ------------------------------------------------------------ data

#define RATE 48000
#define TONE_FRAMES (RATE * 3 / 2)
static short tone_[2 * TONE_FRAMES];  // left 440 Hz, right 660 Hz, at 0.5, 1.5 s, 16-bit stereo
static short silence_[RATE];      // 1 s of silence
static short route_[RATE];        // 550 Hz, full scale, 1 s, mono
static short ratio_[RATE * 3 / 2];    // 440 Hz at 0.5, 1.5 s, mono
static short opset_[2 * RATE];    // left 770 Hz, right 990 Hz, full scale, 1 s
#define ADPCM_SPB 512
#define ADPCM_BLOCK 262             // (512 + 12) * 1 / 2
#define ADPCM_BLOCKS 94
static unsigned char adpcm_[ADPCM_BLOCK * ADPCM_BLOCKS];  // 330 Hz at 0.5, mono

static double sine(double x) {
    // Taylor series after reduction to [-pi, pi]; enough for 16 bits.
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

static void make_tone(void) {
    for (int i = 0; i < TONE_FRAMES; i++) {
        for (int c = 0; c < 2; c++) {
            double v = 0.5 * 32767 * sine(2 * 3.14159265358979323846 * (c ? 660.0 : 440.0) * i / RATE);
            tone_[2 * i + c] = (short)(v < 0 ? v - 0.5 : v + 0.5);
        }
    }
}

static short sample(double hz, double amp, int i) {
    double v = amp * 32767 * sine(2 * 3.14159265358979323846 * hz * i / RATE);
    return (short)(v < 0 ? v - 0.5 : v + 0.5);
}

// MS-ADPCM (D556): the standard coefficient and adaptation tables.
static const int adapt_[16] = {230, 230, 230, 230, 307, 409, 512, 614, 768, 614, 512, 409, 307, 230, 230, 230};
static const short coef_[14] = {256, 0, 512, -256, 0, 0, 192, 64, 240, 0, 460, -208, 392, -232};

/// One mono block of `x` (ADPCM_SPB samples) with predictor 1 (linear
/// extrapolation), each nibble the nearest step, decoded as a decoder does.
static void adpcm_block(const short *x, unsigned char *out) {
    int s2 = x[0], s1 = x[1];
    int d0 = x[2] - (2 * s1 - s2);
    int delta = (d0 < 0 ? -d0 : d0) / 4;
    if (delta < 16)
        delta = 16;
    out[0] = 1;
    out[1] = (unsigned char)delta, out[2] = (unsigned char)(delta >> 8);
    out[3] = (unsigned char)s1, out[4] = (unsigned char)(s1 >> 8);
    out[5] = (unsigned char)s2, out[6] = (unsigned char)(s2 >> 8);
    for (int i = 2; i < ADPCM_SPB; i++) {
        int pred = (s1 * coef_[2] + s2 * coef_[3]) / 256;
        int e = x[i] - pred;
        int n = (e >= 0 ? e + delta / 2 : e - delta / 2) / delta;
        n = n > 7 ? 7 : n < -8 ? -8 : n;
        int v = pred + n * delta;
        v = v > 32767 ? 32767 : v < -32768 ? -32768 : v;
        int nib = n & 15;
        delta = adapt_[nib] * delta / 256;
        if (delta < 16)
            delta = 16;
        s2 = s1;
        s1 = v;
        int k = 7 + (i - 2) / 2;
        if ((i - 2) % 2 == 0)
            out[k] = (unsigned char)(nib << 4);
        else
            out[k] |= (unsigned char)nib;
    }
}

static void make_signals(void) {
    for (int i = 0; i < RATE; i++) {
        route_[i] = sample(550, 1.0, i);
        opset_[2 * i] = sample(770, 1.0, i);
        opset_[2 * i + 1] = sample(990, 1.0, i);
    }
    for (int i = 0; i < RATE * 3 / 2; i++)
        ratio_[i] = sample(440, 0.5, i);
    static short a[ADPCM_SPB];
    for (int b = 0; b < ADPCM_BLOCKS; b++) {
        for (int i = 0; i < ADPCM_SPB; i++)
            a[i] = sample(330, 0.5, b * ADPCM_SPB + i);
        adpcm_block(a, adpcm_ + b * ADPCM_BLOCK);
    }
}

/// MS-ADPCM's format: `spb` samples per block, the formula's block align
/// unless `block` is given, the seven pairs.
typedef struct {
    WAVEFORMATEX wfx;
    WORD samples_per_block;
    WORD num_coef;
    short coef[14];
} Adpcm;

static void adpcm(Adpcm *a, WORD ch, WORD spb, WORD block) {
    memset(a, 0, sizeof *a);
    a->wfx.wFormatTag = WAVE_FORMAT_ADPCM;
    a->wfx.nChannels = ch;
    a->wfx.nSamplesPerSec = RATE;
    a->wfx.nBlockAlign = block ? block : (WORD)((spb + 12) * ch / 2);
    a->wfx.nAvgBytesPerSec = RATE * a->wfx.nBlockAlign / spb;
    a->wfx.wBitsPerSample = 4;
    a->wfx.cbSize = 32;
    a->samples_per_block = spb;
    a->num_coef = 7;
    for (int i = 0; i < 14; i++)
        a->coef[i] = coef_[i];
}

static WAVEFORMATEX pcm16(DWORD rate, WORD channels) {
    WAVEFORMATEX f;
    memset(&f, 0, sizeof f);
    f.wFormatTag = WAVE_FORMAT_PCM;
    f.nChannels = channels;
    f.nSamplesPerSec = rate;
    f.wBitsPerSample = 16;
    f.nBlockAlign = 2 * channels;
    f.nAvgBytesPerSec = rate * 2 * channels;
    return f;
}

static void mkbuf(XAUDIO2_BUFFER *b, const void *data, UINT32 bytes, UINT32 ctx) {
    memset(b, 0, sizeof *b);
    b->AudioBytes = bytes;
    b->pAudioData = (const BYTE *)data;
    b->pContext = (void *)(ULONG_PTR)ctx;
}

// ------------------------------------------------------------ callbacks

/// One callback as recorded: its kind, argument, thread and the engine's
/// pass count at the call.
typedef struct {
    char kind;  // P pass start, E pass end, v vps, w vpe, b bs, e be, l le, s se, x error
    long long arg;
    DWORD tid;
    LONG pass;
} Ev;

#define MAX_EV 8192
static Ev ev_[MAX_EV];
static volatile LONG nev_, on_;
static volatile LONG pass_;

static void rec(char kind, long long arg) {
    if (!on_)
        return;
    LONG i = InterlockedIncrement(&nev_) - 1;
    if (i < MAX_EV) {
        ev_[i].kind = kind;
        ev_[i].arg = arg;
        ev_[i].tid = GetCurrentThreadId();
        ev_[i].pass = pass_;
    }
}

/// Start a new recording (1) or stop the current one (0), keeping it.
static void rec_reset(int on) {
    on_ = 0;
    if (on) {
        nev_ = 0;
        on_ = 1;
    }
}

typedef struct {
    IXAudio2VoiceCallback iface;
    volatile LONG buf_end, stream_end, calls, after_destroy, destroyed;
    IXAudio2SourceVoice *destroy_on_end;
    HANDLE ended;
    int exit_thread_on_end;
} VCB;

static VCB *vcb(IXAudio2VoiceCallback *i) {
    return (VCB *)i;
}
static void count(VCB *v) {
    InterlockedIncrement(&v->calls);
    if (v->destroyed)
        InterlockedIncrement(&v->after_destroy);
}
static void STDMETHODCALLTYPE v_ps(IXAudio2VoiceCallback *i, UINT32 bytes) {
    count(vcb(i));
    rec('v', bytes);
}
static void STDMETHODCALLTYPE v_pe(IXAudio2VoiceCallback *i) {
    count(vcb(i));
    rec('w', 0);
}
static void STDMETHODCALLTYPE v_se(IXAudio2VoiceCallback *i) {
    count(vcb(i));
    InterlockedIncrement(&vcb(i)->stream_end);
    rec('s', 0);
    if (vcb(i)->ended)
        SetEvent(vcb(i)->ended);
}
static void STDMETHODCALLTYPE v_bs(IXAudio2VoiceCallback *i, void *ctx) {
    count(vcb(i));
    rec('b', (long long)(ULONG_PTR)ctx);
}
static void STDMETHODCALLTYPE v_be(IXAudio2VoiceCallback *i, void *ctx) {
    VCB *v = vcb(i);
    count(v);
    InterlockedIncrement(&v->buf_end);
    rec('e', (long long)(ULONG_PTR)ctx);
    if (v->exit_thread_on_end)
        ExitThread(7);
    if (v->destroy_on_end) {
        IXAudio2SourceVoice *s = v->destroy_on_end;
        v->destroy_on_end = 0;
        M(s, DestroyVoice);
        v->destroyed = 1;
    }
}
static void STDMETHODCALLTYPE v_le(IXAudio2VoiceCallback *i, void *ctx) {
    count(vcb(i));
    rec('l', (long long)(ULONG_PTR)ctx);
}
static void STDMETHODCALLTYPE v_err(IXAudio2VoiceCallback *i, void *ctx, HRESULT e) {
    count(vcb(i));
    rec('x', (unsigned)e);
    (void)ctx;
}
static IXAudio2VoiceCallbackVtbl vcb_vt_ = {v_ps, v_pe, v_se, v_bs, v_be, v_le, v_err};

static void vcb_init(VCB *v) {
    memset(v, 0, sizeof *v);
    v->iface.lpVtbl = &vcb_vt_;
}

typedef struct {
    IXAudio2EngineCallback iface;
    volatile LONG starts, ends, release_done, release_result, after_release, register_hr, register_in_pass;
    UINT exit_process_with;  // non-zero: ExitProcess(exit_process_with - 1) from OnProcessingPassEnd
    IXAudio2 *release_in_pass, *engine;
} ECB;

static ECB *ecb(IXAudio2EngineCallback *i) {
    return (ECB *)i;
}
static void STDMETHODCALLTYPE e_ps(IXAudio2EngineCallback *i) {
    ECB *e = ecb(i);
    if (e->release_done)
        InterlockedIncrement(&e->after_release);
    pass_ = InterlockedIncrement(&e->starts);
    rec('P', 0);
    if (e->register_in_pass == 1 && e->engine) {
        e->register_in_pass = 2;
        e->register_hr = M(e->engine, RegisterForCallbacks, i);
    }
}
static void STDMETHODCALLTYPE e_pe(IXAudio2EngineCallback *i) {
    ECB *e = ecb(i);
    InterlockedIncrement(&e->ends);
    rec('E', 0);
    if (e->exit_process_with)
        ExitProcess(e->exit_process_with - 1);
    if (e->release_in_pass) {
        IXAudio2 *x = e->release_in_pass;
        e->release_in_pass = 0;
        e->release_result = (LONG)M(x, Release);
        e->release_done = 1;
    }
}
static void STDMETHODCALLTYPE e_err(IXAudio2EngineCallback *i, HRESULT h) {
    (void)i;
    rec('x', (unsigned)h);
}
static IXAudio2EngineCallbackVtbl ecb_vt_ = {e_ps, e_pe, e_err};

static void ecb_init(ECB *e) {
    memset(e, 0, sizeof *e);
    e->iface.lpVtbl = &ecb_vt_;
}

// ------------------------------------------------------------ helpers

static IXAudio2 *engine(void) {
    IXAudio2 *x = 0;
    if (create_(&x, 0, XAUDIO2_DEFAULT_PROCESSOR) != S_OK)
        return 0;
    return x;
}

static IXAudio2MasteringVoice *master(IXAudio2 *x) {
    IXAudio2MasteringVoice *m = 0;
    if (M(x, CreateMasteringVoice, &m, 0, 0, 0, 0, 0, AudioCategory_GameEffects) != S_OK)
        return 0;
    return m;
}

static IXAudio2SourceVoice *src16(IXAudio2 *x, IXAudio2VoiceCallback *cb, WORD channels) {
    WAVEFORMATEX f = pcm16(RATE, channels);
    IXAudio2SourceVoice *s = 0;
    if (M(x, CreateSourceVoice, &s, &f, 0, XAUDIO2_DEFAULT_FREQ_RATIO, cb, 0, 0) != S_OK)
        return 0;
    return s;
}

static long wait_for(volatile LONG *v, LONG want, int ms) {
    for (int t = 0; t < ms && *v < want; t++)
        Sleep(1);
    return *v;
}

/// The recorded events' sequence checks shared by tone and sequence: every
/// complete pass is P E, or P v ... w E once the voice runs; a pass's
/// callbacks share its thread, which is never the program's. Returns the
/// number of complete passes seen.
static int check_passes(const char *what) {
    LONG n = nev_ < MAX_EV ? nev_ : MAX_EV;
    int i = 0, passes = 0, bad_order = 0, bad_thread = 0, on_main = 0;
    while (i < n && ev_[i].kind != 'P')
        i++;
    while (i < n) {
        int j = i + 1;
        while (j < n && ev_[j].kind != 'E' && ev_[j].kind != 'P')
            j++;
        if (j >= n || ev_[j].kind != 'E')
            break;  // the last pass is incomplete
        // ev_[i] is P, ev_[j] is E.
        if (j > i + 1) {
            if (ev_[i + 1].kind != 'v' || ev_[j - 1].kind != 'w')
                bad_order++;
            for (int k = i + 2; k < j - 1; k++)
                if (ev_[k].kind == 'v' || ev_[k].kind == 'w' || ev_[k].kind == 'x')
                    bad_order++;
        }
        for (int k = i; k <= j; k++) {
            if (ev_[k].tid != ev_[i].tid)
                bad_thread++;
            if (ev_[k].tid == main_tid_)
                on_main++;
        }
        passes++;
        i = j + 1;
    }
    (void)what;
    EQ("pass-order", bad_order, 0);
    EQ("pass-one-thread", bad_thread, 0);
    EQ("callbacks-on-caller", on_main, 0);
    return passes;
}

/// The index of the `nth` (0-based) event of `kind` with `arg` (-1 any).
static int find(char kind, long long arg, int nth) {
    LONG n = nev_ < MAX_EV ? nev_ : MAX_EV;
    for (int i = 0; i < n; i++)
        if (ev_[i].kind == kind && (arg < 0 || ev_[i].arg == arg) && nth-- == 0)
            return i;
    return -1;
}

static int count_kind(char kind) {
    LONG n = nev_ < MAX_EV ? nev_ : MAX_EV;
    int c = 0;
    for (int i = 0; i < n; i++)
        c += ev_[i].kind == kind;
    return c;
}

// ------------------------------------------------------------ families

static void family_create(void) {
    begin("create");
    IXAudio2 *x = PAT;
    HR("flags-novirtual", create_(&x, XAUDIO2_NO_VIRTUAL_AUDIO_CLIENT, XAUDIO2_DEFAULT_PROCESSOR), INVALID_CALL);
    YES("flags-novirtual-untouched", x == PAT);
    HR("flags-high", create_(&x, 0x80000000u, XAUDIO2_DEFAULT_PROCESSOR), INVALID_CALL);
    HR("null-out", create_(0, 0, XAUDIO2_DEFAULT_PROCESSOR), INVALID_CALL);
    x = 0;
    HR("flags-debug", create_(&x, 1, XAUDIO2_DEFAULT_PROCESSOR), S_OK);
    if (x)
        EQ("debug-release", M(x, Release), 0);
    x = 0;
    HR("proc-1", create_(&x, 0, 1), S_OK);
    if (!x) {
        end();
        return;
    }
    IUnknown *u = PAT;
    HR("qi-29", M(x, QueryInterface, &iid_xa29, (void **)&u), S_OK);
    YES("qi-29-same", u == (IUnknown *)x);
    if (u && u != PAT)
        M(u, Release);
    u = PAT;
    HR("qi-unknown", M(x, QueryInterface, &iid_unknown, (void **)&u), S_OK);
    YES("qi-unknown-other", u != PAT && u != (IUnknown *)x && u);
    if (u && u != PAT) {
        EQ("unknown-addref", M(u, AddRef), 3);
        EQ("unknown-release", M(u, Release), 2);
        M(u, Release);
    }
    u = PAT;
    HR("qi-28", M(x, QueryInterface, &iid_xa28, (void **)&u), E_NOINTERFACE);
    YES("qi-28-null", u == 0);
    HR("qi-null-out", M(x, QueryInterface, &iid_xa29, 0), INVALID_CALL);
    IXAudio2Extension *e = 0;
    HR("qi-extension", M(x, QueryInterface, &iid_ext, (void **)&e), S_OK);
    YES("qi-extension-other", e && (void *)e != (void *)x);
    if (e) {
        UINT32 num = 0, den = 0;
        M(e, GetProcessingQuantum, &num, &den);
        EQ("quantum-num", num, 1);
        EQ("quantum-den", den, 100);
        XAUDIO2_PROCESSOR p = 0xcccc;
        M(e, GetProcessor, &p);
        EQ("processor", p, 1);
        M(e, Release);
    }
    EQ("addref", M(x, AddRef), 2);
    EQ("addref2", M(x, AddRef), 3);
    EQ("release", M(x, Release), 2);
    EQ("release2", M(x, Release), 1);
    HR("register-null", M(x, RegisterForCallbacks, 0), INVALID_CALL);
    ECB c;
    ecb_init(&c);
    HR("register", M(x, RegisterForCallbacks, &c.iface), S_OK);
    HR("register-again", M(x, RegisterForCallbacks, &c.iface), S_OK);
    Sleep(50);
    EQ("passes-no-master", c.starts, 0);
    M(x, StopEngine);
    HR("start-no-master", M(x, StartEngine), S_OK);
    M(x, UnregisterForCallbacks, &c.iface);
    M(x, UnregisterForCallbacks, 0);
    HR("commit-no-master", M(x, CommitChanges, XAUDIO2_COMMIT_ALL), S_OK);
    EQ("final", M(x, Release), 0);
    end();
}

static void family_mastering(void) {
    begin("mastering");
    IXAudio2 *x = engine();
    if (!x) {
        EQ("engine", 0, 1);
        end();
        return;
    }
    IXAudio2MasteringVoice *m = PAT;
    HR("default", M(x, CreateMasteringVoice, &m, 0, 0, 0, 0, 0, AudioCategory_GameEffects), S_OK);
    if (m && m != PAT) {
        XAUDIO2_VOICE_DETAILS d;
        memset(&d, 0xcc, sizeof d);
        M(m, GetVoiceDetails, &d);
        EQ("default-flags", d.CreationFlags, 0x20000);
        EQ("default-active", d.ActiveFlags, 0x20000);
        if (!native_) {
            // The test sink's mix format.
            EQ("default-channels", d.InputChannels, 2);
            EQ("default-rate", d.InputSampleRate, 48000);
        }
        DWORD mask = 0xcccc;
        HR("mask", M(m, GetChannelMask, &mask), S_OK);
        if (d.InputChannels == 2)
            EQ("mask-stereo", mask, 3);
        IXAudio2MasteringVoice *m2 = PAT;
        HR("second", M(x, CreateMasteringVoice, &m2, 0, 0, 0, 0, 0, AudioCategory_GameEffects), INVALID_CALL);
        YES("second-untouched", m2 == PAT);
        M(m, GetVoiceDetails, 0);
        M(m, DestroyVoice);
    }
    m = PAT;
    HR("flags-1", M(x, CreateMasteringVoice, &m, 0, 0, 1, 0, 0, AudioCategory_GameEffects), INVALID_CALL);
    HR("ch-65", M(x, CreateMasteringVoice, &m, 65, 48000, 0, 0, 0, AudioCategory_GameEffects), INVALID_CALL);
    HR("rate-999", M(x, CreateMasteringVoice, &m, 2, 999, 0, 0, 0, AudioCategory_GameEffects), INVALID_CALL);
    HR("rate-200100", M(x, CreateMasteringVoice, &m, 2, 200100, 0, 0, 0, AudioCategory_GameEffects), INVALID_CALL);
    HR("cat-bad", M(x, CreateMasteringVoice, &m, 0, 0, 0, 0, 0, (AUDIO_STREAM_CATEGORY)0xff), E_INVALIDARG);
    HR("text-id", M(x, CreateMasteringVoice, &m, 0, 0, 0, L"xyz", 0, AudioCategory_GameEffects), E_INVALIDARG);
    HR("empty-id", M(x, CreateMasteringVoice, &m, 0, 0, 0, L"", 0, AudioCategory_GameEffects), E_INVALIDARG);
    HR("bogus-id",
       M(x, CreateMasteringVoice, &m, 0, 0, 0, L"{0.0.0.00000000}.{00000000-0000-0000-0000-000000000000}", 0,
         AudioCategory_GameEffects),
       0x80070490);
    YES("refused-untouched", m == PAT);
    HR("null-out", M(x, CreateMasteringVoice, 0, 0, 0, 0, 0, 0, AudioCategory_GameEffects), INVALID_CALL);
    static const struct {
        const char *n;
        UINT32 ch, rate, flags, want_rate, want_mask, want_flags;
    } cases[] = {
        {"ch1-44101", 1, 44101, 0, 44100, 0x4, 0x20000},
        {"ch6-22050", 6, 22050, 0, 22100, 0x60f, 0x20000},
        {"novirtual", 2, 48000, XAUDIO2_NO_VIRTUAL_AUDIO_CLIENT, 48000, 0x3, 0},
    };
    for (unsigned i = 0; i < sizeof cases / sizeof cases[0]; i++) {
        IXAudio2MasteringVoice *v = 0;
        HRESULT h =
            M(x, CreateMasteringVoice, &v, cases[i].ch, cases[i].rate, cases[i].flags, 0, 0, AudioCategory_GameEffects);
        HR(cases[i].n, h, S_OK);
        if (h != S_OK || !v)
            continue;
        XAUDIO2_VOICE_DETAILS d;
        M(v, GetVoiceDetails, &d);
        EQ(cases[i].n, d.InputSampleRate, cases[i].want_rate);
        EQ(cases[i].n, d.InputChannels, cases[i].ch);
        EQ(cases[i].n, d.CreationFlags, cases[i].want_flags);
        DWORD mask = 0;
        M(v, GetChannelMask, &mask);
        EQ(cases[i].n, mask, cases[i].want_mask);
        M(v, DestroyVoice);
    }
    EQ("release", M(x, Release), 0);
    end();
}

/// The tones: 1.5 s, left 440 Hz and right 660 Hz at 0.5, one stereo
/// buffer with END_OF_STREAM; the
/// callbacks' order and threads (r1 `cb-sequence`, `cb-threads`).
static void family_tone(void) {
    begin("tone");
    IXAudio2 *x = engine();
    IXAudio2MasteringVoice *m = x ? master(x) : 0;
    if (!m) {
        EQ("setup", 0, 1);
        if (x)
            M(x, Release);
        end();
        return;
    }
    ECB c;
    ecb_init(&c);
    M(x, RegisterForCallbacks, &c.iface);
    VCB v;
    vcb_init(&v);
    v.ended = CreateEventW(0, TRUE, FALSE, 0);
    IXAudio2SourceVoice *s = src16(x, &v.iface, 2);
    if (!s) {
        EQ("source", 0, 1);
    } else {
        XAUDIO2_BUFFER b;
        mkbuf(&b, tone_, sizeof tone_, 1);
        b.Flags = XAUDIO2_END_OF_STREAM;
        HR("submit", M(s, SubmitSourceBuffer, &b, 0), S_OK);
        XAUDIO2_VOICE_STATE st;
        memset(&st, 0xcc, sizeof st);
        M(s, GetState, &st, 0);
        EQ("state-queued", st.BuffersQueued, 1);
        EQ("state-ctx", (ULONG_PTR)st.pCurrentBufferContext, 1);
        EQ("state-played", st.SamplesPlayed, 0);
        Sleep(30);
        EQ("calls-before-start", v.calls, 0);
        rec_reset(1);
        HR("start", M(s, Start, 0, XAUDIO2_COMMIT_NOW), S_OK);
        DWORD w = WaitForSingleObject(v.ended, 5000);
        EQ("stream-end", w, WAIT_OBJECT_0);
        Sleep(100);
        rec_reset(0);
        check_passes("tone");
        EQ("bs", count_kind('b'), 1);
        EQ("be", count_kind('e'), 1);
        EQ("se", count_kind('s'), 1);
        EQ("le", count_kind('l'), 0);
        EQ("errors", count_kind('x'), 0);
        int bs = find('b', 1, 0), be = find('e', 1, 0), se = find('s', -1, 0);
        YES("bs-before-be", bs >= 0 && be > bs);
        YES("se-after-be", se > be && be >= 0);
        YES("se-in-be-pass", se >= 0 && be >= 0 && ev_[se].pass == ev_[be].pass);
        int first_v = find('v', -1, 0);
        EQ("first-bytes-required", first_v >= 0 ? ev_[first_v].arg : -1, 0);
        int vs = count_kind('v');
        int last_v = find('v', -1, vs - 1);
        YES("bytes-after-end", last_v > se);
        // One quantum of 16-bit stereo: 480 frames of 4 bytes (r1: 960 for
        // mono, `cb-last-bytes-required`).
        EQ("bytes-required-empty", last_v >= 0 ? ev_[last_v].arg : -1, 1920);
        EQ("vps-vpe", count_kind('v') - count_kind('w') <= 1 && count_kind('w') - count_kind('v') <= 1, 1);
        memset(&st, 0xcc, sizeof st);
        M(s, GetState, &st, 0);
        EQ("state-after-end-queued", st.BuffersQueued, 0);
        EQ("state-after-end-ctx", (ULONG_PTR)st.pCurrentBufferContext, 0);
        EQ("state-after-end-played", st.SamplesPlayed, 0);
        M(s, DestroyVoice);
    }
    M(x, UnregisterForCallbacks, &c.iface);
    M(m, DestroyVoice);
    EQ("release", M(x, Release), 0);
    CloseHandle(v.ended);
    end();
}

/// r1's buffer shape (silence): a buffer of ten quanta, then one of five
/// quanta played three times with END_OF_STREAM.
static void family_sequence(void) {
    begin("sequence");
    IXAudio2 *x = engine();
    IXAudio2MasteringVoice *m = x ? master(x) : 0;
    ECB c;
    ecb_init(&c);
    VCB v;
    vcb_init(&v);
    v.ended = CreateEventW(0, TRUE, FALSE, 0);
    IXAudio2SourceVoice *s = m ? src16(x, &v.iface, 1) : 0;
    if (!s) {
        EQ("setup", 0, 1);
    } else {
        M(x, RegisterForCallbacks, &c.iface);
        XAUDIO2_BUFFER b1, b2;
        mkbuf(&b1, silence_, 9600, 1);
        mkbuf(&b2, silence_, 4800, 2);
        b2.LoopCount = 2;
        b2.Flags = XAUDIO2_END_OF_STREAM;
        M(s, SubmitSourceBuffer, &b1, 0);
        M(s, SubmitSourceBuffer, &b2, 0);
        rec_reset(1);
        M(s, Start, 0, XAUDIO2_COMMIT_NOW);
        EQ("stream-end", WaitForSingleObject(v.ended, 3000), WAIT_OBJECT_0);
        Sleep(50);
        rec_reset(0);
        check_passes("sequence");
        EQ("bs", count_kind('b'), 2);
        EQ("be", count_kind('e'), 2);
        EQ("le", count_kind('l'), 2);
        EQ("se", count_kind('s'), 1);
        int bs1 = find('b', 1, 0), be1 = find('e', 1, 0), bs2 = find('b', 2, 0), be2 = find('e', 2, 0);
        int le1 = find('l', 2, 0), le2 = find('l', 2, 1), se = find('s', -1, 0);
        YES("order", bs1 >= 0 && bs1 < be1 && be1 < bs2 && bs2 < le1 && le1 < le2 && le2 < be2 && be2 < se);
        if (bs1 >= 0 && be1 >= 0 && bs2 >= 0 && le1 >= 0 && le2 >= 0 && be2 >= 0) {
            // Windows (r1): be:1#10, bs:2#11, le#15, le#20, be:2#25: the
            // passes after bs:1's pass. minwine ends a buffer that ends on
            // a pass boundary one pass later (D554 item 9).
            mw("be1-pass", ev_[be1].pass - ev_[bs1].pass, 10);
            mw("bs2-pass", ev_[bs2].pass - ev_[bs1].pass, 10);
            EQ("le-spacing", ev_[le2].pass - ev_[le1].pass, 5);
            EQ("se-in-be2-pass", ev_[se].pass == ev_[be2].pass, 1);
        }
        M(s, DestroyVoice);
        M(x, UnregisterForCallbacks, &c.iface);
    }
    if (m)
        M(m, DestroyVoice);
    if (x)
        M(x, Release);
    CloseHandle(v.ended);
    end();
}

static void family_buffers(void) {
    begin("buffers");
    IXAudio2 *x = engine();
    IXAudio2MasteringVoice *m = x ? master(x) : 0;
    IXAudio2SourceVoice *s = m ? src16(x, 0, 1) : 0;
    if (!s) {
        EQ("setup", 0, 1);
    } else {
        XAUDIO2_VOICE_STATE st;
        memset(&st, 0xcc, sizeof st);
        M(s, GetState, &st, 0);
        EQ("fresh-ctx", (ULONG_PTR)st.pCurrentBufferContext, 0);
        EQ("fresh-queued", st.BuffersQueued, 0);
        EQ("fresh-played", st.SamplesPlayed, 0);
        XAUDIO2_BUFFER b;
        int ok = 0;
        HRESULT last = S_OK;
        for (int i = 0; i < 80; i++) {
            mkbuf(&b, silence_, 960, (UINT32)(i + 1));
            last = M(s, SubmitSourceBuffer, &b, 0);
            if (last != S_OK)
                break;
            ok++;
        }
        EQ("queue-limit", ok, 64);
        HR("queue-limit-next", last, INVALID_CALL);
        memset(&st, 0xcc, sizeof st);
        M(s, GetState, &st, XAUDIO2_VOICE_NOSAMPLESPLAYED);
        EQ("full-ctx", (ULONG_PTR)st.pCurrentBufferContext, 1);
        EQ("full-queued", st.BuffersQueued, 64);
        YES("full-nosamples-untouched", st.SamplesPlayed == 0xccccccccccccccccull);
        HR("flush", M(s, FlushSourceBuffers), S_OK);
        Sleep(60);
        M(s, GetState, &st, 0);
        EQ("after-flush-queued", st.BuffersQueued, 0);
        static const struct {
            const char *n;
            UINT32 bytes, flags, pb, pl, lb, ll, lc;
            int null_data;
            HRESULT want;
        } r[] = {
            {"bytes-0", 0, 0, 0, 0, 0, 0, 0, 0, INVALID_CALL},
            {"null-data", 960, 0, 0, 0, 0, 0, 0, 1, INVALID_CALL},
            {"bytes-odd", 3, 0, 0, 0, 0, 0, 0, 0, INVALID_CALL},
            {"flags-1", 960, 1, 0, 0, 0, 0, 0, 0, INVALID_CALL},
            {"play-0-480", 960, 0, 0, 480, 0, 0, 0, 0, S_OK},
            {"play-0-481", 960, 0, 0, 481, 0, 0, 0, 0, INVALID_CALL},
            {"play-480-0", 960, 0, 480, 0, 0, 0, 0, 0, INVALID_CALL},
            {"loop-no-count", 960, 0, 0, 0, 10, 0, 0, 0, INVALID_CALL},
            {"loop-255", 960, 0, 0, 0, 0, 0, 255, 0, S_OK},
            {"loop-256", 960, 0, 0, 0, 0, 0, 256, 0, INVALID_CALL},
            {"loop-before-play", 960, 0, 100, 200, 50, 100, 1, 0, S_OK},
            {"loop-end-at-play", 960, 0, 100, 200, 0, 100, 1, 0, INVALID_CALL},
        };
        for (unsigned i = 0; i < sizeof r / sizeof r[0]; i++) {
            mkbuf(&b, r[i].null_data ? 0 : silence_, r[i].bytes, 200 + i);
            b.Flags = r[i].flags;
            b.PlayBegin = r[i].pb;
            b.PlayLength = r[i].pl;
            b.LoopBegin = r[i].lb;
            b.LoopLength = r[i].ll;
            b.LoopCount = r[i].lc;
            HR(r[i].n, M(s, SubmitSourceBuffer, &b, 0), r[i].want);
        }
        HR("null-buffer", M(s, SubmitSourceBuffer, 0, 0), INVALID_CALL);
        HR("stop-badflag", M(s, Stop, 1, XAUDIO2_COMMIT_NOW), INVALID_CALL);
        HR("stop-tails", M(s, Stop, XAUDIO2_PLAY_TAILS, XAUDIO2_COMMIT_NOW), S_OK);
        HR("start-badflag", M(s, Start, 1, XAUDIO2_COMMIT_NOW), INVALID_CALL);
        HR("discontinuity", M(s, Discontinuity), S_OK);
        HR("exitloop", M(s, ExitLoop, XAUDIO2_COMMIT_NOW), S_OK);
        M(s, FlushSourceBuffers);
        Sleep(30);
        M(s, DestroyVoice);
    }
    if (m)
        M(m, DestroyVoice);
    if (x)
        M(x, Release);
    end();
}

/// StopEngine, flush timing (r1 `cb-flush-stopped-*`), DestroyVoice and
/// RegisterForCallbacks from a callback.
static void family_control(void) {
    begin("control");
    IXAudio2 *x = engine();
    IXAudio2MasteringVoice *m = x ? master(x) : 0;
    ECB c;
    ecb_init(&c);
    VCB v;
    vcb_init(&v);
    IXAudio2SourceVoice *s = m ? src16(x, &v.iface, 1) : 0;
    if (!s) {
        EQ("setup", 0, 1);
    } else {
        M(x, RegisterForCallbacks, &c.iface);
        YES("passes", wait_for(&c.starts, 3, 1000) >= 3);
        M(x, StopEngine);
        Sleep(30);
        LONG ps = c.starts;
        Sleep(100);
        EQ("after-stop-engine", c.starts - ps, 0);
        HR("start-engine", M(x, StartEngine), S_OK);
        YES("after-start-engine", wait_for(&c.starts, ps + 3, 1000) >= ps + 3);
        // Flushed buffers of a stopped voice end in a later pass, on the
        // engine's thread, together.
        XAUDIO2_BUFFER b;
        mkbuf(&b, silence_, 9600, 3);
        M(s, SubmitSourceBuffer, &b, 0);
        mkbuf(&b, silence_, 9600, 4);
        M(s, SubmitSourceBuffer, &b, 0);
        rec_reset(1);
        LONG be = v.buf_end;
        HR("flush-stopped", M(s, FlushSourceBuffers), S_OK);
        EQ("flush-ends-at-return", v.buf_end - be, 0);
        wait_for(&v.buf_end, be + 2, 200);
        rec_reset(0);
        EQ("flush-ends-later", v.buf_end - be, 2);
        int e3 = find('e', 3, 0), e4 = find('e', 4, 0);
        YES("flush-same-pass", e3 >= 0 && e4 > e3 && ev_[e3].pass == ev_[e4].pass);
        YES("flush-not-caller", e3 >= 0 && ev_[e3].tid != main_tid_);
        // DestroyVoice: no callback after it returns.
        M(s, Start, 0, XAUDIO2_COMMIT_NOW);
        Sleep(30);
        M(s, DestroyVoice);
        LONG calls = v.calls;
        Sleep(60);
        EQ("calls-after-destroy", v.calls - calls, 0);
        M(x, UnregisterForCallbacks, &c.iface);
        ps = c.starts;
        Sleep(50);
        EQ("passes-after-unregister", c.starts - ps, 0);
        ECB c2;
        ecb_init(&c2);
        c2.engine = x;
        c2.register_in_pass = 1;
        M(x, RegisterForCallbacks, &c2.iface);
        wait_for(&c2.register_in_pass, 2, 1000);
        Sleep(20);
        HR("register-in-callback", c2.register_hr, INVALID_CALL);
        M(x, UnregisterForCallbacks, &c2.iface);
    }
    if (m)
        M(m, DestroyVoice);
    if (x)
        M(x, Release);
    end();
}

/// DestroyVoice from OnBufferEnd, the engine's last Release from
/// OnProcessingPassEnd (r1 `lifetime-callback`).
static void family_lifetime(void) {
    begin("lifetime");
    IXAudio2 *x = engine();
    IXAudio2MasteringVoice *m = x ? master(x) : 0;
    VCB v;
    vcb_init(&v);
    IXAudio2SourceVoice *s = m ? src16(x, &v.iface, 1) : 0;
    if (!s) {
        EQ("setup", 0, 1);
    } else {
        v.destroy_on_end = s;
        XAUDIO2_BUFFER b;
        mkbuf(&b, silence_, 960, 1);
        M(s, SubmitSourceBuffer, &b, 0);
        mkbuf(&b, silence_, 960, 2);
        M(s, SubmitSourceBuffer, &b, 0);
        M(s, Start, 0, 0);
        YES("destroy-returned", wait_for(&v.destroyed, 1, 3000) == 1);
        Sleep(100);
        // Windows keeps calling the voice (r1: 31 calls); minwine destroys
        // it after the pass (D554 item 9).
        mw("calls-after-destroy", v.after_destroy, 0);
    }
    if (m)
        M(m, DestroyVoice);
    if (x)
        M(x, Release);
    IXAudio2 *y = engine();
    IXAudio2MasteringVoice *my = y ? master(y) : 0;
    if (!my) {
        EQ("setup-2", 0, 1);
        if (y)
            M(y, Release);
    } else {
        ECB e;
        ecb_init(&e);
        M(y, RegisterForCallbacks, &e.iface);
        e.release_in_pass = y;
        YES("release-returned", wait_for(&e.release_done, 1, 3000) == 1);
        EQ("release-result", e.release_result, 0);
        Sleep(100);
        EQ("passes-after-release", e.after_release, 0);
    }
    end();
}

/// [minwine] ExitThread inside a voice callback ends the engine thread
/// (operation 115's PASS leaves with the thread's exit): no pass after it,
/// and the engine's Release still ends the engine. Not run natively:
/// ending XAudio2's own thread is not something Windows documents.
static void family_exit_thread(void) {
    begin("exit-thread");
    if (native_) {
        out("observe exit-thread skipped\n");
        return;
    }
    IXAudio2 *x = engine();
    IXAudio2MasteringVoice *m = x ? master(x) : 0;
    ECB c;
    ecb_init(&c);
    VCB v;
    vcb_init(&v);
    IXAudio2SourceVoice *s = m ? src16(x, &v.iface, 1) : 0;
    if (!s) {
        EQ("setup", 0, 1);
        if (x)
            M(x, Release);
        end();
        return;
    }
    M(x, RegisterForCallbacks, &c.iface);
    v.exit_thread_on_end = 1;
    XAUDIO2_BUFFER b;
    mkbuf(&b, silence_, 960, 1);
    M(s, SubmitSourceBuffer, &b, 0);
    M(s, Start, 0, 0);
    YES("buffer-end", wait_for(&v.buf_end, 1, 3000) == 1);
    Sleep(50);
    LONG ps = c.starts;
    Sleep(100);
    EQ("passes-after-exit", c.starts - ps, 0);
    EQ("release", M(x, Release), 0);
    end();
}

/// ExitProcess inside an engine callback ends the process with its code
/// (operation 115's PASS leaves with the process's exit); the program's
/// verdict is that code. If the process outlives it, the family fails.
static void exit_in_callback(void) {
    IXAudio2 *x = engine();
    IXAudio2MasteringVoice *m = x ? master(x) : 0;
    static ECB c;
    ecb_init(&c);
    c.exit_process_with = (UINT)(failures > 255 ? 255 : failures) + 1;
    if (m)
        M(x, RegisterForCallbacks, &c.iface);
    Sleep(3000);
    out("FAIL exit-in-callback the process outlived ExitProcess in OnProcessingPassEnd\n");
    ExitProcess(255);
}


// ------------------------------------------------------------ slice 4

/// The tones' start times after the program's start (ms).
#define T_ROUTE 3300
#define T_RATIO 4600
#define T_OPSET 6800
#define T_ADPCM 9400

/// D557: CreateMasteringVoice on a thread without COM answers
/// CO_E_NOTINITIALIZED after the flags, channels and rate and before the
/// category (native run r2); then this thread joins the MTA.
static void family_nocom(coinit_fn coinit) {
    begin("nocom");
    IXAudio2 *x = engine();
    if (!x) {
        EQ("engine", 0, 1);
    } else {
        IXAudio2MasteringVoice *m = PAT;
        HR("flags-1", M(x, CreateMasteringVoice, &m, 0, 0, 1, 0, 0, AudioCategory_GameEffects), INVALID_CALL);
        HR("rate-999", M(x, CreateMasteringVoice, &m, 2, 999, 0, 0, 0, AudioCategory_GameEffects), INVALID_CALL);
        HR("default", M(x, CreateMasteringVoice, &m, 0, 0, 0, 0, 0, AudioCategory_GameEffects), NOT_INITIALIZED);
        HR("cat-bad", M(x, CreateMasteringVoice, &m, 0, 0, 0, 0, 0, (AUDIO_STREAM_CATEGORY)0xff), NOT_INITIALIZED);
        HR("text-id", M(x, CreateMasteringVoice, &m, 0, 0, 0, L"xyz", 0, AudioCategory_GameEffects), NOT_INITIALIZED);
        YES("untouched", m == PAT);
        EQ("release", M(x, Release), 0);
    }
    HR("coinit", coinit ? coinit(0, COINIT_MULTITHREADED) : E_FAIL, S_OK);
    end();
}

static void perf(IXAudio2 *x, XAUDIO2_PERFORMANCE_DATA *p) {
    memset(p, 0xcc, sizeof *p);
    M(x, GetPerformanceData, p);
}

/// A full-scale mono source through a stereo submix: the source's output
/// matrix puts it on the right only, the submix's volume halves it (r1
/// `par-matrix-*`, `par-volume-*`, `life-*`).
static void family_route(void) {
    begin("route");
    IXAudio2 *x = engine();
    IXAudio2MasteringVoice *m = x ? master(x) : 0;
    IXAudio2SubmixVoice *sub = 0;
    if (m)
        HR("submix", M(x, CreateSubmixVoice, &sub, 2, RATE, 0, 0, 0, 0), S_OK);
    VCB v;
    vcb_init(&v);
    v.ended = CreateEventW(0, TRUE, FALSE, 0);
    IXAudio2SourceVoice *s = 0;
    if (sub) {
        XAUDIO2_SEND_DESCRIPTOR d = {0, (IXAudio2Voice *)sub};
        XAUDIO2_VOICE_SENDS ss = {1, &d};
        WAVEFORMATEX f = pcm16(RATE, 1);
        HR("source", M(x, CreateSourceVoice, &s, &f, 0, 2.0f, &v.iface, &ss, 0), S_OK);
    }
    if (!s) {
        EQ("setup", 0, 1);
    } else {
        IXAudio2Voice *sv = (IXAudio2Voice *)s, *xv = (IXAudio2Voice *)sub;
        XAUDIO2_VOICE_DETAILS d;
        M(xv, GetVoiceDetails, &d);
        EQ("submix-channels", d.InputChannels, 2);
        EQ("submix-rate", d.InputSampleRate, RATE);
        float mx[2] = {0.0f, 1.0f}, big[4] = {1, 1, 1, 1};
        HR("matrix-null-dest", M(sv, SetOutputMatrix, 0, 1, 2, mx, 0), S_OK);
        HR("matrix", M(sv, SetOutputMatrix, xv, 1, 2, mx, 0), S_OK);
        HR("matrix-wrong-src", M(sv, SetOutputMatrix, xv, 2, 2, big, 0), INVALID_CALL);
        HR("matrix-wrong-dst", M(sv, SetOutputMatrix, xv, 1, 3, big, 0), INVALID_CALL);
        HR("matrix-not-a-send", M(sv, SetOutputMatrix, (IXAudio2Voice *)m, 1, 2, big, 0), INVALID_CALL);
        float g[2] = {-1, -1};
        M(sv, GetOutputMatrix, xv, 1, 2, g);
        YES("matrix-get", g[0] == 0.0f && g[1] == 1.0f);
        HR("submix-volume", M(xv, SetVolume, 0.5f, 0), S_OK);
        float vol = -1;
        M(xv, GetVolume, &vol);
        YES("submix-volume-get", vol == 0.5f);
        XAUDIO2_BUFFER b;
        mkbuf(&b, route_, sizeof route_, 1);
        b.Flags = XAUDIO2_END_OF_STREAM;
        HR("submit", M(s, SubmitSourceBuffer, &b, 0), S_OK);
        at_ms(T_ROUTE);
        HR("start", M(s, Start, 0, XAUDIO2_COMMIT_NOW), S_OK);
        EQ("stream-end", WaitForSingleObject(v.ended, 5000), WAIT_OBJECT_0);
        Sleep(100);  // the endpoint plays out what the engine already mixed
        Sleep(30);
        XAUDIO2_PERFORMANCE_DATA p;
        perf(x, &p);
        EQ("perf-submix", p.ActiveSubmixVoiceCount, 1);
        EQ("perf-total-src", p.TotalSourceVoiceCount, 1);
        // A send target's DestroyVoice leaves it (r1 `life-destroy-send-target`).
        M(sub, DestroyVoice);
        perf(x, &p);
        EQ("destroy-target-stays", p.ActiveSubmixVoiceCount, 1);
        HR("target-setvolume", M(xv, SetVolume, 1.0f, 0), S_OK);
        M(s, DestroyVoice);
        M(sub, DestroyVoice);
        perf(x, &p);
        EQ("perf-end-submix", p.ActiveSubmixVoiceCount, 0);
        EQ("perf-end-src", p.TotalSourceVoiceCount, 0);
    }
    if (m)
        M(m, DestroyVoice);
    if (x)
        EQ("release", M(x, Release), 0);
    CloseHandle(v.ended);
    end();
}

/// A 440 Hz buffer at a frequency ratio of 1.5 is 660 Hz; GetFrequencyRatio
/// gives the ratio in effect (D558 item 5), its matrix puts it on the left.
static void family_ratio(void) {
    begin("ratio");
    IXAudio2 *x = engine();
    IXAudio2MasteringVoice *m = x ? master(x) : 0;
    VCB v;
    vcb_init(&v);
    v.ended = CreateEventW(0, TRUE, FALSE, 0);
    IXAudio2SourceVoice *s = m ? src16(x, &v.iface, 1) : 0;
    if (!s) {
        EQ("setup", 0, 1);
    } else {
        float mx[2] = {1.0f, 0.0f};
        HR("matrix", M((IXAudio2Voice *)s, SetOutputMatrix, 0, 1, 2, mx, 0), S_OK);
        HR("ratio", M(s, SetFrequencyRatio, 1.5f, XAUDIO2_COMMIT_NOW), S_OK);
        Sleep(50);
        float r = -1;
        M(s, GetFrequencyRatio, &r);
        YES("ratio-in-effect", r == 1.5f);
        XAUDIO2_BUFFER b;
        mkbuf(&b, ratio_, sizeof ratio_, 1);
        b.Flags = XAUDIO2_END_OF_STREAM;
        HR("submit", M(s, SubmitSourceBuffer, &b, 0), S_OK);
        at_ms(T_RATIO);
        HR("start", M(s, Start, 0, XAUDIO2_COMMIT_NOW), S_OK);
        EQ("stream-end", WaitForSingleObject(v.ended, 5000), WAIT_OBJECT_0);
        Sleep(100);  // the endpoint plays out what the engine already mixed
        M(s, DestroyVoice);
    }
    if (m)
        M(m, DestroyVoice);
    if (x)
        EQ("release", M(x, Release), 0);
    CloseHandle(v.ended);
    end();
}

/// Start and channel volumes in operation set 5 wait for CommitChanges(5);
/// a volume in set 6, never committed, is not applied (r1 `op-*`).
static void family_opset(void) {
    begin("opset");
    IXAudio2 *x = engine();
    IXAudio2MasteringVoice *m = x ? master(x) : 0;
    VCB v;
    vcb_init(&v);
    v.ended = CreateEventW(0, TRUE, FALSE, 0);
    IXAudio2SourceVoice *s = m ? src16(x, &v.iface, 2) : 0;
    if (!s) {
        EQ("setup", 0, 1);
    } else {
        IXAudio2Voice *sv = (IXAudio2Voice *)s;
        XAUDIO2_BUFFER b;
        mkbuf(&b, opset_, sizeof opset_, 1);
        b.Flags = XAUDIO2_END_OF_STREAM;
        HR("submit", M(s, SubmitSourceBuffer, &b, 0), S_OK);
        float cv[2] = {0.5f, 0.5f}, g[2] = {-1, -1};
        HR("chvol-set-5", M(sv, SetChannelVolumes, 2, cv, 5), S_OK);
        M(sv, GetChannelVolumes, 2, g);
        YES("chvol-most-recent", g[0] == 0.5f && g[1] == 0.5f);
        HR("volume-set-6", M(sv, SetVolume, 0.25f, 6), S_OK);
        float vol = -1;
        M(sv, GetVolume, &vol);
        YES("volume-most-recent", vol == 0.25f);
        HR("start-set-5", M(s, Start, 0, 5), S_OK);
        HR("volume-invalid-set", M(sv, SetVolume, 0.5f, XAUDIO2_INVALID_OPSET), INVALID_CALL);
        HR("commit-invalid-set", M(x, CommitChanges, XAUDIO2_INVALID_OPSET), INVALID_CALL);
        at_ms(T_OPSET - 100);
        XAUDIO2_VOICE_STATE st;
        M(s, GetState, &st, 0);
        EQ("not-started-before-commit", st.SamplesPlayed, 0);
        at_ms(T_OPSET);
        HR("commit-5", M(x, CommitChanges, 5), S_OK);
        EQ("stream-end", WaitForSingleObject(v.ended, 5000), WAIT_OBJECT_0);
        Sleep(100);  // the endpoint plays out what the engine already mixed
        HR("volume-set-11", M(sv, SetVolume, 0.5f, 11), S_OK);
        M(s, DestroyVoice);
        HR("commit-after-destroy", M(x, CommitChanges, 11), S_OK);
    }
    if (m)
        M(m, DestroyVoice);
    if (x)
        EQ("release", M(x, Release), 0);
    CloseHandle(v.ended);
    end();
}

/// MS-ADPCM by Microsoft's rule (D556): the format and buffer checks, then
/// the encoded tone, put on the right by its matrix.
static void family_adpcm(void) {
    begin("adpcm");
    IXAudio2 *x = engine();
    IXAudio2MasteringVoice *m = x ? master(x) : 0;
    VCB v;
    vcb_init(&v);
    v.ended = CreateEventW(0, TRUE, FALSE, 0);
    Adpcm a;
    IXAudio2SourceVoice *s = 0, *q = PAT;
    if (m) {
        adpcm(&a, 1, 1012, 512);
        HR("spb-1012", M(x, CreateSourceVoice, &q, &a.wfx, 0, 2.0f, 0, 0, 0), INVALID_CALL);
        adpcm(&a, 1, ADPCM_SPB, ADPCM_BLOCK + 1);
        HR("align-off", M(x, CreateSourceVoice, &q, &a.wfx, 0, 2.0f, 0, 0, 0), INVALID_CALL);
        adpcm(&a, 1, ADPCM_SPB, 0);
        a.num_coef = 6;
        HR("coef-6", M(x, CreateSourceVoice, &q, &a.wfx, 0, 2.0f, 0, 0, 0), INVALID_CALL);
        YES("refused-untouched", q == PAT);
        adpcm(&a, 2, 32, 0);
        q = 0;
        HR("stereo-32", M(x, CreateSourceVoice, &q, &a.wfx, 0, 2.0f, 0, 0, 0), S_OK);
        if (q)
            M(q, DestroyVoice);
        adpcm(&a, 1, ADPCM_SPB, 0);
        q = 0;
        HR("checks-voice", M(x, CreateSourceVoice, &q, &a.wfx, 0, 2.0f, 0, 0, 0), S_OK);
        if (q) {
            XAUDIO2_BUFFER b;
            mkbuf(&b, adpcm_, 2 * ADPCM_BLOCK, 1);
            HR("two-blocks", M(q, SubmitSourceBuffer, &b, 0), S_OK);
            mkbuf(&b, adpcm_, ADPCM_BLOCK + 10, 2);
            HR("partial-block", M(q, SubmitSourceBuffer, &b, 0), INVALID_CALL);
            mkbuf(&b, adpcm_, 2 * ADPCM_BLOCK, 3);
            b.PlayLength = ADPCM_SPB;
            HR("play-one-block", M(q, SubmitSourceBuffer, &b, 0), S_OK);
            b.PlayLength = 500;
            HR("play-unaligned", M(q, SubmitSourceBuffer, &b, 0), INVALID_CALL);
            M(q, DestroyVoice);
        }
        adpcm(&a, 1, ADPCM_SPB, 0);
        HR("voice", M(x, CreateSourceVoice, &s, &a.wfx, 0, 2.0f, &v.iface, 0, 0), S_OK);
    }
    if (!s) {
        EQ("setup", 0, 1);
    } else {
        XAUDIO2_VOICE_DETAILS d;
        M((IXAudio2Voice *)s, GetVoiceDetails, &d);
        EQ("details-channels", d.InputChannels, 1);
        EQ("details-rate", d.InputSampleRate, RATE);
        float mx[2] = {0.0f, 1.0f};
        HR("matrix", M((IXAudio2Voice *)s, SetOutputMatrix, 0, 1, 2, mx, 0), S_OK);
        XAUDIO2_BUFFER b;
        mkbuf(&b, adpcm_, sizeof adpcm_, 1);
        b.Flags = XAUDIO2_END_OF_STREAM;
        HR("submit", M(s, SubmitSourceBuffer, &b, 0), S_OK);
        at_ms(T_ADPCM);
        HR("start", M(s, Start, 0, XAUDIO2_COMMIT_NOW), S_OK);
        EQ("stream-end", WaitForSingleObject(v.ended, 5000), WAIT_OBJECT_0);
        Sleep(100);  // the endpoint plays out what the engine already mixed
        EQ("buffer-end", v.buf_end, 1);
        M(s, DestroyVoice);
    }
    if (m)
        M(m, DestroyVoice);
    if (x)
        EQ("release", M(x, Release), 0);
    CloseHandle(v.ended);
    end();
}

/// r1's `params`, `submix`, `formats` sends and `perf` answers (silent).
static void family_params(void) {
    begin("params");
    IXAudio2 *x = engine();
    IXAudio2MasteringVoice *m = x ? master(x) : 0;
    IXAudio2SourceVoice *s = m ? src16(x, 0, 1) : 0;
    if (!s) {
        EQ("setup", 0, 1);
        if (m)
            M(m, DestroyVoice);
        if (x)
            M(x, Release);
        end();
        return;
    }
    IXAudio2Voice *sv = (IXAudio2Voice *)s, *mv = (IXAudio2Voice *)m;
    // Submix voices (r1 `submix-*`).
    IXAudio2SubmixVoice *t = PAT;
    HR("submix-ch0", M(x, CreateSubmixVoice, &t, 0, RATE, 0, 0, 0, 0), INVALID_CALL);
    HR("submix-ch65", M(x, CreateSubmixVoice, &t, 65, RATE, 0, 0, 0, 0), INVALID_CALL);
    HR("submix-rate999", M(x, CreateSubmixVoice, &t, 2, 999, 0, 0, 0, 0), INVALID_CALL);
    HR("submix-rate200001", M(x, CreateSubmixVoice, &t, 2, 200001, 0, 0, 0, 0), INVALID_CALL);
    HR("submix-nopitch", M(x, CreateSubmixVoice, &t, 2, RATE, XAUDIO2_VOICE_NOPITCH, 0, 0, 0), INVALID_CALL);
    YES("submix-refused-untouched", t == PAT);
    IXAudio2SubmixVoice *sub = 0, *sub2 = 0;
    HR("submix-44101", M(x, CreateSubmixVoice, &sub, 2, 44101, XAUDIO2_VOICE_USEFILTER, 1, 0, 0), S_OK);
    if (sub) {
        XAUDIO2_VOICE_DETAILS d;
        M((IXAudio2Voice *)sub, GetVoiceDetails, &d);
        EQ("submix-44101-rate", d.InputSampleRate, 44100);
        EQ("submix-usefilter-flags", d.CreationFlags, XAUDIO2_VOICE_USEFILTER);
        M(sub, DestroyVoice);
    }
    HR("submix", M(x, CreateSubmixVoice, &sub, 2, RATE, 0, 0, 0, 0), S_OK);
    HR("submix-2", M(x, CreateSubmixVoice, &sub2, 2, RATE, 0, 0, 0, 0), S_OK);
    // Sends at creation (r1 `src-send-*`).
    WAVEFORMATEX f = pcm16(RATE, 1);
    XAUDIO2_SEND_DESCRIPTOR sd[2] = {{0, (IXAudio2Voice *)sub}, {0, (IXAudio2Voice *)sub}};
    XAUDIO2_VOICE_SENDS ss = {2, sd};
    IXAudio2SourceVoice *q = PAT;
    HR("send-twice", M(x, CreateSourceVoice, &q, &f, 0, 2.0f, 0, &ss, 0), INVALID_CALL);
    sd[1].pOutputVoice = (IXAudio2Voice *)s;
    HR("send-source", M(x, CreateSourceVoice, &q, &f, 0, 2.0f, 0, &ss, 0), INVALID_CALL);
    sd[1].pOutputVoice = mv;
    sd[1].Flags = 1;
    HR("send-badflag", M(x, CreateSourceVoice, &q, &f, 0, 2.0f, 0, &ss, 0), INVALID_CALL);
    XAUDIO2_VOICE_SENDS nl = {1, 0};
    HR("send-null-list", M(x, CreateSourceVoice, &q, &f, 0, 2.0f, 0, &nl, 0), INVALID_CALL);
    YES("send-refused-untouched", q == PAT);
    sd[1].Flags = XAUDIO2_SEND_USEFILTER;
    q = 0;
    HR("send-two", M(x, CreateSourceVoice, &q, &f, 0, 2.0f, 0, &ss, 0), S_OK);
    if (q)
        M(q, DestroyVoice);
    // Volumes (r1 `par-volume-*`).
    HR("volume-max", M(sv, SetVolume, 16777216.0f, 0), S_OK);
    HR("volume-above-max", M(sv, SetVolume, 16777218.0f * 2.0f, 0), INVALID_CALL);
    float vol = -1;
    M(sv, GetVolume, &vol);
    YES("volume-above-max-kept", vol == 16777216.0f);
    M(sv, SetVolume, 1.0f, 0);
    HR("master-volume", M(mv, SetVolume, 0.5f, 0), S_OK);
    M(mv, GetVolume, &vol);
    YES("master-volume-get", vol == 0.5f);
    M(mv, SetVolume, 1.0f, 0);
    // Ratios (r1 `par-ratio-*`: clamped, S_OK).
    HR("ratio-0", M(s, SetFrequencyRatio, 0.0f, 0), S_OK);
    Sleep(50);
    float r = -1;
    M(s, GetFrequencyRatio, &r);
    YES("ratio-0-get", r == 1.0f / 1024.0f);
    HR("ratio-3", M(s, SetFrequencyRatio, 3.0f, 0), S_OK);
    Sleep(50);
    M(s, GetFrequencyRatio, &r);
    mw("ratio-3-clamped-x1000", (long long)(r * 1000), 2000);
    // SetSourceSampleRate (r1 `par-srcrate-*`).
    HR("srcrate-0", M(s, SetSourceSampleRate, 0), INVALID_CALL);
    HR("srcrate-300000", M(s, SetSourceSampleRate, 300000), INVALID_CALL);
    HR("srcrate-44100", M(s, SetSourceSampleRate, 44100), S_OK);
    XAUDIO2_VOICE_DETAILS d;
    M(sv, GetVoiceDetails, &d);
    EQ("srcrate-44100-details", d.InputSampleRate, 44100);
    // Channel volumes (r1 `par-chvol-*`).
    float cv[4] = {0.5f, 0.5f, 0.5f, 0.5f}, g[4] = {-1, -1, -1, -1};
    HR("chvol-1", M(sv, SetChannelVolumes, 1, cv, 0), S_OK);
    HR("chvol-2", M(sv, SetChannelVolumes, 2, cv, 0), INVALID_CALL);
    HR("chvol-0", M(sv, SetChannelVolumes, 0, cv, 0), INVALID_CALL);
    HR("chvol-null", M(sv, SetChannelVolumes, 1, 0, 0), INVALID_CALL);
    M(sv, GetChannelVolumes, 1, g);
    YES("chvol-get", g[0] == 0.5f);
    // Filters (r1 `par-filter-*`).
    XAUDIO2_FILTER_PARAMETERS fp = {LowPassFilter, 0.5f, 1.0f}, gf;
    HR("filter-nouse", M(sv, SetFilterParameters, &fp, 0), INVALID_CALL);
    memset(&gf, 0xcc, sizeof gf);
    M(sv, GetFilterParameters, &gf);
    EQ("filter-get-nouse-untouched", *(UINT32 *)&gf.Type, 0xccccccccu);
    HR("outfilter-nouse", M(sv, SetOutputFilterParameters, mv, &fp, 0), INVALID_CALL);
    IXAudio2SourceVoice *sf = 0;
    HR("usefilter", M(x, CreateSourceVoice, &sf, &f, XAUDIO2_VOICE_USEFILTER, 2.0f, 0, 0, 0), S_OK);
    if (sf) {
        IXAudio2Voice *fv = (IXAudio2Voice *)sf;
        static const struct {
            const char *n;
            int type;
            float fr, q;
            HRESULT want;
        } fs[] = {{"filter-lp", LowPassFilter, 0.5f, 1.0f, S_OK},
                  {"filter-freq-max", LowPassFilter, 1.0f, 1.0f, S_OK},
                  {"filter-freq-over", LowPassFilter, 1.5f, 1.0f, INVALID_CALL},
                  {"filter-freq-neg", LowPassFilter, -0.1f, 1.0f, INVALID_CALL},
                  {"filter-q-0", LowPassFilter, 0.5f, 0.0f, INVALID_CALL},
                  {"filter-q-max", LowPassFilter, 0.5f, 1.5f, S_OK},
                  {"filter-q-over", LowPassFilter, 0.5f, 2.0f, INVALID_CALL},
                  {"filter-type-6", 6, 0.5f, 1.0f, INVALID_CALL},
                  {"filter-type-5", 5, 0.5f, 1.0f, S_OK}};
        for (unsigned i = 0; i < sizeof fs / sizeof fs[0]; i++) {
            XAUDIO2_FILTER_PARAMETERS p = {(XAUDIO2_FILTER_TYPE)fs[i].type, fs[i].fr, fs[i].q};
            HR(fs[i].n, M(fv, SetFilterParameters, &p, 0), fs[i].want);
        }
        Sleep(50);
        M(fv, GetFilterParameters, &gf);
        // r1 printed 4 1.0 1.0 here, unexplained (D558 item 6, to check).
        mw("filter-get-type", gf.Type, 5);
        M(sf, DestroyVoice);
    }
    // SetOutputVoices (r1 `par-outputs-*`).
    XAUDIO2_SEND_DESCRIPTOR od = {0, (IXAudio2Voice *)sub};
    XAUDIO2_VOICE_SENDS os = {1, &od};
    HR("outputs-submix", M(sv, SetOutputVoices, &os), S_OK);
    HR("outputs-null", M(sv, SetOutputVoices, 0), S_OK);
    XAUDIO2_VOICE_SENDS none = {0, 0};
    HR("outputs-none", M(sv, SetOutputVoices, &none), S_OK);
    od.pOutputVoice = sv;
    HR("outputs-self", M(sv, SetOutputVoices, &os), INVALID_CALL);
    od.pOutputVoice = (IXAudio2Voice *)sub2;
    HR("outputs-same-stage", M((IXAudio2Voice *)sub, SetOutputVoices, &os), INVALID_CALL);
    od.pOutputVoice = sv;
    HR("outputs-to-source", M((IXAudio2Voice *)sub, SetOutputVoices, &os), INVALID_CALL);
    HR("master-outputs", M(mv, SetOutputVoices, 0), INVALID_CALL);
    // Performance data (r1 `perf-*`): one started 44100 Hz source.
    M(sv, SetOutputVoices, 0);
    M(sub2, DestroyVoice);
    M(sub, DestroyVoice);
    XAUDIO2_BUFFER b;
    mkbuf(&b, silence_, sizeof silence_, 1);
    M(s, SubmitSourceBuffer, &b, 0);
    M(s, Start, 0, 0);
    Sleep(150);
    XAUDIO2_PERFORMANCE_DATA p;
    perf(x, &p);
    YES("perf-cycles", p.AudioCyclesSinceLastQuery && p.TotalCyclesSinceLastQuery && p.MinimumCyclesPerQuantum &&
                           p.MaximumCyclesPerQuantum);
    YES("perf-memory", p.MemoryUsageInBytes != 0);
    EQ("perf-glitches", p.GlitchesSinceEngineStarted, 0);
    EQ("perf-active-src", p.ActiveSourceVoiceCount, 1);
    EQ("perf-total-src", p.TotalSourceVoiceCount, 1);
    EQ("perf-active-submix", p.ActiveSubmixVoiceCount, 0);
    EQ("perf-resamplers", p.ActiveResamplerCount, 1);
    EQ("perf-matrix-mix", p.ActiveMatrixMixCount, 1);
    EQ("perf-xma", p.ActiveXmaSourceVoices + p.ActiveXmaStreams, 0);
    // The endpoint buffer (four quanta asked for), where Windows gave 2076.
    mw("perf-latency-4-quanta", p.CurrentLatencyInSamples >= 1920, 1);
    M(x, GetPerformanceData, 0);
    XAUDIO2_DEBUG_CONFIGURATION dc;
    memset(&dc, 0, sizeof dc);
    M(x, SetDebugConfiguration, &dc, 0);
    M(x, SetDebugConfiguration, 0, 0);
    M(s, DestroyVoice);
    M(m, DestroyVoice);
    EQ("release", M(x, Release), 0);
    end();
}

// ------------------------------------------------------------ main

void entry(void) {
    HMODULE combase = LoadLibraryW(L"combase.dll");
    native_ = !(combase && GetProcAddress(combase, "minwine_com_set_pump"));
    if (native_)
        out("observe native yes\n");
    main_tid_ = GetCurrentThreadId();
    t0_ = GetTickCount64();
    make_tone();
    make_signals();
    HMODULE ole32 = LoadLibraryW(L"ole32.dll");
    coinit_fn coinit = ole32 ? (coinit_fn)(void *)GetProcAddress(ole32, "CoInitializeEx") : 0;
    HMODULE xa = LoadLibraryW(L"xaudio2_9.dll");
    create_ = xa ? (create_fn)(void *)GetProcAddress(xa, "XAudio2Create") : 0;
    if (!create_) {
        out("FAIL load xaudio2_9\nm9 xaudio2: fail\n");
        ExitProcess(1);
    }
    begin("exports");
    // Windows exports it; minwine leaves it absent (D549 item 2, D554 item 1).
    mw("createv2_9-absent", GetProcAddress(xa, "XAudio2CreateV2_9") == 0, 1);
    YES("versioninfo", GetProcAddress(xa, "XAudio2CreateWithVersionInfo") != 0);
    end();
    family_nocom(coinit);
    family_create();
    family_mastering();
    family_buffers();
    family_tone();
    family_route();
    family_ratio();
    family_opset();
    family_adpcm();
    family_params();
    family_sequence();
    family_control();
    family_lifetime();
    family_exit_thread();
    out(failures ? "m9 xaudio2: fail\n" : "m9 xaudio2: pass\n");
    exit_in_callback();
}
