//! The `HidP_` functions: what a collection's preparsed data says of its
//! reports.

use hid_descriptor::{
    CAP_SIZE, CAPS_SIZE, CapRef, HEADER_SIZE, LinkCollection, Preparsed, ReportType, Status, Usage, UsagePage,
};
use nt_types::Ptr;

use crate::{GuestPtr, ptr};

/// `HIDP_PREPARSED_DATA`, opaque to the program: `hid-descriptor`'s blob
/// (D941).
pub enum PreparsedData {}

impl PreparsedData {
    /// The blob at `data`, if it is one.
    pub fn at<'a>(data: GuestPtr<PreparsedData>) -> Result<Preparsed<'a>, Status> {
        let blob = || {
            if data.is_null() {
                return None;
            }
            let size = Preparsed::size_of(ptr::bytes(data.addr(), HEADER_SIZE))?;
            Preparsed::new(ptr::bytes(data.addr(), size))
        };
        blob().ok_or(Status::INVALID_PREPARSED_DATA)
    }
}

/// `HIDP_CAPS`, as the blob has it.
#[derive(Clone, Copy)]
#[repr(transparent)]
pub struct Caps([u8; CAPS_SIZE]);

/// `NTSTATUS HidP_GetCaps(PHIDP_PREPARSED_DATA PreparsedData, PHIDP_CAPS
/// Capabilities)`.
#[unsafe(no_mangle)]
pub extern "system" fn HidP_GetCaps(data: GuestPtr<PreparsedData>, caps: GuestPtr<Caps>) -> Status {
    PreparsedData::at(data).map(|p| caps.write(Caps(*p.caps()))).into()
}

// ------------------------------------------------------------ caps

/// `HIDP_BUTTON_CAPS`, as the blob has it.
#[derive(Clone, Copy)]
#[repr(transparent)]
pub struct ButtonCaps([u8; CAP_SIZE]);

/// `HIDP_VALUE_CAPS`, as the blob has it.
#[derive(Clone, Copy)]
#[repr(transparent)]
pub struct ValueCaps([u8; CAP_SIZE]);

/// One of the two.
trait Control: ptr::Pod {
    const BUTTON: bool;
    fn of(cap: &CapRef<'_>) -> Self;
}

impl Control for ButtonCaps {
    const BUTTON: bool = true;
    fn of(cap: &CapRef<'_>) -> ButtonCaps {
        ButtonCaps(*cap.windows())
    }
}

impl Control for ValueCaps {
    const BUTTON: bool = false;
    fn of(cap: &CapRef<'_>) -> ValueCaps {
        ValueCaps(*cap.windows())
    }
}

/// The caps of `kind` that these find, as many as fit in `*length` records at
/// `out`, `*length` set to the number written; more than fit is
/// `HIDP_STATUS_BUFFER_TOO_SMALL` (inferred), none
/// `HIDP_STATUS_USAGE_NOT_FOUND` (Learn).
fn specific_caps<C: Control>(
    kind: u32,
    page: UsagePage,
    link: LinkCollection,
    usage: Usage,
    out: GuestPtr<C>,
    length: GuestPtr<u16>,
    data: GuestPtr<PreparsedData>,
) -> Result<(), Status> {
    let p = PreparsedData::at(data)?;
    let kind = ReportType::given(kind)?;
    let room = usize::from(length.read());
    let mut found = 0;
    for cap in p.caps_of(kind, C::BUTTON).filter(|c| c.is_found(page, link, usage)) {
        if found < room {
            out.add(found).write(C::of(&cap));
        }
        found += 1;
    }
    length.write(found.min(room) as u16);
    match found {
        0 => Err(Status::USAGE_NOT_FOUND),
        n if n > room => Err(Status::BUFFER_TOO_SMALL),
        _ => Ok(()),
    }
}

/// `NTSTATUS HidP_GetButtonCaps(HIDP_REPORT_TYPE ReportType,
/// PHIDP_BUTTON_CAPS ButtonCaps, PUSHORT ButtonCapsLength,
/// PHIDP_PREPARSED_DATA PreparsedData)`.
#[unsafe(no_mangle)]
pub extern "system" fn HidP_GetButtonCaps(
    kind: u32,
    caps: GuestPtr<ButtonCaps>,
    length: GuestPtr<u16>,
    data: GuestPtr<PreparsedData>,
) -> Status {
    specific_caps(kind, UsagePage::ANY, LinkCollection::UNSPECIFIED, Usage::ANY, caps, length, data).into()
}

/// `NTSTATUS HidP_GetSpecificButtonCaps(HIDP_REPORT_TYPE ReportType, USAGE
/// UsagePage, USHORT LinkCollection, USAGE Usage, PHIDP_BUTTON_CAPS
/// ButtonCaps, PUSHORT ButtonCapsLength, PHIDP_PREPARSED_DATA
/// PreparsedData)`.
#[unsafe(no_mangle)]
pub extern "system" fn HidP_GetSpecificButtonCaps(
    kind: u32,
    page: UsagePage,
    link: LinkCollection,
    usage: Usage,
    caps: GuestPtr<ButtonCaps>,
    length: GuestPtr<u16>,
    data: GuestPtr<PreparsedData>,
) -> Status {
    specific_caps(kind, page, link, usage, caps, length, data).into()
}

/// `NTSTATUS HidP_GetValueCaps(HIDP_REPORT_TYPE ReportType,
/// PHIDP_VALUE_CAPS ValueCaps, PUSHORT ValueCapsLength,
/// PHIDP_PREPARSED_DATA PreparsedData)`.
#[unsafe(no_mangle)]
pub extern "system" fn HidP_GetValueCaps(
    kind: u32,
    caps: GuestPtr<ValueCaps>,
    length: GuestPtr<u16>,
    data: GuestPtr<PreparsedData>,
) -> Status {
    specific_caps(kind, UsagePage::ANY, LinkCollection::UNSPECIFIED, Usage::ANY, caps, length, data).into()
}

/// `NTSTATUS HidP_GetSpecificValueCaps(HIDP_REPORT_TYPE ReportType, USAGE
/// UsagePage, USHORT LinkCollection, USAGE Usage, PHIDP_VALUE_CAPS
/// ValueCaps, PUSHORT ValueCapsLength, PHIDP_PREPARSED_DATA PreparsedData)`.
#[unsafe(no_mangle)]
pub extern "system" fn HidP_GetSpecificValueCaps(
    kind: u32,
    page: UsagePage,
    link: LinkCollection,
    usage: Usage,
    caps: GuestPtr<ValueCaps>,
    length: GuestPtr<u16>,
    data: GuestPtr<PreparsedData>,
) -> Status {
    specific_caps(kind, page, link, usage, caps, length, data).into()
}

/// `HIDP_LINK_COLLECTION_NODE`: `bits` holds `CollectionType` (bits 0 to 7) and
/// `IsAlias` (bit 8).
#[repr(C)]
#[derive(Clone, Copy)]
pub struct LinkNode {
    link_usage: u16,
    link_usage_page: u16,
    parent: u16,
    number_of_children: u16,
    next_sibling: u16,
    first_child: u16,
    bits: u32,
    /// The program's own; NULL here.
    user_context: Ptr,
}

const _: () = assert!(size_of::<LinkNode>() == 16 + size_of::<Ptr>());

/// `NTSTATUS HidP_GetLinkCollectionNodes(PHIDP_LINK_COLLECTION_NODE
/// LinkCollectionNodes, PULONG LinkCollectionNodesLength,
/// PHIDP_PREPARSED_DATA PreparsedData)`: all of them, or
/// `HIDP_STATUS_BUFFER_TOO_SMALL` with the number needed (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn HidP_GetLinkCollectionNodes(
    nodes: GuestPtr<LinkNode>,
    length: GuestPtr<u32>,
    data: GuestPtr<PreparsedData>,
) -> Status {
    let get = || {
        let p = PreparsedData::at(data)?;
        let room = length.read() as usize;
        length.write(p.node_count() as u32);
        if room < p.node_count() {
            return Err(Status::BUFFER_TOO_SMALL);
        }
        for (i, n) in p.nodes().enumerate() {
            nodes.add(i).write(LinkNode {
                link_usage: n.link_usage,
                link_usage_page: n.link_usage_page,
                parent: n.parent,
                number_of_children: n.number_of_children,
                next_sibling: n.next_sibling,
                first_child: n.first_child,
                bits: n.bits,
                user_context: 0,
            });
        }
        Ok(())
    };
    get().into()
}

/// `ULONG HidP_MaxUsageListLength(HIDP_REPORT_TYPE ReportType, USAGE
/// UsagePage, PHIDP_PREPARSED_DATA PreparsedData)`: 0 for bad data.
#[unsafe(no_mangle)]
pub extern "system" fn HidP_MaxUsageListLength(kind: u32, page: UsagePage, data: GuestPtr<PreparsedData>) -> u32 {
    let length = || Ok::<_, Status>(PreparsedData::at(data)?.max_usage_list_length(ReportType::given(kind)?, page));
    length().unwrap_or(0)
}

// ------------------------------------------------------------ reports

/// A program's `PCHAR Report` and `ULONG ReportLength`; none for NULL.
fn report<'a>(at: GuestPtr<u8>, length: u32) -> &'a [u8] {
    if at.is_null() { &[] } else { ptr::bytes(at.addr(), length as usize) }
}

/// The buttons on in a report, each given to `put` with its number while that
/// is under `*length`; more is `HIDP_STATUS_BUFFER_TOO_SMALL` with `*length`
/// the number needed (Learn).
fn get_usages(
    kind: u32,
    page: UsagePage,
    link: LinkCollection,
    length: GuestPtr<u32>,
    data: GuestPtr<PreparsedData>,
    report: &[u8],
    put: impl Fn(usize, UsagePage, Usage),
) -> Result<(), Status> {
    let p = PreparsedData::at(data)?;
    let kind = ReportType::given(kind)?;
    let room = length.read() as usize;
    let mut on = 0;
    p.usages(kind, page, link, report, |page, usage| {
        if on < room {
            put(on, page, usage);
        }
        on += 1;
    })?;
    length.write(on as u32);
    if on > room { Err(Status::BUFFER_TOO_SMALL) } else { Ok(()) }
}

/// `NTSTATUS HidP_GetUsages(HIDP_REPORT_TYPE ReportType, USAGE UsagePage,
/// USHORT LinkCollection, PUSAGE UsageList, PULONG UsageLength,
/// PHIDP_PREPARSED_DATA PreparsedData, PCHAR Report, ULONG ReportLength)`.
#[unsafe(no_mangle)]
pub extern "system" fn HidP_GetUsages(
    kind: u32,
    page: UsagePage,
    link: LinkCollection,
    list: GuestPtr<u16>,
    length: GuestPtr<u32>,
    data: GuestPtr<PreparsedData>,
    at: GuestPtr<u8>,
    report_length: u32,
) -> Status {
    let put = |i, _, usage: Usage| list.add(i).write(usage.0);
    get_usages(kind, page, link, length, data, report(at, report_length), put).into()
}

nt_types::abi_struct! {
    #[layout(size = 4, no_padding)]
    /// `USAGE_AND_PAGE` (`hidpi.h`).
    #[repr(C)]
    #[derive(Clone, Copy)]
    pub struct UsageAndPage {
        usage: u16 = 0,
        usage_page: u16 = 2,
    }
}

/// `NTSTATUS HidP_GetUsagesEx(HIDP_REPORT_TYPE ReportType, USHORT
/// LinkCollection, PUSAGE_AND_PAGE ButtonList, ULONG *UsageLength,
/// PHIDP_PREPARSED_DATA PreparsedData, PCHAR Report, ULONG ReportLength)`:
/// every page, as (usage, page) pairs.
#[unsafe(no_mangle)]
pub extern "system" fn HidP_GetUsagesEx(
    kind: u32,
    link: LinkCollection,
    list: GuestPtr<UsageAndPage>,
    length: GuestPtr<u32>,
    data: GuestPtr<PreparsedData>,
    at: GuestPtr<u8>,
    report_length: u32,
) -> Status {
    let put = |i, page: UsagePage, usage: Usage| {
        list.add(i).write(UsageAndPage { usage: usage.0, usage_page: page.0 });
    };
    get_usages(kind, UsagePage::ANY, link, length, data, report(at, report_length), put).into()
}

/// `NTSTATUS HidP_GetUsageValue(HIDP_REPORT_TYPE ReportType, USAGE
/// UsagePage, USHORT LinkCollection, USAGE Usage, PULONG UsageValue,
/// PHIDP_PREPARSED_DATA PreparsedData, PCHAR Report, ULONG ReportLength)`.
#[unsafe(no_mangle)]
pub extern "system" fn HidP_GetUsageValue(
    kind: u32,
    page: UsagePage,
    link: LinkCollection,
    usage: Usage,
    value: GuestPtr<u32>,
    data: GuestPtr<PreparsedData>,
    at: GuestPtr<u8>,
    report_length: u32,
) -> Status {
    let get = || {
        let p = PreparsedData::at(data)?;
        let kind = ReportType::given(kind)?;
        value.write(p.usage_value(kind, page, link, usage, report(at, report_length))?);
        Ok(())
    };
    get().into()
}

/// `NTSTATUS HidP_GetScaledUsageValue(HIDP_REPORT_TYPE ReportType, USAGE
/// UsagePage, USHORT LinkCollection, USAGE Usage, PLONG UsageValue,
/// PHIDP_PREPARSED_DATA PreparsedData, PCHAR Report, ULONG ReportLength)`.
#[unsafe(no_mangle)]
pub extern "system" fn HidP_GetScaledUsageValue(
    kind: u32,
    page: UsagePage,
    link: LinkCollection,
    usage: Usage,
    value: GuestPtr<i32>,
    data: GuestPtr<PreparsedData>,
    at: GuestPtr<u8>,
    report_length: u32,
) -> Status {
    let get = || {
        let p = PreparsedData::at(data)?;
        let kind = ReportType::given(kind)?;
        value.write(p.scaled_usage_value(kind, page, link, usage, report(at, report_length))?);
        Ok(())
    };
    get().into()
}
