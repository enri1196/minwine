// level: crt
// link: ole32
//
// M11, D1318, self-checking: what OLE notes in an object's storage: class, user type and clipboard format, the convert bit;
// and texts and classes in streams. The functions Learn has no page for
// (ReadOleStg and the string streams) are checked as minwine's own answers.
#include "m11_b_p14.h"

HRESULT WINAPI ReadOleStg(IStorage *, DWORD *, DWORD *, DWORD *, IMoniker **, IStream **);
HRESULT WINAPI WriteOleStg(IStorage *, IOleObject *, DWORD, IStream **);
HRESULT WINAPI ReadStringStream(IStream *, LPOLESTR *);
HRESULT WINAPI WriteStringStream(IStream *, LPCOLESTR);

static const CLSID class = {0x5a17c0de, 1, 2, {3, 4, 5, 6, 7, 8, 9, 10}};

int main(void) {
    IStorage *s;
    IStream *t;
    CLSID c;
    CLIPFORMAT cf, mine;
    LPOLESTR name;
    DWORD flags = 9, update = 9, reserved = 9;
    LARGE_INTEGER start = {{0}};
    CoInitialize(NULL);
    result("create", StgCreateDocfile(NULL, STGM_READWRITE | STGM_SHARE_EXCLUSIVE | STGM_CREATE | STGM_DELETEONRELEASE, 0, &s),
           S_OK);
    memset(&c, 1, sizeof c);
    result("no-class", ReadClassStg(s, &c), S_OK);
    check("null-class", IsEqualCLSID(&c, &zero_guid));
    result("write-class", WriteClassStg(s, &class), S_OK);
    result("read-class", ReadClassStg(s, &c), S_OK);
    check("class", IsEqualCLSID(&c, &class));
    result("null-storage", ReadClassStg(NULL, &c), E_INVALIDARG);
    result("write-no-storage", WriteClassStg(NULL, &class), E_INVALIDARG);
    result("write-no-class", WriteClassStg(s, NULL), STG_E_INVALIDPOINTER);

    result("no-user-type", ReadFmtUserTypeStg(s, &cf, &name), STG_E_FILENOTFOUND);
    mine = RegisterClipboardFormatW(L"minwine P14 rows");
    result("write-user-type", WriteFmtUserTypeStg(s, mine, L"Ledger \x00e9 page"), S_OK);
    result("read-user-type", ReadFmtUserTypeStg(s, &cf, &name), S_OK);
    check("user-type", cf == mine && !wcscmp(name, L"Ledger \x00e9 page"));
    CoTaskMemFree(name);
    result("write-standard", WriteFmtUserTypeStg(s, CF_TEXT, L"Text"), S_OK);
    result("read-format-only", ReadFmtUserTypeStg(s, &cf, NULL), S_OK);
    check("standard-format", cf == CF_TEXT);

    result("no-convert-bit", GetConvertStg(s), STG_E_FILENOTFOUND);
    result("set-convert", SetConvertStg(s, TRUE), S_OK);
    result("convert", GetConvertStg(s), S_OK);
    result("clear-convert", SetConvertStg(s, FALSE), S_OK);
    result("no-convert", GetConvertStg(s), S_FALSE);
    result("write-ole", WriteOleStg(s, NULL, 0, NULL), S_OK);
    result("read-ole", ReadOleStg(s, &flags, &update, &reserved, NULL, NULL), S_OK);
    check("ole", flags == 0 && update == 0 && reserved == 0);

    CreateStreamOnHGlobal(NULL, TRUE, &t);
    result("write-class-stm", WriteClassStm(t, &class), S_OK);
    result("write-string", WriteStringStream(t, L"drawer"), S_OK);
    result("write-no-string", WriteStringStream(t, NULL), S_OK);
    IStream_Seek(t, start, STREAM_SEEK_SET, NULL);
    result("read-class-stm", ReadClassStm(t, &c), S_OK);
    check("stream-class", IsEqualCLSID(&c, &class));
    result("read-string", ReadStringStream(t, &name), S_OK);
    check("string", name && !wcscmp(name, L"drawer"));
    CoTaskMemFree(name);
    result("read-no-string", ReadStringStream(t, &name), S_OK);
    check("no-string", name == NULL);
    result("class-past-end", ReadClassStm(t, &c), STG_E_READFAULT);
    // A length of more than the stream has.
    IStream_Seek(t, start, STREAM_SEEK_SET, NULL);
    IStream_Write(t, "\xff\xff\xff\x7f", 4, NULL);
    IStream_Seek(t, start, STREAM_SEEK_SET, NULL);
    result("long-string", ReadStringStream(t, &name), STG_E_READFAULT);
    IStream_Release(t);
    IStorage_Release(s);
    CoUninitialize();
    return finish();
}
