// level: crt
// link: ole32 oleaut32 gdi32 user32 uuid
//
// M11, D1491, observation only: a picture that was made without a description. In
// native runs D26 to D28 PictureChanged and put_KeepOriginalFormat(TRUE) answered
// S_OK or E_FAIL, depending on what was asked before: which call it is. It prints
// names and answers.
#define ANOTHER_LAST_PROBE
#include "m11_typed_last_probe.c"

static const char *const asks[] = {"nothing", "its type", "its palette", "its handle", "its width", "its attributes", "whether it is kept", "its context", "a file, copy 0", "a file, copy 1", "a stream",
                                   "a stream's size", "whether it is dirty", "to change", "to be kept", "not to be kept", "a palette", "to be drawn", "to be selected", "its type through IDispatch"};
static HRESULT ask(IPicture *p, size_t what) {
    SHORT type = 0;
    OLE_HANDLE h = 0;
    LONG n = 0;
    DWORD d = 0;
    BOOL b = 0;
    HDC dc = NULL, mine;
    ULARGE_INTEGER size;
    HRESULT hr = S_OK;
    IStream *s = stream_of("", 0);
    IPersistStream *ps = NULL;
    IDispatch *disp = NULL;
    VARIANT v = {{{.vt = VT_EMPTY}}};
    DISPPARAMS none = {NULL, NULL, 0, 0};
    switch (what) {
    case 1: return IPicture_get_Type(p, &type);
    case 2: return IPicture_get_hPal(p, &h);
    case 3: return IPicture_get_Handle(p, &h);
    case 4: return IPicture_get_Width(p, &n);
    case 5: return IPicture_get_Attributes(p, &d);
    case 6: return IPicture_get_KeepOriginalFormat(p, &b);
    case 7: return IPicture_get_CurDC(p, &dc);
    case 8: case 9: return IPicture_SaveAsFile(p, s, what == 9, &n);
    case 10: case 11: case 12:
        IPicture_QueryInterface(p, &IID_IPersistStream, (void **)&ps);
        return what == 10 ? IPersistStream_Save(ps, s, TRUE) : what == 11 ? IPersistStream_GetSizeMax(ps, &size) : IPersistStream_IsDirty(ps);
    case 13: return IPicture_PictureChanged(p);
    case 14: case 15: return IPicture_put_KeepOriginalFormat(p, what == 14);
    case 16: return IPicture_set_hPal(p, (OLE_HANDLE)(ULONG_PTR)palette_of(3));
    case 17: mine = CreateCompatibleDC(NULL), hr = IPicture_Render(p, mine, 0, 0, 5, 5, 0, 100, 100, -100, NULL), DeleteDC(mine); return hr;
    case 18: mine = CreateCompatibleDC(NULL), hr = IPicture_SelectPicture(p, mine, &dc, &h), DeleteDC(mine); return hr;
    case 19: IPicture_QueryInterface(p, &IID_IDispatch, (void **)&disp); return IDispatch_Invoke(disp, 3, &none_id, 0x409, DISPATCH_PROPERTYGET, &none, &v, NULL, NULL);
    default: return hr;
    }
}
static void after_each(void) {
    for (int own = 0; own < 2; own++)
        for (size_t first = 0; first < COUNT(asks); first++) {
            printf("%s, asked %s:", own ? "own" : "not own", asks[first]);
            for (int then = 0; then < 3; then++) {
                IPicture *p = NULL;
                OleCreatePictureIndirect(NULL, &IID_IPicture, own, (void **)&p);
                HRESULT hr = ask(p, first);
                if (!then) printf(" %08lx", HR(hr));
                static const size_t next[] = {13, 14, 6};
                printf("%s %08lx", then == 0 ? "; it changes" : then == 1 ? "; it is kept" : "; whether it is", HR(ask(p, next[then])));
            }
            puts(""), fflush(stdout);
        }
}
/// The same picture, asked again and again.
static void in_a_row(void) {
    static const size_t all[][8] = {{13, 13, 6, 13}, {8, 6, 13, 14, 13}, {9, 6, 13, 14, 13}, {14, 13, 14, 13}, {1, 2, 13, 14}, {2, 13, 14, 15, 14}, {15, 14, 13, 14}};
    for (size_t i = 0; i < COUNT(all); i++) {
        IPicture *p = NULL;
        OleCreatePictureIndirect(NULL, &IID_IPicture, FALSE, (void **)&p);
        for (size_t k = 0; k < 8 && all[i][k]; k++) printf("%s%s %08lx", k ? "; " : "", asks[all[i][k]], HR(ask(p, all[i][k])));
        puts(""), fflush(stdout);
    }
}
static const Part state_parts[] = {{"after-each", after_each, 0}, {"in-a-row", in_a_row, 0}};
int main(int argc, char **argv) {
    (void)parts, (void)controls_parts, (void)controls_main, (void)last_parts;
    CoInitializeEx(NULL, COINIT_APARTMENTTHREADED);
    return run_parts(state_parts, COUNT(state_parts), argc, argv);
}
