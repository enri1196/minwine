// level: crt
// link: ole32 user32 gdi32 uuid
//
// M11 (D1319): the OLE clipboard: a data object offered with
// OleSetClipboard, read with user32's functions, by OleGetClipboard on the
// same thread and on another one, flushed, replaced and taken away; and
// OleDuplicateData. Its texts and objects are its own.
//
// Native run r1 (51923981536, D1403) confirms what is before OleInitialize;
// it ended at OleGetClipboard(NULL), which Windows does not survive and is
// not called here. The media a list has, the owner's class and the size of
// DataObject are the probe `ole`'s of the same run. Native run r2
// (52106714478, D1419) went to the end and confirms the rest: a clipboard
// object says of every listed format that it has it, on whatever medium, and
// OleUninitialize takes the data away without giving the object back.
#include "m11_b_p14_data.h"

static UINT count_formats(void) {
    UINT n = 0;
    OpenClipboard(NULL);
    n = (UINT)CountClipboardFormats();
    CloseClipboard();
    return n;
}

static int stream_is(IStream *s, const char *text) {
    char buf[64] = "";
    ULONG n = 0;
    LARGE_INTEGER zero = {{0}};
    if (!s || FAILED(IStream_Seek(s, zero, STREAM_SEEK_SET, NULL)) || FAILED(IStream_Read(s, buf, sizeof buf, &n)))
        return 0;
    return n >= strlen(text) + 1 && !strcmp(buf, text);
}

static int storage_is(IStorage *s, const char *text) {
    IStream *inside = NULL;
    if (!s || FAILED(IStorage_OpenStream(s, L"inside", NULL, STGM_READ | STGM_SHARE_EXCLUSIVE, 0, &inside)))
        return 0;
    int ok = stream_is(inside, text);
    IStream_Release(inside);
    return ok;
}

static HANDLE raw(UINT cf) {
    OpenClipboard(NULL);
    HANDLE h = GetClipboardData(cf);
    CloseClipboard();
    return h;
}

/// Everything a data object from the clipboard gives.
static void read_all(IDataObject *got, const char *who) {
    char what[80];
#define SAY(s) (snprintf(what, sizeof what, "%s: %s", who, s), what)
    STGMEDIUM m = {0};
    FORMATETC f = etc(cf_block, TYMED_HGLOBAL);
    result(SAY("asked for the block"), IDataObject_QueryGetData(got, &f), S_OK);
    result(SAY("the block"), IDataObject_GetData(got, &f, &m), S_OK);
    check(SAY("the block's text"), m.tymed == TYMED_HGLOBAL && block_is(m.hGlobal, block_text));
    ReleaseStgMedium(&m);
    f = etc(cf_stream, TYMED_ISTREAM);
    result(SAY("the stream"), IDataObject_GetData(got, &f, &m), S_OK);
    check(SAY("the stream's text"), m.tymed == TYMED_ISTREAM && stream_is(m.pstm, stream_text));
    ReleaseStgMedium(&m);
    f = etc(cf_storage, TYMED_ISTORAGE);
    result(SAY("the storage"), IDataObject_GetData(got, &f, &m), S_OK);
    check(SAY("the storage's text"), m.tymed == TYMED_ISTORAGE && storage_is(m.pstg, block_text));
    ReleaseStgMedium(&m);
    m.tymed = TYMED_ISTORAGE;
    m.pstg = memory_storage();
    result(SAY("into the caller's storage"), IDataObject_GetDataHere(got, &f, &m), S_OK);
    check(SAY("the caller's storage has it"), storage_is(m.pstg, block_text));
    IStorage_Release(m.pstg);
    memset(&m, 0, sizeof m);
    f = etc(CF_BITMAP, TYMED_GDI);
    result(SAY("the bitmap"), IDataObject_GetData(got, &f, &m), S_OK);
    BITMAP b = {0};
    check(SAY("the bitmap's size"), m.tymed == TYMED_GDI && GetObjectW(m.hBitmap, sizeof b, &b) && b.bmWidth == 7 && b.bmHeight == 5);
    ReleaseStgMedium(&m);

    // "Any structured data is available on any structured or flat medium, and
    // any flat data is available on any flat medium"; a bitmap only as one.
    f = etc(cf_block, TYMED_ISTREAM);
    result(SAY("asked for the block on a stream"), IDataObject_QueryGetData(got, &f), S_OK);
    result(SAY("the block on a stream"), IDataObject_GetData(got, &f, &m), S_OK);
    check(SAY("its text there"), m.tymed == TYMED_ISTREAM && stream_is(m.pstm, block_text));
    ReleaseStgMedium(&m);
    f = etc(cf_stream, TYMED_HGLOBAL);
    result(SAY("the stream in a block"), IDataObject_GetData(got, &f, &m), S_OK);
    check(SAY("its text in the block"), m.tymed == TYMED_HGLOBAL && block_is(m.hGlobal, stream_text));
    ReleaseStgMedium(&m);
    f = etc(cf_storage, TYMED_HGLOBAL);
    result(SAY("asked for the storage in a block"), IDataObject_QueryGetData(got, &f), S_OK);
    result(SAY("the storage in a block"), IDataObject_GetData(got, &f, &m), S_OK);
    ILockBytes *bytes = NULL;
    IStorage *again = NULL;
    if (m.tymed == TYMED_HGLOBAL)
        CreateILockBytesOnHGlobal(m.hGlobal, FALSE, &bytes);
    if (bytes) {
        StgOpenStorageOnILockBytes(bytes, NULL, STGM_READ | STGM_SHARE_EXCLUSIVE, NULL, 0, &again);
        ILockBytes_Release(bytes);
    }
    check(SAY("which is its file"), storage_is(again, block_text));
    if (again)
        IStorage_Release(again);
    ReleaseStgMedium(&m);
    f = etc(CF_BITMAP, TYMED_HGLOBAL);
    result(SAY("the bitmap in a block"), IDataObject_QueryGetData(got, &f), S_OK);
    check(SAY("is refused"), FAILED(IDataObject_GetData(got, &f, &m)));
    f = etc(CF_WAVE, TYMED_HGLOBAL);
    result(SAY("not a format of it"), IDataObject_QueryGetData(got, &f), DV_E_CLIPFORMAT);
    f = etc(cf_block, TYMED_ISTORAGE);
    result(SAY("not a medium of it"), IDataObject_QueryGetData(got, &f), S_OK);
    check(SAY("its data refused"), FAILED(IDataObject_GetData(got, &f, &m)));
    IEnumFORMATETC *list = NULL;
    result(SAY("its formats"), IDataObject_EnumFormatEtc(got, DATADIR_GET, &list), S_OK);
    int seen = 0;
    FORMATETC all[5];
    data_list(all);
    while (list && IEnumFORMATETC_Next(list, 1, &f, NULL) == S_OK)
        for (int i = 0; i < 4; i++)
            seen |= (all[i].cfFormat == f.cfFormat && f.tymed == all[i].tymed && f.dwAspect == DVASPECT_CONTENT) << i;
    check(SAY("lists four, each on the medium it was offered on"), seen == 15);
    if (list)
        IEnumFORMATETC_Release(list);
#undef SAY
}

static DWORD WINAPI other_thread(void *arg) {
    IDataObject *got = NULL;
    result("another thread: OleGetClipboard before OleInitialize", OleGetClipboard(&got), S_OK);
    if (got) DROP(got);
    OleInitialize(NULL);
    result("another thread: OleGetClipboard", OleGetClipboard(&got), S_OK);
    if (got) {
        read_all(got, arg);
        IDataObject_Release(got);
    }
    OleUninitialize();
    return 0;
}

/// Run `f` on a thread while this one answers messages.
static void on_thread(LPTHREAD_START_ROUTINE f, void *arg) {
    HANDLE t = CreateThread(NULL, 0, f, arg, 0, NULL);
    MSG m;
    while (MsgWaitForMultipleObjects(1, &t, FALSE, 20000, QS_ALLINPUT) == WAIT_OBJECT_0 + 1)
        while (PeekMessageW(&m, NULL, 0, 0, PM_REMOVE))
            DispatchMessageW(&m);
    CloseHandle(t);
}

static HANDLE holding, let_go;
static DWORD WINAPI holder(void *arg) {
    OpenClipboard(NULL);
    SetEvent(holding);
    WaitForSingleObject(let_go, 20000);
    CloseClipboard();
    return 0;
}

static Data d = {{&data_vt}, 1}, e = {{&data_vt}, 1};
static HWND w;

static void before(void) {
    result("OleSetClipboard before OleInitialize", OleSetClipboard(&d.data), CO_E_NOTINITIALIZED);
    result("OleFlushClipboard before OleInitialize", OleFlushClipboard(), E_FAIL);
    check("the object was left alone", d.refs == 1 && !d.enums);
}

static void set_and_read(void) {
    IDataObject *got = NULL;
    result("OleFlushClipboard with nothing set", OleFlushClipboard(), E_FAIL);

    result("OleSetClipboard", OleSetClipboard(&d.data), S_OK);
    check("the object is held", d.refs > 1);
    check("nothing was asked for yet", d.gets == 0);
    result("it is current", OleIsCurrentClipboard(&d.data), S_OK);
    result("another object is not", OleIsCurrentClipboard(&e.data), S_FALSE);
    result("nor is NULL", OleIsCurrentClipboard(NULL), S_FALSE);
    check("the formats are there", IsClipboardFormatAvailable(cf_block) && IsClipboardFormatAvailable(cf_stream) &&
                                       IsClipboardFormatAvailable(cf_storage) && IsClipboardFormatAvailable(CF_BITMAP));
    check("so is DataObject", IsClipboardFormatAvailable(RegisterClipboardFormatW(L"DataObject")));
    HWND owner = GetClipboardOwner(), noted = NULL;
    WCHAR class[40] = L"";
    check("a window of this thread owns it", owner && GetWindowThreadProcessId(owner, NULL) == GetCurrentThreadId());
    GetClassNameW(owner, class, 40);
    check("of OLE's class", !wcscmp(class, L"CLIPBRDWNDCLASS"));
    HGLOBAL own = raw(RegisterClipboardFormatW(L"DataObject"));
    if (own && GlobalSize(own) == sizeof noted) {
        noted = *(HWND *)GlobalLock(own);
        GlobalUnlock(own);
    }
    check("DataObject is as long as a window", own && GlobalSize(own) == sizeof noted);
    check("and has it (inferred)", noted == owner);

    check("user32 gets the block", block_is(raw(cf_block), block_text));
    check("the object was asked once", d.gets == 1);
    raw(cf_block);
    check("and not again", d.gets == 1);
    check("the stream as a block", block_is(raw(cf_stream), stream_text));

    result("OleGetClipboard", OleGetClipboard(&got), S_OK);
    check("what it gives is not the object itself", got && got != &d.data);
    if (got) {
        read_all(got, "same thread");
        STGMEDIUM m = {.tymed = TYMED_HGLOBAL, .hGlobal = block_of("set", 4)};
        FORMATETC f = etc(cf_block, TYMED_HGLOBAL);
        observe("setting data", (unsigned long)IDataObject_SetData(got, &f, &m, FALSE));
        observe("the object was asked to", (unsigned long)d.sets);
        ReleaseStgMedium(&m);
        DROP(got);
    }
    on_thread(other_thread, "another thread");

    result("the flush", OleFlushClipboard(), S_OK);
    check("the object is released", d.refs == 1);
    result("it is not current any more", OleIsCurrentClipboard(&d.data), S_FALSE);
    int gets = d.gets;
    result("OleGetClipboard after it", OleGetClipboard(&got), S_OK);
    if (got) {
        read_all(got, "flushed");
        DROP(got);
    }
    check("the object was not asked", d.gets == gets);
}

static void replaced(void) {
    IDataObject *got = NULL;
    FORMATETC f;
    result("another object", OleSetClipboard(&e.data), S_OK);
    result("replaced by the first", OleSetClipboard(&d.data), S_OK);
    check("the other is released", e.refs == 1 && d.refs > 1);
    w = CreateWindowExW(0, L"STATIC", L"", 0, 0, 0, 1, 1, HWND_MESSAGE, NULL, NULL, NULL);
    OpenClipboard(w);
    EmptyClipboard();
    CloseClipboard();
    check("emptied by a window: released", d.refs == 1);
    result("and not current", OleIsCurrentClipboard(&d.data), S_FALSE);

    OleSetClipboard(&d.data);
    result("OleSetClipboard of NULL", OleSetClipboard(NULL), S_OK);
    check("nothing is left", d.refs == 1 && count_formats() == 0);
    result("OleGetClipboard of an empty one", OleGetClipboard(&got), S_OK);
    f = etc(CF_UNICODETEXT, TYMED_HGLOBAL);
    result("it has no text", IDataObject_QueryGetData(got, &f), DV_E_CLIPFORMAT);
    DROP(got);
}

/// What user32's functions put there.
static void plain(void) {
    IDataObject *got = NULL;
    STGMEDIUM m = {0};
    FORMATETC f = etc(CF_UNICODETEXT, TYMED_HGLOBAL);
    OpenClipboard(w);
    EmptyClipboard();
    SetClipboardData(CF_UNICODETEXT, block_of(L"plain", 12));
    CloseClipboard();
    result("OleGetClipboard of a plain text", OleGetClipboard(&got), S_OK);
    result("it has a text", IDataObject_QueryGetData(got, &f), S_OK);
    result("which it gives", IDataObject_GetData(got, &f, &m), S_OK);
    check("the text", m.hGlobal && !wcscmp(GlobalLock(m.hGlobal), L"plain"));
    ReleaseStgMedium(&m);
    f.tymed = TYMED_ISTREAM;
    result("on a stream too", IDataObject_GetData(got, &f, &m), S_OK);
    ReleaseStgMedium(&m);
    f.dwAspect = DVASPECT_ICON;
    check("not as an icon", FAILED(IDataObject_QueryGetData(got, &f)));
    DROP(got);
}

/// A compound file that user32's functions put there: nothing says that it
/// is one, and it can be had as a storage all the same.
static void raw_storage(void) {
    IDataObject *got = NULL;
    STGMEDIUM m = {0};
    FORMATETC f;
    IStorage *made = NULL;
    ILockBytes *bytes = NULL;
    HGLOBAL inside = NULL;
    CreateILockBytesOnHGlobal(NULL, FALSE, &bytes);
    StgCreateDocfileOnILockBytes(bytes, STGM_CREATE | STGM_READWRITE | STGM_SHARE_EXCLUSIVE, 0, &made);
    IStream *in_it = NULL;
    IStorage_CreateStream(made, L"inside", STGM_CREATE | STGM_WRITE | STGM_SHARE_EXCLUSIVE, 0, 0, &in_it);
    IStream_Write(in_it, block_text, sizeof block_text, NULL);
    IStream_Release(in_it);
    IStorage_Commit(made, STGC_DEFAULT);
    IStorage_Release(made);
    GetHGlobalFromILockBytes(bytes, &inside);
    ILockBytes_Release(bytes);
    OpenClipboard(w);
    EmptyClipboard();
    SetClipboardData(cf_storage, inside);
    CloseClipboard();
    result("OleGetClipboard of a raw compound file", OleGetClipboard(&got), S_OK);
    f = etc(cf_storage, TYMED_ISTORAGE);
    result("a storage is said to be there", IDataObject_QueryGetData(got, &f), S_OK);
    result("and is given", IDataObject_GetData(got, &f, &m), S_OK);
    check("with what it holds", m.tymed == TYMED_ISTORAGE && storage_is(m.pstg, block_text));
    ReleaseStgMedium(&m);
    DROP(got);
}

/// The clipboard in someone else's hands.
static void held(void) {
    holding = CreateEventW(NULL, FALSE, FALSE, NULL);
    let_go = CreateEventW(NULL, FALSE, FALSE, NULL);
    OleSetClipboard(&d.data);
    HANDLE t = CreateThread(NULL, 0, holder, NULL, 0, NULL);
    WaitForSingleObject(holding, 20000);
    result("set while it is open", OleSetClipboard(&e.data), CLIPBRD_E_CANT_OPEN);
    check("the object was not kept", e.refs == 1);
    result("flushed while it is open", OleFlushClipboard(), CLIPBRD_E_CANT_OPEN);
    result("still current", OleIsCurrentClipboard(&d.data), S_OK);
    SetEvent(let_go);
    WaitForSingleObject(t, 20000);

    // An object that has nothing after all.
    d.refuse = E_OUTOFMEMORY;
    check("a refused format is NULL", raw(cf_stream) == NULL);
    d.refuse = 0;
}

static void copies(void) {
    STGMEDIUM m = {0};
    HGLOBAL h = block_of(block_text, sizeof block_text), copy = OleDuplicateData(h, cf_block, 0);
    check("a copied block", copy && copy != h && block_is(copy, block_text));
    copy = OleDuplicateData(h, CF_TEXT, GMEM_FIXED);
    // GMEM_FIXED is 0, which asks for the default: a moveable block.
    // Only such a one counts its locks.
    check("a copy with no flags", copy && GlobalLock(copy) && (GlobalFlags(copy) & GMEM_LOCKCOUNT) == 1 && block_is(copy, block_text));
    check("a copy of nothing", OleDuplicateData(NULL, CF_TEXT, 0) == NULL);
    HBITMAP bits = CreateBitmap(3, 4, 1, 1, NULL), bits2 = OleDuplicateData(bits, CF_BITMAP, 0);
    BITMAP b = {0};
    check("a copied bitmap", bits2 && bits2 != bits && GetObjectW(bits2, sizeof b, &b) && b.bmWidth == 3 && b.bmHeight == 4);
    LOGPALETTE one = {0x300, 1, {{1, 2, 3, 0}}};
    PALETTEENTRY entry = {0};
    HPALETTE p = CreatePalette(&one), p2 = OleDuplicateData(p, CF_PALETTE, 0);
    check("a copied palette", p2 && p2 != p && GetPaletteEntries(p2, 0, 1, &entry) == 1 && entry.peGreen == 2);
    m.tymed = TYMED_GDI;
    m.hBitmap = bits2;
    m.pUnkForRelease = NULL;
    ReleaseStgMedium(&m);
    check("ReleaseStgMedium deletes a bitmap", GetObjectW(bits2, sizeof b, &b) == 0);
}

/// OLE ends with the object still there: it is not released, and its data is
/// gone with OLE's window.
static void end(void) {
    OleUninitialize();
    check("OleUninitialize does not release the object", d.refs > 1);
    check("its data is gone", !raw(cf_block));
}

int main(void) {
    data_formats();
    part("before", before);
    OleInitialize(NULL);
    part("set-and-read", set_and_read);
    part("replaced", replaced);
    part("plain", plain);
    part("raw-storage", raw_storage);
    part("held", held);
    part("copies", copies);
    part("end", end);
    return finish();
}
