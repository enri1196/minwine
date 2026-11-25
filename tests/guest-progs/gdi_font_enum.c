// level: kernel32-only
// link: gdi32
// cflags: -ffreestanding -fno-builtin
//
// EnumFontFamiliesW, EnumFontFamiliesExW and EnumFontFamiliesA as programs
// see them. The installed fonts differ from host to host, so the program
// prints relations, not names or counts: the callback's return value
// stopping the enumeration and becoming the function's; lParam passed
// through; a family that does not exist; one family's styles, each with
// its LOGFONT matching its TEXTMETRIC; ExW's charsets (DEFAULT_CHARSET at
// least as many entries, ANSI_CHARSET only "Western" ones); and A matching
// W. The family examined is the first TrueType family W reports whose name
// is ASCII and not a vertical ('@') one.

#include "k32.h"

#define LP 0x1234

static struct {
    int calls;
    int ret;          // what the callback returns
    int stop_after;   // return 0 at this call (0: never)
    int lparam_bad;
    WCHAR family[LF_FACESIZE];
    int bad[16];
    int precision[3];
    LONG height;      // the first style's tmHeight
} st;

static void reset(int ret, int stop_after) {
    st.calls = 0;
    st.ret = ret;
    st.stop_after = stop_after;
    for (int i = 0; i < 16; i++)
        st.bad[i] = 0;
}

static int next(LPARAM lp) {
    st.calls++;
    if (lp != LP)
        st.lparam_bad = 1;
    return st.stop_after && st.calls >= st.stop_after ? 0 : st.ret;
}

static WCHAR lower(WCHAR c) {
    return c >= 'A' && c <= 'Z' ? c + 32 : c;
}

static int same_w(const WCHAR *a, const WCHAR *b) {
    while (*a && lower(*a) == lower(*b))
        a++, b++;
    return lower(*a) == lower(*b);
}

static int same_a(const char *a, const WCHAR *b) {
    while (*a && lower((WCHAR)(unsigned char)*a) == lower(*b))
        a++, b++;
    return lower((WCHAR)(unsigned char)*a) == lower(*b);
}

static int ascii(const WCHAR *s) {
    for (; *s; s++)
        if (*s < 0x20 || *s > 0x7E)
            return 0;
    return 1;
}

static int CALLBACK all_w(const LOGFONTW *lf, const TEXTMETRICW *tm, DWORD type, LPARAM lp) {
    (void)tm;
    if (!st.family[0] && (type & TRUETYPE_FONTTYPE) && lf->lfFaceName[0] != '@' && ascii(lf->lfFaceName))
        for (int i = 0; i < LF_FACESIZE; i++)
            st.family[i] = lf->lfFaceName[i];
    return next(lp);
}

static int CALLBACK styles_w(const LOGFONTW *l, const TEXTMETRICW *t, DWORD type, LPARAM lp) {
    const ENUMLOGFONTW *elf = (const ENUMLOGFONTW *)l;
    const NEWTEXTMETRICW *ntm = (const NEWTEXTMETRICW *)t;
    const LOGFONTW *lf = &elf->elfLogFont;
    if (st.calls == 0) {
        st.precision[0] = lf->lfOutPrecision;
        st.precision[1] = lf->lfClipPrecision;
        st.precision[2] = lf->lfQuality;
        st.height = ntm->tmHeight;
    }
    st.bad[0] |= !same_w(lf->lfFaceName, st.family);
    st.bad[1] |= !(type & TRUETYPE_FONTTYPE);
    st.bad[2] |= !(lf->lfHeight > 0 && lf->lfHeight == ntm->tmHeight);
    st.bad[3] |= lf->lfWidth != ntm->tmAveCharWidth;
    st.bad[4] |= lf->lfWeight != ntm->tmWeight;
    st.bad[5] |= lf->lfItalic != ntm->tmItalic;
    st.bad[6] |= lf->lfCharSet != ntm->tmCharSet;
    int pitch = ntm->tmPitchAndFamily & TMPF_FIXED_PITCH ? VARIABLE_PITCH : FIXED_PITCH;
    st.bad[7] |= lf->lfPitchAndFamily != ((ntm->tmPitchAndFamily & 0xF0) | pitch);
    st.bad[8] |= !elf->elfFullName[0] || !elf->elfStyle[0];
    st.bad[9] |= !(ntm->ntmSizeEM > 0 && ntm->ntmCellHeight > 0 && ntm->ntmAvgWidth > 0);
    return next(lp);
}

static int ansi_mode;

static int CALLBACK ex_w(const LOGFONTW *l, const TEXTMETRICW *t, DWORD type, LPARAM lp) {
    const ENUMLOGFONTEXW *elf = (const ENUMLOGFONTEXW *)l;
    const NEWTEXTMETRICEXW *ntm = (const NEWTEXTMETRICEXW *)t;
    (void)type;
    if (ansi_mode) {
        static const WCHAR western[] = L"Western";
        st.bad[0] |= elf->elfLogFont.lfCharSet != ANSI_CHARSET;
        st.bad[1] |= !same_w(elf->elfScript, western);
    } else {
        st.bad[0] |= !same_w(elf->elfLogFont.lfFaceName, st.family);
        st.bad[1] |= !elf->elfScript[0];
        st.bad[2] |= ntm->ntmFontSig.fsCsb[0] == 0;
        st.bad[3] |= elf->elfLogFont.lfCharSet != ntm->ntmTm.tmCharSet;
    }
    return next(lp);
}

static int CALLBACK all_a(const LOGFONTA *lf, const TEXTMETRICA *tm, DWORD type, LPARAM lp) {
    (void)lf, (void)tm, (void)type;
    return next(lp);
}

static int CALLBACK styles_a(const LOGFONTA *l, const TEXTMETRICA *t, DWORD type, LPARAM lp) {
    const ENUMLOGFONTA *elf = (const ENUMLOGFONTA *)l;
    (void)type;
    st.bad[0] |= !same_a(elf->elfLogFont.lfFaceName, st.family);
    st.bad[1] |= !elf->elfFullName[0] || !elf->elfStyle[0];
    if (st.calls == 0)
        st.bad[2] |= t->tmHeight != st.height;
    return next(lp);
}

static void ret_calls(const char *label, int ret) {
    out(label);
    out(": ret ");
    dec(ret);
    out(" calls ");
    dec(st.calls);
    out("\n");
}

void entry(void) {
    HDC dc = CreateCompatibleDC(0);
    check("dc", dc != 0);

    // W over every family.
    reset(1, 0);
    int ret = EnumFontFamiliesW(dc, 0, (FONTENUMPROCW)all_w, LP);
    int families = st.calls;
    check("w-all: some", families > 0);
    check("w-all: ret 1", ret == 1);
    check("w-all: lparam", !st.lparam_bad);
    check("w-all: truetype family", st.family[0] != 0);
    reset(7, 0);
    ret = EnumFontFamiliesW(dc, 0, (FONTENUMPROCW)all_w, LP);
    check("w-all: ret is the last callback's", ret == 7 && st.calls == families);
    reset(1, 1);
    ret_calls("w-stop", EnumFontFamiliesW(dc, 0, (FONTENUMPROCW)all_w, LP));
    reset(1, 2);
    ret_calls("w-stop-second", EnumFontFamiliesW(dc, 0, (FONTENUMPROCW)all_w, LP));
    reset(5, 0);
    ret_calls("w-none", EnumFontFamiliesW(dc, L"No Such Family 1234", (FONTENUMPROCW)all_w, LP));

    // W over one family's styles.
    reset(1, 0);
    ret = EnumFontFamiliesW(dc, st.family, (FONTENUMPROCW)styles_w, LP);
    int styles = st.calls;
    check("styles: some", styles > 0);
    check("styles: ret 1", ret == 1);
    static const char *names[] = {"face",   "truetype", "height", "width",  "weight",
                                  "italic", "charset",  "pitch",  "names", "ntm"};
    for (int i = 0; i < 10; i++) {
        out("styles: ");
        check(names[i], !st.bad[i]);
    }
    out("styles: precision ");
    dec(st.precision[0]);
    out(" ");
    dec(st.precision[1]);
    out(" ");
    dec(st.precision[2]);
    out("\n");

    // ExW: DEFAULT_CHARSET over every family, then ANSI_CHARSET.
    LOGFONTW lf = {0};
    lf.lfCharSet = DEFAULT_CHARSET;
    reset(1, 0);
    ansi_mode = 1;
    ret = EnumFontFamiliesExW(dc, &lf, (FONTENUMPROCW)all_w, LP, 0);
    check("ex-default: at least w's", st.calls >= families);
    check("ex-default: ret 1", ret == 1);
    lf.lfCharSet = ANSI_CHARSET;
    reset(1, 0);
    ret = EnumFontFamiliesExW(dc, &lf, (FONTENUMPROCW)ex_w, LP, 0);
    check("ex-ansi: some", st.calls > 0);
    check("ex-ansi: ansi charset", !st.bad[0]);
    check("ex-ansi: western", !st.bad[1]);
    reset(1, 1);
    ret_calls("ex-stop", EnumFontFamiliesExW(dc, &lf, (FONTENUMPROCW)ex_w, LP, 0));

    // ExW over the family, every charset.
    ansi_mode = 0;
    lf.lfCharSet = DEFAULT_CHARSET;
    for (int i = 0; i < LF_FACESIZE; i++)
        lf.lfFaceName[i] = st.family[i];
    reset(1, 0);
    ret = EnumFontFamiliesExW(dc, &lf, (FONTENUMPROCW)ex_w, LP, 0);
    check("ex-family: at least w's styles", st.calls >= styles);
    check("ex-family: face", !st.bad[0]);
    check("ex-family: script", !st.bad[1]);
    check("ex-family: code pages", !st.bad[2]);
    check("ex-family: charset", !st.bad[3]);
    lf.lfFaceName[0] = 'Q';
    lf.lfFaceName[1] = 0;
    reset(5, 0);
    ret_calls("ex-none", EnumFontFamiliesExW(dc, &lf, (FONTENUMPROCW)ex_w, LP, 0));

    // A: the same fonts.
    reset(1, 0);
    ret = EnumFontFamiliesA(dc, 0, (FONTENUMPROCA)all_a, LP);
    check("a-all: as w", st.calls == families && ret == 1);
    char family[LF_FACESIZE];
    for (int i = 0; i < LF_FACESIZE; i++)
        family[i] = (char)st.family[i];
    reset(1, 0);
    ret = EnumFontFamiliesA(dc, family, (FONTENUMPROCA)styles_a, LP);
    check("a-styles: as w", st.calls == styles && ret == 1);
    check("a-styles: face", !st.bad[0]);
    check("a-styles: names", !st.bad[1]);
    check("a-styles: height", !st.bad[2]);
    reset(1, 1);
    ret_calls("a-stop", EnumFontFamiliesA(dc, 0, (FONTENUMPROCA)all_a, LP));
    reset(5, 0);
    ret_calls("a-none", EnumFontFamiliesA(dc, "No Such Family 1234", (FONTENUMPROCA)all_a, LP));

    DeleteDC(dc);
    out("font enum: done\n");
    ExitProcess(0);
}
