# D1334. M11: COM interfaces are types and their methods are called by name (amends D693 and D1332)

- **Status:** active
- **Recorded:** 2026-12-25
- **Milestone:** M11
- **Amended by:** D1335, D1337, D1480
- **Superseded by:** —

**Decision.** A pointer to a COM object has the interface in its type: `GuestPtr<IMFMediaBuffer>`. Its methods are called by name with typed arguments: `buffer.set_current_length(len)`. mfplat and mfreadwrite use this for every COM argument they take, every COM object they keep and every method they call. The user asked for it on 2026-12-25.

**An example.** `IMFSample::AddBuffer` was `fn add_buffer(this: GuestPtr<Sample>, b: Ptr) -> u32`, and `b` could be any address. It is now `fn add_buffer(this: GuestPtr<Sample>, buffer: GuestPtr<IMFMediaBuffer>) -> u32`. A call was `ptr::call2(com::method(b, 5), b, ptr::addr_of(&mut cur))`. It is now `buffer.get_current_length(GuestPtr::of(&mut cur))`.

**What an interface type is.** `guest_common::com` declares each one with `interface!`, as a list of numbered methods with their arguments.
- The object can be ours or an instance of the program's own class, so the type says only which methods it has. Its memory cannot be read or written through the pointer.
- A method's number is its place in the vtable. A compile-time assertion checks the number against the place that the list gives it.
- A method that no DLL calls can be listed by name alone. It keeps its place and cannot be called until its arguments are written.
- Every interface has `query_interface`, `add_ref` and `release`. The last two do nothing for NULL, as the DLLs' helpers did. `base()` gives the interface that another one derives from: a sample's attributes are `sample.base()`.

**What does not compile.** A method that the interface lacks, a pointer to another interface, a pointer to a value of the wrong size, a bare number for a pointer, and a missing argument.

**Where the lists come from.** The order of the methods and their arguments are Microsoft's: its `windows` crate 0.62.2, which it generates from the SDK's headers. Nothing depends on the crate; it was only read. mingw-w64's Media Foundation headers were not used, because they come from Wine's (D1).

**What it amends.**
- **D693** keeps vtables in `nt_types::abi` and leaves the calls' arguments as they are. A converted interface is declared in `guest_common::com` instead, because its arguments are `GuestPtr`s. `IUnknown`'s vtable is still D693's, and the other vtables of `nt_types::abi` stay until the DLLs that use them are converted.
- **D1332** keeps `Ptr` for the program's own COM objects, which had no type. They have one now.

**What stays the same.** No block changes its size. In 32-bit, a reader and a sample have padding where a kept pointer took 8 bytes and now takes 4 (D688 rule 3). Only mfplat's and mfreadwrite's code changes; the other DLLs' is the same byte for byte in both widths.

**Ruled out.** Reaching the base interface's methods through `Deref`. The compiler then cannot tell what `p.cast().read()` reads, for any `GuestPtr` in any DLL.
