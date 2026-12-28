# Run C27

- Run id 52266894201, workflow `m11-three-games-windows.yml`, branch `typed/c-crt`; the
  commit is in `source-revision.txt`.
- Programs: `m11_crt_state_probe13` and `m11_wow64_crt_state_probe13`, each part for
  ucrtbase and for msvcrt. msvcrt's part 4 ends in a fault, for it lacks functions that the
  part calls.
- Asked: what run C26 left open (D1463).

What Windows answered, in both runtimes and widths unless another is named:

- The 32-bit ucrtbase's `_strnicmp`, `_memicmp`, `_strnicoll`, `_mbsnicmp` and
  `_mbsnbicmp` give the sign alone only until the program chooses a locale other than "C",
  for any category, or calls `_setmbcp`. From then on they give the difference, in "C"
  too. With a `_locale_t` they always do. msvcrt's give the sign.
- Page 932: `_mbslwr`, `_mbsupr`, `_mbsicmp` and `_mbsicoll` know the Latin, Greek and
  Cyrillic letters, and take the characters that NEC and IBM have twice for the same;
  `_mbsnicmp` and `_mbsnbicmp` know the Latin ones alone. The characters that `_mbslwr`
  refuses are listed.
- `_mbsbtype` behind the terminator is the invalid parameter in ucrtbase; msvcrt sets EINVAL
  and calls no handler.
- In a locale of UTF-8 `_strlwr` and `_strupr` write a text that is longer in its other
  case too. The `_s` functions answer ERANGE, with the handler, when it does not fit, and
  empty the string. U+10400 has its lower case.
- Without a call of `_setmbcp`, `_mbslwr` maps the bytes above 0x7F as code page 1252 has
  them, in a locale of UTF-8 too. After `_setmbcp(65001)` it writes 0 for them.
- A scan for tokens that finds none leaves the end of the string as the place to go on
  from.
- The bits of ucrtbase's NaNs: `nan` has the whole fraction set, `nan(snan)` its lowest bit
  alone, `nan(ind)` its highest. A function that returns a signaling one in 32 bits returns
  it quiet. `_atoldbl` of `nan` and `inf` writes what is no NaN and no infinity.
