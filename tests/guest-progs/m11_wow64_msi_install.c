// arch: x86
// level: crt
// link: msi advapi32
//
// m11_msi_install.c in a 32-bit process (D1151), over the i686 msi.dll:
// an install by a 32-bit program goes to the 64-bit Program Files and
// registry view the package names, and SysWOW64's msiexec.exe does it too.
#include "m11_msi_install.c"
