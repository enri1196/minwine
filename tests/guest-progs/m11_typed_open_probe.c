// level: crt
// link: ole32 oleaut32 gdi32 user32 uuid
//
// M11, D1491, observation only: what native run D27 left open of oleaut32's font
// and picture: which palettes a picture destroys that was selected before or got a
// halftone palette, what a load does with the palette that was there, when a
// picture of nothing can change, who hears of a flag that is put through
// IDispatch, an italic flag of -1 after others, and a connection point whose font
// is gone. It prints names, numbers and answers.
#define ANOTHER_LAST_PROBE
#include "m11_typed_last_probe.c"

static IPicture *made_as(int own, HPALETTE with) {
    IPicture *p = NULL;
    PICTDESC d = {.cbSizeofstruct = sizeof d, .picType = PICTYPE_BITMAP, .bmp = {a_bitmap(), with}};
    if (own == 2) return DeleteObject(d.bmp.hbitmap), loaded(&bmp, sizeof bmp);
    OleCreatePictureIndirect(&d, &IID_IPicture, own, (void **)&p);
    return p;
}
static const char *const owners[] = {"not own", "own", "loaded"};
static void whose_palettes(void) {
    IPicture_Release(of_kind(1));
    for (int own = 0; own < 3; own++)
        for (int half = 0; half < 2; half++)
            for (int how = 0; how < 6; how++) {
                static const char *const hows[] = {"put", "selected, let go, put", "selected, put, let go", "put, selected, let go", "selected and put", "put, and its type asked"};
                HPALETTE h = half ? CreateHalftonePalette(NULL) : palette_of(3);
                HDC dc = CreateCompatibleDC(NULL);
                IPicture *p = made_as(own, NULL);
                OLE_HANDLE seen = 0;
                if (how == 1) IPicture_SelectPicture(p, dc, NULL, &seen), IPicture_SelectPicture(p, NULL, NULL, NULL);
                if (how == 2 || how == 4) IPicture_SelectPicture(p, dc, NULL, &seen);
                HRESULT hr = IPicture_set_hPal(p, number(h));
                if (how == 2) IPicture_SelectPicture(p, NULL, NULL, NULL);
                if (how == 3) IPicture_SelectPicture(p, dc, NULL, &seen), IPicture_SelectPicture(p, NULL, NULL, NULL);
                if (how == 5) IPicture_get_hPal(p, &seen);
                const int before = colours(h);
                DeleteDC(dc);
                const LONG left = (LONG)IPicture_Release(p);
                printf("%s, %s, %s: %08lx, %d colours, then %d, type %lu, %ld references\n", owners[own], half ? "halftone" : "of its own", hows[how], HR(hr), before, colours(h), GetObjectType(h), left), fflush(stdout);
            }
}
/// What the program of the case does, step by step.
static void the_case(void) {
    IPicture *p = loaded(&bmp, sizeof bmp), *q = NULL;
    IUnknown *u = NULL;
    OLE_HANDLE pal = 1, own = 0, selected = 0;
    HDC dc = CreateCompatibleDC(NULL);
    for (int step = 0; step < 6; step++) {
        IPicture *r = step ? loaded(&bmp, sizeof bmp) : p;
        if (step == 0 || step == 1) IPicture_get_hPal(r, &pal), IPicture_Render(r, dc, 0, 0, 0, 1, 0, 0, 1, 1, NULL);
        if (step == 0 || step == 2) loaded("this is no picture of any kind that oleaut32 has", 49);
        if (step == 0 || step == 3) IPicture_QueryInterface(r, &IID_IPersist, (void **)&u);
        if (step == 0 || step == 4) IPicture_get_Handle(r, &own);
        if (step == 0 || step == 5) IPicture_SelectPicture(r, dc, NULL, &selected), IPicture_SelectPicture(r, NULL, NULL, NULL);
        HPALETTE h = CreateHalftonePalette(NULL);
        IPicture_set_hPal(r, number(h));
        const LONG left = (LONG)IPicture_Release(r);
        printf("step %d: %ld references, the palette has type %lu\n", step, left, GetObjectType(h)), fflush(stdout);
    }
    (void)q;
}
static void loads_over(void) {
    static const BYTE none[] = {0x6C, 0x74, 0, 0, 0, 0, 0, 0};
    IPicture_Release(of_kind(1));
    for (int own = 0; own < 3; own++)
        for (int empty = 0; empty < 2; empty++) {
            first = palette_of(3), second = palette_of(5);
            at_first = objects();
            IPicture *p = made_as(own, first);
            HRESULT hr = own == 2 ? IPicture_set_hPal(p, number(first)) : S_OK;
            printf("%s, then %s\n", owners[own], empty ? "an empty one" : "a file"), state("made", p, hr);
            hr = empty ? load_in(p, none, sizeof none) : load_in(p, &bmp, sizeof bmp), state("loaded", p, hr);
            hr = IPicture_set_hPal(p, number(second)), state("put the second", p, hr);
            hr = empty ? load_in(p, none, sizeof none) : load_in(p, &bmp, sizeof bmp), state("loaded", p, hr);
            hr = (HRESULT)IPicture_Release(p), state("released", NULL, hr);
        }
}
static void changes_of_nothing(void) {
    for (int k = 0; k < 6; k++)
        for (int own = 0; own < 2; own++)
            for (int listener = 0; listener < 2; listener++) {
                IPicture *p = NULL;
                PICTDESC d = {.cbSizeofstruct = sizeof d, .picType = PICTYPE_NONE};
                if (k == 2) d.picType = PICTYPE_BITMAP, d.bmp.hbitmap = a_bitmap();
                HRESULT hr = OleCreatePictureIndirect(k ? &d : NULL, &IID_IPicture, own, (void **)&p);
                if (k == 3) IPicture_Release(p), hr = OleLoadPicture(stream_of(&bmp, sizeof bmp), 0, own, &IID_IPicture, (void **)&p);
                if (k == 4) IPicture_Release(p), hr = OleCreatePictureIndirect(NULL, &IID_IPicture, own, (void **)&p), IPicture_put_KeepOriginalFormat(p, FALSE);
                if (k == 5) IPicture_Release(p), hr = OleCreatePictureIndirect(NULL, &IID_IPicture, own, (void **)&p), load_in(p, &bmp, sizeof bmp);
                static const char *const what[] = {"no description", "of none", "a bitmap", "loaded", "no description, not kept", "no description, then loaded"};
                printf("%s, %d, %s: %08lx\n", what[k], own, listener ? "heard" : "alone", HR(hr));
                if (hr != S_OK) continue;
                if (listener) listens_to(p);
                IPersistStream *ps = NULL;
                IPicture_QueryInterface(p, &IID_IPersistStream, (void **)&ps);
                heard_of("  changed", IPicture_PictureChanged(p)), printf("  dirty: %08lx\n", HR(IPersistStream_IsDirty(ps)));
                heard_of("  changed again", IPicture_PictureChanged(p));
            }
}
static void invokes(void) {
    IFontDisp *d = NULL;
    a_font(400), listens_to(font), IFont_QueryInterface(font, &IID_IFontDisp, (void **)&d);
    static const DISPID ids[] = {3, 4, 5, 6, 7, 8, 0, 2};
    static const char *const names[] = {"bold", "italic", "underline", "strikethrough", "weight", "charset", "name", "size"};
    for (size_t i = 0; i < COUNT(ids); i++)
        for (int k = 0; k < 9; k++) {
            VARIANT v = {{{.vt = VT_BOOL}}}, now = {{{.vt = VT_EMPTY}}};
            char what[80];
            DISPID put = DISPID_PROPERTYPUT;
            static const char *const forms[] = {"TRUE", "TRUE again", "1", "2", "FALSE", "I4 2", "I4 1", "text", "empty"};
            V_BOOL(&v) = k < 2 ? VARIANT_TRUE : k == 4 ? VARIANT_FALSE : (VARIANT_BOOL)(k - 1);
            if (k == 5 || k == 6) V_VT(&v) = VT_I4, V_I4(&v) = 7 - k;
            if (k == 7) V_VT(&v) = VT_BSTR, V_BSTR(&v) = SysAllocString(i < 4 ? L"True" : i == 6 ? L"arial" : L"12");
            if (k == 8) V_VT(&v) = VT_EMPTY;
            DISPPARAMS args = {&v, &put, 1, 1}, none = {NULL, NULL, 0, 0};
            HRESULT hr = IFontDisp_Invoke(d, ids[i], &none_id, 0x409, DISPATCH_PROPERTYPUT, &args, NULL, NULL, NULL);
            IFontDisp_Invoke(d, ids[i], &none_id, 0x409, DISPATCH_PROPERTYGET, &none, &now, NULL, NULL);
            VariantChangeTypeEx(&now, &now, 0x409, 0, VT_BSTR);
            snprintf(what, sizeof what, "%s, %s: now %ls", names[i], forms[k], V_VT(&now) == VT_BSTR ? V_BSTR(&now) : L"?"), heard_of(what, hr);
        }
}
static void italics_after(void) {
    static const BOOL all[] = {0, 2, -1, -1, 1, -1, 2, 1, 2, 3, -1, 0, -1};
    a_font(400);
    for (int realized = 0; realized < 2; realized++)
        for (size_t i = 0; i < COUNT(all); i++) {
            BOOL is = -9, again = -9;
            HFONT h = NULL;
            LOGFONTW l;
            HRESULT hr = IFont_put_Italic(font, all[i]);
            IFont_get_Italic(font, &is), memset(&l, 0, sizeof l);
            if (realized) IFont_get_hFont(font, &h), GetObjectW(h, sizeof l, &l), IFont_get_Italic(font, &again);
            printf("%s, put %d: %08lx, says %d", realized ? "with its handle" : "without", all[i], HR(hr), is);
            if (realized) printf(", in the handle %d, says %d", l.lfItalic, again);
            puts("");
        }
}
/// Crashes are answers here.
static IConnectionPoint *point;
static void asks_container(void) {
    IConnectionPointContainer *c = (void *)1;
    HRESULT hr = IConnectionPoint_GetConnectionPointContainer(point, &c);
    printf("its container: %08lx %s\n", HR(hr), !c ? "none" : c == (void *)1 ? "not written" : "there"), fflush(stdout);
}
static void asks_interface(void) {
    IID iid = {0};
    HRESULT hr = IConnectionPoint_GetConnectionInterface(point, &iid);
    printf("its interface: %08lx %d\n", HR(hr), IsEqualIID(&iid, &IID_IPropertyNotifySink)), fflush(stdout);
}
static void advises(void) {
    DWORD cookie = 0;
    HRESULT hr = IConnectionPoint_Advise(point, (IUnknown *)&ear, &cookie);
    printf("a listener: %08lx\n", HR(hr)), fflush(stdout);
    printf("  goes: %08lx\n", HR(IConnectionPoint_Unadvise(point, cookie))), fflush(stdout);
}
static void lets_go(void) { printf("released: %lu\n", IConnectionPoint_Release(point)), fflush(stdout); }
static void lonely_point(void) {
    IConnectionPointContainer *c = NULL;
    a_font(400);
    IFont_QueryInterface(font, &IID_IConnectionPointContainer, (void **)&c);
    IConnectionPointContainer_FindConnectionPoint(c, &IID_IPropertyNotifySink, &point);
    printf("the font has %lu references,", IConnectionPointContainer_Release(c)), printf(" then %lu,", saver ? IPersistStream_Release(saver) : 9), printf(" then %lu\n", IFont_Release(font));
    part("interface", asks_interface), part("container", asks_container), part("listener", advises), part("release", lets_go);
    fails = 0;
}

static const Part open_parts[] = {{"whose-palettes", whose_palettes, 0}, {"the-case", the_case, 0}, {"loads-over", loads_over, 0}, {"changes-of-nothing", changes_of_nothing, 0},
                                  {"invokes", invokes, 0}, {"italics-after", italics_after, 0}, {"lonely-point", lonely_point, 0}};
int main(int argc, char **argv) {
    (void)parts, (void)controls_parts, (void)controls_main, (void)last_parts;
    CoInitializeEx(NULL, COINIT_APARTMENTTHREADED);
    return run_parts(open_parts, COUNT(open_parts), argc, argv);
}
