// level: kernel32-only
// cflags: -ffreestanding -fno-builtin -fms-extensions -D_WIN32_WINNT=0x0A00
//
// M11 installer slice 4a (D896): an observation-only probe of msi.dll's
// export table, for the ordinals our msi.dll must export. Custom action DLLs
// built with WiX (the Visual C++ runtime's WixDepCA) import msi.dll by
// ordinal only, and no permissively licensed list of msi.dll's ordinals
// exists (mingw-w64's msi.def names its exports without them). No verdict and
// no golden; the program exits 0.
//
// It loads msi.dll and reads its export directory from the module in memory
// (the PE headers). One line per export:
//   msi #<ordinal> <name>
//   msi #<ordinal> (no name)
// in ordinal order, then "observe msi-base <n>", "observe msi-functions <n>"
// and "observe msi-names <n>". Nothing else: no addresses, no paths.

#include <windows.h>

static HANDLE out;

static void put(const char *s) {
    DWORD n = 0, w;
    while (s[n]) n++;
    WriteFile(out, s, n, &w, NULL);
}

static void put_u(unsigned v) {
    char b[12];
    int i = 11;
    b[i] = 0;
    do {
        b[--i] = (char)('0' + v % 10);
        v /= 10;
    } while (v);
    put(b + i);
}

int mainCRTStartup(void) {
    out = GetStdHandle(STD_OUTPUT_HANDLE);
    HMODULE m = LoadLibraryW(L"msi.dll");
    if (!m) {
        put("observe msi-load failed ");
        put_u(GetLastError());
        put("\n");
        ExitProcess(0);
    }
    const unsigned char *base = (const unsigned char *)m;
    const IMAGE_DOS_HEADER *dos = (const IMAGE_DOS_HEADER *)base;
    const IMAGE_NT_HEADERS64 *nt = (const IMAGE_NT_HEADERS64 *)(base + dos->e_lfanew);
    const IMAGE_DATA_DIRECTORY *dir = &nt->OptionalHeader.DataDirectory[IMAGE_DIRECTORY_ENTRY_EXPORT];
    const IMAGE_EXPORT_DIRECTORY *ex = (const IMAGE_EXPORT_DIRECTORY *)(base + dir->VirtualAddress);
    const DWORD *functions = (const DWORD *)(base + ex->AddressOfFunctions);
    const DWORD *names = (const DWORD *)(base + ex->AddressOfNames);
    const WORD *ordinals = (const WORD *)(base + ex->AddressOfNameOrdinals);
    for (DWORD i = 0; i < ex->NumberOfFunctions; i++) {
        if (functions[i] == 0) continue;
        put("msi #");
        put_u(ex->Base + i);
        const char *name = NULL;
        for (DWORD j = 0; j < ex->NumberOfNames; j++) {
            if (ordinals[j] == i) {
                name = (const char *)(base + names[j]);
                break;
            }
        }
        put(" ");
        put(name ? name : "(no name)");
        put("\n");
    }
    put("observe msi-base ");
    put_u(ex->Base);
    put("\nobserve msi-functions ");
    put_u(ex->NumberOfFunctions);
    put("\nobserve msi-names ");
    put_u(ex->NumberOfNames);
    put("\n");
    ExitProcess(0);
}
