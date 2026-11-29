// level: kernel32-only
// cflags: -ffreestanding -fno-builtin -fms-extensions -D_WIN32_WINNT=0x0A00
//
// M9 Task 34 slice 6 (D551 item 3, D561): a program frees a buffer that is
// still queued on a playing source voice. Microsoft's XAUDIO2_BUFFER page
// says the audio data must stay valid until the buffer completes; XAudio2
// reads it in place (D551), so its processing thread then reads freed
// memory, and on Windows an access violation nobody handles ends the
// process with STATUS_ACCESS_VIOLATION (0xC0000005). Under minwine the
// read is FAudio's, in host code inside the engine thread's gate call, and
// the process ends with the same status (D561); the case expects that exit
// and minwine's fault line on stderr.
//
// The program queues a 2 s buffer of silence in its own VirtualAlloc block,
// starts the voice, frees the block with VirtualFree(MEM_RELEASE) once a
// pass has read it, and then waits: if it is still running after 3 s it
// prints "FAIL still running" and exits 1.

#include "k32.h"
#include <xaudio2.h>

#define M(p, f, ...) ((p)->lpVtbl->f((p), ##__VA_ARGS__))
#define RATE 48000

typedef HRESULT(WINAPI *create_fn)(IXAudio2 **, UINT32, XAUDIO2_PROCESSOR);
typedef HRESULT(WINAPI *coinit_fn)(void *, DWORD);

static volatile LONG started_;

static void WINAPI v_pass_start(IXAudio2VoiceCallback *i, UINT32 n) {
    (void)i;
    (void)n;
}
static void WINAPI v_none(IXAudio2VoiceCallback *i) {
    (void)i;
}
static void WINAPI v_ctx(IXAudio2VoiceCallback *i, void *c) {
    (void)i;
    (void)c;
}
static void WINAPI v_buffer_start(IXAudio2VoiceCallback *i, void *c) {
    (void)i;
    (void)c;
    InterlockedExchange(&started_, 1);
}
static void WINAPI v_error(IXAudio2VoiceCallback *i, void *c, HRESULT h) {
    (void)i;
    (void)c;
    (void)h;
}
static IXAudio2VoiceCallbackVtbl vtbl_ = {v_pass_start, v_none, v_none, v_buffer_start, v_ctx, v_ctx, v_error};
static IXAudio2VoiceCallback cb_ = {&vtbl_};

static void fail(const char *what) {
    out("FAIL ");
    out(what);
    out("\n");
    ExitProcess(1);
}

void entry(void) {
    HMODULE ole32 = LoadLibraryW(L"ole32.dll");
    coinit_fn coinit = ole32 ? (coinit_fn)(void *)GetProcAddress(ole32, "CoInitializeEx") : 0;
    HMODULE xa = LoadLibraryW(L"xaudio2_9.dll");
    create_fn create = xa ? (create_fn)(void *)GetProcAddress(xa, "XAudio2Create") : 0;
    if (!create || !coinit || coinit(0, COINIT_MULTITHREADED) != S_OK)
        fail("setup");
    IXAudio2 *x = 0;
    IXAudio2MasteringVoice *m = 0;
    IXAudio2SourceVoice *s = 0;
    if (create(&x, 0, XAUDIO2_DEFAULT_PROCESSOR) != S_OK ||
        M(x, CreateMasteringVoice, &m, 0, 0, 0, 0, 0, AudioCategory_GameEffects) != S_OK)
        fail("engine");
    WAVEFORMATEX f = {WAVE_FORMAT_PCM, 1, RATE, RATE * 2u, 2, 16, 0};
    if (M(x, CreateSourceVoice, &s, &f, 0, 2.0f, &cb_, 0, 0) != S_OK)
        fail("source");
    SIZE_T bytes = 2 * RATE * 2;  // 2 s, mono 16-bit, zero (silence)
    void *data = VirtualAlloc(0, bytes, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE);
    if (!data)
        fail("VirtualAlloc");
    XAUDIO2_BUFFER b = {0};
    b.AudioBytes = (UINT32)bytes;
    b.pAudioData = data;
    if (M(s, SubmitSourceBuffer, &b, 0) != S_OK || M(s, Start, 0, 0) != S_OK)
        fail("submit");
    for (int i = 0; i < 200 && !started_; i++)
        Sleep(10);
    if (!started_)
        fail("the buffer never started");
    out("freeing the queued buffer\n");
    if (!VirtualFree(data, 0, MEM_RELEASE))
        fail("VirtualFree");
    Sleep(3000);
    fail("still running");
}
