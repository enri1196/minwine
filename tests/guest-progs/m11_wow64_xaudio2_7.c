// arch: x86
// level: crt
// link: ole32 oleaut32
//
// D1187: Microsoft's own 32-bit XAudio2_7.dll, X3DAudio1_7.dll and
// XAPOFX1_5.dll, as the DirectX redistributable installs them, over minwine;
// and DirectSound8 through CoCreateInstance, as games with a middleware mixer
// create it. No conformance case runs it: the DLLs are Microsoft's and are not
// in this repository. It says on its first line which part it lacks, and plays
// 440 Hz on the left and 660 Hz on the right for a second each time, so it runs
// only inside a private null sink:
//
//   m11_wow64_xaudio2_7.exe xaudio2 | x3daudio | xapofx | dsound
//
// The 2.7 interfaces are declared here: the SDK's headers have only 2.8's. The
// order of their methods is the DirectX SDK's (June 2010) XAudio2.h.
#define COBJMACROS
#include <initguid.h>
#include <math.h>
#include <stdio.h>
#include <string.h>
#include <windows.h>
#include <mmsystem.h>
#include <dsound.h>

#define RATE 48000

DEFINE_GUID(CLSID_XAudio2_27, 0x5a508685, 0xa254, 0x4fba, 0x9b, 0x82, 0x9a, 0x24, 0xb0, 0x03, 0x06, 0xaf);
DEFINE_GUID(IID_IXAudio2_27, 0x8bcf1f58, 0x9fe7, 0x4583, 0x8a, 0xc6, 0xe2, 0xad, 0xc4, 0x65, 0xc8, 0xbb);
DEFINE_GUID(CLSID_DS8, 0x3901cc3f, 0x84b5, 0x4fa4, 0xba, 0x35, 0xaa, 0x81, 0x72, 0xb8, 0xa0, 0x9b);
DEFINE_GUID(IID_DS8, 0xc50a7e93, 0xf395, 0x4834, 0x9e, 0xf6, 0x7f, 0xa9, 0x9d, 0xe5, 0x09, 0x66);
DEFINE_GUID(CLSID_FXReverb_15, 0x6a93130e, 0x1d53, 0x41d1, 0xa9, 0xcf, 0xe7, 0x58, 0x80, 0x0b, 0xb1, 0x79);

#pragma pack(push, 1)
typedef struct {
    UINT32 Flags, AudioBytes;
    const BYTE *pAudioData;
    UINT32 PlayBegin, PlayLength, LoopBegin, LoopLength, LoopCount;
    void *pContext;
} Buffer27;
typedef struct {
    void *pCurrentBufferContext;
    UINT32 BuffersQueued;
    UINT64 SamplesPlayed;
} State27;
#pragma pack(pop)

typedef struct Obj {
    void **vt;
} Obj;
#define CALL(o, n, types) ((HRESULT(STDMETHODCALLTYPE *) types)((o)->vt[n]))

static short pcm[2 * RATE];
static LONG passes, ended, buffer_ends;
static void *end_context;

static void make(void)
{
    for (int i = 0; i < RATE; i++) {
        pcm[2 * i] = (short)(0.5 * 32767 * sin(2 * 3.14159265358979323846 * 440 * i / RATE));
        pcm[2 * i + 1] = (short)(0.5 * 32767 * sin(2 * 3.14159265358979323846 * 660 * i / RATE));
    }
}

static WAVEFORMATEX format(void)
{
    WAVEFORMATEX f = {WAVE_FORMAT_PCM, 2, RATE, RATE * 4, 4, 16, 0};
    return f;
}

static void STDMETHODCALLTYPE e_start(void *i) { InterlockedIncrement(&passes); }
static void STDMETHODCALLTYPE e_end(void *i) {}
static void STDMETHODCALLTYPE e_error(void *i, HRESULT e) { printf("engine error %08lx\n", e); }
static void STDMETHODCALLTYPE v_pass(void *i, UINT32 n) {}
static void STDMETHODCALLTYPE v_void(void *i) {}
static void STDMETHODCALLTYPE v_stream(void *i) { InterlockedIncrement(&ended); }
static void STDMETHODCALLTYPE v_begin(void *i, void *c) {}
static void STDMETHODCALLTYPE v_bend(void *i, void *c)
{
    end_context = c;
    InterlockedIncrement(&buffer_ends);
}
static void STDMETHODCALLTYPE v_error(void *i, void *c, HRESULT e) { printf("voice error %08lx\n", e); }
static void *engine_vt[] = {e_start, e_end, e_error};
static void *voice_vt[] = {v_pass, v_void, v_stream, v_begin, v_bend, v_begin, v_error};
static Obj engine_cb = {engine_vt}, voice_cb = {voice_vt};

static int hr(const char *what, HRESULT h)
{
    printf("%s: %08lx\n", what, h);
    return FAILED(h);
}

static int xaudio2(void)
{
    Obj *x = NULL, *master = NULL, *src = NULL;
    if (hr("CoCreateInstance(XAudio2 2.7)", CoCreateInstance(&CLSID_XAudio2_27, NULL, CLSCTX_INPROC_SERVER, &IID_IXAudio2_27, (void **)&x)))
        return 1;
    if (hr("Initialize", CALL(x, 5, (Obj *, UINT32, UINT32))(x, 0, 0xffffffff)))
        return 1;
    UINT32 devices = 0;
    hr("GetDeviceCount", CALL(x, 3, (Obj *, UINT32 *))(x, &devices));
    printf("devices: %s\n", devices ? "at least one" : "none");
    hr("RegisterForCallbacks", CALL(x, 6, (Obj *, Obj *))(x, &engine_cb));
    if (hr("CreateMasteringVoice", CALL(x, 10, (Obj *, Obj **, UINT32, UINT32, UINT32, UINT32, void *))(x, &master, 2, RATE, 0, 0, NULL)))
        return 1;
    WAVEFORMATEX f = format();
    if (hr("CreateSourceVoice", CALL(x, 8, (Obj *, Obj **, WAVEFORMATEX *, UINT32, float, Obj *, void *, void *))(x, &src, &f, 0, 2.0f, &voice_cb, NULL, NULL)))
        return 1;
    Buffer27 b = {0x40, sizeof pcm, (const BYTE *)pcm, 0, 0, 0, 0, 0, (void *)0x1234};
    // IXAudio2Voice has 19 methods and no IUnknown: Start is the 20th.
    hr("SubmitSourceBuffer", CALL(src, 21, (Obj *, Buffer27 *, void *))(src, &b, NULL));
    hr("Start", CALL(src, 19, (Obj *, UINT32, UINT32))(src, 0, 0));
    DWORD t = GetTickCount();
    while (!ended && GetTickCount() - t < 5000)
        Sleep(10);
    State27 s;
    memset(&s, 0xcc, sizeof s);
    ((void(STDMETHODCALLTYPE *)(Obj *, State27 *))src->vt[25])(src, &s);
    printf("stream end: %ld, buffer end: %ld, its context: %s\n", ended, buffer_ends, end_context == (void *)0x1234 ? "yes" : "no");
    // SamplesPlayed starts again at 0 after an end of stream.
    printf("queued: %u, frames since the stream's end: %I64u\n", s.BuffersQueued, s.SamplesPlayed);
    printf("engine passes: %s\n", passes > 50 ? "more than 50" : "too few");
    // What the voice played may still be queued at the endpoint.
    Sleep(200);
    ((void(STDMETHODCALLTYPE *)(Obj *))src->vt[18])(src);
    ((void(STDMETHODCALLTYPE *)(Obj *))master->vt[18])(master);
    CALL(x, 12, (Obj *))(x);
    printf("Release: %lu\n", (ULONG)CALL(x, 2, (Obj *))(x));
    return !(ended == 1 && buffer_ends == 1 && !s.BuffersQueued && passes > 50);
}

typedef struct {
    float front[3], top[3], pos[3], vel[3];
    void *cone;
} Listener;
typedef struct {
    void *cone;
    float front[3], top[3], pos[3], vel[3], inner, inner_angle;
    UINT32 channels;
    float radius, *azimuths;
    void *curves[5];
    float distance_scaler, doppler_scaler;
} Emitter;
typedef struct {
    float *matrix, *delay;
    UINT32 src, dst;
    float lpf_direct, lpf_reverb, reverb, doppler, angle, distance, evel, lvel;
} Dsp;

static int x3daudio(void)
{
    HMODULE m = LoadLibraryA("X3DAudio1_7.dll");
    void(__cdecl * init)(UINT32, float, BYTE *) = (void *)GetProcAddress(m, "X3DAudioInitialize");
    void(__cdecl * calc)(const BYTE *, const Listener *, const Emitter *, UINT32, Dsp *) = (void *)GetProcAddress(m, "X3DAudioCalculate");
    printf("X3DAudio1_7: %s\n", init && calc ? "loaded" : "not there");
    if (!init || !calc)
        return 1;
    BYTE handle[20];
    init(3, 343.5f, handle);
    Listener l = {{0, 0, 1}, {0, 1, 0}, {0, 0, 0}, {0, 0, 0}, NULL};
    float matrix[2] = {-1, -1};
    Emitter e;
    memset(&e, 0, sizeof e);
    e.front[2] = e.top[1] = 1;
    e.pos[0] = 10;
    e.channels = 1;
    e.distance_scaler = e.doppler_scaler = 1;
    Dsp d;
    memset(&d, 0, sizeof d);
    d.matrix = matrix;
    d.src = 1;
    d.dst = 2;
    calc(handle, &l, &e, 1, &d);
    printf("a source 10 to the right: left %.3f, right %.3f, distance %.1f\n", matrix[0], matrix[1], d.distance);
    return !(matrix[1] > matrix[0] && matrix[0] >= 0 && d.distance == 10);
}

static int xapofx(void)
{
    HMODULE m = LoadLibraryA("XAPOFX1_5.dll");
    HRESULT(__cdecl * create)(REFCLSID, IUnknown **) = (void *)GetProcAddress(m, "CreateFX");
    printf("XAPOFX1_5: %s\n", create ? "loaded" : "not there");
    IUnknown *u = NULL;
    if (!create || hr("CreateFX(FXReverb)", create(&CLSID_FXReverb_15, &u)))
        return 1;
    ULONG left = IUnknown_Release(u);
    printf("Release: %lu\n", left);
    return left != 0;
}

static int ds8(void)
{
    IDirectSound8 *d = NULL;
    if (hr("CoCreateInstance(DirectSound8)", CoCreateInstance(&CLSID_DS8, NULL, CLSCTX_INPROC_SERVER, &IID_DS8, (void **)&d)))
        return 1;
    int bad = hr("Initialize", IDirectSound8_Initialize(d, NULL));
    bad |= hr("SetCooperativeLevel", IDirectSound8_SetCooperativeLevel(d, GetDesktopWindow(), DSSCL_PRIORITY));
    WAVEFORMATEX f = format();
    DSBUFFERDESC desc = {sizeof desc, DSBCAPS_GLOBALFOCUS | DSBCAPS_GETCURRENTPOSITION2, sizeof pcm, 0, &f};
    IDirectSoundBuffer *b = NULL;
    if (hr("CreateSoundBuffer", IDirectSound8_CreateSoundBuffer(d, &desc, &b, NULL)))
        return 1;
    void *p = NULL;
    DWORD n = 0;
    bad |= hr("Lock", IDirectSoundBuffer_Lock(b, 0, sizeof pcm, &p, &n, NULL, NULL, 0));
    if (p)
        memcpy(p, pcm, n);
    bad |= hr("Unlock", IDirectSoundBuffer_Unlock(b, p, n, NULL, 0));
    bad |= hr("Play", IDirectSoundBuffer_Play(b, 0, 0, 0));
    DWORD t = GetTickCount(), s = DSBSTATUS_PLAYING;
    while ((s & DSBSTATUS_PLAYING) && GetTickCount() - t < 5000) {
        Sleep(10);
        IDirectSoundBuffer_GetStatus(b, &s);
    }
    printf("played to its end: %s\n", s & DSBSTATUS_PLAYING ? "no" : "yes");
    bad |= !!(s & DSBSTATUS_PLAYING);
    IDirectSoundBuffer_Release(b);
    printf("Release: %lu\n", IDirectSound8_Release(d));
    return bad;
}

int main(int argc, char **argv)
{
    const char *part = argc > 1 ? argv[1] : "";
    setvbuf(stdout, NULL, _IONBF, 0);
    make();
    hr("CoInitializeEx", CoInitializeEx(NULL, COINIT_MULTITHREADED));
    int r = !strcmp(part, "xaudio2") ? xaudio2() : !strcmp(part, "x3daudio") ? x3daudio() : !strcmp(part, "xapofx") ? xapofx() : !strcmp(part, "dsound") ? ds8() : 2;
    if (r == 2)
        puts("usage: m11_wow64_xaudio2_7.exe xaudio2 | x3daudio | xapofx | dsound");
    else
        puts(r ? "FAILED" : "ok");
    return r;
}
