// level: crt
//
// M11, D1305: what kind of program a file is, and kernel32's old ways to start
// one. GetBinaryType and LoadModule are by Learn; which command line LoadModule
// gives, what a file that is no program fails with and CreateProcessInternalA,
// which has no page, were inferred (D1305); native run 52106714478 confirms
// them, and tells which old files are programs of which kind (D1416).
#include "m11_b_p07.h"

// Learn's LOADPARMS32, which llvm-mingw's winbase.h lacks.
struct parms {
    LPSTR lpEnvAddress, lpCmdLine, lpCmdShow;
    DWORD dwReserved;
};

typedef BOOL(WINAPI *internal_fn)(HANDLE, LPCSTR, LPSTR, LPSECURITY_ATTRIBUTES, LPSECURITY_ATTRIBUTES, BOOL, DWORD, LPVOID, LPCSTR, LPSTARTUPINFOA, LPPROCESS_INFORMATION, PHANDLE);

// The other process: tell what it was started with, then under the name the
// first one waits for.
static int child(void) {
    char text[1024], value[64] = "none";
    STARTUPINFOA si = {sizeof si};
    GetStartupInfoA(&si);
    GetEnvironmentVariableA("P07_GIVEN", value, sizeof value);
    const char *line = strstr(GetCommandLineA(), " child ");
    int n = snprintf(text, sizeof text, "%s|%s|%d", line ? line : "?", value, si.dwFlags & STARTF_USESHOWWINDOW ? si.wShowWindow : -1);
    spill(L"partly", text, (DWORD)n);
    return MoveFileW(L"partly", L"told") ? 0 : 1;
}

static int told(const char *want) {
    char got[1024] = "";
    int n = -1;
    for (int i = 0; i < 400 && (n = slurp(L"told", got, sizeof got - 1)) < 0; i++) Sleep(50);
    if (n >= 0) got[n] = 0;
    DeleteFileW(L"told");
    if (n < 0 || strcmp(got, want)) printf("%s: ", n < 0 ? "nothing" : got);
    return n >= 0 && !strcmp(got, want);
}

static void kinds(void) {
    char me[MAX_PATH], dll[MAX_PATH];
    wchar_t me_w[MAX_PATH];
    DWORD kind = 99, mine = sizeof(void *) == 8 ? SCS_64BIT_BINARY : SCS_32BIT_BINARY;
    PROC(BOOL(WINAPI *)(LPCSTR, LPDWORD), GetBinaryType);
    GetModuleFileNameA(NULL, me, MAX_PATH);
    GetModuleFileNameW(NULL, me_w, MAX_PATH);
    DOES(GetBinaryTypeA(me, &kind));
    SAME(kind, mine);
    kind = 99;
    DOES(GetBinaryTypeW(me_w, &kind));
    SAME(kind, mine);
    kind = 99;
    DOES(p_GetBinaryType && p_GetBinaryType(me, &kind));
    SAME(kind, mine);
    GetSystemDirectoryA(dll, MAX_PATH - 20);
    strcat(dll, "\\kernel32.dll");
    kind = 99;
    FAILS(GetBinaryTypeA(dll, &kind), ERROR_BAD_EXE_FORMAT);
    SAME(kind, 99);

    BYTE old[0x80] = "MZ";
    spill(L"old.exe", old, sizeof old);
    DOES(GetBinaryTypeA("old.exe", &kind));
    SAME(kind, SCS_DOS_BINARY);
    // A second header: only what is of Windows (2) is no DOS program, and only
    // when the DOS header's relocations are behind it.
    old[0x3C] = 0x40;
    memcpy(old + 0x40, "NE", 2);
    old[0x40 + 0x36] = 2;
    spill(L"old.exe", old, sizeof old);
    DOES(GetBinaryTypeA("old.exe", &kind));
    SAME(kind, SCS_DOS_BINARY);
    static BYTE file[0x400] = "MZ";
    file[0x18] = 0x40, file[0x3C] = 0x80;
    for (BYTE system = 0; system < 6; system++) {
        memcpy(file + 0x80, "NE", 2);
        file[0x80 + 0x36] = system;
        spill(L"ne.txt", file, sizeof file);
        kind = 99;
        DOES(GetBinaryTypeA("ne.txt", &kind));
        SAME(kind, system == 2 ? SCS_WOW_BINARY : SCS_DOS_BINARY);
    }
    memcpy(file + 0x80, "LE", 2);
    file[0x80 + 10] = 2;
    spill(L"ne.txt", file, sizeof file);
    DOES(GetBinaryTypeA("ne.txt", &kind));
    SAME(kind, SCS_DOS_BINARY);
    // This program, cut and for another processor.
    static BYTE whole[1 << 20];
    int size = slurp(me_w, (char *)whole, sizeof whole);
    LONG at = ((IMAGE_DOS_HEADER *)(void *)whole)->e_lfanew;
    IMAGE_NT_HEADERS *nt = (void *)(whole + at);
    IMAGE_SECTION_HEADER *s = IMAGE_FIRST_SECTION(nt);
    check("the program was read", size > 0x400);
    spill(L"cut.exe", whole, s->PointerToRawData + s->SizeOfRawData - 1);
    FAILS(GetBinaryTypeA("cut.exe", &kind), ERROR_BAD_EXE_FORMAT);
    static const WORD others[] = {IMAGE_FILE_MACHINE_UNKNOWN, IMAGE_FILE_MACHINE_ARM64, IMAGE_FILE_MACHINE_ARMNT, IMAGE_FILE_MACHINE_IA64};
    for (int i = 0; i < 4; i++) {
        nt->FileHeader.Machine = others[i];
        spill(L"other.exe", whole, (DWORD)size);
        FAILS(GetBinaryTypeA("other.exe", &kind), ERROR_BAD_EXE_FORMAT);
    }
    spill(L"text.txt", "no program", 10);
    FAILS(GetBinaryTypeA("text.txt", &kind), ERROR_BAD_EXE_FORMAT);
    FAILS(GetBinaryTypeA("missing.exe", &kind), ERROR_FILE_NOT_FOUND);
    spill(L"code.com", "\xB4\x4C\xCD\x21", 4);
    kind = 99;
    DOES(GetBinaryTypeA("code.com", &kind));
    SAME(kind, SCS_DOS_BINARY);
    spill(L"code.exe", "\xC3", 1);
    kind = 99;
    DOES(GetBinaryTypeA("code.exe", &kind));
    SAME(kind, SCS_DOS_BINARY);
    spill(L"code.bat", "\xC3", 1);
    FAILS(GetBinaryTypeA("code.bat", &kind), ERROR_BAD_EXE_FORMAT);
    spill(L"code.com", "", 0);
    FAILS(GetBinaryTypeA("code.com", &kind), ERROR_BAD_EXE_FORMAT);
    FAILS(GetBinaryTypeA(NULL, &kind), ERROR_INVALID_NAME);
    FAILS(GetBinaryTypeA("", &kind), ERROR_INVALID_NAME);
    FAILS(GetBinaryTypeA(".", &kind), ERROR_ACCESS_DENIED);
    SetLastError(12345);
    check("a success leaves the last error", GetBinaryTypeA(me, &kind) && GetLastError() == 12345);
}

static void starts(void) {
    char me[MAX_PATH], text[] = "\x0F"
                                "child P07 words and more";
    char environment[600] = "P07_GIVEN=by the block\0", *end = environment + strlen(environment) + 1;
    WORD show[2] = {2, SW_SHOWMINNOACTIVE};
    struct parms p = {NULL, text, (LPSTR)show, 0};
    GetModuleFileNameA(NULL, me, MAX_PATH);
    SetEnvironmentVariableA("P07_GIVEN", "inherited");
    DOES(LoadModule(me, &p) > 31);
    check("LoadModule: the text by its length, the environment, the show state", told(" child P07 words|inherited|7"));
    // The block has what a program needs to start, as Windows' own.
    strcpy(end, "SystemRoot=");
    GetEnvironmentVariableA("SystemRoot", end + 11, 260);
    end[strlen(end) + 1] = 0;
    p.lpEnvAddress = environment;
    DOES(LoadModule(me, &p) > 31);
    check("LoadModule: an environment of its own", told(" child P07 words|by the block|7"));
    SAME(LoadModule("p07-missing.exe", &p), ERROR_FILE_NOT_FOUND);
    spill(L"bad.exe", "no program at all", 17);
    DWORD r = LoadModule("bad.exe", &p);
    check("LoadModule: a file that is no program", r < 32);
    observe("its result", r);

    PROC(internal_fn, CreateProcessInternalA);
    STARTUPINFOA si = {sizeof si};
    PROCESS_INFORMATION pi = {0};
    char line[] = "x child by CreateProcessInternalA";
    check("CreateProcessInternalA is there", p_CreateProcessInternalA != NULL);
    if (p_CreateProcessInternalA) {
        DOES(p_CreateProcessInternalA(NULL, me, line, NULL, NULL, FALSE, 0, NULL, NULL, &si, &pi, NULL));
        SAME(WaitForSingleObject(pi.hProcess, 30000), WAIT_OBJECT_0);
        CloseHandle(pi.hThread);
        CloseHandle(pi.hProcess);
        check("CreateProcessInternalA: the program ran", told(" child by CreateProcessInternalA|inherited|-1"));
    }
}

int main(int argc, char **argv) {
    if (argc > 1 && !strcmp(argv[1], "child")) return child();
    enter(L"program");
    kinds();
    starts();
    DOES(InitAtomTable(37));
    ATOM a = AddAtomA("p07 atom");
    DOES(InitAtomTable(0));
    SAME(FindAtomA("p07 atom"), a);
    DeleteAtom(a);
    return leave();
}
