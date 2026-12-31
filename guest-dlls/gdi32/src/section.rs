//! The memory of DIB sections (D335 to D338, D744 §9, D1468), the one thing
//! that gdi32 owns of a drawing object: allocated when the host has checked the
//! BITMAPINFO, and freed when the host says that the section is gone.

use nt_types::window::{self as op, DibPrepare, FreeBits};

use crate::bridge::{Win32, host, set_last};
use crate::handle::*;
use crate::imports::{self as k, VirtualRegion};
use crate::ptr::{self, GuestPtr, give};
use guest_common::sync::SpinLock;

/// A BITMAPINFO, as `wingdi.h` has it: a header that says its own size, the
/// masks or the colours behind it.
pub type BitmapInfo = nt_types::abi::BitmapInfoHeader;

/// A view of a program's file mapping, which this unmaps. The mapping is the
/// program's (Learn: it closes `hSection` itself after DeleteObject).
#[derive(Debug)]
struct View(GuestPtr<u8>);

impl View {
    /// Map `size` bytes of `section` from `offset`: the view and the bits in it.
    /// It starts at the 64 KiB allocation granularity below `offset`; a mapping
    /// that cannot be mapped read-write (Learn: read-only DIB sections are not
    /// supported) fails.
    fn map(section: Handle, offset: u32, size: u64) -> Option<(View, GuestPtr<u8>)> {
        const GRANULARITY: u64 = 0x1_0000;
        const VIEW_SHARE: u32 = 1;
        const PAGE_READWRITE: u32 = 4;
        let skip = u64::from(offset) % GRANULARITY;
        let mut base = GuestPtr::<u8>::null();
        let mut at = (u64::from(offset) - skip) as i64;
        let mut len = usize::try_from(skip.checked_add(size)?).ok()?;
        let status = k::NtMapViewOfSection(
            section,
            Handle::CURRENT_PROCESS,
            GuestPtr::of(&mut base),
            0,
            0,
            GuestPtr::of(&mut at),
            GuestPtr::of(&mut len),
            VIEW_SHARE,
            0,
            PAGE_READWRITE,
        );
        (status == 0 && !base.is_null()).then(|| (View(base), base.add(skip as usize)))
    }
}

impl Drop for View {
    fn drop(&mut self) {
        k::NtUnmapViewOfSection(Handle::CURRENT_PROCESS, self.0);
    }
}

/// The most DIB sections over file mappings at once; one more fails with
/// ERROR_NOT_ENOUGH_MEMORY (`limit gdi-section-views`).
const MAX_VIEWS: usize = 1024;

/// Each such section's bits and the view they are in.
struct Views {
    count: usize,
    slots: [Option<(GuestPtr<u8>, View)>; MAX_VIEWS],
}

static VIEWS: SpinLock<Views> = SpinLock::new(Views { count: 0, slots: [const { None }; MAX_VIEWS] });

impl Views {
    /// Keep `view` for the section whose bits are at `bits`; the view back when
    /// the table is full.
    fn keep(bits: GuestPtr<u8>, view: View) -> Result<(), View> {
        let mut v = VIEWS.lock();
        let Some(free) = v.slots.iter_mut().find(|s| s.is_none()) else { return Err(view) };
        *free = Some((bits, view));
        v.count += 1;
        Ok(())
    }

    /// The view that `bits` are in; `None` for memory gdi32 allocated.
    fn take(bits: GuestPtr<u8>) -> Option<View> {
        let mut v = VIEWS.lock();
        if v.count == 0 {
            return None;
        }
        let (_, view) = v.slots.iter_mut().find(|s| s.as_ref().is_some_and(|s| s.0 == bits))?.take()?;
        v.count -= 1;
        Some(view)
    }
}

/// Free the DIB bits that the host handed back: the pages `CreateDIBSection`
/// gave the bitmap, or the view it mapped.
pub fn free_bits(free: &FreeBits) {
    if free.base == 0 {
        return;
    }
    match Views::take(GuestPtr::new(free.base)) {
        Some(view) => drop(view),
        None => drop(VirtualRegion::from_raw(free.base)),
    }
}

/// The memory of a section that is not a bitmap's yet.
enum Bits {
    Pages(VirtualRegion),
    /// In [`VIEWS`] already.
    View(GuestPtr<u8>),
}

impl Bits {
    fn at(&self) -> GuestPtr<u8> {
        match self {
            Bits::Pages(p) => GuestPtr::new(p.addr()),
            Bits::View(at) => *at,
        }
    }

    /// The bitmap's from now on, until the host hands it back.
    fn give_away(self) {
        if let Bits::Pages(p) = self {
            let _ = p.into_raw();
        } else {
            core::mem::forget(self);
        }
    }
}

/// The view goes; the pages do by themselves.
struct Unused(Option<Bits>);

impl Drop for Unused {
    fn drop(&mut self) {
        if let Some(Bits::View(at)) = &self.0 {
            drop(Views::take(*at));
        }
    }
}

/// A program's BITMAPINFO, read once.
struct Info {
    /// The header's bytes, at most a BITMAPV5HEADER's, and what follows it.
    bytes: [u8; Info::HEADER + Info::BEHIND],
}

impl Info {
    const HEADER: usize = 124;
    /// Three masks and 256 colours.
    const BEHIND: usize = 12 + 4 * 256;

    /// What is at `info`. An unreadable header is an access violation in the
    /// caller, masks or colours that are cut off are ERROR_INVALID_PARAMETER
    /// (run C50). A header the host refuses for its size is there with no more
    /// than that.
    fn read(info: GuestPtr<BitmapInfo>, usage: u32) -> Result<Info, Win32> {
        const BI_BITFIELDS: u32 = 3;
        const WITH_MASKS: usize = 52;
        const DIB_PAL_COLORS: u32 = 1;
        const FIXED: usize = size_of::<BitmapInfo>();
        let mut b = [0u8; Info::HEADER + Info::BEHIND];
        let own = ptr::start_of_mut(&mut b).cast::<BitmapInfo>();
        let from = info.cast::<u8>();
        let size = info.cast::<u32>().read_once();
        if size < FIXED as u32 {
            own.write(BitmapInfo { size, ..BitmapInfo::default() });
            return Ok(Info { bytes: b });
        }
        // The copy's header ends where the masks and the colours begin, whatever size
        // the program's has by now.
        let head = (size as usize).min(Info::HEADER);
        let header = BitmapInfo { size: head as u32, ..info.read() };
        own.write(header);
        ptr::read_bytes_into(from.add(FIXED), &mut b[FIXED..head]);
        let mut behind = if header.compression == BI_BITFIELDS && head < WITH_MASKS { 12 } else { 0 };
        if (1..=8).contains(&header.bit_count) {
            let (all, used) = (1u32 << header.bit_count, header.clr_used);
            // A colour, or the number of one of the palette's.
            let entry = if usage == DIB_PAL_COLORS { 2 } else { 4 };
            behind += entry * if used == 0 || used > all { all } else { used } as usize;
        }
        if behind != 0 {
            let to = ptr::start_of_mut(&mut b[head..head + behind]);
            let at = from.add(size as usize);
            let status =
                k::NtReadVirtualMemory(Handle::CURRENT_PROCESS, at, to, behind as u64, GuestPtr::<usize>::null());
            if status != 0 {
                return Err(Win32::INVALID_PARAMETER);
            }
        }
        Ok(Info { bytes: b })
    }
}

/// `HBITMAP CreateDIBSection(HDC, const BITMAPINFO *, UINT usage, VOID **bits,
/// HANDLE section, DWORD offset)`: the host checks the BITMAPINFO and says how
/// many bytes; the bits are committed read-write pages here, or a read-write
/// view of the program's file mapping at `offset` (D744 §9).
#[unsafe(no_mangle)]
pub extern "system" fn CreateDIBSection(
    hdc: HDc,
    info: GuestPtr<BitmapInfo>,
    usage: u32,
    bits_out: GuestPtr<GuestPtr<u8>>,
    section: Handle,
    offset: u32,
) -> HBitmap {
    let refused = |e: Win32| {
        if !e.is_success() {
            set_last(e);
        }
        HBitmap::NULL
    };
    let none = |e: Win32| {
        if !bits_out.is_null() {
            bits_out.write(GuestPtr::null());
        }
        refused(e)
    };
    // Learn: the bits are DWORD-aligned, so the offset must be a multiple
    // of 4 (the error inferred).
    if !section.is_null() && !offset.is_multiple_of(4) {
        return none(Win32::INVALID_PARAMETER);
    }
    let mut info = if info.is_null() { None } else { Some(Info::read(info, usage)) };
    let info = match &mut info {
        None => GuestPtr::null(),
        Some(Ok(i)) => ptr::start_of_mut(&mut i.bytes),
        Some(Err(e)) => return none(*e),
    };
    match create(hdc, info, usage, section, offset) {
        Ok((bitmap, bits, more)) => {
            let h = bitmap.into_handle();
            // A program that gave a bad place for the bits gets neither.
            if !bits_out.is_null() {
                give(bits_out, bits, || drop(Owned::new(h)));
            }
            if more {
                // A V4 or V5 header succeeds with ERROR_INVALID_PARAMETER set (run r1).
                set_last(Win32::INVALID_PARAMETER);
            }
            h
        }
        // JPEG and PNG leave *ppvBits alone (run r1, dib-jpeg).
        Err((true, e)) => refused(e),
        Err((false, e)) => none(e),
    }
}

/// What [`create`] makes, and its errors.
type Created = Result<(Owned<HBitmap>, GuestPtr<u8>, bool), (bool, Win32)>;

/// The section that the DLL's own BITMAPINFO at `info` describes, its bits, and
/// whether there is an error to tell all the same; or whether the place for the
/// bits stays as it is, and the error.
pub(crate) fn create(hdc: HDc, info: GuestPtr<u8>, usage: u32, section: Handle, offset: u32) -> Created {
    let mut plan = DibPrepare::default();
    let reply = host(op::GDI_DIB_PREPARE, (hdc, info, usage, GuestPtr::of(&mut plan)));
    if reply.failed() {
        return Err((plan.flags & 1 != 0, reply.error));
    }
    let bits = if section.is_null() {
        Bits::Pages(VirtualRegion::commit(plan.size).map_err(|_| (false, Win32::NOT_ENOUGH_MEMORY))?)
    } else {
        // The error of a mapping that cannot be mapped is inferred.
        let (view, at) = View::map(section, offset, plan.size).ok_or((false, Win32::INVALID_PARAMETER))?;
        Views::keep(at, view).map_err(|_| (false, Win32::NOT_ENOUGH_MEMORY))?;
        Bits::View(at)
    };
    let at = bits.at();
    let mut bits = Unused(Some(bits));
    let reply = if section.is_null() {
        host(op::GDI_DIB_CREATE, (hdc, info, usage, at))
    } else {
        host(op::GDI_DIB_CREATE, (hdc, info, usage, at, section, offset))
    };
    let bitmap = Owned::new(reply.value::<HBitmap>()).ok_or((false, reply.error))?;
    if let Some(bits) = bits.0.take() {
        bits.give_away();
    }
    Ok((bitmap, at, plan.flags & 2 != 0))
}
