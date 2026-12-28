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
// Families: nocom (D557, D561: CreateMasteringVoice without COM, before
// the program initializes it; r3's `com` answers: a second voice refused
// first, the other methods without COM, the implicit MTA a program thread
// holds; r5's: the one an engine's mastering voice brings, D563), create,
// mastering, tone (with the callback order and threads of r1's
// `cb-sequence`, `cb-counts`, `cb-threads`), sequence (r1's buffer shape),
// buffers, control (StopEngine, Stop/Start, flush timing, GetState,
// DestroyVoice), lifetime (calls from callbacks), exit-thread (ExitThread
// in a callback, minwine only), the tone families route, ratio, opset and
// adpcm, params (r1's `params`, `submix`, `lifetime` and `perf`
// answers), matrix (r3's `matrix`, `graph` and `perf2` answers, D561;
// r5's default matrices and started filter, D563), fx (D560, with r4's
// and r5's answers, D561, D563; every call whose Windows outcome is the
// process's end, as an echo Delay beyond its MaxDelay or the meter's
// SetEffectParameters, stays out of the native run) and x3d; the process
// then ends from inside an engine callback with ExitProcess(failures).
// Each prints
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
#include <xapo.h>
#include <x3daudio.h>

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

/// Native runs r6 to r8 ended the process (0xC0000005) inside the fx
/// family after its echo part; while set (fx, natively), every check
/// prints its name first, so a run shows the last call made (D564).
static int trace_;

static void chk(const char *what, long long got, long long want, int ok) {
    if (trace_) {
        out("observe ");
        out(fam_);
        out(" step ");
        out(what);
        out("\n");
    }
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
    trace_ = 0;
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
static short fx_[RATE];           // 880 Hz at 0.5, 1 s, mono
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
        fx_[i] = sample(880, 0.5, i);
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
/// complete pass is P E, or P v ... w E once the voice runs; no callback is
/// made on the program's thread. [minwine] a pass's callbacks share one
/// thread: Windows' sometimes change thread within a pass (native run r3
/// of this program, `differs tone pass-one-thread got 192 want 0`; probe
/// r3 `cb-threads 4`), so natively that count is only observed. Returns the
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
    mw("pass-one-thread", bad_thread, 0);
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

/// DestroyVoice from OnBufferEnd, and [minwine] the engine's last Release
/// from OnProcessingPassEnd: minwine ends the engine after the pass (D550
/// item 7, D555); on Windows that Release never returns (probe r3
/// `lifetime-cb-release-returned 0`, this program's r3 `differs lifetime
/// release-returned got 0 want 1`; D560 records it), so natively that part
/// is not run, like family_exit_thread.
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
    if (native_) {
        out("observe lifetime release-in-callback skipped\n");
        end();
        return;
    }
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
#define T_FX 11800

/// D557: CreateMasteringVoice on a thread without COM answers
/// CO_E_NOTINITIALIZED after the flags, channels and rate and before the
/// category (native run r2); then this thread joins the MTA.
typedef void(WINAPI *couninit_fn)(void);
static coinit_fn coinit_;
static couninit_fn couninit_;
static HANDLE nc_go_, nc_done_;
static IXAudio2 *nc_x_;
static IXAudio2MasteringVoice *nc_m_;
static HRESULT nc_hr_;

/// A program thread that holds the MTA (`model` COINIT_MULTITHREADED) or
/// makes `nc_x_`'s mastering voice in an STA, until told.
static DWORD WINAPI nc_helper(void *p) {
    DWORD model = (DWORD)(ULONG_PTR)p;
    nc_hr_ = coinit_(0, model);
    if (model == COINIT_APARTMENTTHREADED && nc_x_) {
        nc_m_ = 0;
        nc_hr_ = M(nc_x_, CreateMasteringVoice, &nc_m_, 0, 0, 0, 0, 0, AudioCategory_GameEffects);
    }
    SetEvent(nc_go_);
    WaitForSingleObject(nc_done_, 20000);
    if (nc_m_)
        M(nc_m_, DestroyVoice);
    nc_m_ = 0;
    couninit_();
    return 0;
}

static HANDLE nc_start(DWORD model) {
    ResetEvent(nc_done_);
    HANDLE t = CreateThread(0, 0, nc_helper, (void *)(ULONG_PTR)model, 0, 0);
    if (t)
        WaitForSingleObject(nc_go_, 10000);
    return t;
}

static void nc_stop(HANDLE t) {
    SetEvent(nc_done_);
    if (t) {
        WaitForSingleObject(t, 10000);
        CloseHandle(t);
    }
}

/// CreateMasteringVoice without COM (r2, D557), then r3's `com` family
/// (D561): a second mastering voice is refused before the COM state; the
/// other methods need no COM; the implicit MTA a program thread holds is
/// accepted. All on this (the main) thread before it initializes COM.
static void family_nocom(coinit_fn coinit, couninit_fn couninit) {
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
    coinit_ = coinit;
    couninit_ = couninit;
    nc_go_ = CreateEventW(0, FALSE, FALSE, 0);
    nc_done_ = CreateEventW(0, TRUE, FALSE, 0);
    if (!coinit || !couninit || !nc_go_ || !nc_done_) {
        EQ("com-setup", 0, 1);
    } else {
        // A mastering voice an STA thread made; this thread, without COM,
        // calls the rest (r3 `com-*-nocom`).
        nc_x_ = engine();
        HANDLE t = nc_x_ ? nc_start(COINIT_APARTMENTTHREADED) : 0;
        HR("sta-master", nc_hr_, S_OK);
        if (nc_m_) {
            IXAudio2MasteringVoice *m = PAT;
            HR("second-master", M(nc_x_, CreateMasteringVoice, &m, 0, 0, 0, 0, 0, AudioCategory_GameEffects),
               INVALID_CALL);
            YES("second-untouched", m == PAT);
            IXAudio2SourceVoice *s = 0;
            WAVEFORMATEX f = pcm16(RATE, 1);
            HR("source", M(nc_x_, CreateSourceVoice, &s, &f, 0, 2.0f, 0, 0, 0), S_OK);
            IXAudio2SubmixVoice *sub = 0;
            HR("submix", M(nc_x_, CreateSubmixVoice, &sub, 2, RATE, 0, 0, 0, 0), S_OK);
            if (s) {
                HR("setvolume", M((IXAudio2Voice *)s, SetVolume, 0.5f, 0), S_OK);
                XAUDIO2_BUFFER b;
                mkbuf(&b, silence_, 960 * 2, 1);
                HR("submit", M(s, SubmitSourceBuffer, &b, 0), S_OK);
                HR("start", M(s, Start, 0, 0), S_OK);
                M(s, DestroyVoice);
            }
            if (sub)
                M(sub, DestroyVoice);
            HR("startengine", M(nc_x_, StartEngine), S_OK);
            // No program thread holds the MTA, but an engine has a
            // mastering voice: Windows' own threads then hold it, and a
            // fresh engine's mastering voice is made from this thread
            // without COM (r5 `internal-mta-only 0`, D563).
            IXAudio2 *y = engine();
            if (y) {
                m = PAT;
                HR("internal-mta-only", M(y, CreateMasteringVoice, &m, 0, 0, 0, 0, 0, AudioCategory_GameEffects),
                   S_OK);
                if (m != PAT && m)
                    M(m, DestroyVoice);
                M(y, Release);
            }
        }
        nc_stop(t);
        if (nc_x_)
            M(nc_x_, Release);
        nc_x_ = 0;
        // The implicit MTA a program thread holds (r3
        // `com-master-implicit-mta 0x0 set`).
        t = nc_start(COINIT_MULTITHREADED);
        HR("mta-holder", nc_hr_, S_OK);
        IXAudio2 *y = engine();
        if (y) {
            IXAudio2MasteringVoice *m = PAT;
            HR("implicit-mta", M(y, CreateMasteringVoice, &m, 0, 0, 0, 0, 0, AudioCategory_GameEffects), S_OK);
            YES("implicit-mta-set", m != PAT && m != 0);
            if (m != PAT && m)
                M(m, DestroyVoice);
            M(y, Release);
        }
        nc_stop(t);
    }
    if (nc_go_)
        CloseHandle(nc_go_);
    if (nc_done_)
        CloseHandle(nc_done_);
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
        // A voice never started keeps the one-pole default in effect (r1
        // and r3 `filter-*`: 4 1.0 1.0, D561).
        EQ("filter-get-type", gf.Type, 4);
        YES("filter-get-default", gf.Frequency == 1.0f && gf.OneOverQ == 1.0f);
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

// ------------------------------------------------------------ slice 5: effects and X3DAudio

typedef HRESULT(WINAPI *fx_fn)(IUnknown **);
// These three are cdecl on x86 (xapofx.h, x3daudio.h; D1185).
typedef HRESULT(WINAPIV *createfx_fn)(REFCLSID, IUnknown **, const void *, UINT32);
typedef HRESULT(WINAPIV *x3dinit_fn)(UINT32, float, BYTE *);
typedef void(WINAPIV *x3dcalc_fn)(const BYTE *, const X3DAUDIO_LISTENER *, const X3DAUDIO_EMITTER *, UINT32,
                                 X3DAUDIO_DSP_SETTINGS *);
typedef void(WINAPI *taskfree_fn)(void *);
static HMODULE xa_;
static taskfree_fn taskfree_;

static const GUID iid_xapo = {0xa410b984, 0x9839, 0x4819, {0xa0, 0xbe, 0x28, 0x56, 0xae, 0x6b, 0x3a, 0xdb}};
static const GUID iid_xapoparams = {0x26d95c66, 0x80f2, 0x499a, {0xad, 0x54, 0x5a, 0xe7, 0xf0, 0x1c, 0x6d, 0x98}};
static const GUID iid_xapo27 = {0xa90bc001, 0xe897, 0xe897, {0x55, 0xe4, 0x9e, 0x47, 0x00, 0x00, 0x00, 0x00}};
static const GUID iid_random = {0x12345678, 0x1234, 0x5678, {0x9a, 0xbc, 0xde, 0xf0, 0x12, 0x34, 0x56, 0x78}};
static const GUID clsid_fxeq = {0xf5e01117, 0xd6c4, 0x485a, {0xa3, 0xf5, 0x69, 0x51, 0x96, 0xf3, 0xdb, 0xfa}};
static const GUID clsid_fxlimiter = {0xc4137916, 0x2be1, 0x46fd, {0x85, 0x99, 0x44, 0x15, 0x36, 0xf4, 0x98, 0x56}};
static const GUID clsid_fxreverb = {0x7d9aca56, 0xcb68, 0x4807, {0xb6, 0x32, 0xb1, 0x37, 0x35, 0x2e, 0x85, 0x96}};
static const GUID clsid_fxecho = {0x5039d740, 0xf736, 0x449a, {0x84, 0xd3, 0xa5, 0x62, 0x02, 0x55, 0x7b, 0x87}};
static const GUID clsid_fxeq27 = {0xa90bc001, 0xe897, 0xe897, {0x74, 0x39, 0x43, 0x55, 0x00, 0x00, 0x00, 0x00}};

#define XAPO_E_FORMAT_UNSUPPORTED ((HRESULT)0x88970001)

// Microsoft's packed layouts (xaudio2fx.h, D560 item 1), declared here.
#pragma pack(push, 1)
typedef struct {
    float *peak, *rms;
    UINT32 channels;
} Levels;
typedef struct {
    float WetDryMix;
    UINT32 ReflectionsDelay;
    BYTE ReverbDelay, RearDelay, SideDelay, PositionLeft, PositionRight, PositionMatrixLeft, PositionMatrixRight,
        EarlyDiffusion, LateDiffusion, LowEQGain, LowEQCutoff, HighEQGain, HighEQCutoff;
    float RoomFilterFreq, RoomFilterMain, RoomFilterHF, ReflectionsGain, ReverbGain, DecayTime, Density, RoomSize;
    BOOL DisableLateField;
} Reverb29;
typedef struct {
    float WetDryMix, Feedback, Delay;
} Echo;
#pragma pack(pop)

/// |got - want| < tol, printed as millionths.
static void close_to(const char *what, double got, double want, double tol) {
    double d = got - want;
    chk(what, (long long)(got * 1e6), (long long)(want * 1e6), d < tol && d > -tol);
}

/// An observed level, in millionths (evidence for the record).
static void obs_level(const char *what, float v) {
    out("observe ");
    out(fam_);
    out(" ");
    out(what);
    out(" ");
    dec((long long)(v * 1e6f));
    out(" millionths\n");
}

/// Windows' value natively (r1), minwine's recorded value otherwise (D560).
static void close2(const char *what, double got, double windows, double minwine) {
    close_to(what, got, native_ ? windows : minwine, 1e-4);
}

static int wide_is(const WCHAR *w, const char *a) {
    while (*a)
        if (*w++ != (WCHAR)*a++)
            return 0;
    return *w == 0;
}

/// IUnknown, IXAPO and IXAPOParameters (r1 `fx-*-qi-*`) and the
/// registration properties (r1 `fx-*-reg`).
static void fx_object(const char *n, IUnknown *u, const char *name, UINT32 flags) {
    IUnknown *p = PAT;
    HR(n, M(u, QueryInterface, &iid_xapo, (void **)&p), S_OK);
    YES("qi-xapo-same", p == u);
    if (p == u)
        M(p, Release);
    p = PAT;
    HR("qi-params", M(u, QueryInterface, &iid_xapoparams, (void **)&p), S_OK);
    YES("qi-params-other", p != u && p != PAT && p != 0);
    if (p != u && p != PAT && p)
        M(p, Release);
    p = PAT;
    HR("qi-xapo27", M(u, QueryInterface, &iid_xapo27, (void **)&p), E_NOINTERFACE);
    YES("qi-xapo27-null", p == 0);
    p = PAT;
    HR("qi-random", M(u, QueryInterface, &iid_random, (void **)&p), E_NOINTERFACE);
    YES("qi-random-null", p == 0);
    EQ("addref", M(u, AddRef), 2);
    EQ("release", M(u, Release), 1);
    IXAPO *x = (IXAPO *)u;
    XAPO_REGISTRATION_PROPERTIES *r = PAT;
    HR("reg", M(x, GetRegistrationProperties, &r), S_OK);
    if (r != PAT && r) {
        YES("reg-name", wide_is(r->FriendlyName, name));
        EQ("reg-version", r->MajorVersion * 10 + r->MinorVersion, 10);
        EQ("reg-flags", r->Flags, flags);
        EQ("reg-in", r->MinInputBufferCount * 10 + r->MaxInputBufferCount, 11);
        EQ("reg-out", r->MinOutputBufferCount * 10 + r->MaxOutputBufferCount, 11);
        int k = 0;
        while (k < 256 && r->CopyrightInfo[k])
            k++;
        mw("reg-copyright-len", k, 32);  // Windows: 35 (r1), D560 item 3
        if (taskfree_)
            taskfree_(r);
    }
    EQ("calc-input-480", M(x, CalcInputFrames, 480), 480);
    EQ("calc-output-480", M(x, CalcOutputFrames, 480), 480);
}

/// A submix of 2 channels at 48000 Hz with `u` as its one effect: the
/// chain, its state, the parameter sizes and the counts (r1 `fx-*-chain`).
static void fx_chain(IXAudio2 *x, IUnknown *u, UINT32 size) {
    IXAudio2SubmixVoice *sub = 0;
    M(x, CreateSubmixVoice, &sub, 2, 48000, 0, 0, 0, 0);
    if (!sub) {
        EQ("chain-submix", 0, 1);
        return;
    }
    IXAudio2Voice *v = (IXAudio2Voice *)sub;
    XAUDIO2_EFFECT_DESCRIPTOR d = {u, TRUE, 2};
    XAUDIO2_EFFECT_CHAIN c = {1, &d};
    HR("chain", M(v, SetEffectChain, &c), S_OK);
    // XAudio2 holds two references while the effect is in a chain (r1
    // `xapo-refs-after-create 3`).
    EQ("chain-addref", M(u, AddRef), 4);
    EQ("chain-release", M(u, Release), 3);
    BOOL en = 7;
    M(v, GetEffectState, 0, &en);
    EQ("enabled", en, 1);
    static unsigned char buf[256];
    HR("param-size-1", M(v, GetEffectParameters, 0, buf, 1), S_OK);
    HR("param-size-own", M(v, GetEffectParameters, 0, buf, size), S_OK);
    HR("param-size-128", M(v, GetEffectParameters, 0, buf, 128), S_OK);
    HR("param-size-0", M(v, GetEffectParameters, 0, buf, 0), INVALID_CALL);  // r4
    HR("disable", M(v, DisableEffect, 0, 0), S_OK);
    en = 7;
    M(v, GetEffectState, 0, &en);
    // r4: still enabled right after (the state in effect, D561); native
    // run r10 read 0, when a pass came between the two calls, so the
    // native answer depends on timing and is observed only (D566). The
    // calls above wait for a pass and so can fall inside one: under minwine
    // it is tried again, away from them.
    for (int i = 0; i < 5 && en == 0; i++) {
        M(v, EnableEffect, 0, 0);
        Sleep(50);
        M(v, DisableEffect, 0, 0);
        en = 7;
        M(v, GetEffectState, 0, &en);
    }
    mw("disabled-at-once", en, 1);
    Sleep(50);
    en = 7;
    M(v, GetEffectState, 0, &en);
    mw("disabled-after-pass", en, 0);  // to check (D561)
    HR("enable-1", M(v, EnableEffect, 1, 0), INVALID_CALL);
    en = 7;
    M(v, GetEffectState, 1, &en);
    EQ("state-1-untouched", en, 7);  // r4
    HR("chain-null", M(v, SetEffectChain, 0), S_OK);
    EQ("unchained-addref", M(u, AddRef), 2);
    EQ("unchained-release", M(u, Release), 1);
    M(v, DestroyVoice);
}

/// A program's own XAPO: never called under minwine (refused, D549 item
/// 5, D560 item 4).
static volatile LONG custom_calls_;
static HRESULT STDMETHODCALLTYPE cx_qi(IXAPO *t, REFIID r, void **o) {
    InterlockedIncrement(&custom_calls_);
    (void)r;
    *o = t;
    return S_OK;
}
static ULONG STDMETHODCALLTYPE cx_ref(IXAPO *t) {
    (void)t;
    InterlockedIncrement(&custom_calls_);
    return 1;
}
static HRESULT STDMETHODCALLTYPE cx_reg(IXAPO *t, XAPO_REGISTRATION_PROPERTIES **p) {
    (void)t;
    (void)p;
    InterlockedIncrement(&custom_calls_);
    return E_NOTIMPL;
}
static void *custom_vt_[13];
static struct {
    void **vt;
} custom_ = {custom_vt_};

/// The volume meter's levels on a tone at 0.5 (silent: the voice's volume
/// applies after its chain): peak 0.5, RMS 0.5/sqrt(2).
static void fx_meter(IXAudio2 *x, fx_fn meter, fx_fn reverb) {
    IUnknown *um = 0, *ur = 0;
    if (meter(&um) != S_OK || reverb(&ur) != S_OK) {
        EQ("meter-setup", 0, 1);
        return;
    }
    WAVEFORMATEX f = pcm16(RATE, 1);
    XAUDIO2_EFFECT_DESCRIPTOR d = {um, TRUE, 1};
    XAUDIO2_EFFECT_CHAIN c = {1, &d};
    IXAudio2SourceVoice *s = 0;
    HR("meter-source", M(x, CreateSourceVoice, &s, &f, 0, 2.0f, 0, 0, &c), S_OK);
    if (s) {
        // An effect object in one chain at a time (D560 item 4): Windows
        // takes a second chain (r4 `meter-shared 0`); what follows there is
        // not known (r4's later fault was likelier the echo's, D563), so it
        // is asked under minwine only.
        if (!native_) {
            IXAudio2SourceVoice *q = PAT;
            mw("meter-shared", M(x, CreateSourceVoice, &q, &f, 0, 2.0f, 0, 0, &c), INVALID_CALL);
            if (q != PAT && q)
                M(q, DestroyVoice);
        } else {
            out("observe fx meter-shared skipped (r4: Windows takes it; what follows is not known)\n");
        }
        M((IXAudio2Voice *)s, SetVolume, 0.0f, 0);
        XAUDIO2_BUFFER b;
        mkbuf(&b, ratio_, sizeof ratio_, 1);
        M(s, SubmitSourceBuffer, &b, 0);
        M(s, Start, 0, 0);
        Sleep(250);
        float peak = -1, rms = -1;
        Levels lv = {&peak, &rms, 1};
        HR("meter-levels", M((IXAudio2Voice *)s, GetEffectParameters, 0, &lv, sizeof lv), S_OK);
        close_to("meter-peak", peak, 0.5, 0.02);
        obs_level("meter-peak", peak);
        obs_level("meter-rms", rms);
        close_to("meter-rms", rms, 0.35355, 0.02);
        // Two channels asked of a mono meter: S_OK (r4 probe
        // `fx-meter-levels-wrong-ch`), both written, the second 0 (r5
        // `followup-meter-2ch`, D563).
        float pk2[2] = {-1, -1}, rm2[2] = {-1, -1};
        Levels lv2 = {pk2, rm2, 2};
        HR("meter-levels-2ch", M((IXAudio2Voice *)s, GetEffectParameters, 0, &lv2, sizeof lv2), S_OK);
        close_to("meter-levels-2ch-peak", pk2[0], 0.5, 0.02);
        // Native run r10 read a value that is not a finite level here (its
        // conversion gave LLONG_MIN), unlike the probe's 0 in r5, so the
        // second level is minwine's answer, observed natively (D566).
        mw("meter-levels-2ch-second-x1000000", (long long)(pk2[1] * 1e6f), 0);
        mw("meter-levels-2ch-second-rms-x1000000", (long long)(rm2[1] * 1e6f), 0);
        // SetEffectParameters on the meter: Windows answers S_OK and then
        // ends the process (r5 `followup-meter-set`, STATUS_BREAKPOINT;
        // r3 to r5's probe an access violation with ChannelCount 2), so
        // minwine only, where it is refused (D560, D563).
        if (!native_)
            mw("meter-set", M((IXAudio2Voice *)s, SetEffectParameters, 0, &lv, sizeof lv, 0), INVALID_CALL);
        M(s, DestroyVoice);
    }
    // A full reverb then the meter: the reverb does not silence the tone.
    XAUDIO2_EFFECT_DESCRIPTOR d2[2] = {{ur, TRUE, 1}, {um, TRUE, 1}};
    XAUDIO2_EFFECT_CHAIN c2 = {2, d2};
    s = 0;
    HR("reverb-meter-source", M(x, CreateSourceVoice, &s, &f, 0, 2.0f, 0, 0, &c2), S_OK);
    if (s) {
        M((IXAudio2Voice *)s, SetVolume, 0.0f, 0);
        XAUDIO2_BUFFER b;
        mkbuf(&b, ratio_, sizeof ratio_, 1);
        M(s, SubmitSourceBuffer, &b, 0);
        M(s, Start, 0, 0);
        Sleep(300);
        float peak = -1, rms = -1;
        Levels lv = {&peak, &rms, 1};
        HR("reverb-meter-levels", M((IXAudio2Voice *)s, GetEffectParameters, 1, &lv, sizeof lv), S_OK);
        YES("reverb-not-silent", rms > 0.01f && peak > 0.02f);
        obs_level("reverb-meter-peak", peak);
        obs_level("reverb-meter-rms", rms);
        M(s, DestroyVoice);
    }
    // The meter on a mono source asked for 3 output channels.
    d.OutputChannels = 3;
    IXAudio2SourceVoice *q = PAT;
    mw("meter-outch-3", M(x, CreateSourceVoice, &q, &f, 0, 2.0f, 0, 0, &c), INVALID_CALL);
    if (q != PAT && q)
        M(q, DestroyVoice);
    EQ("meter-release", M(um, Release), 0);
    EQ("reverb-release", M(ur, Release), 0);
}

/// Effects (D560): creation, IXAPO, chains on submix, source and mastering
/// voices, parameters through operation sets, the volume meter's levels,
/// a program's own XAPO, then a dry reverb and a meter on an audible tone
/// (left 880 Hz at 0.5 from T_FX, the case's).
static void family_fx(void) {
    begin("fx");
    trace_ = native_;
    fx_fn reverb = (fx_fn)(void *)GetProcAddress(xa_, "CreateAudioReverb");
    fx_fn reverb28 = (fx_fn)(void *)GetProcAddress(xa_, "CreateAudioReverbV2_8");
    fx_fn meter = (fx_fn)(void *)GetProcAddress(xa_, "CreateAudioVolumeMeter");
    createfx_fn cfx = (createfx_fn)(void *)GetProcAddress(xa_, "CreateFX");
    if (!reverb || !reverb28 || !meter || !cfx) {
        EQ("exports", 0, 1);
        end();
        return;
    }
    IUnknown *u[7];
    HR("reverb", reverb(&u[0]), S_OK);
    HR("reverb28", reverb28(&u[1]), S_OK);
    HR("meter", meter(&u[2]), S_OK);
    HR("fx-eq", cfx(&clsid_fxeq, &u[3], 0, 0), S_OK);
    HR("fx-limiter", cfx(&clsid_fxlimiter, &u[4], 0, 0), S_OK);
    HR("fx-reverb", cfx(&clsid_fxreverb, &u[5], 0, 0), S_OK);
    // FXECHO_INITDATA: MaxDelay 400 ms. Every Delay set below stays within
    // it: Windows takes a larger one and its echo then faults (r4, r5,
    // D563).
    float maxdelay = 400.0f;
    HR("fx-echo", cfx(&clsid_fxecho, &u[6], &maxdelay, sizeof maxdelay), S_OK);
    HR("reverb-null-out", reverb(0), E_POINTER);
    IUnknown *q = PAT;
    HR("fx-eq27", cfx(&clsid_fxeq27, &q, 0, 0), E_OUTOFMEMORY);
    HR("fx-random", cfx(&iid_random, &q, 0, 0), E_OUTOFMEMORY);
    YES("refused-untouched", q == PAT);
    HR("fx-echo-short-init", cfx(&clsid_fxecho, &q, &maxdelay, 3), S_OK);
    if (q != PAT && q)
        M(q, Release);
    static const char *names[7] = {"Reverb", "Reverb", "VolumeMeter", "EQ", "Mastering Limiter", "Reverb", "Echo"};
    static const UINT32 flags[7] = {0x1e, 0x1e, 0x3f, 0x3f, 0x3f, 0x3f, 0x3f};
    static const char *what[7] = {"obj-reverb", "obj-reverb28", "obj-meter", "obj-eq", "obj-limiter", "obj-fxreverb",
                                  "obj-echo"};
    for (int i = 0; i < 7; i++)
        fx_object(what[i], u[i], names[i], flags[i]);
    // Formats (r1 `fx-*-reg-input-*`).
    WAVEFORMATEX in, outf, *sup = PAT;
    in = outf = (WAVEFORMATEX){WAVE_FORMAT_IEEE_FLOAT, 2, 48000, 384000, 8, 32, 0};
    HR("reverb-input-float", M((IXAPO *)u[0], IsInputFormatSupported, &outf, &in, &sup), E_NOTIMPL);
    YES("reverb-input-untouched", sup == PAT);
    HR("meter-input-float", M((IXAPO *)u[2], IsInputFormatSupported, &outf, &in, &sup), S_OK);
    YES("meter-input-untouched", sup == PAT);
    in = pcm16(48000, 2);
    HR("meter-input-pcm16", M((IXAPO *)u[2], IsInputFormatSupported, &outf, &in, &sup), XAPO_E_FORMAT_UNSUPPORTED);
    YES("meter-input-set", sup != PAT && sup != 0);
    if (sup != PAT && sup && taskfree_)
        taskfree_(sup);
    IXAudio2 *x = engine();
    IXAudio2MasteringVoice *m = x ? master(x) : 0;
    if (!m) {
        EQ("setup", 0, 1);
    } else {
        static const UINT32 sizes[7] = {57, 52, 20, 48, 8, 8, 12};
        for (int i = 0; i < 7; i++)
            if (i != 2)
                fx_chain(x, u[i], sizes[i]);
        // CreateFX's initial parameters, then a set waiting in operation
        // set 7 until CommitChanges (D560 item 5).
        IXAudio2SubmixVoice *sub = 0;
        XAUDIO2_EFFECT_DESCRIPTOR d = {u[6], TRUE, 2};
        XAUDIO2_EFFECT_CHAIN c = {1, &d};
        HR("echo-submix", M(x, CreateSubmixVoice, &sub, 2, 48000, 0, 0, 0, &c), S_OK);
        if (sub) {
            IXAudio2Voice *v = (IXAudio2Voice *)sub;
            Echo e = {0, 0, 0};
            Sleep(50);
            HR("echo-get", M(v, GetEffectParameters, 0, &e, sizeof e), S_OK);
            // CreateFX's data for FXEcho is FXECHO_INITDATA, MaxDelay: the
            // initial Delay is min(500, MaxDelay), WetDryMix and Feedback
            // 0.5 (r4, r5, D561, D563).
            close_to("echo-init-delay", e.Delay, 400.0, 1e-3);
            EQ("echo-init-wetdry-x1000", (long long)(e.WetDryMix * 1000), 500);
            EQ("echo-init-feedback-x1000", (long long)(e.Feedback * 1000), 500);
            Echo e2 = {0.75f, 0.25f, 300.0f};
            HR("echo-set-7", M(v, SetEffectParameters, 0, &e2, sizeof e2, 7), S_OK);
            Sleep(50);
            M(v, GetEffectParameters, 0, &e, sizeof e);
            EQ("echo-before-commit-x1000", (long long)(e.Delay * 1000), 400000);  // r4
            HR("commit-7", M(x, CommitChanges, 7), S_OK);
            Sleep(80);
            M(v, GetEffectParameters, 0, &e, sizeof e);
            close_to("echo-after-commit", e.Delay, 300.0, 1e-3);
            HR("echo-set-size-11", M(v, SetEffectParameters, 0, &e2, 11, 0), S_OK);  // r4
            // A longer block: its first 12 bytes (r5 `followup-echo-set-13`).
            struct {
                Echo e;
                unsigned char extra;
            } e13 = {{0.75f, 0.25f, 200.0f}, 0};
            // Natively a block longer than the effect's parameters ends the
            // process later, on the audio thread (runs r6 to r11 faulted at
            // varying points after this call, once in the middle of a
            // line), so minwine only, where its first 12 bytes are used
            // (D563, D567).
            if (!native_) {
                HR("echo-set-size-13", M(v, SetEffectParameters, 0, &e13, 13, 0), S_OK);
                Sleep(60);
                M(v, GetEffectParameters, 0, &e, sizeof e);
                EQ("echo-after-size-13-x1000", (long long)(e.Delay * 1000), 200000);
            }
            // Native runs r6 and r7 ended the process (0xC0000005) after the
            // line above: these markers locate the call (D564).
            if (native_)
                out("observe fx step echo-13-read\n");
            // An index past the chain: native run r6 ended the process here
            // (0xC0000005, the last line before it `echo-after-size-13`),
            // so minwine only, where it is refused (D564).
            if (!native_)
                mw("echo-set-index-1", M(v, SetEffectParameters, 1, &e2, sizeof e2, 0), INVALID_CALL);
            HR("chain-null", M(v, SetEffectChain, 0), S_OK);
            if (native_)
                out("observe fx step echo-chain-null\n");
            M(v, DestroyVoice);
            if (native_)
                out("observe fx step echo-destroyed\n");
        }
        // The 2.9 reverb's parameters: its defaults, a range refused.
        Reverb29 rp;
        memset(&rp, 0xcc, sizeof rp);
        d.pEffect = u[0];
        sub = 0;
        M(x, CreateSubmixVoice, &sub, 2, 48000, 0, 0, 0, &c);
        if (sub) {
            IXAudio2Voice *v = (IXAudio2Voice *)sub;
            HR("reverb-get", M(v, GetEffectParameters, 0, &rp, sizeof rp), S_OK);
            close_to("reverb-default-wet", rp.WetDryMix, 100.0, 1e-3);
            // An out-of-range ReflectionsDelay: Windows answers S_OK (r4),
            // then its reverb faults on the audio thread (native run r9 ended
            // with 0xC0000005 before the readback below), so minwine only,
            // where the field is clamped (D561, D565).
            if (!native_) {
                rp.ReflectionsDelay = 301;
                HR("reverb-set-range", M(v, SetEffectParameters, 0, &rp, sizeof rp, 0), S_OK);
                Sleep(50);
                Reverb29 rb;
                memset(&rb, 0xcc, sizeof rb);
                M(v, GetEffectParameters, 0, &rb, sizeof rb);
                EQ("reverb-range-readback", rb.ReflectionsDelay, 300);
            }
            rp.ReflectionsDelay = 5;
            rp.DisableLateField = 0;
            HR("reverb-set", M(v, SetEffectParameters, 0, &rp, sizeof rp, 0), S_OK);
            M(v, DestroyVoice);
        }
        // DisableEffect on a never-started source is in effect after a
        // pass, unlike its filters and parameters (r5
        // `followup-src-unstarted-disabled-60ms 0`, D563).
        IUnknown *ru = 0;
        reverb(&ru);
        if (ru) {
            WAVEFORMATEX mf = pcm16(RATE, 1);
            XAUDIO2_EFFECT_DESCRIPTOR rd = {ru, TRUE, 1};
            XAUDIO2_EFFECT_CHAIN rc = {1, &rd};
            IXAudio2SourceVoice *us = 0;
            HR("unstarted-source", M(x, CreateSourceVoice, &us, &mf, 0, 2.0f, 0, 0, &rc), S_OK);
            if (us) {
                HR("unstarted-disable", M((IXAudio2Voice *)us, DisableEffect, 0, 0), S_OK);
                Sleep(60);
                BOOL en = 7;
                M((IXAudio2Voice *)us, GetEffectState, 0, &en);
                EQ("unstarted-disabled-after-pass", en, 0);
                M(us, DestroyVoice);
            }
            M(ru, Release);
        }
        // The mastering voice's chain: a meter on its channels.
        XAUDIO2_VOICE_DETAILS md;
        M((IXAudio2Voice *)m, GetVoiceDetails, &md);
        d.pEffect = u[2];
        d.OutputChannels = md.InputChannels;
        HR("master-chain", M((IXAudio2Voice *)m, SetEffectChain, &c), S_OK);
        HR("master-chain-null", M((IXAudio2Voice *)m, SetEffectChain, 0), S_OK);
        // Chains Windows refuses or minwine refuses (D560 item 4).
        WAVEFORMATEX f = pcm16(RATE, 1);
        IXAudio2SourceVoice *sv = PAT;
        XAUDIO2_EFFECT_DESCRIPTOR dn = {0, TRUE, 1};
        XAUDIO2_EFFECT_CHAIN cn = {1, &dn};
        HR("chain-null-effect", M(x, CreateSourceVoice, &sv, &f, 0, 2.0f, 0, 0, &cn), INVALID_CALL);  // r4
        if (!native_) {
            for (int i = 0; i < 13; i++)
                custom_vt_[i] = (void *)cx_reg;
            custom_vt_[0] = (void *)cx_qi;
            custom_vt_[1] = custom_vt_[2] = (void *)cx_ref;
            dn.pEffect = (IUnknown *)&custom_;
            sv = PAT;
            // Windows takes it (r1 `custom-xapo`): a recorded difference.
            mw("custom-xapo", M(x, CreateSourceVoice, &sv, &f, 0, 2.0f, 0, 0, &cn), E_NOTIMPL);
            mw("custom-xapo-untouched", sv == PAT, 1);
            mw("custom-xapo-calls", custom_calls_, 0);
        } else {
            out("observe fx custom-xapo skipped (r1: Windows takes it)\n");
        }
        fx_meter(x, meter, reverb);
        // The audible tone: a dry 2.9 reverb (WetDryMix 0) and a meter on
        // a mono 880 Hz source, put on the left by its matrix.
        IUnknown *ur = 0, *um = 0;
        reverb(&ur);
        meter(&um);
        XAUDIO2_EFFECT_DESCRIPTOR dt[2] = {{ur, TRUE, 1}, {um, TRUE, 1}};
        XAUDIO2_EFFECT_CHAIN ct = {2, dt};
        VCB vb;
        vcb_init(&vb);
        vb.ended = CreateEventW(0, TRUE, FALSE, 0);
        IXAudio2SourceVoice *s = 0;
        HR("tone-voice", M(x, CreateSourceVoice, &s, &f, 0, 2.0f, &vb.iface, 0, &ct), S_OK);
        if (ur)
            M(ur, Release);
        if (um)
            M(um, Release);
        if (s) {
            IXAudio2Voice *v = (IXAudio2Voice *)s;
            Reverb29 dry;
            HR("tone-reverb-get", M(v, GetEffectParameters, 0, &dry, sizeof dry), S_OK);
            dry.WetDryMix = 0;
            dry.DisableLateField = 0;
            HR("tone-reverb-dry", M(v, SetEffectParameters, 0, &dry, sizeof dry, XAUDIO2_COMMIT_NOW), S_OK);
            float mx[2] = {1.0f, 0.0f};
            HR("tone-matrix", M(v, SetOutputMatrix, 0, 1, 2, mx, 0), S_OK);
            XAUDIO2_BUFFER b;
            mkbuf(&b, fx_, sizeof fx_, 1);
            b.Flags = XAUDIO2_END_OF_STREAM;
            HR("tone-submit", M(s, SubmitSourceBuffer, &b, 0), S_OK);
            at_ms(T_FX);
            HR("tone-start", M(s, Start, 0, XAUDIO2_COMMIT_NOW), S_OK);
            Sleep(400);
            float peak = -1, rms = -1;
            Levels lv = {&peak, &rms, 1};
            HR("tone-levels", M(v, GetEffectParameters, 1, &lv, sizeof lv), S_OK);
            close_to("tone-peak", peak, 0.5, 0.02);
            obs_level("tone-peak", peak);
            obs_level("tone-rms", rms);
            close_to("tone-rms", rms, 0.35355, 0.02);
            EQ("tone-stream-end", WaitForSingleObject(vb.ended, 5000), WAIT_OBJECT_0);
            Sleep(100);
            M(s, DestroyVoice);
        }
        CloseHandle(vb.ended);
        M(m, DestroyVoice);
    }
    if (x)
        EQ("release", M(x, Release), 0);
    for (int i = 0; i < 7; i++)
        EQ(what[i], M(u[i], Release), 0);
    end();
}

/// Windows' default matrix of a `src`-channel source into `to`
/// (`dst` channels), `want` row-major by destination.
static void default_check(IXAudio2 *x, IXAudio2Voice *to, const char *what, UINT32 src, UINT32 dst,
                          const float *want) {
    XAUDIO2_SEND_DESCRIPTOR d = {0, to};
    XAUDIO2_VOICE_SENDS ss = {1, &d};
    WAVEFORMATEX f = pcm16(RATE, (WORD)src);
    IXAudio2SourceVoice *q = 0;
    M(x, CreateSourceVoice, &q, &f, 0, 2.0f, 0, &ss, 0);
    if (!q) {
        EQ(what, 0, 1);
        return;
    }
    float g[48];
    memset(g, 0xcc, sizeof g);
    M((IXAudio2Voice *)q, GetOutputMatrix, to, src, dst, g);
    int same = 1;
    for (UINT32 i = 0; i < src * dst; i++)
        same &= g[i] > want[i] - 1e-5f && g[i] < want[i] + 1e-5f;
    YES(what, same);
    M(q, DestroyVoice);
}

/// r3's `matrix`, `graph` and `perf2` answers (D561): Windows' default
/// 5.1-to-stereo matrix (and r5's 7.1 to stereo and quadraphonic to 5.1,
/// D563), levels beyond ±2^24 and NaN taken and read back,
/// SetFrequencyRatio(NaN) taken, the mastering voice's GetChannelVolumes
/// writing nothing, and the resampler counts.
static void family_matrix(void) {
    begin("matrix");
    IXAudio2 *x = engine();
    IXAudio2MasteringVoice *m = x ? master(x) : 0;
    IXAudio2SubmixVoice *s2 = 0;
    if (m)
        M(x, CreateSubmixVoice, &s2, 2, RATE, 0, 0, 0, 0);
    if (!s2) {
        EQ("setup", 0, 1);
    } else {
        XAUDIO2_SEND_DESCRIPTOR d = {0, (IXAudio2Voice *)s2};
        XAUDIO2_VOICE_SENDS ss = {1, &d};
        WAVEFORMATEX f = pcm16(RATE, 6);
        IXAudio2SourceVoice *q = 0;
        HR("six", M(x, CreateSourceVoice, &q, &f, 0, 2.0f, 0, &ss, 0), S_OK);
        if (q) {
            static const float want[12] = {1, 0, 0.707946f, 0, 0.707946f, 0, 0, 1, 0.707946f, 0, 0, 0.707946f};
            float g[12];
            memset(g, 0xcc, sizeof g);
            M((IXAudio2Voice *)q, GetOutputMatrix, (IXAudio2Voice *)s2, 6, 2, g);
            int same = 1;
            for (int i = 0; i < 12; i++)
                same &= g[i] > want[i] - 1e-5f && g[i] < want[i] + 1e-5f;
            YES("default-6-2", same);
            M(q, DestroyVoice);
        }
        // r5 `followup-matrix-default-2-8` and `-4-6` (D563).
        static const float want82[16] = {1, 0, 0.707946f, 0, 0.707946f, 0, 0.707946f, 0,
                                          0, 1, 0.707946f, 0, 0, 0.707946f, 0, 0.707946f};
        default_check(x, (IXAudio2Voice *)s2, "default-8-2", 8, 2, want82);
        IXAudio2SubmixVoice *s6 = 0;
        M(x, CreateSubmixVoice, &s6, 6, RATE, 0, 0, 0, 0);
        if (s6) {
            static const float want46[24] = {0.808f, 0, 0, 0, 0, 0.808f, 0, 0, 0, 0, 0,      0,
                                             0,      0, 0, 0, 0, 0,      0.776f, 0.224f, 0, 0, 0.224f, 0.776f};
            default_check(x, (IXAudio2Voice *)s6, "default-4-6", 4, 6, want46);
            M(s6, DestroyVoice);
        } else {
            EQ("submix-6", 0, 1);
        }
        f = pcm16(RATE, 1);
        q = 0;
        M(x, CreateSourceVoice, &q, &f, 0, 2.0f, 0, &ss, 0);
        if (q) {
            IXAudio2Voice *v = (IXAudio2Voice *)q;
            union {
                unsigned u;
                float f;
            } nan = {0x7fc00000u};
            float big[2] = {33554432.0f, 33554432.0f}, nn[2] = {nan.f, nan.f}, g[2];
            HR("chvol-above-max", M(v, SetChannelVolumes, 1, big, 0), S_OK);
            HR("chvol-nan", M(v, SetChannelVolumes, 1, nn, 0), S_OK);
            HR("level-above-max", M(v, SetOutputMatrix, 0, 1, 2, big, 0), S_OK);
            HR("level-nan", M(v, SetOutputMatrix, 0, 1, 2, nn, 0), S_OK);
            memset(g, 0, sizeof g);
            M(v, GetOutputMatrix, (IXAudio2Voice *)s2, 1, 2, g);
            YES("level-get-nan", g[0] != g[0] && g[1] != g[1]);
            HR("volume-nan", M(v, SetVolume, nan.f, 0), INVALID_CALL);
            HR("ratio-nan", M(q, SetFrequencyRatio, nan.f, 0), S_OK);
            M(q, DestroyVoice);
        }
        XAUDIO2_VOICE_DETAILS md;
        M((IXAudio2Voice *)m, GetVoiceDetails, &md);
        float cv[8];
        memset(cv, 0xcc, sizeof cv);
        M((IXAudio2Voice *)m, GetChannelVolumes, md.InputChannels, cv);
        unsigned w;
        memcpy(&w, &cv[0], 4);
        EQ("master-chvol-untouched", w, 0xccccccccu);
        // r3 `perf2-48000-ratio-1 resamplers=1`: a started 48000 Hz source
        // at ratio 1 counts one resampler; a stopped one none.
        IXAudio2SourceVoice *r = 0;
        M(x, CreateSourceVoice, &r, &f, 0, 2.0f, 0, 0, 0);
        if (r) {
            XAUDIO2_BUFFER b;
            mkbuf(&b, silence_, sizeof silence_, 1);
            b.LoopCount = XAUDIO2_LOOP_INFINITE;
            M(r, SubmitSourceBuffer, &b, 0);
            XAUDIO2_PERFORMANCE_DATA p;
            perf(x, &p);
            EQ("resamplers-stopped", p.ActiveResamplerCount, 0);
            M(r, Start, 0, 0);
            Sleep(60);
            perf(x, &p);
            EQ("resamplers-48000", p.ActiveResamplerCount, 1);
            EQ("matrix-mix-48000", p.ActiveMatrixMixCount, 2);
            M(r, DestroyVoice);
        }
        // A started voice's filter in effect after a pass (D561, r5).
        IXAudio2SourceVoice *fv = 0;
        M(x, CreateSourceVoice, &fv, &f, XAUDIO2_VOICE_USEFILTER, 2.0f, 0, 0, 0);
        if (fv) {
            XAUDIO2_BUFFER b;
            mkbuf(&b, silence_, sizeof silence_, 1);
            b.LoopCount = XAUDIO2_LOOP_INFINITE;
            M(fv, SubmitSourceBuffer, &b, 0);
            M(fv, Start, 0, 0);
            XAUDIO2_FILTER_PARAMETERS fp = {LowPassFilter, 0.5f, 1.0f}, g;
            M((IXAudio2Voice *)fv, SetFilterParameters, &fp, 0);
            Sleep(60);
            memset(&g, 0, sizeof g);
            M((IXAudio2Voice *)fv, GetFilterParameters, &g);
            // r5 `followup-filter-started-60ms 0 0.5 1.0` (D563).
            EQ("filter-started-type", g.Type, 0);
            EQ("filter-started-freq-x1000", (long long)(g.Frequency * 1000), 500);
            M(fv, DestroyVoice);
        }
        M(s2, DestroyVoice);
    }
    if (m)
        M(m, DestroyVoice);
    if (x)
        EQ("release", M(x, Release), 0);
    end();
}

static void dsp_check(const char *n, const X3DAUDIO_DSP_SETTINGS *d, const float *v) {
    // v: lpfd, lpfr, rev, doppler, angle, dist, ev, lv (r1's order of the
    // probe's line is m, doppler, lpfd, lpfr, rev, angle, dist, ev, lv).
    static const char *names[8] = {"lpfd", "lpfr", "rev", "doppler", "angle", "dist", "ev", "lv"};
    const float got[8] = {d->LPFDirectCoefficient,  d->LPFReverbCoefficient,     d->ReverbLevel,
                          d->DopplerFactor,         d->EmitterToListenerAngle,   d->EmitterToListenerDistance,
                          d->EmitterVelocityComponent, d->ListenerVelocityComponent};
    (void)n;
    for (int i = 0; i < 8; i++)
        close_to(names[i], got[i], v[i], 1e-4);
}

/// X3DAudio (D560 item 6): r1's handles and reference calculations.
static void family_x3d(void) {
    begin("x3d");
    x3dinit_fn init = (x3dinit_fn)(void *)GetProcAddress(xa_, "X3DAudioInitialize");
    x3dcalc_fn calc = (x3dcalc_fn)(void *)GetProcAddress(xa_, "X3DAudioCalculate");
    if (!init || !calc) {
        EQ("exports", 0, 1);
        end();
        return;
    }
    static const struct {
        const char *n;
        UINT32 mask;
        float speed;
        unsigned char bytes[20];
    } cases[] = {
        {"init-stereo", 0x3, 343.5f, {3, 0, 0, 0, 2, 0, 0, 0, 0xff, 0xff, 0xff, 0xff, 0, 0xc0, 0xab, 0x43, 0xff, 0xbf, 0xab, 0x43}},
        {"init-mono", 0x4, 343.5f, {4, 0, 0, 0, 1, 0, 0, 0, 0xff, 0xff, 0xff, 0xff, 0, 0xc0, 0xab, 0x43, 0xff, 0xbf, 0xab, 0x43}},
        {"init-51", 0x3f, 343.5f, {0x3f, 0, 0, 0, 6, 0, 0, 0, 3, 0, 0, 0, 0, 0xc0, 0xab, 0x43, 0xff, 0xbf, 0xab, 0x43}},
        {"init-71", 0x63f, 343.5f, {0x3f, 6, 0, 0, 8, 0, 0, 0, 3, 0, 0, 0, 0, 0xc0, 0xab, 0x43, 0xff, 0xbf, 0xab, 0x43}},
        {"init-mask-0", 0, 343.5f, {0, 0, 0, 0, 1, 0, 0, 0, 0xff, 0xff, 0xff, 0xff, 0, 0xc0, 0xab, 0x43, 0xff, 0xbf, 0xab, 0x43}},
        {"init-speed-0", 0x3, 0.0f, {3, 0, 0, 0, 2, 0, 0, 0, 0xff, 0xff, 0xff, 0xff, 0, 0, 0, 0, 0xff, 0xff, 0xff, 0xff}},
        {"init-speed-neg", 0x3, -1.0f, {3, 0, 0, 0, 2, 0, 0, 0, 0xff, 0xff, 0xff, 0xff, 0, 0, 0x80, 0xbf, 0xff, 0xff, 0x7f, 0xbf}},
    };
    static BYTE h[X3DAUDIO_HANDLE_BYTESIZE + 12];
    for (unsigned i = 0; i < sizeof cases / sizeof cases[0]; i++) {
        memset(h, 0xcc, sizeof h);
        HR(cases[i].n, init(cases[i].mask, cases[i].speed, h), S_OK);
        int same = 1;
        for (int k = 0; k < 20; k++)
            same &= h[k] == cases[i].bytes[k];
        YES(cases[i].n, same);
        YES("tail-untouched", h[X3DAUDIO_HANDLE_BYTESIZE] == 0xcc);
    }
    // r1's configuration 1: stereo, a mono emitter one metre right and one
    // ahead, approaching at 10 m/s; the listener at the origin.
    init(SPEAKER_STEREO, 343.5f, h);
    X3DAUDIO_LISTENER l;
    memset(&l, 0, sizeof l);
    l.OrientFront.z = 1;
    l.OrientTop.y = 1;
    X3DAUDIO_EMITTER e;
    memset(&e, 0, sizeof e);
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
    memset(&d, 0, sizeof d);
    d.pMatrixCoefficients = mtx;
    d.pDelayTimes = delay;
    d.SrcChannelCount = 1;
    d.DstChannelCount = 2;
    UINT32 all = X3DAUDIO_CALCULATE_MATRIX | X3DAUDIO_CALCULATE_DELAY | X3DAUDIO_CALCULATE_LPF_DIRECT |
                 X3DAUDIO_CALCULATE_LPF_REVERB | X3DAUDIO_CALCULATE_REVERB | X3DAUDIO_CALCULATE_DOPPLER |
                 X3DAUDIO_CALCULATE_EMITTER_ANGLE;
    calc(h, &l, &e, all, &d);
    static const float v1[8] = {0.75f, 0.75f, 0.0f, 1.021018f, 2.356194f, 1.414214f, 7.071068f, 0.0f};
    dsp_check("calc-1", &d, v1);
    // The matrix and the delays: Windows' (r1), F3DAudio's (D560 item 6).
    close2("calc-1-m0", mtx[0], 0.207107, 0.176777);
    close2("calc-1-m1", mtx[1], 0.5, 0.530330);
    close2("calc-1-delay0", delay[0], 0.707107, 0.0);
    close_to("calc-1-delay1", delay[1], 0.0, 1e-4);
    // Configuration 2: 5.1, a stereo emitter behind and left, ZEROCENTER
    // and REDIRECT_TO_LFE.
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
    memset(&d, 0, sizeof d);
    d.pMatrixCoefficients = mtx;
    d.SrcChannelCount = 2;
    d.DstChannelCount = 6;
    calc(h, &l, &e,
         X3DAUDIO_CALCULATE_MATRIX | X3DAUDIO_CALCULATE_LPF_DIRECT | X3DAUDIO_CALCULATE_REVERB |
             X3DAUDIO_CALCULATE_ZEROCENTER | X3DAUDIO_CALCULATE_REDIRECT_TO_LFE | X3DAUDIO_CALCULATE_EMITTER_ANGLE,
         &d);
    static const float v2[8] = {0.75f, 0.0f, 0.0f, 0.0f, 0.588003f, 3.605551f, 0.0f, 0.0f};
    dsp_check("calc-2", &d, v2);
    static const float w2[12] = {0.019968f, 0, 0, 0, 0, 0, 0.138675f, 0.138675f, 0.257383f, 0.238027f, 0, 0.039323f};
    static const float m2[12] = {0.013671f, 0, 0, 0, 0, 0, 0.138675f, 0.138675f, 0.263680f, 0.248441f, 0, 0.028909f};
    for (int i = 0; i < 12; i++)
        close2("calc-2-m", mtx[i], w2[i], m2[i]);
    // A listener cone (front 90 degrees) and the emitter behind.
    X3DAUDIO_CONE cone = {1.5707964f, 3.1415927f, 1.0f, 0.5f, 0.0f, 0.25f, 1.0f, 0.5f};
    l.pCone = &cone;
    e.ChannelCount = 1;
    e.pChannelAzimuths = 0;
    e.Position.x = 0;
    e.Position.z = -2;
    init(SPEAKER_STEREO, 343.5f, h);
    memset(&d, 0, sizeof d);
    d.pMatrixCoefficients = mtx;
    d.SrcChannelCount = 1;
    d.DstChannelCount = 2;
    calc(h, &l, &e, X3DAUDIO_CALCULATE_MATRIX | X3DAUDIO_CALCULATE_LPF_DIRECT | X3DAUDIO_CALCULATE_REVERB, &d);
    close2("cone-m0", mtx[0], 0.125, 0.25);
    close2("cone-m1", mtx[1], 0.125, 0.25);
    close2("cone-lpfd", d.LPFDirectCoefficient, 0.5, 0.75);
    close_to("cone-dist", d.EmitterToListenerDistance, 2.0, 1e-4);
    close_to("cone-rev", d.ReverbLevel, 0.0, 1e-4);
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
    couninit_fn couninit = ole32 ? (couninit_fn)(void *)GetProcAddress(ole32, "CoUninitialize") : 0;
    HMODULE xa = LoadLibraryW(L"xaudio2_9.dll");
    xa_ = xa;
    taskfree_ = ole32 ? (taskfree_fn)(void *)GetProcAddress(ole32, "CoTaskMemFree") : 0;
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
    family_nocom(coinit, couninit);
    family_create();
    family_mastering();
    family_buffers();
    family_tone();
    family_route();
    family_ratio();
    family_opset();
    family_adpcm();
    family_fx();
    family_params();
    family_matrix();
    family_x3d();
    family_sequence();
    family_control();
    family_lifetime();
    family_exit_thread();
    out(failures ? "m9 xaudio2: fail\n" : "m9 xaudio2: pass\n");
    exit_in_callback();
}
