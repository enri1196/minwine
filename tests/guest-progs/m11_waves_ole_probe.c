// level: crt
// cflags: -fms-extensions -D_WIN32_WINNT=0x0A00 -Wno-format
// link: ole32 user32 uuid
//
// Observation only (M11): what ole32 does where D1318 and D1319 infer, or know
// it from Wine alone. It checks nothing, writes files only in its own folder,
// and registers nothing.
//
// The questions, the ones a wrong answer hurts most first:
//   sharing     which second opening of a compound file the first one allows
//   priority    a commit while someone has the file open with STGM_PRIORITY
//   elements    streams and storages opened with another sharing than exclusive
//   other-file  creating over a file that is no compound file
//   streams     what SetSize puts in, how deep snbExclude goes, which names are
//               equal, a class from a stream that is too short, NULLs
//   propsets    the modes of property sets, their bytes, names and limits
//   monikers    anti-monikers, files that are not there, comparison data, hashes
//   calls       the small functions without an apartment, in an STA and an MTA
//   embed       an object of a class nobody registered; a link without a source
//   clipboard   the clipboard window's class, the wrapper's refusals
#define COBJMACROS
#include "m11_waves.h"
#include <ole2.h>
#include <propidl.h>

/// The HRESULT, and the end of the line.
#define HL(name, expr) XL(name, expr)
#define H(name, expr) X(name, expr)

static const GUID some = {0x5a1d2c30, 0x7b41, 0x4e0f, {0x9a, 0x11, 0x22, 0x33, 0x44, 0x55, 0x66, 0x77}};
static const GUID user_defined = {0xD5CDD505, 0x2E9C, 0x101B, {0x93, 0x97, 0x08, 0x00, 0x2B, 0x2C, 0xF9, 0xAE}};
static const GUID doc_summary = {0xD5CDD502, 0x2E9C, 0x101B, {0x93, 0x97, 0x08, 0x00, 0x2B, 0x2C, 0xF9, 0xAE}};
static const GUID std_link = {0x300, 0, 0, {0xC0, 0, 0, 0, 0, 0, 0, 0x46}};

#define RW_ALONE (STGM_READWRITE | STGM_SHARE_EXCLUSIVE)

static IStorage *new_storage(const WCHAR *name) {
    IStorage *s = NULL;
    HRESULT hr = StgCreateDocfile(name, STGM_CREATE | RW_ALONE, 0, &s);
    if (hr)
        printf("(no storage, %lx)\n", hr);
    return s;
}
static IStream *new_stream(IStorage *s, const WCHAR *name, const void *bytes, ULONG n) {
    IStream *t = NULL;
    if (IStorage_CreateStream(s, name, STGM_CREATE | RW_ALONE, 0, 0, &t))
        return NULL;
    if (n)
        IStream_Write(t, bytes, n, NULL);
    return t;
}
static void elements_of(IStorage *s, int depth) {
    IEnumSTATSTG *e = NULL;
    STATSTG st;
    if (IStorage_EnumElements(s, 0, NULL, 0, &e))
        return;
    while (IEnumSTATSTG_Next(e, 1, &st, NULL) == S_OK) {
        printf("%*s  ", 2 * depth, "");
        put_w(st.pwcsName, -1);
        printf(" type %lu, %lu bytes\n", st.type, st.type == STGTY_STREAM ? st.cbSize.LowPart : 0);
        IStorage *in = NULL;
        if (st.type == STGTY_STORAGE && !IStorage_OpenStorage(s, st.pwcsName, NULL, STGM_READ | STGM_SHARE_EXCLUSIVE, NULL, 0, &in)) {
            elements_of(in, depth + 1);
            IStorage_Release(in);
        }
        CoTaskMemFree(st.pwcsName);
    }
    IEnumSTATSTG_Release(e);
}
static void bytes_of(IStream *t, int most) {
    BYTE b[1024];
    ULONG n = 0;
    LARGE_INTEGER zero = {0};
    IStream_Seek(t, zero, STREAM_SEEK_SET, NULL);
    IStream_Read(t, b, most, &n);
    printf("  %lu bytes:", n);
    for (ULONG i = 0; i < n; i++)
        printf("%s%02x", i % 32 ? " " : "\n    ", b[i]);
    printf("\n");
}

// ---------------------------------------------------------------- files

static const struct {
    const char *name;
    DWORD mode;
} opens[] = {
    {"direct RW alone", RW_ALONE},
    {"direct R alone", STGM_READ | STGM_SHARE_EXCLUSIVE},
    {"direct R deny write", STGM_READ | STGM_SHARE_DENY_WRITE},
    {"direct R deny none", STGM_READ | STGM_SHARE_DENY_NONE},
    {"transacted RW alone", STGM_TRANSACTED | RW_ALONE},
    {"transacted RW deny write", STGM_TRANSACTED | STGM_READWRITE | STGM_SHARE_DENY_WRITE},
    {"transacted RW deny read", STGM_TRANSACTED | STGM_READWRITE | STGM_SHARE_DENY_READ},
    {"transacted RW deny none", STGM_TRANSACTED | STGM_READWRITE | STGM_SHARE_DENY_NONE},
    {"transacted R alone", STGM_TRANSACTED | STGM_READ | STGM_SHARE_EXCLUSIVE},
    {"transacted R deny write", STGM_TRANSACTED | STGM_READ | STGM_SHARE_DENY_WRITE},
    {"transacted R deny none", STGM_TRANSACTED | STGM_READ | STGM_SHARE_DENY_NONE},
    {"priority R", STGM_PRIORITY | STGM_READ | STGM_SHARE_DENY_NONE},
    {"single writer", STGM_DIRECT_SWMR | STGM_READWRITE | STGM_SHARE_DENY_WRITE},
    {"its reader", STGM_DIRECT_SWMR | STGM_READ | STGM_SHARE_DENY_NONE},
};
static void sharing(void) {
    IStorage *s = new_storage(L"f");
    if (!s)
        return;
    IStorage_Release(s);
    printf("the second openings, in this order:");
    for (int i = 0; i < COUNT(opens); i++)
        printf(" %s%s", opens[i].name, i + 1 < COUNT(opens) ? "," : "; then CreateFile to read, to write, to read and write, all shared\n");
    for (int i = 0; i < COUNT(opens); i++) {
        IStorage *a = NULL;
        H(opens[i].name, StgOpenStorage(L"f", NULL, opens[i].mode, NULL, 0, &a));
        printf(":");
        for (int k = 0; a && k < COUNT(opens); k++) {
            IStorage *b = NULL;
            HRESULT hr = StgOpenStorage(L"f", NULL, opens[k].mode, NULL, 0, &b);
            printf(" %lx", hr);
            if (b)
                IStorage_Release(b);
        }
        for (int k = 1; a && k < 4; k++) {
            HANDLE h = CreateFileA("f", (k & 1 ? GENERIC_READ : 0) | (k & 2 ? GENERIC_WRITE : 0), 7, NULL, OPEN_EXISTING, 0, NULL);
            printf(" %lu", h == INVALID_HANDLE_VALUE ? GetLastError() : 0);
            if (h != INVALID_HANDLE_VALUE)
                CloseHandle(h);
        }
        printf("\n");
        if (a)
            IStorage_Release(a);
    }
}

static void priority(void) {
    IStorage *s = new_storage(L"f"), *p = NULL, *a = NULL, *b = NULL;
    IStream *t;
    if (!s)
        return;
    IStorage_Release(s);
    HL("the writer", StgOpenStorage(L"f", NULL, STGM_TRANSACTED | STGM_READWRITE | STGM_SHARE_DENY_NONE, NULL, 0, &a));
    HL("the priority opening", StgOpenStorage(L"f", NULL, STGM_PRIORITY | STGM_READ | STGM_SHARE_DENY_NONE, NULL, 0, &p));
    HL("a second priority opening", StgOpenStorage(L"f", NULL, STGM_PRIORITY | STGM_READ | STGM_SHARE_DENY_NONE, NULL, 0, &b));
    if (b)
        IStorage_Release(b);
    if (!a)
        return;
    if ((t = new_stream(a, L"one", "1", 1)))
        IStream_Release(t);
    HL("the writer's commit", IStorage_Commit(a, STGC_DEFAULT));
    if (p) {
        HL("the priority opening released", IStorage_Release(p));
        HL("the commit once more", IStorage_Commit(a, STGC_DEFAULT));
    }
    HL("another writer", StgOpenStorage(L"f", NULL, STGM_TRANSACTED | STGM_READWRITE | STGM_SHARE_DENY_NONE, NULL, 0, &b));
    if (b) {
        if ((t = new_stream(a, L"two", "2", 1)))
            IStream_Release(t);
        if ((t = new_stream(b, L"three", "3", 1)))
            IStream_Release(t);
        HL("the first commits, only if current", IStorage_Commit(a, STGC_ONLYIFCURRENT));
        HL("the other commits, only if current", IStorage_Commit(b, STGC_ONLYIFCURRENT));
        HL("the other commits", IStorage_Commit(b, STGC_DEFAULT));
        IStorage_Release(b);
    }
    IStorage_Release(a);
    if (!StgOpenStorage(L"f", NULL, STGM_READ | STGM_SHARE_DENY_WRITE, NULL, 0, &a)) {
        printf("the file has\n");
        elements_of(a, 0);
        IStorage_Release(a);
    }
}

static void elements(void) {
    static const DWORD modes[] = {STGM_READ, STGM_READWRITE, STGM_READ | STGM_SHARE_DENY_NONE, STGM_READWRITE | STGM_SHARE_DENY_NONE, STGM_READ | STGM_SHARE_DENY_WRITE, STGM_READWRITE | STGM_SHARE_DENY_WRITE,
                                  STGM_READ | STGM_SHARE_DENY_READ, STGM_READ | STGM_SHARE_EXCLUSIVE, STGM_WRITE | STGM_SHARE_EXCLUSIVE, RW_ALONE, STGM_TRANSACTED | RW_ALONE,
                                  STGM_TRANSACTED | STGM_READWRITE | STGM_SHARE_DENY_NONE, STGM_PRIORITY | STGM_READ, STGM_DELETEONRELEASE | RW_ALONE, STGM_SIMPLE | RW_ALONE, STGM_CONVERT | RW_ALONE, STGM_FAILIFTHERE | RW_ALONE};
    for (int kind = 0; kind < 3; kind++) {
        IStorage *root = NULL, *g = NULL;
        IStream *t;
        if (kind < 2) {
            printf("-- in a %s storage\n", kind ? "transacted" : "direct");
            HL("the storage", StgCreateDocfile(L"f", STGM_CREATE | RW_ALONE | (kind ? STGM_TRANSACTED : 0), 0, &root));
        } else {
            printf("-- in a direct storage to read, deny write\n");
            HL("the storage", StgOpenStorage(L"f", NULL, STGM_READ | STGM_SHARE_DENY_WRITE, NULL, 0, &root));
        }
        if (!root)
            continue;
        if (kind < 2) {
            if ((t = new_stream(root, L"t", "abc", 3)))
                IStream_Release(t);
            if (!IStorage_CreateStorage(root, L"g", STGM_CREATE | RW_ALONE, 0, 0, &g))
                IStorage_Release(g);
            IStorage_Commit(root, 0);
        }
        for (int i = 0; i < COUNT(modes); i++) {
            WCHAR name[8];
            wsprintfW(name, L"n%d", i);
            printf("mode %lx: ", modes[i]);
            t = NULL;
            H("OpenStream", IStorage_OpenStream(root, L"t", NULL, modes[i], 0, &t));
            if (t)
                IStream_Release(t);
            t = NULL;
            H(", CreateStream", IStorage_CreateStream(root, name, modes[i], 0, 0, &t));
            if (t)
                IStream_Release(t);
            g = NULL;
            H(", OpenStorage", IStorage_OpenStorage(root, L"g", NULL, modes[i], NULL, 0, &g));
            if (g)
                IStorage_Release(g);
            g = NULL;
            name[0] = 'm';
            HL(", CreateStorage", IStorage_CreateStorage(root, name, modes[i], 0, 0, &g));
            if (g)
                IStorage_Release(g);
        }
        IStream *a = NULL, *b = NULL;
        HL("a stream", IStorage_OpenStream(root, L"t", NULL, STGM_READ | STGM_SHARE_EXCLUSIVE, 0, &a));
        HL("the same while it is open", IStorage_OpenStream(root, L"t", NULL, STGM_READ | STGM_SHARE_EXCLUSIVE, 0, &b));
        if (a)
            IStream_Release(a);
        if (b)
            IStream_Release(b);
        IStorage_Release(root);
    }
}

static void other_file(void) {
    static const struct {
        const char *name;
        DWORD mode;
    } ways[] = {{"to create, no STGM_CREATE", RW_ALONE}, {"the same, transacted", STGM_TRANSACTED | RW_ALONE}, {"STGM_CONVERT", STGM_CONVERT | RW_ALONE}, {"STGM_CREATE", STGM_CREATE | RW_ALONE}};
    static const char *const kinds[] = {"text", "an empty file", "a compound file", "the header's first 8 bytes"};
    static const BYTE magic[] = {0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1};
    for (int kind = 0; kind < COUNT(kinds); kind++)
        for (int w = 0; w < COUNT(ways); w++) {
            IStorage *s = NULL;
            DWORD done;
            if (kind == 2) {
                if (!(s = new_storage(L"f")))
                    return;
                IStorage_Release(s);
            } else {
                HANDLE h = CreateFileA("f", GENERIC_WRITE, 0, NULL, CREATE_ALWAYS, 0, NULL);
                if (kind != 1)
                    WriteFile(h, kind ? (const void *)magic : "no storage", 8, &done, NULL);
                CloseHandle(h);
            }
            printf("%s, %s", kinds[kind], ways[w].name);
            H("", StgIsStorageFile(L"f"));
            s = NULL;
            H(", open", StgOpenStorage(L"f", NULL, RW_ALONE, NULL, 0, &s));
            if (s)
                IStorage_Release(s);
            s = NULL;
            HL(", create", StgCreateDocfile(L"f", ways[w].mode, 0, &s));
            if (s) {
                elements_of(s, 0);
                IStorage_Release(s);
            }
            // The same on bytes in memory.
            HGLOBAL g = GlobalAlloc(GMEM_MOVEABLE, kind == 1 ? 0 : 8);
            ILockBytes *b = NULL;
            if (kind == 2 || !g)
                continue;
            if (kind != 1) {
                memcpy(GlobalLock(g), kind ? (const void *)magic : "no storage", 8);
                GlobalUnlock(g);
            }
            if (CreateILockBytesOnHGlobal(g, TRUE, &b))
                continue;
            s = NULL;
            H("  on a byte array: is", StgIsStorageILockBytes(b));
            HL(", create", StgCreateDocfileOnILockBytes(b, ways[w].mode, 0, &s));
            if (s)
                IStorage_Release(s);
            ILockBytes_Release(b);
        }
}

static void streams(void) {
    IStorage *s = new_storage(L"f"), *d = NULL, *in = NULL;
    if (!s)
        return;
    IStream *t = new_stream(s, L"size", "abcdef", 6);
    ULARGE_INTEGER n;
    if (t) {
        n.QuadPart = 2;
        HL("SetSize 2", IStream_SetSize(t, n));
        n.QuadPart = 40;
        HL("SetSize 40", IStream_SetSize(t, n));
        bytes_of(t, 64);
        IStream_Release(t);
    }
    // Exclusion: x here and in the storage below.
    if (!IStorage_CreateStorage(s, L"below", STGM_CREATE | RW_ALONE, 0, 0, &in)) {
        if ((t = new_stream(in, L"x", "1", 1)))
            IStream_Release(t);
        if ((t = new_stream(in, L"y", "1", 1)))
            IStream_Release(t);
        IStorage_Release(in);
    }
    if ((t = new_stream(s, L"x", "1", 1)))
        IStream_Release(t);
    static LPOLESTR out[] = {L"X", NULL}, storage[] = {L"below", NULL};
    for (int i = 0; i < 2; i++)
        if ((d = new_storage(L"to"))) {
            HL(i ? "CopyTo without \"below\"" : "CopyTo without \"X\"", IStorage_CopyTo(s, 0, NULL, i ? storage : out, d));
            elements_of(d, 0);
            IStorage_Release(d);
        }
    // Names that differ in case beyond ASCII: 0 is that the second one is found.
    static const WCHAR pairs[][2] = {{'a', 'A'}, {0xE9, 0xC9}, {0xFF, 0x178}, {0xDF, 0x1E9E}, {0x131, 'I'}, {0x130, 'i'}, {0x1C6, 0x1C4}, {0x1C6, 0x1C5}, {0x3C3, 0x3A3}, {0x3C2, 0x3A3}, {0x436, 0x416}, {0x561, 0x531}, {0x10D0, 0x1C90},
                                     {0x17F, 'S'}, {0x212A, 'k'}, {0xB5, 0x39C}, {0x1E01, 0x1E00}, {0x24D0, 0x24B6}, {0xFF41, 0xFF21}, {0x2C61, 0x2C60}, {0xA641, 0xA640}, {0x1D79, 0xA77D}};
    for (int i = 0; i < COUNT(pairs); i++) {
        WCHAR a[] = {'c', pairs[i][0], 0}, b[] = {'c', pairs[i][1], 0};
        if (!(t = new_stream(s, a, "1", 1)))
            continue;
        IStream_Release(t);
        t = NULL;
        printf("%x is %x", pairs[i][0], pairs[i][1]);
        HL("", IStorage_OpenStream(s, b, NULL, RW_ALONE, 0, &t));
        if (t)
            IStream_Release(t);
        IStorage_DestroyElement(s, a);
    }
    CLSID c;
    FMTID f;
    WCHAR name[40] = L"";
    for (int i = 0; i < 2; i++)
        if ((t = new_stream(s, L"short", "12345", i ? 5 : 0))) {
            LARGE_INTEGER zero = {0};
            IStream_Seek(t, zero, STREAM_SEEK_SET, NULL);
            memset(&c, 0xEE, sizeof c);
            H(i ? "ReadClassStm of 5 bytes" : "ReadClassStm of nothing", ReadClassStm(t, &c));
            printf(" ");
            put_bytes(&c, 16);
            printf("\n");
            IStream_Release(t);
        }
    HL("GetConvertStg without \\1Ole", GetConvertStg(s));
    HL("SetConvertStg TRUE", SetConvertStg(s, TRUE));
    HL("GetConvertStg", GetConvertStg(s));
    t = NULL;
    HL("\\1Ole", IStorage_OpenStream(s, L"\1Ole", NULL, RW_ALONE, 0, &t));
    if (t) {
        bytes_of(t, 64);
        IStream_Release(t);
    }
    HL("WriteClassStg of NULL", WriteClassStg(s, NULL));
    HL("WriteClassStg to NULL", WriteClassStg(NULL, &some));
    HL("ReadClassStg of NULL", ReadClassStg(NULL, &c));
    HL("ReadClassStg to NULL", ReadClassStg(s, NULL));
    HL("PropStgNameToFmtId of NULL", PropStgNameToFmtId(NULL, &f));
    HL("PropStgNameToFmtId to NULL", PropStgNameToFmtId(L"\5SummaryInformation", NULL));
    HL("PropStgNameToFmtId of a bad name", PropStgNameToFmtId(L"nothing", &f));
    HL("FmtIdToPropStgName of NULL", FmtIdToPropStgName(NULL, name));
    HL("FmtIdToPropStgName to NULL", FmtIdToPropStgName(&some, NULL));
    IStorage_Release(s);
}

// ---------------------------------------------------------------- property sets

static void set_bytes(IStorage *s, const GUID *id) {
    WCHAR name[40] = L"";
    IStream *t = NULL;
    FmtIdToPropStgName(id, name);
    HL("  its stream", IStorage_OpenStream(s, name, NULL, STGM_READ | STGM_SHARE_EXCLUSIVE, 0, &t));
    if (t) {
        bytes_of(t, 800);
        IStream_Release(t);
    }
}
static void propsets(void) {
    IStorage *s = new_storage(L"f");
    IPropertySetStorage *sets = NULL;
    if (!s || IStorage_QueryInterface(s, &IID_IPropertySetStorage, (void **)&sets))
        return;
    IPropertyStorage *p = NULL;
    static const DWORD modes[] = {STGM_READ | STGM_SHARE_EXCLUSIVE, STGM_WRITE | STGM_SHARE_EXCLUSIVE, STGM_READWRITE, STGM_READWRITE | STGM_SHARE_DENY_NONE, RW_ALONE, STGM_TRANSACTED | RW_ALONE, STGM_DELETEONRELEASE | RW_ALONE};
    for (int i = 0; i < COUNT(modes); i++)
        for (int kind = 0; kind < 2; kind++) {
            printf("mode %lx, %s: ", modes[i], kind ? "not simple" : "simple");
            p = NULL;
            H("Create", IPropertySetStorage_Create(sets, &some, NULL, kind ? PROPSETFLAG_NONSIMPLE : 0, STGM_CREATE | modes[i], &p));
            if (p)
                IPropertyStorage_Release(p);
            IPropertySetStorage_Delete(sets, &some);
            p = NULL;
            if (!IPropertySetStorage_Create(sets, &some, NULL, kind ? PROPSETFLAG_NONSIMPLE : 0, STGM_CREATE | RW_ALONE, &p))
                IPropertyStorage_Release(p);
            p = NULL;
            HL(", Open", IPropertySetStorage_Open(sets, &some, modes[i], &p));
            if (p)
                IPropertyStorage_Release(p);
            IPropertySetStorage_Delete(sets, &some);
        }
    // The bytes of a set with strings and vectors of them.
    static const struct {
        const char *name;
        DWORD flags;
    } kinds[] = {{"Unicode", PROPSETFLAG_DEFAULT}, {"ANSI", PROPSETFLAG_ANSI}, {"case-sensitive", PROPSETFLAG_CASE_SENSITIVE}};
    for (int k = 0; k < COUNT(kinds); k++) {
        printf("-- a set, %s\n", kinds[k].name);
        p = NULL;
        HL("Create", IPropertySetStorage_Create(sets, &some, NULL, kinds[k].flags, STGM_CREATE | RW_ALONE, &p));
        if (!p)
            continue;
        LPSTR narrow[] = {"a", "bcd", "efghi"};
        LPWSTR wide[] = {L"a", L"bcd"};
        PROPSPEC spec[5];
        PROPVARIANT v[5];
        memset(v, 0, sizeof v);
        for (int i = 0; i < 5; i++)
            spec[i].ulKind = PRSPEC_PROPID, spec[i].propid = 2 + i;
        v[0].vt = VT_VECTOR | VT_LPSTR, v[0].calpstr.cElems = 3, v[0].calpstr.pElems = narrow;
        v[1].vt = VT_VECTOR | VT_LPWSTR, v[1].calpwstr.cElems = 2, v[1].calpwstr.pElems = wide;
        v[2].vt = VT_LPSTR, v[2].pszVal = "hello";
        v[3].vt = VT_LPWSTR, v[3].pwszVal = L"hell";
        v[4].vt = VT_I2, v[4].iVal = 0x1234;
        HL("WriteMultiple", IPropertyStorage_WriteMultiple(p, 5, spec, v, 2));
        // Names: by name, the numbers they get, one that is deleted.
        static LPOLESTR const names[] = {L"first", L"second"};
        for (int i = 0; i < 2; i++)
            spec[i].ulKind = PRSPEC_LPWSTR, spec[i].lpwstr = names[i], v[i].vt = VT_I4, v[i].lVal = i + 1;
        HL("two names, from 100", IPropertyStorage_WriteMultiple(p, 2, spec, v, 100));
        HL("Commit", IPropertyStorage_Commit(p, STGC_DEFAULT));
        IPropertyStorage_Release(p);
        set_bytes(s, &some);
        p = NULL;
        HL("Open", IPropertySetStorage_Open(sets, &some, RW_ALONE, &p));
        if (!p)
            continue;
        PROPSPEC by = {.ulKind = PRSPEC_PROPID, .propid = 100};
        HL("DeleteMultiple 100", IPropertyStorage_DeleteMultiple(p, 1, &by));
        PROPID ids[2] = {100, 101};
        LPOLESTR got[2] = {NULL, NULL};
        H("ReadPropertyNames 100, 101", IPropertyStorage_ReadPropertyNames(p, 2, ids, got));
        for (int i = 0; i < 2; i++) {
            printf(" ");
            got[i] ? put_w(got[i], -1) : (void)printf("NULL");
        }
        printf("\n");
        static const PROPID firsts[] = {0, 1, 2, 0x7FFFFFFF, 0x80000000, 0xFFFFFFFF};
        for (int i = 0; i < COUNT(firsts); i++) {
            WCHAR name[16];
            wsprintfW(name, L"n%d", i);
            by.ulKind = PRSPEC_LPWSTR, by.lpwstr = name;
            printf("propidNameFirst %lx", firsts[i]);
            HL("", IPropertyStorage_WriteMultiple(p, 1, &by, v, firsts[i]));
        }
        for (int i = 254; i < 260; i++) {
            WCHAR name[300];
            for (int c = 0; c < i; c++)
                name[c] = 'n';
            name[i] = 0;
            by.ulKind = PRSPEC_LPWSTR, by.lpwstr = name;
            printf("a name of %d units", i);
            HL("", IPropertyStorage_WriteMultiple(p, 1, &by, v, 200));
        }
        IPropertyStorage_Release(p);
        HL("Delete", IPropertySetStorage_Delete(sets, &some));
    }
    printf("-- sizes\n");
    static const ULONG sizes[] = {1 << 18, 1 << 20, (1 << 20) + 4096, 1 << 22};
    BYTE *blob = calloc(1, 1 << 22);
    for (int i = 0; blob && i < COUNT(sizes); i++) {
        PROPSPEC by = {.ulKind = PRSPEC_PROPID, .propid = 2};
        PROPVARIANT v = {0};
        v.vt = VT_BLOB, v.blob.cbSize = sizes[i], v.blob.pBlobData = blob;
        p = NULL;
        if (IPropertySetStorage_Create(sets, &some, NULL, 0, STGM_CREATE | RW_ALONE, &p))
            continue;
        printf("%lu bytes: ", sizes[i]);
        H("WriteMultiple", IPropertyStorage_WriteMultiple(p, 1, &by, &v, 2));
        HL(", Commit", IPropertyStorage_Commit(p, 0));
        IPropertyStorage_Release(p);
    }
    IPropertySetStorage_Delete(sets, &some);
    printf("-- the user's own properties without a summary\n");
    p = NULL;
    HL("Create", IPropertySetStorage_Create(sets, &user_defined, NULL, PROPSETFLAG_ANSI, STGM_CREATE | RW_ALONE, &p));
    if (p)
        IPropertyStorage_Release(p);
    elements_of(s, 0);
    set_bytes(s, &doc_summary);
    p = NULL;
    HL("the summary", IPropertySetStorage_Open(sets, &doc_summary, STGM_READ | STGM_SHARE_EXCLUSIVE, &p));
    if (p)
        IPropertyStorage_Release(p);
    IPropertySetStorage_Release(sets);
    IStorage_Release(s);
}

// ---------------------------------------------------------------- monikers

static void moniker(const char *name, IMoniker *m) {
    IROTData *r = NULL;
    BYTE b[256];
    ULONG n = 0;
    DWORD hash = 0;
    printf("%s: ", name);
    if (!m) {
        printf("none\n");
        return;
    }
    H("Hash", IMoniker_Hash(m, &hash));
    printf(" %lx, ", hash);
    HRESULT hr = IMoniker_QueryInterface(m, &IID_IROTData, (void **)&r);
    if (hr) {
        printf("no IROTData, %lx\n", hr);
        return;
    }
    H("comparison data", IROTData_GetComparisonData(r, b, sizeof b, &n));
    printf(", %lu bytes ", n);
    put_bytes(b, n < sizeof b ? n : sizeof b);
    n = 0;
    HL("; with room for 4", IROTData_GetComparisonData(r, b, 4, &n));
    IROTData_Release(r);
}
static void monikers(void) {
    IMoniker *anti = NULL, *two = NULL, *inverse = NULL, *file = NULL, *upper = NULL, *path = NULL, *item = NULL, *both = NULL, *class = NULL;
    IBindCtx *ctx = NULL;
    void *o = NULL;
    CoInitialize(NULL);
    CreateBindCtx(0, &ctx);
    HL("CreateAntiMoniker", CreateAntiMoniker(&anti));
    HL("CreateFileMoniker", CreateFileMoniker(L"gone.txt", &file));
    HL("in capitals", CreateFileMoniker(L"GONE.TXT", &upper));
    HL("of three parts", CreateFileMoniker(L"a\\b\\gone.txt", &path));
    HL("CreateItemMoniker", CreateItemMoniker(L"!", L"Item", &item));
    HL("CreateClassMoniker", CreateClassMoniker(&some, &class));
    if (!ctx || !anti || !file || !upper || !path || !item || !class)
        return;
    HL("file and item", CreateGenericComposite(file, item, &both));
    HL("two anti-monikers", IMoniker_ComposeWith(anti, anti, FALSE, &two));
    if (both)
        HL("the composite's inverse", IMoniker_Inverse(both, &inverse));
    moniker("anti", anti);
    moniker("two anti", two);
    moniker("the inverse", inverse);
    moniker("file", file);
    moniker("file in capitals", upper);
    moniker("file of three parts", path);
    moniker("item", item);
    moniker("class", class);
    moniker("composite", both);
    HL("the file is the one in capitals", IMoniker_IsEqual(file, upper));
    if (two)
        HL("one anti is two", IMoniker_IsEqual(anti, two));
    if (inverse) {
        HL("one anti is the inverse", IMoniker_IsEqual(anti, inverse));
        if (two)
            HL("two anti are the inverse", IMoniker_IsEqual(two, inverse));
    }
    FILETIME ft;
    HL("a missing file: BindToObject", IMoniker_BindToObject(file, ctx, NULL, &IID_IUnknown, &o));
    HL("BindToStorage", IMoniker_BindToStorage(file, ctx, NULL, &IID_IStorage, &o));
    HL("GetTimeOfLastChange", IMoniker_GetTimeOfLastChange(file, ctx, NULL, &ft));
    HL("IsRunning", IMoniker_IsRunning(file, ctx, NULL, NULL));
    HANDLE h = CreateFileA("there.txt", GENERIC_WRITE, 0, NULL, CREATE_ALWAYS, 0, NULL);
    CloseHandle(h);
    CLSID c;
    HL("GetClassFile, missing", GetClassFile(L"gone.txt", &c));
    HL("GetClassFile, empty", GetClassFile(L"there.txt", &c));
    static const WCHAR *const texts[] = {L"gone.txt", L"there.txt", L"there.txt!Item", L"there.txt more", L"there.txt\\more", L"there.txt!A!B", L"clsid:5a1d2c30-7b41-4e0f-9a11-223344556677:",
                                         L"clsid:nonsense", L"!Item", L"",
                                         // Last, as looking for a class may take long.
                                         L"@Minwine.Nobody!x", L"Minwine.Nobody:x"};
    for (int i = 0; i < COUNT(texts); i++) {
        ULONG eaten = 0xEE;
        IMoniker *m = NULL;
        printf("MkParseDisplayName ");
        put_w(texts[i], -1);
        H("", MkParseDisplayName(ctx, texts[i], &eaten, &m));
        printf(" %lu", eaten);
        DWORD kind = 0xEE;
        if (m) {
            IMoniker_IsSystemMoniker(m, &kind);
            IMoniker_Release(m);
            printf(", system moniker %lu", kind);
        }
        printf("\n");
    }
}

// ---------------------------------------------------------------- calls

static void calls(void) {
    static const char *const states[] = {"no apartment", "STA", "MTA"};
    printf("-- %s\n", states[which]);
    if (which)
        HL("CoInitializeEx", CoInitializeEx(NULL, which == 1 ? COINIT_APARTMENTTHREADED : COINIT_MULTITHREADED));
    HL("CoTestCancel", CoTestCancel());
    HL("CoDisableCallCancellation, never enabled", CoDisableCallCancellation(NULL));
    HL("CoEnableCallCancellation", CoEnableCallCancellation(NULL));
    HL("CoCancelCall of itself", CoCancelCall(0, 0));
    HL("CoTestCancel", CoTestCancel());
    HL("CoDisableCallCancellation", CoDisableCallCancellation(NULL));
    HL("CoDisableCallCancellation once more", CoDisableCallCancellation(NULL));
    IStream *t = NULL;
    CreateStreamOnHGlobal(NULL, TRUE, &t);
    HL("CoLockObjectExternal, unlock without a lock", CoLockObjectExternal((IUnknown *)t, FALSE, FALSE));
    HL("CoLockObjectExternal, lock", CoLockObjectExternal((IUnknown *)t, TRUE, FALSE));
    HL("CoLockObjectExternal, unlock", CoLockObjectExternal((IUnknown *)t, FALSE, TRUE));
    HL("CoLockObjectExternal, unlock again", CoLockObjectExternal((IUnknown *)t, FALSE, TRUE));
    IMessageFilter *old = (void *)1;
    H("CoRegisterMessageFilter", CoRegisterMessageFilter(NULL, &old));
    printf(", the old one %s\n", old == NULL ? "NULL" : old == (void *)1 ? "not written" : "there is one");
    PL("CoIsHandlerConnected of NULL", CoIsHandlerConnected(NULL));
    PL("CoIsHandlerConnected of an object", CoIsHandlerConnected((IUnknown *)t));
    static const struct {
        const char *name;
        const IID *id;
    } ids[] = {{"IUnknown", &IID_IUnknown}, {"IClassFactory", &IID_IClassFactory}, {"IStream", &IID_IStream}, {"IMarshal", &IID_IMarshal}, {"IDispatch", &IID_IDispatch}, {"IOleObject", &IID_IOleObject}, {"IDataObject", &IID_IDataObject}, {"IPersist", &IID_IPersist},
               {"an unknown one", &some}};
    for (int i = 0; i < COUNT(ids); i++) {
        CLSID c;
        memset(&c, 0xEE, sizeof c);
        printf("CoGetPSClsid of %s", ids[i].name);
        H("", CoGetPSClsid(ids[i].id, &c));
        printf(" ");
        put_bytes(&c, 16);
        printf("\n");
    }
}

// ---------------------------------------------------------------- objects

static void embed(void) {
    HL("OleInitialize", OleInitialize(NULL));
    IStorage *s = new_storage(L"f");
    if (!s)
        return;
    IOleObject *o = NULL;
    HL("OleCreate, class nobody registered, OLERENDER_NONE", OleCreate(&some, &IID_IOleObject, OLERENDER_NONE, NULL, NULL, s, (void **)&o));
    if (o)
        IOleObject_Release(o);
    o = NULL;
    HL("OleCreate, OLERENDER_DRAW", OleCreate(&some, &IID_IOleObject, OLERENDER_DRAW, NULL, NULL, s, (void **)&o));
    if (o)
        IOleObject_Release(o);
    CLSID c;
    H("the storage's class", ReadClassStg(s, &c));
    printf(" ");
    put_bytes(&c, 16);
    printf("\n");
    elements_of(s, 0);
    WriteClassStg(s, &some);
    o = NULL;
    HL("OleLoad of it", OleLoad(s, &IID_IOleObject, NULL, (void **)&o));
    if (o)
        IOleObject_Release(o);
    o = NULL;
    HL("OleCreateDefaultHandler", OleCreateDefaultHandler(&some, NULL, &IID_IOleObject, (void **)&o));
    if (o) {
        RECT r = {0, 0, 10, 10};
        SIZEL size = {7, 7};
        LPOLESTR text = NULL;
        IRunnableObject *run = NULL;
        IPersistStorage *keep = NULL;
        IDataObject *data = NULL;
        FORMATETC f = {CF_TEXT, NULL, DVASPECT_CONTENT, -1, TYMED_HGLOBAL};
        STGMEDIUM m = {0};
        HL("DoVerb", IOleObject_DoVerb(o, OLEIVERB_SHOW, NULL, NULL, 0, NULL, &r));
        HL("Update", IOleObject_Update(o));
        HL("IsUpToDate", IOleObject_IsUpToDate(o));
        HL("GetExtent", IOleObject_GetExtent(o, DVASPECT_CONTENT, &size));
        HL("SetExtent", IOleObject_SetExtent(o, DVASPECT_CONTENT, &size));
        HL("GetUserType", IOleObject_GetUserType(o, USERCLASSTYPE_FULL, &text));
        HL("Close", IOleObject_Close(o, OLECLOSE_NOSAVE));
        if (!IOleObject_QueryInterface(o, &IID_IRunnableObject, (void **)&run)) {
            HL("Run", IRunnableObject_Run(run, NULL));
            PL("IsRunning", IRunnableObject_IsRunning(run));
        }
        if (!IOleObject_QueryInterface(o, &IID_IDataObject, (void **)&data))
            HL("GetData", IDataObject_GetData(data, &f, &m));
        if (!IOleObject_QueryInterface(o, &IID_IPersistStorage, (void **)&keep)) {
            HL("IsDirty", IPersistStorage_IsDirty(keep));
            HL("SaveCompleted(NULL) without Save", IPersistStorage_SaveCompleted(keep, NULL));
            HL("InitNew", IPersistStorage_InitNew(keep, s));
            HL("InitNew again", IPersistStorage_InitNew(keep, s));
            HL("HandsOffStorage", IPersistStorage_HandsOffStorage(keep));
            HL("Save after it", IPersistStorage_Save(keep, s, TRUE));
            HL("SaveCompleted(NULL) after it", IPersistStorage_SaveCompleted(keep, NULL));
            HL("SaveCompleted", IPersistStorage_SaveCompleted(keep, s));
        }
    }
    IOleAdviseHolder *holder = NULL;
    IEnumSTATDATA *e = (void *)1;
    HL("CreateOleAdviseHolder", CreateOleAdviseHolder(&holder));
    if (holder) {
        H("EnumAdvise", IOleAdviseHolder_EnumAdvise(holder, &e));
        printf(", %s\n", e == NULL ? "NULL" : e == (void *)1 ? "not written" : "one");
    }
    IOleLink *l = NULL;
    HL("a link object", CoCreateInstance(&std_link, NULL, CLSCTX_INPROC, &IID_IOleLink, (void **)&l));
    if (l) {
        IUnknown *u = NULL;
        IMoniker *m = NULL;
        LPOLESTR text = NULL;
        DWORD option = 0xEE;
        IBindCtx *ctx = NULL;
        CreateBindCtx(0, &ctx);
        H("GetUpdateOptions", IOleLink_GetUpdateOptions(l, &option));
        printf(" %lu\n", option);
        HL("GetSourceMoniker", IOleLink_GetSourceMoniker(l, &m));
        HL("GetSourceDisplayName", IOleLink_GetSourceDisplayName(l, &text));
        HL("GetBoundSource", IOleLink_GetBoundSource(l, &u));
        HL("BindToSource", IOleLink_BindToSource(l, 0, ctx));
        HL("BindIfRunning", IOleLink_BindIfRunning(l));
        HL("Update", IOleLink_Update(l, ctx));
        HL("SetSourceDisplayName of a missing file", IOleLink_SetSourceDisplayName(l, L"gone.txt"));
    }
}

static BOOL CALLBACK a_window(HWND w, LPARAM p) {
    char name[80];
    (void)p;
    GetClassNameA(w, name, sizeof name);
    printf("  a window of class ");
    put_a(name, -1);
    printf("\n");
    return TRUE;
}
/// The thread's windows: those of the desktop, then those for messages only.
static void windows_here(const char *when) {
    printf("%s\n", when);
    EnumThreadWindows(GetCurrentThreadId(), a_window, 0);
    HWND w = NULL;
    for (int i = 0; i < 1000 && (w = FindWindowExA(HWND_MESSAGE, w, NULL, NULL)); i++)
        if (GetWindowThreadProcessId(w, NULL) == GetCurrentThreadId())
            printf("  for messages:"), a_window(w, 0);
}
static void clipboard(void) {
    HL("OleInitialize", OleInitialize(NULL));
    windows_here("after OleInitialize");
    IDataObject *d = NULL, *got = NULL;
    IOleCache *cache = NULL;
    HL("CreateDataCache", CreateDataCache(NULL, &some, &IID_IDataObject, (void **)&d));
    if (!d)
        return;
    FORMATETC f = {CF_TEXT, NULL, DVASPECT_CONTENT, -1, TYMED_HGLOBAL};
    STGMEDIUM m = {.tymed = TYMED_HGLOBAL};
    DWORD c = 0;
    if (!IDataObject_QueryInterface(d, &IID_IOleCache, (void **)&cache)) {
        HL("Cache CF_TEXT", IOleCache_Cache(cache, &f, ADVF_NODATA, &c));
        m.hGlobal = GlobalAlloc(GMEM_MOVEABLE, 4);
        memcpy(GlobalLock(m.hGlobal), "abc", 4);
        GlobalUnlock(m.hGlobal);
        HL("SetData", IOleCache_SetData(cache, &f, &m, TRUE));
        f.cfFormat = CF_PRIVATEFIRST;
        HL("SetData for no entry", IOleCache_SetData(cache, &f, &m, FALSE));
        f.cfFormat = CF_TEXT;
    }
    HL("OleSetClipboard", OleSetClipboard(d));
    windows_here("after it");
    HWND w = GetClipboardOwner();
    printf("the clipboard's owner:\n");
    if (w)
        a_window(w, 0);
    // How long its record is and how many formats it names, not what is in it.
    if (OpenClipboard(NULL)) {
        char name[80];
        for (UINT k = 0; (k = EnumClipboardFormats(k));) {
            name[0] = 0;
            GetClipboardFormatNameA(k, name, sizeof name);
            if (k < 0xC000)
                printf("  format %u", k);
            printf("  ");
            put_a(name, -1);
            printf(", %lu bytes\n", (DWORD)GlobalSize(GetClipboardData(k)));
        }
        CloseClipboard();
    }
    HL("OleIsCurrentClipboard", OleIsCurrentClipboard(d));
    HL("OleGetClipboard", OleGetClipboard(&got));
    if (got) {
        printf("the object itself: %d\n", got == d);
        FORMATETC out;
        IEnumFORMATETC *e = NULL;
        m.tymed = TYMED_HGLOBAL;
        m.pUnkForRelease = NULL;
        m.hGlobal = GlobalAlloc(GMEM_MOVEABLE, 4);
        HL("the wrapper's QueryGetData", IDataObject_QueryGetData(got, &f));
        HL("its SetData", IDataObject_SetData(got, &f, &m, FALSE));
        HL("its DAdvise", IDataObject_DAdvise(got, &f, 0, NULL, &c));
        HL("its DUnadvise", IDataObject_DUnadvise(got, 1));
        HL("its GetCanonicalFormatEtc", IDataObject_GetCanonicalFormatEtc(got, &f, &out));
        HL("its EnumFormatEtc to set", IDataObject_EnumFormatEtc(got, DATADIR_SET, &e));
        e = NULL;
        HL("its EnumFormatEtc to get", IDataObject_EnumFormatEtc(got, DATADIR_GET, &e));
        while (e && IEnumFORMATETC_Next(e, 1, &out, NULL) == S_OK)
            printf("  format %u, aspect %lu, index %ld, media %lx\n", out.cfFormat < 0xC000 ? out.cfFormat : 0xC000, out.dwAspect, out.lindex, out.tymed);
        IDataObject_Release(got);
    }
    // Without a flush: what is left on the clipboard when OLE ends.
    OleUninitialize();
    printf("after OleUninitialize: text %d, formats %d\n", IsClipboardFormatAvailable(CF_TEXT), CountClipboardFormats());
    if (OpenClipboard(NULL)) {
        HANDLE h = GetClipboardData(CF_TEXT);
        char *text = h ? GlobalLock(h) : NULL;
        printf("the text: ");
        text ? put_a(text, 3) : (void)printf("none");
        printf("\n");
        EmptyClipboard();
        CloseClipboard();
    }
}

static const Section sections[] = {
    {"sharing", sharing, 0, 0},   {"priority", priority, 0, 0}, {"elements", elements, 0, 0}, {"other-file", other_file, 0, 0}, {"streams", streams, 0, 0},
    {"propsets", propsets, 0, 0}, {"monikers", monikers, 0, 0}, {"calls", calls, 3, 0},       {"embed", embed, 0, 0},           {"clipboard", clipboard, 0, 0},
};

int main(int argc, char **argv) {
    return main_of("m11_waves_ole", sections, COUNT(sections), argc, argv);
}
