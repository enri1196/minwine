// level: crt
// link: ole32 mfplat mfuuid wmcodecdspuuid
// cflags: -D_WIN32_WINNT=0x0A00 -Wno-c23-extensions
//
// M11, D1602 and D1603: observation only. What Windows answers where minwine's
// xWMA and a program's own effects follow an inference. For a run of
// .github/workflows/m9-inherit-windows.yml with audio=vbcable. No verdict.
//
//   encode   Windows' WMA encoder makes two sounds, WMA v2 and WMA Pro, of a
//            second of 1000 Hz, the left at 0.5 and the right at 0.25; the WMA
//            Pro one is printed whole ("pro-file" lines, base 16), as a test
//            sound of minwine's: FFmpeg has no encoder for it
//   decode   CWMADecMediaObject on both and on the filed WMA v2 one: its types,
//            its stream info, and where the sound begins and ends
//   play     XAudio2 with each: SamplesPlayed for the whole, regions and loops
//   submit   what SubmitSourceBuffer refuses, one process a case
//   effect   a program's effect: LockForProcess of a 44100 Hz source, and one
//            process each for what minwine refuses
//
// Each part and case is a process of its own, so that a fault ends one only:
// "exit <part> <case> <code>".
#define COBJMACROS
#define INITGUID
#include <windows.h>
#include <mfapi.h>
#include <mferror.h>
#include <mfidl.h>
#include <mftransform.h>
#include <xaudio2.h>
#include <xapo.h>
#include <math.h>
#include <stddef.h>
#include <stdio.h>
#include "m11_xwma.h"

static const _Alignas(4) unsigned char file_[] = {
#embed "../fixtures/media/tone-wmav2.xwma"
};

DEFINE_GUID(CLSID_Decoder, 0x2eeb4adf, 0x4578, 0x4d10, 0xbc, 0xa7, 0xbb, 0x95, 0x5f, 0x56, 0x32, 0x0a);
DEFINE_GUID(SUBTYPE_V8, 0x161, 0, 0x10, 0x80, 0, 0, 0xaa, 0, 0x38, 0x9b, 0x71);
DEFINE_GUID(SUBTYPE_V9, 0x162, 0, 0x10, 0x80, 0, 0, 0xaa, 0, 0x38, 0x9b, 0x71);
DEFINE_GUID(SUBTYPE_PCM, 1, 0, 0x10, 0x80, 0, 0, 0xaa, 0, 0x38, 0x9b, 0x71);
DEFINE_GUID(SUBTYPE_FLOAT, 3, 0, 0x10, 0x80, 0, 0, 0xaa, 0, 0x38, 0x9b, 0x71);
DEFINE_GUID(IID_apo, 0xa410b984, 0x9839, 0x4819, 0xa0, 0xbe, 0x28, 0x56, 0xae, 0x6b, 0x3a, 0xdb);
DEFINE_GUID(IID_params, 0x26d95c66, 0x80f2, 0x499a, 0xad, 0x54, 0x5a, 0xe7, 0xf0, 0x1c, 0x6d, 0x98);

#define P(...) (printf(__VA_ARGS__), fflush(stdout))
#define H(what, hr) P("%s 0x%08x\n", what, (unsigned)(hr))

/// A sound: packets of `align` bytes, and the decoded bytes after each one.
struct sound {
    const char *name;
    WAVEFORMATEX f;
    BYTE extra[64];
    UINT32 extra_bytes;
    BYTE data[256 * 1024];
    UINT32 bytes, packets;
    UINT32 sizes[4096];
    UINT32 drained;
};
static struct sound s_;

static UINT32 u32_of(IMFMediaType *t, const GUID *key) {
    UINT32 v = 0;
    IMFMediaType_GetUINT32(t, key, &v);
    return v;
}

static void show_type(const char *what, int i, IMFMediaType *t) {
    GUID sub = {0};
    BYTE blob[64];
    UINT32 n = 0;
    IMFMediaType_GetGUID(t, &MF_MT_SUBTYPE, &sub);
    IMFMediaType_GetBlob(t, &MF_MT_USER_DATA, blob, sizeof blob, &n);
    P("%s %d subtype 0x%lx channels %u rate %u bits %u align %u bytes-per-sec %u mask 0x%x prefer %u extra", what, i,
      sub.Data1, u32_of(t, &MF_MT_AUDIO_NUM_CHANNELS), u32_of(t, &MF_MT_AUDIO_SAMPLES_PER_SECOND),
      u32_of(t, &MF_MT_AUDIO_BITS_PER_SAMPLE), u32_of(t, &MF_MT_AUDIO_BLOCK_ALIGNMENT),
      u32_of(t, &MF_MT_AUDIO_AVG_BYTES_PER_SECOND), u32_of(t, &MF_MT_AUDIO_CHANNEL_MASK),
      u32_of(t, &MF_MT_AUDIO_PREFER_WAVEFORMATEX));
    for (UINT32 k = 0; k < n; k++)
        P(" %02x", blob[k]);
    P("\n");
}

static IMFSample *sample_of(const void *data, UINT32 bytes, UINT32 room) {
    IMFSample *s = NULL;
    IMFMediaBuffer *b = NULL;
    BYTE *to;
    MFCreateSample(&s);
    MFCreateMemoryBuffer(room, &b);
    if (data) {
        IMFMediaBuffer_Lock(b, &to, NULL, NULL);
        memcpy(to, data, bytes);
        IMFMediaBuffer_Unlock(b);
        IMFMediaBuffer_SetCurrentLength(b, bytes);
    }
    IMFSample_AddBuffer(s, b);
    IMFMediaBuffer_Release(b);
    return s;
}

static IMFMediaType *pcm_type(const GUID *sub, UINT32 bits, UINT32 channels, UINT32 rate) {
    IMFMediaType *t = NULL;
    MFCreateMediaType(&t);
    IMFMediaType_SetGUID(t, &MF_MT_MAJOR_TYPE, &MFMediaType_Audio);
    IMFMediaType_SetGUID(t, &MF_MT_SUBTYPE, sub);
    IMFMediaType_SetUINT32(t, &MF_MT_AUDIO_NUM_CHANNELS, channels);
    IMFMediaType_SetUINT32(t, &MF_MT_AUDIO_SAMPLES_PER_SECOND, rate);
    IMFMediaType_SetUINT32(t, &MF_MT_AUDIO_BITS_PER_SAMPLE, bits);
    IMFMediaType_SetUINT32(t, &MF_MT_AUDIO_BLOCK_ALIGNMENT, channels * bits / 8);
    IMFMediaType_SetUINT32(t, &MF_MT_AUDIO_AVG_BYTES_PER_SECOND, rate * channels * bits / 8);
    IMFMediaType_SetUINT32(t, &MF_MT_ALL_SAMPLES_INDEPENDENT, 1);
    return t;
}

// ------------------------------------------------------------ encode

#define RATE 44100

/// Every packet that the encoder has.
static HRESULT drain(IMFTransform *t, struct sound *s) {
    for (;;) {
        MFT_OUTPUT_STREAM_INFO info = {0};
        IMFTransform_GetOutputStreamInfo(t, 0, &info);
        IMFSample *to = info.dwFlags & MFT_OUTPUT_STREAM_PROVIDES_SAMPLES ? NULL : sample_of(NULL, 0, info.cbSize + 65536);
        MFT_OUTPUT_DATA_BUFFER out = {0, to, 0, NULL};
        DWORD status = 0;
        HRESULT hr = IMFTransform_ProcessOutput(t, 0, 1, &out, &status);
        if (hr == S_OK && out.pSample) {
            IMFMediaBuffer *b = NULL;
            BYTE *from;
            DWORD n = 0;
            IMFSample_ConvertToContiguousBuffer(out.pSample, &b);
            IMFMediaBuffer_Lock(b, &from, NULL, &n);
            if (s->bytes + n <= sizeof s->data) {
                memcpy(s->data + s->bytes, from, n);
                s->bytes += n;
            }
            IMFMediaBuffer_Unlock(b);
            IMFMediaBuffer_Release(b);
        }
        if (out.pSample)
            IMFSample_Release(out.pSample);
        if (hr != S_OK)
            return hr;
    }
}

/// A second of the tone through Windows' encoder of `sub`, at 44100 Hz, two
/// channels, 16 bits and the rate nearest to 64 kbit/s.
static BOOL encode(struct sound *s, const GUID *sub, const char *name, BOOL show) {
    MFT_REGISTER_TYPE_INFO want = {MFMediaType_Audio, *sub};
    IMFActivate **found = NULL;
    UINT32 n = 0;
    memset(s, 0, sizeof *s);
    s->name = name;
    HRESULT hr = MFTEnumEx(MFT_CATEGORY_AUDIO_ENCODER, MFT_ENUM_FLAG_ALL, NULL, &want, &found, &n);
    if (show)
        P("%s encoders 0x%08x %u\n", name, (unsigned)hr, n);
    IMFTransform *t = NULL;
    if (hr != S_OK || !n || IMFActivate_ActivateObject(found[0], &IID_IMFTransform, (void **)&t) != S_OK)
        return FALSE;
    IMFMediaType *in = pcm_type(&SUBTYPE_PCM, 16, 2, RATE), *best = NULL;
    hr = IMFTransform_SetInputType(t, 0, in, 0);
    if (show)
        H("  SetInputType", hr);
    for (int i = 0; i < 400; i++) {
        IMFMediaType *o = NULL;
        if (IMFTransform_GetOutputAvailableType(t, 0, i, &o) != S_OK)
            break;
        GUID got = {0};
        IMFMediaType_GetGUID(o, &MF_MT_SUBTYPE, &got);
        BOOL fits = IsEqualGUID(&got, sub) && u32_of(o, &MF_MT_AUDIO_NUM_CHANNELS) == 2 &&
                    u32_of(o, &MF_MT_AUDIO_SAMPLES_PER_SECOND) == RATE &&
                    u32_of(o, &MF_MT_AUDIO_BITS_PER_SAMPLE) == 16;
        if (fits && show)
            show_type("  type", i, o);
        int d = abs((int)u32_of(o, &MF_MT_AUDIO_AVG_BYTES_PER_SECOND) - 8000);
        if (fits && (!best || d < abs((int)u32_of(best, &MF_MT_AUDIO_AVG_BYTES_PER_SECOND) - 8000)))
            best = o;
    }
    if (!best)
        return FALSE;
    if (show)
        show_type("  chosen", 0, best);
    hr = IMFTransform_SetOutputType(t, 0, best, 0);
    if (show)
        H("  SetOutputType", hr);
    s->f.wFormatTag = (WORD)sub->Data1;
    s->f.nChannels = 2;
    s->f.nSamplesPerSec = RATE;
    s->f.nAvgBytesPerSec = u32_of(best, &MF_MT_AUDIO_AVG_BYTES_PER_SECOND);
    s->f.nBlockAlign = (WORD)u32_of(best, &MF_MT_AUDIO_BLOCK_ALIGNMENT);
    s->f.wBitsPerSample = 16;
    IMFMediaType_GetBlob(best, &MF_MT_USER_DATA, s->extra, sizeof s->extra, &s->extra_bytes);
    IMFTransform_ProcessMessage(t, MFT_MESSAGE_NOTIFY_BEGIN_STREAMING, 0);
    IMFTransform_ProcessMessage(t, MFT_MESSAGE_NOTIFY_START_OF_STREAM, 0);
    static short pcm[RATE * 2];
    for (int i = 0; i < RATE; i++) {
        double v = sin(2 * 3.14159265358979 * 1000 * i / RATE);
        pcm[2 * i] = (short)(16384 * v);
        pcm[2 * i + 1] = (short)(8192 * v);
    }
    for (int at = 0; at < RATE; at += RATE / 10) {
        IMFSample *part = sample_of(pcm + 2 * at, RATE / 10 * 4, RATE / 10 * 4);
        IMFSample_SetSampleTime(part, at * 10000000LL / RATE);
        IMFSample_SetSampleDuration(part, 1000000);
        hr = IMFTransform_ProcessInput(t, 0, part, 0);
        if (hr != S_OK)
            H("  ProcessInput", hr);
        IMFSample_Release(part);
        drain(t, s);
    }
    IMFTransform_ProcessMessage(t, MFT_MESSAGE_NOTIFY_END_OF_STREAM, 0);
    IMFTransform_ProcessMessage(t, MFT_MESSAGE_COMMAND_DRAIN, 0);
    hr = drain(t, s);
    if (show)
        P("  drained 0x%08x bytes %u align %u\n", (unsigned)hr, s->bytes, s->f.nBlockAlign);
    s->packets = s->f.nBlockAlign ? s->bytes / s->f.nBlockAlign : 0;
    return s->packets != 0;
}

/// The filed WMA v2 sound.
static void filed(struct sound *s) {
    struct xwma x = xwma_of(file_, sizeof file_);
    static const BYTE extra[10] = {0, 0, 0, 0, 31};
    memset(s, 0, sizeof *s);
    s->name = "filed";
    s->f = x.format;
    memcpy(s->extra, extra, s->extra_bytes = sizeof extra);
    memcpy(s->data, x.data, s->bytes = x.bytes);
    s->packets = s->bytes / s->f.nBlockAlign;
}

static void encoded(void) {
    encode(&s_, &SUBTYPE_V8, "v2", TRUE);
    if (!encode(&s_, &SUBTYPE_V9, "pro", TRUE))
        return;
    P("pro-format rate %lu bytes-per-sec %lu align %u bits %u extra", s_.f.nSamplesPerSec, s_.f.nAvgBytesPerSec,
      s_.f.nBlockAlign, s_.f.wBitsPerSample);
    for (UINT32 i = 0; i < s_.extra_bytes; i++)
        P(" %02x", s_.extra[i]);
    P("\n");
    for (UINT32 i = 0; i < s_.bytes; i++) {
        if (i % 64 == 0)
            printf("%spro-file ", i ? "\n" : "");
        printf("%02x", s_.data[i]);
    }
    P("\n");
}

// ------------------------------------------------------------ decode

/// Decode the whole of `s` to float, filling its sizes. FAudio gives the
/// decoder's data for WMA v2 in 10 bytes, so other lengths are not asked.
static void decode(struct sound *s, BOOL show) {
    HMODULE dll = LoadLibraryW(L"wmadmod.dll");
    HRESULT(WINAPI * get)(REFCLSID, REFIID, void **) = dll ? (void *)GetProcAddress(dll, "DllGetClassObject") : NULL;
    IClassFactory *factory = NULL;
    IMFTransform *t = NULL;
    if (!get || get(&CLSID_Decoder, &IID_IClassFactory, (void **)&factory) != S_OK ||
        IClassFactory_CreateInstance(factory, NULL, &IID_IMFTransform, (void **)&t) != S_OK) {
        P("no decoder\n");
        return;
    }
    IMFMediaType *m = NULL, *in = pcm_type(s->f.wFormatTag == 0x162 ? &SUBTYPE_V9 : &SUBTYPE_V8, 16, s->f.nChannels,
                                           s->f.nSamplesPerSec);
    MFT_INPUT_STREAM_INFO ii = {0};
    MFT_OUTPUT_STREAM_INFO oi = {0};
    DWORD flags = 0;
    if (show) {
        P("%s\n", s->name);
        for (int i = 0; i < 20 && IMFTransform_GetInputAvailableType(t, 0, i, &m) == S_OK; i++)
            show_type("  input", i, m);
        H("  inputs end", IMFTransform_GetInputAvailableType(t, 0, 20, &m));
        H("  attributes", IMFTransform_GetAttributes(t, (IMFAttributes **)&m));
        H("  current before", IMFTransform_GetInputCurrentType(t, 0, &m));
        H("  outputs before", IMFTransform_GetOutputAvailableType(t, 0, 0, &m));
        H("  info before", IMFTransform_GetOutputStreamInfo(t, 0, &oi));
        H("  input status before", IMFTransform_GetInputStatus(t, 0, &flags));
    }
    IMFMediaType_SetUINT32(in, &MF_MT_AUDIO_BLOCK_ALIGNMENT, s->f.nBlockAlign);
    IMFMediaType_SetUINT32(in, &MF_MT_AUDIO_AVG_BYTES_PER_SECOND, s->f.nAvgBytesPerSec);
    if (show)
        H("  SetInputType without data", IMFTransform_SetInputType(t, 0, in, MFT_SET_TYPE_TEST_ONLY));
    IMFMediaType_SetBlob(in, &MF_MT_USER_DATA, s->extra, s->extra_bytes);
    HRESULT hr = IMFTransform_SetInputType(t, 0, in, 0);
    IMFMediaType *out = pcm_type(&SUBTYPE_FLOAT, 32, s->f.nChannels, s->f.nSamplesPerSec);
    if (show) {
        H("  SetInputType", hr);
        for (int i = 0; i < 20 && IMFTransform_GetOutputAvailableType(t, 0, i, &m) == S_OK; i++)
            show_type("  output", i, m);
        IMFSample *early = sample_of(s->data, s->f.nBlockAlign, s->f.nBlockAlign);
        H("  ProcessInput without an output type", IMFTransform_ProcessInput(t, 0, early, 0));
    }
    hr = IMFTransform_SetOutputType(t, 0, out, 0);
    IMFTransform_GetInputStreamInfo(t, 0, &ii);
    IMFTransform_GetOutputStreamInfo(t, 0, &oi);
    if (show) {
        H("  SetOutputType", hr);
        P("  input info latency %lld flags 0x%lx size %lu look %lu align %lu\n", ii.hnsMaxLatency, ii.dwFlags,
          ii.cbSize, ii.cbMaxLookahead, ii.cbAlignment);
        P("  output info flags 0x%lx size %lu align %lu\n", oi.dwFlags, oi.cbSize, oi.cbAlignment);
    }
    IMFTransform_ProcessMessage(t, MFT_MESSAGE_NOTIFY_START_OF_STREAM, 0);
    static float all[1 << 20];
    UINT32 got = 0;
    for (UINT32 p = 0; p <= s->packets; p++) {
        if (p < s->packets) {
            IMFSample *part = sample_of(s->data + p * s->f.nBlockAlign, s->f.nBlockAlign, s->f.nBlockAlign);
            hr = IMFTransform_ProcessInput(t, 0, part, 0);
            if (show && (p < 2 || hr != S_OK))
                P("  packet %u ProcessInput 0x%08x again 0x%08x\n", p, (unsigned)hr,
                  p == 1 ? (unsigned)IMFTransform_ProcessInput(t, 0, part, 0) : 0);
            IMFSample_Release(part);
        } else {
            IMFTransform_ProcessMessage(t, MFT_MESSAGE_COMMAND_DRAIN, 0);
        }
        UINT32 before = got;
        for (int k = 0; k < 64; k++) {
            IMFSample *to = sample_of(NULL, 0, oi.cbSize + 65536);
            MFT_OUTPUT_DATA_BUFFER o = {0, to, 0, NULL};
            DWORD status = 0, n = 0;
            LONGLONG time = -1;
            hr = IMFTransform_ProcessOutput(t, 0, 1, &o, &status);
            IMFMediaBuffer *b = NULL;
            BYTE *from;
            if (hr == S_OK && IMFSample_ConvertToContiguousBuffer(to, &b) == S_OK) {
                IMFMediaBuffer_Lock(b, &from, NULL, &n);
                if (got + n <= sizeof all)
                    memcpy((BYTE *)all + got, from, n), got += n;
                IMFMediaBuffer_Unlock(b);
                IMFMediaBuffer_Release(b);
            }
            if (show && p < 3)
                P("  packet %u output %d 0x%08x flags 0x%lx status 0x%lx bytes %lu time 0x%x\n", p, k, (unsigned)hr,
                  o.dwStatus, status, n, (unsigned)IMFSample_GetSampleTime(to, &time));
            IMFSample_Release(to);
            if (hr != S_OK || !n)
                break;
        }
        if (p < s->packets && p < 4096)
            s->sizes[p] = got;
        else
            s->drained = got - before;
    }
    UINT32 frames = got / 4 / s->f.nChannels, first = frames, last = 0;
    float peak[2] = {0, 0};
    for (UINT32 i = 0; i < frames; i++)
        for (int c = 0; c < 2; c++) {
            float v = fabsf(all[i * s->f.nChannels + c]);
            if (v > 0.01f) {
                first = min(first, i);
                last = i;
            }
            peak[c] = max(peak[c], v);
        }
    if (!show)
        return;
    P("  the drain gives %u\n", s->drained);
    P("  frames %u first-heard %u last-heard %u peaks %.3f %.3f sizes", frames, first, last, peak[0], peak[1]);
    for (UINT32 p = 0; p < s->packets; p++)
        P(" %u", s->sizes[p]);
    P("\n");
}

static BOOL sound(int which) {
    if (which == 0)
        filed(&s_);
    else if (!encode(&s_, which == 1 ? &SUBTYPE_V8 : &SUBTYPE_V9, which == 1 ? "v2" : "pro", FALSE)) {
        P("no encoder\n");
        return FALSE;
    }
    // The table counts 16-bit samples; the decoder was asked for float. The
    // last entry has what the drain gives, as the filed sound's has.
    decode(&s_, FALSE);
    s_.sizes[s_.packets - 1] += s_.drained;
    for (UINT32 p = 0; p < s_.packets; p++)
        s_.sizes[p] /= 2;
    return TRUE;
}

// ------------------------------------------------------------ XAudio2

static IXAudio2 *engine_;
static IXAudio2MasteringVoice *master_;

static BOOL engine(void) {
    HMODULE dll = LoadLibraryW(L"xaudio2_9.dll");
    HRESULT(WINAPI * create)(IXAudio2 **, UINT32, XAUDIO2_PROCESSOR) =
        dll ? (void *)GetProcAddress(dll, "XAudio2Create") : NULL;
    HRESULT hr = create ? create(&engine_, 0, XAUDIO2_DEFAULT_PROCESSOR) : E_FAIL;
    if (hr == S_OK)
        hr = IXAudio2_CreateMasteringVoice(engine_, &master_, 2, 48000, 0, NULL, NULL, AudioCategory_GameEffects);
    if (hr != S_OK)
        H("no engine", hr);
    return hr == S_OK;
}

static IXAudio2SourceVoice *wma_voice(void) {
    IXAudio2SourceVoice *v = NULL;
    HRESULT hr = IXAudio2_CreateSourceVoice(engine_, &v, &s_.f, 0, 2.0f, NULL, NULL, NULL);
    if (hr != S_OK)
        H("CreateSourceVoice", hr);
    return v;
}

/// The queue's end, or 4 s: what the voice then says.
static void finish(IXAudio2SourceVoice *v, const char *what) {
    XAUDIO2_VOICE_STATE st = {0};
    for (int i = 0; i < 400; i++) {
        IXAudio2SourceVoice_GetState(v, &st, 0);
        if (!st.BuffersQueued)
            break;
        Sleep(10);
    }
    P("  %s queued %u played %llu\n", what, st.BuffersQueued, st.SamplesPlayed);
}

static void play_one(const char *what, UINT32 pb, UINT32 pl, UINT32 lb, UINT32 ll, UINT32 lc, int twice, BOOL spoil) {
    IXAudio2SourceVoice *v = wma_voice();
    if (!v)
        return;
    // XAUDIO2_END_OF_STREAM would set SamplesPlayed back at the end.
    XAUDIO2_BUFFER b = {0, s_.bytes, s_.data, pb, pl, lb, ll, lc, NULL};
    static UINT32 sizes[4096];
    memcpy(sizes, s_.sizes, sizeof sizes);
    XAUDIO2_BUFFER_WMA w = {sizes, s_.packets};
    for (int i = 0; i <= twice; i++) {
        HRESULT hr = IXAudio2SourceVoice_SubmitSourceBuffer(v, &b, &w);
        if (hr != S_OK) {
            P("  %s submit 0x%08x\n", what, (unsigned)hr);
            return;
        }
    }
    // Did it keep the program's array, or a copy?
    if (spoil)
        memset(sizes, 0, sizeof sizes);
    IXAudio2SourceVoice_Start(v, 0, 0);
    finish(v, what);
    IXAudio2SourceVoice_DestroyVoice(v);
}

static void play(int which) {
    if (!sound(which) || !engine())
        return;
    P("%s align %u packets %u last-size %u\n", s_.name, s_.f.nBlockAlign, s_.packets, s_.sizes[s_.packets - 1]);
    play_one("whole", 0, 0, 0, 0, 0, 0, FALSE);
    play_one("whole-sizes-cleared", 0, 0, 0, 0, 0, 0, TRUE);
    play_one("twice", 0, 0, 0, 0, 0, 1, FALSE);
    play_one("region", 11025, 22050, 0, 0, 0, 0, FALSE);
    play_one("region-odd", 4410, 1000, 0, 0, 0, 0, FALSE);
    play_one("region-to-end", 30000, 0, 0, 0, 0, 0, FALSE);
    play_one("loop", 0, 0, 0, 0, 1, 0, FALSE);
    play_one("loop-from", 0, 0, 11025, 11025, 1, 0, FALSE);
    play_one("loop-128", 0, 0, 12800, 12800, 1, 0, FALSE);
    play_one("past-the-end", 0, 200000, 0, 0, 0, 0, FALSE);
}

static void submit(int n) {
    if (!sound(0) || !engine())
        return;
    IXAudio2SourceVoice *v = wma_voice();
    if (!v)
        return;
    XAUDIO2_BUFFER b = {XAUDIO2_END_OF_STREAM, s_.bytes, s_.data, 0, 0, 0, 0, 0, NULL};
    XAUDIO2_BUFFER_WMA w = {s_.sizes, s_.packets};
    const XAUDIO2_BUFFER_WMA *pw = &w;
    static const char *names[] = {"no-wma", "null-sizes", "no-packets", "fewer-packets", "more-packets",
                                  "sizes-0", "odd-bytes", "wma-on-pcm", "loop-forever-stop"};
    if (n >= (int)(sizeof names / sizeof *names))
        return;
    switch (n) {
    case 0: pw = NULL; break;
    case 1: w.pDecodedPacketCumulativeBytes = NULL; break;
    case 2: w.PacketCount = 0; break;
    case 3: w.PacketCount -= 2; break;
    case 4: w.PacketCount += 2; break;
    case 5: memset(s_.sizes, 0, sizeof s_.sizes); break;
    case 6: b.AudioBytes -= 7; break;
    case 7: {
        WAVEFORMATEX f = {WAVE_FORMAT_PCM, 2, 44100, 176400, 4, 16, 0};
        H("CreateSourceVoice", IXAudio2_CreateSourceVoice(engine_, &v, &f, 0, 2.0f, NULL, NULL, NULL));
        b.AudioBytes &= ~3u;
        break;
    }
    case 8: b.LoopCount = XAUDIO2_LOOP_INFINITE; break;
    }
    HRESULT hr = IXAudio2SourceVoice_SubmitSourceBuffer(v, &b, pw);
    P("submit-%s 0x%08x\n", names[n], (unsigned)hr);
    IXAudio2SourceVoice_Start(v, 0, 0);
    if (hr == S_OK)
        finish(v, names[n]);
}

// ------------------------------------------------------------ effects

struct effect {
    IXAPOVtbl *vtbl;
    IXAPOParametersVtbl *params;
    UINT32 flags, buffers;
    BOOL no_params;
    HRESULT reg_answer, lock_answer;
    volatile LONG refs, traced, passes;
    DWORD made_on, thread;
    char trace[64];
};
static struct effect *of_params(IXAPOParameters *p) {
    return (struct effect *)((char *)p - offsetof(struct effect, params));
}
static void trace(void *i, char c) {
    struct effect *e = i;
    LONG n = InterlockedIncrement(&e->traced) - 1;
    if (n < 60)
        e->trace[n] = GetCurrentThreadId() == e->made_on ? c : (char)(c - 32);
}
static HRESULT WINAPI qi(IXAPO *i, REFIID iid, void **out) {
    struct effect *e = (struct effect *)i;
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
    return InterlockedIncrement(&((struct effect *)i)->refs);
}
static ULONG WINAPI release(IXAPO *i) {
    return InterlockedDecrement(&((struct effect *)i)->refs);
}
static HRESULT WINAPI registration(IXAPO *i, XAPO_REGISTRATION_PROPERTIES **out) {
    struct effect *e = (struct effect *)i;
    trace(e, 'r');
    if (e->reg_answer != S_OK)
        return e->reg_answer;
    XAPO_REGISTRATION_PROPERTIES *r = CoTaskMemAlloc(sizeof *r);
    memset(r, 0, sizeof *r);
    r->Flags = e->flags;
    r->MajorVersion = 1;
    r->MinInputBufferCount = r->MaxInputBufferCount = r->MinOutputBufferCount = r->MaxOutputBufferCount = e->buffers;
    *out = r;
    return S_OK;
}
static HRESULT WINAPI supported(IXAPO *i, const WAVEFORMATEX *a, const WAVEFORMATEX *b, WAVEFORMATEX **out) {
    (void)a, (void)b, (void)out;
    trace(i, 'f');
    return S_OK;
}
static HRESULT WINAPI initialize(IXAPO *i, const void *data, UINT32 bytes) {
    (void)data, (void)bytes;
    trace(i, 'i');
    return S_OK;
}
static void WINAPI reset(IXAPO *i) {
    trace(i, 'z');
}
static void show_buffer(const char *what, const XAPO_LOCKFORPROCESS_BUFFER_PARAMETERS *p) {
    const WAVEFORMATEX *f = p->pFormat;
    P("  lock %s tag 0x%x channels %u rate %lu bytes-per-sec %lu align %u bits %u cb %u frames %u", what, f->wFormatTag,
      f->nChannels, f->nSamplesPerSec, f->nAvgBytesPerSec, f->nBlockAlign, f->wBitsPerSample, f->cbSize,
      p->MaxFrameCount);
    if (f->cbSize >= 22)
        P(" mask 0x%lx", ((const WAVEFORMATEXTENSIBLE *)f)->dwChannelMask);
    P("\n");
}
static HRESULT WINAPI lock(IXAPO *i, UINT32 ins, const XAPO_LOCKFORPROCESS_BUFFER_PARAMETERS *in, UINT32 outs,
                           const XAPO_LOCKFORPROCESS_BUFFER_PARAMETERS *out) {
    trace(i, 'l');
    P("  lock inputs %u outputs %u\n", ins, outs);
    show_buffer("in", in);
    show_buffer("out", out);
    return ((struct effect *)i)->lock_answer;
}
static void WINAPI unlock(IXAPO *i) {
    trace(i, 'u');
}
static void WINAPI process(IXAPO *i, UINT32 ins, const XAPO_PROCESS_BUFFER_PARAMETERS *in, UINT32 outs,
                           XAPO_PROCESS_BUFFER_PARAMETERS *out, BOOL enabled) {
    struct effect *e = (struct effect *)i;
    LONG n = InterlockedIncrement(&e->passes);
    if (n <= 2) {
        trace(e, 'p');
        P("  process inputs %u outputs %u flags %u->%u frames %u->%u in-place %d enabled %d\n", ins, outs,
          in->BufferFlags, out->BufferFlags, in->ValidFrameCount, out->ValidFrameCount, in->pBuffer == out->pBuffer,
          enabled);
    }
    // Silence: any channel count is safe to leave as it is.
    out->ValidFrameCount = in->ValidFrameCount;
    out->BufferFlags = in->pBuffer == out->pBuffer ? in->BufferFlags : XAPO_BUFFER_SILENT;
}
static UINT32 WINAPI calc(IXAPO *i, UINT32 frames) {
    trace(i, 'c');
    return frames;
}
static IXAPOVtbl vtbl_ = {qi,    add_ref, release, registration, supported, supported, initialize,
                          reset, lock,    unlock,  process,      calc,      calc};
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
    trace(of_params(p), 's');
    P("  set bytes %u null %d\n", bytes, data == NULL);
}
static void WINAPI p_get(IXAPOParameters *p, void *data, UINT32 bytes) {
    trace(of_params(p), 'g');
    P("  get bytes %u null %d\n", bytes, data == NULL);
}
static IXAPOParametersVtbl params_ = {p_qi, p_add_ref, p_release, p_set, p_get};

#define SAME                                                                                                          \
    (XAPO_FLAG_CHANNELS_MUST_MATCH | XAPO_FLAG_FRAMERATE_MUST_MATCH | XAPO_FLAG_BITSPERSAMPLE_MUST_MATCH |            \
     XAPO_FLAG_BUFFERCOUNT_MUST_MATCH | XAPO_FLAG_INPLACE_SUPPORTED)

static struct effect a_, b_;

static void make(struct effect *e, UINT32 flags) {
    memset(e, 0, sizeof *e);
    e->vtbl = &vtbl_;
    e->params = &params_;
    e->flags = flags;
    e->buffers = 1;
    e->refs = 1;
    e->made_on = GetCurrentThreadId();
}

static HRESULT source(IXAudio2SourceVoice **v, int rate, XAUDIO2_VOICE_SENDS *sends, XAUDIO2_EFFECT_CHAIN *c) {
    WAVEFORMATEX f = {WAVE_FORMAT_IEEE_FLOAT, 2, rate, rate * 8, 8, 32, 0};
    *v = NULL;
    return IXAudio2_CreateSourceVoice(engine_, v, &f, 0, 2.0f, NULL, sends, c);
}

static void after(const char *what, struct effect *e) {
    P("  %s refs %ld trace %s\n", what, e->refs, e->trace);
}

static void effects(int n) {
    static const char *names[] = {"rates",         "submix-rate",  "shared",    "twice",    "same-again", "no-parameters",
                                  "register-fails", "lock-fails",  "no-bytes",  "channels", "buffers",    "not-in-place",
                                  "wide-twice",    "engine-ends", "null-param", "sizes"};
    if (n >= (int)(sizeof names / sizeof *names) || !engine())
        return;
    P("effect-%s\n", names[n]);
    make(&a_, SAME);
    make(&b_, SAME);
    XAUDIO2_EFFECT_DESCRIPTOR d[2] = {{(IUnknown *)&a_, TRUE, 2}, {(IUnknown *)&b_, TRUE, 2}};
    XAUDIO2_EFFECT_CHAIN c = {1, d};
    IXAudio2SourceVoice *v = NULL, *w = NULL;
    IXAudio2SubmixVoice *mix = NULL;
    XAUDIO2_SEND_DESCRIPTOR send = {0, NULL};
    XAUDIO2_VOICE_SENDS sends = {1, &send};
    float p[4] = {1, 2, 3, 4};
    int rate = 48000;
    switch (n) {
    case 0: rate = 44100; break;
    case 1:
        H("  submix", IXAudio2_CreateSubmixVoice(engine_, &mix, 2, 22050, 0, 0, NULL, &c));
        after("submix", &a_);
        send.pOutputVoice = (IXAudio2Voice *)mix;
        d[0].pEffect = (IUnknown *)&b_;
        H("  source", source(&v, 44100, &sends, &c));
        after("source", &b_);
        return;
    case 2:
        H("  first", source(&w, rate, NULL, &c));
        break;
    case 3:
        d[1].pEffect = d[0].pEffect;
        c.EffectCount = 2;
        break;
    case 5: a_.no_params = TRUE; break;
    case 6: a_.reg_answer = (HRESULT)0x8007000e; break;
    case 7:
        c.EffectCount = 2;
        b_.lock_answer = (HRESULT)0x8007000e;
        break;
    case 9: d[0].OutputChannels = 1; break;
    case 10: a_.buffers = 2; break;
    case 11: a_.flags = SAME & ~XAPO_FLAG_INPLACE_SUPPORTED; break;
    case 12:
        a_.flags = b_.flags = SAME & ~(XAPO_FLAG_CHANNELS_MUST_MATCH | XAPO_FLAG_INPLACE_SUPPORTED);
        d[0].OutputChannels = 4;
        d[1].OutputChannels = 6;
        c.EffectCount = 2;
        break;
    }
    H("  source", source(&v, rate, NULL, &c));
    P("  voice %d\n", v != NULL);
    after("created", &a_);
    if (b_.traced)
        after("second", &b_);
    if (!v)
        return;
    // Sound that is not heard, for as long as the case lasts.
    static float quiet[4800 * 2];
    for (int i = 0; i < 4800; i++)
        quiet[2 * i] = 0.001f;
    XAUDIO2_BUFFER b = {0, sizeof quiet, (const BYTE *)quiet, 0, 0, 0, 0, XAUDIO2_LOOP_INFINITE, NULL};
    IXAudio2SourceVoice_SubmitSourceBuffer(v, &b, NULL);
    IXAudio2SourceVoice_Start(v, 0, 0);
    Sleep(100);
    if (n == 4)
        H("  the chain again", IXAudio2SourceVoice_SetEffectChain(v, &c));
    if (n == 5 || n == 13 || n == 15)
        H("  get", IXAudio2SourceVoice_GetEffectParameters(v, 0, p, sizeof p));
    if (n == 5 || n == 15)
        H("  set", IXAudio2SourceVoice_SetEffectParameters(v, 0, p, sizeof p, 0));
    if (n == 8)
        H("  set none", IXAudio2SourceVoice_SetEffectParameters(v, 0, p, 0, 0));
    if (n == 14)
        H("  set null", IXAudio2SourceVoice_SetEffectParameters(v, 0, NULL, 4, 0));
    Sleep(100);
    if (n == 15) {
        H("  set fewer", IXAudio2SourceVoice_SetEffectParameters(v, 0, p, 4, 0));
        Sleep(100);
    }
    after("played", &a_);
    if (n == 13) {
        IXAudio2_Release(engine_);
    } else {
        IXAudio2SourceVoice_DestroyVoice(v);
    }
    after("ended", &a_);
}

// ------------------------------------------------------------ the parts

struct part {
    const char *name;
    int cases;
    DWORD ms;
};
static const struct part parts_[] = {{"encode", 1, 30000}, {"decode", 3, 30000}, {"play", 3, 60000},
                                     {"submit", 9, 20000}, {"effect", 16, 20000}};

static int one(const char *part, int n) {
    CoInitializeEx(NULL, COINIT_MULTITHREADED);
    MFStartup(MF_VERSION, MFSTARTUP_LITE);
    if (!strcmp(part, "encode"))
        encoded();
    else if (!strcmp(part, "decode")) {
        if (n == 0)
            filed(&s_);
        else if (!encode(&s_, n == 1 ? &SUBTYPE_V8 : &SUBTYPE_V9, n == 1 ? "v2" : "pro", FALSE)) {
            P("no encoder\n");
            return 0;
        }
        decode(&s_, TRUE);
    } else if (!strcmp(part, "play"))
        play(n);
    else if (!strcmp(part, "submit"))
        submit(n);
    else
        effects(n);
    return 0;
}

int main(int argc, char **argv) {
    setvbuf(stdout, NULL, _IOFBF, 1 << 16);
    if (argc == 3) {
        int code = one(argv[1], atoi(argv[2]));
        fflush(stdout);
        // Not through the exit of the DLLs: engines and voices are left.
        TerminateProcess(GetCurrentProcess(), code);
    }
    char self[MAX_PATH], line[2 * MAX_PATH];
    GetModuleFileNameA(NULL, self, sizeof self);
    for (size_t i = 0; i < sizeof parts_ / sizeof *parts_; i++)
        for (int n = 0; n < parts_[i].cases; n++) {
            STARTUPINFOA si = {.cb = sizeof si};
            PROCESS_INFORMATION pi;
            DWORD code = 0;
            snprintf(line, sizeof line, "\"%s\" %s %d", self, parts_[i].name, n);
            if (!CreateProcessA(self, line, NULL, NULL, TRUE, 0, NULL, NULL, &si, &pi)) {
                P("no process\n");
                return 1;
            }
            if (WaitForSingleObject(pi.hProcess, parts_[i].ms) != WAIT_OBJECT_0)
                TerminateProcess(pi.hProcess, 0xDEAD);
            WaitForSingleObject(pi.hProcess, INFINITE);
            GetExitCodeProcess(pi.hProcess, &code);
            P("exit %s %d 0x%lx\n", parts_[i].name, n, code);
            CloseHandle(pi.hProcess);
            CloseHandle(pi.hThread);
        }
    return 0;
}
