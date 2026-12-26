//! winmm's handles, and the others it passes on, each as a type of its own
//! (D1338). A value of one of these types is what the program or an import
//! gave: nothing says that it names something until its table is asked.

use nt_types::{Ptr, narrow, wide};

/// Declares handle types: pointer-sized, compared by value, 0 by default.
macro_rules! handles {
    ($( $(#[$doc:meta])* $name:ident; )*) => { $(
        $(#[$doc])*
        #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
        #[repr(transparent)]
        pub struct $name(Ptr);

        impl $name {
            pub const NULL: $name = $name(0);

            /// A handle in the `u64` form of the imports and `crates/winmm`.
            pub const fn from_wide(h: u64) -> $name {
                $name(narrow(h))
            }

            /// The `u64` form.
            pub const fn wide(self) -> u64 {
                wide(self.0)
            }

            pub const fn is_null(self) -> bool {
                self.0 == 0
            }
        }

        #[cfg(target_arch = "x86")]
        impl crate::ptr::Arg32 for $name {}
    )* };
}

handles! {
    /// `HWAVEOUT`: an open stream, by the address of its block. Most
    /// functions that take one take a device's number in its place.
    HWaveOut;
    /// `HWAVEIN`: no value is one (D1189).
    HWaveIn;
    /// `HMIDIOUT`: no value is one (D510); a function that takes a device's
    /// number in its place reads it as that.
    HMidiOut;
    /// `HMIDISTRM`: no value is one (D510).
    HMidiStream;
    /// `HMMIO`: an open multimedia file, by the address of its block. What
    /// `mmioOpen` answers can also be TRUE or an error code (D1189).
    HMmio;
    /// `HMODULE`: a loaded module, or NULL for the executable.
    HModule;
    /// `HRSRC`: a resource that was found.
    HResource;
    /// `HGLOBAL`: a global memory block, or a loaded resource.
    HGlobal;
}
