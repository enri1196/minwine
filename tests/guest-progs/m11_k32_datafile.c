// level: kernel32-only
// cflags: -ffreestanding -fno-builtin -D_WIN32_WINNT=0x0A00 -DUNICODE
//
// M11 (D1119): LoadLibraryEx with LOAD_LIBRARY_AS_DATAFILE, _EXCLUSIVE and
// LOAD_LIBRARY_AS_IMAGE_RESOURCE, and the resource functions on the handles
// it gives. The program writes its own resource-only images: a 32-bit one,
// an ARM64 one and a 64-bit one, each with two RCDATA resources, "ALPHA"
// ("hello") and 7 ("xyz"), in US English. It removes what it writes.

#include "k32.h"

static unsigned char image_[0x400];

static void put(unsigned at, unsigned v, unsigned n) {
    for (unsigned i = 0; i < n; i++)
        image_[at + i] = (unsigned char)(v >> (8 * i));
}

static void dir(unsigned at, unsigned named, unsigned ids) {
    put(at + 12, named, 2);
    put(at + 14, ids, 2);
}

static int write_file(const WCHAR *name, const void *data, DWORD n) {
    HANDLE h = CreateFileW(name, GENERIC_WRITE, 0, 0, CREATE_ALWAYS, 0, 0);
    DWORD w = 0;
    int ok = h != INVALID_HANDLE_VALUE && WriteFile(h, data, n, &w, 0) && w == n;
    CloseHandle(h);
    return ok;
}

static int write_image(const WCHAR *name, unsigned machine, int pe32) {
    for (unsigned i = 0; i < sizeof image_; i++)
        image_[i] = 0;
    put(0, 0x5A4D, 2);
    put(0x3C, 0x40, 4);
    put(0x40, 0x4550, 4);
    unsigned opt = 0x58, optional = pe32 ? 0xE0 : 0xF0;
    put(0x44, machine, 2);
    put(0x46, 1, 2);
    put(0x54, optional, 2);
    put(0x56, pe32 ? 0x2102 : 0x2022, 2);
    put(opt, pe32 ? 0x10B : 0x20B, 2);
    put(opt + 8, 0x200, 4);
    if (pe32) {
        put(opt + 28, 0x10000000, 4);
    } else {
        put(opt + 24, 0x80000000, 4);
        put(opt + 28, 1, 4);
    }
    put(opt + 32, 0x1000, 4);
    put(opt + 36, 0x200, 4);
    put(opt + 40, 6, 2);
    put(opt + 48, 6, 2);
    put(opt + 56, 0x2000, 4);
    put(opt + 60, 0x200, 4);
    put(opt + 68, 2, 2);
    put(opt + 70, 0x100, 2);
    unsigned dirs = opt + (pe32 ? 92 : 108);
    put(dirs, 16, 4);
    put(dirs + 4 + 16, 0x1000, 4);
    put(dirs + 4 + 20, 0xB0, 4);
    unsigned sec = opt + optional;
    put(sec, 0x7273722E, 4);
    put(sec + 4, 0x63, 4);
    put(sec + 8, 0xB0, 4);
    put(sec + 12, 0x1000, 4);
    put(sec + 16, 0x200, 4);
    put(sec + 20, 0x200, 4);
    put(sec + 36, 0x40000040, 4);
    // Type, names, two languages, two data entries, the name, the data.
    unsigned r = 0x200;
    dir(r, 0, 1);
    put(r + 16, 10, 4), put(r + 20, 0x80000018, 4);
    dir(r + 0x18, 1, 1);
    put(r + 0x28, 0x80000090, 4), put(r + 0x2C, 0x80000038, 4);
    put(r + 0x30, 7, 4), put(r + 0x34, 0x80000050, 4);
    dir(r + 0x38, 0, 1);
    put(r + 0x48, 0x409, 4), put(r + 0x4C, 0x70, 4);
    dir(r + 0x50, 0, 1);
    put(r + 0x60, 0x409, 4), put(r + 0x64, 0x80, 4);
    put(r + 0x70, 0x10A0, 4), put(r + 0x74, 5, 4);
    put(r + 0x80, 0x10A8, 4), put(r + 0x84, 3, 4);
    put(r + 0x90, 5, 2);
    for (int i = 0; i < 5; i++) {
        put(r + 0x92 + 2 * i, "ALPHA"[i], 2);
        put(r + 0xA0 + i, "hello"[i], 1);
    }
    put(r + 0xA8, 0x7A7978, 3);
    return write_file(name, image_, sizeof image_);
}

static int is(const void *p, const char *want, unsigned n) {
    for (unsigned i = 0; i < n; i++)
        if (!p || ((const char *)p)[i] != want[i])
            return 0;
    return 1;
}

static int types_, names_, languages_;

static BOOL CALLBACK language(HMODULE m, LPCWSTR type, LPCWSTR name, WORD lang, LONG_PTR p) {
    (void)m, (void)type, (void)name, (void)p;
    languages_ += lang == 0x409;
    return TRUE;
}

static BOOL CALLBACK name(HMODULE m, LPCWSTR type, LPWSTR n, LONG_PTR p) {
    (void)p;
    names_ += IS_INTRESOURCE(n) ? n == MAKEINTRESOURCEW(7) : n[0] == 'A' && n[5] == 0;
    return EnumResourceLanguagesW(m, type, n, language, 0);
}

static BOOL CALLBACK type(HMODULE m, LPWSTR t, LONG_PTR p) {
    (void)p;
    types_ += t == RT_RCDATA;
    return EnumResourceNamesW(m, t, name, 0);
}

static void resources(HMODULE m) {
    HRSRC r = FindResourceW(m, L"alpha", RT_RCDATA);
    check("  FindResourceW by name", r != 0);
    check("  size 5", SizeofResource(m, r) == 5);
    HGLOBAL g = LoadResource(m, r);
    check("  data", is(LockResource(g), "hello", 5));
    r = FindResourceA(m, "#7", (LPCSTR)RT_RCDATA);
    check("  FindResourceA by id", r && SizeofResource(m, r) == 3 && is(LoadResource(m, r), "xyz", 3));
    check("  FindResourceExW", FindResourceExW(m, RT_RCDATA, L"ALPHA", 0x409) != 0);
    SetLastError(0);
    result("  no such name", FindResourceW(m, L"BETA", RT_RCDATA) != 0);
    SetLastError(0);
    result("  no such type", FindResourceW(m, L"ALPHA", RT_BITMAP) != 0);
    types_ = names_ = languages_ = 0;
    check("  EnumResourceTypesW", EnumResourceTypesW(m, type, 0) != 0);
    check("  one type, two names, two languages", types_ == 1 && names_ == 2 && languages_ == 2);
}

static void load(const char *label, const WCHAR *file, DWORD flags) {
    out(label);
    out("\n");
    SetLastError(0);
    HMODULE m = LoadLibraryExW(file, 0, flags);
    if (!m) {
        result("  loaded", 0);
        return;
    }
    check("  loaded", 1);
    show("  tag", (ULONG_PTR)m & 3);
    check("  starts with MZ", is((void *)((ULONG_PTR)m & ~(ULONG_PTR)3), "MZ", 2));
    resources(m);
    check("  GetProcAddress", GetProcAddress(m, "anything") != 0);
    check("  GetModuleHandleW", GetModuleHandleW(file) != 0);
    HMODULE again = LoadLibraryExW(file, 0, flags);
    check("  a second load is another mapping", again && again != m);
    check("  FreeLibrary", FreeLibrary(again) && FreeLibrary(m));
}

void entry(void) {
    check("written", write_image(L"kd_32.dll", 0x14C, 1) && write_image(L"kd_arm.dll", 0xAA64, 0) &&
                         write_image(L"kd_64.dll", 0x8664, 0) && write_file(L"kd_bad.dll", "not an image", 12));

    load("32-bit data file", L"kd_32.dll", LOAD_LIBRARY_AS_DATAFILE);
    load("ARM64 data file", L"kd_arm.dll", LOAD_LIBRARY_AS_DATAFILE);
    load("exclusive data file", L"kd_64.dll", LOAD_LIBRARY_AS_DATAFILE_EXCLUSIVE);
    load("32-bit image resource", L"kd_32.dll", LOAD_LIBRARY_AS_IMAGE_RESOURCE);
    load("data file or image resource", L"kd_64.dll", LOAD_LIBRARY_AS_DATAFILE | LOAD_LIBRARY_AS_IMAGE_RESOURCE);
    load("no extension", L"kd_64", LOAD_LIBRARY_AS_DATAFILE);

    // The sharing of an exclusive data file, until it is freed.
    const DWORD all = FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE;
    HMODULE m = LoadLibraryExA("kd_64.dll", 0, LOAD_LIBRARY_AS_DATAFILE_EXCLUSIVE);
    check("LoadLibraryExA", m != 0);
    SetLastError(0);
    HANDLE h = CreateFileW(L"kd_64.dll", GENERIC_WRITE, all, 0, OPEN_EXISTING, 0, 0);
    result("open for writing while exclusive", h != INVALID_HANDLE_VALUE);
    h = CreateFileW(L"kd_64.dll", GENERIC_READ, all, 0, OPEN_EXISTING, 0, 0);
    check("open for reading while exclusive", h != INVALID_HANDLE_VALUE);
    CloseHandle(h);
    check("freed", FreeLibrary(m));
    h = CreateFileW(L"kd_64.dll", GENERIC_WRITE, all, 0, OPEN_EXISTING, 0, 0);
    check("open for writing after FreeLibrary", h != INVALID_HANDLE_VALUE);
    CloseHandle(h);

    // A module that is loaded already answers its own handle.
    m = LoadLibraryExW(L"kernel32.dll", 0, LOAD_LIBRARY_AS_DATAFILE);
    check("a loaded module's own handle", m == GetModuleHandleW(L"kernel32.dll"));
    check("freed", FreeLibrary(m));

    SetLastError(0);
    result("a missing file", LoadLibraryExW(L"kd_none.dll", 0, LOAD_LIBRARY_AS_DATAFILE) != 0);
    SetLastError(0);
    result("no image", LoadLibraryExW(L"kd_bad.dll", 0, LOAD_LIBRARY_AS_DATAFILE) != 0);
    SetLastError(0);
    result("an ARM64 image as a program's DLL", LoadLibraryExW(L"kd_arm.dll", 0, 0) != 0);

    check("removed", DeleteFileW(L"kd_32.dll") && DeleteFileW(L"kd_arm.dll") && DeleteFileW(L"kd_64.dll") &&
                         DeleteFileW(L"kd_bad.dll"));
    ExitProcess(0);
}
