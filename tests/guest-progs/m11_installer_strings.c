// level: crt
// rc: m11_installer_strings.rc
// link: user32
//
// M11 (D1613): two rules of user32 that the installers games ship rely on.
//
// - LoadString reads the low word of its identifier. Microsoft's Visual C++
//   2008 redistributable asks for 0x20000004 and 0x20000006.
// - wsprintf pads a `%#x` with zeros to the width before the "0x", which the
//   width does not count. InstallShield's setup.exe names a file of its own
//   package, 0x0409.ini, with `%#04x.ini`.
#include <stdio.h>
#include <windows.h>

static void load(UINT id) {
    char a[32] = "";
    WCHAR w[32] = L"";
    int na = LoadStringA(GetModuleHandleW(NULL), id, a, sizeof a);
    int nw = LoadStringW(GetModuleHandleW(NULL), id, w, 32);
    printf("string %#010x: %d \"%s\" %d \"%ls\"\n", id, na, a, nw, w);
}

int main(void) {
    load(4);
    load(20);
    load(0x20000004);
    load(0xFFFF0014);
    load(5);

    char a[128];
    WCHAR w[128];
    printf("%d ", wsprintfA(a, "%#04x.ini", 0x409));
    printf("%s\n", a);
    printf("%d ", wsprintfW(w, L"%#04x.ini", 0x409));
    printf("%ls\n", w);
    printf("%d ", wsprintfA(a, "%#04X|%#02x|%#x|%04x|%#.4x", 0x40a, 0x40a, 0x40a, 0x40a, 0x40a));
    printf("%s\n", a);
    printf("%d ", wsprintfA(a, "%#8x|%-#8x|%#08x", 0x409, 0x409, 0x409));
    printf("%s\n", a);
    return 0;
}
