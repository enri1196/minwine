//! `MinwineWindow` from 32-bit code (D1133 rule 7): the call's twelve slots
//! and its result are the same in both widths, and most operations point at
//! structures that are too. The arguments here point at structures with
//! pointer-sized fields: they are widened into the thunk area, and what the
//! handler changed there is narrowed back.
//!
//! An argument the thunk cannot read passes on as it is: the handler then
//! answers ERROR_NOACCESS, as for a 64-bit caller. A structure size
//! (`cbSize`) that is not one of the x86 sizes passes on as 0, which every
//! handler refuses.

use guest_mem::{GuestMemory, GuestMemoryExt, to_bytes};
use nt_types::NtStatus;
use nt_types::abi::{
    Bitmap, CreateStructW, DiDataFormat, DiObjectDataFormat, DiPropHeader, DiPropPointer, DibSection, ExtLogPen,
    IconInfo, KbdLlHookStruct, LogBrush, MenuBarInfo, MenuInfo, MenuItemInfoW, MsLlHookStruct, Msg, NcCalcSizeParams,
    OutlineTextMetricW, PaintStruct, Plain, RawInputDevice, RawInputDeviceList, RawInputHeader, WindowPos, WndClassExW,
    Wow64Convert, Wow64Struct,
};
use nt_types::window::{self as op, WindowCall, WindowResult};

use super::{Fixup, Thunk, handle64};

mod xaudio2;

/// The most entries an array argument is converted for: more than any of
/// the lists holds.
const MAX_LIST: u64 = 1024;
/// The room `GetOutlineTextMetricsW` is given: the structure and four names
/// of at most 64 characters, twice over.
const OUTLINE_ROOM: u64 = 2048;

/// The object type in a GDI handle (`GDI_OBJTYPE_*`, bits 16 to 22).
mod gdi {
    pub const BITMAP: u64 = 0x05;
    pub const BRUSH: u64 = 0x10;
    pub const EXTPEN: u64 = 0x50;
}

/// `DIPROP_APPDATA`: the one property whose structure holds a pointer-sized
/// value (`dinput.h`).
const DIPROP_APPDATA: u64 = 22;

/// The `WH_MOUSE_LL` hook type `hook::LL_EVENT` answers.
const WH_MOUSE_LL: u64 = 14;

/// What a converted operation gives back once the handler returned.
#[derive(Debug)]
pub struct Window {
    /// The caller's `WindowResult`.
    result: u64,
    backs: Vec<Back>,
}

#[derive(Debug)]
enum Back {
    /// A structure at `scratch`, narrowed into the caller's `len86` bytes at
    /// `guest` if the handler changed it from `before`. With `sized` its
    /// first field, the x86 `cbSize`, stays the caller's.
    Struct { convert: Wow64Convert, scratch: u64, before: Vec<u8>, guest: u64, len86: usize, sized: bool },
    /// An array: as many elements as the operation's value says, at most
    /// `max`; `convert` narrows one (`None`: a pointer-sized value).
    List { convert: Option<Wow64Convert>, size64: usize, size86: usize, scratch: u64, guest: u64, max: u64 },
    /// `GDI_OBJECT`: the structure of an object type; `guest` NULL asks for
    /// its size.
    Object { kind: u64, scratch: u64, guest: u64, cb: u64 },
    /// `gdi_text::OUTLINE_METRICS`.
    Outline { scratch: u64, guest: u64, cb: u64 },
    /// `hook::LL_EVENT`: the structure of the hook type in the value.
    LowLevelEvent { scratch: u64, guest: u64 },
    /// `mouse::RAW_DATA`: a RAWINPUT, its size at `size` (the thunk's copy).
    RawData { scratch: u64, guest: u64, size: u64, size_guest: u64 },
}

/// A conversion in progress.
struct Build<'t, 'a> {
    t: &'t mut Thunk<'a>,
    a: [u64; 12],
    backs: Vec<Back>,
}

fn delta(size64: usize, size86: usize) -> u64 {
    (size64 - size86) as u64
}

impl Build<'_, '_> {
    /// Slot `i`, a pointer to a `T` the handler reads, writes or both.
    fn one<T: Wow64Struct + Plain>(&mut self, i: usize) -> Result<(), NtStatus> {
        self.widen::<T>(i, T::X86_SIZE, None)
    }

    /// Slot `i`, a pointer to a `T` that starts with its size: `sizes` are
    /// the sizes taken, x86 and x64.
    fn sized<T: Wow64Struct + Plain>(&mut self, i: usize, sizes: &[(usize, usize)]) -> Result<(), NtStatus> {
        let Ok(cb) = self.t.mem.read_u32(self.a[i]) else { return Ok(()) };
        let (len86, cb64) = sizes.iter().copied().find(|(x86, _)| *x86 == cb as usize).unwrap_or((u32::SIZE, 0));
        self.widen::<T>(i, len86, Some(cb64 as u32))
    }

    fn widen<T: Wow64Struct + Plain>(&mut self, i: usize, len86: usize, cb64: Option<u32>) -> Result<(), NtStatus> {
        let guest = self.a[i];
        if guest == 0 {
            return Ok(());
        }
        let Ok(mut x86) = self.t.mem.read_vec(guest, len86) else { return Ok(()) };
        x86.resize(T::X86_SIZE, 0);
        let mut x64 = vec![0u8; T::SIZE];
        T::convert(true, &x86, &mut x64, &mut |p| p);
        if let Some(cb) = cb64 {
            cb.write_to(&mut x64);
        }
        let scratch = self.t.put(&x64)?;
        self.a[i] = scratch;
        self.backs.push(Back::Struct {
            convert: T::convert,
            scratch,
            before: x64,
            guest,
            len86,
            sized: cb64.is_some(),
        });
        Ok(())
    }

    /// Slot `i`, an array the handler fills with at most `max` elements of
    /// `size64` bytes.
    fn list(
        &mut self,
        i: usize,
        max: u64,
        convert: Option<Wow64Convert>,
        size64: usize,
        size86: usize,
    ) -> Result<(), NtStatus> {
        let (guest, max) = (self.a[i], max.min(MAX_LIST));
        if guest == 0 || max == 0 {
            return Ok(());
        }
        let scratch = self.t.alloc(max * size64 as u64)?;
        self.a[i] = scratch;
        self.backs.push(Back::List { convert, size64, size86, scratch, guest, max });
        Ok(())
    }

    fn list_of<T: Wow64Struct + Plain>(&mut self, i: usize, max: u64) -> Result<(), NtStatus> {
        self.list(i, max, Some(T::convert), T::SIZE, T::X86_SIZE)
    }

    /// Slot `i`, a `cbSize` argument for a `T`.
    fn size_argument<T: Wow64Struct + Plain>(&mut self, i: usize) -> bool {
        let known = self.a[i] as u32 as usize == T::X86_SIZE;
        self.a[i] = if known { T::SIZE as u64 } else { 0 };
        known
    }

    /// `[object, cb, buffer*, ansi]`: the types with pointer-sized fields.
    fn gdi_object(&mut self) -> Result<(), NtStatus> {
        let (kind, cb, guest) = ((self.a[0] >> 16) & 0x7F, u64::from(self.a[1] as u32), self.a[2]);
        let cb64 = match kind {
            _ if guest == 0 || cb == 0 => 0,
            // A buffer too small for a BITMAP gets nothing; only one that
            // holds a DIBSECTION gets it.
            gdi::BITMAP if cb < Bitmap::X86_SIZE as u64 => 1,
            gdi::BITMAP if cb < DibSection::X86_SIZE as u64 => Bitmap::SIZE as u64,
            gdi::BITMAP => DibSection::SIZE as u64,
            // What fits of the x86 form is copied when it is narrowed.
            gdi::BRUSH => LogBrush::SIZE as u64,
            gdi::EXTPEN => (cb + delta(ExtLogPen::SIZE, ExtLogPen::X86_SIZE)).min(4 * MAX_LIST),
            _ => return Ok(()),
        };
        if !matches!(kind, gdi::BITMAP | gdi::BRUSH | gdi::EXTPEN) {
            return Ok(());
        }
        let mut scratch = 0;
        if guest != 0 {
            scratch = self.t.alloc(cb64.max(1))?;
            self.a[2] = scratch;
        }
        self.a[1] = cb64;
        self.backs.push(Back::Object { kind, scratch, guest, cb });
        Ok(())
    }

    /// `[HRAWINPUT, command, data*, size*, cbSizeHeader]` from slot 1: the
    /// x64 header is 8 bytes longer, in the data and in both sizes.
    fn raw_data(&mut self) -> Result<(), NtStatus> {
        let (guest, size_guest) = (self.a[3], self.a[4]);
        if !self.size_argument::<RawInputHeader>(5) || size_guest == 0 {
            return Ok(());
        }
        let Ok(have) = self.t.mem.read_u32(size_guest) else { return Ok(()) };
        let have64 = u64::from(have).saturating_add(delta(RawInputHeader::SIZE, RawInputHeader::X86_SIZE));
        let have64 = u32::try_from(have64).unwrap_or(u32::MAX);
        let size = self.t.put(&have64.to_le_bytes())?;
        self.a[4] = size;
        let mut scratch = 0;
        if guest != 0 {
            scratch = self.t.alloc(4 * MAX_LIST)?;
            self.a[3] = scratch;
        }
        self.backs.push(Back::RawData { scratch, guest, size, size_guest });
        Ok(())
    }

    /// `[SET_FORMAT, id, DIDATAFORMAT*]`: the format and its objects, both
    /// with a size of their own. What cannot be read passes on where it is,
    /// for the handler's `ERROR_NOACCESS`.
    fn data_format(&mut self) -> Result<(), NtStatus> {
        let Ok(x86) = self.t.mem.read_vec(self.a[2], DiDataFormat::X86_SIZE) else { return Ok(()) };
        let mut format: DiDataFormat = widened(&x86);
        format.size = x64_size::<DiDataFormat>(format.size);
        format.obj_size = x64_size::<DiObjectDataFormat>(format.obj_size);
        let count = u64::from(format.num_objs);
        if format.objects != 0
            && (1..=MAX_LIST).contains(&count)
            && let Ok(x86) = self.t.mem.read_vec(format.objects, count as usize * DiObjectDataFormat::X86_SIZE)
        {
            let objects = x86.as_chunks::<{ DiObjectDataFormat::X86_SIZE }>().0;
            let x64: Vec<u8> = objects.iter().flat_map(|o| to_bytes(&widened::<DiObjectDataFormat>(o))).collect();
            format.objects = self.t.put(&x64)?;
        }
        self.a[2] = self.t.put(&to_bytes(&format))?;
        Ok(())
    }

    /// `DIPROP_APPDATA`'s `[GET_PROP, id, property, header*, out*]` and
    /// `[SET_PROP, id, property, header*]`: a DIPROPPOINTER.
    fn app_data(&mut self) -> Result<(), NtStatus> {
        let get = self.a[0] == op::dinput::GET_PROP;
        // GetProperty reads the header only.
        let len = if get { DiPropHeader::SIZE } else { DiPropPointer::X86_SIZE };
        let Ok(mut x86) = self.t.mem.read_vec(self.a[3], len) else { return Ok(()) };
        x86.resize(DiPropPointer::X86_SIZE, 0);
        let mut property: DiPropPointer = widened(&x86);
        property.header.size = x64_size::<DiPropPointer>(property.header.size);
        self.a[3] = self.t.put(&to_bytes(&property))?;
        if get {
            let guest = std::mem::replace(&mut self.a[4], self.t.alloc(DiPropPointer::SIZE as u64)?);
            let before = vec![0u8; DiPropPointer::SIZE];
            self.t.mem.write(self.a[4], &before).map_err(|_| NtStatus::ACCESS_VIOLATION)?;
            self.backs.push(Back::Struct {
                convert: DiPropPointer::convert,
                scratch: self.a[4],
                before,
                guest,
                len86: DiPropPointer::X86_SIZE,
                sized: true,
            });
        }
        Ok(())
    }

    /// The operation's arguments.
    fn convert(&mut self, operation: u32) -> Result<(), NtStatus> {
        const ITEM: [(usize, usize); 2] = [
            (MenuItemInfoW::X86_SIZE, MenuItemInfoW::SIZE),
            // Without hbmpItem, the last field.
            (MenuItemInfoW::X86_SIZE - 4, MenuItemInfoW::SIZE - 8),
        ];
        match operation {
            op::REGISTER => self.sized::<WndClassExW>(0, &[(WndClassExW::X86_SIZE, WndClassExW::SIZE)]),
            op::CREATE => self.one::<CreateStructW>(0),
            op::CREATE_GEOMETRY if self.a[1] == 3 => self.one::<CreateStructW>(2),
            op::PEEK | op::GET | op::TRANSLATE => self.one::<Msg>(0),
            op::BEGIN_PAINT | op::END_PAINT => self.one::<PaintStruct>(1),
            op::POS_BEGIN => self.one::<WindowPos>(7),
            op::POS_CALC => {
                self.one::<WindowPos>(0)?;
                self.one::<NcCalcSizeParams>(2)
            }
            op::POS_COMMIT => self.one::<WindowPos>(0),
            op::POS_DEFAULT => self.one::<WindowPos>(1),
            op::MSGWAIT => {
                let count = self.a[0];
                self.handles(1, count)
            }
            op::FOCUS if self.a[0] == op::focus::NEXT => self.one::<WindowPos>(3),
            // cbSize and lpszClassName stay the caller's: the handler does
            // not write them.
            op::CLASS if self.a[0] == op::class::INFO => self.one::<WndClassExW>(3),
            op::CURSOR if self.a[0] == op::cursor::INFO => self.one::<IconInfo>(2),
            op::CURSOR if self.a[0] == op::cursor::INDIRECT => self.one::<IconInfo>(1),
            op::MENU => match self.a[0] {
                op::menu::INSERT | op::menu::SET_ITEM | op::menu::GET_ITEM => self.sized::<MenuItemInfoW>(4, &ITEM),
                op::menu::INFO_GET | op::menu::INFO_SET => {
                    self.sized::<MenuInfo>(2, &[(MenuInfo::X86_SIZE, MenuInfo::SIZE)])
                }
                op::menu::BAR_INFO => self.sized::<MenuBarInfo>(4, &[(MenuBarInfo::X86_SIZE, MenuBarInfo::SIZE)]),
                _ => Ok(()),
            },
            op::GDI_OBJECT => self.gdi_object(),
            op::GDI_TEXT if self.a[0] == op::gdi_text::OUTLINE_METRICS => {
                let (cb, guest) = (self.a[2], self.a[3]);
                let mut scratch = 0;
                if guest != 0 {
                    scratch = self.t.alloc(OUTLINE_ROOM)?;
                    (self.a[2], self.a[3]) = (OUTLINE_ROOM, scratch);
                }
                self.backs.push(Back::Outline { scratch, guest, cb });
                Ok(())
            }
            op::KEYBOARD if self.a[0] == op::keyboard::LAYOUT_LIST => {
                self.a[1] = self.a[1].min(MAX_LIST);
                let max = self.a[1];
                self.list(2, max, None, u64::SIZE, u32::SIZE)
            }
            op::HOOK if self.a[0] == op::hook::SKIP => self.one::<Msg>(1),
            op::HOOK if self.a[0] == op::hook::LL_EVENT => {
                let guest = self.a[2];
                let scratch = self.t.alloc(MsLlHookStruct::SIZE as u64)?;
                self.a[2] = scratch;
                self.backs.push(Back::LowLevelEvent { scratch, guest });
                Ok(())
            }
            op::MOUSE => match self.a[0] {
                op::mouse::RAW_REGISTER => {
                    let (list, count) = (self.a[1], u64::from(self.a[2] as u32));
                    if !self.size_argument::<RawInputDevice>(3) || list == 0 || count == 0 || count > MAX_LIST {
                        return Ok(());
                    }
                    let Ok(x86) = self.t.mem.read_vec(list, count as usize * RawInputDevice::X86_SIZE) else {
                        return Ok(());
                    };
                    let mut x64 = vec![0u8; count as usize * RawInputDevice::SIZE];
                    for (s, d) in x86
                        .as_chunks::<{ RawInputDevice::X86_SIZE }>()
                        .0
                        .iter()
                        .zip(x64.as_chunks_mut::<{ RawInputDevice::SIZE }>().0)
                    {
                        RawInputDevice::convert(true, s, d, &mut |p| p);
                    }
                    self.a[1] = self.t.put(&x64)?;
                    Ok(())
                }
                op::mouse::RAW_REGISTERED => {
                    if !self.size_argument::<RawInputDevice>(3) {
                        return Ok(());
                    }
                    let max = self.t.mem.read_u32(self.a[2]).unwrap_or(0);
                    self.list_of::<RawInputDevice>(1, u64::from(max))
                }
                op::mouse::RAW_DEVICES => {
                    if !self.size_argument::<RawInputDeviceList>(3) {
                        return Ok(());
                    }
                    let max = self.t.mem.read_u32(self.a[2]).unwrap_or(0);
                    self.list_of::<RawInputDeviceList>(1, u64::from(max))
                }
                op::mouse::RAW_DATA => self.raw_data(),
                // GetRawInputBuffer gives 32-bit code the x64 structures
                // (Learn, "WOW64"): only the header size it passes differs.
                op::mouse::RAW_BUFFER => {
                    self.size_argument::<RawInputHeader>(3);
                    Ok(())
                }
                _ => Ok(()),
            },
            op::DINPUT => match self.a[0] {
                op::dinput::SET_FORMAT => self.data_format(),
                op::dinput::GET_PROP | op::dinput::SET_PROP if self.a[2] == DIPROP_APPDATA => self.app_data(),
                _ => Ok(()),
            },
            op::XAUDIO2 => self.xaudio2(),
            _ => Ok(()),
        }
    }

    /// Slot `i`, an array of `count` handles.
    fn handles(&mut self, i: usize, count: u64) -> Result<(), NtStatus> {
        if count == 0 || count > MAX_LIST {
            return Ok(());
        }
        let Ok(b) = self.t.mem.read_vec(self.a[i], 4 * count as usize) else { return Ok(()) };
        let wide: Vec<u8> =
            b.as_chunks::<4>().0.iter().flat_map(|h| handle64(u32::from_le_bytes(*h)).to_le_bytes()).collect();
        self.a[i] = self.t.put(&wide)?;
        Ok(())
    }
}

/// `MinwineWindow` (`Operation, WINDOW_CALL *, WINDOW_RESULT *`).
pub(super) fn window(t: &mut Thunk<'_>) -> Result<(), NtStatus> {
    let [operation, call, result] = [t.call.args[0], t.call.args[1], t.call.args[2]];
    let Some(c) = t.mem.read_vec(call, WindowCall::SIZE).ok().and_then(|b| WindowCall::read_from(&b)) else {
        return Ok(());
    };
    let mut b = Build { t, a: c.args, backs: Vec::new() };
    b.convert(operation as u32)?;
    let Build { t, a, backs } = b;
    if a != c.args {
        t.call.args[1] = t.put(&to_bytes(&WindowCall { args: a }))?;
    }
    if !backs.is_empty() {
        t.fixups.push(Fixup::Window(Window { result, backs }));
    }
    Ok(())
}

impl Window {
    /// Narrow what the handler wrote. `Err` is the status the caller
    /// receives instead of the handler's.
    pub(super) fn finish(&self, mem: &dyn GuestMemory) -> Result<(), NtStatus> {
        let av = |_| NtStatus::ACCESS_VIOLATION;
        let r = WindowResult::read_from(&mem.read_vec(self.result, WindowResult::SIZE).map_err(av)?)
            .expect("the record's bytes");
        // A structure's address in the thunk area is the caller's: the
        // `lppos` of NCCALCSIZE_PARAMS.
        let mut rebase = |p: u64| {
            self.backs
                .iter()
                .find_map(|b| match b {
                    Back::Struct { scratch, guest, .. } if *scratch == p => Some(*guest),
                    _ => None,
                })
                .unwrap_or(p)
        };
        let mut value = r.value;
        for b in &self.backs {
            match b {
                Back::Struct { convert, scratch, before, guest, len86, sized } => {
                    let x64 = mem.read_vec(*scratch, before.len()).map_err(av)?;
                    if x64 == *before {
                        continue;
                    }
                    let mut x86 = mem.read_vec(*guest, *len86).map_err(av)?;
                    let cb = x86.get(..u32::SIZE).map(<[u8]>::to_vec).unwrap_or_default();
                    // Whole: the x86 form is at most as long as the x64 one.
                    x86.resize(x64.len(), 0);
                    convert(false, &x64, &mut x86, &mut rebase);
                    if *sized {
                        x86[..cb.len()].copy_from_slice(&cb);
                    }
                    mem.write(*guest, &x86[..*len86]).map_err(av)?;
                }
                Back::List { convert, size64, size86, scratch, guest, max } => {
                    if r.error != 0 {
                        continue;
                    }
                    let n = value.min(*max) as usize;
                    let x64 = mem.read_vec(*scratch, n * size64).map_err(av)?;
                    let mut x86 = vec![0u8; n * size86];
                    for (s, d) in x64.chunks_exact(*size64).zip(x86.chunks_exact_mut(*size86)) {
                        match convert {
                            Some(c) => c(false, s, d, &mut rebase),
                            None => d.copy_from_slice(&s[..*size86]),
                        }
                    }
                    mem.write(*guest, &x86).map_err(av)?;
                }
                Back::Object { kind, scratch, guest, cb } => {
                    let (len64, len86, x86) = object(*kind, value, *scratch, mem).map_err(av)?;
                    if value != 0 && value == len64 {
                        value = len86;
                        if *guest != 0 && *cb != 0 {
                            let n = x86.len().min(*cb as usize);
                            mem.write(*guest, &x86[..n]).map_err(av)?;
                        }
                    }
                }
                Back::Outline { scratch, guest, cb } => {
                    let less = delta(OutlineTextMetricW::SIZE, OutlineTextMetricW::X86_SIZE);
                    if value < OutlineTextMetricW::SIZE as u64 {
                        continue;
                    }
                    if *guest == 0 {
                        value -= less;
                        continue;
                    }
                    let x64 = mem.read_vec(*scratch, value.min(OUTLINE_ROOM) as usize).map_err(av)?;
                    let mut x86 = vec![0u8; OutlineTextMetricW::X86_SIZE];
                    // The names are offsets from the structure's start.
                    let mut offset = |p: u64| if p == 0 { 0 } else { p.wrapping_sub(less) };
                    OutlineTextMetricW::convert(false, &x64, &mut x86, &mut offset);
                    x86.extend_from_slice(&x64[OutlineTextMetricW::SIZE..]);
                    // `otmSize`, the first field.
                    (x86.len() as u32).write_to(&mut x86);
                    let n = x86.len().min(*cb as usize);
                    mem.write(*guest, &x86[..n]).map_err(av)?;
                    value = n as u64;
                }
                Back::LowLevelEvent { scratch, guest } => {
                    if value == 0 {
                        continue;
                    }
                    let x64 = mem.read_vec(*scratch, MsLlHookStruct::SIZE).map_err(av)?;
                    let x86 = if value >> 32 == WH_MOUSE_LL {
                        narrow::<MsLlHookStruct>(&x64)
                    } else {
                        narrow::<KbdLlHookStruct>(&x64)
                    };
                    mem.write(*guest, &x86).map_err(av)?;
                }
                Back::RawData { scratch, guest, size, size_guest } => {
                    let less = delta(RawInputHeader::SIZE, RawInputHeader::X86_SIZE);
                    // The size is written when there is no buffer or it is
                    // too small.
                    if *guest == 0 || r.error != 0 {
                        const INSUFFICIENT_BUFFER: u32 = 122;
                        if r.error == 0 || r.error == INSUFFICIENT_BUFFER {
                            let need = u64::from(mem.read_u32(*size).map_err(av)?);
                            mem.write_u32(*size_guest, need.saturating_sub(less) as u32).map_err(av)?;
                        }
                        continue;
                    }
                    let n = value.min(4 * MAX_LIST) as usize;
                    let x64 = mem.read_vec(*scratch, n).map_err(av)?;
                    if n < RawInputHeader::SIZE {
                        continue;
                    }
                    let mut x86 = narrow::<RawInputHeader>(&x64);
                    // `dwSize`, the second field: the whole RAWINPUT's.
                    let whole = u32::read_from(&x86[u32::SIZE..]).unwrap_or_default().wrapping_sub(less as u32);
                    whole.write_to(&mut x86[u32::SIZE..]);
                    x86.extend_from_slice(&x64[RawInputHeader::SIZE..]);
                    mem.write(*guest, &x86).map_err(av)?;
                    value = x86.len() as u64;
                }
            }
        }
        if value != r.value {
            mem.write(self.result, &to_bytes(&WindowResult { value, ..r })).map_err(av)?;
        }
        Ok(())
    }
}

/// The x64 `T` of the x86 one in `x86`.
fn widened<T: Wow64Struct + Plain>(x86: &[u8]) -> T {
    let mut x64 = vec![0u8; T::SIZE];
    T::convert(true, x86, &mut x64, &mut |p| p);
    T::read_from(&x64).expect("a whole structure")
}

/// The size of the x64 `T`, for the x86 one's; 0, no size, for another.
fn x64_size<T: Wow64Struct + Plain>(size: u32) -> u32 {
    if size as usize == T::X86_SIZE { T::SIZE as u32 } else { 0 }
}

fn narrow<T: Wow64Struct + Plain>(x64: &[u8]) -> Vec<u8> {
    let mut x86 = vec![0u8; T::X86_SIZE];
    T::convert(false, x64, &mut x86, &mut |p| p);
    x86
}

/// A GDI object's answer: the size the handler gave it, its x86 size and,
/// if it was written at `scratch`, its x86 bytes.
fn object(
    kind: u64,
    value: u64,
    scratch: u64,
    mem: &dyn GuestMemory,
) -> Result<(u64, u64, Vec<u8>), guest_mem::MemError> {
    fn whole<T: Wow64Struct + Plain>(scratch: u64, mem: &dyn GuestMemory) -> Result<Vec<u8>, guest_mem::MemError> {
        if scratch == 0 { Ok(Vec::new()) } else { Ok(narrow::<T>(&mem.read_vec(scratch, T::SIZE)?)) }
    }
    Ok(match kind {
        gdi::BITMAP if value == DibSection::SIZE as u64 => {
            (value, DibSection::X86_SIZE as u64, whole::<DibSection>(scratch, mem)?)
        }
        gdi::BITMAP => (Bitmap::SIZE as u64, Bitmap::X86_SIZE as u64, whole::<Bitmap>(scratch, mem)?),
        gdi::BRUSH => (LogBrush::SIZE as u64, LogBrush::X86_SIZE as u64, whole::<LogBrush>(scratch, mem)?),
        // The head up to `elpStyleEntry`, then every entry.
        _ => {
            let less = delta(ExtLogPen::SIZE, ExtLogPen::X86_SIZE);
            let head = (ExtLogPen::SIZE - u32::SIZE) as u64;
            if value < head || value > 4 * MAX_LIST {
                return Ok((0, 0, Vec::new()));
            }
            let mut x86 = Vec::new();
            if scratch != 0 {
                let mut x64 = mem.read_vec(scratch, value as usize)?;
                let entries = x64.split_off(head as usize);
                x64.resize(ExtLogPen::SIZE, 0);
                x86 = narrow::<ExtLogPen>(&x64);
                x86.truncate(ExtLogPen::X86_SIZE - u32::SIZE);
                x86.extend(entries);
            }
            (value, value - less, x86)
        }
    })
}

#[cfg(test)]
#[path = "window_tests.rs"]
mod tests;
