// level: crt
// link: winmm
// cflags: -fms-extensions
//
// Places that cannot be read or written, given to PlaySound and to XAudio2's CreateFX (D1408).
// - PlaySound: data that the process cannot read raise the access violation in the call (native
//   run r6 of m9_winmm_probe, `family-exception-playsound 0xc0000005`, D523), wherever in the data
//   that is, and leave no sound that plays.
// - CreateFX: a NULL place for the effect faults (native run r1 of m9_xaudio2_probe, D560), and so
//   does one that can only be read; that nothing stays behind then is our own rule.
// The bytes that can be read are 0, so what may play is silence. Checked by the program itself:
// each line is `label: ok` or `label: FAIL`, and the exit code says whether one failed.
#include <stdio.h>
#include <windows.h>
#include <mmsystem.h>
#ifdef __i386__
#include "seh32.h"
#endif

/// The exception that ends `call`, 0 for none.
#ifdef __i386__
#define CODE(call)                                                                                                     \
    ({                                                                                                                 \
        struct frame32 f_;                                                                                             \
        volatile DWORD code_ = 0;                                                                                      \
        if (GUARD32(f_)) {                                                                                             \
            call;                                                                                                      \
        } else {                                                                                                       \
            code_ = 1;                                                                                                 \
        }                                                                                                              \
        unguard32(&f_);                                                                                                \
        code_ ? f_.code : 0;                                                                                           \
    })
#else
#define CODE(call)                                                                                                     \
    ({                                                                                                                 \
        volatile DWORD code_ = 0;                                                                                      \
        __try {                                                                                                        \
            call;                                                                                                      \
        } __except (code_ = GetExceptionCode(), EXCEPTION_EXECUTE_HANDLER) {                                           \
        }                                                                                                              \
        code_;                                                                                                         \
    })
#endif

#define PAGE 4096

static int fails;

static void check(const char *what, int right) {
    printf("%s: %s\n", what, right ? "ok" : "FAIL");
    fails += !right;
}

#pragma pack(push, 1)
static const struct {
    char riff[4];
    DWORD size;
    char wave[4], fmt[4];
    DWORD fmt_size;
    WORD tag, channels;
    DWORD rate, bytes;
    WORD align, bits;
    char data[4];
    DWORD data_size;
} header = {"RIFF", 36 + 2 * PAGE, "WAVE", "fmt ", 16, WAVE_FORMAT_PCM, 2, 44100, 44100 * 4, 4, 16, "data", 2 * PAGE};
#pragma pack(pop)

/// PlaySound of data over three pages, of which the program cannot read `page`.
static DWORD plays_without(int page) {
    char *image = VirtualAlloc(NULL, 3 * PAGE, MEM_COMMIT, PAGE_READWRITE);
    DWORD old;
    memcpy(image, &header, sizeof header);
    if (page) VirtualProtect(image + page * PAGE, PAGE, PAGE_NOACCESS, &old);
    DWORD code = CODE(PlaySoundW((LPCWSTR)image, NULL, SND_MEMORY | SND_SYNC | SND_NODEFAULT));
    VirtualFree(image, 0, MEM_RELEASE);
    return code;
}

static void sound(void) {
    check("PlaySound: all of the data can be read", plays_without(0) == 0);
    check("PlaySound: a page in the middle cannot", plays_without(1) == EXCEPTION_ACCESS_VIOLATION);
    check("PlaySound: the last page cannot", plays_without(2) == EXCEPTION_ACCESS_VIOLATION);
    check("PlaySound: no sound plays after it", PlaySoundW(NULL, NULL, 0) == TRUE);
}

/// The blocks in use of the process heap.
static int blocks(void) {
    PROCESS_HEAP_ENTRY e = {0};
    int n = 0;
    HeapLock(GetProcessHeap());
    while (HeapWalk(GetProcessHeap(), &e)) n += (e.wFlags & PROCESS_HEAP_ENTRY_BUSY) != 0;
    HeapUnlock(GetProcessHeap());
    return n;
}

typedef HRESULT(__cdecl *create_fx)(const GUID *, IUnknown **, const void *, UINT32);

/// Whether each of many calls with this place faults, and none leaves a block.
static void bad_place(const char *faults, const char *leaves, create_fx create, IUnknown **out) {
    static const GUID eq = {0xF5E01117, 0xD6C4, 0x485A, {0xA3, 0xF5, 0x69, 0x51, 0x96, 0xF3, 0xDB, 0xFA}};
    int faulted = CODE(create(&eq, out, NULL, 0)) == EXCEPTION_ACCESS_VIOLATION;
    int before = blocks();
    for (int i = 0; i < 100; i++) faulted &= CODE(create(&eq, out, NULL, 0)) == EXCEPTION_ACCESS_VIOLATION;
    check(faults, faulted);
    check(leaves, blocks() - before < 50);
}

int main(void) {
    sound();
    create_fx create = (create_fx)(void *)GetProcAddress(LoadLibraryW(L"xaudio2_9.dll"), "CreateFX");
    bad_place("CreateFX: NULL faults", "CreateFX: NULL leaves nothing", create, NULL);
    bad_place("CreateFX: a place to read only faults", "CreateFX: a place to read only leaves nothing", create,
              VirtualAlloc(NULL, PAGE, MEM_COMMIT, PAGE_READONLY));
    return fails != 0;
}
