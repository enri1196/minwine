// level: crt
// link: mfplat mfuuid
// cflags: -Wno-c23-extensions
//
// M11, D1602: wmadmod.dll's CWMADecMediaObject, the Windows Media Audio
// decoder as a Media Foundation transform, without XAudio2. The sound is
// tests/fixtures/media/tone-wmav2.xwma, compiled in: a second of 1000 Hz, WMA
// v2, the left at 0.49 and the right at 0.24. The class object comes from
// DllGetClassObject, as FAudio asks for it.
//
//   class   the class object, its interfaces, aggregation
//   types   the input's and the output's, listed, set, tested and refused
//   order   each call before its types are set, and a second input before the
//           first one's output is taken
//   decode  every packet to float and then to 16-bit PCM: the frames that the
//           file says, on both channels as loud as they are, and the times
//   again   the same transform after NOTIFY_START_OF_STREAM and after a flush
//
// Self-checking: "<check>: ok" or "<check>: FAIL (got, wanted)"; exits with
// the failures. The statuses are native run 52524971790's where it has them
// (docs/m11-evidence/xaudio2-r1-windows, D1604); so are the times that the
// samples have although the packets have none. The rest is inferred.
#define COBJMACROS
#define INITGUID
#include <windows.h>
#include <mfapi.h>
#include <mferror.h>
#include <mfidl.h>
#include <mftransform.h>
#include <stdio.h>
#include "m11_xwma.h"

static const _Alignas(4) unsigned char file_[] = {
#embed "../fixtures/media/tone-wmav2.xwma"
};
static const _Alignas(4) unsigned char pro_[] = {
#embed "../fixtures/media/tone-wmapro.xwma"
};

DEFINE_GUID(CLSID_Decoder, 0x2eeb4adf, 0x4578, 0x4d10, 0xbc, 0xa7, 0xbb, 0x95, 0x5f, 0x56, 0x32, 0x0a);
DEFINE_GUID(SUBTYPE_V8, 0x161, 0, 0x10, 0x80, 0, 0, 0xaa, 0, 0x38, 0x9b, 0x71);
DEFINE_GUID(SUBTYPE_V9, 0x162, 0, 0x10, 0x80, 0, 0, 0xaa, 0, 0x38, 0x9b, 0x71);

static int failures;

static void check(const char *what, long long got, long long want) {
    if (got == want) {
        printf("%s: ok\n", what);
        return;
    }
    printf("%s: FAIL (%lld, %lld)\n", what, got, want);
    failures++;
}
#define HR(what, got, want) check(what, (long long)(unsigned)(got), (long long)(unsigned)(want))

static struct xwma x_;

static IMFTransform *decoder(HMODULE dll) {
    HRESULT(WINAPI * get)(REFCLSID, REFIID, void **) = (void *)GetProcAddress(dll, "DllGetClassObject");
    IClassFactory *factory = NULL;
    IMFTransform *t = NULL;
    if (!get) {
        printf("no DllGetClassObject\n");
        ExitProcess(101);
    }
    HR("another class", get(&IID_IUnknown, &IID_IClassFactory, (void **)&factory), CLASS_E_CLASSNOTAVAILABLE);
    HR("class object", get(&CLSID_Decoder, &IID_IClassFactory, (void **)&factory), S_OK);
    if (!factory)
        ExitProcess(102);
    HR("aggregation", IClassFactory_CreateInstance(factory, (IUnknown *)factory, &IID_IUnknown, (void **)&t),
       CLASS_E_NOAGGREGATION);
    HR("another interface", IClassFactory_CreateInstance(factory, NULL, &IID_IMFSample, (void **)&t), E_NOINTERFACE);
    HR("CreateInstance", IClassFactory_CreateInstance(factory, NULL, &IID_IMFTransform, (void **)&t), S_OK);
    IClassFactory_Release(factory);
    if (!t)
        ExitProcess(103);
    return t;
}

/// FAudio's own data for WMA v2: the codec's flags at 4.
static const BYTE extra_v8[16] = {0, 0, 0, 0, 31};
/// Windows' encoder's for tone-wmapro.xwma (native run 52524971790).
static const BYTE extra_v9[18] = {16, 0, 3, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0xe0, 0, 0x42, 0xc0};

static IMFMediaType *input_type(const GUID *subtype, UINT32 channels, UINT32 rate, UINT32 align) {
    IMFMediaType *t = NULL;
    MFCreateMediaType(&t);
    IMFMediaType_SetGUID(t, &MF_MT_MAJOR_TYPE, &MFMediaType_Audio);
    IMFMediaType_SetGUID(t, &MF_MT_SUBTYPE, subtype);
    IMFMediaType_SetUINT32(t, &MF_MT_AUDIO_NUM_CHANNELS, channels);
    IMFMediaType_SetUINT32(t, &MF_MT_AUDIO_SAMPLES_PER_SECOND, rate);
    IMFMediaType_SetUINT32(t, &MF_MT_AUDIO_AVG_BYTES_PER_SECOND, x_.format.nAvgBytesPerSec);
    IMFMediaType_SetUINT32(t, &MF_MT_AUDIO_BLOCK_ALIGNMENT, align);
    IMFMediaType_SetUINT32(t, &MF_MT_AUDIO_BITS_PER_SAMPLE, 16);
    if (subtype == &SUBTYPE_V9)
        IMFMediaType_SetBlob(t, &MF_MT_USER_DATA, extra_v9, sizeof extra_v9);
    else
        IMFMediaType_SetBlob(t, &MF_MT_USER_DATA, extra_v8, sizeof extra_v8);
    return t;
}

static IMFSample *sample_of(const BYTE *data, UINT32 bytes, UINT32 room) {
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

static void set_input(IMFTransform *t) {
    IMFMediaType *m = input_type(&SUBTYPE_V8, 2, 44100, x_.format.nBlockAlign);
    HR("SetInputType", IMFTransform_SetInputType(t, 0, m, 0), S_OK);
    IMFMediaType_Release(m);
}

static HRESULT take(IMFTransform *t, IMFSample *s) {
    MFT_OUTPUT_DATA_BUFFER out = {0, s, 0, NULL};
    DWORD status = 0;
    return IMFTransform_ProcessOutput(t, 0, 1, &out, &status);
}

static void types(IMFTransform *t) {
    DWORD in = 0, out = 0, flags = 0;
    IMFMediaType *m = NULL;
    MFT_OUTPUT_STREAM_INFO info;
    HR("GetStreamCount", IMFTransform_GetStreamCount(t, &in, &out), S_OK);
    check("  inputs", in, 1);
    check("  outputs", out, 1);
    HR("GetAttributes", IMFTransform_GetAttributes(t, NULL), E_NOTIMPL);
    HR("another stream", IMFTransform_GetInputAvailableType(t, 1, 0, &m), MF_E_INVALIDSTREAMNUMBER);
    HR("GetInputAvailableType", IMFTransform_GetInputAvailableType(t, 0, 0, &m), S_OK);
    if (m)
        IMFMediaType_Release(m);
    HR("  past the last", IMFTransform_GetInputAvailableType(t, 0, 99, &m), MF_E_NO_MORE_TYPES);

    HR("no input type: current", IMFTransform_GetInputCurrentType(t, 0, &m), MF_E_TRANSFORM_TYPE_NOT_SET);
    HR("no input type: outputs", IMFTransform_GetOutputAvailableType(t, 0, 0, &m), MF_E_TRANSFORM_TYPE_NOT_SET);
    HR("no input type: info", IMFTransform_GetOutputStreamInfo(t, 0, &info), MF_E_TRANSFORM_TYPE_NOT_SET);
    IMFSample *s = sample_of(x_.data, x_.format.nBlockAlign, x_.format.nBlockAlign);
    HR("no input type: ProcessInput", IMFTransform_ProcessInput(t, 0, s, 0), MF_E_TRANSFORM_TYPE_NOT_SET);
    HR("no input type: ProcessOutput", take(t, s), MF_E_TRANSFORM_TYPE_NOT_SET);
    IMFSample_Release(s);

    static const struct {
        const char *what;
        const GUID *subtype;
        UINT32 channels, rate, align;
    } bad[] = {
        {"refused: PCM", &MFAudioFormat_PCM, 2, 44100, 4},
        {"refused: 6 channels of WMA v2", &SUBTYPE_V8, 6, 44100, 744},
        {"refused: no channels", &SUBTYPE_V8, 0, 44100, 744},
        {"refused: no rate", &SUBTYPE_V8, 2, 0, 744},
        {"refused: no block alignment", &SUBTYPE_V8, 2, 44100, 0},
        {"refused: WMA Pro at 8000 Hz", &SUBTYPE_V9, 2, 8000, 744},
    };
    for (size_t i = 0; i < sizeof bad / sizeof *bad; i++) {
        m = input_type(bad[i].subtype, bad[i].channels, bad[i].rate, bad[i].align);
        HR(bad[i].what, IMFTransform_SetInputType(t, 0, m, 0), MF_E_INVALIDMEDIATYPE);
        IMFMediaType_Release(m);
    }
    m = input_type(&SUBTYPE_V8, 2, 44100, x_.format.nBlockAlign);
    HR("test only", IMFTransform_SetInputType(t, 0, m, MFT_SET_TYPE_TEST_ONLY), S_OK);
    IMFMediaType_Release(m);
    m = NULL;
    HR("  sets nothing", IMFTransform_GetInputCurrentType(t, 0, &m), MF_E_TRANSFORM_TYPE_NOT_SET);
    set_input(t);
    HR("GetInputCurrentType", IMFTransform_GetInputCurrentType(t, 0, &m), S_OK);
    UINT32 v = 0;
    if (m) {
        IMFMediaType_GetUINT32(m, &MF_MT_AUDIO_BLOCK_ALIGNMENT, &v);
        IMFMediaType_Release(m);
    }
    check("  block alignment", v, x_.format.nBlockAlign);
    HR("GetInputStatus", IMFTransform_GetInputStatus(t, 0, &flags), S_OK);
    check("  accepts data", flags, MFT_INPUT_STATUS_ACCEPT_DATA);
    HR("no output type: current", IMFTransform_GetOutputCurrentType(t, 0, &m), MF_E_TRANSFORM_TYPE_NOT_SET);
}

/// Set the output type of `bits` a sample from the list, as FAudio does.
static void set_output(IMFTransform *t, const GUID *subtype, UINT32 bits) {
    for (DWORD i = 0;; i++) {
        IMFMediaType *m = NULL;
        HRESULT hr = IMFTransform_GetOutputAvailableType(t, 0, i, &m);
        if (FAILED(hr)) {
            HR("GetOutputAvailableType", hr, S_OK);
            return;
        }
        GUID g;
        UINT32 b = 0, channels = 0, rate = 0, align = 0;
        IMFMediaType_GetGUID(m, &MF_MT_SUBTYPE, &g);
        IMFMediaType_GetUINT32(m, &MF_MT_AUDIO_BITS_PER_SAMPLE, &b);
        IMFMediaType_GetUINT32(m, &MF_MT_AUDIO_NUM_CHANNELS, &channels);
        IMFMediaType_GetUINT32(m, &MF_MT_AUDIO_SAMPLES_PER_SECOND, &rate);
        IMFMediaType_GetUINT32(m, &MF_MT_AUDIO_BLOCK_ALIGNMENT, &align);
        if (IsEqualGUID(&g, subtype) && b == bits) {
            check("output channels", channels, 2);
            check("output rate", rate, 44100);
            check("output block alignment", align, 2 * bits / 8);
            HR("SetOutputType", IMFTransform_SetOutputType(t, 0, m, 0), S_OK);
            // The channels are the input's.
            IMFMediaType_SetUINT32(m, &MF_MT_AUDIO_NUM_CHANNELS, 6);
            HR("  6 channels", IMFTransform_SetOutputType(t, 0, m, 0), MF_E_INVALIDMEDIATYPE);
            IMFMediaType_Release(m);
            return;
        }
        IMFMediaType_Release(m);
    }
}

static struct {
    long long frames;
    double peak[2];
    LONGLONG next;  // The time that the next sample should have.
    int off;        // The samples that have another.
} got_;

/// Take every sample there is.
static HRESULT drain(IMFTransform *t, UINT32 bits) {
    MFT_OUTPUT_STREAM_INFO info;
    IMFTransform_GetOutputStreamInfo(t, 0, &info);
    for (;;) {
        IMFSample *s = sample_of(NULL, 0, info.cbSize);
        HRESULT hr = take(t, s);
        if (hr == S_OK) {
            IMFMediaBuffer *b;
            BYTE *data;
            DWORD bytes = 0;
            LONGLONG time = -1, lasts = 0;
            IMFSample_ConvertToContiguousBuffer(s, &b);
            IMFMediaBuffer_Lock(b, &data, NULL, &bytes);
            for (DWORD i = 0; i < bytes / (bits / 8); i++) {
                double v = bits == 32 ? ((float *)data)[i] : ((short *)data)[i] / 32768.0;
                if (v > got_.peak[i & 1])
                    got_.peak[i & 1] = v;
            }
            IMFMediaBuffer_Unlock(b);
            IMFMediaBuffer_Release(b);
            got_.frames += bytes / (2 * bits / 8);
            IMFSample_GetSampleTime(s, &time);
            IMFSample_GetSampleDuration(s, &lasts);
            if (time < got_.next - 1 || time > got_.next + 1)
                got_.off++;
            got_.next = time + lasts;
        }
        IMFSample_Release(s);
        if (hr != S_OK)
            return hr;
    }
}

/// Decode the whole sound: `less` frames fewer than its table says.
static void decode(IMFTransform *t, UINT32 bits, DWORD end, UINT32 less) {
    memset(&got_, 0, sizeof got_);
    HR("NOTIFY_START_OF_STREAM", IMFTransform_ProcessMessage(t, MFT_MESSAGE_NOTIFY_START_OF_STREAM, 0), S_OK);
    for (UINT32 at = 0; at < x_.bytes; at += x_.format.nBlockAlign) {
        IMFSample *s = sample_of(x_.data + at, x_.format.nBlockAlign, x_.format.nBlockAlign);
        HR("ProcessInput", IMFTransform_ProcessInput(t, 0, s, 0), S_OK);
        HR("  another", IMFTransform_ProcessInput(t, 0, s, 0), MF_E_NOTACCEPTING);
        IMFSample_Release(s);
        HR("  taken", drain(t, bits), MF_E_TRANSFORM_NEED_MORE_INPUT);
    }
    HR("its end", IMFTransform_ProcessMessage(t, end, 0), S_OK);
    HR("  taken", drain(t, bits), MF_E_TRANSFORM_NEED_MORE_INPUT);
    check("frames", got_.frames, x_.dpds[x_.packets - 1] / 4 - less);
    // The codec's error where the tone begins is a little above it.
    check("left's peak", got_.peak[0] > 0.47 && got_.peak[0] < 0.52, 1);
    check("right's peak", got_.peak[1] > 0.23 && got_.peak[1] < 0.28, 1);
    check("samples with another time", got_.off, 0);
}

int main(void) {
    x_ = xwma_of(file_, sizeof file_);
    HMODULE dll = LoadLibraryW(L"wmadmod.dll");
    if (!dll) {
        printf("no wmadmod.dll\n");
        return 100;
    }
    MFStartup(MF_VERSION, MFSTARTUP_LITE);
    IMFTransform *t = decoder(dll);
    types(t);
    set_output(t, &MFAudioFormat_Float, 32);
    IMFSample *small = sample_of(NULL, 0, 4);
    HR("too small a buffer", take(t, small), MF_E_BUFFERTOOSMALL);
    IMFSample_Release(small);
    IMFSample *any = sample_of(NULL, 0, 65536);
    HR("nothing yet", take(t, any), MF_E_TRANSFORM_NEED_MORE_INPUT);
    IMFSample_Release(any);
    decode(t, 32, MFT_MESSAGE_COMMAND_DRAIN, 0);
    decode(t, 32, MFT_MESSAGE_NOTIFY_END_OF_STREAM, 0);
    set_output(t, &MFAudioFormat_PCM, 16);
    decode(t, 16, MFT_MESSAGE_COMMAND_DRAIN, 0);
    // Half a stream, forgotten.
    IMFSample *s = sample_of(x_.data, x_.format.nBlockAlign, x_.format.nBlockAlign);
    HR("ProcessInput", IMFTransform_ProcessInput(t, 0, s, 0), S_OK);
    IMFSample_Release(s);
    HR("flush", IMFTransform_ProcessMessage(t, MFT_MESSAGE_COMMAND_FLUSH, 0), S_OK);
    any = sample_of(NULL, 0, 65536);
    HR("nothing after it", take(t, any), MF_E_TRANSFORM_NEED_MORE_INPUT);
    IMFSample_Release(any);
    decode(t, 16, MFT_MESSAGE_COMMAND_DRAIN, 0);
    // WMA Pro, from Windows' encoder. Windows gives 44100 frames; the host's
    // decoder cuts 512 more off the end (a known difference, D1604).
    x_ = xwma_of(pro_, sizeof pro_);
    IMFMediaType *m = input_type(&SUBTYPE_V9, 2, 44100, x_.format.nBlockAlign);
    HR("WMA Pro", IMFTransform_SetInputType(t, 0, m, 0), S_OK);
    IMFMediaType_Release(m);
    set_output(t, &MFAudioFormat_Float, 32);
    decode(t, 32, MFT_MESSAGE_COMMAND_DRAIN, 512);
    check("references left", IMFTransform_Release(t), 0);
    printf("%s\n", failures ? "wmadmod: fail" : "wmadmod: pass");
    return failures;
}
