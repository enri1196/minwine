# D1179: llvmpipe binds sparse memory of imported pages through descriptor 0

Recorded 2026-12-24. Host: Arch Linux packages mesa and vulkan-swrast
3:26.3.3-1 (Mesa 26.3.3), LLVM 23.1.7, Linux 7.4.0. The program is native: no
minwine is involved. Nothing has been reported to Mesa.

`sparse_import.c` creates two buffers with
`VK_BUFFER_CREATE_SPARSE_BINDING_BIT`, binds memory to each with
`vkQueueBindSparse`, lets the device fill them with 0x11111111 and 0x22222222,
and reads the memory. With `import` the memory is made of the program's own pages
(`VK_EXT_external_memory_host`), and the buffers name that handle type
(`VkExternalMemoryBufferCreateInfo`). It was built with `cc sparse_import.c -o
sparse_import -lvulkan` and run with
`VK_DRIVER_FILES=/usr/share/vulkan/icd.d/lvp_icd.json`.

## What was seen

The driver reports `sparseBinding`, and that a sparse buffer of a host allocation
is importable. Every call returns `VK_SUCCESS`.

| run | the memory has | exit |
|---|---|---|
| `own </dev/null` | 11111111 22222222 | 0 |
| `import </dev/null` | 00000000 00000000 | 1 |
| `import <in.bin` | 00000000 00000000 | 1 |
| `import <&-` (closed) | 00000000 00000000 | 1 |
| `import <>in.bin` | 00000000 00000000 | 1 |

`in.bin` is a file of 65536 bytes of `A`. After the last run, which has it open for
reading and writing as standard input, all of it is 0x22: the second buffer's fill.

`strace -f -e trace=mmap`, the `MAP_SHARED` maps of the second buffer:

```
own </dev/null
  mmap(NULL, 65536, PROT_READ|PROT_WRITE, MAP_SHARED|MAP_ANONYMOUS, -1, 0) = 0x7f1a91416000
  mmap(NULL, 65536, PROT_READ|PROT_WRITE, MAP_SHARED, 7, 0x11000) = 0x7f1a9116a000
  mmap(0x7f1a91416000, 65536, PROT_READ|PROT_WRITE, MAP_SHARED|MAP_FIXED, 7, 0x11000) = 0x7f1a91416000
import </dev/null
  mmap(NULL, 65536, PROT_READ|PROT_WRITE, MAP_SHARED|MAP_ANONYMOUS, -1, 0) = 0x7fa5db185000
  mmap(0x7fa5db185000, 65536, PROT_READ|PROT_WRITE, MAP_SHARED|MAP_FIXED, 0, 0) = -1 EACCES (Permission denied)
import <>in.bin
  mmap(NULL, 65536, PROT_READ|PROT_WRITE, MAP_SHARED|MAP_ANONYMOUS, -1, 0) = 0x7fb0a8820000
  mmap(0x7fb0a8820000, 65536, PROT_READ|PROT_WRITE, MAP_SHARED|MAP_FIXED, 0, 0) = 0x7fb0a8820000
```

So a bind maps the memory object's file descriptor over the buffer's addresses. For
memory the driver allocated that is 7, at the memory's offset. For imported pages
it is 0 at offset 0, whatever the program has there, and the failure of that map is
not reported.

Under minwine (before D1179) the same in a 32-bit program, whose device memory
llvmpipe has always imported (D1167), ended with SIGSEGV in the driver; so did a
first native program with other input. Which map was missing then was not looked at.

## Not observed

- Mesa's source: that the descriptor is a field left 0 is inferred from the calls.
- Sparse images, and drivers other than llvmpipe. RADV has sparse binding on this
  host and passes `m11_wow64_vulkan_memory`, whose memory is not imported there.
