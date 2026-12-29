# D1155. M11 32-bit games: Direct3D 8 to 11 and OpenGL over a converting Vulkan, without Direct3D 12 (amends D1149)

- **Status:** active
- **Recorded:** 2026-12-24
- **Milestone:** M11
- **Amended by:** D1620
- **Superseded by:** —

32-bit programs get Vulkan, and through it DXVK's x86 Direct3D 8 to 11 and
Zink's OpenGL on the graphics card. The host converts each 32-bit command to its
x86-64 form (`crates/vulkan/src/x86.rs`) before the engine of D754 sees it. The
32-bit Direct3D 12 DLLs stay out, though the pinned archives hold them. The user
decided the scope on 2026-12-24 ("D3d12 doesn't need to be 32bit leave it out")
and accepted the larger package.

## Why the host converts

The driver is a 64-bit library, so a 32-bit structure has to be rewritten
somewhere. In the host, one converter works over the engine's `Memory` and
`Scratch` traits, so it is tested without a graphics card, and the rules of D754
stay in one place: the engine still sees 64-bit calls only.

## Consequences

- D1149's sentence that 32-bit programs always use llvmpipe holds until the
  32-bit Vulkan driver works; the decision that turns Zink on for them says so.
- A command or structure without a conversion fails the call and is logged. It is
  never passed through.
- The work is divided in `docs/wow64-games-plan.md`.
- .NET stays a non-goal (plan §1), and DirectDraw and Direct3D 1 to 7 are not part
  of this work.
