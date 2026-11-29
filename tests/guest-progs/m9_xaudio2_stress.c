// level: kernel32-only
// cflags: -ffreestanding -fno-builtin -fms-extensions -D_WIN32_WINNT=0x0A00
//
// M9 Task 34 slice 6 (D552 item 4, D561): XAudio2 2.9 under load through
// our xaudio2_9.dll over FAudio's core, self-checking (oracle = no). Every
// family plays silence; each has a time bound. What it checks is what
// Microsoft's pages state (DestroyVoice "can't be called from a callback"
// and returns once the voice will make no more callbacks; Release of the
// engine ends its voices) and what D550 item 7 and D555 decided for calls
// made from callbacks (minwine defers them to the end of the pass); no
// expected value is Windows' observed behaviour beyond r1's.
//
// Families:
// - churn: four voices loop silence while 300 source voices are made,
//   given three buffers, started and destroyed (half at once, buffers still
//   queued); every tenth cycle a submix target is destroyed while a source
//   sends to it (it stays, r1 `life-destroy-send-target`), then after it;
// - cb-destroy [minwine]: 40 voices each destroy themselves from their
//   first OnBufferEnd (Windows keeps calling such a voice, D554 item 9);
// - release-playing: 20 engines released while two voices play with
//   buffers queued;
// - release-cb [minwine]: 10 engines released from OnProcessingPassEnd;
// - engines: 40 engines made with a mastering voice and released.
// After each family no callback object may be called again (a "late"
// count), and the family's time is bounded. Each prints "<family>: ok" or
// "FAIL <family> <what> <got>", then "m9 xaudio2 stress: pass|fail"; the
// exit code is the failures. Times are compared, never printed.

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
#define RATE 48000

typedef HRESULT(WINAPI *create_fn)(IXAudio2 **, UINT32, XAUDIO2_PROCESSOR);
typedef HRESULT(WINAPI *coinit_fn)(void *, DWORD);
static create_fn create_;
static int failures, fam_failures, native_;
static const char *fam_;
static short silence_[RATE];

static void begin(const char *f) {
    fam_ = f;
    fam_failures = 0;
}

static void eq(const char *what, long long got, long long want) {
    if (got == want)
        return;
    failures++;
    fam_failures++;
    out(native_ ? "differs " : "FAIL ");
    out(fam_);
    out(" ");
    out(what);
    out(" ");
    dec(got);
    out("\n");
}

#define EQ(w, g, v) eq(w, (long long)(g), (long long)(v))
#define YES(w, c) eq(w, (c) ? 1 : 0, 1)

static void end(void) {
    if (!fam_failures) {
        out(fam_);
        out(": ok\n");
    }
}

static WAVEFORMATEX pcm16(WORD ch) {
    WAVEFORMATEX f = {WAVE_FORMAT_PCM, ch, RATE, RATE * 2u * ch, (WORD)(2 * ch), 16, 0};
    return f;
}

static void buf(XAUDIO2_BUFFER *b, UINT32 frames, UINT32 loops, void *ctx) {
    memset(b, 0, sizeof *b);
    b->AudioBytes = frames * 2;
    b->pAudioData = (const BYTE *)silence_;
    b->LoopCount = loops;
    b->pContext = ctx;
}

static IXAudio2 *engine(void) {
    IXAudio2 *x = 0;
    return create_(&x, 0, XAUDIO2_DEFAULT_PROCESSOR) == S_OK ? x : 0;
}

static IXAudio2MasteringVoice *master(IXAudio2 *x) {
    IXAudio2MasteringVoice *m = 0;
    return M(x, CreateMasteringVoice, &m, 0, 0, 0, 0, 0, AudioCategory_GameEffects) == S_OK ? m : 0;
}

// ------------------------------------------------------------ callbacks

/// A voice callback that counts its calls, and those after `closed`.
typedef struct {
    IXAudio2VoiceCallback iface;
    volatile LONG calls, late, closed, buffer_ends;
    IXAudio2SourceVoice *self;  // cb-destroy: destroyed from OnBufferEnd
    volatile LONG destroyed;
} VCB;

static volatile LONG late_total_;

static void hit(IXAudio2VoiceCallback *i) {
    VCB *v = (VCB *)i;
    InterlockedIncrement(&v->calls);
    if (v->closed) {
        InterlockedIncrement(&v->late);
        InterlockedIncrement(&late_total_);
    }
}
static void WINAPI v_pass_start(IXAudio2VoiceCallback *i, UINT32 n) {
    (void)n;
    hit(i);
}
static void WINAPI v_none(IXAudio2VoiceCallback *i) {
    hit(i);
}
static void WINAPI v_ctx(IXAudio2VoiceCallback *i, void *c) {
    (void)c;
    hit(i);
}
static void WINAPI v_buffer_end(IXAudio2VoiceCallback *i, void *c) {
    (void)c;
    hit(i);
    VCB *v = (VCB *)i;
    InterlockedIncrement(&v->buffer_ends);
    if (v->self && !InterlockedExchange(&v->destroyed, 1)) {
        M(v->self, DestroyVoice);
        // DestroyVoice returned: nothing more for this voice (D550 item 7).
        v->closed = 1;
    }
}
static void WINAPI v_error(IXAudio2VoiceCallback *i, void *c, HRESULT h) {
    (void)c;
    (void)h;
    hit(i);
}
static IXAudio2VoiceCallbackVtbl vcb_vtbl_ = {v_pass_start, v_none, v_none, v_ctx, v_buffer_end, v_ctx, v_error};

static void vcb_init(VCB *v) {
    memset(v, 0, sizeof *v);
    v->iface.lpVtbl = &vcb_vtbl_;
}

/// An engine callback: counts passes, and those after `closed`; with
/// `release`, releases its engine from OnProcessingPassEnd once.
typedef struct {
    IXAudio2EngineCallback iface;
    volatile LONG passes, late, closed, errors;
    IXAudio2 *release;
    volatile LONG released;
    HANDLE done;
} ECB;

static void WINAPI e_start(IXAudio2EngineCallback *i) {
    ECB *e = (ECB *)i;
    InterlockedIncrement(&e->passes);
    if (e->closed) {
        InterlockedIncrement(&e->late);
        InterlockedIncrement(&late_total_);
    }
}
static void WINAPI e_end(IXAudio2EngineCallback *i) {
    ECB *e = (ECB *)i;
    if (e->closed) {
        InterlockedIncrement(&e->late);
        InterlockedIncrement(&late_total_);
    }
    if (e->release && !InterlockedExchange(&e->released, 1)) {
        M(e->release, Release);
        e->closed = 1;
        SetEvent(e->done);
    }
}
static void WINAPI e_error(IXAudio2EngineCallback *i, HRESULT h) {
    (void)h;
    InterlockedIncrement(&((ECB *)i)->errors);
}
static IXAudio2EngineCallbackVtbl ecb_vtbl_ = {e_start, e_end, e_error};

static void ecb_init(ECB *e) {
    memset(e, 0, sizeof *e);
    e->iface.lpVtbl = &ecb_vtbl_;
}

// ------------------------------------------------------------ families

#define CHURN 300
static VCB churn_cb_[CHURN];

static void family_churn(void) {
    begin("churn");
    ULONGLONG t = GetTickCount64();
    IXAudio2 *x = engine();
    IXAudio2MasteringVoice *m = x ? master(x) : 0;
    if (!m) {
        EQ("setup", 0, 1);
        end();
        return;
    }
    WAVEFORMATEX f = pcm16(1);
    IXAudio2SourceVoice *bg[4] = {0};
    for (int i = 0; i < 4; i++) {
        M(x, CreateSourceVoice, &bg[i], &f, 0, 2.0f, 0, 0, 0);
        if (bg[i]) {
            XAUDIO2_BUFFER b;
            buf(&b, RATE / 2, XAUDIO2_LOOP_INFINITE, 0);
            M(bg[i], SubmitSourceBuffer, &b, 0);
            M(bg[i], Start, 0, 0);
        }
    }
    int made = 0, refused = 0;
    for (int c = 0; c < CHURN; c++) {
        VCB *v = &churn_cb_[c];
        vcb_init(v);
        IXAudio2SourceVoice *s = 0;
        IXAudio2SubmixVoice *sub = 0;
        XAUDIO2_SEND_DESCRIPTOR d;
        XAUDIO2_VOICE_SENDS ss = {1, &d};
        if (c % 10 == 0 && M(x, CreateSubmixVoice, &sub, 1, RATE, 0, 0, 0, 0) == S_OK) {
            d.Flags = 0;
            d.pOutputVoice = (IXAudio2Voice *)sub;
        }
        if (M(x, CreateSourceVoice, &s, &f, 0, 2.0f, &v->iface, sub ? &ss : 0, 0) != S_OK || !s) {
            refused++;
            if (sub)
                M(sub, DestroyVoice);
            continue;
        }
        made++;
        for (int k = 0; k < 3; k++) {
            XAUDIO2_BUFFER b;
            buf(&b, 480 * (k + 1), 0, (void *)(ULONG_PTR)(k + 1));
            M(s, SubmitSourceBuffer, &b, 0);
        }
        M(s, Start, 0, 0);
        if (sub)
            M(sub, DestroyVoice);  // a send target: it stays (r1)
        if (c % 2)
            Sleep(c % 3);
        M(s, DestroyVoice);  // half with buffers still queued
        v->closed = 1;
        if (sub)
            M(sub, DestroyVoice);  // now it goes
    }
    EQ("made", made, CHURN);
    EQ("refused", refused, 0);
    Sleep(100);
    LONG late = 0, calls = 0;
    for (int c = 0; c < CHURN; c++) {
        late += churn_cb_[c].late;
        calls += churn_cb_[c].calls;
    }
    EQ("late-callbacks", late, 0);
    YES("some-callbacks", calls > 0);
    XAUDIO2_PERFORMANCE_DATA p;
    memset(&p, 0, sizeof p);
    M(x, GetPerformanceData, &p);
    EQ("sources-left", p.TotalSourceVoiceCount, 4);
    EQ("submixes-left", p.ActiveSubmixVoiceCount, 0);
    for (int i = 0; i < 4; i++)
        if (bg[i])
            M(bg[i], DestroyVoice);
    M(m, DestroyVoice);
    EQ("release", M(x, Release), 0);
    YES("bounded-20s", GetTickCount64() - t < 20000);
    end();
}

#define CBD 40
static VCB cbd_cb_[CBD];

/// [minwine] DestroyVoice from OnBufferEnd (D550 item 7: deferred to the
/// pass's end; Windows keeps calling the voice, D554 item 9).
static void family_cb_destroy(void) {
    begin("cb-destroy");
    if (native_) {
        out("observe cb-destroy skipped (invalid on Windows)\n");
        return;
    }
    ULONGLONG t = GetTickCount64();
    IXAudio2 *x = engine();
    IXAudio2MasteringVoice *m = x ? master(x) : 0;
    if (!m) {
        EQ("setup", 0, 1);
        end();
        return;
    }
    WAVEFORMATEX f = pcm16(1);
    for (int i = 0; i < CBD; i++) {
        VCB *v = &cbd_cb_[i];
        vcb_init(v);
        IXAudio2SourceVoice *s = 0;
        if (M(x, CreateSourceVoice, &s, &f, 0, 2.0f, &v->iface, 0, 0) != S_OK || !s) {
            EQ("create", i, -1);
            continue;
        }
        v->self = s;
        for (int k = 0; k < 2; k++) {
            XAUDIO2_BUFFER b;
            buf(&b, 480, 0, 0);
            M(s, SubmitSourceBuffer, &b, 0);
        }
        M(s, Start, 0, 0);
    }
    for (int w = 0; w < 300; w++) {
        int all = 1;
        for (int i = 0; i < CBD; i++)
            all &= cbd_cb_[i].destroyed != 0;
        if (all)
            break;
        Sleep(10);
    }
    Sleep(100);
    LONG destroyed = 0, late = 0, ends = 0;
    for (int i = 0; i < CBD; i++) {
        destroyed += cbd_cb_[i].destroyed;
        late += cbd_cb_[i].late;
        ends += cbd_cb_[i].buffer_ends;
    }
    EQ("destroyed", destroyed, CBD);
    EQ("late-callbacks", late, 0);
    EQ("buffer-ends", ends, CBD);
    XAUDIO2_PERFORMANCE_DATA p;
    memset(&p, 0, sizeof p);
    M(x, GetPerformanceData, &p);
    EQ("sources-left", p.TotalSourceVoiceCount, 0);
    M(m, DestroyVoice);
    EQ("release", M(x, Release), 0);
    YES("bounded-10s", GetTickCount64() - t < 10000);
    end();
}

#define RP 20
static VCB rp_cb_[RP][2];
static ECB rp_ecb_[RP];

/// Release while voices play with buffers queued (documented: Release
/// destroys the engine's voices; no callback after it returns).
static void family_release_playing(void) {
    begin("release-playing");
    ULONGLONG t = GetTickCount64();
    WAVEFORMATEX f = pcm16(1);
    for (int i = 0; i < RP; i++) {
        IXAudio2 *x = engine();
        IXAudio2MasteringVoice *m = x ? master(x) : 0;
        if (!m) {
            EQ("setup", i, -1);
            if (x)
                M(x, Release);
            continue;
        }
        ECB *e = &rp_ecb_[i];
        ecb_init(e);
        M(x, RegisterForCallbacks, &e->iface);
        for (int k = 0; k < 2; k++) {
            VCB *v = &rp_cb_[i][k];
            vcb_init(v);
            IXAudio2SourceVoice *s = 0;
            if (M(x, CreateSourceVoice, &s, &f, 0, 2.0f, &v->iface, 0, 0) == S_OK && s) {
                for (int q = 0; q < 4; q++) {
                    XAUDIO2_BUFFER b;
                    buf(&b, RATE / 4, 0, 0);
                    M(s, SubmitSourceBuffer, &b, 0);
                }
                M(s, Start, 0, 0);
            }
        }
        Sleep(15 + i % 5);
        ULONG r = M(x, Release);
        e->closed = 1;
        rp_cb_[i][0].closed = rp_cb_[i][1].closed = 1;
        EQ("release", r, 0);
    }
    Sleep(100);
    LONG late = 0, calls = 0;
    for (int i = 0; i < RP; i++) {
        late += rp_ecb_[i].late + rp_cb_[i][0].late + rp_cb_[i][1].late;
        calls += rp_cb_[i][0].calls;
    }
    EQ("late-callbacks", late, 0);
    YES("played", calls > 0);
    YES("bounded-15s", GetTickCount64() - t < 15000);
    end();
}

#define RC 10
static ECB rc_ecb_[RC];

/// [minwine] The engine's last Release from OnProcessingPassEnd (D550 item
/// 7, D555: the thread ends the engine after its pass; Windows' call never
/// returns there, D560 item 7).
static void family_release_cb(void) {
    begin("release-cb");
    if (native_) {
        out("observe release-cb skipped (Windows' Release there never returns, r3)\n");
        return;
    }
    ULONGLONG t = GetTickCount64();
    for (int i = 0; i < RC; i++) {
        IXAudio2 *x = engine();
        IXAudio2MasteringVoice *m = x ? master(x) : 0;
        if (!m) {
            EQ("setup", i, -1);
            if (x)
                M(x, Release);
            continue;
        }
        ECB *e = &rc_ecb_[i];
        ecb_init(e);
        e->done = CreateEventW(0, TRUE, FALSE, 0);
        e->release = x;
        WAVEFORMATEX f = pcm16(1);
        IXAudio2SourceVoice *s = 0;
        if (M(x, CreateSourceVoice, &s, &f, 0, 2.0f, 0, 0, 0) == S_OK && s) {
            XAUDIO2_BUFFER b;
            buf(&b, RATE / 2, XAUDIO2_LOOP_INFINITE, 0);
            M(s, SubmitSourceBuffer, &b, 0);
            M(s, Start, 0, 0);
        }
        M(x, RegisterForCallbacks, &e->iface);
        EQ("released", WaitForSingleObject(e->done, 3000), WAIT_OBJECT_0);
        CloseHandle(e->done);
    }
    Sleep(100);
    LONG late = 0;
    for (int i = 0; i < RC; i++)
        late += rc_ecb_[i].late;
    EQ("late-callbacks", late, 0);
    YES("bounded-10s", GetTickCount64() - t < 10000);
    end();
}

#define ENGINES 40

static void family_engines(void) {
    begin("engines");
    ULONGLONG t = GetTickCount64();
    int ok = 0;
    for (int i = 0; i < ENGINES; i++) {
        IXAudio2 *x = engine();
        if (!x)
            continue;
        IXAudio2MasteringVoice *m = master(x);
        if (m && i % 2)
            M(m, DestroyVoice);
        if (M(x, Release) == 0 && m)
            ok++;
    }
    EQ("cycles", ok, ENGINES);
    YES("bounded-20s", GetTickCount64() - t < 20000);
    end();
}

void entry(void) {
    HMODULE combase = LoadLibraryW(L"combase.dll");
    native_ = !(combase && GetProcAddress(combase, "minwine_com_set_pump"));
    if (native_)
        out("observe native yes\n");
    HMODULE ole32 = LoadLibraryW(L"ole32.dll");
    coinit_fn coinit = ole32 ? (coinit_fn)(void *)GetProcAddress(ole32, "CoInitializeEx") : 0;
    HMODULE xa = LoadLibraryW(L"xaudio2_9.dll");
    create_ = xa ? (create_fn)(void *)GetProcAddress(xa, "XAudio2Create") : 0;
    if (!create_ || !coinit || coinit(0, COINIT_MULTITHREADED) != S_OK) {
        out("FAIL setup\nm9 xaudio2 stress: fail\n");
        ExitProcess(1);
    }
    family_churn();
    family_cb_destroy();
    family_release_playing();
    family_release_cb();
    family_engines();
    EQ("late-total", late_total_, 0);
    out(failures ? "m9 xaudio2 stress: fail\n" : "m9 xaudio2 stress: pass\n");
    ExitProcess(failures > 255 ? 255 : failures);
}
