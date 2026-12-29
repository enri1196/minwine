// level: crt
// link: ole32
// cflags: -D_WIN32_WINNT=0x0A00
//
// M11, D1603: a program's own effects in XAudio2 2.9. Each is a COM object of
// this program with IXAPO and IXAPOParameters. They can multiply by a level
// (their parameters), exchange the left and the right, put one channel on the
// right of two, and say that their output is silence.
//
//   refused  no effect, one that cannot be locked or registered; taken: one
//            twice in a chain and in two, an effect without parameters
//   order    the calls of a silent voice's effect and the threads they come on,
//            its references, what LockForProcess and Process are given, and its
//            parameters, of two sizes
//   silence  an effect that leaves noise in a buffer it calls silent, and what
//            the next one gets
//   source   (at 1 s) left 600 Hz at 0.25 through one that exchanges the
//            channels and cannot work in place: right 600 Hz
//   submix   (at 3 s) left 700 Hz at 0.2, doubled by the submix voice's
//   master   (at 5.5 s) right 1200 Hz at 0.3, exchanged by the mastering voice's:
//            left 1200 Hz
//   split    (at 7.5 s) one channel of 44100 Hz, 500 Hz at 0.35, put on the right
//            of two
//
// Self-checking: "<check>: ok" or "<check>: FAIL (got, wanted)"; exits with
// the failures. The order, the references, what is refused and the rate that a
// source voice's effect gets are Windows' (native runs r1, `xapo-*`, D554, and
// 52524971790, docs/m11-evidence/xaudio2-r1-windows, D1604); the answer for an
// object without IXAPO and the silence rules are inferred.
#define COBJMACROS
#define INITGUID
#include <windows.h>
#include <xaudio2.h>
#include <xapo.h>
#include <math.h>
#include <stddef.h>
#include <stdio.h>

#define INVALID_CALL 0x88960001u
#define REFUSES 0x8007000eu

static int failures;
static ULONGLONG t0_;

static void check(const char *what, long long got, long long want) {
    if (got == want) {
        printf("%s: ok\n", what);
        return;
    }
    printf("%s: FAIL (%lld, %lld)\n", what, got, want);
    failures++;
}
#define HR(what, got, want) check(what, (long long)(unsigned)(got), (long long)(unsigned)(want))

static void at_ms(ULONGLONG ms) {
    while (GetTickCount64() - t0_ < ms)
        Sleep(1);
}

// ------------------------------------------------------------ the effects

DEFINE_GUID(IID_apo, 0xa410b984, 0x9839, 0x4819, 0xa0, 0xbe, 0x28, 0x56, 0xae, 0x6b, 0x3a, 0xdb);
DEFINE_GUID(IID_params, 0x26d95c66, 0x80f2, 0x499a, 0xad, 0x54, 0x5a, 0xe7, 0xf0, 0x1c, 0x6d, 0x98);

enum mode { GAIN, SWAP, SPLIT, SILENCE };

struct effect {
    IXAPOVtbl *vtbl;
    IXAPOParametersVtbl *params;
    enum mode mode;
    UINT32 flags, buffers;
    BOOL no_params;
    HRESULT reg_answer;
    HRESULT lock_answer;
    IXAudio2Voice *ask;  // Asked for its volume in LockForProcess and Process.
    LONG asked;
    float level;
    volatile LONG refs;
    char trace[64];
    volatile LONG traced, processed, off_thread, disabled;
    UINT32 in_channels, out_channels, rate, max_frames, frames, set_bytes;
    WORD bits, block;
    BOOL in_place, silent_was_silent, noise;
    DWORD made_on;
};

static struct effect *of(IXAPO *i) {
    return (struct effect *)i;
}
static struct effect *of_params(IXAPOParameters *p) {
    return (struct effect *)((char *)p - offsetof(struct effect, params));
}

/// One letter a call, a capital on another thread than the program's.
static void trace(struct effect *e, char c) {
    LONG n = InterlockedIncrement(&e->traced) - 1;
    if (n < 60)
        e->trace[n] = GetCurrentThreadId() == e->made_on ? c : (char)(c - 32);
}

static HRESULT WINAPI qi(IXAPO *i, REFIID iid, void **out) {
    struct effect *e = of(i);
    *out = NULL;
    if (IsEqualGUID(iid, &IID_IUnknown) || IsEqualGUID(iid, &IID_apo))
        *out = i;
    else if (IsEqualGUID(iid, &IID_params) && !e->no_params)
        *out = &e->params;
    else
        return E_NOINTERFACE;
    InterlockedIncrement(&e->refs);
    return S_OK;
}
static ULONG WINAPI add_ref(IXAPO *i) {
    return InterlockedIncrement(&of(i)->refs);
}
static ULONG WINAPI release(IXAPO *i) {
    return InterlockedDecrement(&of(i)->refs);
}
static HRESULT WINAPI registration(IXAPO *i, XAPO_REGISTRATION_PROPERTIES **out) {
    trace(of(i), 'r');
    if (of(i)->reg_answer != S_OK)
        return of(i)->reg_answer;
    XAPO_REGISTRATION_PROPERTIES *r = CoTaskMemAlloc(sizeof *r);
    memset(r, 0, sizeof *r);
    r->Flags = of(i)->flags;
    r->MajorVersion = 1;
    r->MinInputBufferCount = r->MaxInputBufferCount = r->MinOutputBufferCount = r->MaxOutputBufferCount = of(i)->buffers;
    *out = r;
    return S_OK;
}
static HRESULT WINAPI format_supported(IXAPO *i, const WAVEFORMATEX *a, const WAVEFORMATEX *b, WAVEFORMATEX **out) {
    (void)a, (void)b, (void)out;
    trace(of(i), 'f');
    return S_OK;
}
static HRESULT WINAPI initialize(IXAPO *i, const void *data, UINT32 bytes) {
    (void)data, (void)bytes;
    trace(of(i), 'i');
    return S_OK;
}
static void WINAPI reset(IXAPO *i) {
    trace(of(i), 'z');
}
static void ask(struct effect *e) {
    if (!e->ask)
        return;
    float volume = 0;
    IXAudio2Voice_GetVolume(e->ask, &volume);
    IXAudio2Voice_SetVolume(e->ask, volume, 0);
    e->asked++;
}
static HRESULT WINAPI lock(IXAPO *i, UINT32 ins, const XAPO_LOCKFORPROCESS_BUFFER_PARAMETERS *in, UINT32 outs,
                           const XAPO_LOCKFORPROCESS_BUFFER_PARAMETERS *out) {
    struct effect *e = of(i);
    trace(e, 'l');
    if (ins != 1 || outs != 1 || in->MaxFrameCount != out->MaxFrameCount)
        return E_INVALIDARG;
    e->in_channels = in->pFormat->nChannels;
    e->out_channels = out->pFormat->nChannels;
    e->rate = in->pFormat->nSamplesPerSec == out->pFormat->nSamplesPerSec ? in->pFormat->nSamplesPerSec : 0;
    e->max_frames = in->MaxFrameCount;
    e->bits = in->pFormat->wBitsPerSample;
    e->block = in->pFormat->nBlockAlign;
    ask(e);
    return e->lock_answer;
}
static void WINAPI unlock(IXAPO *i) {
    trace(of(i), 'u');
}
static void WINAPI process(IXAPO *i, UINT32 ins, const XAPO_PROCESS_BUFFER_PARAMETERS *in, UINT32 outs,
                           XAPO_PROCESS_BUFFER_PARAMETERS *out, BOOL enabled) {
    struct effect *e = of(i);
    const float *from = in->pBuffer;
    float *to = out->pBuffer;
    if (InterlockedIncrement(&e->processed) == 1) {
        trace(e, 'p');
        ask(e);
    }
    if (GetCurrentThreadId() != e->made_on)
        e->off_thread = 1;
    if (ins != 1 || outs != 1 || in->ValidFrameCount > e->max_frames)
        return;
    e->frames = in->ValidFrameCount;
    e->in_place = from == to;
    if (!enabled)
        e->disabled = 1;
    if (in->BufferFlags == XAPO_BUFFER_SILENT)
        e->silent_was_silent = TRUE;
    for (UINT32 n = 0; n < in->ValidFrameCount * e->in_channels; n++)
        if (from[n] != 0) {
            e->noise = TRUE;
            // A buffer that is called silent and has sound in it.
            if (in->BufferFlags == XAPO_BUFFER_SILENT)
                e->silent_was_silent = 2;
        }
    for (UINT32 n = 0; n < in->ValidFrameCount; n++) {
        const float *f = from + n * e->in_channels;
        float *t = to + n * e->out_channels;
        switch (enabled ? e->mode : GAIN) {
        case GAIN:
            for (UINT32 c = 0; c < e->out_channels; c++)
                t[c] = f[c] * (enabled ? e->level : 1);
            break;
        case SWAP:
            t[0] = f[1];
            t[1] = f[0];
            break;
        case SPLIT:
            t[0] = 0;
            t[1] = f[0];
            break;
        case SILENCE:
            for (UINT32 c = 0; c < e->out_channels; c++)
                t[c] = 0.5f;
            break;
        }
    }
    out->ValidFrameCount = in->ValidFrameCount;
    out->BufferFlags = e->mode == SILENCE ? XAPO_BUFFER_SILENT : XAPO_BUFFER_VALID;
}
static UINT32 WINAPI calc(IXAPO *i, UINT32 frames) {
    (void)i;
    return frames;
}
static IXAPOVtbl vtbl_ = {qi,    add_ref, release, registration, format_supported, format_supported, initialize,
                          reset, lock,    unlock,  process,      calc,             calc};

static HRESULT WINAPI p_qi(IXAPOParameters *p, REFIID iid, void **out) {
    return qi((IXAPO *)of_params(p), iid, out);
}
static ULONG WINAPI p_add_ref(IXAPOParameters *p) {
    return add_ref((IXAPO *)of_params(p));
}
static ULONG WINAPI p_release(IXAPOParameters *p) {
    return release((IXAPO *)of_params(p));
}
static void WINAPI p_set(IXAPOParameters *p, const void *data, UINT32 bytes) {
    struct effect *e = of_params(p);
    trace(e, 's');
    e->set_bytes = bytes;
    if (bytes >= sizeof(float))
        memcpy(&e->level, data, sizeof(float));
}
static void WINAPI p_get(IXAPOParameters *p, void *data, UINT32 bytes) {
    struct effect *e = of_params(p);
    trace(e, 'g');
    if (bytes >= sizeof(float))
        memcpy(data, &e->level, sizeof(float));
}
static IXAPOParametersVtbl params_ = {p_qi, p_add_ref, p_release, p_set, p_get};

#define ANY (XAPO_FLAG_FRAMERATE_MUST_MATCH | XAPO_FLAG_BITSPERSAMPLE_MUST_MATCH | XAPO_FLAG_BUFFERCOUNT_MUST_MATCH)
#define SAME (ANY | XAPO_FLAG_CHANNELS_MUST_MATCH | XAPO_FLAG_INPLACE_SUPPORTED)

static struct effect make(enum mode mode, UINT32 flags) {
    struct effect e;
    memset(&e, 0, sizeof e);
    e.vtbl = &vtbl_;
    e.params = &params_;
    e.mode = mode;
    e.flags = flags;
    e.buffers = 1;
    e.level = 1;
    e.refs = 1;
    e.made_on = GetCurrentThreadId();
    return e;
}

// ------------------------------------------------------------ the voices

static IXAudio2 *engine_;
static IXAudio2MasteringVoice *master_;
#define RATE 48000
static float sound_[2 * 2 * RATE];

/// `ms` of `hz` at `level` in `channel` of `channels`.
static XAUDIO2_BUFFER tone(int channel, int channels, int rate, double hz, double level, int ms) {
    int frames = rate / 1000 * ms;
    memset(sound_, 0, sizeof sound_);
    for (int n = 0; n < frames; n++)
        sound_[n * channels + channel] = (float)(level * sin(2 * 3.14159265358979 * hz * n / rate));
    XAUDIO2_BUFFER b;
    memset(&b, 0, sizeof b);
    b.Flags = XAUDIO2_END_OF_STREAM;
    b.AudioBytes = frames * channels * sizeof(float);
    b.pAudioData = (const BYTE *)sound_;
    return b;
}

static WAVEFORMATEX format_of(int channels, int rate) {
    WAVEFORMATEX f = {WAVE_FORMAT_IEEE_FLOAT, (WORD)channels, rate, rate * channels * 4, (WORD)(channels * 4), 32, 0};
    return f;
}

static HRESULT source(IXAudio2SourceVoice **v, int channels, int rate, XAUDIO2_VOICE_SENDS *sends,
                      XAUDIO2_EFFECT_CHAIN *chain) {
    WAVEFORMATEX f = format_of(channels, rate);
    *v = NULL;
    return IXAudio2_CreateSourceVoice(engine_, v, &f, 0, XAUDIO2_DEFAULT_FREQ_RATIO, NULL, sends, chain);
}

#define DESCRIBE(e, channels) {(IUnknown *)(e), TRUE, channels}
#define CHAIN(d) {sizeof(d) / sizeof *(d), d}

static void play(IXAudio2SourceVoice *v, XAUDIO2_BUFFER b) {
    HR("  submit", IXAudio2SourceVoice_SubmitSourceBuffer(v, &b, NULL), S_OK);
    HR("  start", IXAudio2SourceVoice_Start(v, 0, 0), S_OK);
}

static HRESULT WINAPI other_qi(IUnknown *This, REFIID iid, void **out) {
    (void)This, (void)iid;
    *out = NULL;
    return E_NOINTERFACE;
}
static ULONG WINAPI other_count(IUnknown *This) {
    (void)This;
    return 1;
}
static IUnknownVtbl other_vtbl = {other_qi, other_count, other_count};
static IUnknown other_ = {&other_vtbl};

static void refused(void) {
    IXAudio2SourceVoice *v;
    XAUDIO2_EFFECT_DESCRIPTOR none[] = {DESCRIBE(&other_, 2)};
    XAUDIO2_EFFECT_CHAIN c0 = CHAIN(none);
    HR("no IXAPO", source(&v, 2, RATE, NULL, &c0), E_NOINTERFACE);

    struct effect e = make(GAIN, SAME), f = make(GAIN, SAME);
    XAUDIO2_EFFECT_DESCRIPTOR one[] = {DESCRIBE(&f, 2)}, two[] = {DESCRIBE(&e, 2), DESCRIBE(&f, 2)},
                              twice[] = {DESCRIBE(&e, 2), DESCRIBE(&e, 2)};
    XAUDIO2_EFFECT_CHAIN c1 = CHAIN(one), c2 = CHAIN(two), c3 = CHAIN(twice);
    f.buffers = 2;
    HR("two buffers", source(&v, 2, RATE, NULL, &c1), INVALID_CALL);
    check("  asked once, not locked", strcmp(f.trace, "r"), 0);
    check("  references", f.refs, 1);
    f = make(GAIN, SAME);
    f.reg_answer = (HRESULT)REFUSES;
    HR("not registered", source(&v, 2, RATE, NULL, &c1), INVALID_CALL);
    f = make(GAIN, SAME);
    // The flag is the effect's to keep.
    one[0].OutputChannels = 1;
    HR("other channels", source(&v, 2, RATE, NULL, &c1), S_OK);
    check("  locked", f.in_channels * 100 + f.out_channels, 201);
    if (v)
        IXAudio2SourceVoice_DestroyVoice(v);
    f = make(GAIN, SAME);
    HR("twice in a chain", source(&v, 2, RATE, NULL, &c3), S_OK);
    check("  its calls", strcmp(e.trace, "rrrlrl"), 0);
    check("  references", e.refs, 5);
    IXAudio2SourceVoice *w;
    HR("in another chain too", source(&w, 2, RATE, NULL, &c2), S_OK);
    check("  references", e.refs, 7);
    if (w)
        IXAudio2SourceVoice_DestroyVoice(w);
    if (v)
        IXAudio2SourceVoice_DestroyVoice(v);
    v = NULL;
    check("  released", e.refs + f.refs, 2);
    f = make(GAIN, SAME);
    memset(e.trace, 0, sizeof e.trace);
    e.traced = 0;
    f.lock_answer = (HRESULT)REFUSES;
    HR("the second is not locked", source(&v, 2, RATE, NULL, &c2), REFUSES);
    check("  no voice", v == NULL, 1);
    check("  the first is unlocked", strcmp(e.trace, "rrlu"), 0);
    check("  and the second", strcmp(f.trace, "rrlu"), 0);
    check("  references", e.refs + f.refs, 2);

    f = make(GAIN, SAME);
    f.no_params = TRUE;
    XAUDIO2_EFFECT_DESCRIPTOR plain[] = {DESCRIBE(&f, 2)};
    XAUDIO2_EFFECT_CHAIN c4 = CHAIN(plain);
    float level = 1;
    HR("no IXAPOParameters", source(&v, 2, RATE, NULL, &c4), S_OK);
    if (!v)
        return;
    HR("  SetEffectParameters", IXAudio2SourceVoice_SetEffectParameters(v, 0, &level, 4, 0), S_OK);
    HR("  GetEffectParameters", IXAudio2SourceVoice_GetEffectParameters(v, 0, &level, 4), S_OK);
    IXAudio2SourceVoice_DestroyVoice(v);
    check("  references", f.refs, 1);
}

static void wait_for(volatile LONG *what, LONG least) {
    for (int i = 0; i < 2000 && *what < least; i++)
        Sleep(1);
}

static void order(void) {
    struct effect e = make(GAIN, SAME);
    XAUDIO2_EFFECT_DESCRIPTOR d[] = {DESCRIBE(&e, 2)};
    XAUDIO2_EFFECT_CHAIN c = CHAIN(d);
    IXAudio2SourceVoice *v;
    HR("a voice with an effect", source(&v, 2, RATE, NULL, &c), S_OK);
    if (!v)
        return;
    check("its calls: registered twice, locked", strcmp(e.trace, "rrl"), 0);
    check("its references", e.refs, 3);
    check("its rate", e.rate, RATE);
    check("its channels", e.in_channels * 100 + e.out_channels, 202);
    check("its format", e.bits * 100 + e.block, 3208);
    check("the most frames", e.max_frames, RATE / 100);
    float two[2] = {0, 7}, got = 9;
    HR("GetEffectParameters", IXAudio2SourceVoice_GetEffectParameters(v, 0, &got, sizeof got), S_OK);
    check("  the level", got == 1, 1);
    HR("  of no bytes", IXAudio2SourceVoice_SetEffectParameters(v, 0, two, 0, 0), INVALID_CALL);
    HR("SetEffectParameters", IXAudio2SourceVoice_SetEffectParameters(v, 0, two, sizeof two, 0), S_OK);
    check("  not on this thread", strcmp(e.trace, "rrlg"), 0);
    // The level is 0 before the first pass: nothing is heard.
    play(v, tone(0, 2, RATE, 1000, 0.4, 2000));
    wait_for(&e.processed, 3);
    check("on the engine's thread", strcmp(e.trace, "rrlgSP"), 0);
    check("  never on this one", e.off_thread, 1);
    check("  its bytes", e.set_bytes, sizeof two);
    check("  frames", e.frames, RATE / 100);
    check("  in place", e.in_place, 1);
    check("  sound came", e.noise, 1);
    check("  no sound called silence", e.silent_was_silent != 2, 1);
    HR("SetEffectParameters, fewer bytes", IXAudio2SourceVoice_SetEffectParameters(v, 0, two, 4, 0), S_OK);
    wait_for(&e.processed, e.processed + 3);
    check("  as many", e.set_bytes, 4);
    HR("DisableEffect with no output", IXAudio2SourceVoice_SetVolume(v, 0, 0), S_OK);
    HR("  DisableEffect", IXAudio2SourceVoice_DisableEffect(v, 0, 0), S_OK);
    wait_for(&e.disabled, 1);
    check("  processed, not enabled", e.disabled, 1);

    // Another chain, whose effect calls XAudio2 while it is locked.
    HR("SetEffectChain, the same", IXAudio2SourceVoice_SetEffectChain(v, &c), S_OK);
    LONG n = (LONG)strlen(e.trace);
    check("  locked before the old one is unlocked", n > 4 && !strcmp(e.trace + n - 4, "rrlu"), 1);
    check("  references", e.refs, 3);
    struct effect f = make(GAIN, SAME);
    f.level = 0;
    f.ask = (IXAudio2Voice *)v;
    XAUDIO2_EFFECT_DESCRIPTOR d2[] = {DESCRIBE(&f, 2)};
    XAUDIO2_EFFECT_CHAIN c2 = CHAIN(d2);
    HR("SetEffectChain", IXAudio2SourceVoice_SetEffectChain(v, &c2), S_OK);
    check("  the old one is unlocked", e.trace[strlen(e.trace) - 1], 'u');
    check("  and released", e.refs, 1);
    check("  the new one has its references", f.refs, 3);
    wait_for(&f.processed, 2);
    check("  it calls XAudio2 when locked and in a pass", f.asked, 2);
    struct effect wide = make(GAIN, ANY);
    XAUDIO2_EFFECT_DESCRIPTOR d3[] = {DESCRIBE(&wide, 1)};
    XAUDIO2_EFFECT_CHAIN c3 = CHAIN(d3);
    HR("SetEffectChain, other channels", IXAudio2SourceVoice_SetEffectChain(v, &c3), INVALID_CALL);
    check("  not locked", strcmp(wide.trace, "r"), 0);
    check("  released", wide.refs, 1);
    HR("SetEffectChain, none", IXAudio2SourceVoice_SetEffectChain(v, NULL), S_OK);
    check("  released", f.refs, 1);
    HR("SetEffectChain, the first again", IXAudio2SourceVoice_SetEffectChain(v, &c), S_OK);
    IXAudio2SourceVoice_DestroyVoice(v);
    check("DestroyVoice unlocks it", e.trace[strlen(e.trace) - 1], 'u');
    check("  and releases it", e.refs, 1);
}

static void silence(void) {
    struct effect liar = make(SILENCE, SAME), next = make(GAIN, SAME);
    XAUDIO2_EFFECT_DESCRIPTOR d[] = {DESCRIBE(&liar, 2), DESCRIBE(&next, 2)};
    XAUDIO2_EFFECT_CHAIN c = CHAIN(d);
    IXAudio2SourceVoice *v;
    HR("silence", source(&v, 2, RATE, NULL, &c), S_OK);
    if (!v)
        return;
    play(v, tone(1, 2, RATE, 1000, 0.4, 2000));
    wait_for(&next.processed, 5);
    check("  the next gets silence", next.silent_was_silent, 1);
    check("  and no noise", next.noise, 0);
    IXAudio2SourceVoice_DestroyVoice(v);
}

/// The effect of the voice that the engine's end takes.
static struct effect split;

static void sounds(void) {
    IXAudio2SourceVoice *v;
    struct effect swap = make(SWAP, ANY | XAPO_FLAG_CHANNELS_MUST_MATCH);
    XAUDIO2_EFFECT_DESCRIPTOR d[] = {DESCRIBE(&swap, 2)};
    XAUDIO2_EFFECT_CHAIN c = CHAIN(d);
    HR("source", source(&v, 2, RATE, NULL, &c), S_OK);
    at_ms(1000);
    play(v, tone(0, 2, RATE, 600, 0.25, 1200));
    at_ms(2700);
    check("  not in place", swap.in_place, 0);
    IXAudio2SourceVoice_DestroyVoice(v);

    struct effect gain = make(GAIN, SAME);
    XAUDIO2_EFFECT_DESCRIPTOR d2[] = {DESCRIBE(&gain, 2)};
    XAUDIO2_EFFECT_CHAIN c2 = CHAIN(d2);
    IXAudio2SubmixVoice *mix = NULL;
    HR("submix", IXAudio2_CreateSubmixVoice(engine_, &mix, 2, 44100, 0, 0, NULL, &c2), S_OK);
    if (!mix)
        return;
    check("  its effect's rate", gain.rate, RATE);
    check("  the most frames", gain.max_frames, RATE / 100);
    float twice = 2;
    HR("  its level", IXAudio2SubmixVoice_SetEffectParameters(mix, 0, &twice, sizeof twice, 0), S_OK);
    XAUDIO2_SEND_DESCRIPTOR send = {0, (IXAudio2Voice *)mix};
    XAUDIO2_VOICE_SENDS sends = {1, &send};
    HR("  a source to it", source(&v, 2, RATE, &sends, NULL), S_OK);
    at_ms(3000);
    play(v, tone(0, 2, RATE, 700, 0.2, 1200));
    at_ms(4700);
    IXAudio2SourceVoice_DestroyVoice(v);
    IXAudio2SubmixVoice_DestroyVoice(mix);
    check("  references", gain.refs, 1);

    HR("master", IXAudio2MasteringVoice_SetEffectChain(master_, &c), S_OK);
    HR("  a source", source(&v, 2, RATE, NULL, NULL), S_OK);
    at_ms(5500);
    play(v, tone(1, 2, RATE, 1200, 0.3, 1200));
    at_ms(7200);
    IXAudio2SourceVoice_DestroyVoice(v);
    HR("  no more", IXAudio2MasteringVoice_SetEffectChain(master_, NULL), S_OK);
    check("  references", swap.refs, 1);

    split = make(SPLIT, ANY);
    XAUDIO2_EFFECT_DESCRIPTOR d3[] = {DESCRIBE(&split, 2)};
    XAUDIO2_EFFECT_CHAIN c3 = CHAIN(d3);
    HR("split", source(&v, 1, 44100, NULL, &c3), S_OK);
    if (!v)
        return;
    check("  its rate is the target's", split.rate, RATE);
    check("  its channels", split.in_channels * 100 + split.out_channels, 102);
    HR("  its chain stays as wide", IXAudio2SourceVoice_SetEffectChain(v, NULL), INVALID_CALL);
    at_ms(7500);
    play(v, tone(0, 1, 44100, 500, 0.35, 1200));
    at_ms(9200);
}

int main(void) {
    setvbuf(stdout, NULL, _IONBF, 0);
    t0_ = GetTickCount64();
    CoInitializeEx(NULL, COINIT_MULTITHREADED);
    HMODULE dll = LoadLibraryW(L"xaudio2_9.dll");
    HRESULT(WINAPI * create)(IXAudio2 **, UINT32, XAUDIO2_PROCESSOR) =
        dll ? (void *)GetProcAddress(dll, "XAudio2Create") : NULL;
    if (!create) {
        printf("no XAudio2Create\n");
        return 102;
    }
    HR("XAudio2Create", create(&engine_, 0, XAUDIO2_DEFAULT_PROCESSOR), S_OK);
    struct effect first = make(GAIN, SAME);
    XAUDIO2_EFFECT_DESCRIPTOR d[] = {DESCRIBE(&first, 2)};
    XAUDIO2_EFFECT_CHAIN c = CHAIN(d);
    HR("CreateMasteringVoice with an effect",
       IXAudio2_CreateMasteringVoice(engine_, &master_, 2, RATE, 0, NULL, &c, AudioCategory_GameEffects), S_OK);
    if (!master_)
        return 103;
    check("  its references", first.refs, 3);
    wait_for(&first.processed, 2);
    check("  it processes", first.processed >= 2, 1);
    HR("  no more", IXAudio2MasteringVoice_SetEffectChain(master_, NULL), S_OK);
    check("  released", first.refs, 1);
    refused();
    order();
    silence();
    sounds();
    IXAudio2_Release(engine_);
    check("the engine's end releases an effect", split.refs, 1);
    // On the engine's thread or this one: which it is on Windows is not known.
    check("  unlocked", (split.trace[strlen(split.trace) - 1] | 32) == 'u', 1);
    printf("%s\n", failures ? "xapo: fail" : "xapo: pass");
    return failures;
}
