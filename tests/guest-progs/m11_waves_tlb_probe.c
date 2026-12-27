// level: crt
// cflags: -fms-extensions -D_WIN32_WINNT=0x0A00 -Wno-format
// link: oleaut32 ole32 uuid advapi32
//
// M11, observation only (P15, D1321): what the files of type libraries look
// like. Windows' own ICreateTypeLib2 makes small libraries of our own words and
// GUIDs, for SYS_WIN32 and SYS_WIN64, each to show one thing, and the program
// prints each file as hexadecimal. Then what Windows' stdole2.tlb says through
// ITypeLib of the types that programs import from it: never its bytes.
//
//   tlb <section>/<library> <system> <bytes>      32 bytes a line, then "."
//
// Every library is made twice. In a line of bytes, "??" is one that the second
// making has otherwise, "@@" one of a word that is an address in this process,
// and "**" one of a path, or of the user's or the machine's name. A call that
// answers other than S_OK is a line "  <call>: <HRESULT>" before the file.
//
// The section `reading` loads such files again and prints what a process of this
// width is told of them: the constants, and where the members are.
//
// `program dump <file>` prints a file of ours that midl made.
#define COBJMACROS
#include "m11_waves.h"
#include <ctype.h>
#include <oleauto.h>
#include <wchar.h>

typedef ICreateTypeInfo2 T;

static ICreateTypeLib2 *lib;
static SYSKIND sys;
static T *made[80];
static int types;
static int quiet; // The second making: what the calls answer is known.

static HRESULT note(const char *what, HRESULT hr) {
    if (hr && !quiet) printf("  %s: %lx\n", what, (unsigned long)hr);
    return hr;
}
#define DO(call) note(#call, call)

#define ID(n) {0x7E570000 + (n), 0x3C1A, 0x4B2E, {0x91, 0x5D, 0x10, 0x32, 0x54, 0x76, 0x98, (n) & 0xFF}}
static const GUID LIB_ID = ID(1), OTHER_ID = ID(2), A = ID(0x11), B = ID(0x12), C = ID(0x13), KEY = ID(0x21), KEY2 = ID(0x22);
static const GUID STDOLE = {0x00020430, 0, 0, {0xC0, 0, 0, 0, 0, 0, 0, 0x46}};

// ---------------------------------------------------------------- the calls

static T *type(const WCHAR *name, TYPEKIND kind, const GUID *g) {
    ICreateTypeInfo *a = NULL;
    T *b = NULL;
    if (note("CreateTypeInfo", ICreateTypeLib2_CreateTypeInfo(lib, (LPOLESTR)name, kind, &a)) || !a) return NULL;
    note("ICreateTypeInfo2", ICreateTypeInfo_QueryInterface(a, &IID_ICreateTypeInfo2, (void **)&b));
    ICreateTypeInfo_Release(a);
    if (b && types < COUNT(made)) made[types++] = b;
    if (b && g) note("SetGuid", ICreateTypeInfo2_SetGuid(b, g));
    return b;
}

static HREFTYPE ref_info(T *t, ITypeInfo *info) {
    HREFTYPE h = 0;
    if (info) note("AddRefTypeInfo", ICreateTypeInfo2_AddRefTypeInfo(t, info, &h));
    return h;
}
static HREFTYPE ref(T *t, T *other) {
    ITypeInfo *info = NULL;
    ICreateTypeInfo2_QueryInterface(other, &IID_ITypeInfo, (void **)&info);
    HREFTYPE h = ref_info(t, info);
    if (info) ITypeInfo_Release(info);
    return h;
}
/// The handle of the type called `name` in stdole2.tlb.
static HREFTYPE std_ref(T *t, const WCHAR *name) {
    ITypeLib *std = NULL;
    ITypeInfo *info = NULL;
    MEMBERID id;
    USHORT n = 1;
    WCHAR word[40];
    HREFTYPE h = 0;
    wcscpy(word, name);
    if (note("LoadRegTypeLib", LoadRegTypeLib(&STDOLE, 2, 0, 0, &std))) return 0;
    if (ITypeLib_FindName(std, word, 0, &info, &id, &n) || !n) {
        if (!quiet) printf("  stdole2 has no %ls\n", name);
    } else {
        h = ref_info(t, info);
        ITypeInfo_Release(info);
    }
    ITypeLib_Release(std);
    return h;
}

static TYPEDESC plain(VARTYPE vt) {
    TYPEDESC d;
    memset(&d, 0, sizeof d);
    d.vt = vt;
    return d;
}
static TYPEDESC over(VARTYPE vt, TYPEDESC *inner) {
    TYPEDESC d = plain(vt);
    d.lptdesc = inner;
    return d;
}
static TYPEDESC user(HREFTYPE h) {
    TYPEDESC d = plain(VT_USERDEFINED);
    d.hreftype = h;
    return d;
}

static void add_var(T *t, UINT i, const WCHAR *name, VARKIND kind, MEMBERID id, const TYPEDESC *type, VARIANT *value, WORD flags) {
    VARDESC d;
    memset(&d, 0, sizeof d);
    d.memid = id;
    d.varkind = kind;
    d.elemdescVar.tdesc = *type;
    d.wVarFlags = flags;
    if (kind == VAR_CONST) d.lpvarValue = value;
    if (note("AddVarDesc", ICreateTypeInfo2_AddVarDesc(t, i, &d))) return;
    if (name) note("SetVarName", ICreateTypeInfo2_SetVarName(t, i, (LPOLESTR)name));
}
static void field(T *t, UINT i, const WCHAR *name, TYPEDESC type) {
    add_var(t, i, name, VAR_PERINSTANCE, 0x40000000 + i, &type, NULL, 0);
}
static void constant(T *t, UINT i, const WCHAR *name, VARIANT *v) {
    TYPEDESC d = plain(V_VT(v));
    add_var(t, i, name, VAR_CONST, 0x40000000 + i, &d, v, 0);
}

typedef struct {
    TYPEDESC type;
    USHORT flags;
    VARIANT *value;
} Param;
typedef struct {
    FUNCKIND kind;
    INVOKEKIND invoke;
    CALLCONV call;
    WORD flags;
    SHORT optional;
    SHORT slot;
} How;
static const How METHOD = {FUNC_PUREVIRTUAL, INVOKE_FUNC, CC_STDCALL, 0, 0, 0};

/// `names`: the function's and its parameters', with spaces between them; or NULL.
static void function(T *t, UINT i, MEMBERID id, How how, TYPEDESC result, const Param *p, int n, const WCHAR *names) {
    FUNCDESC f;
    ELEMDESC e[8];
    PARAMDESCEX x[8];
    LPOLESTR list[9];
    WCHAR buffer[300];
    int count = 0;
    memset(&f, 0, sizeof f);
    memset(e, 0, sizeof e);
    memset(x, 0, sizeof x);
    f.memid = id;
    f.funckind = how.kind;
    f.invkind = how.invoke;
    f.callconv = how.call;
    f.wFuncFlags = how.flags;
    f.cParamsOpt = how.optional;
    f.oVft = how.slot;
    f.cParams = (SHORT)n;
    f.elemdescFunc.tdesc = result;
    f.lprgelemdescParam = e;
    for (int k = 0; k < n; k++) {
        e[k].tdesc = p[k].type;
        e[k].paramdesc.wParamFlags = p[k].flags;
        if (!p[k].value) continue;
        x[k].cBytes = sizeof x[k];
        x[k].varDefaultValue = *p[k].value;
        e[k].paramdesc.pparamdescex = &x[k];
        e[k].paramdesc.wParamFlags |= PARAMFLAG_FHASDEFAULT | PARAMFLAG_FOPT;
    }
    if (note("AddFuncDesc", ICreateTypeInfo2_AddFuncDesc(t, i, &f)) || !names) return;
    wcscpy(buffer, names);
    for (WCHAR *w = buffer; w && count < COUNT(list);) {
        WCHAR *next = wcschr(w, L' ');
        if (next) *next++ = 0;
        list[count++] = w;
        w = next;
    }
    note("SetFuncAndParamNames", ICreateTypeInfo2_SetFuncAndParamNames(t, i, list, count));
}
/// A method without parameters.
static void method(T *t, UINT i, const WCHAR *name) { function(t, i, 0x60000000 + i, METHOD, plain(VT_HRESULT), NULL, 0, name); }

static VARIANT number(LONG n) {
    VARIANT v;
    memset(&v, 0, sizeof v);
    V_VT(&v) = VT_I4;
    V_I4(&v) = n;
    return v;
}
static VARIANT text(const WCHAR *s) {
    VARIANT v;
    memset(&v, 0, sizeof v);
    V_VT(&v) = VT_BSTR;
    V_BSTR(&v) = SysAllocString(s);
    return v;
}
static void base_of(T *t, UINT i, HREFTYPE h) { note("AddImplType", ICreateTypeInfo2_AddImplType(t, i, h)); }
/// An interface of ours on IUnknown.
static T *face(const WCHAR *name, const GUID *g) {
    T *t = type(name, TKIND_INTERFACE, g);
    base_of(t, 0, std_ref(t, L"IUnknown"));
    return t;
}

// ---------------------------------------------------------------- the files

static BYTE *whole_file(const WCHAR *path, DWORD *size) {
    HANDLE h = CreateFileW(path, GENERIC_READ, FILE_SHARE_READ, NULL, OPEN_EXISTING, 0, NULL);
    *size = 0;
    if (h == INVALID_HANDLE_VALUE) return NULL;
    DWORD n = GetFileSize(h, NULL);
    BYTE *b = malloc(n + 1);
    ReadFile(h, b, n, size, NULL);
    CloseHandle(h);
    return b;
}

/// Marks each place in `b` that has `word`, in either width of characters and
/// either case.
static void hide(const BYTE *b, DWORD n, char *mark, const char *word) {
    size_t len = strlen(word);
    if (len < 3) return;
    for (int width = 1; width < 3; width++)
        for (DWORD at = 0; at + len * width <= n; at++) {
            size_t i = 0;
            while (i < len && tolower(b[at + i * width]) == tolower((BYTE)word[i]) && (width == 1 || !b[at + i * width + 1])) i++;
            if (i == len) memset(mark + at, '*', len * width);
        }
}
static void hide_private(const BYTE *b, DWORD n, char *mark) {
    static const char *const names[] = {"USERNAME", "COMPUTERNAME", "USERDOMAIN", "USERPROFILE", "TEMP", "TMP"};
    char s[2 * MAX_PATH];
    for (int i = 0; i < COUNT(names); i++)
        if (GetEnvironmentVariableA(names[i], s, sizeof s)) hide(b, n, mark, s);
    if (GetCurrentDirectoryA(sizeof s, s)) hide(b, n, mark, s);
    if (GetModuleFileNameA(NULL, s, sizeof s)) hide(b, n, mark, s);
    // Any other path, up to its end.
    for (DWORD at = 0; at + 3 < n; at++)
        if (isalpha(b[at]) && b[at + 1] == ':' && b[at + 2] == '\\')
            for (DWORD k = at; k < n && b[k] >= 0x20; k++) mark[k] = '*';
        else if (isalpha(b[at]) && !b[at + 1] && b[at + 2] == ':' && !b[at + 3])
            for (DWORD k = at; k + 1 < n && b[k] >= 0x20 && !b[k + 1]; k += 2) mark[k] = mark[k + 1] = '*';
}
/// Marks what points at memory of this process. Below 256 MiB of a 32-bit one
/// nothing is looked at, as many a word of a file would be an address there:
/// its heaps, whose addresses differ between the two makings. The page at
/// 0x7FFE0000 is the same in every process, and four letters are text.
static void hide_addresses(const BYTE *b, DWORD n, char *mark) {
    for (DWORD at = 0; at + sizeof(void *) <= n; at += 4) {
        MEMORY_BASIC_INFORMATION m;
        ULONG_PTR v;
        memcpy(&v, b + at, sizeof v);
        if (sizeof v == 4 && isprint(b[at]) && isprint(b[at + 1]) && isprint(b[at + 2]) && isprint(b[at + 3])) continue;
        if (v < (sizeof v == 8 ? 0x7FFFFFFF : 0x10000000) || v >> 17 == 0x3FFF || !VirtualQuery((void *)v, &m, sizeof m) || m.State != MEM_COMMIT) continue;
        for (DWORD k = 0; k < sizeof v; k++)
            if (!mark[at + k]) mark[at + k] = '@';
    }
}

static void print_file(const char *name, const char *system, const BYTE *b, DWORD n, const BYTE *again, DWORD m) {
    char *mark = calloc(n + 8, 1);
    if (!b || !mark) {
        printf("  %s: no file\n", name);
        return;
    }
    hide_private(b, n, mark);
    if (again && m == n) {
        for (DWORD i = 0; i < n; i++)
            if (b[i] != again[i] && !mark[i]) mark[i] = '?';
    } else if (again)
        printf("  made again it has %lu bytes\n", m);
    hide_addresses(b, n, mark);
    printf("tlb %s %s %lu\n", name, system, n);
    for (DWORD at = 0; at < n; at += 32) {
        char line[70];
        int k = 0;
        for (DWORD i = at; i < n && i < at + 32; i++)
            if (mark[i]) line[k++] = mark[i], line[k++] = mark[i];
            else k += sprintf(line + k, "%02x", b[i]);
        line[k] = 0;
        puts(line);
    }
    puts(".");
    free(mark);
}

typedef struct {
    const char *name;
    void (*build)(int);
    int arg;
} Lib;

/// Makes `l` in `path`, layout and all.
static HRESULT make(const Lib *l, const WCHAR *path) {
    HRESULT hr = E_FAIL;
    types = 0;
    lib = NULL;
    if (note("CreateTypeLib2", CreateTypeLib2(sys, path, &lib))) return hr;
    GUARD(l->build(l->arg));
    if (raised) printf("  the calls raised %lx\n", raised);
    for (int i = 0; i < types; i++) {
        GUARD(note("LayOut", ICreateTypeInfo2_LayOut(made[i])));
        if (raised) printf("  LayOut raised %lx\n", raised);
    }
    GUARD(hr = note("SaveAllChanges", ICreateTypeLib2_SaveAllChanges(lib)));
    if (raised) printf("  SaveAllChanges raised %lx\n", raised);
    for (int i = 0; i < types; i++) ICreateTypeInfo2_Release(made[i]);
    ICreateTypeLib2_Release(lib);
    lib = NULL;
    return hr;
}

static void show(const char *section, const Lib *l) {
    static const struct {
        SYSKIND kind;
        const char *name;
    } systems[] = {{SYS_WIN32, "win32"}, {SYS_WIN64, "win64"}};
    char name[80];
    CoInitialize(NULL);
    snprintf(name, sizeof name, "%s/%s", section, l->name);
    for (int i = 0; i < COUNT(systems); i++) {
        DWORD n = 0, m = 0;
        sys = systems[i].kind;
        quiet = 0;
        printf("%s %s\n", name, systems[i].name);
        HRESULT hr = make(l, L"made.tlb");
        BYTE *first = hr ? NULL : whole_file(L"made.tlb", &n);
        if (!first) continue;
        // Other addresses and other rubbish for the second time.
        void *rubbish[50];
        for (int k = 0; k < COUNT(rubbish); k++)
            if ((rubbish[k] = malloc(40 * k + 24))) memset(rubbish[k], 0x99, 40 * k + 24);
        for (int k = 0; k < COUNT(rubbish); k += 2) free(rubbish[k]);
        quiet = 1;
        make(l, L"again.tlb");
        BYTE *second = whole_file(L"again.tlb", &m);
        print_file(name, systems[i].name, first, n, second, m);
    }
}

// ---------------------------------------------------------------- [library]

static void named(void) {
    DO(ICreateTypeLib2_SetName(lib, (LPOLESTR)L"Orchard"));
    DO(ICreateTypeLib2_SetGuid(lib, &LIB_ID));
}
static void b_library(int what) {
    VARIANT v = number(7);
    if (what > 2) named();
    switch (what) {
    case 1: DO(ICreateTypeLib2_SetName(lib, (LPOLESTR)L"Orchard")); break;
    case 2: DO(ICreateTypeLib2_SetGuid(lib, &LIB_ID)); break;
    case 4: DO(ICreateTypeLib2_SetVersion(lib, 3, 14)); break;
    case 5: DO(ICreateTypeLib2_SetLcid(lib, 0x409)); break;
    case 6: DO(ICreateTypeLib2_SetLcid(lib, 0)); break;
    case 7:
        DO(ICreateTypeLib2_SetLcid(lib, 0x407));
        DO(ICreateTypeLib2_SetDocString(lib, (LPOLESTR)L"gr\x00FCn"));
        break;
    case 8: DO(ICreateTypeLib2_SetDocString(lib, (LPOLESTR)L"Trees and their fruit")); break;
    case 9: DO(ICreateTypeLib2_SetHelpFileName(lib, (LPOLESTR)L"orchard.hlp")); break;
    case 10: DO(ICreateTypeLib2_SetHelpContext(lib, 0x1234)); break;
    case 11: DO(ICreateTypeLib2_SetHelpStringContext(lib, 0x5678)); break;
    case 12: DO(ICreateTypeLib2_SetHelpStringDll(lib, (LPOLESTR)L"orchard.dll")); break;
    case 13: DO(ICreateTypeLib2_SetLibFlags(lib, LIBFLAG_FRESTRICTED)); break;
    case 14: DO(ICreateTypeLib2_SetLibFlags(lib, LIBFLAG_FCONTROL)); break;
    case 15: DO(ICreateTypeLib2_SetLibFlags(lib, LIBFLAG_FHIDDEN)); break;
    case 16: DO(ICreateTypeLib2_SetCustData(lib, &KEY, &v)); break;
    case 17:
        type(L"Pear", TKIND_ENUM, &A);
        DO(ICreateTypeLib2_SetHelpStringDll(lib, (LPOLESTR)L"orchard.dll"));
        DO(ICreateTypeLib2_SetHelpFileName(lib, (LPOLESTR)L"orchard.hlp"));
        break;
    }
}
static const Lib LIBRARY[] = {{"nothing", b_library, 0}, {"name", b_library, 1}, {"guid", b_library, 2}, {"name-guid", b_library, 3},
    {"version", b_library, 4}, {"lcid-409", b_library, 5}, {"lcid-0", b_library, 6}, {"lcid-407", b_library, 7}, {"doc", b_library, 8},
    {"help-file", b_library, 9}, {"help-context", b_library, 10}, {"string-context", b_library, 11}, {"help-dll", b_library, 12},
    {"restricted", b_library, 13}, {"control", b_library, 14}, {"hidden", b_library, 15}, {"custom", b_library, 16}, {"dll-and-type", b_library, 17}};

// ---------------------------------------------------------------- [kind]

static void b_kind(int kind) {
    named();
    T *t = type(L"Pear", kind, &A);
    TYPEDESC i4 = plain(VT_I4);
    if (kind == TKIND_ALIAS) DO(ICreateTypeInfo2_SetTypeDescAlias(t, &i4));
}
static void b_type(int what) {
    named();
    T *t = type(L"Pear", what == 7 ? TKIND_COCLASS : what == 8 ? TKIND_INTERFACE : TKIND_ENUM, what ? &A : NULL);
    switch (what) {
    case 1: DO(ICreateTypeInfo2_SetVersion(t, 5, 6)); break;
    case 2: DO(ICreateTypeInfo2_SetDocString(t, (LPOLESTR)L"A fruit")); break;
    case 3: DO(ICreateTypeInfo2_SetHelpContext(t, 0x77)); break;
    case 4: DO(ICreateTypeInfo2_SetHelpStringContext(t, 0x88)); break;
    case 5: DO(ICreateTypeInfo2_SetTypeFlags(t, TYPEFLAG_FHIDDEN)); break;
    case 6:
        type(L"Plum", TKIND_RECORD, &B);
        type(L"Fig", TKIND_ENUM, NULL);
        break;
    case 7: DO(ICreateTypeInfo2_SetTypeFlags(t, TYPEFLAG_FCANCREATE | TYPEFLAG_FLICENSED)); break;
    case 8: DO(ICreateTypeInfo2_SetTypeFlags(t, TYPEFLAG_FOLEAUTOMATION | TYPEFLAG_FNONEXTENSIBLE)); break;
    }
}
static const Lib KIND[] = {{"enum", b_kind, TKIND_ENUM}, {"record", b_kind, TKIND_RECORD}, {"module", b_kind, TKIND_MODULE},
    {"interface", b_kind, TKIND_INTERFACE}, {"dispatch", b_kind, TKIND_DISPATCH}, {"coclass", b_kind, TKIND_COCLASS}, {"alias", b_kind, TKIND_ALIAS},
    {"union", b_kind, TKIND_UNION}, {"no-guid", b_type, 0}, {"version", b_type, 1}, {"doc", b_type, 2}, {"context", b_type, 3},
    {"string-context", b_type, 4}, {"hidden", b_type, 5}, {"three-types", b_type, 6}, {"class-flags", b_type, 7}, {"interface-flags", b_type, 8}};

// ---------------------------------------------------------------- [function]

static void b_function(int what) {
    named();
    How how = METHOD;
    TYPEDESC hr = plain(VT_HRESULT), i4 = plain(VT_I4);
    T *t = face(L"IPear", &A);
    switch (what) {
    case 0: method(t, 0, L"Ripen"); break;
    case 1: function(t, 0, 0x60000000, how, hr, NULL, 0, NULL); break;
    case 2: function(t, 0, MEMBERID_NIL, how, hr, NULL, 0, L"Ripen"); break;
    case 3: function(t, 0, 42, how, hr, NULL, 0, L"Ripen"); break;
    case 4: how.call = CC_CDECL, function(t, 0, 42, how, hr, NULL, 0, L"Ripen"); break;
    case 5: how.call = CC_PASCAL, function(t, 0, 42, how, hr, NULL, 0, L"Ripen"); break;
    case 6: how.flags = FUNCFLAG_FHIDDEN | FUNCFLAG_FRESTRICTED, function(t, 0, 42, how, hr, NULL, 0, L"Ripen"); break;
    case 7: function(t, 0, 42, how, i4, NULL, 0, L"Ripen"); break;
    case 8: function(t, 0, 42, how, plain(VT_VOID), NULL, 0, L"Ripen"); break;
    case 9:
        method(t, 0, L"Ripen");
        DO(ICreateTypeInfo2_SetFuncDocString(t, 0, (LPOLESTR)L"It takes a while"));
        break;
    case 10:
        method(t, 0, L"Ripen");
        DO(ICreateTypeInfo2_SetFuncHelpContext(t, 0, 0x99));
        break;
    case 11:
        method(t, 0, L"Ripen");
        DO(ICreateTypeInfo2_SetFuncHelpStringContext(t, 0, 0xAA));
        break;
    case 12: how.slot = 5 * (sys == SYS_WIN64 ? 8 : 4), function(t, 0, 42, how, hr, NULL, 0, L"Ripen"); break;
    case 13:
        method(t, 0, L"Ripen");
        method(t, 1, L"Fall");
        method(t, 2, L"Rot");
        break;
    case 14: // Added in front.
        method(t, 0, L"Ripen");
        function(t, 0, 0x60000001, how, hr, NULL, 0, L"Bloom");
        break;
    }
}
/// The property functions and those of a dispinterface.
static void b_property(int what) {
    named();
    How how = METHOD;
    TYPEDESC i4 = plain(VT_I4), to_i4 = over(VT_PTR, &i4), hr = plain(VT_HRESULT);
    Param out[] = {{to_i4, PARAMFLAG_FOUT | PARAMFLAG_FRETVAL, NULL}}, in[] = {{i4, PARAMFLAG_FIN, NULL}};
    T *t = type(L"Pear", what > 3 ? TKIND_DISPATCH : TKIND_INTERFACE, &A);
    base_of(t, 0, std_ref(t, L"IDispatch"));
    if (what < 3) {
        how.invoke = what == 0 ? INVOKE_PROPERTYGET : what == 1 ? INVOKE_PROPERTYPUT : INVOKE_PROPERTYPUTREF;
        function(t, 0, 3, how, hr, what ? in : out, 1, what ? L"Weight" : L"Weight result");
    } else if (what == 3) { // Both, one name.
        how.invoke = INVOKE_PROPERTYGET, function(t, 0, 3, how, hr, out, 1, L"Weight result");
        how.invoke = INVOKE_PROPERTYPUT, function(t, 1, 3, how, hr, in, 1, L"Weight");
    } else if (what == 4) {
        how.kind = FUNC_DISPATCH, function(t, 0, 3, how, plain(VT_VOID), in, 1, L"Ripen Days");
    } else if (what == 5) {
        add_var(t, 0, L"Weight", VAR_DISPATCH, 3, &i4, NULL, 0);
    } else {
        add_var(t, 0, L"Weight", VAR_DISPATCH, 3, &i4, NULL, VARFLAG_FREADONLY);
        how.kind = FUNC_DISPATCH, function(t, 0, 4, how, i4, NULL, 0, L"Ripen");
    }
}
static const Lib FUNCTION[] = {{"one", b_function, 0}, {"no-name", b_function, 1}, {"id-nil", b_function, 2}, {"id-42", b_function, 3},
    {"cdecl", b_function, 4}, {"pascal", b_function, 5}, {"flags", b_function, 6}, {"returns-i4", b_function, 7}, {"returns-void", b_function, 8},
    {"doc", b_function, 9}, {"context", b_function, 10}, {"string-context", b_function, 11}, {"slot-5", b_function, 12}, {"three", b_function, 13},
    {"in-front", b_function, 14}, {"get", b_property, 0}, {"put", b_property, 1}, {"putref", b_property, 2}, {"get-and-put", b_property, 3},
    {"dispatch", b_property, 4}, {"dispatch-variable", b_property, 5}, {"dispatch-both", b_property, 6}};

// ---------------------------------------------------------------- [parameter]

static void b_parameter(int what) {
    named();
    How how = METHOD;
    TYPEDESC i4 = plain(VT_I4), to_i4 = over(VT_PTR, &i4), hr = plain(VT_HRESULT), var = plain(VT_VARIANT), bstr = plain(VT_BSTR);
    TYPEDESC to_var = over(VT_PTR, &var), list = over(VT_SAFEARRAY, &var), to_list = over(VT_PTR, &list);
    static const USHORT flags[] = {0, PARAMFLAG_FIN, PARAMFLAG_FOUT, PARAMFLAG_FIN | PARAMFLAG_FOUT, PARAMFLAG_FOUT | PARAMFLAG_FRETVAL, PARAMFLAG_FIN | PARAMFLAG_FLCID,
        PARAMFLAG_FIN | PARAMFLAG_FOPT};
    T *t = face(L"IPear", &A);
    VARIANT n = number(5), s = text(L"sweet"), big = number(0x12345678);
    if (what < COUNT(flags)) {
        Param p[] = {{what == 6 ? var : flags[what] & PARAMFLAG_FOUT ? to_i4 : i4, flags[what], NULL}};
        how.optional = what == 6;
        function(t, 0, 42, how, hr, p, 1, L"Ripen Days");
        return;
    }
    Param two[] = {{i4, PARAMFLAG_FIN, NULL}, {i4, PARAMFLAG_FIN, NULL}};
    switch (what) {
    case 7: function(t, 0, 42, how, hr, two, 1, L"Ripen"); break; // Its name is not given.
    case 8: function(t, 0, 42, how, hr, two, 2, L"Ripen Days Nights"); break;
    case 9: two[1].value = &n, function(t, 0, 42, how, hr, two, 2, L"Ripen Days Nights"); break;
    case 10: two[0].value = &big, two[1].value = &n, function(t, 0, 42, how, hr, two, 2, L"Ripen Days Nights"); break;
    case 11: two[1].type = bstr, two[1].value = &s, function(t, 0, 42, how, hr, two, 2, L"Ripen Days Taste"); break;
    case 12: // vararg
        two[1].type = list, how.optional = -1;
        function(t, 0, 42, how, hr, two, 2, L"Ripen Days Rest");
        break;
    case 13: { // A result with another before it, and an lcid.
        Param p[] = {{i4, PARAMFLAG_FIN, NULL}, {i4, PARAMFLAG_FIN | PARAMFLAG_FLCID, NULL}, {to_i4, PARAMFLAG_FOUT | PARAMFLAG_FRETVAL, NULL}};
        function(t, 0, 42, how, hr, p, 3, L"Ripen Days Where Result");
        break;
    }
    case 14: {
        Param p[] = {{to_var, PARAMFLAG_FIN, NULL}, {to_list, PARAMFLAG_FIN | PARAMFLAG_FOUT, NULL}};
        function(t, 0, 42, how, hr, p, 2, L"Ripen Any All");
        break;
    }
    }
    VariantClear(&s);
}
static const Lib PARAMETER[] = {{"flags-none", b_parameter, 0}, {"in", b_parameter, 1}, {"out", b_parameter, 2}, {"in-out", b_parameter, 3},
    {"retval", b_parameter, 4}, {"lcid", b_parameter, 5}, {"optional", b_parameter, 6}, {"no-name", b_parameter, 7}, {"two", b_parameter, 8},
    {"default", b_parameter, 9}, {"two-defaults", b_parameter, 10}, {"default-text", b_parameter, 11}, {"vararg", b_parameter, 12},
    {"lcid-and-retval", b_parameter, 13}, {"pointers", b_parameter, 14}};

// ---------------------------------------------------------------- [type]

/// Each type that has nothing inside, alone, because one that is refused loses
/// its library: as a field, behind a pointer, in a SAFEARRAY, and as a result.
static const VARTYPE PLAIN[] = {VT_I2, VT_I4, VT_R4, VT_R8, VT_CY, VT_DATE, VT_BSTR, VT_DISPATCH, VT_ERROR, VT_BOOL, VT_VARIANT, VT_UNKNOWN, VT_DECIMAL, VT_I1,
    VT_UI1, VT_UI2, VT_UI4, VT_I8, VT_UI8, VT_INT, VT_UINT, VT_VOID, VT_HRESULT, VT_LPSTR, VT_LPWSTR, VT_INT_PTR, VT_UINT_PTR, VT_FILETIME, VT_CLSID};
static void b_simple(int i) {
    TYPEDESC d = plain(PLAIN[i / 4]), p = over(i % 4 == 2 ? VT_SAFEARRAY : VT_PTR, &d);
    named();
    if (i % 4 == 3) function(face(L"IPear", &A), 0, 0x60000000, METHOD, d, NULL, 0, L"Ripen");
    else field(type(L"Pear", TKIND_RECORD, &A), 0, L"Peel", i % 4 ? p : d);
}
static void s_simple(void) {
    static const char *const uses[] = {"field", "pointer", "safearray", "result"};
    char name[20];
    Lib l = {name, b_simple, which};
    if (which >= 4 * COUNT(PLAIN)) return;
    snprintf(name, sizeof name, "%s-%d", uses[which % 4], PLAIN[which / 4]);
    show("simple", &l);
}
static void b_shape(int what) {
    named();
    struct {
        ARRAYDESC a;
        SAFEARRAYBOUND more[2];
    } grid;
    TYPEDESC i2 = plain(VT_I2), i4 = plain(VT_I4), to_i4 = over(VT_PTR, &i4), to_ptr = over(VT_PTR, &to_i4), list = over(VT_SAFEARRAY, &i4),
             lists = over(VT_SAFEARRAY, &list), to_list = over(VT_PTR, &list), d = i4;
    memset(&grid, 0, sizeof grid);
    grid.a.tdescElem = i2;
    grid.a.cDims = 1;
    grid.a.rgbounds[0].cElements = 6;
    TYPEDESC carray = plain(VT_CARRAY);
    carray.lpadesc = &grid.a;
    T *e = NULL;
    if (what > 9 && what < 15) e = type(L"Colour", TKIND_ENUM, &B);
    T *t = type(L"Pear", TKIND_RECORD, &A);
    TYPEDESC colour = plain(VT_I4), to_colour, twice;
    if (e) colour = user(ref(t, e));
    to_colour = over(VT_PTR, &colour), twice = over(VT_PTR, &to_colour);
    switch (what) {
    case 0: d = to_i4; break;
    case 1: d = to_ptr; break;
    case 2: d = list; break;
    case 3: d = lists; break;
    case 4: d = to_list; break;
    case 5: d = carray; break;
    case 6: // Two dimensions, one from 1.
        grid.a.cDims = 2, grid.a.rgbounds[1].cElements = 3, grid.a.rgbounds[1].lLbound = 1;
        d = carray;
        break;
    case 7: grid.a.tdescElem = to_i4, d = carray; break;
    case 8: d = over(VT_PTR, &carray); break;
    case 9: // The same twice.
        field(t, 0, L"First", to_i4);
        field(t, 1, L"Second", to_i4);
        return;
    case 10: d = colour; break;
    case 11: d = to_colour; break;
    case 12: d = twice; break;
    case 13: d = over(VT_SAFEARRAY, &colour); break;
    case 14: grid.a.tdescElem = colour, d = carray; break;
    case 15: // A pointer to itself.
        colour = user(ref(t, t)), d = to_colour;
        break;
    case 16: // To a type that comes later.
        colour = user(ref(t, type(L"Zest", TKIND_ENUM, &C))), d = to_colour;
        break;
    }
    field(t, 0, L"Peel", d);
}
static const Lib SHAPE[] = {{"i4-ptr", b_shape, 0},
    {"i4-ptr-ptr", b_shape, 1}, {"array-i4", b_shape, 2}, {"array-array-i4", b_shape, 3}, {"array-i4-ptr", b_shape, 4}, {"carray", b_shape, 5},
    {"carray-2", b_shape, 6}, {"carray-of-ptr", b_shape, 7}, {"carray-ptr", b_shape, 8}, {"same-twice", b_shape, 9}, {"enum", b_shape, 10},
    {"enum-ptr", b_shape, 11}, {"enum-ptr-ptr", b_shape, 12}, {"array-enum", b_shape, 13}, {"carray-enum", b_shape, 14}, {"itself-ptr", b_shape, 15}, {"later-ptr", b_shape, 16}};

// ---------------------------------------------------------------- [layout]

static void b_layout(int what) {
    static const WORD aligns[] = {0, 1, 2, 4, 8, 16};
    named();
    TYPEDESC ui1 = plain(VT_UI1), i2 = plain(VT_I2), r8 = plain(VT_R8), i4 = plain(VT_I4), to_i4 = over(VT_PTR, &i4);
    if (what < COUNT(aligns)) {
        T *t = type(L"Pear", TKIND_RECORD, &A);
        if (what) DO(ICreateTypeInfo2_SetAlignment(t, aligns[what]));
        field(t, 0, L"Small", ui1);
        field(t, 1, L"Real", r8);
        field(t, 2, L"Short", i2);
        field(t, 3, L"Where", to_i4);
    } else if (what == 6) {
        T *t = type(L"Pear", TKIND_UNION, &A);
        field(t, 0, L"Small", ui1);
        field(t, 1, L"Real", r8);
    } else if (what == 7) { // A record in a record, and an alias of it.
        T *in = type(L"Core", TKIND_RECORD, &B);
        field(in, 0, L"Seeds", i4);
        field(in, 1, L"Small", ui1);
        T *a = type(L"Heart", TKIND_ALIAS, &C);
        TYPEDESC core = user(ref(a, in));
        DO(ICreateTypeInfo2_SetTypeDescAlias(a, &core));
        T *t = type(L"Pear", TKIND_RECORD, &A);
        field(t, 0, L"Small", ui1);
        field(t, 1, L"Inner", user(ref(t, in)));
        field(t, 2, L"Named", user(ref(t, a)));
    } else if (what == 8) { // Enumeration of three, one hidden, one with help.
        T *t = type(L"Colour", TKIND_ENUM, &A);
        VARIANT v = number(1), w = number(-5), x = number(0x12345678);
        TYPEDESC n = plain(VT_INT);
        add_var(t, 0, L"Red", VAR_CONST, 0x40000000, &n, &v, 0);
        add_var(t, 1, L"Green", VAR_CONST, 0x40000001, &n, &w, VARFLAG_FHIDDEN);
        add_var(t, 2, L"Blue", VAR_CONST, 0x40000002, &n, &x, 0);
        DO(ICreateTypeInfo2_SetVarDocString(t, 1, (LPOLESTR)L"of leaves"));
        DO(ICreateTypeInfo2_SetVarHelpContext(t, 1, 0x66));
        DO(ICreateTypeInfo2_SetVarHelpStringContext(t, 1, 0x67));
    } else { // A class with three interfaces.
        T *f = face(L"IPear", &A);
        method(f, 0, L"Ripen");
        T *g = face(L"IPlum", &B);
        T *k = type(L"Tree", TKIND_COCLASS, &C);
        base_of(k, 0, ref(k, f));
        base_of(k, 1, ref(k, g));
        base_of(k, 2, std_ref(k, L"IDispatch"));
        DO(ICreateTypeInfo2_SetImplTypeFlags(k, 0, IMPLTYPEFLAG_FDEFAULT));
        DO(ICreateTypeInfo2_SetImplTypeFlags(k, 1, IMPLTYPEFLAG_FDEFAULT | IMPLTYPEFLAG_FSOURCE));
    }
}
static const Lib LAYOUT[] = {{"record", b_layout, 0}, {"pack-1", b_layout, 1}, {"pack-2", b_layout, 2}, {"pack-4", b_layout, 3}, {"pack-8", b_layout, 4},
    {"pack-16", b_layout, 5}, {"union", b_layout, 6}, {"record-in-record", b_layout, 7}, {"enum", b_layout, 8}, {"class", b_layout, 9}};

// ---------------------------------------------------------------- [constant]

static const struct {
    const char *name;
    VARTYPE vt;
    ULONGLONG bits;
} VALUES[] = {{"empty", VT_EMPTY, 0}, {"null", VT_NULL, 0}, {"i2", VT_I2, 0x1234}, {"i2-minus", VT_I2, 0xFFFE}, {"i4-0", VT_I4, 0}, {"i4", VT_I4, 0x123456},
    {"i4-26-bits", VT_I4, 0x3FFFFFF}, {"i4-27-bits", VT_I4, 0x4000000}, {"i4-large", VT_I4, 0x12345678}, {"i4-minus-1", VT_I4, 0xFFFFFFFF},
    {"i4-minus-25-bits", VT_I4, 0xFE000000}, {"i4-minus-large", VT_I4, 0x81234567}, {"r4", VT_R4, 0x3FC00000}, {"r4-0", VT_R4, 0}, {"r8", VT_R8, 0x3FF8000000000000},
    {"r8-0", VT_R8, 0}, {"cy", VT_CY, 0x0000000100000002}, {"cy-small", VT_CY, 10000}, {"date", VT_DATE, 0x40E1D5C000000000}, {"error", VT_ERROR, 0x80020004},
    {"error-small", VT_ERROR, 5}, {"true", VT_BOOL, 0xFFFF}, {"false", VT_BOOL, 0}, {"true-is-1", VT_BOOL, 1}, {"i1", VT_I1, 0x7F}, {"i1-minus", VT_I1, 0xFE},
    {"ui1", VT_UI1, 0xFE}, {"ui2", VT_UI2, 0xFFFE}, {"ui4", VT_UI4, 0x123456}, {"ui4-large", VT_UI4, 0xFFFFFFFE}, {"i8", VT_I8, 0x123456789ABCDEF0},
    {"i8-small", VT_I8, 5}, {"i8-minus", VT_I8, (ULONGLONG)-2}, {"ui8", VT_UI8, 0xFEDCBA9876543210}, {"int", VT_INT, 0x123456}, {"int-large", VT_INT, 0x12345678},
    {"uint", VT_UINT, 0x123456}, {"uint-large", VT_UINT, 0xFFFFFFFE}, {"hresult", VT_HRESULT, 0x80004005}, {"filetime", VT_FILETIME, 0x0123456789ABCDEF}};
static VARIANT value(int i) {
    VARIANT v;
    memset(&v, 0, sizeof v);
    V_VT(&v) = VALUES[i].vt;
    memcpy(&V_I8(&v), &VALUES[i].bits, 8);
    return v;
}
static void b_constant(int i) {
    named();
    T *t = type(L"Pears", TKIND_MODULE, &A);
    VARIANT v = value(i);
    constant(t, 0, L"Best", &v);
}
static void b_decimal(int what) {
    named();
    T *t = type(L"Pears", TKIND_MODULE, &A);
    VARIANT v;
    memset(&v, 0, sizeof v);
    DECIMAL d;
    memset(&d, 0, sizeof d);
    d.scale = what ? 3 : 0, d.sign = what ? DECIMAL_NEG : 0, d.Hi32 = what ? 0x11223344 : 0, d.Lo64 = what ? 0x5566778899AABBCC : 5;
    V_DECIMAL(&v) = d;
    V_VT(&v) = VT_DECIMAL;
    constant(t, 0, L"Best", &v);
}
/// Texts of 0 to 9 letters; -1: a NULL one.
static void b_text(int n) {
    named();
    T *t = type(L"Pears", TKIND_MODULE, &A);
    WCHAR s[10] = L"abcdefghi";
    if (n >= 0) s[n] = 0;
    VARIANT v = text(s);
    if (n < 0) SysFreeString(V_BSTR(&v)), V_BSTR(&v) = NULL;
    constant(t, 0, L"Best", &v);
    if (n == 9) constant(t, 1, L"Same", &v);
    VariantClear(&v);
}
static void one_value(void) {
    if (which < COUNT(VALUES)) {
        Lib l = {VALUES[which].name, b_constant, which};
        show("constant", &l);
        return;
    }
    static const Lib more[] = {{"decimal-5", b_decimal, 0}, {"decimal-large", b_decimal, 1}, {"text-null", b_text, -1}, {"text-0", b_text, 0}, {"text-1", b_text, 1},
        {"text-2", b_text, 2}, {"text-3", b_text, 3}, {"text-4", b_text, 4}, {"text-5", b_text, 5}, {"text-6", b_text, 6}, {"text-7", b_text, 7}, {"text-8", b_text, 8},
        {"text-9-twice", b_text, 9}};
    int i = which - COUNT(VALUES);
    if (i < COUNT(more)) show("constant", &more[i]);
}

// ---------------------------------------------------------------- [import]

/// The library that others import from: a type of each kind, with a GUID and
/// without one.
static void b_other(int unused) {
    (void)unused;
    DO(ICreateTypeLib2_SetName(lib, (LPOLESTR)L"Garden"));
    DO(ICreateTypeLib2_SetGuid(lib, &OTHER_ID));
    DO(ICreateTypeLib2_SetVersion(lib, 2, 7));
    DO(ICreateTypeLib2_SetLcid(lib, 0x409));
    static const GUID ids[] = {ID(0x31), ID(0x32), ID(0x33), ID(0x34), ID(0x35), ID(0x36), ID(0x37), ID(0x38)};
    TYPEDESC i4 = plain(VT_I4);
    VARIANT v = number(1);
    T *t = type(L"Shade", TKIND_ENUM, &ids[0]);
    constant(t, 0, L"Dark", &v);
    t = type(L"Spot", TKIND_RECORD, &ids[1]);
    field(t, 0, L"Row", i4);
    t = type(L"Bare", TKIND_RECORD, NULL);
    field(t, 0, L"Column", i4);
    t = face(L"IGrow", &ids[2]);
    method(t, 0, L"Grow");
    t = type(L"DGrow", TKIND_DISPATCH, &ids[3]);
    base_of(t, 0, std_ref(t, L"IDispatch"));
    t = type(L"Bush", TKIND_COCLASS, &ids[4]);
    t = type(L"Length", TKIND_ALIAS, &ids[5]);
    DO(ICreateTypeInfo2_SetTypeDescAlias(t, &i4));
    t = type(L"Width", TKIND_ALIAS, NULL);
    DO(ICreateTypeInfo2_SetTypeDescAlias(t, &i4));
    t = type(L"Either", TKIND_UNION, &ids[6]);
    field(t, 0, L"One", i4);
}
static const Lib OTHER = {"garden", b_other, 0};
static ITypeLib *other_library(void) {
    ICreateTypeLib2 *mine = lib;
    T *kept[COUNT(made)];
    int n = types;
    ITypeLib *l = NULL;
    memcpy(kept, made, sizeof kept);
    if (GetFileAttributesW(L"garden.tlb") == INVALID_FILE_ATTRIBUTES) make(&OTHER, L"garden.tlb");
    lib = mine, types = n;
    memcpy(made, kept, sizeof kept);
    note("LoadTypeLibEx", LoadTypeLibEx(L".\\garden.tlb", REGKIND_NONE, &l));
    return l;
}
static HREFTYPE from_other(T *t, ITypeLib *l, UINT i) {
    ITypeInfo *info = NULL;
    if (!l || note("GetTypeInfo", ITypeLib_GetTypeInfo(l, i, &info))) return 0;
    HREFTYPE h = ref_info(t, info);
    ITypeInfo_Release(info);
    return h;
}
static void b_import(int what) {
    DeleteFileW(L"garden.tlb");
    ITypeLib *l = other_library();
    named();
    if (what == 3 || what == 4) {
        T *t = type(L"Pear", what == 3 ? TKIND_INTERFACE : TKIND_COCLASS, &A);
        base_of(t, 0, from_other(t, l, 3));
        if (what == 3) method(t, 0, L"Ripen");
        else base_of(t, 1, from_other(t, l, 4));
    } else {
        T *t = type(L"Pear", TKIND_RECORD, &A);
        if (what < 9) field(t, 0, L"Of", user(from_other(t, l, what)));
        else {
            field(t, 0, L"First", user(from_other(t, l, 0)));
            field(t, 1, L"Second", user(from_other(t, l, 1)));
            field(t, 2, L"Again", user(from_other(t, l, 0)));
            if (what == 10) { // And of a second library.
                TYPEDESC std = user(std_ref(t, L"IUnknown"));
                field(t, 3, L"Whole", over(VT_PTR, &std));
            }
        }
    }
    if (l) ITypeLib_Release(l);
}
static void b_import_std(int what) {
    static const WCHAR *const names[] = {L"GUID", L"DISPPARAMS", L"EXCEPINFO", L"OLE_COLOR", L"IFontDisp", L"IPictureDisp", L"Font", L"Picture", L"StdFont", L"StdPicture",
        L"IFont", L"IPicture", L"IUnknown", L"IDispatch", L"IEnumVARIANT"};
    named();
    if (what < COUNT(names)) {
        T *t = type(L"Pear", TKIND_RECORD, &A);
        HREFTYPE h = std_ref(t, names[what]);
        TYPEDESC d = user(h), p = over(VT_PTR, &d);
        if (h) field(t, 0, L"Of", p);
    } else if (what == COUNT(names)) {
        method(face(L"IPear", &A), 0, L"Ripen");
    } else if (what == COUNT(names) + 1) { // Two interfaces, the second on the first.
        T *t = face(L"IPear", &A);
        method(t, 0, L"Ripen");
        T *u = type(L"IPlum", TKIND_INTERFACE, &B);
        base_of(u, 0, ref(u, t));
        method(u, 0, L"Fall");
    } else { // Dual; and a dispinterface that stands for an interface.
        T *t = type(L"IPear", TKIND_INTERFACE, &A);
        int dual = what == COUNT(names) + 2;
        if (dual) DO(ICreateTypeInfo2_SetTypeFlags(t, TYPEFLAG_FDUAL | TYPEFLAG_FOLEAUTOMATION));
        base_of(t, 0, std_ref(t, L"IDispatch"));
        method(t, 0, L"Ripen");
        if (dual) return;
        T *u = type(L"DPear", TKIND_DISPATCH, &B);
        base_of(u, 0, std_ref(u, L"IDispatch"));
        base_of(u, 1, ref(u, t));
    }
}
static const Lib IMPORT[] = {{"garden", b_other, 0}, {"enum", b_import, 0}, {"record", b_import, 1}, {"record-no-guid", b_import, 2}, {"interface", b_import, 3},
    {"class", b_import, 4}, {"class-field", b_import, 5}, {"alias", b_import, 6}, {"alias-no-guid", b_import, 7}, {"union", b_import, 8}, {"three", b_import, 9}, {"two-files", b_import, 10},
    {"std-GUID", b_import_std, 0}, {"std-DISPPARAMS", b_import_std, 1}, {"std-EXCEPINFO", b_import_std, 2}, {"std-OLE_COLOR", b_import_std, 3},
    {"std-IFontDisp", b_import_std, 4}, {"std-IPictureDisp", b_import_std, 5}, {"std-Font", b_import_std, 6}, {"std-Picture", b_import_std, 7},
    {"std-StdFont", b_import_std, 8}, {"std-StdPicture", b_import_std, 9}, {"std-IFont", b_import_std, 10}, {"std-IPicture", b_import_std, 11},
    {"std-IUnknown", b_import_std, 12}, {"std-IDispatch", b_import_std, 13}, {"std-IEnumVARIANT", b_import_std, 14}, {"on-IUnknown", b_import_std, 15},
    {"on-own", b_import_std, 16}, {"dual", b_import_std, 17}, {"stands-for", b_import_std, 18}};

// ---------------------------------------------------------------- [custom]

static void b_custom(int what) {
    named();
    TYPEDESC i4 = plain(VT_I4), hr = plain(VT_HRESULT);
    Param two[] = {{i4, PARAMFLAG_FIN, NULL}, {i4, PARAMFLAG_FIN, NULL}};
    VARIANT v = number(7), s = text(L"by hand"), big = number(0x12345678), r = value(14);
    if (what < 6) {
        T *t = face(L"IPear", &A);
        if (what == 4) two[1].value = &v;
        function(t, 0, 42, METHOD, hr, two, 2, L"Ripen Days Nights");
        switch (what) {
        case 0: DO(ICreateTypeInfo2_SetCustData(t, &KEY, &v)); break;
        case 1: DO(ICreateTypeInfo2_SetFuncCustData(t, 0, &KEY, &v)); break;
        case 2: DO(ICreateTypeInfo2_SetParamCustData(t, 0, 0, &KEY, &v)); break;
        case 4: // Beside a default.
        case 3: DO(ICreateTypeInfo2_SetParamCustData(t, 0, 1, &KEY, &v)); break;
        case 5:
            DO(ICreateTypeInfo2_SetFuncCustData(t, 0, &KEY, &v));
            DO(ICreateTypeInfo2_SetParamCustData(t, 0, 1, &KEY2, &v));
            break;
        }
    } else if (what == 6) {
        T *t = type(L"Pear", TKIND_RECORD, &A);
        field(t, 0, L"Peel", i4);
        DO(ICreateTypeInfo2_SetVarCustData(t, 0, &KEY, &v));
    } else if (what == 7) {
        T *k = type(L"Tree", TKIND_COCLASS, &C);
        base_of(k, 0, std_ref(k, L"IDispatch"));
        DO(ICreateTypeInfo2_SetImplTypeCustData(k, 0, &KEY, &v));
    } else {
        T *t = type(L"Pear", TKIND_ENUM, &A);
        switch (what) {
        case 8: DO(ICreateTypeInfo2_SetCustData(t, &KEY, &s)); break;
        case 9: DO(ICreateTypeInfo2_SetCustData(t, &KEY, &big)); break;
        case 10: DO(ICreateTypeInfo2_SetCustData(t, &KEY, &r)); break;
        case 11: // Two on one, in this order.
            DO(ICreateTypeInfo2_SetCustData(t, &KEY, &v));
            DO(ICreateTypeInfo2_SetCustData(t, &KEY2, &s));
            break;
        case 12: // The second value of a key counts.
            DO(ICreateTypeInfo2_SetCustData(t, &KEY, &v));
            DO(ICreateTypeInfo2_SetCustData(t, &KEY, &s));
            break;
        case 13: // The same on the library.
            DO(ICreateTypeInfo2_SetCustData(t, &KEY, &s));
            DO(ICreateTypeLib2_SetCustData(lib, &KEY, &s));
            break;
        }
    }
    VariantClear(&s);
}
static const Lib CUSTOM[] = {{"type", b_custom, 0}, {"function", b_custom, 1}, {"parameter-0", b_custom, 2}, {"parameter-1", b_custom, 3},
    {"beside-default", b_custom, 4}, {"function-and-parameter", b_custom, 5}, {"variable", b_custom, 6}, {"class-interface", b_custom, 7}, {"text", b_custom, 8},
    {"large", b_custom, 9}, {"r8", b_custom, 10}, {"two", b_custom, 11}, {"key-again", b_custom, 12}, {"library-too", b_custom, 13}};

// ---------------------------------------------------------------- [name]

/// The two first names "k<n>" whose hashes are the same, in all 16 bits, or in
/// the 7 lowest only.
static void two_names(int whole, WCHAR *a, WCHAR *b) {
    static ULONG hash[3000];
    char s[12];
    for (int i = 0; i < COUNT(hash); i++) {
        sprintf(s, "k%d", i);
        hash[i] = LHashValOfNameSysA(sys, 0x409, s) & 0xFFFF;
        for (int k = 0; k < i; k++) {
            if (whole ? hash[k] != hash[i] : (hash[k] & 127) != (hash[i] & 127) || hash[k] == hash[i]) continue;
            swprintf(a, 12, L"k%d", k);
            swprintf(b, 12, L"k%d", i);
            if (!quiet) printf("  %ls hashes to %lx, %ls to %lx\n", a, hash[k], b, hash[i]);
            return;
        }
    }
}
static void b_name(int what) {
    WCHAR a[300] = L"Pear", b[300] = L"pear";
    TYPEDESC i4 = plain(VT_I4);
    VARIANT v = number(1);
    named();
    if (what < 9) { // A type's name of 1 to 9 letters.
        wcscpy(a, L"Abcdefghi");
        a[what + 1] = 0;
        type(a, TKIND_ENUM, &A);
        return;
    }
    switch (what) {
    case 9:
    case 10:
        two_names(what == 10, a, b);
        type(a, TKIND_ENUM, &A);
        type(b, TKIND_ENUM, &B);
        break;
    case 11: // A type's, then a field's in other letters, then a field's as the type's.
        type(L"Pear", TKIND_ENUM, &A);
        field(type(L"Plum", TKIND_RECORD, &B), 0, L"pear", i4);
        break;
    case 12: { // One name for everything: field, constant, parameter and method.
        T *t = type(L"Plum", TKIND_RECORD, &A);
        field(t, 0, L"Stone", i4);
        t = type(L"Colour", TKIND_ENUM, &B);
        constant(t, 0, L"Stone", &v);
        t = face(L"IPear", &C);
        Param p[] = {{i4, PARAMFLAG_FIN, NULL}};
        function(t, 0, 42, METHOD, plain(VT_HRESULT), p, 1, L"Stone Stone");
        break;
    }
    case 13: { // The member before the type.
        T *t = type(L"Plum", TKIND_RECORD, &A);
        field(t, 0, L"Pear", i4);
        type(L"Pear", TKIND_ENUM, &B);
        break;
    }
    case 14: // 200 letters, and more than a byte can count.
    case 15:
        for (int i = 0; i < (what == 14 ? 200 : 260); i++) a[i] = L'a' + i % 26, a[i + 1] = 0;
        type(a, TKIND_ENUM, &A);
        break;
    case 16: type(L"B\x00E4um", TKIND_ENUM, &A); break;
    case 17: { // A field, a union's, a module's function and constant.
        T *t = type(L"Pears", TKIND_MODULE, &A);
        How how = METHOD;
        how.kind = FUNC_STATIC;
        function(t, 0, 0x60000000, how, i4, NULL, 0, L"Count");
        constant(t, 0, L"Best", &v);
        field(type(L"Either", TKIND_UNION, &B), 0, L"Half", i4);
        break;
    }
    case 18: { // Bucket heads: ten types.
        for (int i = 0; i < 10; i++) {
            GUID g = ID(0x40 + i);
            swprintf(a, 12, L"Tree%d", i);
            type(a, TKIND_ENUM, &g);
        }
        break;
    }
    }
}
static const Lib NAME[] = {{"1-letter", b_name, 0}, {"2-letters", b_name, 1}, {"3-letters", b_name, 2}, {"4-letters", b_name, 3}, {"5-letters", b_name, 4},
    {"6-letters", b_name, 5}, {"7-letters", b_name, 6}, {"8-letters", b_name, 7}, {"9-letters", b_name, 8}, {"same-bucket", b_name, 9}, {"same-hash", b_name, 10},
    {"other-case", b_name, 11}, {"one-for-all", b_name, 12}, {"member-first", b_name, 13}, {"200-letters", b_name, 14}, {"260-letters", b_name, 15},
    {"umlaut", b_name, 16}, {"of-members", b_name, 17}, {"ten", b_name, 18}};

// ---------------------------------------------------------------- [string]

/// Texts of 0 to 9 letters; the same one twice; a text that begins another.
static void b_string(int n) {
    WCHAR s[10] = L"abcdefghi";
    named();
    T *t = type(L"Pear", TKIND_ENUM, &A);
    if (n < 10) {
        s[n] = 0;
        DO(ICreateTypeInfo2_SetDocString(t, s));
        return;
    }
    T *u = type(L"Plum", TKIND_ENUM, &B);
    DO(ICreateTypeInfo2_SetDocString(t, s));
    if (n == 11) s[5] = 0;
    DO(ICreateTypeInfo2_SetDocString(u, s));
}
static const Lib TEXTS[] = {{"0", b_string, 0}, {"1", b_string, 1}, {"2", b_string, 2}, {"3", b_string, 3}, {"4", b_string, 4}, {"5", b_string, 5}, {"6", b_string, 6},
    {"7", b_string, 7}, {"8", b_string, 8}, {"9", b_string, 9}, {"same", b_string, 10}, {"beginning", b_string, 11}};

// ---------------------------------------------------------------- [guid]

static void b_guid(int what) {
    GUID a = A, b = A, c = A;
    named();
    if (what == 0) b.Data2 ^= 0x40, b.Data3 ^= 0x40;       // The same in every sum of 16-bit words.
    else if (what == 1) b.Data2 ^= 0x20;                   // Other in the bit above the five lowest.
    else if (what == 2) b.Data2 ^= 0x01;                   // In the lowest.
    else if (what == 3) b.Data1 ^= 0x00010000;             // In the word after it.
    else b.Data2 ^= 0x40, b.Data3 ^= 0x40, c.Data2 ^= 0x80, c.Data3 ^= 0x80;
    type(L"Pear", TKIND_ENUM, &a);
    type(L"Plum", TKIND_ENUM, &b);
    if (what == 4) type(L"Fig", TKIND_ENUM, &c);
    if (what == 5) type(L"Date", TKIND_ENUM, &a); // The same one twice.
}
static void b_guid_order(int unused) {
    (void)unused;
    T *t = type(L"Pear", TKIND_ENUM, &A); // Before the library's.
    named();
    VARIANT v = number(7);
    DO(ICreateTypeInfo2_SetCustData(t, &A, &v)); // The type's own as a key.
}
static const Lib GUIDS[] = {{"same-sum", b_guid, 0}, {"bit-5", b_guid, 1}, {"bit-0", b_guid, 2}, {"bit-16", b_guid, 3}, {"three", b_guid, 4}, {"twice", b_guid, 5},
    {"order-and-key", b_guid_order, 0}};

// ---------------------------------------------------------------- [entry]

static void b_entry(int what) {
    named();
    T *t = type(L"Pears", TKIND_MODULE, &A);
    How how = METHOD;
    how.kind = FUNC_STATIC;
    function(t, 0, 0x60000000, how, plain(VT_I4), NULL, 0, L"Count");
    LPOLESTR dll = (LPOLESTR)L"orchard.dll";
    switch (what) {
    case 1: DO(ICreateTypeInfo2_DefineFuncAsDllEntry(t, 0, dll, (LPOLESTR)L"CountThem")); break;
    case 2: DO(ICreateTypeInfo2_DefineFuncAsDllEntry(t, 0, dll, (LPOLESTR)MAKEINTRESOURCEW(17))); break;
    case 3:
        function(t, 1, 0x60000001, how, plain(VT_I4), NULL, 0, L"Weigh");
        DO(ICreateTypeInfo2_DefineFuncAsDllEntry(t, 0, dll, (LPOLESTR)L"CountThem"));
        DO(ICreateTypeInfo2_DefineFuncAsDllEntry(t, 1, dll, (LPOLESTR)MAKEINTRESOURCEW(18)));
        break;
    }
}
static const Lib ENTRY[] = {{"none", b_entry, 0}, {"name", b_entry, 1}, {"ordinal", b_entry, 2}, {"both", b_entry, 3}};

// ---------------------------------------------------------------- [all]

/// Everything at once: where the segments are when each has something.
static void b_all(int unused) {
    (void)unused;
    ITypeLib *l = other_library();
    named();
    TYPEDESC i4 = plain(VT_I4), i2 = plain(VT_I2), to_i4 = over(VT_PTR, &i4);
    ARRAYDESC a = {i2, 1, {{4, 0}}};
    TYPEDESC carray = plain(VT_CARRAY);
    carray.lpadesc = &a;
    VARIANT v = number(7), s = text(L"by hand");
    T *t = type(L"Pear", TKIND_RECORD, &A);
    field(t, 0, L"Peel", carray);
    field(t, 1, L"Core", to_i4);
    field(t, 2, L"Shade", user(from_other(t, l, 0)));
    DO(ICreateTypeInfo2_SetDocString(t, (LPOLESTR)L"A fruit"));
    DO(ICreateTypeInfo2_SetCustData(t, &KEY, &s));
    T *f = face(L"IPear", &B);
    Param p[] = {{i4, PARAMFLAG_FIN, NULL}, {i4, PARAMFLAG_FIN, &v}};
    function(f, 0, 42, METHOD, plain(VT_HRESULT), p, 2, L"Ripen Days Nights");
    T *k = type(L"Tree", TKIND_COCLASS, &C);
    base_of(k, 0, ref(k, f));
    VariantClear(&s);
    if (l) ITypeLib_Release(l);
}
static const Lib ALL[] = {{"segments", b_all, 0}};

/// CreateTypeLib, whose files are said to be of an older format: how one
/// begins, and all of it.
static void s_older(void) {
    CoInitialize(NULL);
    for (int i = 0; i < 2; i++) {
        ICreateTypeLib *l = NULL;
        ICreateTypeInfo *t = NULL;
        DWORD n = 0;
        if (note("CreateTypeLib", CreateTypeLib(i ? SYS_WIN64 : SYS_WIN32, L"older.tlb", &l))) continue;
        DO(ICreateTypeLib_SetName(l, (LPOLESTR)L"Orchard"));
        DO(ICreateTypeLib_SetGuid(l, &LIB_ID));
        DO(ICreateTypeLib_CreateTypeInfo(l, (LPOLESTR)L"Pear", TKIND_ENUM, &t));
        if (t) {
            DO(ICreateTypeInfo_SetGuid(t, &A));
            DO(ICreateTypeInfo_LayOut(t));
            ICreateTypeInfo_Release(t);
        }
        HRESULT hr = DO(ICreateTypeLib_SaveAllChanges(l));
        ICreateTypeLib_Release(l);
        BYTE *b = hr ? NULL : whole_file(L"older.tlb", &n);
        if (b) print_file("older/enum", i ? "win64" : "win32", b, n, NULL, 0);
    }
}

// ---------------------------------------------------------------- [reading]

/// What reading a file again says of it, in a process of this width: constants
/// as they come back, and where the members are of a library for each system.
static void s_reading(void) {
    static const Lib layouts[] = {{"record", b_layout, 0}, {"pack-4", b_layout, 3}, {"union", b_layout, 6}, {"record-in-record", b_layout, 7}, {"one", b_function, 0},
        {"dual", b_import_std, 17}, {"on-own", b_import_std, 16}, {"dispatch", b_function, 19}};
    static const Lib texts[] = {{"text-null", b_text, -1}, {"text-0", b_text, 0}, {"text-9", b_text, 9}, {"decimal-5", b_decimal, 0}, {"decimal-large", b_decimal, 1}};
    int k = which / 2, constants = COUNT(VALUES) + COUNT(texts);
    if (k >= constants + COUNT(layouts)) return;
    Lib one = k < COUNT(VALUES) ? (Lib){VALUES[k].name, b_constant, k} : k < constants ? texts[k - COUNT(VALUES)] : layouts[k - constants];
    ITypeLib *l = NULL;
    TLIBATTR *a = NULL;
    CoInitialize(NULL);
    sys = which % 2 ? SYS_WIN64 : SYS_WIN32, quiet = 1;
    printf("%s for win%d", one.name, which % 2 ? 64 : 32);
    if (make(&one, L"made.tlb")) {
        printf(": not made\n");
        return;
    }
    HRESULT hr = LoadTypeLibEx(L".\\made.tlb", REGKIND_NONE, &l);
    printf(": loaded %lx", (unsigned long)hr);
    if (hr) {
        printf("\n");
        return;
    }
    if (!ITypeLib_GetLibAttr(l, &a)) printf(", system %d", a->syskind);
    printf("\n");
    for (UINT i = 0; i < ITypeLib_GetTypeInfoCount(l); i++) {
        ITypeInfo *t = NULL;
        TYPEATTR *b = NULL;
        if (ITypeLib_GetTypeInfo(l, i, &t) || ITypeInfo_GetTypeAttr(t, &b)) continue;
        printf("  type %u kind %d size %lu align %d slots %d flags %x\n", i, b->typekind, b->cbSizeInstance, b->cbAlignment, b->cbSizeVft, b->wTypeFlags);
        for (UINT f = 0; f < b->cFuncs; f++) {
            FUNCDESC *d = NULL;
            hr = ITypeInfo_GetFuncDesc(t, f, &d);
            if (hr) printf("  function %u: %lx\n", f, (unsigned long)hr);
            else printf("  function %u id %lx slot %d kind %d invoke %d flags %x\n", f, d->memid, d->oVft, d->funckind, d->invkind, d->wFuncFlags);
        }
        for (UINT m = 0; m < b->cVars; m++) {
            VARDESC *d = NULL;
            hr = ITypeInfo_GetVarDesc(t, m, &d);
            if (hr) {
                printf("  variable %u: %lx\n", m, (unsigned long)hr);
                continue;
            }
            printf("  variable %u id %lx type %d kind %d", m, d->memid, d->elemdescVar.tdesc.vt, d->varkind);
            if (d->varkind != VAR_CONST) printf(" at %lu\n", d->oInst);
            else if (V_VT(d->lpvarValue) == VT_BSTR)
                printf(" is a text: %s, %u bytes\n", V_BSTR(d->lpvarValue) ? "yes" : "NULL", SysStringByteLen(V_BSTR(d->lpvarValue)));
            else if (V_VT(d->lpvarValue) == VT_DECIMAL)
                printf(" is a DECIMAL %x %lx %llx\n", V_DECIMAL(d->lpvarValue).signscale, V_DECIMAL(d->lpvarValue).Hi32, V_DECIMAL(d->lpvarValue).Lo64);
            else {
                // Only the bytes that the type has: the rest of a VARIANT may hold anything.
                VARTYPE vt = V_VT(d->lpvarValue);
                ULONGLONG v = V_UI8(d->lpvarValue);
                if (vt == VT_I1 || vt == VT_UI1) v &= 0xFF;
                else if (vt == VT_I2 || vt == VT_UI2 || vt == VT_BOOL) v &= 0xFFFF;
                else if (vt != VT_I8 && vt != VT_UI8 && vt != VT_R8 && vt != VT_CY && vt != VT_DATE && vt != VT_FILETIME) v &= 0xFFFFFFFF;
                if (vt == VT_EMPTY || vt == VT_NULL) v = 0;
                printf(" is %d: %llx\n", vt, v);
            }
        }
    }
}

// ---------------------------------------------------------------- [stdole]

static void print_id(const GUID *g) {
    WCHAR w[40];
    StringFromGUID2(g, w, 40);
    printf(" %ls", w);
}
/// The types that `oaidl.h` and `olectl.h` name, by their names: which number
/// each has in Windows' library, and what an importer must know of it.
static void s_stdole(void) {
    static const WCHAR *const names[] = {L"IUnknown", L"GUID", L"DISPPARAMS", L"EXCEPINFO", L"IDispatch", L"IEnumVARIANT", L"OLE_COLOR", L"OLE_XPOS_PIXELS",
        L"OLE_YPOS_PIXELS", L"OLE_XSIZE_PIXELS", L"OLE_YSIZE_PIXELS", L"OLE_XPOS_HIMETRIC", L"OLE_YPOS_HIMETRIC", L"OLE_XSIZE_HIMETRIC", L"OLE_YSIZE_HIMETRIC",
        L"OLE_XPOS_CONTAINER", L"OLE_YPOS_CONTAINER", L"OLE_XSIZE_CONTAINER", L"OLE_YSIZE_CONTAINER", L"OLE_HANDLE", L"OLE_OPTEXCLUSIVE", L"OLE_CANCELBOOL",
        L"OLE_ENABLEDEFAULTBOOL", L"OLE_TRISTATE", L"IFont", L"IFontDisp", L"IPicture", L"IPictureDisp", L"Font", L"Picture", L"StdFont", L"StdPicture"};
    ITypeLib *l = NULL;
    TLIBATTR *a = NULL;
    BSTR s = NULL, d = NULL;
    CoInitialize(NULL);
    if (note("LoadRegTypeLib", LoadRegTypeLib(&STDOLE, 2, 0, 0, &l))) return;
    if (!ITypeLib_GetLibAttr(l, &a)) {
        printf("version %d.%d lcid %lx system %d flags %x types %u\n", a->wMajorVerNum, a->wMinorVerNum, (unsigned long)a->lcid, a->syskind, a->wLibFlags,
               ITypeLib_GetTypeInfoCount(l));
        ITypeLib_ReleaseTLibAttr(l, a);
    }
    if (!ITypeLib_GetDocumentation(l, -1, &s, &d, NULL, NULL))
        printf("name %ls, described as OLE Automation: %s\n", s, d && !wcscmp(d, L"OLE Automation") ? "yes" : "no");
    for (int i = 0; i < COUNT(names); i++) {
        ITypeInfo *t = NULL;
        ITypeLib *in = NULL;
        TYPEATTR *b = NULL;
        MEMBERID id;
        USHORT n = 1;
        UINT at = 0;
        WCHAR word[40];
        wcscpy(word, names[i]);
        printf("%ls:", names[i]);
        HRESULT hr = ITypeLib_FindName(l, word, 0, &t, &id, &n);
        if (hr || !n || id != MEMBERID_NIL) {
            printf(" none %lx %d\n", (unsigned long)hr, n);
            continue;
        }
        ITypeInfo_GetContainingTypeLib(t, &in, &at);
        printf(" number %u", at);
        if (!ITypeInfo_GetTypeAttr(t, &b)) {
            printf(" kind %d flags %x size %lu align %d slots %d functions %d variables %d bases %d", b->typekind, b->wTypeFlags, b->cbSizeInstance, b->cbAlignment,
                   (int)(b->cbSizeVft / sizeof(void *)), b->cFuncs, b->cVars, b->cImplTypes);
            print_id(&b->guid);
            if (b->typekind == TKIND_ALIAS) {
                printf(" of type %d", b->tdescAlias.vt);
                ITypeInfo *of = NULL;
                BSTR called = NULL;
                if (b->tdescAlias.vt == VT_USERDEFINED && !ITypeInfo_GetRefTypeInfo(t, b->tdescAlias.hreftype, &of)
                    && !ITypeInfo_GetDocumentation(of, MEMBERID_NIL, &called, NULL, NULL, NULL))
                    printf(" %ls", called);
            }
        }
        printf("\n");
    }
}

#define SECTION(name, list)                                                                                            \
    static void s_##name(void) {                                                                                       \
        if (which < COUNT(list)) show(#name, &list[which]);                                                            \
    }
SECTION(library, LIBRARY)
SECTION(kind, KIND)
SECTION(function, FUNCTION)
SECTION(parameter, PARAMETER)
SECTION(type, SHAPE)
SECTION(layout, LAYOUT)
SECTION(import, IMPORT)
SECTION(custom, CUSTOM)
SECTION(name, NAME)
SECTION(string, TEXTS)
SECTION(guid, GUIDS)
SECTION(entry, ENTRY)
SECTION(all, ALL)

int main(int argc, char **argv) {
    static const Section s[] = {{"stdole", s_stdole}, {"library", s_library, COUNT(LIBRARY)}, {"kind", s_kind, COUNT(KIND)}, {"function", s_function, COUNT(FUNCTION)},
        {"parameter", s_parameter, COUNT(PARAMETER)}, {"simple", s_simple, 4 * COUNT(PLAIN)}, {"type", s_type, COUNT(SHAPE)}, {"layout", s_layout, COUNT(LAYOUT)},
        {"constant", one_value, COUNT(VALUES) + 13}, {"import", s_import, COUNT(IMPORT)}, {"custom", s_custom, COUNT(CUSTOM)}, {"name", s_name, COUNT(NAME)},
        {"string", s_string, COUNT(TEXTS)}, {"guid", s_guid, COUNT(GUIDS)}, {"entry", s_entry, COUNT(ENTRY)}, {"all", s_all, COUNT(ALL)}, {"older", s_older},
        {"reading", s_reading, 2 * (COUNT(VALUES) + 5 + 8)}};
    if (argc == 3 && !strcmp(argv[1], "dump")) {
        WCHAR path[MAX_PATH];
        DWORD n = 0;
        setvbuf(stdout, NULL, _IONBF, 0);
        MultiByteToWideChar(CP_ACP, 0, argv[2], -1, path, MAX_PATH);
        BYTE *b = whole_file(path, &n);
        const char *name = strrchr(argv[2], '\\');
        print_file(name ? name + 1 : argv[2], "midl", b, n, NULL, 0);
        return b == NULL;
    }
    return main_of("m11_waves_tlb_probe", s, COUNT(s), argc, argv);
}
