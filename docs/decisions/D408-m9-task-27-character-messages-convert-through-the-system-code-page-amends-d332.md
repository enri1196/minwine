# D408. M9 Task 27: character messages convert through the system code page (amends D332)

- **Status:** active
- **Recorded:** 2026-11-22
- **Milestone:** M9
- **Amended by:** D420
- **Superseded by:** —

**Decision.** user32 converts character messages between Unicode and ANSI
through the system ANSI code page, which is 1252 in minwine (every locale
minwine has uses it, D314), and not through the process's code page, which
a manifest's `activeCodePage` may change. This covers WM_CHAR,
WM_DEADCHAR, WM_SYSCHAR, WM_SYSDEADCHAR and WM_IME_CHAR, posted or sent.
The keyboard functions' A forms (ToAscii, MapVirtualKeyA, VkKeyScanA,
GetKeyNameTextA, CreateAcceleratorTableA, CopyAcceleratorTableA,
TranslateAcceleratorA) use the same code page; that part is minwine's
choice for consistency, since the runs tried them only with characters
every tested code page shares (r2 `kn-a-it-1a-bytes`, `acc-a-copy-*`).
Strings in messages (WM_SETTEXT, WM_GETTEXT,
CREATESTRUCT's names) keep D332's process code page until a probe shows
otherwise.

**Context.** D332's rules came from a runner whose process and system code
pages were both 1252, and minwine's user32 converts with `CP_ACP`, the
process's. The `codepages` family of `m9_keyboard_probe` (runs r1 and r2,
`docs/m9-evidence/task27-keyboard-probe-r1-windows`, run 45009438854, and
`-r2-windows`, run 45009912990) ran copies of itself with an external
manifest's `activeCodePage` of UTF-8, ja-JP and zh-CN. GetACP answered
65001, 932 and 936, yet every character conversion behaved as code page
1252, the runner's system code page:
- U+00E8 reached an ANSI procedure as 0xE8 and U+20AC as 0x80, not as
  UTF-8, Shift-JIS or GBK bytes (`cp-utf8-postw-to-a-e8`,
  `cp-ja-postw-to-a-20ac`);
- U+3042 became `?` in every child (`cp-*-postw-to-a-3042`), and so did
  each half of a surrogate pair (`cp-*-postw-to-a-surrogates`);
- U+0101 became `a`, code page 1252's best fit (`cp-*-postw-to-a-0101`);
- ANSI bytes 0x82 0xA0 reached a Unicode procedure as U+201A and U+00A0,
  one character per byte, with no double-byte pairing
  (`cp-ja-posta-to-w-82-a0`), and UTF-8 bytes one by one
  (`cp-utf8-posta-to-w-c3-a8`);
- an Italian key translated for an ANSI window gave 0xE8 under every code
  page (`cp-*-translate-it-oem1-to-a`).

**Decision, in detail.**
- Unicode to ANSI: code page 1252 with its best fit, `?` for a character it
  lacks; the bits above the low word move down a byte, as D332 says.
- ANSI to Unicode: the low byte through code page 1252; the bits above it
  move up a byte (D332; r2 `cp-*-senda-to-w-a082`: 0x00A0201A).
- DefWindowProcA's WM_IME_CHAR posts WM_CHAR with wParam unchanged
  (`cp-*-defa-imechar-82a0`: 0x82A0); DefWindowProcW's posts the UTF-16
  unit (`cp-*-defw-imechar-3042`).
- A PeekMessageA of a character with no ANSI form gives `?` and does not
  split it (`cp-*-peeka-noremove-3042`).
- minwine has no double-byte system code page, so no lead and trail byte
  splitting is built. A system code page other than 1252 needs a locale
  minwine does not have, and a new decision.

**Amends D332:** the character messages' conversion uses the system code
page, not `CP_ACP`.

**Rules out:** converting character messages with the manifest's code page;
packing two ANSI bytes into one character.
