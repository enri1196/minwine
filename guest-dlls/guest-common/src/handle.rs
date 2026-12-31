//! [`Handle`]: a kernel object's handle as a type of its own (D1336), and
//! [`HModule`], a loaded module's (D1339); [`FileHandle`], a file's, and [`Socket`]
//! (D1440); [`HKey`], a registry key's (D1421); [`HHeap`], a heap's (D1426).
//! [`handle_types!`](crate::handle_types) declares a DLL's own handles
//! (D1340).

use nt_types::{Ptr, SPtr, narrow, wide, wide_s};

/// A `HANDLE`: a kernel object of this process, or a pseudo-handle. It has
/// the pointer-sized storage a program passes and widens with its sign
/// (D1127), as [`Hwnd`](crate::hwnd::Hwnd) does. It does not own the object:
/// dropping it closes nothing.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(transparent)]
pub struct Handle(SPtr);

impl Handle {
    /// No handle.
    pub const NULL: Handle = Handle(0);
    /// `INVALID_HANDLE_VALUE`, which some functions take for something other
    /// than a handle. It is [`Handle::CURRENT_PROCESS`] too.
    pub const INVALID: Handle = Handle::from_wide(u64::MAX);
    /// `NtCurrentProcess()`.
    pub const CURRENT_PROCESS: Handle = Handle::from_wide(u64::MAX);
    /// `NtCurrentThread()`.
    pub const CURRENT_THREAD: Handle = Handle::from_wide(u64::MAX - 1);

    /// A handle in the `u64` form that some imports return.
    pub const fn from_wide(h: u64) -> Handle {
        Handle(narrow(h))
    }

    /// The `u64` form.
    pub const fn wide(self) -> u64 {
        wide_s(self.0)
    }

    /// The pointer-sized form, for a call whose parameters are numbers.
    pub const fn arg(self) -> SPtr {
        self.0
    }

    pub const fn is_null(self) -> bool {
        self.0 == 0
    }
}

#[cfg(target_arch = "x86")]
impl crate::ptr::Arg32 for Handle {}

impl crate::com::Arg for Handle {
    type Passed = Handle;
    fn pass(self) -> Handle {
        self
    }
    fn take(passed: Handle) -> Handle {
        passed
    }
}

/// An `HMODULE` or `HINSTANCE`: the address of a loaded module's image, or
/// NULL, which most functions take as the executable. It is no kernel object's
/// handle, and it widens as an address does.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(transparent)]
pub struct HModule(Ptr);

impl HModule {
    pub const NULL: HModule = HModule(0);

    /// A module in the `u64` form that some imports return.
    pub const fn from_wide(h: u64) -> HModule {
        HModule(narrow(h))
    }

    /// The `u64` form.
    pub const fn wide(self) -> u64 {
        wide(self.0)
    }

    /// The pointer-sized form, for a call whose parameters are numbers.
    pub const fn arg(self) -> Ptr {
        self.0
    }

    pub const fn is_null(self) -> bool {
        self.0 == 0
    }
}

#[cfg(target_arch = "x86")]
impl crate::ptr::Arg32 for HModule {}

/// The handle of a file, or of a pipe, a console or a device, which `ReadFile`
/// and the other file functions take alike. (`HFILE` is another thing, the
/// number of `_lopen`.) It is a kernel object's handle, so it becomes a
/// [`Handle`] freely, to be closed or duplicated; the other way is
/// [`FileHandle::of`], in words.
///
/// `CreateFileW` fails with [`FileHandle::INVALID`], not with NULL. What a program
/// passes may be either.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(transparent)]
pub struct FileHandle(Handle);

impl FileHandle {
    pub const NULL: FileHandle = FileHandle(Handle::NULL);
    /// `INVALID_HANDLE_VALUE`.
    pub const INVALID: FileHandle = FileHandle(Handle::from_wide(u64::MAX));

    /// `h` as a file's handle, whatever it names: the call it is given to finds
    /// out.
    pub const fn of(h: Handle) -> FileHandle {
        FileHandle(h)
    }

    /// A file in the `u64` form that some imports return.
    pub const fn from_wide(h: u64) -> FileHandle {
        FileHandle(Handle::from_wide(h))
    }

    /// The `u64` form.
    pub const fn wide(self) -> u64 {
        self.0.wide()
    }

    pub const fn is_null(self) -> bool {
        self.0.is_null()
    }

    pub const fn is_invalid(self) -> bool {
        self.wide() == FileHandle::INVALID.wide()
    }
}

impl From<FileHandle> for Handle {
    fn from(file: FileHandle) -> Handle {
        file.0
    }
}

#[cfg(target_arch = "x86")]
impl crate::ptr::Arg32 for FileHandle {}

/// A `SOCKET` of Windows Sockets. Its number is a kernel handle's, but the
/// functions of ws2_32 take it, and there 0 is a socket like another: the value
/// that names none is [`Socket::INVALID`]. Their order means nothing; it serves a
/// sorted list.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
#[repr(transparent)]
pub struct Socket(SPtr);

impl Socket {
    /// `INVALID_SOCKET`.
    pub const INVALID: Socket = Socket::from_wide(u64::MAX);

    /// `h` as a socket, whatever it names: the call it is given to finds out.
    pub const fn of(h: Handle) -> Socket {
        Socket(h.0)
    }

    /// A socket in the `u64` form of the imports and the host crates.
    pub const fn from_wide(s: u64) -> Socket {
        Socket(narrow(s))
    }

    /// The `u64` form.
    pub const fn wide(self) -> u64 {
        wide_s(self.0)
    }

    pub const fn is_invalid(self) -> bool {
        self.wide() == Socket::INVALID.wide()
    }

    /// The kernel object that a socket is, for a function that takes any kind of
    /// handle.
    pub const fn object(self) -> Handle {
        Handle(self.0)
    }
}

#[cfg(target_arch = "x86")]
impl crate::ptr::Arg32 for Socket {}

/// An `HKEY`: an open registry key, or one of the predefined ones, which are
/// numbers and never close. It widens with its sign, as they are defined
/// (`(ULONG_PTR)(LONG)0x80000001`), and does not own the key.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(transparent)]
pub struct HKey(SPtr);

impl HKey {
    pub const NULL: HKey = HKey(0);
    pub const CLASSES_ROOT: HKey = HKey::predefined(0x8000_0000);
    pub const CURRENT_USER: HKey = HKey::predefined(0x8000_0001);
    pub const LOCAL_MACHINE: HKey = HKey::predefined(0x8000_0002);
    pub const USERS: HKey = HKey::predefined(0x8000_0003);
    pub const CURRENT_CONFIG: HKey = HKey::predefined(0x8000_0005);

    const fn predefined(n: u32) -> HKey {
        HKey(n as i32 as SPtr)
    }

    /// A key in the `u64` form.
    pub const fn from_wide(h: u64) -> HKey {
        HKey(narrow(h))
    }

    /// The `u64` form.
    pub const fn wide(self) -> u64 {
        wide_s(self.0)
    }

    pub const fn is_null(self) -> bool {
        self.0 == 0
    }

    /// The kernel object that an open key is, for a function that takes any
    /// kind of handle.
    pub const fn object(self) -> Handle {
        Handle(self.0)
    }
}

#[cfg(target_arch = "x86")]
impl crate::ptr::Arg32 for HKey {}

impl crate::com::Arg for HKey {
    type Passed = HKey;
    fn pass(self) -> HKey {
        self
    }
    fn take(passed: HKey) -> HKey {
        passed
    }
}

crate::handle_types! {
    /// A heap's handle: the address of its header, so it widens as an address
    /// does. A heap of a 32-bit program may be above 2 GB.
    HHeap;
}

/// `handle_types! { /// doc  HName; … }`: a type for each kind of handle a
/// DLL hands out or passes on that is not a kernel object's: pointer-sized,
/// compared by value, NULL by default. A value of one is what the program or
/// an import gave: nothing says that it names something until its table is
/// asked. To read or write one through a `GuestPtr`, implement `Pod` for it
/// in the DLL's `ptr.rs`.
#[macro_export]
macro_rules! handle_types {
    ($( $(#[$doc:meta])* $name:ident; )*) => { $(
        $(#[$doc])*
        #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
        #[repr(transparent)]
        pub struct $name(::nt_types::Ptr);

        impl $name {
            pub const NULL: $name = $name(0);

            /// A handle that a field of a system structure holds.
            pub const fn new(h: ::nt_types::Ptr) -> $name {
                $name(h)
            }

            /// A handle in the `u64` form of the imports and the host crates.
            pub const fn from_wide(h: u64) -> $name {
                $name(::nt_types::narrow(h))
            }

            /// The `u64` form.
            pub const fn wide(self) -> u64 {
                ::nt_types::wide(self.0)
            }

            /// The pointer-sized form, for a field of a system structure.
            pub const fn raw(self) -> ::nt_types::Ptr {
                self.0
            }

            pub const fn is_null(self) -> bool {
                self.0 == 0
            }
        }

        impl $crate::handles::Key for $name {
            fn from_wide(h: u64) -> $name {
                $name::from_wide(h)
            }

            fn wide(self) -> u64 {
                $name::wide(self)
            }
        }

        #[cfg(target_arch = "x86")]
        impl $crate::ptr::Arg32 for $name {}

        impl $crate::com::Arg for $name {
            type Passed = $name;
            fn pass(self) -> $name {
                self
            }
            fn take(passed: $name) -> $name {
                passed
            }
        }
    )* };
}
