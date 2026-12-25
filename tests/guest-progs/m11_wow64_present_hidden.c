// arch: x86
// level: crt
// link: user32 gdi32
//
// M11 WoW64: Present with a hidden window on DXVK's 32-bit d3d11.dll,
// `m10_present_hidden` built for x86 (D1170). Its `d3d12` argument is not for
// it: minwine has no 32-bit Direct3D 12 (D1155).
#include "m10_present_hidden.c"
