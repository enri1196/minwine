// level: crt
// link: gdi32 user32
// cflags: -fms-extensions
//
// What gdi32.dll promises when another thread changes what a call reads or uses the same
// object, when a pointer is bad and when a procedure of the program leaves by an exception
// (D1468). Checked by the program itself (D49): each line is `label: ok` or `label: FAIL`,
// and the exit code says whether one failed. An argument chooses the checks whose labels
// have it.
//
// m11_gdi32_strict.c has the checks of what is minwine's own promise: Windows loses memory
// there or does something else.
#ifndef STRICT
#define STRICT 0
#endif
#include "m11_gdi32_ask.h"

static int fails;
static void check(const char *what, long long wrong) {
    if (wrong) printf("%s: FAIL (%lld)\n", what, wrong);
    else printf("%s: ok\n", what);
    fflush(stdout);
    fails += wrong != 0;
}

static const char *chosen = "";
#define WANTED(what) (strstr(what, chosen) != NULL)
#define OURS(what) (STRICT && WANTED(what))
#define SAME(what) (!STRICT && WANTED(what))
#define SHARED(what, call)                                                                                             \
    if (SAME(what)) check(what, call)
#define OWN(what, call)                                                                                                \
    if (OURS(what)) check(what, call)

static HDC memory;

// ------------------------------------------------------------- what is read changes

static volatile LONG stop;
static void (*change)(int);

static DWORD WINAPI changer(void *data) {
    (void)data;
    for (int i = 0; !stop; i++) {
        change(i & 1);
        for (volatile int wait = 0; wait < 20; wait++) {}
    }
    return 0;
}

/// Run `call` `times` times while `how` goes on changing what it reads: how often it was
/// wrong.
static int during(int (*call)(void), int times, void (*how)(int)) {
    int wrong = 0;
    change = how, stop = 0;
    HANDLE t = CreateThread(NULL, 0, changer, NULL, 0, NULL);
    DWORD until = GetTickCount() + 6000;
    for (int i = 0; i < times && GetTickCount() < until; i++) wrong += call();
    stop = 1;
    WaitForSingleObject(t, INFINITE);
    CloseHandle(t);
    return wrong;
}

static BITMAPINFO section = {.bmiHeader = {sizeof(BITMAPINFOHEADER), 1, 1, 1, 32, BI_RGB}};
static void taller(int odd) { *(volatile LONG *)&section.bmiHeader.biHeight = odd ? 4096 : 1; }

/// The bitmap is as large as its memory.
static int section_wrong(void) {
    void *bits = NULL;
    HBITMAP b = CreateDIBSection(NULL, &section, DIB_RGB_COLORS, &bits, NULL, 0);
    if (!b) return 0;
    DIBSECTION d;
    MEMORY_BASIC_INFORMATION m;
    GetObjectW(b, sizeof d, &d);
    int wrong = !VirtualQuery(bits, &m, sizeof m) || m.State != MEM_COMMIT ||
                m.RegionSize < (SIZE_T)d.dsBm.bmWidthBytes * d.dsBm.bmHeight;
    DeleteObject(b);
    return wrong;
}

static POINT corners[64];
static INT counts[2] = {4, 60};
static void other_counts(int odd) {
    *(volatile INT *)&counts[0] = odd ? 4 : 32;
    *(volatile INT *)&counts[1] = odd ? 60 : 32;
}

/// The counts of a recorded PolyPolygon are those of its points.
static int counts_wrong(void) {
    HDC dc = CreateEnhMetaFileW(NULL, NULL, NULL, NULL);
    for (int i = 0; i < 20; i++) PolyPolygon(dc, corners, counts, 2);
    HENHMETAFILE h = CloseEnhMetaFile(dc);
    if (!h) return 1;
    UINT n;
    BYTE *b = emf_bits(h, &n);
    int wrong = 0;
    for (UINT at = 0; at + 8 <= n;) {
        const EMRPOLYPOLYGON *r = (const void *)(b + at);
        if (r->emr.iType == EMR_POLYPOLYGON || r->emr.iType == EMR_POLYPOLYGON16) {
            DWORD sum = 0;
            for (DWORD i = 0; i < r->nPolys; i++) sum += r->aPolyCounts[i];
            wrong |= sum != r->cptl;
        }
        if (r->emr.nSize < 8) break;
        at += r->emr.nSize;
    }
    HeapFree(GetProcessHeap(), 0, b);
    DeleteEnhMetaFile(h);
    return wrong;
}

static TRIVERTEX vertices[2] = {{0, 0, 0, 0, 0, 0}, {50, 50, 0xFF00, 0, 0, 0}};
static GRADIENT_RECT mesh = {0, 1};
static void other_mesh(int odd) { *(volatile ULONG *)&mesh.LowerRight = odd ? 1 : 1000000; }

/// A recorded gradient names the vertices that it has.
static int mesh_wrong(void) {
    HDC dc = CreateEnhMetaFileW(NULL, NULL, NULL, NULL);
    for (int i = 0; i < 20; i++) GdiGradientFill(dc, vertices, 2, &mesh, 1, GRADIENT_FILL_RECT_H);
    HENHMETAFILE h = CloseEnhMetaFile(dc);
    if (!h) return 1;
    UINT n;
    BYTE *b = emf_bits(h, &n);
    int wrong = 0;
    for (UINT at = 0; at + 8 <= n;) {
        const EMRGRADIENTFILL *r = (const void *)(b + at);
        if (r->emr.iType == EMR_GRADIENTFILL) {
            const GRADIENT_RECT *m = (const void *)&r->Ver[r->nVer];
            wrong |= m->LowerRight >= r->nVer;
        }
        if (r->emr.nSize < 8) break;
        at += r->emr.nSize;
    }
    HeapFree(GetProcessHeap(), 0, b);
    DeleteEnhMetaFile(h);
    return wrong;
}

static BYTE *file;
static UINT file_size, second_record;
static void other_record(int odd) { *(volatile DWORD *)(file + second_record + 4) = odd ? 0x7FFFFFF0 : 0; }
static void whole_or_not(int odd) {
    static DWORD size;
    if (!size) size = *(DWORD *)(file + second_record + 4);
    *(volatile DWORD *)(file + second_record + 4) = odd ? size : 0x7FFFFFF0;
}

/// The records of a metafile that was taken follow each other.
static int taken_wrong(void) {
    HENHMETAFILE h = SetEnhMetaFileBits(file_size, file);
    if (!h) return 0;
    UINT n;
    int found;
    BYTE *b = emf_bits(h, &n);
    int wrong = !emf_count(b, n, EMR_LINETO, &found);
    HeapFree(GetProcessHeap(), 0, b);
    DeleteEnhMetaFile(h);
    return wrong;
}

static BYTE *old_file;
static UINT old_size;
static void other_old(int odd) { *(volatile DWORD *)(old_file + 18) = odd ? 5 : 0x7FFFFF0; }

/// The same of a Windows metafile: its first record behind the header has 5 words.
static int old_taken_wrong(void) {
    HMETAFILE h = SetMetaFileBitsEx(old_size, old_file);
    if (!h) return 0;
    BYTE b[4096];
    GetMetaFileBitsEx(h, sizeof b, b);
    int wrong = *(DWORD *)(b + 18) != 5;
    DeleteMetaFile(h);
    return wrong;
}

static HFONT fonts[2];
static void other_font(int odd) { SelectObject(memory, fonts[odd]); }

static BYTE metrics[2][4096];
static UINT metrics_size[2];

/// The metrics are those of one of the two fonts.
static int metrics_wrong(void) {
    static BYTE b[4096];
    UINT n = GetOutlineTextMetricsA(memory, sizeof b, (OUTLINETEXTMETRICA *)b);
    for (int i = 0; i < 2; i++)
        if (n == metrics_size[i] && !memcmp(b, metrics[i], n)) return 0;
    return 1;
}

static void drawn_metafiles(void) {
    HDC dc = CreateEnhMetaFileW(NULL, NULL, NULL, L"a program\0a picture\0");
    for (int i = 0; i < 40; i++) LineTo(dc, i, 2 * i);
    HENHMETAFILE h = CloseEnhMetaFile(dc);
    file = emf_bits(h, &file_size);
    second_record = ((ENHMETAHEADER *)file)->nSize;
    DeleteEnhMetaFile(h);

    dc = CreateMetaFileW(NULL);
    for (int i = 0; i < 40; i++) LineTo(dc, i, 2 * i);
    HMETAFILE w = CloseMetaFile(dc);
    old_size = GetMetaFileBitsEx(w, 0, NULL);
    old_file = HeapAlloc(GetProcessHeap(), 0, old_size);
    GetMetaFileBitsEx(w, old_size, old_file);
    DeleteMetaFile(w);
}

static void changing(void) {
    SHARED("a section whose header changes", during(section_wrong, 40000, taller));
    for (int i = 0; i < 64; i++) corners[i].x = i, corners[i].y = i * i % 50;
    SHARED("polygons whose counts change", during(counts_wrong, 20000, other_counts));
    SHARED("a gradient whose mesh changes", during(mesh_wrong, 2000, other_mesh));
    drawn_metafiles();
    SHARED("an enhanced metafile that changes", during(taken_wrong, 60000, whole_or_not));
    SHARED("a Windows metafile that changes", during(old_taken_wrong, 60000, other_old));
    LOGFONTW lf = {.lfHeight = -20, .lfCharSet = DEFAULT_CHARSET};
    lstrcpyW(lf.lfFaceName, L"Arial");
    fonts[0] = CreateFontIndirectW(&lf);
    lf.lfWeight = 700, lf.lfItalic = 1;
    lstrcpyW(lf.lfFaceName, L"Courier New");
    fonts[1] = CreateFontIndirectW(&lf);
    HGDIOBJ was = SelectObject(memory, fonts[0]);
    for (int i = 0; i < 2; i++) {
        SelectObject(memory, fonts[i]);
        metrics_size[i] = GetOutlineTextMetricsA(memory, sizeof metrics[i], (void *)metrics[i]);
    }
    OWN("metrics of a font that changes", during(metrics_wrong, 20000, other_font));
    SelectObject(memory, was);
}

// ---------------------------------------------------------- one object, two threads

static volatile LONG turn, done;
static void (*other)(void);

static DWORD WINAPI second(void *data) {
    (void)data;
    for (LONG at = 0;;) {
        while (turn == at) YieldProcessor();
        at = turn;
        if (at < 0) return 0;
        other();
        InterlockedIncrement(&done);
    }
}

/// `mine` here and `theirs` in another thread, at the same time.
static void both(void (*mine)(void), void (*theirs)(void)) {
    other = theirs, done = 0;
    InterlockedIncrement(&turn);
    mine();
    while (!done) YieldProcessor();
}

static HDC recording;
static volatile LONG refused;
static void lines(void) {
    for (int i = 0; i < 50; i++)
        if (!LineTo(recording, i, i)) InterlockedIncrement(&refused);
}

/// Every line of two threads on one metafile's DC is in the metafile.
static int lines_lost(void) {
    int wrong = 0;
    for (int i = 0; i < 200; i++) {
        recording = CreateEnhMetaFileW(NULL, NULL, NULL, NULL);
        both(lines, lines);
        wrong += closed_with(recording, EMR_LINETO) != 100;
    }
    return wrong;
}

static HBRUSH brush;
static void delete_brush(void) {
    for (volatile int i = 0; i < 300; i++) {}
    DeleteObject(brush);
}

/// A metafile hears of each of its objects that is deleted, also while it is drawn on.
static int deletes_lost(void) {
    int wrong = 0;
    for (int i = 0; i < 500; i++) {
        recording = CreateEnhMetaFileW(NULL, NULL, NULL, NULL);
        brush = CreateSolidBrush(i);
        SelectObject(recording, SelectObject(recording, brush));
        both(lines, delete_brush);
        wrong += closed_with(recording, EMR_DELETEOBJECT) != 1;
    }
    return wrong;
}

static HENHMETAFILE volatile shared;
static BYTE *large, *copied;
static UINT large_size;
static int torn;
static void look(void) {
    for (int i = 0; i < 4; i++) {
        UINT n = GetEnhMetaFileBits(shared, large_size, copied);
        int found;
        if (n && !emf_count(copied, n, EMR_LINETO, &found)) torn++;
    }
}
static void delete_and_fill(void) {
    static int waits;
    waits = (waits + 7) % 1000;
    for (volatile int i = 0; i < waits; i++) {}
    DeleteEnhMetaFile(shared);
    void *p = HeapAlloc(GetProcessHeap(), 0, large_size + 16);
    if (p) memset(p, 0xEE, large_size + 16);
    HeapFree(GetProcessHeap(), 0, p);
}

/// A metafile that another thread deletes is there to the end of the call, or not at all.
static int bits_torn(void) {
    int faults = 0;
    HDC dc = CreateEnhMetaFileW(NULL, NULL, NULL, NULL);
    for (int i = 0; i < 6000; i++) LineTo(dc, i & 1023, i & 511);
    HENHMETAFILE h = CloseEnhMetaFile(dc);
    large = emf_bits(h, &large_size);
    copied = HeapAlloc(GetProcessHeap(), 0, large_size);
    DeleteEnhMetaFile(h);
    torn = 0;
    for (int i = 0; i < 4000 && torn + faults < 20; i++) {
        shared = SetEnhMetaFileBits(large_size, large);
        GUARDED(both(look, delete_and_fill));
        if (fault) {
            faults++;
            while (!done) YieldProcessor();
        }
    }
    return torn + faults;
}

static void sharing(void) {
    HANDLE t = CreateThread(NULL, 0, second, NULL, 0, NULL);
    OWN("lines of two threads on a metafile", lines_lost());
    OWN("an object deleted while a metafile is drawn on", deletes_lost());
    OWN("a metafile deleted while it is read", bits_torn());
    turn = -1;
    WaitForSingleObject(t, INFINITE);
    CloseHandle(t);
}

// ---------------------------------------------------------------- bad pointers

static HENHMETAFILE emf;
static HMETAFILE wmf;
static HGLOBAL packed;
static BITMAPINFO small = {.bmiHeader = {sizeof(BITMAPINFOHEADER), 64, 64, 1, 32, BI_RGB}};

static void bad_section(void) { CreateDIBSection(NULL, &small, DIB_RGB_COLORS, BAD, NULL, 0); }
static void bad_bitmap(void) { CreateDIBitmap(memory, &small.bmiHeader, CBM_INIT, vertices, BAD, DIB_RGB_COLORS); }
static void bad_text(void) { TextOutA(memory, 0, 0, BAD, 1000); }
static void bad_ext_text(void) { ExtTextOutA(memory, 0, 0, 0, NULL, BAD, 1000, NULL); }
static void bad_extent(void) {
    SIZE s;
    GetTextExtentPoint32A(memory, BAD, 1000, &s);
}
static void bad_glyphs(void) {
    WORD out[1000];
    GetGlyphIndicesA(memory, BAD, 1000, out, 0);
}
static void bad_face(void) { GetTextFaceA(memory, 32, BAD); }
static void bad_metrics(void) { GetOutlineTextMetricsA(memory, 1000, BAD); }
static void bad_kerning(void) { GetKerningPairsA(memory, 1000, BAD); }
static void bad_placement(void) {
    GCP_RESULTSA r = {.lStructSize = sizeof r, .lpDx = BAD, .nGlyphs = 5};
    GetCharacterPlacementA(memory, "hello", 5, 0, &r, 0);
}
static void bad_old_bits(void) { GetWinMetaFileBits(emf, 100000, BAD, MM_ANISOTROPIC, memory); }
static void bad_about(void) { GetEnhMetaFileDescriptionA(emf, 100, BAD); }
static void bad_picture(void) { SetWinMetaFileBits(old_size, old_file, memory, BAD); }
static int CALLBACK shown(HDC dc, HANDLETABLE *t, const ENHMETARECORD *r, int n, LPARAM l) {
    (void)dc, (void)t, (void)r, (void)n;
    return l;
}
static void bad_rect(void) { EnumEnhMetaFile(memory, emf, shown, (void *)1, BAD); }
static void bad_new_about(void) { CreateEnhMetaFileW(NULL, NULL, NULL, BAD); }
static void bad_new_name(void) { CreateEnhMetaFileA(NULL, BAD, NULL, "a program\0a picture\0"); }
static void bad_profile_size(void) {
    char name[300];
    GetICMProfileA(memory, BAD, name);
}
static void bad_profile(void) {
    DWORD n = 300;
    GetICMProfileA(memory, &n, BAD);
}
static void bad_new_profile(void) { SetICMProfileW(memory, BAD); }
static void bad_font_file(void) { CreateScalableFontResourceA(0, "c:\\m11-none.fot", BAD, NULL); }
static void bad_driver(void) { CreateDCA("DISPLAY", BAD, NULL, NULL); }

/// What `call` leaves behind when it is caught 400 times.
static int left_by(void (*call)(void)) {
    for (int i = 0; i < 20; i++) GUARDED(run(call));
    SIZE_T had = used(), all = committed();
    DWORD has = objects(), open = handles();
    for (int i = 0; i < 400; i++) GUARDED(run(call));
    if (objects() > has + 40) return objects() - has;
    if (handles() > open + 40) return handles() - open;
    if (used() > had + 4000) return used() - had;
    return committed() > all + (1 << 20) ? committed() - all : 0;
}

static void bad_comment(HDC dc) { GdiComment(dc, 100, BAD); }
static void bad_corners(HDC dc) { PlgBlt(dc, BAD, memory, 0, 0, 5, 5, NULL, 0, 0); }
static void bad_mesh(HDC dc) { GdiGradientFill(dc, vertices, 2, BAD, 1, GRADIENT_FILL_RECT_H); }
static void bad_vertices(HDC dc) { GdiGradientFill(dc, BAD, 2, &mesh, 1, GRADIENT_FILL_RECT_H); }
static void bad_dibits(HDC dc) { SetDIBitsToDevice(dc, 0, 0, 5, 5, 0, 0, 0, 5, BAD, &small, DIB_RGB_COLORS); }
static void bad_stretch(HDC dc) { StretchDIBits(dc, 0, 0, 5, 5, 0, 0, 5, 5, BAD, &small, DIB_RGB_COLORS, SRCCOPY); }
static void bad_spacing(HDC dc) { ExtTextOutW(dc, 0, 0, 0, NULL, L"hello", 5, BAD); }
static void bad_box(HDC dc) { ExtTextOutW(dc, 0, 0, ETO_OPAQUE, BAD, L"hello", 5, NULL); }
static void bad_points(HDC dc) { Polyline(dc, BAD, 5); }
static void bad_words(HDC dc) { TextOutW(dc, 0, 0, BAD, 5); }

static void (*on_dc)(HDC);
static HDC on;
static void call_on(void) { on_dc(on); }

/// A metafile goes on after a call that was caught.
static int lost_after(void (*call)(HDC)) {
    on = CreateEnhMetaFileW(NULL, NULL, NULL, NULL);
    on_dc = call;
    LineTo(on, 1, 1);
    GUARDED(run(call_on));
    LineTo(on, 2, 2);
    int n = closed_with(on, EMR_LINETO);
    return n == 2 ? 0 : n == 0 ? 9 : n;
}
static void bad_escape(HDC dc) { Escape(dc, MFCOMMENT, 100, BAD, NULL); }
static int lost_after_escape(void) {
    on = CreateMetaFileW(NULL);
    on_dc = bad_escape;
    GUARDED(run(call_on));
    HMETAFILE h = CloseMetaFile(on);
    DeleteMetaFile(h);
    return !h;
}

// ------------------------------------------------ the kernel's side of a display adapter

typedef UINT(WINAPI *Thunk)(void *);
static Thunk close_adapter, create_device, destroy_device, escape;
static Thunk asked;
static void ask_bad(void) { asked(BAD); }
static DWORD WINAPI ask_none(void *data) {
    DWORD none[40] = {0};
    (void)data;
    GUARDED(run(ask_bad));
    return close_adapter(none);
}

/// A call with a bad pointer that is caught keeps no other from its turn.
static int stuck_after(Thunk f) {
    asked = f;
    HANDLE t = CreateThread(NULL, 0, ask_none, NULL, 0, NULL);
    int stuck = WaitForSingleObject(t, 2000) != WAIT_OBJECT_0;
    CloseHandle(t);
    return stuck;
}

// ------------------------------------------------------- procedures that leave

static int CALLBACK font_leaves(const LOGFONTW *f, const TEXTMETRICW *t, DWORD k, LPARAM l) {
    (void)f, (void)t, (void)k, (void)l;
    RaiseException(0xE0001468, 0, 0, NULL);
    return 1;
}
static void leave_fonts(void) {
    LOGFONTW lf = {.lfCharSet = DEFAULT_CHARSET};
    EnumFontFamiliesExW(memory, &lf, font_leaves, 0, 0);
}
static int CALLBACK record_leaves(HDC dc, HANDLETABLE *t, const ENHMETARECORD *r, int n, LPARAM l) {
    (void)dc, (void)t, (void)n, (void)l;
    if (r->iType == EMR_LINETO) RaiseException(0xE0001468, 0, 0, NULL);
    return 1;
}
static RECT box = {0, 0, 50, 50};
static void leave_records(void) { EnumEnhMetaFile(memory, emf, record_leaves, NULL, &box); }
static int CALLBACK old_record_leaves(HDC dc, HANDLETABLE *t, METARECORD *r, int n, LPARAM l) {
    (void)dc, (void)t, (void)r, (void)n, (void)l;
    RaiseException(0xE0001468, 0, 0, NULL);
    return 1;
}
static void leave_old_records(void) { EnumMetaFile(memory, wmf, old_record_leaves, 0); }
static int CALLBACK profile_leaves(LPWSTR name, LPARAM l) {
    (void)name, (void)l;
    RaiseException(0xE0001468, 0, 0, NULL);
    return 1;
}
static void leave_profiles(void) { EnumICMProfilesW(memory, profile_leaves, 0); }

/// The state that an enumeration saves is given back.
static int saved_after(void (*call)(void)) {
    HDC dc = CreateCompatibleDC(NULL), was = memory;
    memory = dc;
    GUARDED(run(call));
    memory = was;
    int level = SaveDC(dc);
    DeleteDC(dc);
    return level - 1;
}

static void faulting(void) {
    emf = SetEnhMetaFileBits(file_size, file);
    wmf = SetMetaFileBitsEx(old_size, old_file);
    OWN("a section without a place for its bits", left_by(bad_section));
    OWN("a bitmap of a bad BITMAPINFO", left_by(bad_bitmap));
    OWN("bad text", left_by(bad_text));
    OWN("bad text with options", left_by(bad_ext_text));
    OWN("the extent of bad text", left_by(bad_extent));
    OWN("the glyphs of bad text", left_by(bad_glyphs));
    OWN("a bad place for a face", left_by(bad_face));
    OWN("a bad place for metrics", left_by(bad_metrics));
    OWN("a bad place for kerning pairs", left_by(bad_kerning));
    OWN("a bad place for a placement", left_by(bad_placement));
    OWN("a bad place for the old format", left_by(bad_old_bits));
    OWN("a bad place for a description", left_by(bad_about));
    OWN("a bad METAFILEPICT", left_by(bad_picture));
    OWN("records in a bad rectangle", left_by(bad_rect));
    OWN("a metafile of a bad description", left_by(bad_new_about));
    OWN("a metafile of a bad name", left_by(bad_new_name));
    OWN("a bad size of a profile", left_by(bad_profile_size));
    OWN("a bad place for a profile", left_by(bad_profile));
    OWN("a bad profile", left_by(bad_new_profile));
    OWN("a bad font file", left_by(bad_font_file));
    OWN("a bad device", left_by(bad_driver));

    OWN("recording after a bad comment", lost_after(bad_comment));
    OWN("recording after bad corners", lost_after(bad_corners));
    OWN("recording after a bad mesh", lost_after(bad_mesh));
    OWN("recording after bad vertices", lost_after(bad_vertices));
    OWN("recording after bad scans", lost_after(bad_dibits));
    OWN("recording after bad stretched scans", lost_after(bad_stretch));
    OWN("recording after bad spacing", lost_after(bad_spacing));
    OWN("recording after a bad box", lost_after(bad_box));
    OWN("recording after bad points", lost_after(bad_points));
    OWN("recording after bad words", lost_after(bad_words));
    OWN("recording after a bad escape", lost_after_escape());

    OWN("fonts whose procedure leaves", left_by(leave_fonts));
    OWN("records whose procedure leaves", left_by(leave_records));
    OWN("old records whose procedure leaves", left_by(leave_old_records));
    OWN("profiles whose procedure leaves", left_by(leave_profiles));
    OWN("the state after records", saved_after(leave_records));
    OWN("the state after old records", saved_after(leave_old_records));

    HMODULE gdi = GetModuleHandleW(L"gdi32.dll");
    close_adapter = (Thunk)(void *)GetProcAddress(gdi, "D3DKMTCloseAdapter");
    create_device = (Thunk)(void *)GetProcAddress(gdi, "D3DKMTCreateDevice");
    destroy_device = (Thunk)(void *)GetProcAddress(gdi, "D3DKMTDestroyDevice");
    escape = (Thunk)(void *)GetProcAddress(gdi, "D3DKMTEscape");
    SHARED("closing no adapter", stuck_after(close_adapter));
    SHARED("a device of nothing", stuck_after(create_device));
    SHARED("destroying no device", stuck_after(destroy_device));
    SHARED("an escape of nothing", stuck_after(escape));
}

// ------------------------------------------------------------------- what Windows does

/// A metafile that was given no frame has one that ends at its last pixel (run C50): in a
/// rectangle of 40 pixels it draws on the 41st, too.
static int frame_wrong(void) {
    HDC e = CreateEnhMetaFileW(NULL, NULL, NULL, NULL);
    PatBlt(e, 0, 0, 40, 40, BLACKNESS);
    HENHMETAFILE h = CloseEnhMetaFile(e);
    RECT to = {10, 10, 50, 50};
    PatBlt(memory, 0, 0, 100, 100, WHITENESS);
    int wrong = !PlayEnhMetaFile(memory, h, &to);
    for (int i = 0; i < 100; i++) {
        COLORREF in = i >= 10 && i <= 50 ? 0 : 0xFFFFFF;
        wrong += GetPixel(memory, i, 30) != in, wrong += GetPixel(memory, 30, i) != in;
    }
    DeleteEnhMetaFile(h);
    return wrong;
}

/// A palette stays while a DC has it (run C50).
static int palette_wrong(void) {
    LOGPALETTE l = {0x300, 1, {{1, 2, 3, 0}}};
    HPALETTE p = CreatePalette(&l), was = SelectPalette(memory, p, FALSE);
    PALETTEENTRY e;
    int wrong = DeleteObject(p) || GetPaletteEntries(p, 0, 1, &e) != 1 || e.peGreen != 2;
    SelectPalette(memory, was, FALSE);
    return wrong || !DeleteObject(p);
}

/// The DC of a Windows metafile stays while the metafile is made, that of an enhanced one
/// goes with it (run C50).
static int deleted_wrong(void) {
    HDC w = CreateMetaFileW(NULL), e = CreateEnhMetaFileW(NULL, NULL, NULL, NULL);
    int wrong = DeleteDC(w) || !DeleteDC(e);
    HMETAFILE h = CloseMetaFile(w);
    wrong |= !h || CloseEnhMetaFile(e) != NULL;
    DeleteMetaFile(h);
    return wrong;
}

/// `call` answers `value` and has the last error `e`, where 0 is that it is left alone.
#define SAYS(call, value, e) \
    (SetLastError(77), (LONG_PTR)(call) != (LONG_PTR)(value) || GetLastError() != ((e) ? (e) : 77))

/// A metafile of nothing, one with bytes behind it that are not there, and texts and calls
/// for what a memory DC has not (run C51).
static int answers_wrong(void) {
    SIZE s;
    RECT to = {10, 10, 50, 50};
    int wrong = 0;
    HENHMETAFILE h = CloseEnhMetaFile(CreateEnhMetaFileW(NULL, NULL, NULL, NULL));
    ENHMETAHEADER head;
    GetEnhMetaFileHeader(h, sizeof head, &head);
    wrong += head.rclFrame.right >= 0 || head.rclFrame.bottom >= 0;
    wrong += SAYS(PlayEnhMetaFile(memory, h, &to), 0, ERROR_INVALID_DATA);
    wrong += SAYS(GetWinMetaFileBits(h, 0, NULL, MM_ANISOTROPIC, memory), 0, 0);
    char *pages = VirtualAlloc(NULL, 8192, MEM_RESERVE, PAGE_NOACCESS);
    VirtualAlloc(pages, 4096, MEM_COMMIT, PAGE_READWRITE);
    UINT n = GetEnhMetaFileBits(h, 0, NULL);
    BYTE *b = (BYTE *)pages + 4096 - n;
    GetEnhMetaFileBits(h, n, b);
    HENHMETAFILE other = SetEnhMetaFileBits(n + 4, b);
    wrong += GetEnhMetaFileBits(other, 0, NULL) != n;
    DeleteEnhMetaFile(other), DeleteEnhMetaFile(h), VirtualFree(pages, 0, MEM_RELEASE);
    wrong += SAYS(GetTextExtentPoint32A(memory, "hello", -1, &s), 0, ERROR_INVALID_PARAMETER);
    wrong += SAYS(TextOutW(memory, 0, 0, NULL, 5), 0, ERROR_INVALID_PARAMETER);
    wrong += SAYS(TextOutA(memory, 0, 0, NULL, 5), 0, ERROR_INVALID_PARAMETER);
    wrong += SAYS((int)GetGlyphIndicesA(memory, "hello", -1, NULL, 0), -1, ERROR_INVALID_PARAMETER);
    wrong += SAYS((int)GetGlyphIndicesW(memory, L"hello", 5, NULL, 0), -1, 0);
    wrong += SAYS(TranslateCharsetInfo(NULL, NULL, TCI_SRCCHARSET), 0, 0);
    wrong += SAYS(ColorMatchToTarget(memory, memory, CS_ENABLE), 0, ERROR_ICM_NOT_ENABLED);
    wrong += SAYS(StartDocW(memory, NULL), -1, 0);
    wrong += SAYS(ResetDCW(memory, NULL), 0, 0);
    return wrong;
}

static HANDLE mapping;
static DWORD WINAPI views(void *data) {
    (void)data;
    BITMAPINFO i = {.bmiHeader = {sizeof(BITMAPINFOHEADER), 64, 64, 1, 32, BI_RGB}};
    for (int n = 0; n < 3000; n++) {
        DWORD *bits;
        HBITMAP b = CreateDIBSection(NULL, &i, DIB_RGB_COLORS, (void **)&bits, mapping, 0);
        if (!b) return 1;
        bits[64 * 64 - 1] = n;
        DeleteObject(b);
    }
    return 0;
}

/// Two threads with bitmaps in a file mapping: none is without its memory, and every view
/// goes with its bitmap.
static int views_wrong(void) {
    mapping = CreateFileMappingW(INVALID_HANDLE_VALUE, NULL, PAGE_READWRITE, 0, 1 << 16, NULL);
    HANDLE t[2] = {CreateThread(NULL, 0, views, NULL, 0, NULL), CreateThread(NULL, 0, views, NULL, 0, NULL)};
    WaitForMultipleObjects(2, t, TRUE, INFINITE);
    int wrong = 0;
    for (int i = 0; i < 2; i++) {
        DWORD code = 1;
        GetExitCodeThread(t[i], &code);
        wrong += code != 0;
    }
    MEMORY_BASIC_INFORMATION m;
    for (char *at = NULL; VirtualQuery(at, &m, sizeof m) == sizeof m && (char *)m.BaseAddress + m.RegionSize > at;
         at = (char *)m.BaseAddress + m.RegionSize)
        wrong += m.Type == MEM_MAPPED && m.RegionSize == 1 << 16 && m.Protect == PAGE_READWRITE;
    return wrong;
}

int main(int argc, char **argv) {
    if (argc > 1) chosen = argv[1];
    (void)other_record, (void)packed;
    memory = CreateCompatibleDC(NULL);
    SelectObject(memory, CreateCompatibleBitmap(memory, 100, 100));
    SelectObject(memory, CreateFontW(-20, 0, 0, 0, 400, 0, 0, 0, DEFAULT_CHARSET, 0, 0, 0, 0, L"Arial"));
    SHARED("a metafile without a frame", frame_wrong());
    SHARED("a palette that a dc has", palette_wrong());
    SHARED("the dc of an open metafile deleted", deleted_wrong());
    SHARED("nothing, too little and no printer", answers_wrong());
    SHARED("bitmaps of two threads in a mapping", views_wrong());
    changing();
    sharing();
    faulting();
    printf("%s\n", fails ? "failed" : "all ok");
    fflush(stdout);
    TerminateProcess(GetCurrentProcess(), fails != 0);
    return 0;
}
