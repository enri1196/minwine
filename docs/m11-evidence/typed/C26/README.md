# Run C26

- Run id 52264620469, workflow `m11-three-games-windows.yml`, branch `typed/c-crt`; the
  commit is in `source-revision.txt`.
- Programs: `m11_crt_state_probe12` and `m11_wow64_crt_state_probe12`, each part for
  ucrtbase and for msvcrt.
- Asked: what the random calls of runs C24 and C25 left open (D1463).

What Windows answered, in both runtimes and widths unless another is named:

- ucrtbase has texts for the errors 100 to 140; msvcrt says "Unknown error".
- `memcmp` gives -1, 0 or 1 in ucrtbase, msvcrt, vcruntime140 and ntdll. `wcsncmp` and
  `_wcsncoll` give the difference of the units, and so do `strncmp`, `_strncoll`,
  `_mbsncmp` and `_mbsnbcmp` in the 32-bit msvcrt.
- An infinity or a NaN printed with the flag `0` has spaces before it in ucrtbase, and
  zeros in msvcrt.
- An integer too large for 64 bits in a scan is ERANGE in ucrtbase, and in msvcrt its
  value modulo 2^64. ucrtbase's NaNs have every bit of the fraction set, but for
  `nan(ind)` and `nan(snan)`.
- Page 932: `_mbslwr` and `_mbsupr` map the wide Latin letters too, and empty a string with
  half a character or one the page has not, with EILSEQ. The `_s` functions that copy leave
  out half a character and answer EILSEQ. `_mbsicmp` and the collating functions refuse
  characters the page has not. Half a character in the set of `_mbsspn` and its relatives
  stands for every one.
- In a locale of code page 65001 `_wcsicmp` knows no letters from U+0080 to U+00FF, though
  `towlower` does; `_strlwr` changes letters of more than one byte, and refuses a string
  that is no UTF-8 with EILSEQ.
- `strxfrm` pads with zeros in the "C" locale as `strncpy` does, and gives the sort key of
  `wcsxfrm`, in bytes, in the others. A key that does not fit is ERANGE and an empty text.
