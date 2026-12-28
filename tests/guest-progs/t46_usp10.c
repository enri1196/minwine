// level: crt
// link: usp10 gdi32 user32
//
// M9 Task 46 follow-up (D752): usp10.dll's seven Uniscribe functions, driven
// as OpenTTD 15.3's Uniscribe layouter drives them (src/os/windows/
// string_uniscribe.cpp): itemize with a zeroed SCRIPT_CONTROL and the
// paragraph's SCRIPT_STATE, growing the item buffer on E_OUTOFMEMORY; shape
// and place each item with a NULL DC first (E_PENDING), then a memory DC with
// the font selected, retrying with SCRIPT_UNDEFINED on
// USP_E_SCRIPT_NOT_IN_FONT and with a larger glyph buffer on E_OUTOFMEMORY;
// lay out the line's levels; split advances to characters; find breaks;
// free the cache.
//
// The font is the case's own (tools/gdi/make_test_fonts.py --shape): at a
// 16-pixel em, 64 font units are one pixel, so every advance is exact. Its
// glyphs: 0 .notdef, 1 space, 2 a, 3 e, 4 f, 5 i, 6 f_i (the "fi"
// ligature), 7 x, 8 one, 9 two, 10 the combining acute (a GDEF mark with a
// mark anchor), 11 alef, 12 bet, 13 gimel; a kerning pair "ae" -1 pixel.
// No other font decides a result.
//
// Self-checking (D49): "FAIL <what>" for each difference and the failure
// count as the exit code. Many rules are minwine's reading (D752's
// "inferred"); values whose Windows form is uncertain (eScript numbers,
// GOFFSET signs, ABC) are printed as "observe" lines besides the check of
// minwine's rule. No native run has been made, so there are no goldens.
#include <stdio.h>
#include <string.h>
#include <windows.h>
#include <usp10.h>

static int fails;

static void expect(const char *what, long long got, long long want) {
    if (got != want) {
        printf("FAIL %s got %lld (0x%llx) want %lld (0x%llx)\n", what, got, (unsigned long long)got, want,
               (unsigned long long)want);
        fails++;
    }
}

static void check(const char *what, int ok) {
    if (!ok) {
        printf("FAIL %s\n", what);
        fails++;
    }
}

static void expect_ints(const char *what, const int *got, const int *want, int n) {
    for (int i = 0; i < n; i++) {
        if (got[i] != want[i]) {
            printf("FAIL %s[%d] got %d want %d\n", what, i, got[i], want[i]);
            fails++;
        }
    }
}

static void expect_words(const char *what, const WORD *got, const WORD *want, int n) {
    for (int i = 0; i < n; i++) {
        if (got[i] != want[i]) {
            printf("FAIL %s[%d] got %u want %u\n", what, i, got[i], want[i]);
            fails++;
        }
    }
}

static HDC dc;
static HFONT font16, font32;

// OpenTTD's UniscribeItemizeString: the items, terminal one included; the
// count without it in *count.
static SCRIPT_ITEM items[64];
static int itemize(const WCHAR *text, int rtl, int *count) {
    SCRIPT_CONTROL control;
    SCRIPT_STATE state;
    memset(&control, 0, sizeof control);
    memset(&state, 0, sizeof state);
    state.uBidiLevel = rtl ? 1 : 0;
    // Two items at first (cMaxItems 2, the least allowed), so the grow
    // loop runs.
    int size = 3;
    for (;;) {
        int generated = 0;
        HRESULT hr = ScriptItemize(text, (int)wcslen(text), size - 1, &control, &state, items, &generated);
        if (SUCCEEDED(hr)) {
            *count = generated;
            return hr;
        }
        if (hr != E_OUTOFMEMORY || size >= 32) return hr;
        size *= 2;
    }
}

// One shaped and placed run, as OpenTTD's UniscribeShapeRun keeps it.
typedef struct {
    SCRIPT_ANALYSIS sa;
    WORD glyphs[64];
    WORD clusters[64];
    SCRIPT_VISATTR va[64];
    int advances[64];
    GOFFSET offsets[64];
    ABC abc;
    int nglyphs;
    int pendings, undefined_retries, grows;
} Run;

// OpenTTD's loop: a NULL DC until E_PENDING, SCRIPT_UNDEFINED after
// USP_E_SCRIPT_NOT_IN_FONT, the glyph buffer doubled after E_OUTOFMEMORY
// (starting at `start` glyphs).
static HRESULT shape_run(SCRIPT_CACHE *sc, const WCHAR *text, int len, Run *r, int start) {
    HDC temp = NULL;
    int size = start;
    for (;;) {
        int used = 0;
        HRESULT hr = ScriptShape(temp, sc, text, len, size, &r->sa, r->glyphs, r->clusters, r->va, &used);
        if (SUCCEEDED(hr)) {
            r->nglyphs = used;
            hr = ScriptPlace(temp, sc, r->glyphs, used, r->va, &r->sa, r->advances, r->offsets, &r->abc);
            if (SUCCEEDED(hr)) return hr;
        }
        if (hr == E_OUTOFMEMORY && size < 64) {
            size *= 2;
            r->grows++;
        } else if (hr == E_PENDING && temp == NULL) {
            temp = dc;
            r->pendings++;
        } else if (hr == USP_E_SCRIPT_NOT_IN_FONT && r->sa.eScript != SCRIPT_UNDEFINED) {
            r->sa.eScript = SCRIPT_UNDEFINED;
            r->undefined_retries++;
        } else {
            return hr;
        }
    }
}

static void test_itemize(void) {
    int n = 0;
    // Latin alone: one item, level 0, and the terminal item.
    expect("itemize latin", itemize(L"Hello world", 0, &n), S_OK);
    expect("latin items", n, 1);
    expect("latin terminal", items[1].iCharPos, 11);
    expect("latin rtl", items[0].a.fRTL, 0);
    expect("latin level", items[0].a.s.uBidiLevel, 0);
    check("latin script defined", items[0].a.eScript != SCRIPT_UNDEFINED);
    WORD latin = items[0].a.eScript;
    printf("observe eScript latin %u\n", latin);

    // Latin and Hebrew in an LTR paragraph: the Hebrew at level 1 between
    // two level-0 Latin items with the same eScript (the grow loop runs:
    // three items do not fit in one).
    expect("itemize mixed", itemize(L"ab \x05D0\x05D1 cd", 0, &n), S_OK);
    expect("mixed items", n, 3);
    int pos[] = {0, 3, 5, 8};
    for (int i = 0; i <= 3; i++) expect("mixed pos", items[i].iCharPos, pos[i]);
    expect("mixed levels", items[0].a.s.uBidiLevel * 100 + items[1].a.s.uBidiLevel * 10 + items[2].a.s.uBidiLevel, 10);
    expect("mixed rtl", items[0].a.fRTL * 100 + items[1].a.fRTL * 10 + items[2].a.fRTL, 10);
    expect("mixed layout rtl", items[1].a.fLayoutRTL, 1);
    expect("mixed latin scripts", items[0].a.eScript, latin);
    expect("mixed latin scripts 2", items[2].a.eScript, latin);
    check("hebrew script differs", items[1].a.eScript != latin && items[1].a.eScript != SCRIPT_UNDEFINED);
    printf("observe eScript hebrew %u\n", items[1].a.eScript);
    SCRIPT_ITEM zero;
    memset(&zero, 0, sizeof zero);
    check("terminal analysis zero", memcmp(&items[3].a, &zero.a, sizeof zero.a) == 0);

    // An RTL paragraph of Arabic: one item at level 1.
    expect("itemize arabic", itemize(L"\x0627\x0644\x0628", 1, &n), S_OK);
    expect("arabic items", n, 1);
    expect("arabic rtl", items[0].a.fRTL, 1);
    expect("arabic level", items[0].a.s.uBidiLevel, 1);
    printf("observe eScript arabic %u\n", items[0].a.eScript);

    // Digits inside Hebrew (UAX #9 I2: level 2): an item of their own, read
    // left to right inside the right-to-left sequence.
    expect("itemize number", itemize(L"\x05D0 123 \x05D1", 0, &n), S_OK);
    expect("number items", n, 3);
    expect("number pos", items[1].iCharPos * 10 + items[2].iCharPos, 25);
    expect("number levels", items[0].a.s.uBidiLevel * 100 + items[1].a.s.uBidiLevel * 10 + items[2].a.s.uBidiLevel,
           121);
    expect("number rtl", items[1].a.fRTL, 0);
    expect("number layout rtl", items[1].a.fLayoutRTL, 1);
    printf("observe number item script %u\n", items[1].a.eScript);

    // Digits among Latin letters at one level stay in their item.
    expect("itemize digits latin", itemize(L"ab12cd", 0, &n), S_OK);
    printf("observe digits-in-latin items %d\n", n);
    expect("digits latin items (inferred)", n, 1);

    // Control characters are items of their own.
    expect("itemize tab", itemize(L"ab\tcd", 0, &n), S_OK);
    expect("tab items", n, 3);
    expect("tab pos", items[1].iCharPos * 10 + items[2].iCharPos, 23);
    check("tab script differs", items[1].a.eScript != items[0].a.eScript);
    expect("itemize crlf", itemize(L"a\r\nb", 0, &n), S_OK);
    expect("crlf items", n, 3);
    expect("crlf pos", items[1].iCharPos * 10 + items[2].iCharPos, 13);

    // Errors (doc): NULL text or items, no characters, fewer than 2 items;
    // E_OUTOFMEMORY when the items do not fit, with the count untouched.
    SCRIPT_ITEM few[4];
    int got = 77;
    expect("itemize null text", ScriptItemize(NULL, 3, 3, NULL, NULL, few, &got), E_INVALIDARG);
    expect("itemize null items", ScriptItemize(L"abc", 3, 3, NULL, NULL, NULL, &got), E_INVALIDARG);
    expect("itemize zero length", ScriptItemize(L"abc", 0, 3, NULL, NULL, few, &got), E_INVALIDARG);
    expect("itemize one item", ScriptItemize(L"abc", 3, 1, NULL, NULL, few, &got), E_INVALIDARG);
    expect("itemize too many", ScriptItemize(L"ab\x05D0\x05D1 cd", 7, 2, NULL, NULL, few, &got), E_OUTOFMEMORY);
    expect("itemize too many count", got, 77);
    // Without psControl and psState: by character code (Hebrew at level 1).
    expect("itemize by code", ScriptItemize(L"ab\x05D0", 3, 3, NULL, NULL, few, &got), S_OK);
    expect("by code items", got, 2);
    expect("by code levels", few[0].a.s.uBidiLevel * 10 + few[1].a.s.uBidiLevel, 1);
    // pcItems may be NULL (inferred).
    expect("itemize null count", ScriptItemize(L"abc", 3, 3, NULL, NULL, few, NULL), S_OK);
}

static void test_shape_place(void) {
    SCRIPT_CACHE sc = NULL;
    int n = 0;
    Run r;

    // "fia": E_PENDING once, then the ligature and a: two glyphs, the "fi"
    // characters one cluster; the glyph buffer grown from 1.
    expect("itemize fia", itemize(L"fia", 0, &n), S_OK);
    memset(&r, 0, sizeof r);
    r.sa = items[0].a;
    expect("shape fia", shape_run(&sc, L"fia", 3, &r, 1), S_OK);
    expect("fia pendings", r.pendings, 1);
    check("fia grew", r.grows >= 1);
    check("cache made", sc != NULL);
    expect("fia glyphs", r.nglyphs, 2);
    WORD fia_glyphs[] = {6, 2}, fia_clusters[] = {0, 0, 1};
    expect_words("fia glyph", r.glyphs, fia_glyphs, 2);
    expect_words("fia cluster", r.clusters, fia_clusters, 3);
    expect("fia starts", r.va[0].fClusterStart * 10 + r.va[1].fClusterStart, 11);
    expect("fia diacritic", r.va[0].fDiacritic + r.va[1].fDiacritic, 0);
    int fia_adv[] = {9, 8};
    expect_ints("fia advance", r.advances, fia_adv, 2);
    expect("fia offsets", r.offsets[0].du | r.offsets[0].dv | r.offsets[1].du | r.offsets[1].dv, 0);
    expect("fia abc sum", r.abc.abcA + (int)r.abc.abcB + r.abc.abcC, 17);
    printf("observe abc fia %d %u %d\n", r.abc.abcA, r.abc.abcB, r.abc.abcC);
    expect("fia abc (inferred)", r.abc.abcA * 10000 + r.abc.abcB * 100 + r.abc.abcC, 11501);

    // Logical widths: the ligature's 9 pixels split 5 + 4 (doc: evenly).
    int dx[8];
    ScriptGetLogicalWidths(&r.sa, 3, r.nglyphs, r.advances, r.clusters, r.va, dx);
    int fia_dx[] = {5, 4, 8};
    expect_ints("fia logical widths", dx, fia_dx, 3);

    // The cache wins over the DC (inferred): 32-pixel font selected, the
    // 16-pixel cache's advances.
    HGDIOBJ old = SelectObject(dc, font32);
    Run k;
    memset(&k, 0, sizeof k);
    k.sa = items[0].a;
    expect("shape ae with cache", shape_run(&sc, L"ae", 2, &k, 8), S_OK);
    expect("ae pendings", k.pendings, 0);
    // Kerning: a's 8 less 1.
    int ae_adv[] = {7, 8};
    expect_ints("ae advance (kerned, cache font)", k.advances, ae_adv, 2);
    SelectObject(dc, old);

    // A combining mark: in its base's cluster, a diacritic of zero advance,
    // moved 2 pixels left and 1 up by the mark anchor.
    Run m;
    memset(&m, 0, sizeof m);
    expect("itemize mark", itemize(L"e\x0301", 0, &n), S_OK);
    expect("mark items", n, 1);
    m.sa = items[0].a;
    expect("shape mark", shape_run(&sc, L"e\x0301", 2, &m, 8), S_OK);
    WORD mark_glyphs[] = {3, 10}, mark_clusters[] = {0, 0};
    expect_words("mark glyph", m.glyphs, mark_glyphs, 2);
    expect_words("mark cluster", m.clusters, mark_clusters, 2);
    expect("mark starts", m.va[0].fClusterStart * 10 + m.va[1].fClusterStart, 10);
    expect("mark diacritic", m.va[1].fDiacritic, 1);
    int mark_adv[] = {8, 0};
    expect_ints("mark advance", m.advances, mark_adv, 2);
    printf("observe goffset mark du %d dv %d\n", (int)m.offsets[1].du, (int)m.offsets[1].dv);
    expect("mark offset size", (m.offsets[1].du < 0 ? -m.offsets[1].du : m.offsets[1].du) * 10 +
                                   (m.offsets[1].dv < 0 ? -m.offsets[1].dv : m.offsets[1].dv),
           21);
    expect("mark offset signs (inferred: du in reading order, dv up)", m.offsets[1].du * 10 + m.offsets[1].dv, -19);
    ScriptGetLogicalWidths(&m.sa, 2, 2, m.advances, m.clusters, m.va, dx);
    expect("mark logical widths", dx[0] * 10 + dx[1], 44);

    // A Hebrew item: glyphs in visual order (gimel bet alef), clusters
    // counting down; logical widths back in logical order.
    Run h;
    memset(&h, 0, sizeof h);
    expect("itemize hebrew", itemize(L"\x05D0\x05D1\x05D2", 1, &n), S_OK);
    h.sa = items[0].a;
    expect("shape hebrew", shape_run(&sc, L"\x05D0\x05D1\x05D2", 3, &h, 8), S_OK);
    WORD heb_glyphs[] = {13, 12, 11}, heb_clusters[] = {2, 1, 0};
    expect_words("hebrew glyph", h.glyphs, heb_glyphs, 3);
    expect_words("hebrew cluster", h.clusters, heb_clusters, 3);
    int heb_adv[] = {6, 11, 8};
    expect_ints("hebrew advance", h.advances, heb_adv, 3);
    expect("hebrew abc sum", h.abc.abcA + (int)h.abc.abcB + h.abc.abcC, 25);
    printf("observe abc hebrew %d %u %d\n", h.abc.abcA, h.abc.abcB, h.abc.abcC);
    ScriptGetLogicalWidths(&h.sa, 3, 3, h.advances, h.clusters, h.va, dx);
    int heb_dx[] = {8, 11, 6};
    expect_ints("hebrew logical widths", dx, heb_dx, 3);

    // Arabic, which the font lacks: USP_E_SCRIPT_NOT_IN_FONT, then
    // SCRIPT_UNDEFINED's cmap glyphs: .notdef, 8 pixels.
    Run a;
    memset(&a, 0, sizeof a);
    expect("itemize arabic", itemize(L"\x0627\x0644", 1, &n), S_OK);
    a.sa = items[0].a;
    expect("shape arabic", shape_run(&sc, L"\x0627\x0644", 2, &a, 8), S_OK);
    expect("arabic undefined retries", a.undefined_retries, 1);
    expect("arabic glyphs", a.nglyphs, 2);
    expect("arabic missing glyphs", a.glyphs[0] * 10 + a.glyphs[1], 0);
    expect("arabic advances", a.advances[0] * 10 + a.advances[1], 88);

    // fNoGlyphIndex on input: the characters themselves.
    Run g;
    memset(&g, 0, sizeof g);
    g.sa = items[0].a;
    itemize(L"ax", 0, &n);
    g.sa = items[0].a;
    g.sa.fNoGlyphIndex = 1;
    expect("shape no glyph index", shape_run(&sc, L"ax", 2, &g, 8), S_OK);
    expect("no glyph index glyphs", g.glyphs[0] * 1000 + g.glyphs[1], 'a' * 1000 + 'x');
    expect("no glyph index advances", g.advances[0] * 100 + g.advances[1], 810);

    // Errors.
    WORD gl[8], cl[8];
    SCRIPT_VISATTR va[8];
    int used = 0, adv[8];
    SCRIPT_ANALYSIS sa = r.sa;
    SCRIPT_CACHE none = NULL;
    expect("shape null cache", ScriptShape(dc, NULL, L"ab", 2, 8, &sa, gl, cl, va, &used), E_INVALIDARG);
    expect("shape no chars", ScriptShape(dc, &sc, L"ab", 0, 8, &sa, gl, cl, va, &used), E_INVALIDARG);
    expect("shape null analysis", ScriptShape(dc, &sc, L"ab", 2, 8, NULL, gl, cl, va, &used), E_INVALIDARG);
    expect("shape pending", ScriptShape(NULL, &none, L"ab", 2, 8, &sa, gl, cl, va, &used), E_PENDING);
    check("pending makes no cache", none == NULL);
    used = 77;
    expect("shape too few glyphs", ScriptShape(dc, &sc, L"abe", 3, 2, &sa, gl, cl, va, &used), E_OUTOFMEMORY);
    expect("too few glyphs count", used, 77);
    expect("place pending", ScriptPlace(NULL, &none, r.glyphs, 2, r.va, &sa, adv, NULL, NULL), E_PENDING);
    expect("place null advances", ScriptPlace(dc, &sc, r.glyphs, 2, r.va, &sa, NULL, NULL, NULL), E_INVALIDARG);
    expect("place no glyphs", ScriptPlace(dc, &sc, r.glyphs, 0, r.va, &sa, adv, NULL, NULL), E_INVALIDARG);
    // pGoffset (doc) and pABC (inferred) are optional.
    expect("place no offsets", ScriptPlace(NULL, &sc, r.glyphs, 2, r.va, &sa, adv, NULL, NULL), S_OK);
    expect("place no offsets advances", adv[0] * 10 + adv[1], 98);
    // A DC's cache made by ScriptPlace, then freed.
    expect("place makes cache", ScriptPlace(dc, &none, r.glyphs, 2, r.va, &sa, adv, NULL, NULL), S_OK);
    check("place cache", none != NULL);
    expect("free place cache", ScriptFreeCache(&none), S_OK);

    // ScriptFreeCache: always NULL afterwards; a NULL cache is S_OK.
    expect("free cache", ScriptFreeCache(&sc), S_OK);
    check("cache cleared", sc == NULL);
    expect("free null cache", ScriptFreeCache(&sc), S_OK);
    expect("free null pointer", ScriptFreeCache(NULL), S_OK); // Native run D39 (D1506).
}

static void test_layout(void) {
    // UAX #9 L2 over the runs' levels (OpenTTD passes NULL for the
    // logical-to-visual map).
    BYTE levels[] = {0, 1, 1, 0, 2};
    int v2l[5], l2v[5];
    expect("layout", ScriptLayout(5, levels, v2l, l2v), S_OK);
    int want[] = {0, 2, 1, 3, 4};
    expect_ints("visual to logical", v2l, want, 5);
    expect_ints("logical to visual", l2v, want, 5);
    BYTE rtl[] = {1, 2, 1};
    expect("layout rtl", ScriptLayout(3, rtl, v2l, NULL), S_OK);
    int want_rtl[] = {2, 1, 0};
    expect_ints("rtl visual to logical", v2l, want_rtl, 3);
    BYTE two[] = {3, 2, 1};
    expect("layout nested", ScriptLayout(3, two, v2l, NULL), S_OK);
    int want_two[] = {2, 0, 1};
    expect_ints("nested visual to logical", v2l, want_two, 3);
    expect("layout no runs", ScriptLayout(0, levels, v2l, l2v), E_INVALIDARG);
    expect("layout null levels", ScriptLayout(5, NULL, v2l, l2v), E_INVALIDARG);
    expect("layout no maps", ScriptLayout(5, levels, NULL, NULL), S_OK);
}

static void test_break(void) {
    SCRIPT_ANALYSIS sa;
    memset(&sa, 0, sizeof sa);
    SCRIPT_LOGATTR la[16];
    expect("break", ScriptBreak(L"ab cd", 5, &sa, la), S_OK);
    char soft[6], white[6], chr[6], word[6];
    for (int i = 0; i < 5; i++) {
        soft[i] = (char)('0' + la[i].fSoftBreak);
        white[i] = (char)('0' + la[i].fWhiteSpace);
        chr[i] = (char)('0' + la[i].fCharStop);
        word[i] = (char)('0' + la[i].fWordStop);
        expect("break invalid", la[i].fInvalid, 0);
    }
    soft[5] = white[5] = chr[5] = word[5] = 0;
    check("soft breaks 00010", strcmp(soft, "00010") == 0);
    check("white space 00100", strcmp(white, "00100") == 0);
    check("char stops 11111", strcmp(chr, "11111") == 0);
    check("word stops 10010", strcmp(word, "10010") == 0);
    // A no-break space is not breakable white space (doc).
    expect("break nbsp", ScriptBreak(L"a\x00A0" L"b", 3, &sa, la), S_OK);
    expect("nbsp white", la[1].fWhiteSpace, 0);
    expect("nbsp soft", la[2].fSoftBreak, 0);
    // A combining mark is no caret stop.
    expect("break mark", ScriptBreak(L"e\x0301x", 3, &sa, la), S_OK);
    expect("mark char stops", la[0].fCharStop * 100 + la[1].fCharStop * 10 + la[2].fCharStop, 101);
    expect("break null analysis", ScriptBreak(L"ab", 2, NULL, la), E_INVALIDARG);
    expect("break null out", ScriptBreak(L"ab", 2, &sa, NULL), E_INVALIDARG);
    expect("break no chars", ScriptBreak(L"ab", 0, &sa, la), E_INVALIDARG);
}

static void test_logical_widths_edges(void) {
    SCRIPT_ANALYSIS sa;
    memset(&sa, 0, sizeof sa);
    int widths[] = {3, 4};
    WORD clusters[] = {0, 1};
    int dx[2] = {77, 77};
    // S_OK in all cases (doc); nothing written for no characters.
    expect("widths no chars", ScriptGetLogicalWidths(&sa, 0, 2, widths, clusters, NULL, dx), S_OK);
    expect("widths untouched", dx[0], 77);
    expect("widths", ScriptGetLogicalWidths(&sa, 2, 2, widths, clusters, NULL, dx), S_OK);
    expect("widths split", dx[0] * 10 + dx[1], 34);
}

static void test_absent(void) {
    // Every other usp10 export is absent (D752 §13): no stub.
    HMODULE m = GetModuleHandleW(L"usp10.dll");
    check("usp10 loaded", m != NULL);
    check("ScriptShape found", GetProcAddress(m, "ScriptShape") != NULL);
    check("ScriptStringAnalyse absent", GetProcAddress(m, "ScriptStringAnalyse") == NULL);
    check("ScriptIsComplex absent", GetProcAddress(m, "ScriptIsComplex") == NULL);
    check("ScriptTextOut absent", GetProcAddress(m, "ScriptTextOut") == NULL);
}

int main(void) {
    int added = AddFontResourceExW(L"minwine-shape.ttf", FR_PRIVATE, NULL);
    expect("add font", added, 1);
    LOGFONTW lf;
    memset(&lf, 0, sizeof lf);
    lf.lfHeight = -16;
    lf.lfWeight = FW_NORMAL;
    wcscpy(lf.lfFaceName, L"Minwine Shape");
    font16 = CreateFontIndirectW(&lf);
    lf.lfHeight = -32;
    font32 = CreateFontIndirectW(&lf);
    check("fonts", font16 != NULL && font32 != NULL);
    dc = CreateCompatibleDC(NULL);
    check("dc", dc != NULL);
    SetMapMode(dc, MM_TEXT);
    SelectObject(dc, font16);

    test_itemize();
    test_shape_place();
    test_layout();
    test_break();
    test_logical_widths_edges();
    test_absent();

    DeleteDC(dc);
    DeleteObject(font16);
    DeleteObject(font32);
    printf("t46_usp10: %d failures\n", fails);
    return fails;
}
