// level: crt
// link: ole32 oleaut32 gdi32 user32 uuid
//
// M11, D1490: JPEG pictures. The pixels are those that Windows made of the same
// files (native run D12, the checksums of its rows), and what is refused has the
// answers of native run D24. Damaged files, files that two threads read at once,
// and a process that is short of memory: each may be refused, and none may end
// the program. Each part runs in a process of its own (m11_typed.h).
#include "m11_typed.h"
#include <oleauto.h>
#include <olectl.h>
#include "m11_typed_jpeg.h"

#define COUNT(a) (sizeof(a) / sizeof *(a))

static HRESULT loads(const void *b, ULONG n, IPicture **p) {
    IStream *s = NULL;
    HGLOBAL h = GlobalAlloc(GMEM_MOVEABLE, n ? n : 1);
    *p = NULL;
    if (!h) return E_OUTOFMEMORY;
    memcpy(GlobalLock(h), b, n), GlobalUnlock(h);
    HRESULT hr = CreateStreamOnHGlobal(h, TRUE, &s);
    if (hr) return GlobalFree(h), hr;
    ULARGE_INTEGER size = {.QuadPart = n};
    IStream_SetSize(s, size);
    hr = OleLoadPicture(s, 0, FALSE, &IID_IPicture, (void **)p);
    IStream_Release(s);
    if (hr) *p = NULL;
    return hr;
}
static HRESULT answers(const void *b, ULONG n) {
    IPicture *p;
    const HRESULT hr = loads(b, n, &p);
    if (p) IPicture_Release(p);
    return hr;
}
static int section(IPicture *p, DIBSECTION *d) {
    OLE_HANDLE h = 0;
    IPicture_get_Handle(p, &h);
    return GetObjectW((HANDLE)(LONG_PTR)(LONG)h, sizeof *d, d) == sizeof *d;
}
/// A checksum (FNV-1a) of the first `n` rows, red before green before blue.
static DWORD pixels(const DIBSECTION *d, int n) {
    DWORD h = 0x811C9DC5;
    for (int y = 0; y < n; y++) {
        const BYTE *row = (const BYTE *)d->dsBm.bmBits + (d->dsBm.bmHeight - 1 - y) * d->dsBm.bmWidthBytes;
        for (int x = 0; x < d->dsBm.bmWidth; x++)
            for (int c = 2; c >= 0; c--) h = (h ^ row[3 * x + c]) * 0x01000193;
    }
    return h;
}

typedef struct {
    const char *name;
    const BYTE *b;
    ULONG n;
    int rows;
    DWORD sum;
} Picture;
#define P(name, rows, sum) {#name, file_##name, sizeof file_##name, rows, sum}
static void whole(void) {
    static const Picture all[] = {
        P(colour, 13, 0x877D8986),
        P(halved, 13, 0x53FE977E),
        P(progressive, 13, 0x53FE977E),
        P(grey, 13, 0xEA1C90AB),
        P(spoilt, 13, 0xD0DAD252),
        P(cut, 8, 0x8519FB2F),
        P(noend, 8, 0x8519FB2F),
    };
    for (size_t i = 0; i < COUNT(all); i++) {
        IPicture *p;
        DIBSECTION d = {0};
        SHORT type = 0;
        DWORD bits = 9;
        const HRESULT hr = loads(all[i].b, all[i].n, &p);
        printf("%s: %08lx\n", all[i].name, (unsigned long)hr);
        expect("loads", hr == S_OK);
        if (hr) continue;
        IPicture_get_Type(p, &type), IPicture_get_Attributes(p, &bits);
        expect("a bitmap", type == PICTYPE_BITMAP && bits == 0);
        expect("a section of 24 bits", section(p, &d) && d.dsBm.bmWidth == 19 && d.dsBm.bmHeight == 13 && d.dsBm.bmBitsPixel == 24);
        expect("the pixels of Windows", pixels(&d, all[i].rows) == all[i].sum);
        IPicture_Release(p);
    }
}

static BYTE file[1 << 12];
static ULONG file_n;
static void take(const BYTE *b, ULONG n) { memcpy(file, b, file_n = n); }
#define TAKE(name) take(file_##name, sizeof file_##name)
/// The place of marker `m` among the segments.
static ULONG marker(BYTE m) {
    for (ULONG i = 2; i + 4 < file_n && file[i] == 0xFF;) {
        if (file[i + 1] == m) return i;
        i += 2u + (file[i + 2] << 8 | file[i + 3]);
    }
    return 0;
}
static void wants(const char *what, HRESULT want) {
    const HRESULT hr = answers(file, file_n);
    if (hr != want) printf("%08lx and not %08lx\n", (unsigned long)hr, (unsigned long)want);
    expect(what, hr == want);
}
static void sized(const char *what, ULONG w, ULONG h, HRESULT want) {
    TAKE(colour);
    const ULONG s = marker(0xC0);
    file[s + 5] = (BYTE)(h >> 8), file[s + 6] = (BYTE)h, file[s + 7] = (BYTE)(w >> 8), file[s + 8] = (BYTE)w;
    wants(what, want);
}
/// Native run D24.
static void refused(void) {
    ULONG s;
    TAKE(cmyk), wants("CMYK", E_FAIL);
    TAKE(ycck), wants("YCCK", E_FAIL);
    TAKE(png), wants("PNG", CTL_E_INVALIDPICTURE);
    TAKE(headless), wants("cut off before its pixels", E_UNEXPECTED);
    TAKE(colour), file_n = 2, wants("two bytes", E_UNEXPECTED);
    TAKE(colour), file_n = 1, wants("one byte", CTL_E_INVALIDPICTURE);
    TAKE(progressive), file_n -= 2, wants("a progressive one without its end", E_FAIL);
    TAKE(colour), file[marker(0xC0) + 4] = 12, wants("12 bits", E_FAIL);
    static const BYTE frames[] = {0xC3, 0xC9, 0xCA, 0xCB};
    for (size_t i = 0; i < COUNT(frames); i++) TAKE(colour), file[marker(0xC0) + 1] = frames[i], wants("a frame of another kind", E_FAIL);
    TAKE(colour), file[marker(0xC0) + 1] = 0xC1, wants("an extended frame", S_OK);
    TAKE(colour), s = marker(0xC4), memset(file + s + 5, 0xFF, 16), wants("too many codes", E_FAIL);
    TAKE(colour), s = marker(0xC4), memset(file + s + 5, 0, 16), wants("no codes", E_FAIL);
    TAKE(colour), s = marker(0xC0), file[s + 12] = 3, wants("a quantization table that is not there", E_FAIL);
    TAKE(colour), s = marker(0xDA), file[s + 6] = 0x33, wants("Huffman tables that are not there", E_FAIL);
    TAKE(colour), s = marker(0xC0), file[s + 11] = 0, wants("samples of 0x0", E_FAIL);
    sized("no width", 0, 13, E_FAIL);
    sized("no height", 19, 0, E_FAIL);
    sized("one pixel", 1, 1, S_OK);
    sized("wider than any", 65535, 1, E_FAIL);
    sized("as wide as any", 65500, 1, S_OK);
    sized("higher than any", 1, 65535, E_FAIL);
    sized("larger than memory", 65500, 65500, E_OUTOFMEMORY);
}

/// The bytes that the process' heap has given out.
static SIZE_T heap_used(void) {
    PROCESS_HEAP_ENTRY e = {.lpData = NULL};
    SIZE_T n = 0;
    HeapLock(GetProcessHeap());
    while (HeapWalk(GetProcessHeap(), &e))
        if (e.wFlags & PROCESS_HEAP_ENTRY_BUSY) n += e.cbData;
    HeapUnlock(GetProcessHeap());
    return n;
}
static LONG objects(void) { return (LONG)GetGuiResources(GetCurrentProcess(), GR_GDIOBJECTS); }

typedef struct {
    const BYTE *b;
    ULONG n;
} File;
#define F(name) {file_##name, sizeof file_##name}
static const File files[] = {F(colour), F(halved), F(progressive), F(grey), F(cmyk), F(ycck)};
static UINT next(UINT *seed) {
    *seed = *seed * 1103515245u + 12345u;
    return *seed >> 8;
}
/// Load a file with a few random bytes, in its head alone every second time, now
/// and then cut off.
static void loads_damaged(UINT *seed, int round) {
    BYTE b[1024];
    const File f = files[next(seed) % COUNT(files)];
    ULONG n = f.n, scan = 0;
    memcpy(b, f.b, n);
    while (b[scan] != 0xFF || b[scan + 1] != 0xDA) scan++;
    for (int i = 0; i <= round % 4; i++) {
        const UINT at = next(seed) % (round & 1 ? n : scan + 14);
        b[at] = (BYTE)next(seed);
    }
    if (next(seed) % 8 == 0) n = next(seed) % n;
    // A large size is a question of time.
    for (ULONG i = 0; i + 9 < n; i++)
        if (b[i] == 0xFF && (b[i + 1] & 0xF0) == 0xC0 && b[i + 1] != 0xC4) b[i + 5] = 0, b[i + 7] = 0;
    answers(b, n);
}
/// `JPEG_ROUNDS` and `JPEG_SEED` ask for more.
static UINT asked(const char *name, UINT usual) {
    char v[16];
    return GetEnvironmentVariableA(name, v, sizeof v) ? (UINT)strtoul(v, NULL, 10) : usual;
}
static void damaged(void) {
    const UINT n = asked("JPEG_ROUNDS", 2000);
    UINT seed = asked("JPEG_SEED", 1);
    for (int i = 0; i < 200; i++) loads_damaged(&seed, i);
    const SIZE_T heap = heap_used();
    const LONG gdi = objects();
    for (UINT i = 0; i < n; i++) loads_damaged(&seed, (int)i);
    printf("%u damaged files\n", n);
    // The heap may keep a little for later.
    expect("no memory is lost", heap_used() < heap + 65536);
    expect("no bitmap is lost", objects() <= gdi);
}

static LONG wrong;
static void loads_whole(int r) {
    IPicture *p;
    DIBSECTION d;
    if (r % 4 == 3) {
        UINT seed = (UINT)r;
        loads_damaged(&seed, r);
    } else if (loads(file_colour, sizeof file_colour, &p) || !section(p, &d) || pixels(&d, 13) != 0x877D8986)
        InterlockedIncrement(&wrong);
    else
        IPicture_Release(p);
}
static void at_once(void) {
    together(500, loads_whole, loads_whole, NULL, NULL);
    expect("two threads at once", wrong == 0);
}

#ifndef _WIN64
/// The sizes that the heap keeps lists for, smaller by its header: what was freed
/// is there for blocks of the same size alone.
static SIZE_T sizes[128];
static int sizes_n;
static void *taken[1 << 16], *pieces[COUNT(sizes)][4];
static size_t taken_n;
/// Take everything that the heap has.
static void fill_heap(void) {
    for (int i = sizes_n; i-- > 0;)
        while (taken_n < COUNT(taken) && (taken[taken_n] = HeapAlloc(GetProcessHeap(), 0, sizes[i]))) taken_n++;
}
/// All of the process' addresses are taken, and all of its heap but for a few
/// blocks of each size. Then those of one size are missing, one after the other,
/// or all from one size on: the file is refused or read, and nothing else.
static void short_of_memory(void) {
    int refused = 0, loaded = 0, others = 0;
    HGLOBAL h = GlobalAlloc(GMEM_MOVEABLE, sizeof file_progressive);
    IStream *s;
    LARGE_INTEGER zero = {{0}};
    memcpy(GlobalLock(h), file_progressive, sizeof file_progressive), GlobalUnlock(h);
    CreateStreamOnHGlobal(h, TRUE, &s);
    expect("loads", answers(file_progressive, sizeof file_progressive) == S_OK);
    for (int i = 2; i <= 64; i++) sizes[sizes_n++] = 16u * (SIZE_T)i - 16;
    for (SIZE_T k = 1024; k < 1u << 19; k *= 2)
        for (int i = 1; i <= 4; i++) sizes[sizes_n++] = k + k / 4 * (SIZE_T)i - 16;
    for (int i = 0; i < sizes_n; i++)
        for (size_t j = 0; j < COUNT(*pieces); j++) pieces[i][j] = HeapAlloc(GetProcessHeap(), 0, sizes[i]);
    // For the bitmap, which is no block of the heap.
    void *page = VirtualAlloc(NULL, 1u << 16, MEM_RESERVE, PAGE_NOACCESS);
    for (SIZE_T size = 1u << 30; size >= 1u << 12; size /= 2)
        while (VirtualAlloc(NULL, size, MEM_RESERVE, PAGE_NOACCESS)) {}
    fill_heap();
    for (int round = 0; round <= 2 * sizes_n; round++) {
        IPicture *p = NULL;
#define MISSING(i) (round < sizes_n ? (i) == round : (i) >= round - sizes_n)
        for (int i = 0; i < sizes_n; i++)
            for (size_t j = 0; j < COUNT(*pieces); j++)
                if (!MISSING(i)) HeapFree(GetProcessHeap(), 0, pieces[i][j]);
        VirtualFree(page, 0, MEM_RELEASE);
        IStream_Seek(s, zero, STREAM_SEEK_SET, NULL);
        const HRESULT hr = OleLoadPicture(s, 0, FALSE, &IID_IPicture, (void **)&p);
        if (hr == S_OK)
            loaded++, IPicture_Release(p);
        else if (hr == E_OUTOFMEMORY)
            refused++;
        else
            others++;
        page = VirtualAlloc(page, 1u << 16, MEM_RESERVE, PAGE_NOACCESS);
        for (int i = 0; i < sizes_n; i++)
            for (size_t j = 0; j < COUNT(*pieces); j++)
                if (!MISSING(i)) pieces[i][j] = HeapAlloc(GetProcessHeap(), 0, sizes[i]);
        fill_heap();
    }
    printf("%d times refused, %d times loaded, %d times another answer\n", refused, loaded, others);
    expect("refused without memory", refused > 0 && others == 0);
    expect("loaded with enough", loaded > 0);
}
#endif

// The last ones are more than Windows does in twenty seconds, and without memory it
// gives other errors (native run D25, 52299831369).
static const Part parts[] = {
    {"whole", whole, 0},     {"refused", refused, 0},
    {"damaged", damaged, 1}, {"at-once", at_once, 1},
#ifndef _WIN64
    {"short-of-memory", short_of_memory, 1},
#endif
};
int main(int argc, char **argv) {
    CoInitializeEx(NULL, COINIT_APARTMENTTHREADED);
    return run_parts(parts, COUNT(parts), argc, argv);
}
