// level: crt
// link: ole32
//
// DirectSound over WASAPI (D818, D1151), with no device in the way of what
// is checked: everything up to a playing buffer's cursors. With an endpoint:
//
//   creation    DirectSoundCreate and DirectSoundCreate8, the interfaces each
//               answers, the refusals; DirectSoundEnumerateA and W
//   device      GetCaps, SetCooperativeLevel, Compact, GetSpeakerConfig, the
//               primary buffer and its format
//   CoCreateInstance  an object without a device: nothing but Initialize
//               works, once (D1188)
//   buffer      CreateSoundBuffer with a DSBUFFERDESC and a DSBUFFERDESC1,
//               GetCaps, GetFormat, Lock around the end, Unlock, volume, pan
//               and frequency, DuplicateSoundBuffer on the same data
//   playing     a silent looping buffer's cursors move and Stop holds them; a
//               one-shot buffer ends by itself
//
// Without one ("no-endpoint" as argument) creation is DSERR_NODRIVER. It is a
// self-check: each line is `label yes|no`, and the exit code is the number of
// `no` lines.
#define COBJMACROS
#define INITGUID
#include <windows.h>
#include <mmreg.h>
#include <dsound.h>
#include <stdio.h>
#include <string.h>

static int failures;
static void expect(const char *label, int ok) {
    printf("%s %s\n", label, ok ? "yes" : "no");
    fflush(stdout);
    failures += !ok;
}

static int entries;
static int context;
static BOOL CALLBACK entry_a(GUID *guid, const char *name, const char *module, void *c) {
    entries += c == &context && !guid && !strcmp(name, "Primary Sound Driver") && !module[0];
    return TRUE;
}
static BOOL CALLBACK entry_w(GUID *guid, const WCHAR *name, const WCHAR *module, void *c) {
    entries += c == &context && !guid && !wcscmp(name, L"Primary Sound Driver") && !module[0];
    return TRUE;
}

typedef HRESULT(WINAPI *create_fn)(const GUID *, IDirectSound **, IUnknown *);
typedef HRESULT(WINAPI *create8_fn)(const GUID *, IDirectSound8 **, IUnknown *);

static WAVEFORMATEX wave = {WAVE_FORMAT_PCM, 2, 22050, 22050 * 4, 4, 16, 0};

static void buffers(IDirectSound8 *ds) {
    DSBUFFERDESC d = {sizeof d, DSBCAPS_CTRLVOLUME | DSBCAPS_CTRLPAN | DSBCAPS_CTRLFREQUENCY | DSBCAPS_GLOBALFOCUS, 8820, 0, &wave, {0}};
    IDirectSoundBuffer *b = 0, *copy = 0;
    expect("CreateSoundBuffer", IDirectSound8_CreateSoundBuffer(ds, &d, &b, 0) == DS_OK && b);
    IDirectSoundBuffer8 *b8 = 0;
    expect("  IDirectSoundBuffer8", IDirectSoundBuffer_QueryInterface(b, &IID_IDirectSoundBuffer8, (void **)&b8) == S_OK && b8);
    expect("  released", IDirectSoundBuffer8_Release(b8) == 1);
    void *none = &d;
    expect("  no IDirectSoundNotify",
           IDirectSoundBuffer_QueryInterface(b, &IID_IDirectSoundNotify, &none) == E_NOINTERFACE && !none);

    DSBCAPS caps = {sizeof caps};
    expect("  GetCaps", IDirectSoundBuffer_GetCaps(b, &caps) == DS_OK && caps.dwBufferBytes == 8820);
    WAVEFORMATEX got = {0};
    DWORD n = 0;
    expect("  GetFormat", IDirectSoundBuffer_GetFormat(b, &got, sizeof got, &n) == DS_OK && n == sizeof got &&
                              !memcmp(&got, &wave, sizeof got));

    void *p1 = 0, *p2 = &d;
    DWORD n1 = 0, n2 = 7;
    expect("  Lock the whole buffer",
           IDirectSoundBuffer_Lock(b, 0, 0, &p1, &n1, &p2, &n2, DSBLOCK_ENTIREBUFFER) == DS_OK && p1 && n1 == 8820 && !p2 && !n2);
    memset(p1, 0, n1);
    char *base = p1;
    expect("  Unlock", IDirectSoundBuffer_Unlock(b, p1, n1, p2, n2) == DS_OK);
    expect("  Lock around the end",
           IDirectSoundBuffer_Lock(b, 8000, 2000, &p1, &n1, &p2, &n2, 0) == DS_OK && (char *)p1 == base + 8000 &&
               n1 == 820 && (char *)p2 == base && n2 == 1180);
    expect("  Unlock both parts", IDirectSoundBuffer_Unlock(b, p1, n1, p2, n2) == DS_OK);
    expect("  Unlock elsewhere", IDirectSoundBuffer_Unlock(b, &d, 4, 0, 0) == DSERR_INVALIDPARAM);

    LONG v = 0;
    DWORD f = 0;
    expect("  volume", IDirectSoundBuffer_SetVolume(b, -1200) == DS_OK && IDirectSoundBuffer_GetVolume(b, &v) == DS_OK && v == -1200);
    expect("  pan", IDirectSoundBuffer_SetPan(b, 300) == DS_OK && IDirectSoundBuffer_GetPan(b, &v) == DS_OK && v == 300);
    expect("  frequency", IDirectSoundBuffer_SetFrequency(b, 44100) == DS_OK && IDirectSoundBuffer_GetFrequency(b, &f) == DS_OK && f == 44100);
    expect("  a volume out of range", IDirectSoundBuffer_SetVolume(b, 1) == DSERR_INVALIDPARAM);

    expect("DuplicateSoundBuffer", IDirectSound8_DuplicateSoundBuffer(ds, b, &copy) == DS_OK && copy != b);
    expect("  on the same data",
           IDirectSoundBuffer_Lock(copy, 0, 0, &p1, &n1, 0, 0, DSBLOCK_ENTIREBUFFER) == DS_OK && p1 == base);
    expect("  Release", IDirectSoundBuffer_Release(copy) == 0);

    DWORD play = 1, write = 1, status = 1;
    expect("a stopped buffer", IDirectSoundBuffer_GetStatus(b, &status) == DS_OK && !status &&
                                   IDirectSoundBuffer_GetCurrentPosition(b, &play, &write) == DS_OK && !play && !write);
    expect("Play, looping", IDirectSoundBuffer_Play(b, 0, 0, DSBPLAY_LOOPING) == DS_OK &&
                                IDirectSoundBuffer_GetStatus(b, &status) == DS_OK && status == (DSBSTATUS_PLAYING | DSBSTATUS_LOOPING));
    int moved = 0;
    for (int i = 0; i < 300 && !moved; i++) {
        Sleep(10);
        moved = IDirectSoundBuffer_GetCurrentPosition(b, &play, &write) == DS_OK && play && play % 4 == 0 && play < 8820 && write < 8820;
    }
    expect("  the play cursor moves", moved);
    expect("  Stop", IDirectSoundBuffer_Stop(b) == DS_OK && IDirectSoundBuffer_GetStatus(b, &status) == DS_OK && !status);
    DWORD after = 0;
    IDirectSoundBuffer_GetCurrentPosition(b, &play, 0);
    Sleep(100);
    expect("  the cursor holds", IDirectSoundBuffer_GetCurrentPosition(b, &after, 0) == DS_OK && after == play);
    expect("  SetCurrentPosition", IDirectSoundBuffer_SetCurrentPosition(b, 0) == DS_OK &&
                                       IDirectSoundBuffer_GetCurrentPosition(b, &play, 0) == DS_OK && !play);
    expect("Play, once", IDirectSoundBuffer_Play(b, 0, 0, 0) == DS_OK);
    for (int i = 0; i < 300; i++) {
        Sleep(10);
        IDirectSoundBuffer_GetStatus(b, &status);
        if (!status)
            break;
    }
    expect("  it ends by itself", !status);
    expect("  Release", IDirectSoundBuffer_Release(b) == 0);

    DSBUFFERDESC1 old = {sizeof old, DSBCAPS_CTRLVOLUME, 400, 0, &wave};
    expect("CreateSoundBuffer with a DSBUFFERDESC1",
           IDirectSound8_CreateSoundBuffer(ds, (DSBUFFERDESC *)&old, &b, 0) == DS_OK && IDirectSoundBuffer_Release(b) == 0);
    old.dwSize += 1;
    expect("  another size", IDirectSound8_CreateSoundBuffer(ds, (DSBUFFERDESC *)&old, &b, 0) == DSERR_INVALIDPARAM);
}

static void device(IDirectSound8 *ds) {
    DSCAPS caps = {sizeof caps};
    expect("GetCaps", IDirectSound8_GetCaps(ds, &caps) == DS_OK && caps.dwFlags & DSCAPS_SECONDARYSTEREO);
    caps.dwSize = 4;
    expect("  another size", IDirectSound8_GetCaps(ds, &caps) == DSERR_INVALIDPARAM);
    expect("Compact needs a level", IDirectSound8_Compact(ds) == DSERR_PRIOLEVELNEEDED);
    expect("SetCooperativeLevel", IDirectSound8_SetCooperativeLevel(ds, GetDesktopWindow(), DSSCL_PRIORITY) == DS_OK);
    expect("Compact", IDirectSound8_Compact(ds) == DS_OK);
    DWORD speakers = 0;
    expect("GetSpeakerConfig", IDirectSound8_GetSpeakerConfig(ds, &speakers) == DS_OK && speakers);
    expect("Initialize again", IDirectSound8_Initialize(ds, 0) == DSERR_ALREADYINITIALIZED);

    DSBUFFERDESC d = {sizeof d, DSBCAPS_PRIMARYBUFFER, 0, 0, 0, {0}};
    IDirectSoundBuffer *p = 0;
    expect("the primary buffer", IDirectSound8_CreateSoundBuffer(ds, &d, &p, 0) == DS_OK && p);
    WAVEFORMATEX got = {0};
    expect("  SetFormat", IDirectSoundBuffer_SetFormat(p, &wave) == DS_OK &&
                              IDirectSoundBuffer_GetFormat(p, &got, sizeof got, 0) == DS_OK && got.nSamplesPerSec == 22050);
    expect("  Release", IDirectSoundBuffer_Release(p) == 0);
    buffers(ds);
}

// DirectSound8 as Wwise makes it: CoCreateInstance, then Initialize (D1188).
static void through_com(int endpoint) {
    IDirectSound8 *ds = 0;
    void *q = &failures;
    expect("CoInitializeEx", SUCCEEDED(CoInitializeEx(0, COINIT_MULTITHREADED)));
    expect("CoCreateInstance", CoCreateInstance(&CLSID_DirectSound8, 0, CLSCTX_INPROC_SERVER, &IID_IDirectSound8, (void **)&ds) == S_OK && ds);
    if (!ds)
        return;
    DSCAPS caps = {sizeof caps};
    expect("  GetCaps before Initialize", IDirectSound8_GetCaps(ds, &caps) == DSERR_UNINITIALIZED);
    expect("  SetCooperativeLevel before it", IDirectSound8_SetCooperativeLevel(ds, GetDesktopWindow(), DSSCL_PRIORITY) == DSERR_UNINITIALIZED);
    DSBUFFERDESC d = {sizeof d, DSBCAPS_GLOBALFOCUS, 8820, 0, &wave, {0}};
    IDirectSoundBuffer *b = 0;
    expect("  CreateSoundBuffer before it", IDirectSound8_CreateSoundBuffer(ds, &d, &b, 0) == DSERR_UNINITIALIZED && !b);
    expect("  Initialize with an unknown device", IDirectSound8_Initialize(ds, &IID_IUnknown) == DSERR_NODRIVER);
    if (endpoint) {
        expect("  Initialize", IDirectSound8_Initialize(ds, 0) == DS_OK);
        expect("  Initialize again", IDirectSound8_Initialize(ds, 0) == DSERR_ALREADYINITIALIZED);
        expect("  GetCaps", IDirectSound8_GetCaps(ds, &caps) == DS_OK);
        expect("  CreateSoundBuffer", IDirectSound8_CreateSoundBuffer(ds, &d, &b, 0) == DS_OK && b);
        expect("  the buffer's Release", b && IDirectSoundBuffer_Release(b) == 0);
    } else {
        expect("  Initialize", IDirectSound8_Initialize(ds, 0) == DSERR_NODRIVER);
        expect("  Initialize again", IDirectSound8_Initialize(ds, 0) == DSERR_NODRIVER);
        expect("  GetCaps", IDirectSound8_GetCaps(ds, &caps) == DSERR_UNINITIALIZED);
    }
    expect("  Release", IDirectSound8_Release(ds) == 0);
    expect("the older class", CoCreateInstance(&CLSID_DirectSound, 0, CLSCTX_INPROC_SERVER, &IID_IDirectSound, (void **)&ds) == S_OK && ds);
    expect("  no IDirectSound8", ds && IDirectSound8_QueryInterface(ds, &IID_IDirectSound8, &q) == E_NOINTERFACE && !q);
    expect("  Release", ds && IDirectSound8_Release(ds) == 0);
    CoUninitialize();
}

int main(int argc, char **argv) {
    HMODULE m = LoadLibraryA("dsound.dll");
    create_fn create = (create_fn)(void *)GetProcAddress(m, "DirectSoundCreate");
    create8_fn create8 = (create8_fn)(void *)GetProcAddress(m, "DirectSoundCreate8");
    HRESULT(WINAPI * enum_a)(LPDSENUMCALLBACKA, void *) = (void *)GetProcAddress(m, "DirectSoundEnumerateA");
    HRESULT(WINAPI * enum_w)(LPDSENUMCALLBACKW, void *) = (void *)GetProcAddress(m, "DirectSoundEnumerateW");
    if (!create || !create8 || !enum_a || !enum_w)
        return 100;
    expect("DirectSoundEnumerateA", enum_a(entry_a, &context) == DS_OK && entries == 1);
    expect("DirectSoundEnumerateW", enum_w(entry_w, &context) == DS_OK && entries == 2);

    IDirectSound *ds = (void *)&failures;
    expect("an unknown device", create(&IID_IUnknown, &ds, 0) == DSERR_NODRIVER && !ds);
    expect("no aggregation", create(0, &ds, (IUnknown *)&failures) == DSERR_NOAGGREGATION && !ds);
    IDirectSound8 *ds8 = (void *)&failures;
    HRESULT hr = create8(0, &ds8, 0);
    if (argc > 1) {
        expect("no endpoint", hr == DSERR_NODRIVER && !ds8);
        through_com(0);
        return failures;
    }
    expect("DirectSoundCreate8", hr == DS_OK && ds8);
    if (hr != DS_OK)
        return failures;
    void *q = 0;
    expect("  IDirectSound8", IDirectSound8_QueryInterface(ds8, &IID_IDirectSound8, &q) == S_OK && q == ds8 &&
                                  IDirectSound8_Release(ds8) == 1);
    expect("DirectSoundCreate", create(&DSDEVID_DefaultPlayback, &ds, 0) == DS_OK && ds);
    expect("  no IDirectSound8", IDirectSound_QueryInterface(ds, &IID_IDirectSound8, &q) == E_NOINTERFACE && !q);
    expect("  Release", IDirectSound_Release(ds) == 0);
    device(ds8);
    expect("the device's last Release", IDirectSound8_Release(ds8) == 0);
    through_com(1);
    return failures;
}
