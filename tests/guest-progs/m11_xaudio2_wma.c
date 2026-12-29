// level: crt
// link: ole32
// cflags: -Wno-c23-extensions -D_WIN32_WINNT=0x0A00
//
// M11, D1602: xWMA in XAudio2 2.9. The sound is tests/fixtures/media/
// parts-wmav2.xwma, compiled in: WMA v2, 44100 Hz stereo, 600 Hz on the left
// for its first 1.45 s and then 900 Hz on the right for as long, each at 0.49.
//
//   formats  the source formats taken and refused: WMA v2 and WMA Pro, plain
//            and extensible, and what the voice says of itself
//   buffers  what SubmitSourceBuffer takes and refuses on an xWMA voice, and
//            on a PCM voice with an XAUDIO2_BUFFER_WMA
//   whole    the whole sound, silent: the frames played are what the packets
//            decode to, the callbacks, and no bytes asked for
//   region   (at 0.5 s) 1.2 s of the first part: left 600 Hz. The program
//            frees its array of decoded sizes at once
//   seek     (at 2.7 s) the same voice stopped, flushed, and started again
//            with 1.2 s of the second part: right 900 Hz
//   loop     (at 4.9 s) the first second, played twice: left 600 Hz for 2 s
//   queue    (at 8.5 s) both regions queued on a voice with the extensible
//            format: left 600 Hz, and right 900 Hz right after it
//   pro      (at 16 s) a second of tone-wmapro.xwma, which Windows' encoder
//            made: left 1000 Hz at 0.5
//
// Self-checking: "<check>: ok" or "<check>: FAIL (got, wanted)"; exits with
// the failures. Windows takes the formats (native run r1, `src-xwma2` and
// `src-xwma3`, D554), parts of packets and regions past the end (native run
// 52524971790, D1604), and faults on arrays without sizes, which are refused here.
#define COBJMACROS
#define INITGUID
#include <windows.h>
#include <xaudio2.h>
#include <stdio.h>
#include "m11_xwma.h"

static const _Alignas(4) unsigned char file_[] = {
#embed "../fixtures/media/parts-wmav2.xwma"
};
static const _Alignas(4) unsigned char pro_[] = {
#embed "../fixtures/media/tone-wmapro.xwma"
};

#define INVALID_CALL 0x88960001u
/// Frames: where the second part surely began, and the length of each region.
#define SECOND 70560
#define REGION 52920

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

static LONG starts_, ends_, streams_, loops_, asked_;
static HANDLE done_;

static void WINAPI on_pass_start(IXAudio2VoiceCallback *This, UINT32 bytes) {
    (void)This;
    if (bytes)
        InterlockedIncrement(&asked_);
}
static void WINAPI on_pass_end(IXAudio2VoiceCallback *This) {
    (void)This;
}
static void WINAPI on_stream_end(IXAudio2VoiceCallback *This) {
    (void)This;
    InterlockedIncrement(&streams_);
    SetEvent(done_);
}
static void WINAPI on_buffer_start(IXAudio2VoiceCallback *This, void *context) {
    (void)This, (void)context;
    InterlockedIncrement(&starts_);
}
static void WINAPI on_buffer_end(IXAudio2VoiceCallback *This, void *context) {
    (void)This, (void)context;
    InterlockedIncrement(&ends_);
}
static void WINAPI on_loop_end(IXAudio2VoiceCallback *This, void *context) {
    (void)This, (void)context;
    InterlockedIncrement(&loops_);
}
static void WINAPI on_error(IXAudio2VoiceCallback *This, void *context, HRESULT error) {
    (void)This, (void)context;
    HR("voice error", error, 0);
}
static IXAudio2VoiceCallbackVtbl callback_vtbl = {
    on_pass_start, on_pass_end, on_stream_end, on_buffer_start, on_buffer_end, on_loop_end, on_error,
};
static IXAudio2VoiceCallback callback_ = {&callback_vtbl};

static void reset(void) {
    starts_ = ends_ = streams_ = loops_ = asked_ = 0;
    ResetEvent(done_);
}

static IXAudio2 *engine_;
static struct xwma x_;

static IXAudio2SourceVoice *voice(const WAVEFORMATEX *format) {
    IXAudio2SourceVoice *v = NULL;
    HR("CreateSourceVoice",
       IXAudio2_CreateSourceVoice(engine_, &v, format, 0, XAUDIO2_DEFAULT_FREQ_RATIO, &callback_, NULL, NULL), S_OK);
    if (!v)
        ExitProcess(100);
    return v;
}

static WAVEFORMATEX format_of(WORD tag, WORD channels, DWORD rate, WORD bits, DWORD bytes, WORD align) {
    WAVEFORMATEX f = {tag, channels, rate, bytes, align, bits, 0};
    return f;
}

static WAVEFORMATEXTENSIBLE extensible(WORD codec, WORD channels, DWORD rate) {
    WAVEFORMATEXTENSIBLE e;
    memset(&e, 0, sizeof e);
    e.Format = format_of(WAVE_FORMAT_EXTENSIBLE, channels, rate, 16, x_.format.nAvgBytesPerSec, x_.format.nBlockAlign);
    e.Format.cbSize = 22;
    e.Samples.wValidBitsPerSample = 16;
    static const GUID base = {0, 0x0000, 0x0010, {0x80, 0x00, 0x00, 0xaa, 0x00, 0x38, 0x9b, 0x71}};
    e.SubFormat = base;
    e.SubFormat.Data1 = codec;
    return e;
}

static void source(const char *what, const WAVEFORMATEX *f, HRESULT want) {
    IXAudio2SourceVoice *v = NULL;
    HR(what, IXAudio2_CreateSourceVoice(engine_, &v, f, 0, XAUDIO2_DEFAULT_FREQ_RATIO, NULL, NULL, NULL), want);
    if (!v)
        return;
    XAUDIO2_VOICE_DETAILS d;
    IXAudio2SourceVoice_GetVoiceDetails(v, &d);
    check("  channels", d.InputChannels, f->nChannels);
    check("  rate", d.InputSampleRate, f->nSamplesPerSec);
    check("  flags", d.CreationFlags, 0);
    IXAudio2SourceVoice_DestroyVoice(v);
}

static void formats(void) {
    WAVEFORMATEX f = format_of(0x161, 2, 44100, 16, 6000, 2230);
    source("WMA v2", &f, S_OK);
    f = format_of(0x161, 1, 44100, 16, 6000, 2230);
    source("WMA v2, mono", &f, S_OK);
    f = format_of(0x162, 2, 44100, 16, 6000, 2230);
    source("WMA Pro", &f, S_OK);
    f = format_of(0x162, 6, 48000, 16, 24000, 8192);
    source("WMA Pro, 5.1", &f, S_OK);
    WAVEFORMATEXTENSIBLE e = extensible(0x161, 2, 44100);
    source("extensible WMA v2", &e.Format, S_OK);
    e = extensible(0x162, 2, 48000);
    source("extensible WMA Pro", &e.Format, S_OK);
    f = format_of(0x161, 2, 44100, 16, 6000, 0);
    source("no block alignment", &f, INVALID_CALL);
    f = format_of(0x161, 0, 44100, 16, 6000, 2230);
    source("no channels", &f, INVALID_CALL);
}

static XAUDIO2_BUFFER buffer(UINT32 begin, UINT32 length, UINT32 loops) {
    XAUDIO2_BUFFER b;
    memset(&b, 0, sizeof b);
    b.Flags = XAUDIO2_END_OF_STREAM;
    b.AudioBytes = x_.bytes;
    b.pAudioData = x_.data;
    b.PlayBegin = begin;
    b.PlayLength = length;
    b.LoopCount = loops;
    return b;
}

static void buffers(void) {
    IXAudio2SourceVoice *v = voice(&x_.format);
    const UINT32 frames = x_.dpds[x_.packets - 1] / 4;
    XAUDIO2_BUFFER_WMA w = {x_.dpds, x_.packets};
    XAUDIO2_BUFFER b = buffer(0, 0, 0);
#define SUBMIT(what, voice, b, w, want) HR(what, IXAudio2SourceVoice_SubmitSourceBuffer(voice, b, w), want)
    SUBMIT("whole", v, &b, &w, S_OK);
    SUBMIT("no XAUDIO2_BUFFER_WMA", v, &b, NULL, INVALID_CALL);
    XAUDIO2_BUFFER_WMA bad = {x_.dpds, 0};
    SUBMIT("no packets", v, &b, &bad, INVALID_CALL);
    bad.PacketCount = x_.packets;
    bad.pDecodedPacketCumulativeBytes = NULL;
    SUBMIT("no decoded sizes", v, &b, &bad, INVALID_CALL);
    static const UINT32 nothing[1] = {0};
    bad.pDecodedPacketCumulativeBytes = nothing;
    bad.PacketCount = 1;
    SUBMIT("nothing decoded", v, &b, &bad, INVALID_CALL);
    b.AudioBytes = x_.format.nBlockAlign + 1;
    SUBMIT("a part of a packet", v, &b, &w, S_OK);
    b = buffer(frames - 1, 1, 0);
    SUBMIT("the last frame", v, &b, &w, S_OK);
    b = buffer(frames, 0, 0);
    SUBMIT("PlayBegin at the end", v, &b, &w, INVALID_CALL);
    b = buffer(1, frames, 0);
    SUBMIT("PlayLength past the end", v, &b, &w, S_OK);
    b = buffer(0, 0, XAUDIO2_LOOP_INFINITE);
    SUBMIT("looped", v, &b, &w, S_OK);
    XAUDIO2_VOICE_STATE s;
    IXAudio2SourceVoice_GetState(v, &s, 0);
    check("queued", s.BuffersQueued, 5);
    IXAudio2SourceVoice_DestroyVoice(v);

    WAVEFORMATEX pcm = format_of(WAVE_FORMAT_PCM, 2, 44100, 16, 176400, 4);
    v = voice(&pcm);
    static const short silence[64];
    memset(&b, 0, sizeof b);
    b.AudioBytes = sizeof silence;
    b.pAudioData = (const BYTE *)silence;
    SUBMIT("PCM with an XAUDIO2_BUFFER_WMA", v, &b, &w, INVALID_CALL);
    IXAudio2SourceVoice_DestroyVoice(v);
}

static void whole(void) {
    const UINT32 frames = x_.dpds[x_.packets - 1] / 4;
    IXAudio2SourceVoice *v = voice(&x_.format);
    XAUDIO2_BUFFER_WMA w = {x_.dpds, x_.packets};
    XAUDIO2_BUFFER b = buffer(0, 0, 0);
    reset();
    HR("silent", IXAudio2SourceVoice_SetVolume(v, 0.0f, 0), S_OK);
    // Twice as fast: it is only counted.
    HR("ratio", IXAudio2SourceVoice_SetFrequencyRatio(v, 2.0f, 0), S_OK);
    HR("submit", IXAudio2SourceVoice_SubmitSourceBuffer(v, &b, &w), S_OK);
    HR("start", IXAudio2SourceVoice_Start(v, 0, 0), S_OK);
    check("its end", WaitForSingleObject(done_, 10000), WAIT_OBJECT_0);
    XAUDIO2_VOICE_STATE s;
    IXAudio2SourceVoice_GetState(v, &s, 0);
    check("frames", (long long)s.SamplesPlayed, 0);  // The stream's end sets it back.
    check("queued", s.BuffersQueued, 0);
    check("OnBufferStart", starts_, 1);
    check("OnBufferEnd", ends_, 1);
    check("OnStreamEnd", streams_, 1);
    // The same, not the stream's end.
    b.Flags = 0;
    HR("submit", IXAudio2SourceVoice_SubmitSourceBuffer(v, &b, &w), S_OK);
    for (int i = 0; i < 5000 && ends_ < 2; i++)
        Sleep(1);
    IXAudio2SourceVoice_GetState(v, &s, 0);
    check("frames", (long long)s.SamplesPlayed, frames);
    check("bytes asked for", asked_, 0);
    IXAudio2SourceVoice_DestroyVoice(v);
}

/// Submit a part of the sound, with an array of sizes that is gone after it.
static void submit(IXAudio2SourceVoice *v, UINT32 begin, UINT32 length, UINT32 loops) {
    UINT32 *sizes = VirtualAlloc(NULL, 4096, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE);
    if (!sizes)
        ExitProcess(101);
    memcpy(sizes, x_.dpds, 4 * x_.packets);
    XAUDIO2_BUFFER_WMA w = {sizes, x_.packets};
    XAUDIO2_BUFFER b = buffer(begin, length, loops);
    HR("submit", IXAudio2SourceVoice_SubmitSourceBuffer(v, &b, &w), S_OK);
    memset(&w, 0xcc, sizeof w);
    VirtualFree(sizes, 0, MEM_RELEASE);
}

static void play(void) {
    IXAudio2SourceVoice *v = voice(&x_.format);
    at_ms(500);
    submit(v, 4410, REGION, 0);
    HR("region", IXAudio2SourceVoice_Start(v, 0, 0), S_OK);
    at_ms(2700);
    HR("stop", IXAudio2SourceVoice_Stop(v, 0, 0), S_OK);
    HR("flush", IXAudio2SourceVoice_FlushSourceBuffers(v), S_OK);
    submit(v, SECOND, REGION, 0);
    HR("seek", IXAudio2SourceVoice_Start(v, 0, 0), S_OK);
    at_ms(4900);
    reset();
    submit(v, 0, 44100, 1);
    check("loop", WaitForSingleObject(done_, 5000), WAIT_OBJECT_0);
    check("OnLoopEnd", loops_, 1);
    IXAudio2SourceVoice_DestroyVoice(v);

    WAVEFORMATEXTENSIBLE e = extensible(0x161, 2, 44100);
    v = voice(&e.Format);
    submit(v, 4410, REGION, 0);
    submit(v, SECOND, REGION, 0);
    at_ms(8500);
    HR("queue", IXAudio2SourceVoice_Start(v, 0, 0), S_OK);
    // Its destruction in the middle of the second buffer would be heard.
    at_ms(11500);
    IXAudio2SourceVoice_DestroyVoice(v);
}

/// WMA Pro, from Windows' own encoder.
static void pro(void) {
    x_ = xwma_of(pro_, sizeof pro_);
    IXAudio2SourceVoice *v = voice(&x_.format);
    // The left alone: a recording tells its tones apart by their pitch.
    static const float left[4] = {1, 0, 0, 0};
    HR("the left alone", IXAudio2SourceVoice_SetOutputMatrix(v, NULL, 2, 2, left, 0), S_OK);
    at_ms(16000);
    // More than there is: it plays to the end.
    submit(v, 0, 200000, 0);
    HR("WMA Pro", IXAudio2SourceVoice_Start(v, 0, 0), S_OK);
    XAUDIO2_VOICE_STATE s;
    at_ms(16500);
    IXAudio2SourceVoice_GetState(v, &s, 0);
    check("  plays", s.BuffersQueued, 1);
    at_ms(17500);
    IXAudio2SourceVoice_GetState(v, &s, 0);
    check("  to its end", s.BuffersQueued, 0);
    IXAudio2SourceVoice_DestroyVoice(v);
}

int main(void) {
    setvbuf(stdout, NULL, _IONBF, 0);
    t0_ = GetTickCount64();
    x_ = xwma_of(file_, sizeof file_);
    done_ = CreateEventW(NULL, FALSE, FALSE, NULL);
    CoInitializeEx(NULL, COINIT_MULTITHREADED);
    HMODULE dll = LoadLibraryW(L"xaudio2_9.dll");
    HRESULT(WINAPI * create)(IXAudio2 **, UINT32, XAUDIO2_PROCESSOR) =
        dll ? (void *)GetProcAddress(dll, "XAudio2Create") : NULL;
    if (!create) {
        printf("no XAudio2Create\n");
        return 102;
    }
    IXAudio2MasteringVoice *master = NULL;
    HR("XAudio2Create", create(&engine_, 0, XAUDIO2_DEFAULT_PROCESSOR), S_OK);
    HR("CreateMasteringVoice",
       IXAudio2_CreateMasteringVoice(engine_, &master, 2, 48000, 0, NULL, NULL, AudioCategory_GameEffects), S_OK);
    if (!master)
        return 103;
    formats();
    buffers();
    play();
    whole();
    pro();
    IXAudio2MasteringVoice_DestroyVoice(master);
    IXAudio2_Release(engine_);
    printf("%s\n", failures ? "xwma: fail" : "xwma: pass");
    return failures;
}
