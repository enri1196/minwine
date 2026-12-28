# D1490. M11: JPEG pictures in oleaut32, by zune-jpeg (amends D682, D1320)

- **Status:** active
- **Recorded:** 2026-12-28
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

**Decision.** `OleLoadPicture` and its relatives read JPEG files, with `zune-jpeg` `=0.5.19` without default features. The user approved the dependency (`docs/dependencies.md` §1d). D1320 had left JPEG out for want of a decoder in a guest DLL. PNG stays out: Windows refuses it too (`CTL_E_INVALIDPICTURE`, native run D12).

`crates/automation/src/jpeg.rs` alone calls the crate. It is given a copy of the file, since the program can change a stream's memory meanwhile, and fills a block of oleaut32's own with a `CF_DIB` of 24 bits. The rest of the picture is as for a BMP file, and the JPEG is what `SaveAsFile` writes back.

## The global allocator (amends D682 item 3)

zune-jpeg uses the `alloc` crate without naming an allocator. D682's allocator, which ends the process at such a use, cannot stay in oleaut32.

- oleaut32 has a `#[global_allocator]` over the process heap (`src/spare.rs`, over `guest_common::heap::ProcessHeap`).
- What D682's allocator caught at run time, `cargo xtask check-lints` refuses in the source (rule `global-allocation`): plain `Vec`, `Box`, `String`, `vec!`, `format!`, and `collect()` into them, in every file of oleaut32 and in `crates/automation` outside `jpeg.rs`. The list of DLLs with such an allocator is in the rule, with this decision's number, and has this one entry. A text rule does not see an allocation behind a function of another crate.

## Without memory

The decoder answers when it has no memory for an image or its rows, and the caller gets `E_OUTOFMEMORY`. Some small blocks it takes without a way to fail: the scan's state, Huffman tables, the text of an error; the largest has 6,568 bytes, and fewer than 20 are there at once. The process would end there.

So 256 KB are put by before the decoder begins, or the file is refused with `E_OUTOFMEMORY`. When the heap has no block of up to 8 KB, one of 32 places in there is given out. To free the memory for the heap instead does not help: minwine's heap keeps what was freed for blocks of the same size (tried, and the test below failed). Eight files read at one moment have memory of their own; more of them share it. What remains: more than eight files at once in a process that has no memory at all.

`short-of-memory` in `m11_wow64_typed_jpeg` takes every address and every block of the heap, leaves a few of each size, and then leaves out one size after the other: 199 loads are refused or right. Without the places the program ends in the first of them.

## What is refused

By native run D24, unless it says otherwise:

| file | answer |
|---|---|
| ends before its first pixel | `E_UNEXPECTED` |
| CMYK, YCCK | `E_FAIL` |
| lossless, 12 bits, arithmetic coding, wrong tables, samples of 0 | `E_FAIL` |
| progressive, without the marker at its end | `E_FAIL` |
| a side above 65,500 | `E_FAIL` |
| a bitmap above 1 GB | `E_OUTOFMEMORY`; Windows says so from 2 GB on |
| cut off or damaged after its headers | loads |

The sizes are looked at after the headers and before any memory for pixels.

## Where it differs from Windows

- The rows that a cut file does not have are grey; Windows repeats a colour. A file without its last marker shows all of its rows; Windows leaves out the last ones. A program that reads the pixels can see both.
- Samples of 3x1 are refused. Windows loads them.
- A few files with a wrong length in a segment, or bytes that are no marker, load here and not there, or the other way round. The test names them.

The pixels of whole files, and of one with damage in its scan, are those of Windows, bit for bit.

## Tested with

- `crates/automation`: 900,000 damaged files with overflow checks, no panic. Fuzz target `jpeg_parse`, five minutes.
- `m11_typed_jpeg` on minwine: 5,000,000 damaged files in each width, and 2,000,000 more in each with freed memory overwritten; nothing is lost. The case has 2,000.
- An image of 1 GB in a file of a few hundred bytes takes seconds, as on Windows (three parts of D24 took more than 20).
