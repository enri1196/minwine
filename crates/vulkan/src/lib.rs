//! vulkan-1.dll's host rules (M10, D754).
//!
//! The guest DLL makes one `MinwineVulkan` call per command; the host
//! forwards it to the host's Vulkan loader through `sys::vulkan`. Every
//! rule on the way is here, in safe code:
//!
//! - [`surface`]: the surface contract's state (D754 §1): tokens,
//!   acquisition and release, a window destroyed while a surface holds it,
//!   and the size snapshot;
//! - [`win32`]: the Win32 surface semantics on top of a Wayland surface;
//! - [`extensions`]: what is advertised, and the enabled lists rewritten
//!   for the host;
//! - [`dispatch`]: the per-instance and per-device tables and the handles
//!   that lead to them;
//! - [`args`]: a command's block split into its System V integer and
//!   `float` arguments;
//! - [`version`]: version numbers clamped to the registry's;
//! - [`layout`]: the structures the engine reads, for their offsets;
//! - [`engine`]: one `MinwineVulkan` call, generic over the host loader
//!   and the guest's memory ([`memory`]);
//! - [`x86`]: a 32-bit caller's structures and handles, converted (D1155);
//! - [`handles32`]: the values a 32-bit program has for the driver's
//!   dispatchable handles (D1166);
//! - [`low_memory`]: device memory mapped where a 32-bit program can address
//!   it (D1167).
//!
//! Rules are labelled in D754 as "doc" (the Vulkan specification) or
//! "inferred" (minwine's reading).

pub mod args;
pub mod dispatch;
pub mod engine;
pub mod extensions;
pub mod external;
pub mod handles32;
pub mod layout;
pub mod low_memory;
pub mod memory;
pub mod surface;
pub mod version;
pub mod win32;
pub mod x86;
