// level: crt
// cflags: -fms-extensions
//
// M11, D1428: what Windows answers where the image, loader, resource, message, activation
// context and debug information functions of ntdll were inferred or not looked at. Prints
// answers, no addresses, ids or paths of the machine.
#include "m11_ntdll_parts.h"
#include "../fixtures/task41/pe_writer.h"

typedef struct { USHORT Length, MaximumLength; WCHAR *Buffer; } STRING16;

#define NT(ret, name, ...) typedef ret(NTAPI *name##_t)(__VA_ARGS__)
#define GET(name) name##_t name = (name##_t)nt(#name)

static void set(STRING16 *s, const WCHAR *text) {
    s->Buffer = (WCHAR *)text, s->Length = (USHORT)(2 * wcslen(text)), s->MaximumLength = s->Length + 2;
}

/// What a call answers, or raises.
#define SEE(what, call)                                                         \
    ({                                                                          \
        volatile ULONG r_ = 0;                                                  \
        GUARD(r_ = (ULONG)(ULONG_PTR)(call));                                   \
        if (raised) printf("observe %s: raises %#lx", what, raised);            \
        else printf("observe %s: %#lx", what, r_);                              \
        (void)fflush(stdout);                                                   \
    })
#define LINE(what, call) ({ SEE(what, call); printf("\n"); (void)fflush(stdout); })
/// Where the pointer that a call answers points: from `base` on.
#define PLACE(what, base, call)                                                 \
    ({                                                                          \
        void *volatile p_ = NULL;                                               \
        GUARD(p_ = (void *)(call));                                             \
        if (raised) printf("observe %s: raises %#lx\n", what, raised);          \
        else if (!p_) printf("observe %s: NULL\n", what);                       \
        else printf("observe %s: +%#x\n", what, (unsigned)((BYTE *)p_ - (BYTE *)(base))); \
        (void)fflush(stdout);                                                   \
    })

// ------------------------------------------------------- images

NT(void *, RtlImageNtHeader, void *);
NT(LONG, RtlImageNtHeaderEx, ULONG, void *, ULONGLONG, void **);
NT(void *, RtlImageRvaToSection, void *, void *, ULONG);
NT(void *, RtlImageRvaToVa, void *, void *, ULONG, void **);
NT(void *, RtlAddressInSectionTable, void *, void *, ULONG);
NT(void *, RtlImageDirectoryEntryToData, void *, BOOLEAN, USHORT, ULONG *);
NT(void *, RtlFindExportedRoutineByName, void *, const char *);

#define HEAD 0x80
/// An image as a file, in the last page before one that cannot be touched: two sections,
/// the first with more bytes in memory than in the file, the second the other way round.
static BYTE *made(void) {
    BYTE *b = VirtualAlloc(NULL, 0x3000, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE);
    DWORD old;
    VirtualProtect(b + 0x2000, 0x1000, PAGE_NOACCESS, &old);
    IMAGE_DOS_HEADER *d = (void *)b;
    IMAGE_NT_HEADERS *n = (void *)(b + HEAD);
    d->e_magic = IMAGE_DOS_SIGNATURE, d->e_lfanew = HEAD;
    n->Signature = IMAGE_NT_SIGNATURE;
    n->FileHeader.Machine = sizeof(void *) == 8 ? 0x8664 : 0x14C;
    n->FileHeader.NumberOfSections = 2, n->FileHeader.SizeOfOptionalHeader = sizeof n->OptionalHeader;
    n->OptionalHeader.Magic = IMAGE_NT_OPTIONAL_HDR_MAGIC, n->OptionalHeader.NumberOfRvaAndSizes = 16;
    n->OptionalHeader.SizeOfHeaders = 0x400, n->OptionalHeader.SizeOfImage = 0x4000;
    IMAGE_SECTION_HEADER *s = IMAGE_FIRST_SECTION(n);
    s[0].VirtualAddress = 0x1000, s[0].Misc.VirtualSize = 0x800, s[0].SizeOfRawData = 0x200, s[0].PointerToRawData = 0x400;
    s[1].VirtualAddress = 0x2000, s[1].Misc.VirtualSize = 0x100, s[1].SizeOfRawData = 0x400, s[1].PointerToRawData = 0x600;
    n->OptionalHeader.DataDirectory[0].VirtualAddress = 0x1010, n->OptionalHeader.DataDirectory[0].Size = 0x44;
    n->OptionalHeader.DataDirectory[1].VirtualAddress = 0x300, n->OptionalHeader.DataDirectory[1].Size = 0x45;
    n->OptionalHeader.DataDirectory[2].VirtualAddress = 0x1700, n->OptionalHeader.DataDirectory[2].Size = 0x46;
    n->OptionalHeader.DataDirectory[3].VirtualAddress = 0, n->OptionalHeader.DataDirectory[3].Size = 0x47;
    n->OptionalHeader.DataDirectory[4].VirtualAddress = 0x3500, n->OptionalHeader.DataDirectory[4].Size = 0x48;
    return b;
}
static void headers(void) {
    GET(RtlImageNtHeader); GET(RtlImageNtHeaderEx);
    BYTE *b = made(), *bad = no_page();
    void *out;
    PLACE("header", b, RtlImageNtHeader(b));
    PLACE("header of NULL", b, RtlImageNtHeader(NULL));
    PLACE("header of -1", b, RtlImageNtHeader((void *)-1));
    PLACE("header of a bad place", b, RtlImageNtHeader(bad));
    PLACE("header of a place + 1", b, RtlImageNtHeader(b + 1));
    static const struct { ULONG flags; ULONGLONG size; const char *what; } asks[] = {
        {0, 0x2000, "all"}, {0, 0, "size 0"}, {0, 0x3F, "size 0x3f"}, {0, 0x40, "size 0x40"}, {0, 0x80, "size 0x80"}, {0, 0x83, "size 0x83"},
        {0, 0x84, "size 0x84"}, {0, 0x97, "size 0x97"}, {0, 0x98, "size 0x98"}, {0, 0x99, "size 0x99"}, {0, 0x187, "size 0x187"}, {0, 0x188, "size 0x188"},
        {1, 0, "flag 1, size 0"}, {2, 0x2000, "flag 2"}, {4, 0x2000, "flag 4"}, {0, ~0ull, "size -1"},
    };
    for (size_t i = 0; i < ARRAYSIZE(asks); i++) {
        out = (void *)1;
        SEE(asks[i].what, RtlImageNtHeaderEx(asks[i].flags, b, asks[i].size, &out));
        printf(" %s\n", out == b + HEAD ? "found" : !out ? "NULL" : "untouched");
    }
    out = (void *)1;
    LINE("no place", RtlImageNtHeaderEx(0, b, 0x2000, NULL));
    SEE("base NULL", RtlImageNtHeaderEx(0, NULL, 0x2000, &out)), printf(" %d\n", out == (void *)1);
    SEE("base -1", RtlImageNtHeaderEx(0, (void *)-1, 0x2000, &out)), printf(" %d\n", out == (void *)1);
    SEE("a bad base", RtlImageNtHeaderEx(0, bad, 0x2000, &out)), printf(" %d\n", out == (void *)1);
    // The last bytes before a page that cannot be touched.
    BYTE *end = b + 0x2000 - 0x10;
    *(WORD *)end = IMAGE_DOS_SIGNATURE, out = (void *)1;
    SEE("16 bytes", RtlImageNtHeaderEx(0, end, 0x10, &out)), printf(" %d\n", out == (void *)1);
    LONG *at = &((IMAGE_DOS_HEADER *)b)->e_lfanew;
    static const LONG places[] = {0, 4, 0x7C, 0x0FFFFFFF, 0x10000000, 0x20000000, -0x80, 0x1FF0};
    for (size_t i = 0; i < ARRAYSIZE(places); i++) {
        *at = places[i], out = (void *)1;
        SEE("e_lfanew", RtlImageNtHeaderEx(0, b, 0x2000, &out)), printf(" at %#lx %s\n", places[i], !out ? "NULL" : out == (void *)1 ? "untouched" : "found");
        SEE("e_lfanew, flag 1", RtlImageNtHeaderEx(1, b, 0, &out)), printf(" at %#lx\n", places[i]);
    }
}
static void sections(void) {
    GET(RtlImageRvaToSection); GET(RtlImageRvaToVa); GET(RtlAddressInSectionTable); GET(RtlImageDirectoryEntryToData);
    BYTE *b = made(), *n = b + HEAD;
    void *first = IMAGE_FIRST_SECTION((IMAGE_NT_HEADERS *)n), *last;
    static const ULONG rvas[] = {0, 0x300, 0xFFF, 0x1000, 0x11FF, 0x1200, 0x17FF, 0x1800, 0x2000, 0x20FF, 0x2100, 0x23FF, 0x2400, 0xFFFFFFFF};
    char what[60];
    for (size_t i = 0; i < ARRAYSIZE(rvas); i++) {
        sprintf(what, "section of %#lx", rvas[i]);
        PLACE(what, first, RtlImageRvaToSection(n, b, rvas[i]));
        last = NULL, sprintf(what, "place of %#lx", rvas[i]);
        PLACE(what, b, RtlImageRvaToVa(n, b, rvas[i], &last));
        printf("  last: %d\n", last ? (int)((BYTE *)last - (BYTE *)first) : -1);
        last = (BYTE *)first + 40;
        PLACE("  after the second", b, RtlImageRvaToVa(n, b, rvas[i], &last));
        printf("  last: %d\n", last ? (int)((BYTE *)last - (BYTE *)first) : -1);
        PLACE("  by the section table", b, RtlAddressInSectionTable(n, b, rvas[i]));
    }
    PLACE("place, no base", NULL, RtlImageRvaToVa(n, NULL, 0x1010, NULL));
    for (USHORT e = 0; e < 6; e++)
        for (int how = 0; how < 5; how++) {
            static const char *const hows[] = {"mapped", "flat", "mapped, bit 0", "mapped, bit 1", "flat, bit 1"};
            ULONG size = 77;
            sprintf(what, "directory %d, %s", e, hows[how]);
            PLACE(what, b, RtlImageDirectoryEntryToData(b + (how == 2 ? 1 : how > 2 ? 2 : 0), how != 1 && how != 4, e, &size));
            printf("  size %#lx\n", size);
        }
    ULONG size = 77;
    PLACE("directory 16", b, RtlImageDirectoryEntryToData(b, TRUE, 16, &size)), printf("  size %#lx\n", size);
    PLACE("directory of NULL", b, RtlImageDirectoryEntryToData(NULL, TRUE, 0, &size)), printf("  size %#lx\n", size);
    PLACE("directory without a size", b, RtlImageDirectoryEntryToData(b, TRUE, 0, NULL));
    PLACE("directory of a bad place", b, RtlImageDirectoryEntryToData(no_page(), TRUE, 0, &size));
    ((IMAGE_NT_HEADERS *)n)->OptionalHeader.Magic = 0x107;
    PLACE("directory of a ROM image", b, RtlImageDirectoryEntryToData(b, TRUE, 0, &size)), printf("  size %#lx\n", size);
}
static void exports(void) {
    GET(RtlFindExportedRoutineByName);
    HMODULE k = GetModuleHandleA("kernel32.dll"), n = GetModuleHandleA("ntdll.dll");
    printf("observe export: %d\n", (void *)RtlFindExportedRoutineByName(n, "NtClose") == (void *)GetProcAddress(n, "NtClose"));
    void *f = RtlFindExportedRoutineByName(k, "HeapAlloc");
    printf("observe a forwarded export: %s\n", !f ? "NULL" : f == (void *)GetProcAddress(k, "HeapAlloc") ? "followed" : "another place");
    LINE("no such export", RtlFindExportedRoutineByName(n, "NtNoSuchFunction"));
    LINE("an empty name", RtlFindExportedRoutineByName(n, ""));
    LINE("no name", RtlFindExportedRoutineByName(n, NULL));
    LINE("no module", RtlFindExportedRoutineByName(NULL, "NtClose"));
    LINE("the program's", RtlFindExportedRoutineByName(GetModuleHandleA(NULL), "NtClose"));
}

// ------------------------------------------------------- modules

NT(LONG, LdrLockLoaderLock, ULONG, ULONG *, ULONG_PTR *);
NT(LONG, LdrUnlockLoaderLock, ULONG, ULONG_PTR);
NT(LONG, LdrEnumerateLoadedModules, BOOLEAN, void *, void *);
NT(LONG, LdrFindEntryForAddress, void *, void **);
NT(LONG, LdrGetDllFullName, void *, STRING16 *);
NT(LONG, LdrGetDllHandleEx, ULONG, WCHAR *, ULONG *, STRING16 *, void **);
NT(LONG, LdrGetDllHandleByName, STRING16 *, STRING16 *, void **);
NT(LONG, LdrGetDllHandleByMapping, void *, void **);
NT(LONG, LdrAddRefDll, ULONG, void *);
NT(LONG, LdrRegisterDllNotification, ULONG, void *, void *, void **);
NT(LONG, LdrUnregisterDllNotification, void *);
NT(LONG, LdrQueryModuleServiceTags, void *, ULONG *, ULONG *);
NT(LONG, LdrGetKnownDllSectionHandle, const WCHAR *, BOOLEAN, HANDLE *);
NT(BOOLEAN, LdrIsModuleSxsRedirected, void *);
NT(BOOLEAN, RtlIsThreadWithinLoaderCallout, void);
NT(LONG, LdrGetProcedureAddressEx, void *, void *, ULONG, void **, ULONG);

static LdrLockLoaderLock_t take_lock;
static LdrUnlockLoaderLock_t leave_lock;
static HANDLE ask, answered;
static volatile LONG held;
static DWORD WINAPI asker(void *p) {
    for (;; SetEvent(answered)) {
        ULONG how = 0;
        ULONG_PTR cookie = 0;
        (void)p, WaitForSingleObject(ask, INFINITE), take_lock(2, &how, &cookie), held = how;
        if (how == 1) leave_lock(0, cookie);
    }
}
/// The disposition of LdrLockLoaderLock's try in another thread: 1 the lock was free, 2 it is held.
static LONG lock_state(void) {
    if (!ask) take_lock = (LdrLockLoaderLock_t)nt("LdrLockLoaderLock"), leave_lock = (LdrUnlockLoaderLock_t)nt("LdrUnlockLoaderLock"), ask = event(FALSE), answered = event(FALSE), start(asker, NULL);
    SetEvent(ask);
    return ends(answered, 5000) ? held : -1;
}
static int calls;
static void CALLBACK looks(const void *entry, void *context, BOOLEAN *stop) {
    (void)entry;
    if (!calls++) printf("observe in the callback: lock %ld, context %d, stop %d\n", lock_state(), context == &calls, *stop);
    if (calls == 2) *stop = 2;
}
static void listed(void) {
    GET(LdrEnumerateLoadedModules); GET(LdrFindEntryForAddress); GET(LdrIsModuleSxsRedirected); GET(RtlIsThreadWithinLoaderCallout);
    lock_state();
    LINE("modules listed", LdrEnumerateLoadedModules(FALSE, looks, &calls));
    printf("observe calls %d, lock %ld\n", calls, lock_state());
    LINE("reserved flag", LdrEnumerateLoadedModules(TRUE, looks, &calls));
    LINE("no callback", LdrEnumerateLoadedModules(FALSE, NULL, &calls));
    BYTE *me = (BYTE *)GetModuleHandleA(NULL);
    void *e = (void *)1, *bad = no_page();
    SEE("entry of my first byte", LdrFindEntryForAddress(me, &e)), printf(" %d\n", e != (void *)1);
    e = (void *)1;
    SEE("entry of the byte before", LdrFindEntryForAddress(me - 1, &e)), printf(" %s\n", !e ? "NULL" : e == (void *)1 ? "untouched" : "written");
    e = (void *)1;
    SEE("entry of NULL", LdrFindEntryForAddress(NULL, &e)), printf(" %s\n", !e ? "NULL" : e == (void *)1 ? "untouched" : "written");
    LINE("entry for a bad place", LdrFindEntryForAddress(me, bad));
    LINE("redirected", LdrIsModuleSxsRedirected(me));
    LINE("redirected, no module", LdrIsModuleSxsRedirected(NULL));
    LINE("in a callout", RtlIsThreadWithinLoaderCallout());
    ULONG_PTR cookie;
    GET(LdrLockLoaderLock); GET(LdrUnlockLoaderLock);
    LdrLockLoaderLock(0, NULL, &cookie);
    LINE("in a callout, with the lock", RtlIsThreadWithinLoaderCallout());
    LdrUnlockLoaderLock(0, cookie);
}
/// Which questions wait for the loader's lock. The functions are found before it is taken.
static volatile LONG question;
static LdrEnumerateLoadedModules_t enumerate;
static LdrFindEntryForAddress_t entry_for;
static LdrGetDllFullName_t full_name;
static LdrGetDllHandleEx_t handle_ex;
static LdrGetDllHandleByName_t by_name;
static LdrAddRefDll_t add_reference;
static LdrGetProcedureAddressEx_t procedure;
static LdrGetDllHandleByMapping_t by_mapping;
static HMODULE own_module;
static void CALLBACK nothing(const void *entry, void *context, BOOLEAN *stop) { (void)entry, (void)context, (void)stop; }
static void questions(void) {
    STRING16 name, full;
    WCHAR text[300];
    void *out;
    struct { USHORT n, max; const char *text; } export = {5, 6, "Sleep"};
    set(&name, L"kernel32.dll"), full.Buffer = text, full.Length = 0, full.MaximumLength = sizeof text;
    switch (question) {
    case 0: entry_for(own_module, &out); break;
    case 1: full_name(own_module, &full); break;
    case 2: handle_ex(1, NULL, NULL, &name, &out); break;
    case 3: handle_ex(0, NULL, NULL, &name, &out); break;
    case 4: by_name(&name, NULL, &out); break;
    case 5: add_reference(0, own_module); break;
    case 6: procedure(own_module, &export, 0, &out, 0); break;
    case 7: LoadLibraryA("kernel32.dll"); break;
    case 8: by_mapping(own_module, &out); break;
    case 9: enumerate(FALSE, nothing, NULL); break;
    case 10: FreeLibrary(own_module); break;
    case 11: GetModuleHandleA("kernel32.dll"); break;
    case 12: GetModuleFileNameW(own_module, text, 300); break;
    }
}
static HANDLE begin;
/// A word that the thread writes once it has its answer: its end needs the lock too.
static volatile LONG has_answer;
static DWORD WINAPI waits(void *p) { (void)p, WaitForSingleObject(begin, INFINITE), questions(), has_answer = 1; return 0; }
static void lock_needed(void) {
    static const char *const what[] = {"LdrFindEntryForAddress", "LdrGetDllFullName", "LdrGetDllHandleEx 1", "LdrGetDllHandleEx 0", "LdrGetDllHandleByName",
        "LdrAddRefDll", "LdrGetProcedureAddressEx", "LoadLibrary", "LdrGetDllHandleByMapping", "LdrEnumerateLoadedModules", "FreeLibrary", "GetModuleHandle",
        "GetModuleFileName"};
    own_module = GetModuleHandleA("kernel32.dll");
    enumerate = (LdrEnumerateLoadedModules_t)nt("LdrEnumerateLoadedModules"), entry_for = (LdrFindEntryForAddress_t)nt("LdrFindEntryForAddress");
    full_name = (LdrGetDllFullName_t)nt("LdrGetDllFullName"), handle_ex = (LdrGetDllHandleEx_t)nt("LdrGetDllHandleEx");
    by_name = (LdrGetDllHandleByName_t)nt("LdrGetDllHandleByName"), add_reference = (LdrAddRefDll_t)nt("LdrAddRefDll");
    procedure = (LdrGetProcedureAddressEx_t)nt("LdrGetProcedureAddressEx"), by_mapping = (LdrGetDllHandleByMapping_t)nt("LdrGetDllHandleByMapping");
    GET(LdrLockLoaderLock); GET(LdrUnlockLoaderLock);
    for (question = 0; question < (LONG)ARRAYSIZE(what); question++) {
        ULONG_PTR cookie;
        begin = event(TRUE), has_answer = 0;
        HANDLE t = start(waits, NULL);
        Sleep(100);
        LdrLockLoaderLock(0, NULL, &cookie), SetEvent(begin);
        for (int i = 0; i < 50 && !has_answer; i++) Sleep(10);
        LONG then = has_answer;
        LdrUnlockLoaderLock(0, cookie), ends(t, 5000);
        printf("observe %s while another has the lock: %s\n", what[question], then ? "answered" : "waits");
    }
}
static void full_names(void) {
    GET(LdrGetDllFullName);
    HMODULE n = GetModuleHandleA("ntdll.dll");
    WCHAR text[300];
    STRING16 s = {0, sizeof text, text};
    SEE("ntdll's name", LdrGetDllFullName(n, &s));
    USHORT all = s.Length;
    printf(" %d, ends with a NUL: %d\n", s.Length == 2 * wcslen(L"C:\\Windows\\SYSTEM32\\ntdll.dll"), !text[all / 2]);
    static const int rooms[] = {0, 1, 2, 3, 4, 5, -3, -2, -1, 1000, 1001, 1002, 1003};
    for (size_t i = 0; i < ARRAYSIZE(rooms); i++) {
        memset(text, 0x77, sizeof text);
        s = (STRING16){6, (USHORT)(rooms[i] >= 1000 ? all + rooms[i] - 1000 : rooms[i] < 0 ? all + rooms[i] : rooms[i]), text};
        SEE("room", LdrGetDllFullName(n, &s));
        int written = 0;
        for (int k = 0; k < (int)sizeof text; k++) if (((BYTE *)text)[k] != 0x77) written = k + 1;
        printf(" of %s%d bytes: length %s%d, written up to %s%d\n", rooms[i] < 0 || rooms[i] >= 1000 ? "all" : "", rooms[i] >= 1000 ? rooms[i] - 1000 : rooms[i],
               s.Length > 20 ? "all" : "", s.Length > 20 ? s.Length - all : s.Length, written > 20 ? "all" : "", written > 20 ? written - all : written);
    }
    s = (STRING16){0, sizeof text, text};
    LINE("name of NULL", LdrGetDllFullName(NULL, &s));
    LINE("name of a place in a module", LdrGetDllFullName((BYTE *)n + 0x1000, &s));
    LINE("name of the module with bit 0", LdrGetDllFullName((BYTE *)n + 1, &s));
    LINE("name for NULL", LdrGetDllFullName(n, NULL));
    s = (STRING16){0, sizeof text, no_page()};
    LINE("name for a bad buffer", LdrGetDllFullName(n, &s));
}
static void handles(void) {
    GET(LdrGetDllHandleEx); GET(LdrGetDllHandleByName); GET(LdrGetDllHandleByMapping); GET(LdrAddRefDll); GET(LdrQueryModuleServiceTags);
    GET(LdrGetKnownDllSectionHandle);
    STRING16 name, other;
    void *bad = no_page(), *out;
    HMODULE k = GetModuleHandleA("kernel32.dll");
    set(&name, L"kernel32.dll"), set(&other, L"m11nosuch.dll");
    for (ULONG flags = 0; flags < 9; flags++) {
        out = (void *)1;
        SEE("handle, flags", LdrGetDllHandleEx(flags, NULL, NULL, &name, &out));
        printf(" %lu: %s\n", flags, out == k ? "found" : !out ? "NULL" : "untouched");
    }
    out = (void *)1;
    SEE("no such module", LdrGetDllHandleEx(0, NULL, NULL, &other, &out)), printf(" %s\n", !out ? "NULL" : "untouched");
    LINE("no name", LdrGetDllHandleEx(0, NULL, NULL, NULL, &out));
    LINE("no place, unchanged", LdrGetDllHandleEx(1, NULL, NULL, &name, NULL));
    LINE("no place", LdrGetDllHandleEx(0, NULL, NULL, &name, NULL));
    LINE("no place, pinned", LdrGetDllHandleEx(2, NULL, NULL, &name, NULL));
    LINE("a bad place", LdrGetDllHandleEx(1, NULL, NULL, &name, bad));
    LINE("a bad name", LdrGetDllHandleEx(1, NULL, NULL, bad, &out));
    ULONG chars = 0;
    LINE("with characteristics", LdrGetDllHandleEx(1, NULL, &chars, &name, &out));
    LINE("with a path", LdrGetDllHandleEx(1, L"C:\\", NULL, &name, &out));
    set(&other, L"KERNEL32");
    LINE("without .dll", LdrGetDllHandleEx(1, NULL, NULL, &other, &out));
    LINE("by a name without .dll", LdrGetDllHandleByName(&other, NULL, &out));
    out = (void *)1;
    SEE("by no name", LdrGetDllHandleByName(NULL, NULL, &out)), printf(" %s\n", !out ? "NULL" : "untouched");
    LINE("by name, no place", LdrGetDllHandleByName(&name, NULL, NULL));
    set(&other, L"m11nosuch.dll"), out = (void *)1;
    SEE("by a name that is none", LdrGetDllHandleByName(&other, NULL, &out)), printf(" %s\n", !out ? "NULL" : "untouched");
    SEE("by both names, one wrong", LdrGetDllHandleByName(&name, &other, &out)), printf("\n");
    out = (void *)1;
    SEE("by a mapping that is none", LdrGetDllHandleByMapping(bad, &out)), printf(" %s\n", !out ? "NULL" : "untouched");
    SEE("by a mapping of NULL", LdrGetDllHandleByMapping(NULL, &out)), printf("\n");
    SEE("by mapping", LdrGetDllHandleByMapping(k, &out)), printf(" %d\n", out == k);
    HMODULE data = LoadLibraryExA("version.dll", NULL, LOAD_LIBRARY_AS_IMAGE_RESOURCE);
    out = (void *)1;
    SEE("by a mapping of a DLL not loaded", LdrGetDllHandleByMapping(data, &out)), printf(" %s\n", !out ? "NULL" : out == (void *)1 ? "untouched" : "found");
    HMODULE v = LoadLibraryA("version.dll");
    SEE("by a mapping of a loaded DLL", LdrGetDllHandleByMapping(data, &out)), printf(" %d\n", out == v);
    data = LoadLibraryExA("version.dll", NULL, LOAD_LIBRARY_AS_DATAFILE), out = (void *)1;
    SEE("by a flat mapping of a loaded DLL", LdrGetDllHandleByMapping(data, &out)), printf(" %d\n", out == v);
    for (ULONG flags = 0; flags < 5; flags++) SEE("reference, flags", LdrAddRefDll(flags, v)), printf(" %lu\n", flags);
    LINE("reference to nothing", LdrAddRefDll(0, bad));
    LINE("reference to a place in a module", LdrAddRefDll(0, (BYTE *)k + 0x1000));
    ULONG tags[4] = {7, 7, 7, 7}, n = 4;
    SEE("service tags", LdrQueryModuleServiceTags(k, tags, &n)), printf(" %lu, %lu\n", n, tags[0]);
    n = 0;
    SEE("service tags, size 0", LdrQueryModuleServiceTags(k, NULL, &n)), printf(" %lu\n", n);
    LINE("service tags, no size", LdrQueryModuleServiceTags(k, tags, NULL));
    n = 4;
    SEE("service tags of nothing", LdrQueryModuleServiceTags(bad, tags, &n)), printf(" %lu\n", n);
    HANDLE h = NULL;
    SEE("known DLL", LdrGetKnownDllSectionHandle(L"kernel32.dll", FALSE, &h)), printf(" %d\n", h != NULL);
    if (h) {
        for (DWORD access = 1; access <= 0x20; access *= 2) printf("observe its section may be mapped with %#lx: %d\n", access, MapViewOfFile(h, access, 0, 0, 0) != NULL);
        CloseHandle(h), h = NULL;
    }
    SEE("no known DLL", LdrGetKnownDllSectionHandle(L"m11nosuch.dll", FALSE, &h)), printf(" %d\n", h != NULL);
    LINE("known DLL, empty name", LdrGetKnownDllSectionHandle(L"", FALSE, &h));
    LINE("known DLL, no name", LdrGetKnownDllSectionHandle(NULL, FALSE, &h));
    LINE("known DLL, no place", LdrGetKnownDllSectionHandle(L"kernel32.dll", FALSE, NULL));
    WCHAR *longest = calloc(70000, 2);
    for (int i = 0; i < 69000; i++) longest[i] = 'x';
    // 65536 units and the name of a known DLL, for a length that is cut to 16 bits.
    LINE("known DLL, 69000 units", LdrGetKnownDllSectionHandle(longest, FALSE, &h));
    longest[32700] = 0;
    LINE("known DLL, 32700 units", LdrGetKnownDllSectionHandle(longest, FALSE, &h));
}

// ------------------------------------------------------- notices and the unload trace

typedef struct { ULONG Flags; const STRING16 *Full, *Base; void *DllBase; ULONG Size; } NOTICE;
NT(void *, RtlGetUnloadEventTrace, void);
NT(void, RtlGetUnloadEventTraceEx, ULONG **, ULONG **, void **);
typedef struct { void *Base; SIZE_T Size; ULONG Sequence, Stamp, Sum; WCHAR Name[32]; ULONG Version[2]; } EVENT;
static BOOL quiet;
static void CALLBACK hears(ULONG reason, const NOTICE *n, void *context) {
    if (quiet) return;
    EVENT *e = ((RtlGetUnloadEventTrace_t)nt("RtlGetUnloadEventTrace"))();
    int in = 0;
    for (int i = 0; i < 64; i++) in += e[i].Base == n->DllBase;
    printf("observe notice %lu to %d: flags %#lx, name %d %d, base %d, size %d, lock %ld, in the unload trace %d\n", reason, *(int *)context, n->Flags,
           !_wcsnicmp(n->Base->Buffer, L"version.dll", 11), n->Full->Length > n->Base->Length, n->DllBase == GetModuleHandleA("version.dll"), n->Size > 0x1000,
           lock_state(), in);
}
static void *own_cookie;
static void CALLBACK ends_itself(ULONG reason, const NOTICE *n, void *context) {
    (void)n, (void)context;
    LINE("a function ends its own", ((LdrUnregisterDllNotification_t)nt("LdrUnregisterDllNotification"))(own_cookie));
    printf("observe at reason %lu\n", reason);
}
static void notices(void) {
    GET(LdrRegisterDllNotification); GET(LdrUnregisterDllNotification); GET(RtlGetUnloadEventTrace); GET(RtlGetUnloadEventTraceEx);
    int one = 1, two = 2;
    void *a = NULL, *b = NULL;
    lock_state();
    LINE("flags", LdrRegisterDllNotification(1, hears, &one, &a));
    LINE("no function", LdrRegisterDllNotification(0, NULL, &one, &a));
    LINE("no cookie", LdrRegisterDllNotification(0, hears, &one, NULL));
    quiet = TRUE, LoadLibraryA("winmm.dll"), quiet = FALSE;
    LINE("one", LdrRegisterDllNotification(0, hears, &one, &a));
    LINE("two", LdrRegisterDllNotification(0, hears, &two, &b));
    LdrRegisterDllNotification(0, ends_itself, NULL, &own_cookie);
    HMODULE v = LoadLibraryA("version.dll");
    ULONG size = ((IMAGE_NT_HEADERS *)((BYTE *)v + ((IMAGE_DOS_HEADER *)v)->e_lfanew))->OptionalHeader.SizeOfImage;
    ULONG sum = ((IMAGE_NT_HEADERS *)((BYTE *)v + ((IMAGE_DOS_HEADER *)v)->e_lfanew))->OptionalHeader.CheckSum;
    FreeLibrary(v);
    LINE("ended", LdrUnregisterDllNotification(a));
    LINE("ended again", LdrUnregisterDllNotification(a));
    LINE("NULL ended", LdrUnregisterDllNotification(NULL));
    LdrUnregisterDllNotification(b);
    EVENT *e = RtlGetUnloadEventTrace();
    printf("observe the first event: sequence %lu, base %d, size %d, sum %d, name %d %d, version %#lx %#lx\n", e->Sequence, e->Base == v, e->Size == size,
           e->Sum == sum, (int)wcslen(e->Name), !_wcsicmp(e->Name, L"version.dll"), e->Version[0], e->Version[1]);
    FreeLibrary(LoadLibraryA("version.dll"));
    printf("observe the second event: sequence %lu, base %d\n", e[1].Sequence, e[1].Base != NULL);
    for (int i = 0; i < 70; i++) FreeLibrary(LoadLibraryA("version.dll"));
    printf("observe after 72 unloads: sequences %lu %lu %lu %lu\n", e[0].Sequence, e[7].Sequence, e[8].Sequence, e[63].Sequence);
    ULONG *each = NULL, *count = NULL;
    void *array = NULL;
    SEE("RtlGetUnloadEventTraceEx", (RtlGetUnloadEventTraceEx(&each, &count, &array), 0));
    printf(" size %lu, count %lu, array %d, points to it %d\n", *each, *count, array == e, *(void **)array == e);
    LINE("  without places", (RtlGetUnloadEventTraceEx(NULL, NULL, NULL), 0));
}

// ------------------------------------------------------- files as data, checksums

NT(LONG, LdrAddLoadAsDataTable, void *, const WCHAR *, SIZE_T, HANDLE, void *);
NT(LONG, LdrGetFileNameFromLoadAsDataTable, void *, WCHAR **);
NT(LONG, LdrRemoveLoadAsDataTable, void *, void **, SIZE_T *, ULONG);
NT(LONG, LdrVerifyImageMatchesChecksum, HANDLE, void *, void *, USHORT *);
NT(LONG, LdrVerifyImageMatchesChecksumEx, HANDLE, void *);

static void data_table(void) {
    GET(LdrAddLoadAsDataTable); GET(LdrGetFileNameFromLoadAsDataTable); GET(LdrRemoveLoadAsDataTable);
    BYTE *view = VirtualAlloc(NULL, 0x10000, MEM_RESERVE | MEM_COMMIT, PAGE_READWRITE);
    WCHAR *name = (void *)1;
    void *base = (void *)1;
    SIZE_T size = 77;
    LINE("name of a file not there", LdrGetFileNameFromLoadAsDataTable(view + 1, &name));
    printf("observe name %s\n", !name ? "NULL" : "untouched");
    SEE("removed, not there", LdrRemoveLoadAsDataTable(view + 1, &base, &size, 0)), printf(" base %d size %d\n", base == (void *)1, (int)size);
    LINE("added", LdrAddLoadAsDataTable(view + 1, L"C:\\m11\\data.dll", 0x1234, NULL, NULL));
    LINE("added again", LdrAddLoadAsDataTable(view + 1, L"C:\\m11\\other.dll", 0x2345, NULL, NULL));
    SEE("name", LdrGetFileNameFromLoadAsDataTable(view + 1, &name)), printf(" %ls\n", raised || !name || name == (void *)1 ? L"-" : name);
    SEE("name without the bit", LdrGetFileNameFromLoadAsDataTable(view, &name)), printf("\n");
    LINE("name, no place", LdrGetFileNameFromLoadAsDataTable(view + 1, NULL));
    LINE("removed, bad base", LdrRemoveLoadAsDataTable(view + 1, no_page(), &size, 0));
    LINE("name after that", LdrGetFileNameFromLoadAsDataTable(view + 1, &name));
    SEE("removed", LdrRemoveLoadAsDataTable(view + 1, &base, &size, 0)), printf(" base %d size %#x\n", base == view, (int)size);
    SEE("removed again", LdrRemoveLoadAsDataTable(view + 1, &base, &size, 0)), printf("\n");
    SEE("and again", LdrRemoveLoadAsDataTable(view + 1, NULL, NULL, 0)), printf("\n");
    LINE("added without a name", LdrAddLoadAsDataTable(view + 2, NULL, 0x1234, NULL, NULL));
    LINE("removed without places", LdrRemoveLoadAsDataTable(view + 2, NULL, NULL, 0));
    HMODULE v = LoadLibraryExA("version.dll", NULL, LOAD_LIBRARY_AS_DATAFILE);
    SEE("name of a data file", LdrGetFileNameFromLoadAsDataTable(v, &name)), printf(" %d\n", !raised && name && name != (void *)1 && wcsstr(name, L"ersion.dll") != NULL);
    FreeLibrary(v);
}

/// The file at `path` with 4 bytes at `at` (from the NT headers) changed, its checksum made
/// right if `sum`.
static HANDLE changed(const char *path, DWORD at, DWORD value, BOOL sum) {
    static BYTE bytes[1 << 20];
    char from[MAX_PATH];
    DWORD n = 0;
    GetModuleFileNameA(NULL, from, MAX_PATH);
    HANDLE f = CreateFileA(from, GENERIC_READ, FILE_SHARE_READ, NULL, OPEN_EXISTING, 0, NULL);
    ReadFile(f, bytes, sizeof bytes, &n, NULL), CloseHandle(f);
    DWORD head = *(DWORD *)(bytes + 0x3C);
    if (at) *(DWORD *)(bytes + head + at) = value;
    if (sum) {
        ULONG total = 0;
        *(DWORD *)(bytes + head + 0x58) = 0;
        for (DWORD i = 0; i < n; i += 2) total += *(WORD *)(bytes + i), total = (total & 0xFFFF) + (total >> 16);
        *(DWORD *)(bytes + head + 0x58) = total + n;
    }
    f = CreateFileA(path, GENERIC_WRITE, 0, NULL, CREATE_ALWAYS, 0, NULL);
    WriteFile(f, bytes, n, &n, NULL), CloseHandle(f);
    return CreateFileA(path, GENERIC_READ | GENERIC_EXECUTE, FILE_SHARE_READ, NULL, OPEN_EXISTING, 0, NULL);
}
static int imports;
static void CALLBACK import(void *p, const char *name) { (void)p, imports += name && *name; }
static void CALLBACK import_raises(void *p, const char *name) { (void)p, (void)name, imports++, RaiseException(0xE0000002, 0, 0, NULL); }
static void checksums(void) {
    GET(LdrVerifyImageMatchesChecksum); GET(LdrVerifyImageMatchesChecksumEx);
    char path[MAX_PATH];
    GetTempPathA(sizeof path - 32, path), sprintf(path + strlen(path), "m11ldrp%lu.exe", GetCurrentProcessId());
    USHORT c = 0;
    HANDLE f = changed(path, 0, 0, TRUE);
    SEE("right sum", LdrVerifyImageMatchesChecksum(f, import, NULL, &c)), printf(" characteristics %#x, imports %d\n", c, imports > 0);
    imports = 0, c = 0;
    SEE("a callback that raises", LdrVerifyImageMatchesChecksum(f, import_raises, NULL, &c)), printf(" called %d, characteristics %#x\n", imports, c);
    LINE("no callback, no characteristics", LdrVerifyImageMatchesChecksum(f, NULL, NULL, NULL));
    LINE("a bad place", LdrVerifyImageMatchesChecksum(f, NULL, NULL, no_page()));
    SEE("the handle's bit 0", LdrVerifyImageMatchesChecksum((HANDLE)((ULONG_PTR)f | 1), import, NULL, &c)), printf(" characteristics %#x\n", c);
    typedef struct { HANDLE Section; ULONG Access; void *Attributes; ULONG Protection, Allocation; } SECTION_INFO;
    struct { ULONG Size, Flags; void *Callback, *Parameter; SECTION_INFO Section; USHORT Characteristics; } i;
    for (ULONG flags = 0; flags < 17; flags += flags < 8 ? 1 : 8) {
        memset(&i, 0, sizeof i), imports = 0;
        i.Size = sizeof i, i.Flags = flags, i.Callback = import;
        i.Section.Access = SECTION_MAP_READ | SECTION_QUERY, i.Section.Protection = PAGE_READONLY, i.Section.Allocation = SEC_COMMIT;
        SEE("Ex, flags", LdrVerifyImageMatchesChecksumEx(f, &i));
        printf(" %lu: imports %d, section %d, characteristics %#x\n", flags, imports > 0, i.Section.Section != NULL, i.Characteristics);
    }
    i.Flags = 0;
    static const int sizes[] = {0, 8, 16, -1, 1, 8};
    for (size_t k = 0; k < ARRAYSIZE(sizes); k++) i.Size = sizes[k] <= 0 || k > 3 ? (ULONG)(sizeof i + sizes[k]) : (ULONG)sizes[k], SEE("Ex, size", LdrVerifyImageMatchesChecksumEx(f, &i)), printf(" case %d\n", (int)k);
    LINE("Ex, NULL", LdrVerifyImageMatchesChecksumEx(f, NULL));
    CloseHandle(f);
    // PE32+ has the import directory at 0x90, PE32 at 0x80.
    DWORD dir = sizeof(void *) == 8 ? 0x90 : 0x80;
    imports = 0;
    f = changed(path, dir, 0x7FFFFFF0, TRUE), SEE("imports outside the file", LdrVerifyImageMatchesChecksum(f, import, NULL, &c)), printf(" imports %d\n", imports), CloseHandle(f);
    f = changed(path, 8, 0x12345678, FALSE), SEE("another stamp, the old sum", LdrVerifyImageMatchesChecksum(f, import, NULL, &c)), printf("\n"), CloseHandle(f);
    f = changed(path, 0x58, 0, FALSE), SEE("sum 0", LdrVerifyImageMatchesChecksum(f, import, NULL, &c)), printf("\n"), CloseHandle(f);
    f = changed(path, 0, 0, TRUE), CloseHandle(f);
    f = CreateFileA(path, GENERIC_WRITE, 0, NULL, TRUNCATE_EXISTING, 0, NULL);
    DWORD n;
    WriteFile(f, "MZ, but no image", 16, &n, NULL), CloseHandle(f);
    f = CreateFileA(path, GENERIC_READ | GENERIC_EXECUTE, FILE_SHARE_READ, NULL, OPEN_EXISTING, 0, NULL);
    LINE("16 bytes", LdrVerifyImageMatchesChecksum(f, import, NULL, &c)), CloseHandle(f);
    LINE("no file", LdrVerifyImageMatchesChecksum(NULL, import, NULL, &c));
    DeleteFileA(path);
}

// ------------------------------------------------------- resources and messages

NT(LONG, LdrFindResource_U, void *, ULONG_PTR *, ULONG, void **);
NT(LONG, LdrFindResourceDirectory_U, void *, ULONG_PTR *, ULONG, void **);
NT(LONG, LdrFindResourceEx_U, ULONG, void *, ULONG_PTR *, ULONG, void **);
NT(LONG, LdrAccessResource, void *, void *, void **, ULONG *);
NT(LONG, LdrEnumResources, void *, ULONG_PTR *, ULONG, ULONG *, void *);
NT(LONG, RtlFindMessage, void *, ULONG, ULONG, ULONG, void **);
NT(LONG, RtlLoadString, void *, ULONG, const WCHAR *, ULONG, const WCHAR **, USHORT *, WCHAR *, ULONG *);
NT(LONG, LdrResFindResource, void *, const WCHAR *, const WCHAR *, const WCHAR *, void **, SIZE_T *, WCHAR *, ULONG *, ULONG);
NT(LONG, RtlFormatMessage, const WCHAR *, ULONG, BOOLEAN, BOOLEAN, BOOLEAN, void *, WCHAR *, ULONG, ULONG *);
NT(LONG, RtlFormatMessageEx, const WCHAR *, ULONG, BOOLEAN, BOOLEAN, BOOLEAN, void *, WCHAR *, ULONG, ULONG *, void *);

/// A file with resources of its own, mapped as data in the way that `flags` says: a version
/// in two languages, a message table with message 0x101, the string 1.
static HMODULE own_resources(DWORD flags) {
    static const struct { ULONG blocks, low, high, offset; USHORT length, flags; WCHAR text[6]; } table = {1, 0x101, 0x101, 16, 16, 1, L"told\n"};
    static WCHAR strings[24];
    BYTE version[200] = {1};
    char path[MAX_PATH];
    DWORD n;
    strings[1] = 4, memcpy(strings + 2, L"text", 8);
    pw_res r[] = {{NULL, 16, NULL, 1, 0x409, version, 200}, {NULL, 16, NULL, 1, 0x407, version, 100}, {NULL, 11, NULL, 1, 0x409, &table, sizeof table},
                  {NULL, 6, NULL, 1, 0x409, strings, sizeof strings}, {L"TAG", 0, L"ONE", 0, 0, "neutral", 7}};
    pw_build(PW_CHECKSUM, 0x180000000ull, r, ARRAYSIZE(r));
    GetTempPathA(sizeof path - 32, path), sprintf(path + strlen(path), "m11ldrp%lu%lx.dll", GetCurrentProcessId(), flags);
    HANDLE f = CreateFileA(path, GENERIC_WRITE, 0, NULL, CREATE_ALWAYS, 0, NULL);
    WriteFile(f, pw_file, pw_len, &n, NULL), CloseHandle(f);
    HMODULE m = LoadLibraryExA(path, NULL, flags);
    f = CreateFileA(path, DELETE, FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE, NULL, OPEN_EXISTING, FILE_FLAG_DELETE_ON_CLOSE, NULL);
    printf("observe my resources: %d\n", m != NULL);
    return m;
}
static void resources(void) {
    GET(LdrFindResource_U); GET(LdrFindResourceDirectory_U); GET(LdrFindResourceEx_U); GET(LdrAccessResource); GET(LdrEnumResources);
    GET(LdrResFindResource);
    HMODULE k = own_resources(LOAD_LIBRARY_AS_IMAGE_RESOURCE | LOAD_LIBRARY_AS_DATAFILE);
    ULONG_PTR path[4] = {16, 1, 0, 0};
    void *e = (void *)1, *bad = no_page(), *data;
    for (ULONG level = 0; level < 5; level++) {
        e = (void *)1;
        SEE("resource, level", LdrFindResource_U(k, path, level, &e)), printf(" %lu: %d\n", level, e != (void *)1);
        e = (void *)1;
        SEE("directory, level", LdrFindResourceDirectory_U(k, path, level, &e)), printf(" %lu: %d\n", level, e != (void *)1);
    }
    LINE("resource, no path", LdrFindResource_U(k, NULL, 3, &e));
    LINE("resource, bad path", LdrFindResource_U(k, bad, 3, &e));
    LINE("resource, no place", LdrFindResource_U(k, path, 3, NULL));
    LINE("resource, bad place", LdrFindResource_U(k, path, 3, bad));
    LINE("resource of NULL", LdrFindResource_U(NULL, path, 3, &e));
    LINE("resource of no module", LdrFindResource_U(bad, path, 3, &e));
    for (ULONG flags = 1; flags; flags <<= 1) SEE("resource, flags", LdrFindResourceEx_U(flags, k, path, 3, &e)), printf(" %#lx\n", flags);
    LdrFindResource_U(k, path, 3, &e);
    ULONG size = 0;
    SEE("access", LdrAccessResource(k, e, &data, &size)), printf(" %d\n", size > 100);
    LINE("access, no places", LdrAccessResource(k, e, NULL, NULL));
    LINE("access, bad place", LdrAccessResource(k, e, bad, NULL));
    LINE("access, bad entry", LdrAccessResource(k, bad, &data, &size));
    LINE("access, no entry", LdrAccessResource(k, NULL, &data, &size));
    LINE("access, no module", LdrAccessResource(NULL, e, &data, &size));
    ULONG count = 0;
    static BYTE list[4096];
    SEE("list, no room", LdrEnumResources(k, path, 1, &count, NULL)), printf(" %d\n", count > 0);
    count = 50;
    SEE("list", LdrEnumResources(k, path, 1, &count, list)), printf(" %d\n", count > 0);
    count = 50;
    LINE("list, bad place", LdrEnumResources(k, path, 1, &count, bad)), printf("observe count %lu\n", count);
    LINE("list, no count", LdrEnumResources(k, path, 1, NULL, list));
    count = 50;
    SEE("list, level 4", LdrEnumResources(k, path, 4, &count, list)), printf(" %lu\n", count);
    count = 50, path[0] = 999;
    SEE("list of a type that is none", LdrEnumResources(k, path, 1, &count, list)), printf(" %lu\n", count);
    static const ULONG_PTR ids[][3] = {{16, 1, 0x409}, {16, 1, 0x407}, {16, 1, 0x410}, {16, 1, 0x400}, {16, 1, 0x809}, {16, 0, 0}, {16, 2, 0}, {0, 0, 0}, {0x10000, 1, 0},
                                       {(ULONG_PTR)L"TAG", (ULONG_PTR)L"ONE", 0}, {(ULONG_PTR)L"tag", (ULONG_PTR)L"one", 0}, {(ULONG_PTR)L"TAG", (ULONG_PTR)L"ONE", 0x409},
                                       {(ULONG_PTR)L"#16", 1, 0}, {(ULONG_PTR)L"", 1, 0}};
    for (size_t i = 0; i < ARRAYSIZE(ids); i++) {
        ULONG n = 0;
        SEE("resource of ids", LdrFindResource_U(k, (ULONG_PTR *)ids[i], 3, &e));
        if (!raised && i != 8) GUARD(LdrAccessResource(k, e, &data, &n));
        printf(" %d: %lu bytes\n", (int)i, n);
    }
    // The name of the language that was found, in a buffer that is short.
    SIZE_T length;
    WCHAR culture[90];
    for (ULONG room = 0; room < 8; room++) {
        ULONG n = room;
        memset(culture, 0x77, sizeof culture);
        SEE("culture, room", LdrResFindResource(k, MAKEINTRESOURCEW(16), MAKEINTRESOURCEW(1), NULL, &data, &length, culture, &n, 0));
        printf(" %lu: %lu, first unit %#x\n", room, n, culture[0]);
    }
}
static void messages(void) {
    GET(RtlFindMessage); GET(RtlLoadString); GET(RtlFormatMessage); GET(RtlFormatMessageEx);
    HMODULE n = own_resources(LOAD_LIBRARY_AS_IMAGE_RESOURCE | LOAD_LIBRARY_AS_DATAFILE), u = n;
    void *e = (void *)1, *bad = no_page();
    SEE("message", RtlFindMessage(n, 11, 0, 0x101, &e)), printf(" %d\n", e != (void *)1);
    e = (void *)1;
    SEE("no such message", RtlFindMessage(n, 11, 0, 0xC0ABCDEF, &e)), printf(" %s\n", e == (void *)1 ? "untouched" : "written");
    LINE("message, no place", RtlFindMessage(n, 11, 0, 0x101, NULL));
    LINE("message, bad place", RtlFindMessage(n, 11, 0, 0x101, bad));
    LINE("message of NULL", RtlFindMessage(NULL, 11, 0, 5, &e));
    const WCHAR *s = NULL;
    USHORT len = 7;
    static const ULONG languages[] = {0, 0x407, 0x409, 0x400, 0x800, 0x1009, 0xFFFF};
    for (size_t i = 0; i < ARRAYSIZE(languages); i++) SEE("message, language", RtlFindMessage(n, 11, languages[i], 0x101, &e)), printf(" %#lx\n", languages[i]);
    for (ULONG flags = 0; flags < 5; flags++) SEE("string, flags", RtlLoadString(u, 1, NULL, flags, &s, &len, NULL, NULL)), printf(" %lu\n", flags);
    LINE("string, no such language", RtlLoadString(u, 1, L"xx-YY", 0, &s, &len, NULL, NULL));
    LINE("string, no place", RtlLoadString(u, 1, NULL, 0, NULL, &len, NULL, NULL));
    // The text, with a context that says how far it is (phnt's PARSE_MESSAGE_CONTEXT).
    struct { ULONG Flags, SavedColumn; SIZE_T Source, Written, Room; void *Arguments; ULONG_PTR behind[4]; } c;
    WCHAR out[64];
    ULONG_PTR args[] = {(ULONG_PTR)L"one", 2, (ULONG_PTR)L"three"};
    for (int room = 0; room < 64; room += room < 24 ? 8 : 20)
        for (int zero = 0; zero < 3; zero++) {
            ULONG need = 77;
            memset(&c, zero == 1 ? 0 : 0x77, sizeof c), memset(out, 0, sizeof out), c.Flags = 0;
            SEE("Ex, room", RtlFormatMessageEx(L"a %1!s! b %2!d! c %3!s! d", 0, FALSE, FALSE, TRUE, args, out, room * 2, &need, zero == 2 ? NULL : (void *)&c));
            printf(" %d, context %d: %lu '%ls'", room, zero, need, out);
            if (zero != 2) printf(" flags %#lx column %#lx source %d written %d room %d arguments %d", c.Flags, c.SavedColumn, (int)c.Source, (int)c.Written, (int)c.Room, (int)((BYTE *)c.Arguments - (BYTE *)args));
            printf("\n");
        }
    // On from where a short buffer ended.
    memset(&c, 0, sizeof c);
    for (int i = 0; i < 5; i++) {
        ULONG need = 77;
        memset(out, 0, sizeof out);
        SEE("Ex, on", RtlFormatMessageEx(L"a %1!s! b %2!d! c %3!s! d", 0, FALSE, FALSE, TRUE, args, out, i < 2 ? 16 : 100, &need, &c));
        printf(" %d: %lu '%ls' flags %#lx source %d written %d\n", i, need, out, c.Flags, (int)c.Source, (int)c.Written);
    }
    ULONG need = 77;
    LINE("no format", RtlFormatMessage(NULL, 0, FALSE, FALSE, TRUE, args, out, sizeof out, &need));
    LINE("no buffer", RtlFormatMessage(L"a", 0, FALSE, FALSE, TRUE, args, NULL, 64, &need));
    LINE("no buffer, no room", RtlFormatMessage(L"a", 0, FALSE, FALSE, TRUE, args, NULL, 0, &need));
    LINE("no needed", RtlFormatMessage(L"a", 0, FALSE, FALSE, TRUE, args, out, sizeof out, NULL));
    LINE("bad needed", RtlFormatMessage(L"a", 0, FALSE, FALSE, TRUE, args, out, sizeof out, bad));
    LINE("bad format", RtlFormatMessage(bad, 0, FALSE, FALSE, TRUE, args, out, sizeof out, &need));
    LINE("bad argument", RtlFormatMessage(L"%1!s!", 0, FALSE, FALSE, TRUE, (void *)&bad, out, sizeof out, &need));
    LINE("arguments missing", RtlFormatMessage(L"%1!s!", 0, FALSE, FALSE, TRUE, NULL, out, sizeof out, &need));
}

// ------------------------------------------------------- activation contexts

typedef struct { void *Previous, *Context; ULONG Flags; } FRAME;
#ifdef _WIN64
#define FAST __stdcall
#else
#define FAST __fastcall
#endif
typedef void *(FAST *activate_t)(void *, void *);
typedef void *(FAST *deactivate_t)(void *);
NT(LONG, RtlGetActiveActivationContext, HANDLE *);
NT(LONG, RtlActivateActivationContextEx, ULONG, void *, HANDLE, ULONG_PTR *);
NT(LONG, RtlQueryInformationActivationContext, ULONG, HANDLE, void *, ULONG, void *, SIZE_T, SIZE_T *);
NT(LONG, RtlFindActivationContextSectionString, ULONG, const GUID *, ULONG, const STRING16 *, void *);
NT(LONG, RtlQueryActivationContextApplicationSettings, ULONG, HANDLE, const WCHAR *, const WCHAR *, WCHAR *, SIZE_T, SIZE_T *);
NT(LONG, RtlAllocateActivationContextStack, void **);
NT(BOOLEAN, RtlIsActivationContextActive, HANDLE);
NT(LONG, RtlZombifyActivationContext, HANDLE);

static HANDLE context(void) {
    static const char text[] = "<assembly xmlns='urn:schemas-microsoft-com:asm.v1' manifestVersion='1.0'><assemblyIdentity type='win32' name='m11.probe' version='1.0.0.0'/>"
                               "<file name='m11ldrx.dll'/></assembly>";
    char path[MAX_PATH];
    DWORD n;
    GetTempPathA(sizeof path - 32, path), sprintf(path + strlen(path), "m11ldrp%lu.manifest", GetCurrentProcessId());
    HANDLE f = CreateFileA(path, GENERIC_WRITE, 0, NULL, CREATE_ALWAYS, 0, NULL);
    WriteFile(f, text, sizeof text - 1, &n, NULL), CloseHandle(f);
    ACTCTXA a = {.cbSize = sizeof a, .lpSource = path};
    HANDLE h = CreateActCtxA(&a);
    DeleteFileA(path);
    return h;
}
static void contexts(void) {
    GET(RtlGetActiveActivationContext); GET(RtlActivateActivationContextEx); GET(RtlQueryInformationActivationContext); GET(RtlIsActivationContextActive);
    GET(RtlFindActivationContextSectionString); GET(RtlQueryActivationContextApplicationSettings); GET(RtlAllocateActivationContextStack);
    GET(RtlZombifyActivationContext);
    activate_t activate = (activate_t)nt("RtlActivateActivationContextUnsafeFast");
    deactivate_t deactivate = (deactivate_t)nt("RtlDeactivateActivationContextUnsafeFast");
    HANDLE h = context(), active = NULL;
    void *bad = no_page();
    printf("observe context: %d\n", h != INVALID_HANDLE_VALUE);
    // The frame of a caller's own, whose words are looked at one by one.
    void *words[16];
    memset(words, 0x77, sizeof words);
    words[0] = (void *)(sizeof(void *) == 8 ? 0x48ULL : 0x24ULL), *(ULONG *)&words[1] = 1;
    void *frame = activate(words, h);
    RtlGetActiveActivationContext(&active);
    printf("observe fast: active %d, answers %d bytes in", active == h, frame ? (int)((BYTE *)frame - (BYTE *)words) : -1);
    for (int i = 0; i < 12; i++) {
        ULONG_PTR w = (ULONG_PTR)words[i];
        printf(", %s", w == (ULONG_PTR)h ? "context" : w == (ULONG_PTR)0x7777777777777777ULL ? "-" : w == (ULONG_PTR)words ? "itself" : w < 0x1000 ? (w ? "small" : "0") : (ULONG)w == 0x77777777 ? "-" : "other");
        if (w && w < 0x1000) printf(" %#x", (int)w);
    }
    printf("\n");
    LINE("is active", RtlIsActivationContextActive(h));
    void *back = deactivate(words);
    printf("observe fast, off: answers %s\n", !back ? "NULL" : back == frame ? "the frame" : "something else");
    LINE("is active then", RtlIsActivationContextActive(h));
    LINE("NULL is active", RtlIsActivationContextActive(NULL));
    if (active) ReleaseActCtx(active);
    ULONG_PTR cookie = 0;
    void *teb = NtCurrentTeb();
    for (ULONG flags = 0; flags < 5; flags++) {
        cookie = 0;
        SEE("activate, flags", RtlActivateActivationContextEx(flags, teb, h, &cookie)), printf(" %lu: %d\n", flags, cookie != 0);
        if (cookie) { if (flags) AddRefActCtx(h); DeactivateActCtx(0, cookie); }
    }
    LINE("activate, no cookie", RtlActivateActivationContextEx(0, teb, h, NULL));
    LINE("activate -1", RtlActivateActivationContextEx(0, teb, INVALID_HANDLE_VALUE, &cookie));
    LINE("active, no place", RtlGetActiveActivationContext(NULL));
    void *stack = NULL;
    SEE("a stack", RtlAllocateActivationContextStack(&stack)), printf(" %d\n", stack != NULL);
    void *was = stack;
    SEE("a stack over it", RtlAllocateActivationContextStack(&stack)), printf(" the same %d\n", stack == was);
    LINE("a stack, no place", RtlAllocateActivationContextStack(NULL));
    LINE("zombify NULL", RtlZombifyActivationContext(NULL));
    LINE("zombify -1", RtlZombifyActivationContext(INVALID_HANDLE_VALUE));
    BYTE b[2000];
    SIZE_T n;
    for (ULONG class = 0; class < 9; class++) {
        ULONG first = 1;
        n = 77;
        SEE("query, class", RtlQueryInformationActivationContext(0, h, class == 3 ? &first : NULL, class, b, sizeof b, &n)), printf(" %lu: %d\n", class, n == 77 ? -1 : n > 0);
        n = 77;
        SEE("  no room", RtlQueryInformationActivationContext(0, h, class == 3 ? &first : NULL, class, NULL, 0, &n)), printf(" %d\n", n == 77 ? -1 : n > 0);
        SEE("  no room, no size", RtlQueryInformationActivationContext(0, h, class == 3 ? &first : NULL, class, NULL, 0, NULL)), printf("\n");
        SEE("  a bad place", RtlQueryInformationActivationContext(0, h, class == 3 ? &first : NULL, class, bad, 2000, &n)), printf("\n");
        SEE("  a bad size", RtlQueryInformationActivationContext(0, h, class == 3 ? &first : NULL, class, b, sizeof b, bad)), printf("\n");
        ReleaseActCtx(NULL);
    }
    STRING16 name;
    set(&name, L"m11ldrx.dll");
    ActivateActCtx(h, &cookie);
    ACTCTX_SECTION_KEYED_DATA d = {.cbSize = sizeof d};
    SEE("string", RtlFindActivationContextSectionString(0, NULL, 2, &name, &d)), printf(" roster %lu\n", d.ulAssemblyRosterIndex);
    static const ULONG sizes[] = {0, 1, 0x20, 0x24, 0x28, 0x2C, 0x30, 0x38, 0x40, 0x48, 0x50, 0x100};
    for (size_t i = 0; i < ARRAYSIZE(sizes); i++) {
        ULONGLONG room[40];
        memset(room, 0x77, sizeof room), *(ULONG *)room = sizes[i];
        SEE("string, size", RtlFindActivationContextSectionString(1, NULL, 2, &name, room));
        int last = 0;
        for (int k = 4; k < (int)sizeof room; k++) if (((BYTE *)room)[k] != 0x77) last = k + 1;
        printf(" %#lx: written up to %#x\n", sizes[i], last);
    }
    LINE("string, no data", RtlFindActivationContextSectionString(0, NULL, 2, &name, NULL));
    LINE("string, bad data", RtlFindActivationContextSectionString(0, NULL, 2, &name, bad));
    LINE("string, no name", RtlFindActivationContextSectionString(0, NULL, 2, NULL, &d));
    LINE("string, bad name", RtlFindActivationContextSectionString(0, NULL, 2, bad, &d));
    for (ULONG flags = 1; flags < 0x20; flags <<= 1) SEE("string, flags", RtlFindActivationContextSectionString(flags, NULL, 2, &name, &d)), printf(" %#lx: %d\n", flags, d.hActCtx == h);
    for (ULONG id = 0; id < 15; id++) SEE("string, section", RtlFindActivationContextSectionString(0, NULL, id, &name, &d)), printf(" %lu\n", id);
    WCHAR w[20];
    LINE("setting, none", RtlQueryActivationContextApplicationSettings(0, h, NULL, L"m11none", w, 20, &n));
    LINE("setting, no name", RtlQueryActivationContextApplicationSettings(0, h, NULL, NULL, w, 20, &n));
    LINE("setting, flags", RtlQueryActivationContextApplicationSettings(1, h, NULL, L"dpiAware", w, 20, &n));
}

// ------------------------------------------------------- debug information

NT(LONG, LdrQueryProcessModuleInformation, void *, ULONG, ULONG *);
NT(void *, RtlCreateQueryDebugBuffer, ULONG, BOOLEAN);
NT(LONG, RtlDestroyQueryDebugBuffer, void *);
NT(LONG, RtlQueryProcessDebugInformation, HANDLE, ULONG, void *);
NT(void *, RtlCommitDebugInfo, void *, SIZE_T);
NT(void, RtlDeCommitDebugInfo, void *, void *, SIZE_T);

static void debugging(void) {
    GET(LdrQueryProcessModuleInformation); GET(RtlCreateQueryDebugBuffer); GET(RtlDestroyQueryDebugBuffer); GET(RtlQueryProcessDebugInformation);
    GET(RtlCommitDebugInfo); GET(RtlDeCommitDebugInfo);
    ULONG need = 0;
    BYTE *b = VirtualAlloc(NULL, 0x20000, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE);
    LINE("modules, no room", LdrQueryProcessModuleInformation(NULL, 0, &need));
    LINE("modules, no size", LdrQueryProcessModuleInformation(NULL, 0, NULL));
    LINE("modules, NULL with a size", LdrQueryProcessModuleInformation(NULL, 0x20000, &need));
    b[4] = 0x77;
    ULONG n = 77;
    SEE("modules, one byte short", LdrQueryProcessModuleInformation(b, need - 1, &n)), printf(" needs the same %d, count %lu, written behind %d\n", n == need, *(ULONG *)b, b[4] != 0x77 || b[8] != 0);
    memset(b, 0, 0x20000);
    SEE("modules, room for one", LdrQueryProcessModuleInformation(b, 8 + (sizeof(void *) == 8 ? 296 : 284), &n)), printf(" count %lu, first written %d\n", *(ULONG *)b, b[sizeof(void *) == 8 ? 0x18 : 0xC] || b[0x1A]);
    LINE("modules, a bad size", LdrQueryProcessModuleInformation(NULL, 0, no_page()));
    LINE("modules, a bad place", LdrQueryProcessModuleInformation(no_page(), 0x20000, &n));
    printf("observe the lock after it: %ld\n", lock_state());
    void *q = RtlCreateQueryDebugBuffer(0, FALSE);
    LINE("no buffer destroyed", RtlDestroyQueryDebugBuffer(NULL));
    LINE("query with no buffer", RtlQueryProcessDebugInformation((HANDLE)(ULONG_PTR)GetCurrentProcessId(), 1, NULL));
    LINE("query of no process", RtlQueryProcessDebugInformation((HANDLE)(ULONG_PTR)3, 1, q));
    LINE("query of process 0", RtlQueryProcessDebugInformation(NULL, 1, q));
    BYTE *one = RtlCommitDebugInfo(q, 5), *two = RtlCommitDebugInfo(q, 5);
    printf("observe pieces: %d %d, 8 apart %d\n", one != NULL, two != NULL, (int)(two - one));
    LINE("too much", RtlCommitDebugInfo(q, 0x7FFFFFFF));
    RtlDeCommitDebugInfo(q, two, 5);
    printf("observe the piece given back comes again: %d\n", (BYTE *)RtlCommitDebugInfo(q, 5) == two);
    LINE("destroyed", RtlDestroyQueryDebugBuffer(q));
}

int main(int argc, char **argv) {
    static const Part parts[] = {
        {"headers", headers, FALSE}, {"sections", sections, FALSE}, {"exports", exports, FALSE}, {"listed", listed, FALSE},
        {"lock-needed", lock_needed, FALSE}, {"full-names", full_names, FALSE}, {"handles", handles, FALSE},
        {"notices", notices, FALSE}, {"data-table", data_table, FALSE}, {"checksums", checksums, FALSE}, {"resources", resources, FALSE},
        {"messages", messages, FALSE}, {"contexts", contexts, FALSE}, {"debugging", debugging, FALSE},
    };
    return run_parts(parts, ARRAYSIZE(parts), argc, argv);
}
