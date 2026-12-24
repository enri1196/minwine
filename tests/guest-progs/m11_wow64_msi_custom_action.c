// arch: x86
// level: crt
// link: msi advapi32
//
// m11_msi_custom_action.c in a 32-bit process (D1151), over the i686 msi.dll:
// the custom action DLL is the 32-bit one (m11_wow64_msi_ca.c) and the EXE
// the 64-bit one.
#include "m11_msi_custom_action.c"
