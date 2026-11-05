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
classification data. Exact agreement for the other retained code units is
unverified on Windows, and GetStringTypeW stays partial. Unsupported units
fail visibly with error 120 before output writes. CTYPE2/3 and DBCS pages
are not implemented. Surrogate units are assigned (DEFINED), individually;
no supplementary scalar classification is promised. See D177 and its
implementation/oracle addenda for the exact boundaries and known choices.
