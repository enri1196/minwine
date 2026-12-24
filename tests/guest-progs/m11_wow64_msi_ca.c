// arch: x86
// level: kernel32-only
// output: dll
// link: msi advapi32
// cflags: -ffreestanding -fno-builtin -Wl,--kill-at
//
// m11_msi_ca.c built for i686 (D1133), its entry points exported without
// their stdcall decoration, as a package's CustomAction table names them.
// Copied to tests/fixtures/msi/ca32.dll and embedded by msi-package's
// fixture test in the ca.msi of the case m11_wow64_msi_custom_action.
#include "m11_msi_ca.c"
