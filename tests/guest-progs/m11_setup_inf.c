// level: crt
// link: setupapi advapi32
// rc: m11_setup_inf.rc
//
// M11, D1629 and D1630: INF files, their install sections and file queues
// (setupapi.dll) and advpack.dll, as setup programs use them. Self-checking
// against Learn: prints a line for each group and exits 0 only if all hold.
#include <windows.h>
#include <setupapi.h>
#include <stddef.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

static int failed;

static void check(const char *what, int ok) {
    if (!ok) {
        failed++;
        printf("FAILED %s (error %lx)\n", what, GetLastError());
    }
}

static char dir[MAX_PATH], src[MAX_PATH], dst[MAX_PATH], inf_name[MAX_PATH];

static char *in(const char *folder, const char *name) {
    static char paths[8][MAX_PATH * 2];
    static int n;
    char *p = paths[n++ % 8];
    snprintf(p, sizeof paths[0], "%s\\%s", folder, name);
    return p;
}

static void put(const char *path, const char *text) {
    HANDLE f = CreateFileA(path, GENERIC_WRITE, 0, NULL, CREATE_ALWAYS, 0, NULL);
    DWORD n;
    WriteFile(f, text, (DWORD)strlen(text), &n, NULL);
    CloseHandle(f);
}

static int has(const char *path, const char *text) {
    char got[256] = "";
    DWORD n = 0;
    HANDLE f = CreateFileA(path, GENERIC_READ, FILE_SHARE_READ, NULL, OPEN_EXISTING, 0, NULL);
    if (f == INVALID_HANDLE_VALUE) return 0;
    ReadFile(f, got, sizeof got - 1, &n, NULL);
    CloseHandle(f);
    return n == strlen(text) && !memcmp(got, text, n);
}

static const char INF_TEXT[] =
    "; a comment\r\n[Version]\r\nSignature = \"$Windows NT$\"\r\nClass = Sample\r\n"
    "[SourceDisksNames]\r\n1 = \"Disk\",,,\r\n"
    "[SourceDisksFiles]\r\na.txt = 1\r\nb.txt = 1,sub\r\nmissing.txt = 1\r\n"
    "[DestinationDirs]\r\nFiles = -1,%TARGET%\r\nGone = -1,%TARGET%\r\nBad = -1,%TARGET%\r\n"
    "[Install]\r\nCopyFiles = Files\r\nDelFiles = Gone\r\nAddReg = Add\r\nDelReg = Del\r\n"
    "[Broken]\r\nCopyFiles = Bad\r\n"
    "[Foreign]\r\nUpdateInis = Files\r\nCopyFiles = Files\r\n"
    "[Files]\r\nnew.txt,a.txt\r\nb.txt\r\n"
    "[Gone]\r\nold.txt\r\nnever-there.txt\r\n"
    "[Bad]\r\nmissing.txt\r\n"
    "[Add]\r\nHKCU,\"Software\\minwine-inf\",\"text\",,\"%NAME% \"\"x\"\"\"\r\n"
    "HKCU,Software\\minwine-inf,number,0x10001,0x2a\r\n"
    "HKCU,Software\\minwine-inf,bytes,1,01,fe\r\n"
    "HKCU,Software\\minwine-inf,many,0x10000,one,two\r\n"
    "HKCU,Software\\minwine-inf,many,0x10008,two,three\r\n"
    "HKCU,Software\\minwine-inf,,0x20000,\"default\"\r\n"
    "HKR,,relative,,yes\r\n"
    "[Del]\r\nHKCU,Software\\minwine-inf,stale\r\n"
    "[Data]\r\nkey = one, \"two, 2\" ,, 0x10 ; why\r\nother = %NAME%\r\nkey = again\r\nlong = a,\\\r\n b\r\n"
    "[Strings]\r\nNAME = \"Micro\"\r\n";

static void lines(HINF inf) {
    INFCONTEXT at, next;
    char text[64];
    WCHAR wide[64];
    DWORD need = 0;
    INT n = -1;
    check("section", SetupFindFirstLineA(inf, "DATA", NULL, &at));
    check("fields", SetupGetFieldCount(&at) == 4);
    check("key", SetupGetStringFieldA(&at, 0, text, 64, &need) && !strcmp(text, "key") && need == 4);
    check("value", SetupGetStringFieldA(&at, 2, text, 64, NULL) && !strcmp(text, "two, 2"));
    check("size", SetupGetStringFieldA(&at, 2, NULL, 0, &need) && need == 7);
    SetLastError(0);
    check("small", !SetupGetStringFieldA(&at, 2, text, 3, &need) && GetLastError() == ERROR_INSUFFICIENT_BUFFER);
    check("number", SetupGetIntField(&at, 4, &n) && n == 16);
    check("empty", SetupGetIntField(&at, 3, &n) && n == 0);
    SetLastError(0);
    check("no number", !SetupGetIntField(&at, 1, &n) && GetLastError() == ERROR_INVALID_DATA);
    check("no field", !SetupGetStringFieldA(&at, 5, text, 64, NULL));
    check("next", SetupFindNextLine(&at, &next));
    check("string", SetupGetStringFieldW(&next, 1, wide, 64, NULL) && !lstrcmpW(wide, L"Micro"));
    check("match", SetupFindNextMatchLineA(&at, "KEY", &next) && SetupGetStringFieldA(&next, 1, text, 64, NULL) &&
                       !strcmp(text, "again"));
    check("text", SetupGetLineTextA(NULL, inf, "Data", "long", text, 64, NULL) && !strcmp(text, "long=a,b"));
    check("count", SetupGetLineCountA(inf, "Data") == 4 && SetupGetLineCountA(inf, "None") == -1);
    check("by index", SetupGetLineByIndexA(inf, "Data", 1, &at) && !SetupGetLineByIndexA(inf, "Data", 4, &at));
    SetLastError(0);
    check("no section", !SetupFindFirstLineA(inf, "None", NULL, &at) && GetLastError() == ERROR_SECTION_NOT_FOUND);
    SetLastError(0);
    check("no line", !SetupFindFirstLineA(inf, "Data", "none", &at) && GetLastError() == ERROR_LINE_NOT_FOUND);
    check("information", SetupGetInfInformationA(inf, INFINFO_INF_SPEC_IS_HINF, NULL, 0, &need) && need >= 9);
    printf("lines done\n");
}

struct seen {
    PVOID inner;
    int start, end, copies, deletes, errors, skip;
    char last[MAX_PATH];
};

static UINT CALLBACK watch(PVOID context, UINT what, UINT_PTR one, UINT_PTR two) {
    struct seen *s = context;
    FILEPATHS_A *paths = (FILEPATHS_A *)one;
    switch (what) {
    case SPFILENOTIFY_STARTQUEUE: s->start++; break;
    case SPFILENOTIFY_ENDQUEUE: s->end = one ? 1 : -1; break;
    case SPFILENOTIFY_STARTCOPY: s->copies++; break;
    case SPFILENOTIFY_ENDCOPY: lstrcpynA(s->last, paths->Target, MAX_PATH); break;
    case SPFILENOTIFY_STARTDELETE: s->deletes++; break;
    case SPFILENOTIFY_COPYERROR:
        s->errors++;
        if (s->skip) return FILEOP_SKIP;
        break;
    }
    return SetupDefaultQueueCallbackA(s->inner, what, one, two);
}

static void install(HINF inf) {
    struct seen s = {SetupInitDefaultQueueCallback(NULL)};
    HKEY key;
    char text[64] = "";
    DWORD type, size, number = 0;
    HSPFILEQ queue;
    put(in(src, "a.txt"), "file a");
    CreateDirectoryA(in(src, "sub"), NULL);
    put(in(src, "sub\\b.txt"), "file b");
    put(in(dst, "old.txt"), "old");
    RegDeleteTreeA(HKEY_CURRENT_USER, "Software\\minwine-inf");
    RegCreateKeyA(HKEY_CURRENT_USER, "Software\\minwine-inf", &key);
    RegSetValueExA(key, "stale", 0, REG_SZ, (const BYTE *)"x", 2);
    check("install", SetupInstallFromInfSectionA(NULL, inf, "Install", SPINST_FILES | SPINST_REGISTRY, key, src, 0, watch,
                                                 &s, NULL, NULL));
    check("told", s.start == 1 && s.end == 1 && s.copies == 2 && s.deletes == 2 && s.errors == 0);
    check("last", !lstrcmpiA(s.last, in(dst, "b.txt")));
    check("copied", has(in(dst, "new.txt"), "file a") && has(in(dst, "b.txt"), "file b"));
    check("deleted", GetFileAttributesA(in(dst, "old.txt")) == INVALID_FILE_ATTRIBUTES);
    size = sizeof text;
    check("text value", !RegQueryValueExA(key, "text", NULL, &type, (BYTE *)text, &size) && type == REG_SZ &&
                            !strcmp(text, "Micro \"x\""));
    size = 4;
    check("number value", !RegQueryValueExA(key, "number", NULL, &type, (BYTE *)&number, &size) && type == REG_DWORD &&
                              number == 42);
    size = sizeof text;
    check("bytes value", !RegQueryValueExA(key, "bytes", NULL, &type, (BYTE *)text, &size) && type == REG_BINARY &&
                             size == 2 && text[1] == (char)0xfe);
    size = sizeof text;
    check("many value", !RegQueryValueExA(key, "many", NULL, &type, (BYTE *)text, &size) && type == REG_MULTI_SZ &&
                            size == 15 && !memcmp(text, "one\0two\0three\0", 15));
    size = sizeof text;
    check("default value", !RegQueryValueExA(key, NULL, NULL, &type, (BYTE *)text, &size) && type == REG_EXPAND_SZ);
    check("relative value", !RegQueryValueExA(key, "relative", NULL, &type, NULL, NULL));
    check("deleted value", RegQueryValueExA(key, "stale", NULL, &type, NULL, NULL) == ERROR_FILE_NOT_FOUND);
    RegCloseKey(key);
    RegDeleteTreeA(HKEY_CURRENT_USER, "Software\\minwine-inf");

    memset(&s, 0, sizeof s);
    SetLastError(0);
    check("missing file", !SetupInstallFromInfSectionA(NULL, inf, "Broken", SPINST_FILES, NULL, src, 0, watch, &s, NULL,
                                                       NULL) &&
                              GetLastError() == ERROR_FILE_NOT_FOUND && s.errors == 1 && s.end == -1);
    memset(&s, 0, sizeof s);
    s.skip = 1;
    check("skipped file",
          SetupInstallFromInfSectionA(NULL, inf, "Broken", SPINST_FILES, NULL, src, 0, watch, &s, NULL, NULL));

    // A queue of the program's own; a file that is there may be kept.
    put(in(dst, "new.txt"), "kept");
    queue = SetupOpenFileQueue();
    memset(&s, 0, sizeof s);
    check("queue", queue != INVALID_HANDLE_VALUE &&
                       SetupInstallFilesFromInfSectionA(inf, NULL, queue, "Install", src, SP_COPY_FORCE_NOOVERWRITE) &&
                       SetupCommitFileQueueA(NULL, queue, watch, &s) && has(in(dst, "new.txt"), "kept"));
    check("close queue", SetupCloseFileQueue(queue));
    SetupTermDefaultQueueCallback(s.inner);
    printf("install done\n");
}

static HINF open_text(const char *name, const char *text) {
    put(in(src, name), text);
    return SetupOpenInfFileA(in(src, name), NULL, INF_STYLE_WIN4, NULL);
}

static BOOL section(HINF inf, const char *name) {
    return SetupInstallFromInfSectionA(NULL, inf, name, SPINST_REGISTRY, NULL, src, 0, NULL, NULL, NULL, NULL);
}

static LONG in_view(const char *name, REGSAM view, HKEY *key) {
    return RegOpenKeyExA(HKEY_LOCAL_MACHINE, name, 0, KEY_ALL_ACCESS | view, key);
}

static int is_many(HKEY key, const char *name, const char *want, DWORD want_size) {
    char got[64];
    DWORD type = 0, size = sizeof got;
    return !RegQueryValueExA(key, name, NULL, &type, (BYTE *)got, &size) && type == REG_MULTI_SZ &&
           size == want_size && !memcmp(got, want, size);
}

#define VIEWS "Software\\minwine-inf-views"

// The registry flags of Learn's "INF AddReg Directive" and "INF DelReg
// Directive" that say which view and what of a line.
static void registry(void) {
    HINF inf = open_text(
        "reg.inf",
        "[Version]\r\nSignature=$Chicago$\r\n"
        "[Views]\r\nAddReg=Views.Add\r\n[Views.Add]\r\n"
        "HKLM," VIEWS "\\sub,v,0x1000,sixty\r\nHKLM," VIEWS "\\sub,v,0x4000,thirty\r\n"
        "[Del64]\r\nDelReg=D64\r\n[D64]\r\nHKLM," VIEWS ",,0x1000\r\n"
        "[Del32]\r\nDelReg=D32\r\n[D32]\r\nHKLM," VIEWS ",,0x4000\r\n"
        "[KeyOnly]\r\nAddReg=K\r\n[K]\r\nHKCU,Software\\minwine-inf\\only,name,0x2000,data\r\n"
        "HKCU,Software\\minwine-inf\\bare,,0x2000\r\n"
        "[Strings.Add]\r\nAddReg=S\r\n[S]\r\nHKCU,Software\\minwine-inf,many,0x10000,one,Two,three,TWO\r\n"
        "HKCU,Software\\minwine-inf,single,,two\r\n"
        "[Strings.Del]\r\nDelReg=SD\r\n[SD]\r\nHKCU,Software\\minwine-inf,many,0x18002,two\r\n"
        "HKCU,Software\\minwine-inf,many,0x18002,four\r\nHKCU,Software\\minwine-inf,single,0x18002,two\r\n"
        "HKCU,Software\\minwine-inf,absent,0x18002,two\r\n"
        "[Unknown]\r\nDelReg=U\r\n[U]\r\nHKCU,Software\\minwine-inf,many,0x18004,one\r\n"
        "[Whole]\r\nDelReg=W\r\n[W]\r\nHKCU,Software\\minwine-inf\\only,name,0x2000\r\n");
    HKEY key = NULL, other;
    DWORD n = 1, values = 1;
    check("open reg.inf", inf != INVALID_HANDLE_VALUE);

    // Each deletion takes the tree of its own view and leaves the other one.
    check("views", section(inf, "Views"));
    check("64 there", !in_view(VIEWS "\\sub", KEY_WOW64_64KEY, &key) && !RegCloseKey(key));
    check("32 there", !in_view(VIEWS "\\sub", KEY_WOW64_32KEY, &key) && !RegCloseKey(key));
    check("delete 64", section(inf, "Del64"));
    check("64 gone", in_view(VIEWS, KEY_WOW64_64KEY, &key) == ERROR_FILE_NOT_FOUND);
    check("32 stays", !in_view(VIEWS "\\sub", KEY_WOW64_32KEY, &key) && !RegCloseKey(key));
    check("views again", section(inf, "Views"));
    check("delete 32", section(inf, "Del32"));
    check("32 gone", in_view(VIEWS, KEY_WOW64_32KEY, &key) == ERROR_FILE_NOT_FOUND);
    check("64 stays", !in_view(VIEWS "\\sub", KEY_WOW64_64KEY, &key) && !RegCloseKey(key));
    check("delete 64 again", section(inf, "Del64") && section(inf, "Del64"));

    RegDeleteTreeA(HKEY_CURRENT_USER, "Software\\minwine-inf");
    check("key only", section(inf, "KeyOnly"));
    check("no value", !RegOpenKeyA(HKEY_CURRENT_USER, "Software\\minwine-inf\\only", &key) &&
                          !RegQueryInfoKeyA(key, NULL, NULL, NULL, &n, NULL, NULL, &values, NULL, NULL, NULL, NULL) &&
                          n == 0 && values == 0);
    RegCloseKey(key);
    values = 1;
    check("no default value",
          !RegOpenKeyA(HKEY_CURRENT_USER, "Software\\minwine-inf\\bare", &key) &&
              !RegQueryInfoKeyA(key, NULL, NULL, NULL, NULL, NULL, NULL, &values, NULL, NULL, NULL, NULL) && values == 0);
    RegCloseKey(key);
    // A key named with a value's name goes as a whole.
    check("whole key", section(inf, "Whole") &&
                           RegOpenKeyA(HKEY_CURRENT_USER, "Software\\minwine-inf\\only", &other) == ERROR_FILE_NOT_FOUND);

    check("strings", section(inf, "Strings.Add"));
    RegOpenKeyA(HKEY_CURRENT_USER, "Software\\minwine-inf", &key);
    check("strings there", is_many(key, "many", "one\0Two\0three\0TWO\0", 19));
    check("delete a string", section(inf, "Strings.Del"));
    check("the others stay", is_many(key, "many", "one\0three\0", 11));
    check("another type stays", !RegQueryValueExA(key, "single", NULL, &n, NULL, NULL) && n == REG_SZ);
    // What is not known fails, and deletes nothing.
    SetLastError(0);
    check("unknown operation", !section(inf, "Unknown") && GetLastError() != 0);
    check("nothing deleted", is_many(key, "many", "one\0three\0", 11));
    RegCloseKey(key);
    RegDeleteTreeA(HKEY_CURRENT_USER, "Software\\minwine-inf");
    SetupCloseInfFile(inf);
    printf("registry done\n");
}

static BYTE *whole(const char *path, DWORD *size) {
    HANDLE f = CreateFileA(path, GENERIC_READ, FILE_SHARE_READ, NULL, OPEN_EXISTING, 0, NULL);
    BYTE *all;
    if (f == INVALID_HANDLE_VALUE) return NULL;
    *size = GetFileSize(f, NULL);
    all = malloc(*size + 1);
    if (!ReadFile(f, all, *size, size, NULL)) *size = 0;
    CloseHandle(f);
    return all;
}

static void put_bytes(const char *path, const BYTE *all, DWORD size) {
    HANDLE f = CreateFileA(path, GENERIC_WRITE, 0, NULL, CREATE_ALWAYS, 0, NULL);
    DWORD n;
    WriteFile(f, all, size, &n, NULL);
    CloseHandle(f);
}

// The major version in this program's own resource, which `all` is a copy of.
static WORD *major_of(BYTE *all, DWORD size) {
    static const DWORD start[2] = {0xFEEF04BD, 0x00010000};
    for (DWORD i = 0; i + sizeof(VS_FIXEDFILEINFO) <= size; i += 4)
        if (!memcmp(all + i, start, sizeof start))
            return (WORD *)(all + i + offsetof(VS_FIXEDFILEINFO, dwFileVersionMS) + 2);
    return NULL;
}

// A cabinet with one stored file (Learn, "Microsoft Cabinet Format"); a
// checksum of 0 is none.
static void put_cabinet(const char *path, const char *name, const BYTE *all, DWORD size) {
    DWORD blocks = (size + 32767) / 32768, head = 36 + 8, file = 16 + (DWORD)strlen(name) + 1;
    DWORD total = head + file + blocks * 8 + size, left = size;
    BYTE *cab = calloc(1, total), *p = cab;
    memcpy(p, "MSCF", 4);
    *(DWORD *)(p + 8) = total;
    *(DWORD *)(p + 16) = head;
    p[24] = 3, p[25] = 1;
    *(WORD *)(p + 26) = 1;
    *(WORD *)(p + 28) = 1;
    *(DWORD *)(p + 36) = head + file;
    *(WORD *)(p + 40) = (WORD)blocks;
    p += head;
    *(DWORD *)p = size;
    *(WORD *)(p + 10) = 0x5821;
    *(WORD *)(p + 14) = 0x20;
    strcpy((char *)p + 16, name);
    p += file;
    while (left) {
        DWORD n = left < 32768 ? left : 32768;
        *(WORD *)(p + 4) = *(WORD *)(p + 6) = (WORD)n;
        memcpy(p + 8, all + (size - left), n);
        p += 8 + n;
        left -= n;
    }
    put_bytes(path, cab, total);
    free(cab);
}

static int installed(void) {
    DWORD size;
    BYTE *all = whole(in(dst, "versioned.exe"), &size);
    int major = all ? *major_of(all, size) : 0;
    free(all);
    return major;
}

static BOOL copy_with(HINF inf, DWORD style, struct seen *s) {
    memset(s, 0, sizeof *s);
    return SetupInstallFromInfSectionA(NULL, inf, "DefaultInstall", SPINST_FILES, NULL, src, style, watch, s, NULL, NULL);
}

static int temporaries(void) {
    char temp[MAX_PATH];
    WIN32_FIND_DATAA found;
    HANDLE find;
    int n = 0;
    GetTempPathA(MAX_PATH, temp);
    strcat(temp, "STP*.tmp");
    find = FindFirstFileA(temp, &found);
    if (find == INVALID_HANDLE_VALUE) return 0;
    do n++;
    while (FindNextFileA(find, &found));
    FindClose(find);
    return n;
}

// The versions of a file that is still in its cabinet and of the one installed
// (Learn, `SP_COPY_*`).
static void versions(void) {
    char self[MAX_PATH], text[1024];
    DWORD size = 0;
    BYTE *all;
    WORD *major;
    struct seen s;
    HINF inf;
    int before = temporaries();
    snprintf(text, sizeof text,
             "[Version]\r\nSignature=$Chicago$\r\n[SourceDisksNames]\r\n1=d,one.cab,,\r\n"
             "[SourceDisksFiles]\r\nversioned.exe=1\r\n[DestinationDirs]\r\nF=-1,%%T%%\r\n"
             "[DefaultInstall]\r\nCopyFiles=F\r\n[F]\r\nversioned.exe\r\n[Strings]\r\nT=\"%s\"\r\n",
             dst);
    inf = open_text("cab.inf", text);
    GetModuleFileNameA(NULL, self, MAX_PATH);
    all = whole(self, &size);
    major = all ? major_of(all, size) : NULL;
    check("own version", major && *major == 5);
    if (!major) return;
    put_cabinet(in(src, "one.cab"), "versioned.exe", all, size);

    *major = 4;
    put_bytes(in(dst, "versioned.exe"), all, size);
    check("newer in the cabinet", copy_with(inf, SP_COPY_FORCE_NEWER, &s) && s.copies == 1 && installed() == 5);
    put_bytes(in(dst, "versioned.exe"), all, size);
    check("newer only", copy_with(inf, SP_COPY_NEWER_ONLY, &s) && s.copies == 1 && installed() == 5);
    check("same is not newer", copy_with(inf, SP_COPY_NEWER_ONLY, &s) && s.copies == 0 && installed() == 5);
    *major = 6;
    put_bytes(in(dst, "versioned.exe"), all, size);
    check("older in the cabinet", copy_with(inf, SP_COPY_FORCE_NEWER, &s) && s.copies == 0 && installed() == 6);
    check("written over", copy_with(inf, 0, &s) && s.copies == 1 && installed() == 5);
    check("no temporary file left", temporaries() == before);
    // A cabinet that cannot be read is an error, not an old version.
    put_bytes(in(dst, "versioned.exe"), all, size);
    put(in(src, "one.cab"), "no cabinet");
    check("broken cabinet", !copy_with(inf, SP_COPY_FORCE_NEWER, &s) && s.errors == 1 && installed() == 6);
    free(all);
    SetupCloseInfFile(inf);
    printf("versions done\n");
}

typedef BOOL(WINAPI *IsNTAdmin_t)(DWORD, DWORD *);
typedef HRESULT(WINAPI *RunSetupCommand_t)(HWND, LPCSTR, LPCSTR, LPCSTR, LPCSTR, HANDLE *, DWORD, LPVOID);
typedef HRESULT(WINAPI *DelNode_t)(LPCSTR, DWORD);
typedef INT(WINAPI *Launch_t)(HWND, HINSTANCE, PSTR, INT);

static void advpack(void) {
    HMODULE m = LoadLibraryA("advpack.dll");
    IsNTAdmin_t is_admin = (IsNTAdmin_t)(void *)GetProcAddress(m, "IsNTAdmin");
    RunSetupCommand_t run = (RunSetupCommand_t)(void *)GetProcAddress(m, "RunSetupCommand");
    DelNode_t del = (DelNode_t)(void *)GetProcAddress(m, "DelNode");
    Launch_t launch = (Launch_t)(void *)GetProcAddress(m, "LaunchINFSection");
    SID_IDENTIFIER_AUTHORITY nt = {SECURITY_NT_AUTHORITY};
    PSID admins;
    BOOL member = FALSE;
    HANDLE process = NULL;
    char line[MAX_PATH * 2];
    check("advpack", m && is_admin && run && del && launch);
    if (!m || !is_admin || !run || !del || !launch) return;
    AllocateAndInitializeSid(&nt, 2, SECURITY_BUILTIN_DOMAIN_RID, DOMAIN_ALIAS_RID_ADMINS, 0, 0, 0, 0, 0, 0, &admins);
    CheckTokenMembership(NULL, admins, &member);
    check("IsNTAdmin as CheckTokenMembership", !is_admin(0, NULL) == !member);
    DeleteFileA(in(dst, "new.txt"));
    check("RunSetupCommand",
          run(NULL, "sample.inf", "Install", src, "title", NULL, 1 /* RSC_FLAG_INF */ | 4, NULL) != S_OK);
    put(in(src, "plain.inf"), "[Version]\r\nSignature=$Chicago$\r\n[DefaultInstall]\r\nCopyFiles=F\r\n"
                              "[DestinationDirs]\r\nF=1,out\r\n[F]\r\nnew.txt,a.txt\r\n");
    check("RunSetupCommand of an INF", run(NULL, "plain.inf", NULL, src, NULL, NULL, 1 | 4, NULL) == S_OK &&
                                           has(in(src, "out\\new.txt"), "file a"));
    check("DelNode", del(in(src, "out"), 0) == S_OK &&
                         GetFileAttributesA(in(src, "out")) == INVALID_FILE_ATTRIBUTES &&
                         del(in(src, "out"), 0) != S_OK);
    snprintf(line, sizeof line, "%s,DefaultInstall,1,N", in(src, "plain.inf"));
    check("LaunchINFSection", launch(NULL, NULL, line, 0) == S_OK && has(in(src, "out\\new.txt"), "file a"));
    snprintf(line, sizeof line, "cmd-that-is-not-there.exe");
    check("no command", FAILED(run(NULL, line, NULL, src, NULL, &process, 0, NULL)) && !process);
    printf("advpack done\n");
}

int main(void) {
    static char text[8192];
    HINF inf;
    UINT line = 0;
    char temp[MAX_PATH];
    GetTempPathA(MAX_PATH, temp);
    snprintf(dir, sizeof dir, "%sminwine-inf-%lu", temp, GetCurrentProcessId());
    CreateDirectoryA(dir, NULL);
    lstrcpyA(src, in(dir, "src"));
    lstrcpyA(dst, in(dir, "dst"));
    lstrcpyA(inf_name, in(src, "sample.inf"));
    CreateDirectoryA(src, NULL);
    CreateDirectoryA(dst, NULL);
    // %TARGET% is a string of the INF's.
    sprintf(text, "%sTARGET = \"%s\"\r\n", INF_TEXT, dst);
    put(inf_name, text);

    SetLastError(0);
    check("no file", SetupOpenInfFileA(in(src, "none.inf"), NULL, INF_STYLE_WIN4, NULL) == INVALID_HANDLE_VALUE &&
                         GetLastError() == ERROR_FILE_NOT_FOUND);
    SetLastError(0);
    check("another class", SetupOpenInfFileA(inf_name, "Other", INF_STYLE_WIN4, NULL) == INVALID_HANDLE_VALUE &&
                               GetLastError() == ERROR_CLASS_MISMATCH);
    put(in(src, "bad.inf"), "[Version]\r\nSignature=$Chicago$\r\n[unclosed\r\n");
    check("bad line", SetupOpenInfFileA(in(src, "bad.inf"), NULL, INF_STYLE_WIN4, &line) == INVALID_HANDLE_VALUE &&
                          GetLastError() == ERROR_BAD_SECTION_NAME_LINE && line == 3);
    put(in(src, "none.txt"), "[Other]\r\na=b\r\n");
    check("no signature", SetupOpenInfFileA(in(src, "none.txt"), NULL, INF_STYLE_WIN4, NULL) == INVALID_HANDLE_VALUE &&
                              GetLastError() == ERROR_WRONG_INF_STYLE);
    inf = SetupOpenInfFileA(inf_name, "sample", INF_STYLE_WIN4, NULL);
    check("open", inf != INVALID_HANDLE_VALUE);
    printf("open done\n");
    lines(inf);
    install(inf);
    registry();
    versions();
    SetLastError(0);
    SetupCloseInfFile(inf);
    check("closed", SetupGetLineCountA(inf, "Data") == -1);
    advpack();
    printf(failed ? "%d checks failed\n" : "all checks passed\n", failed);
    return failed != 0;
}
