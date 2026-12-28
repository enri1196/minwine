# Retained NLS data (D177)

`crates/crt/src/classification_data.rs` is generated from the Unicode
Consortium's Unicode 16.0.0 `UnicodeData.txt`, not from a Windows or Wine
implementation. Source: https://www.unicode.org/Public/16.0.0/ucd/UnicodeData.txt
SHA-256: `ff58e5823bd095166564a006e47d111130813dcf8bf234ef79fa51a870edb48f`.

Obtain that public input, then run from the repository root:

```sh
python3 tools/nls/generate.py /path/to/UnicodeData.txt
```

The generator checks the pinned hash, expands Unicode First/Last ranges,
retains only D177's declared blocks/CP1252 characters, maps their categories
to C1 bits, and coalesces adjacent identical masks. No network operation is
performed by the generator; the source file used in this session is kept in
`target/m8b/task18/UnicodeData-16.0.0.txt`. Runtime code uses binary search.
Unicode data licensing: https://www.unicode.org/license.txt .

This is a bounded Unicode-category implementation, not a dump of Windows NLS
classification data. DBCS pages are not implemented. Surrogate units are assigned (DEFINED), individually;
no supplementary scalar classification is promised. See D177 and its
implementation/oracle addenda for the exact boundaries and known choices.

Since D1402 this table only declares the units whose case `map_case` knows;
CTYPE1 itself is the next section's.

# CTYPE1 (D1402)

`crates/crt/src/ctype1_data.rs` has Windows' CTYPE1 of every UTF-16 unit. It is
computed from the same Unicode 16.0.0 `UnicodeData.txt` and from the CTYPE2 and
CTYPE3 sweep of native run 42221195630
(`tests/windows-observations/ctype/bmp-run-42221195630.txt`), which tells the
assigned units and the letters; the rules and the exceptions are in the script.
`DIGIT_ZEROS` in the same file has the first of each ten decimal digits, which
msvcrt's wide number functions read.

```sh
python3 -I tools/nls/ctype1.py /path/to/UnicodeData.txt
```

Windows' table is that of Unicode 5.1. The script therefore lists the older
category of the characters that changed it since, where CTYPE1 shows it; they
come from comparing with
https://www.unicode.org/Public/5.1.0/ucd/UnicodeData.txt (SHA-256
`8bd83e9c4e339728ecd532c5b174de5beb9cb4bab5db14e44fcd03ccb2e2c1b5`), which the
script does not read. The test `ctype1_as_windows` compares the table with
native run 51923981536: every unit up to U+00FF, and the number of units and the
first unit of each mask. `letters_as_windows` compares the letters of U+0300 to
U+0FFF, U+2000 to U+2FFF and U+A000 to U+AFFF with run 52259299635, which named the
units that no rule of the script gives (D1465).

# Collation data (D185)

`crates/crt/src/collation_data.rs` is generated from the Unicode Collation
Algorithm's Default Unicode Collation Element Table (DUCET) 16.0.0, with
implicit-weight classes and width mappings from the Unicode 16.0.0 UCD, not
from a Windows or Wine implementation. Pinned inputs (SHA-256):

- https://www.unicode.org/Public/UCA/16.0.0/allkeys.txt
  `7b47769f4a95615ada83b6812dea1d2a76d74580b1e4d7af48d383eb902017f0`
- https://www.unicode.org/Public/16.0.0/ucd/UnicodeData.txt
  `ff58e5823bd095166564a006e47d111130813dcf8bf234ef79fa51a870edb48f`
- https://www.unicode.org/Public/16.0.0/ucd/PropList.txt
  `53d614508e2a0b2305a8aa21cd60d993de9326cdf65993660dfcce4503548583`
- https://www.unicode.org/Public/16.0.0/ucd/Blocks.txt
  `f3907b395d410f1b97342292ca6bc83dd12eb4b205f2a0c48efdef99e517d7b0`

Obtain them, then run from the repository root:

```sh
python3 -I tools/nls/collation.py allkeys.txt UnicodeData.txt PropList.txt Blocks.txt
```

The generator checks every hash, performs no network operation and writes
the same file on every run. The inputs used in this session are kept in
`target/m8b/task21-collation/`. Runtime code uses binary search; the
algorithm, its flags and its unverified choices are in D185. All of these
files are covered by the Unicode License v3 in `LICENSE-UNICODE.txt`
(https://www.unicode.org/license.txt). DUCET is the root order: Windows'
own weights and per-locale tailorings may differ, and CompareStringW stays
partial until a Windows probe confirms them.

## Windows English-US keys (D214)

`cargo xtask collation-table` compiles the supplied, unmodified Windows Server
2025 build 26100 BMP sweep (run 42263530257, source dc8a15c) into
`crates/crt/src/windows_collation_data.rs`. It verifies the pinned SHA-256,
14 CMP results, all 65536 sequential WSX units, required/ret/key lengths and
three Latin anchors. `--check` checks freshness; non-math CI includes it.
No download or external data is needed. Never edit the generated table.

English-US CompareStringW flags 0 and UCRT English-US LC_COLLATE wcsxfrm use
these keys. D185's original DUCET generator above and collation_data.rs remain
unchanged for invariant locale and nonzero flags. The DUCET generator is a
Python script, not an existing xtask command; the new command generates only
the Windows observation table. D214 records the composition rule, exact
40-string validation, sizing defaults and remaining contextual/supplementary
limits. This is Windows observation data, never Wine-derived data.
