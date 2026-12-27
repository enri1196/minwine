// level: crt
// link: ole32 advapi32 user32
//
// M11, D1319, self-checking: bind contexts, the running object table, the
// class of a file, display names, objects made from files and storages, and
// what the registry says of a class. The classes it registers are its own,
// and are gone when it ends. What D1403 corrected is what native run r1
// (51923981536, docs/m11-evidence/base-api-waves/r1) shows. Windows ended the
// program there after `CoGetInstanceFromIStorage`, which refuses a MULTI_QI
// whose pItf is not NULL. Native run r2 (52106714478, D1419) confirms the
// rest, `registry` included, but for the lines marked "minwine's own": no
// pattern of the machine's was found there either, for a reason that is not
// known, and Ole32DllGetClassObject, which is not documented, gave an object
// for a class that is not ole32's.
#include "m11_b_p14.h"
#include "m11_b_p14_thing.h"

// No import library has it.
typedef HRESULT(WINAPI *GetClass)(REFCLSID, REFIID, void **);

#define CLASS_KEY L"CLSID\\{7B1F0C55-0014-4A6E-9C01-0123456789AB}"
#define PATTERN L"FileType\\{7B1F0C55-0014-4A6E-9C01-0123456789AB}"
static const WCHAR class_text[] = L"{7B1F0C55-0014-4A6E-9C01-0123456789AB}";
static const CLSID other = {0x7b1f0c55, 0x15, 0x4a6e, {0x9c, 1, 1, 0x23, 0x45, 0x67, 0x89, 0xab}};

/// A value below HKEY_CURRENT_USER\Software\Classes.
static void put(const WCHAR *key, const WCHAR *value) {
    WCHAR path[256] = L"Software\\Classes\\";
    HKEY k;
    wcscat(path, key);
    if (RegCreateKeyExW(HKEY_CURRENT_USER, path, 0, NULL, 0, KEY_WRITE, NULL, &k, NULL)) return;
    RegSetValueExW(k, NULL, 0, REG_SZ, (const BYTE *)value, (DWORD)(2 * wcslen(value) + 2));
    RegCloseKey(k);
}
/// The same below HKEY_LOCAL_MACHINE.
static void put_machine(const WCHAR *key, const WCHAR *value) {
    WCHAR path[256] = L"Software\\Classes\\";
    HKEY k;
    wcscat(path, key);
    if (RegCreateKeyExW(HKEY_LOCAL_MACHINE, path, 0, NULL, 0, KEY_WRITE, NULL, &k, NULL)) return;
    RegSetValueExW(k, NULL, 0, REG_SZ, (const BYTE *)value, (DWORD)(2 * wcslen(value) + 2));
    RegCloseKey(k);
}
static void drop_key(const WCHAR *key) {
    WCHAR path[256] = L"Software\\Classes\\";
    wcscat(path, key);
    RegDeleteTreeW(HKEY_CURRENT_USER, path);
}

static void write_file(const WCHAR *path, const char *data, DWORD n) {
    HANDLE f = CreateFileW(path, GENERIC_WRITE, 0, NULL, CREATE_ALWAYS, 0, NULL);
    DWORD put;
    WriteFile(f, data, n, &put, NULL);
    CloseHandle(f);
}

static void contexts(void) {
    IBindCtx *c = (IBindCtx *)-1;
    IUnknown *u;
    BIND_OPTS2 o;
    Thing *t = new_thing();
    result("reserved", CreateBindCtx(1, &c), S_OK);
    DROP(c);
    result("no-out", CreateBindCtx(0, NULL), E_INVALIDARG);
    result("create", CreateBindCtx(0, &c), S_OK);
    memset(&o, 0x55, sizeof o);
    o.cbStruct = sizeof o;
    result("get-options", IBindCtx_GetBindOptions(c, (BIND_OPTS *)&o), S_OK);
    check("defaults", o.cbStruct == sizeof o && !o.grfFlags && o.grfMode == STGM_READWRITE && !o.dwTickCountDeadline);
    check("defaults-2", !o.dwTrackFlags && o.dwClassContext == CLSCTX_SERVER && o.locale == GetThreadLocale() && !o.pServerInfo);
    BIND_OPTS one = {sizeof one, BIND_JUSTTESTEXISTENCE, STGM_READ, 77};
    result("set-options", IBindCtx_SetBindOptions(c, &one), S_OK);
    result("get-again", IBindCtx_GetBindOptions(c, (BIND_OPTS *)&o), S_OK);
    check("options", o.grfFlags == BIND_JUSTTESTEXISTENCE && o.grfMode == STGM_READ && o.dwTickCountDeadline == 77);
    check("options-kept", o.dwClassContext == CLSCTX_SERVER);
    one.cbStruct = 400;
    result("options-too-long", IBindCtx_SetBindOptions(c, &one), E_INVALIDARG);

    result("param", IBindCtx_RegisterObjectParam(c, (LPOLESTR)L"minwine key", (IUnknown *)&t->file), S_OK);
    check("param-reference", refs(&t->file) == 2);
    result("get-param", IBindCtx_GetObjectParam(c, (LPOLESTR)L"minwine key", &u), S_OK);
    check("param-object", (void *)u == (void *)&t->file);
    DROP(u);
    result("no-param", IBindCtx_GetObjectParam(c, (LPOLESTR)L"other", &u), E_FAIL);
    check("no-param-null", !u);
    IEnumString *e = (IEnumString *)-1;
    result("enum-param", IBindCtx_EnumObjectParam(c, &e), E_NOTIMPL);
    check("enum-param-null", !e);
    result("revoke-param", IBindCtx_RevokeObjectParam(c, (LPOLESTR)L"minwine key"), S_OK);
    result("revoke-again", IBindCtx_RevokeObjectParam(c, (LPOLESTR)L"minwine key"), E_FAIL);
    result("bound", IBindCtx_RegisterObjectBound(c, (IUnknown *)&t->file), S_OK);
    result("bound-twice", IBindCtx_RegisterObjectBound(c, (IUnknown *)&t->file), S_OK);
    result("bound-null", IBindCtx_RegisterObjectBound(c, NULL), S_OK);
    check("bound-references", refs(&t->file) == 3);
    result("revoke-bound", IBindCtx_RevokeObjectBound(c, (IUnknown *)&t->file), S_OK);
    result("release-bound", IBindCtx_ReleaseBoundObjects(c), S_OK);
    result("not-bound", IBindCtx_RevokeObjectBound(c, (IUnknown *)&t->file), MK_E_NOTBOUND);
    check("all-released", refs(&t->file) == 1);
    IBindCtx_RegisterObjectBound(c, (IUnknown *)&t->file);
    IRunningObjectTable *r, *s;
    result("context-table", IBindCtx_GetRunningObjectTable(c, &r), S_OK);
    result("table", GetRunningObjectTable(0, &s), S_OK);
    check("one-table", r == s);
    DROP(r);
    DROP(s);
    result("table-reserved", GetRunningObjectTable(1, &s), S_OK);
    DROP(s);
    DROP(c);
    check("released-with-context", refs(&t->file) == 1);
    IPersistFile_Release(&t->file);
}

static void table(void) {
    IRunningObjectTable *r;
    IMoniker *m, *n;
    IUnknown *u;
    FILETIME a = {1, 2}, b;
    DWORD one, two, k;
    Thing *t = new_thing();
    GetRunningObjectTable(0, &r);
    CreateFileMoniker(L"c:\\nowhere\\unsaved.p14", &m);
    CreateFileMoniker(L"C:\\Nowhere\\Unsaved.P14", &n);
    result("not-running", IRunningObjectTable_IsRunning(r, m), S_FALSE);
    result("get-not-running", IRunningObjectTable_GetObject(r, m, &u), MK_E_UNAVAILABLE);
    check("get-null", !u);
    result("register", IRunningObjectTable_Register(r, ROTFLAGS_REGISTRATIONKEEPSALIVE, (IUnknown *)&t->file, m, &one), S_OK);
    check("cookie", one != 0);
    result("register-twice", IRunningObjectTable_Register(r, 1, (IUnknown *)&t->file, n, &two), MK_S_MONIKERALREADYREGISTERED);
    check("two-cookies", one != two);
    result("bad-flags", IRunningObjectTable_Register(r, 0x100, (IUnknown *)&t->file, m, &k), E_INVALIDARG);
    result("no-object", IRunningObjectTable_Register(r, 0, NULL, m, &k), E_INVALIDARG);
    result("running", IRunningObjectTable_IsRunning(r, n), S_OK);
    result("get", IRunningObjectTable_GetObject(r, n, &u), S_OK);
    check("the-object", (void *)u == (void *)&t->file);
    DROP(u);
    result("note-time", IRunningObjectTable_NoteChangeTime(r, one, &a), S_OK);
    result("get-time", IRunningObjectTable_GetTimeOfLastChange(r, m, &b), S_OK);
    check("time", !CompareFileTime(&a, &b));
    IBindCtx *c;
    CreateBindCtx(0, &c);
    result("moniker-time", IMoniker_GetTimeOfLastChange(m, c, NULL, &b), S_OK);
    check("table-time", !CompareFileTime(&a, &b));
    result("moniker-running", IMoniker_IsRunning(m, c, NULL, NULL), S_OK);
    result("bind-running", IMoniker_BindToObject(m, c, NULL, &IID_IOleItemContainer, (void **)&u), S_OK);
    DROP(u);
    // Its name is known though there is no file; the object parses the rest.
    ULONG eaten;
    IMoniker *p;
    result("parse-running", MkParseDisplayName(c, L"c:\\nowhere\\unsaved.p14!drawer!top", &eaten, &p), S_OK);
    check("parse-all", eaten == 33);
    LPOLESTR s;
    IMoniker_GetDisplayName(p, c, NULL, &s);
    check("parse-name", !wcscmp(s, L"c:\\nowhere\\unsaved.p14!drawer!top"));
    CoTaskMemFree(s);
    DROP(p);
    p = (IMoniker *)-1;
    // A name does not end before a `?`.
    check("parse-no-end", FAILED(MkParseDisplayName(c, L"c:\\nowhere\\unsaved.p14?rest", &eaten, &p)) && eaten == 0);
    check("  nothing", !p);
    DROP(p);
    DROP(c);
    IEnumMoniker *e;
    ULONG got = 0;
    IMoniker *all[8];
    result("enum", IRunningObjectTable_EnumRunning(r, &e), S_OK);
    IEnumMoniker_Next(e, 8, all, &got);
    check("enum-both", got == 2);
    for (ULONG i = 0; i < got; i++) IMoniker_Release(all[i]);
    DROP(e);
    result("revoke", IRunningObjectTable_Revoke(r, one), S_OK);
    result("still-running", IRunningObjectTable_IsRunning(r, m), S_OK);
    result("revoke-second", IRunningObjectTable_Revoke(r, two), S_OK);
    result("revoke-again", IRunningObjectTable_Revoke(r, two), E_INVALIDARG);
    result("stopped", IRunningObjectTable_IsRunning(r, m), S_FALSE);
    DROP(m);
    DROP(n);
    DROP(r);
    check("released", refs(&t->file) == 1);
    IPersistFile_Release(&t->file);
}

static void files(void) {
    CLSID c;
    DWORD cookie;
    const WCHAR *doc = temp_name(L"mwp14.mwp14x"), *shaped = temp_name(L"mwp14.dat"), *cab = temp_name(L"mwp14.stg");
    write_file(doc, "plain text", 10);
    write_file(shaped, "\xab\xcd\x12\x34 body \xfe\xfe", 12);
    put(L".mwp14x", L"Minwine.P14.Thing");
    put(L"Minwine.P14.Thing", L"P14 thing");
    put(L"Minwine.P14.Thing\\CLSID", class_text);
    result("missing-file", GetClassFile(L"c:\\no such\\file.txt", &c), MK_E_CANTOPENFILE);
    result("by-extension", GetClassFile(doc, &c), S_OK);
    check("extension-class", IsEqualCLSID(&c, &class_thing));
    result("no-class", GetClassFile(shaped, &c), MK_E_INVALIDEXTENSION);
    // A pattern of the user's is not looked at.
    put(PATTERN L"\\0", L"0, 4, FFFFFF00, ABCD1200");
    result("user-pattern", GetClassFile(shaped, &c), MK_E_INVALIDEXTENSION);
    drop_key(PATTERN);
    put_machine(PATTERN L"\\0", L"0, 4, FFFFFF00, ABCD1200");
    put_machine(PATTERN L"\\1", L"-2, 2, , FEFE");
    result("by-pattern (minwine's own)", GetClassFile(shaped, &c), S_OK);
    check("pattern-class (minwine's own)", IsEqualCLSID(&c, &class_thing));
    put_machine(PATTERN L"\\1", L"-2, 2, , FEFF");
    result("other-pattern", GetClassFile(shaped, &c), MK_E_INVALIDEXTENSION);
    RegDeleteTreeW(HKEY_LOCAL_MACHINE, L"Software\\Classes\\" PATTERN);
    IStorage *s;
    result("make-storage", StgCreateDocfile(cab, STGM_READWRITE | STGM_SHARE_EXCLUSIVE | STGM_CREATE, 0, &s), S_OK);
    WriteClassStg(s, &class_thing);
    DROP(s);
    result("by-storage", GetClassFile(cab, &c), S_OK);
    check("storage-class", IsEqualCLSID(&c, &class_thing));

    // Binding to a file makes its object and loads it.
    result("register-class", CoRegisterClassObject(&class_thing, (IUnknown *)&thing_factory, CLSCTX_INPROC_SERVER,
                                                   REGCLS_MULTIPLEUSE, &cookie), S_OK);
    IMoniker *m;
    IPersistFile *p;
    CreateFileMoniker(doc, &m);
    result("bind-file", BindMoniker(m, 0, &IID_IPersistFile, (void **)&p), S_OK);
    if (p) {
        check("loaded", !_wcsicmp(THING(p, file)->loaded, doc));
        check("loaded-mode", THING(p, file)->mode == STGM_READWRITE);
        DROP(p);
    }
    DROP(m);
    result("get-object", CoGetObject(doc, NULL, &IID_IPersistFile, (void **)&p), S_OK);
    if (p) DROP(p);
    result("get-nothing", CoGetObject(L"c:\\no such\\file.txt", NULL, &IID_IUnknown, (void **)&p), MK_E_CANTOPENFILE);
    check("get-null", !p);
    // It is the parsing that says so, of a full path and of one that begins
    // in the working folder (run r2).
    result("get-relative", CoGetObject(L"no such file.p14", NULL, &IID_IUnknown, (void **)&p), MK_E_SYNTAX);
    result("get-from-here", CoGetObject(L".\\no such file.p14", NULL, &IID_IUnknown, (void **)&p), MK_E_CANTOPENFILE);
    CreateFileMoniker(cab, &m);
    IBindCtx *b;
    CreateBindCtx(0, &b);
    // The mode of a new context has no sharing, which a storage must have.
    result("bind-default-mode", IMoniker_BindToStorage(m, b, NULL, &IID_IStorage, (void **)&s), STG_E_INVALIDFLAG);
    BIND_OPTS how = {sizeof how, 0, STGM_READWRITE | STGM_SHARE_EXCLUSIVE, 0};
    IBindCtx_SetBindOptions(b, &how);
    result("bind-storage", IMoniker_BindToStorage(m, b, NULL, &IID_IStorage, (void **)&s), S_OK);
    if (s) {
        ReadClassStg(s, &c);
        check("bound-storage", IsEqualCLSID(&c, &class_thing));
        DROP(s);
    }
    check("no-stream", FAILED(IMoniker_BindToStorage(m, b, NULL, &IID_IStream, (void **)&s)) && !s);
    FILETIME t;
    result("file-time", IMoniker_GetTimeOfLastChange(m, b, NULL, &t), S_OK);
    DROP(m);
    CreateFileMoniker(L"c:\\no such\\file.txt", &m);
    result("no-file-time", IMoniker_GetTimeOfLastChange(m, b, NULL, &t), MK_E_NOOBJECT);
    result("bind-no-file", IMoniker_BindToObject(m, b, NULL, &IID_IUnknown, (void **)&p), MK_E_CANTOPENFILE);
    DROP(m);
    // A class moniker binds to the class object.
    ULONG eaten;
    IClassFactory *f;
    result("parse-class", MkParseDisplayName(b, L"clsid:7b1f0c55-0014-4a6e-9c01-0123456789ab:", &eaten, &m), S_OK);
    result("bind-class", IMoniker_BindToObject(m, b, NULL, &IID_IClassFactory, (void **)&f), S_OK);
    check("the-factory", f == &thing_factory);
    result("class-running", IMoniker_IsRunning(m, b, NULL, NULL), E_NOTIMPL);
    result("class-time", IMoniker_GetTimeOfLastChange(m, b, NULL, &t), MK_E_UNAVAILABLE);
    DROP(m);
    result("parse-full", MkParseDisplayName(b, L"c:\\no such\\file.txt", &eaten, &m), MK_E_CANTOPENFILE);
    result("parse-from-here", MkParseDisplayName(b, L".\\no such file.p14", &eaten, &m), MK_E_CANTOPENFILE);
    result("parse-in-folder", MkParseDisplayName(b, L"no such\\file.p14", &eaten, &m), MK_E_SYNTAX);
    result("parse-relative", MkParseDisplayName(b, L"no such file.p14", &eaten, &m), MK_E_SYNTAX);
    result("parse-empty", MkParseDisplayName(b, L"", &eaten, &m), E_INVALIDARG);
    result("parse-no-progid", MkParseDisplayName(b, L"@No.Such.ProgID.P14!x", &eaten, &m), CO_E_CLASSSTRING);
    DROP(b);

    MULTI_QI q[2] = {{&IID_IPersistFile, NULL, 0}, {&IID_IDataObject, NULL, 0}};
    result("instance-from-file", CoGetInstanceFromFile(NULL, NULL, NULL, CLSCTX_INPROC_SERVER, STGM_READ, (OLECHAR *)doc, 2, q),
           CO_S_NOTALLINTERFACES);
    check("instance-results", q[0].hr == S_OK && q[0].pItf && q[1].hr == E_NOINTERFACE && !q[1].pItf);
    if (q[0].pItf) {
        check("instance-mode", THING(q[0].pItf, file)->mode == STGM_READ);
        DROP(q[0].pItf);
    }
    result("instance-no-file", CoGetInstanceFromFile(NULL, (CLSID *)&class_thing, NULL, CLSCTX_INPROC_SERVER, 0, NULL, 1, q), E_INVALIDARG);
    result("instance-no-interface", CoGetInstanceFromFile(NULL, (CLSID *)&class_thing, NULL, CLSCTX_INPROC_SERVER, 0, (OLECHAR *)doc, 1, q + 1),
           E_NOINTERFACE);
    StgOpenStorage(cab, NULL, STGM_READ | STGM_SHARE_EXCLUSIVE, NULL, 0, &s);
    // What is in pItf before the call must be NULL.
    MULTI_QI used = {&IID_IPersistStorage, (IUnknown *)&thing_factory, 0};
    result("instance-not-blank", CoGetInstanceFromIStorage(NULL, NULL, NULL, CLSCTX_INPROC_SERVER, s, 1, &used), E_INVALIDARG);
    q[0].pIID = &IID_IPersistStorage;
    result("instance-from-storage", CoGetInstanceFromIStorage(NULL, NULL, NULL, CLSCTX_INPROC_SERVER, s, 1, q), S_OK);
    if (q[0].pItf) {
        check("storage-loaded", IsEqualCLSID(&THING(q[0].pItf, storage)->storage_class, &class_thing));
        DROP(q[0].pItf);
    }
    DROP(s);
    CoRevokeClassObject(cookie);
    DeleteFileW(doc);
    DeleteFileW(shaped);
    DeleteFileW(cab);
    drop_key(L".mwp14x");
    check("things-released", things == 0);
}

static void registry(void) {
    CLSID c;
    LPOLESTR s;
    DWORD status;
    IEnumOLEVERB *v;
    IEnumFORMATETC *e;
    result("unknown-class", OleRegGetUserType(&other, USERCLASSTYPE_FULL, &s), REGDB_E_CLASSNOTREG);
    check("unknown-null", !s);
    result("unknown-treat", CoTreatAsClass(&other, &class_thing), REGDB_E_CLASSNOTREG);
    result("unknown-convert", OleGetAutoConvert(&other, &c), REGDB_E_CLASSNOTREG);
    check("unknown-other", !IsEqualCLSID(&c, &other));
    put(CLASS_KEY, L"Minwine P14 thing");
    result("full", OleRegGetUserType(&class_thing, USERCLASSTYPE_FULL, &s), S_OK);
    check("full-name", s && !wcscmp(s, L"Minwine P14 thing"));
    CoTaskMemFree(s);
    put(CLASS_KEY L"\\AuxUserType\\2", L"Thing");
    result("short", OleRegGetUserType(&class_thing, USERCLASSTYPE_SHORT, &s), S_OK);
    check("short-name", s && !wcscmp(s, L"Thing"));
    CoTaskMemFree(s);
    result("no-verbs", OleRegEnumVerbs(&class_thing, &v), OLEOBJ_E_NOVERBS);
    check("no-verbs-null", !v);
    put(CLASS_KEY L"\\Verb\\1", L"&Open,0,2");
    put(CLASS_KEY L"\\Verb\\0", L"&Edit, 1, 3");
    put(CLASS_KEY L"\\Verb\\-1", L"Show");
    result("verbs", OleRegEnumVerbs(&class_thing, &v), S_OK);
    OLEVERB got[4];
    ULONG n = 0;
    result("verbs-next", IEnumOLEVERB_Next(v, 4, got, &n), S_FALSE);
    check("three-verbs", n == 3 && got[0].lVerb == -1 && got[1].lVerb == 0 && got[2].lVerb == 1);
    check("verb", !wcscmp(got[1].lpszVerbName, L"&Edit") && got[1].fuFlags == 1 && got[1].grfAttribs == 3);
    while (n) CoTaskMemFree(got[--n].lpszVerbName);
    DROP(v);
    put(CLASS_KEY L"\\MiscStatus", L"17");
    put(CLASS_KEY L"\\MiscStatus\\4", L"1");
    result("status", OleRegGetMiscStatus(&class_thing, DVASPECT_CONTENT, &status), S_OK);
    check("status-default", status == 17);
    result("status-icon", OleRegGetMiscStatus(&class_thing, DVASPECT_ICON, &status), S_OK);
    check("status-aspect", status == 1);
    put(CLASS_KEY L"\\DataFormats\\GetSet\\0", L"1,1,1,3");
    put(CLASS_KEY L"\\DataFormats\\GetSet\\1", L"Minwine P14 rows,4,4,1");
    result("formats", OleRegEnumFormatEtc(&class_thing, DATADIR_GET, &e), S_OK);
    FORMATETC f[3];
    n = 0;
    IEnumFORMATETC_Next(e, 3, f, &n);
    check("two-formats", n == 2 && f[0].cfFormat == CF_TEXT && f[0].dwAspect == 1 && f[0].lindex == -1 && f[0].tymed == 1);
    check("named-format", f[1].cfFormat == RegisterClipboardFormatW(L"Minwine P14 rows") && f[1].tymed == 4 && !f[1].ptd);
    DROP(e);
    OleRegEnumFormatEtc(&class_thing, DATADIR_SET, &e);
    IEnumFORMATETC_Next(e, 3, f, &n);
    check("one-to-set", n == 1);
    DROP(e);

    result("no-treat-as", CoGetTreatAsClass(&class_thing, &c), S_FALSE);
    check("treat-same", IsEqualCLSID(&c, &class_thing));
    // The emulating class is found when the old one is asked for.
    result("treat-as", CoTreatAsClass(&class_thing, &other), S_OK);
    result("get-treat-as", CoGetTreatAsClass(&class_thing, &c), S_OK);
    check("treat-new", IsEqualCLSID(&c, &other));
    CLSID file_class = {0x303, 0, 0, {0xc0, 0, 0, 0, 0, 0, 0, 0x46}};
    CoTreatAsClass(&class_thing, &file_class);
    IMoniker *m = NULL;
    result("create-treated", CoCreateInstance(&class_thing, NULL, CLSCTX_INPROC_SERVER, &IID_IMoniker, (void **)&m), S_OK);
    if (m) DROP(m);
    result("treat-as-self", CoTreatAsClass(&class_thing, &class_thing), S_OK);
    result("untreated", CoGetTreatAsClass(&class_thing, &c), S_FALSE);
    result("no-convert", OleGetAutoConvert(&class_thing, &c), REGDB_E_KEYMISSING);
    result("set-convert", OleSetAutoConvert(&class_thing, &other), S_OK);
    result("get-convert", OleGetAutoConvert(&class_thing, &c), S_OK);
    check("convert-class", IsEqualCLSID(&c, &other));
    result("clear-convert", OleSetAutoConvert(&class_thing, &zero_guid), S_OK);
    result("cleared", OleGetAutoConvert(&class_thing, &c), REGDB_E_KEYMISSING);
    drop_key(CLASS_KEY);
    drop_key(L"Minwine.P14.Thing");

    IClassFactory *cf;
    GetClass Ole32DllGetClassObject = (GetClass)(void *)GetProcAddress(GetModuleHandleW(L"ole32.dll"), "Ole32DllGetClassObject");
    result("own-class-object", Ole32DllGetClassObject(&file_class, &IID_IClassFactory, (void **)&cf), S_OK);
    if (cf) DROP(cf);
    result("not-own (minwine's own)", Ole32DllGetClassObject(&class_thing, &IID_IClassFactory, (void **)&cf), CLASS_E_CLASSNOTAVAILABLE);
    check("not-own-null (minwine's own)", !cf);
}

int main(void) {
    CoInitialize(NULL);
    part("contexts", contexts);
    part("table", table);
    part("files", files);
    part("registry", registry);
    CoUninitialize();
    return finish();
}
