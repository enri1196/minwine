// level: crt
// link: cabinet setupapi msvcrt
//
// M11, D1627 and D1629: cabinet files, through the FDI functions of
// cabinet.dll and through SetupIterateCabinet (setupapi.dll). The cabinet is made
// here: two stored files in one folder. Self-checking against Learn and [MS-CAB].
#include <windows.h>
#include <setupapi.h>
#include <fdi.h>
#include <fcntl.h>
#include <io.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>

static int failed;

static void check(const char *what, int ok) {
    if (!ok) {
        failed++;
        printf("FAILED %s (error %lx)\n", what, GetLastError());
    }
}

static unsigned char cab[512];
static unsigned len;

static void u16(unsigned v) {
    cab[len++] = (unsigned char)v;
    cab[len++] = (unsigned char)(v >> 8);
}

static void u32(unsigned v) {
    u16(v & 0xffff);
    u16(v >> 16);
}

static void bytes(const char *s, unsigned n) {
    memcpy(cab + len, s, n);
    len += n;
}

// CFHEADER, a CFFOLDER, two CFFILEs and a CFDATA.
static void make(void) {
    static const char one[] = "hello from one", two[] = "and two";
    unsigned n1 = sizeof one - 1, n2 = sizeof two - 1;
    unsigned files = 36 + 8, data = files + 16 + 8 + 16 + 12;
    bytes("MSCF", 4);
    u32(0);
    u32(data + 8 + n1 + n2);
    u32(0);
    u32(files);
    u32(0);
    bytes("\3\1", 2);
    u16(1);
    u16(2);
    u16(0);
    u16(0x1234);
    u16(0);
    u32(data);
    u16(1);
    u16(0);
    // 2010-06-02 04:33:04, archive; then read-only.
    u32(n1), u32(0), u16(0), u16(30 << 9 | 6 << 5 | 2), u16(4 << 11 | 33 << 5 | 2), u16(0x20);
    bytes("one.txt", 8);
    u32(n2), u32(n1), u16(0), u16(30 << 9 | 6 << 5 | 2), u16(4 << 11 | 33 << 5 | 2), u16(0x21);
    bytes("sub\\two.txt", 12);
    u32(0), u16(n1 + n2), u16(n1 + n2);
    bytes(one, n1);
    bytes(two, n2);
}

static FNALLOC(mem_alloc) { return malloc(cb); }
static FNFREE(mem_free) { free(pv); }
static FNOPEN(file_open) { return _open(pszFile, oflag, pmode); }
static FNREAD(file_read) { return _read((int)hf, pv, cb); }
static FNWRITE(file_write) { return _write((int)hf, pv, cb); }
static FNCLOSE(file_close) { return _close((int)hf); }
static FNSEEK(file_seek) { return _lseek((int)hf, dist, seektype); }

static int infos, copies, closes, stop;

static FNFDINOTIFY(notify) {
    switch (fdint) {
    case fdintCABINET_INFO:
        infos++;
        check("set", pfdin->setID == 0x1234 && pfdin->iCabinet == 0 && pfdin->psz1[0] == 0 && *(int *)pfdin->pv == 7);
        return 0;
    case fdintCOPY_FILE:
        if (stop) return -1;
        copies++;
        if (strcmp(pfdin->psz1, "one.txt")) {
            check("second", !strcmp(pfdin->psz1, "sub\\two.txt") && pfdin->cb == 7 && pfdin->attribs == 0x21);
            return 0;
        }
        check("first", pfdin->cb == 14 && pfdin->attribs == 0x20 && pfdin->date == (30 << 9 | 6 << 5 | 2));
        return _open("fdi-one.txt", _O_BINARY | _O_CREAT | _O_TRUNC | _O_RDWR, _S_IREAD | _S_IWRITE);
    case fdintCLOSE_FILE_INFO:
        closes++;
        _close((int)pfdin->hf);
        return TRUE;
    default:
        return 0;
    }
}

static int has(const char *path, const char *text) {
    char got[64] = "";
    FILE *f = fopen(path, "rb");
    size_t n = f ? fread(got, 1, sizeof got, f) : 0;
    if (f) fclose(f);
    return f && n == strlen(text) && !memcmp(got, text, n);
}

static void fdi(char *dir) {
    ERF erf;
    FDICABINETINFO info;
    int user = 7;
    int f = _open("made.cab", _O_BINARY | _O_RDONLY);
    HFDI h = FDICreate(mem_alloc, mem_free, file_open, file_read, file_write, file_close, file_seek, cpuUNKNOWN, &erf);
    check("create", h != NULL);
    check("is", FDIIsCabinet(h, f, &info) && info.cFiles == 2 && info.cFolders == 1 && info.setID == 0x1234 &&
                    (unsigned)info.cbCabinet == len && !info.hasnext && !info.hasprev);
    check("position", _lseek(f, 0, SEEK_CUR) == 0);
    _close(f);
    f = _open("text.txt", _O_BINARY | _O_RDONLY);
    // Neither answer writes the ERF, which may be on a stack that is gone.
    memset(&erf, 0x55, sizeof erf);
    check("is not", !FDIIsCabinet(h, f, &info) && erf.fError == 0x55555555 && erf.erfOper == 0x55555555);
    _close(f);
    check("copy", FDICopy(h, "made.cab", dir, 0, notify, NULL, &user));
    check("no error told", erf.fError == 0x55555555);
    check("told", infos == 1 && copies == 2 && closes == 1);
    check("written", has("fdi-one.txt", "hello from one"));
    stop = 1;
    check("abort", !FDICopy(h, "made.cab", dir, 0, notify, NULL, &user) && erf.fError == 1 && erf.erfOper == FDIERROR_USER_ABORT);
    check("none", !FDICopy(h, "none.cab", dir, 0, notify, NULL, &user) && erf.erfOper == FDIERROR_CABINET_NOT_FOUND);
    check("destroy", FDIDestroy(h));
    printf("fdi done\n");
}

struct seen {
    int infos, files, extracted, stop;
};

static UINT CALLBACK iterate_a(PVOID context, UINT what, UINT_PTR one, UINT_PTR two) {
    struct seen *s = context;
    if (what == SPFILENOTIFY_CABINETINFO) {
        s->infos++;
    } else if (what == SPFILENOTIFY_FILEINCABINET) {
        FILE_IN_CABINET_INFO_A *file = (FILE_IN_CABINET_INFO_A *)one;
        const char *cabinet = (const char *)two;
        s->files++;
        if (s->stop) return FILEOP_ABORT;
        check("cabinet's name", strlen(cabinet) > 8 && !lstrcmpiA(cabinet + strlen(cabinet) - 8, "made.cab"));
        if (file->DosAttribs & FILE_ATTRIBUTE_READONLY) {
            lstrcpyA(file->FullTargetName, "it-two.txt");
            return FILEOP_DOIT;
        }
        return FILEOP_SKIP;
    } else if (what == SPFILENOTIFY_FILEEXTRACTED) {
        FILEPATHS_A *paths = (FILEPATHS_A *)one;
        const char *name = strrchr(paths->Target, '\\');
        s->extracted++;
        check("extracted", paths->Win32Error == 0 && name && !lstrcmpiA(name + 1, "it-two.txt"));
    }
    return NO_ERROR;
}

static UINT CALLBACK iterate_w(PVOID context, UINT what, UINT_PTR one, UINT_PTR two) {
    struct seen *s = context;
    (void)two;
    if (what == SPFILENOTIFY_FILEINCABINET) {
        FILE_IN_CABINET_INFO_W *file = (FILE_IN_CABINET_INFO_W *)one;
        s->files++;
        lstrcpyW(file->FullTargetName, file->FileSize == 14 ? L"it-one.txt" : L"no-such-folder\\x.txt");
        return FILEOP_DOIT;
    }
    if (what == SPFILENOTIFY_FILEEXTRACTED) return ((FILEPATHS_W *)one)->Win32Error;
    return NO_ERROR;
}

static void iterate(void) {
    struct seen s = {0};
    WIN32_FILE_ATTRIBUTE_DATA about;
    FILETIME local;
    WORD date = 0, time = 0;
    check("iterate", SetupIterateCabinetA("made.cab", 0, iterate_a, &s));
    check("iterated", s.infos == 1 && s.files == 2 && s.extracted == 1 && has("it-two.txt", "and two"));
    check("attributes", GetFileAttributesExA("it-two.txt", GetFileExInfoStandard, &about) &&
                            about.dwFileAttributes & FILE_ATTRIBUTE_READONLY &&
                            FileTimeToLocalFileTime(&about.ftLastWriteTime, &local) &&
                            FileTimeToDosDateTime(&local, &date, &time) && date == (30 << 9 | 6 << 5 | 2) &&
                            time == (4 << 11 | 33 << 5 | 2));
    memset(&s, 0, sizeof s);
    SetLastError(0);
    check("a file that cannot be written", !SetupIterateCabinetW(L"made.cab", 0, iterate_w, &s) &&
                                               GetLastError() == ERROR_PATH_NOT_FOUND && s.files == 2 &&
                                               has("it-one.txt", "hello from one"));
    memset(&s, 0, sizeof s);
    s.stop = 1;
    check("stopped", !SetupIterateCabinetA("made.cab", 0, iterate_a, &s) && s.files == 1);
    SetLastError(0);
    check("no cabinet", !SetupIterateCabinetA("none.cab", 0, iterate_a, &s) && GetLastError() == ERROR_FILE_NOT_FOUND);
    check("not a cabinet", !SetupIterateCabinetA("text.txt", 0, iterate_a, &s));
    printf("iterate done\n");
}

// The ordinals by which setup programs of the 2000s import the functions.
static void ordinals(void) {
    static const char *const names[] = {"FDICreate", "FDIIsCabinet", "FDICopy", "FDIDestroy"};
    HMODULE m = GetModuleHandleA("cabinet.dll");
    int same = 0;
    for (int i = 0; i < 4; i++) {
        FARPROC named = GetProcAddress(m, names[i]);
        same += named && named == GetProcAddress(m, MAKEINTRESOURCEA(20 + i));
    }
    check("ordinals", same == 4);
}

int main(void) {
    char dir[MAX_PATH];
    FILE *f;
    GetTempPathA(MAX_PATH, dir);
    snprintf(dir + strlen(dir), 64, "minwine-cab-%lu\\", GetCurrentProcessId());
    CreateDirectoryA(dir, NULL);
    SetCurrentDirectoryA(dir);
    make();
    f = fopen("made.cab", "wb");
    fwrite(cab, 1, len, f);
    fclose(f);
    f = fopen("text.txt", "wb");
    fputs("this is only a text, and longer than a cabinet's header", f);
    fclose(f);
    ordinals();
    fdi(dir);
    iterate();
    printf(failed ? "%d checks failed\n" : "all checks passed\n", failed);
    return failed != 0;
}
