//! What Windows does with each information class before it answers (D1645):
//! the buffer's alignment, the lengths a class takes, what `ReturnLength`
//! says for another one, whether the handle or the length comes first, the
//! right the handle needs, and what a normal user is refused.
//!
//! One row per class that exists; a class without a row is
//! `STATUS_INVALID_INFO_CLASS`. The rows are native run 52788880156
//! (`docs/m11-evidence/ntclasses/`): Windows 11 26100, the program's own
//! process and thread, the lines of the child without administrators group and
//! privileges. `tests/ntclasses.rs` reads that run and compares every row
//! with it.
//!
//! 32-bit programs get [`row`]'s x86 form: the classes in `ABSENT` lists do
//! not exist there, a row in an `X86` list replaces the x64 one, and the other
//! classes are the same. Such a row's 1-byte alignment is not an oversight:
//! the classes that WOW64 converts take any address.
//!
//! [`Then::Lacks`] marks a class that Windows answers and minwine does not:
//! once its checks pass, it is `STATUS_NOT_IMPLEMENTED` and a line in the log.
//! The rights and the statuses are observed; which class has which name is
//! phnt's.

use crate::NtStatus;
use crate::sync::{process as pr, thread as th};
use crate::syscall::Sysno;

/// The calls that take a class.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Call {
    /// `NtQuerySystemInformation`.
    System,
    /// `NtQuerySystemInformationEx`.
    SystemEx,
    /// `NtQueryInformationProcess`.
    Process,
    /// `NtQueryInformationThread`.
    Thread,
}

impl Call {
    /// The call `nr` is, and which of its arguments is the class.
    pub const fn of(nr: Sysno) -> Option<(Call, usize)> {
        Some(match nr {
            Sysno::NtQuerySystemInformation => (Call::System, 0),
            Sysno::NtQuerySystemInformationEx => (Call::SystemEx, 0),
            Sysno::NtQueryInformationProcess => (Call::Process, 1),
            Sysno::NtQueryInformationThread => (Call::Thread, 1),
            _ => return None,
        })
    }
}

/// The lengths a class takes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fit {
    Any,
    /// One of these.
    Exact(&'static [u32]),
    /// At least the last of these; a shorter buffer is told the first of
    /// them that it does not hold.
    Least(&'static [u32]),
    /// At most so many bytes, and that many are written.
    UpTo(u32),
    /// The multiples of `of` from `least` to `most`.
    Multiples {
        of: u32,
        least: u32,
        most: u32,
    },
    /// At least so many bytes for each processor.
    PerProcessor(u32),
    /// The class's own code decides: a list, or one record per processor.
    Own,
}

/// What `ReturnLength` receives with a length the class does not take.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Told {
    /// The length needed for the system classes, nothing for the others.
    Usual,
    Size(u32),
    /// The length given.
    Given,
    Nothing,
}

/// What is checked first, and of which object.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Order {
    /// The length, then the handle.
    Length,
    /// The handle, then the length.
    Handle,
    /// The handle is not looked at.
    NoHandle,
    /// The length, then the handle, which must be the pseudo handle of the
    /// caller.
    Own,
}

/// What comes after the checks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Then {
    /// minwine answers.
    Answers,
    /// Windows answers, minwine has no true value.
    Lacks,
    /// Windows refuses, with this in `ReturnLength`.
    Refuses(NtStatus, Option<u32>),
}

/// One class.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Row {
    /// The buffer's alignment, looked at with a length other than 0 and
    /// `loose`.
    pub align: u8,
    /// The one length for which any address will do; 0 for none.
    pub loose: u32,
    pub fit: Fit,
    /// The status of a length that does not fit.
    pub short: NtStatus,
    pub told: Told,
    pub order: Order,
    /// The access right the handle needs.
    pub rights: u32,
    /// The lengths of `NtQuerySystemInformationEx`'s input, and the status
    /// of another one.
    pub input: (u32, u32),
    pub bad_input: NtStatus,
    pub then: Then,
}

/// A length refused: the status, and the `ReturnLength` if it is written.
pub type Refusal = (NtStatus, Option<u32>);

impl Row {
    const fn of(fit: Fit, then: Then) -> Row {
        Row {
            align: 4,
            loose: 0,
            fit,
            short: NtStatus::INFO_LENGTH_MISMATCH,
            told: Told::Usual,
            order: Order::Length,
            rights: 0,
            input: (2, u32::MAX),
            bad_input: NtStatus::INVALID_PARAMETER,
            then,
        }
    }

    const fn align(self, align: u8) -> Row {
        Row { align, ..self }
    }

    const fn loose(self, loose: u32) -> Row {
        Row { loose, ..self }
    }

    const fn short(self, short: NtStatus) -> Row {
        Row { short, ..self }
    }

    const fn told(self, n: u32) -> Row {
        Row { told: Told::Size(n), ..self }
    }

    const fn tell(self, told: Told) -> Row {
        Row { told, ..self }
    }

    const fn order(self, order: Order) -> Row {
        Row { order, ..self }
    }

    const fn rights(self, rights: u32) -> Row {
        Row { rights, ..self }
    }

    const fn input(self, least: u32, most: u32) -> Row {
        Row { input: (least, most), ..self }
    }

    const fn bad_input(self, bad_input: NtStatus) -> Row {
        Row { bad_input, ..self }
    }

    const fn lacks(self) -> Row {
        Row { then: Then::Lacks, ..self }
    }

    /// Refused after the length, `ReturnLength` unwritten.
    const fn refused(self, status: NtStatus) -> Row {
        Row { then: Then::Refuses(status, None), ..self }
    }

    /// Refused after the length, with `n` in `ReturnLength`.
    const fn refused_with(self, status: NtStatus, n: u32) -> Row {
        Row { then: Then::Refuses(status, Some(n)), ..self }
    }

    /// The buffer's address and length, on a machine with `processors`
    /// logical processors.
    pub fn check(&self, call: Call, buffer: u64, length: u32, processors: u32) -> Result<(), Refusal> {
        self.check_align(buffer, length)?;
        self.check_length(call, length, processors)
    }

    /// The buffer's address, which every class looks at first.
    pub fn check_align(&self, buffer: u64, length: u32) -> Result<(), Refusal> {
        match length != 0 && length != self.loose && !buffer.is_multiple_of(u64::from(self.align)) {
            true => Err((NtStatus::DATATYPE_MISALIGNMENT, None)),
            false => Ok(()),
        }
    }

    /// The length alone.
    pub fn check_length(&self, call: Call, length: u32, processors: u32) -> Result<(), Refusal> {
        // The length needed, where the length is not one the class takes.
        let needed = match self.fit {
            Fit::Any | Fit::Own => return Ok(()),
            Fit::Exact(sizes) if sizes.contains(&length) => return Ok(()),
            Fit::Exact(sizes) => sizes.first().copied(),
            Fit::Least(sizes) => match sizes.iter().find(|&&n| length < n) {
                None => return Ok(()),
                short => short.copied(),
            },
            Fit::UpTo(most) if length <= most => return Ok(()),
            Fit::UpTo(most) => Some(most),
            Fit::Multiples { of, least, most } if length.is_multiple_of(of) && (least..=most).contains(&length) => {
                return Ok(());
            }
            Fit::Multiples { least, .. } => Some(least),
            Fit::PerProcessor(each) if length >= each.saturating_mul(processors) => return Ok(()),
            Fit::PerProcessor(each) => Some(each.saturating_mul(processors)),
        };
        let told = match self.told {
            Told::Usual if matches!(call, Call::System | Call::SystemEx) => needed,
            Told::Usual | Told::Nothing => None,
            Told::Size(n) => Some(n),
            Told::Given => Some(length),
        };
        Err((self.short, told))
    }
}

/// The checks before anything else for a class that does not exist: the
/// alignment too, except for the `Ex` call and WOW64.
pub fn unknown(call: Call, wow64: bool, buffer: u64, length: u32) -> NtStatus {
    let looks = !wow64 && call != Call::SystemEx;
    if looks && length != 0 && !buffer.is_multiple_of(4) {
        NtStatus::DATATYPE_MISALIGNMENT
    } else {
        NtStatus::INVALID_INFO_CLASS
    }
}

/// Classes with their rows, in order.
type Rows = &'static [(u32, Row)];

/// The row of `class`; `None` if Windows has no such class.
pub fn row(call: Call, class: u32, wow64: bool) -> Option<Row> {
    let of = |rows: &[(u32, Row)]| rows.binary_search_by_key(&class, |r| r.0).ok().map(|i| rows[i].1);
    let (x64, x86, absent): (Rows, Rows, &[(u32, u32)]) = match call {
        Call::System => (SYSTEM, SYSTEM_X86, SYSTEM_ABSENT),
        Call::SystemEx => (SYSTEM_EX, SYSTEM_EX_X86, SYSTEM_EX_ABSENT),
        Call::Process => (PROCESS, PROCESS_X86, PROCESS_ABSENT),
        Call::Thread => (THREAD, THREAD_X86, THREAD_ABSENT),
    };
    if !wow64 {
        return of(x64);
    }
    if absent.iter().any(|&(from, to)| (from..=to).contains(&class)) {
        return None;
    }
    of(x86).or_else(|| of(x64))
}

/// Whether `class` is one that Windows answers and minwine does not.
pub fn lacks(call: Call, class: u32, wow64: bool) -> bool {
    row(call, class, wow64).is_some_and(|r| r.then == Then::Lacks)
}

/// The classes of [`lacks`], in order.
pub fn all_lacking(call: Call, wow64: bool) -> impl Iterator<Item = u32> {
    (0..256).filter(move |&c| lacks(call, c, wow64))
}

const fn any() -> Row {
    Row::of(Fit::Any, Then::Answers)
}

const fn exact(sizes: &'static [u32]) -> Row {
    Row::of(Fit::Exact(sizes), Then::Answers)
}

const fn least(sizes: &'static [u32]) -> Row {
    Row::of(Fit::Least(sizes), Then::Answers)
}

const fn multiples(of: u32, least: u32, most: u32) -> Row {
    Row::of(Fit::Multiples { of, least, most }, Then::Answers)
}

const fn per_processor(size: u32) -> Row {
    Row::of(Fit::PerProcessor(size), Then::Answers)
}

/// A list, or records whose number is the class's own.
const fn own() -> Row {
    Row::of(Fit::Own, Then::Answers)
}

/// Refused whatever the length is.
const fn never(status: NtStatus) -> Row {
    any().refused(status)
}

/// [`never`], with 0 in `ReturnLength`.
const fn never_0(status: NtStatus) -> Row {
    any().refused_with(status, 0)
}

const NOT_IMPLEMENTED: NtStatus = NtStatus::NOT_IMPLEMENTED;
const NOT_SUPPORTED: NtStatus = NtStatus::NOT_SUPPORTED;
const DENIED: NtStatus = NtStatus::ACCESS_DENIED;
const NO_PRIVILEGE: NtStatus = NtStatus::PRIVILEGE_NOT_HELD;
const BAD_PARAMETER: NtStatus = NtStatus::INVALID_PARAMETER;
const BAD_CLASS: NtStatus = NtStatus::INVALID_INFO_CLASS;
const TOO_SMALL: NtStatus = NtStatus::BUFFER_TOO_SMALL;
/// What class 113, classes 143, 171 and 186, and class 179 are refused with,
/// as the run shows it; which component's statuses they are is not looked up.
const REFUSED_113: NtStatus = NtStatus(0xC000_01A9);
const REFUSED_143: NtStatus = NtStatus(0x8043_0006);
const REFUSED_179: NtStatus = NtStatus(0xC0EB_0006);

/// `NtQuerySystemInformation`.
static SYSTEM: &[(u32, Row)] = &[
    (0, exact(&[64])),
    (1, least(&[12])),
    (2, least(&[312]).told(376).lacks()),
    (3, Row::of(Fit::UpTo(48), Then::Answers)),
    (4, never(NOT_IMPLEMENTED)),
    (5, own()),
    (6, never(NOT_SUPPORTED)),
    (7, exact(&[24]).lacks()),
    (8, own()),
    (9, exact(&[4])),
    (10, never(NOT_IMPLEMENTED)),
    (11, own().lacks()),
    (12, own().align(8).lacks()),
    (13, never_0(NOT_IMPLEMENTED)),
    (14, never_0(NOT_IMPLEMENTED)),
    (15, never_0(NOT_IMPLEMENTED)),
    (16, own().align(8).lacks()),
    (17, least(&[64]).refused_with(NtStatus::UNSUCCESSFUL, 0)),
    (18, least(&[32, 72]).lacks()),
    (19, never_0(NOT_IMPLEMENTED)),
    (21, least(&[64]).lacks()),
    (22, own().lacks()),
    (23, per_processor(24).lacks()),
    (24, exact(&[20]).lacks()),
    (25, never(NOT_IMPLEMENTED)),
    (28, exact(&[12, 24])),
    (29, never(NOT_IMPLEMENTED)),
    (31, exact(&[8]).lacks()),
    (33, least(&[16]).lacks()),
    (35, least(&[2]).align(1)),
    (36, least(&[48]).lacks()),
    (37, least(&[16])),
    (42, per_processor(48).lacks()),
    (43, least(&[24]).lacks()),
    (44, least(&[172])),
    (45, any().lacks()),
    (50, exact(&[8])),
    (51, least(&[144])),
    (53, least(&[16]).lacks()),
    (55, least(&[4])),
    (56, never_0(DENIED)),
    (57, own().lacks()),
    (58, least(&[4])),
    (59, exact(&[4]).lacks()),
    (60, least(&[4])),
    (61, per_processor(80).lacks()),
    (62, exact(&[64]).lacks()),
    (63, least(&[12])),
    (64, own().align(8).lacks()),
    (65, least(&[4]).lacks()),
    (66, own().lacks()),
    (69, never_0(NOT_SUPPORTED)),
    (70, exact(&[4]).lacks()),
    (72, never(BAD_PARAMETER)),
    (73, own()),
    (76, least(&[16])),
    (77, own().lacks()),
    (79, exact(&[32]).told(0).refused_with(BAD_PARAMETER, 0)),
    (80, least(&[176]).lacks()),
    (81, least(&[64]).lacks()),
    (83, own()),
    (86, least(&[40]).align(8).lacks()),
    (87, exact(&[8]).lacks()),
    (88, exact(&[24]).refused(NtStatus::INVALID_CID)),
    (90, least(&[20]).told(32).lacks()),
    (91, exact(&[16]).short(NtStatus::INVALID_PARAMETER_2).told(0).lacks()),
    (92, exact(&[40]).lacks()),
    (95, never(NOT_SUPPORTED)),
    (96, never(NOT_IMPLEMENTED)),
    (98, least(&[64]).align(8).short(TOO_SMALL).lacks()),
    (99, least(&[60]).align(8).short(TOO_SMALL).lacks()),
    (100, own().lacks()),
    (101, least(&[8]).lacks()),
    (102, least(&[432])),
    (103, exact(&[8]).lacks()),
    (105, least(&[49])),
    (106, never_0(BAD_CLASS)),
    (107, never(BAD_CLASS).align(1)),
    (108, own()),
    (109, least(&[24]).short(NtStatus::INVALID_BUFFER_SIZE).told(0).refused_with(NtStatus::REVISION_MISMATCH, 0)),
    (112, least(&[16]).short(TOO_SMALL).lacks()),
    (113, never_0(REFUSED_113)),
    (114, exact(&[64])),
    (115, least(&[8]).lacks()),
    (116, least(&[40]).short(TOO_SMALL).lacks()),
    (117, exact(&[1096]).refused(DENIED)),
    (118, least(&[272])),
    (119, least(&[64]).lacks()),
    (120, least(&[64]).lacks()),
    (121, never(BAD_CLASS).align(1)),
    (122, exact(&[8]).refused_with(NOT_SUPPORTED, 8)),
    (123, exact(&[32])),
    (124, least(&[4]).told(12).refused_with(NOT_SUPPORTED, 12)),
    (126, exact(&[32]).lacks()),
    (128, any()),
    (133, never(NO_PRIVILEGE)),
    (134, exact(&[32]).refused_with(TOO_SMALL, 32)),
    (135, least(&[8]).lacks()),
    (136, exact(&[48]).refused(BAD_PARAMETER)),
    (137, exact(&[48]).refused(BAD_PARAMETER)),
    (138, least(&[176]).short(TOO_SMALL).lacks()),
    (139, least(&[40]).short(TOO_SMALL).lacks()),
    (140, own().lacks()),
    (141, own().lacks()),
    (143, never_0(REFUSED_143)),
    (144, least(&[40, 80]).lacks()),
    (145, least(&[2]).align(1).lacks()),
    (147, exact(&[1]).align(1).lacks()),
    (148, never_0(DENIED)),
    (149, least(&[3]).align(1)),
    (150, never(NO_PRIVILEGE)),
    (151, least(&[4]).lacks()),
    (153, least(&[12]).told(32).lacks()),
    (154, least(&[32]).lacks()),
    (156, exact(&[128]).lacks()),
    (157, least(&[24]).lacks()),
    (158, least(&[1]).align(1).lacks()),
    (159, exact(&[112]).short(NtStatus::INVALID_PARAMETER_2).told(0).lacks()),
    (160, never(BAD_PARAMETER)),
    (162, never_0(DENIED)),
    (163, least(&[1]).align(1)),
    (164, exact(&[32]).lacks()),
    (165, exact(&[16]).lacks()),
    (166, least(&[8]).lacks()),
    (167, never_0(DENIED)),
    (169, least(&[3]).align(1).short(NtStatus::INVALID_PARAMETER_2).told(0).lacks()),
    (171, never_0(REFUSED_143)),
    (172, own().lacks()),
    (173, never(DENIED)),
    (174, least(&[8]).short(TOO_SMALL).told(0).lacks()),
    (175, never(BAD_PARAMETER)),
    (178, never(BAD_PARAMETER)),
    (179, never_0(REFUSED_179)),
    (180, never(BAD_CLASS).align(1)),
    (181, never(BAD_PARAMETER)),
    (182, exact(&[56])),
    (183, exact(&[16]).tell(Told::Nothing).refused_with(NtStatus::INVALID_HANDLE, 0)),
    (184, exact(&[24])),
    (185, never_0(BAD_PARAMETER)),
    (186, exact(&[0]).refused(REFUSED_143)),
    (188, exact(&[8]).tell(Told::Nothing).lacks()),
    (189, own().lacks()),
    (190, least(&[36]).told(0).lacks()),
    (192, least(&[32]).lacks()),
    (193, least(&[8]).short(TOO_SMALL).lacks()),
    (194, never_0(NO_PRIVILEGE)),
    (195, least(&[8]).lacks()),
    (196, least(&[4]).lacks()),
    (197, least(&[8]).lacks()),
    (198, never(NOT_SUPPORTED)),
    (199, least(&[24]).lacks()),
    (200, least(&[64]).align(8).short(TOO_SMALL).lacks()),
    (201, least(&[4]).told(8).lacks()),
    (202, exact(&[1]).align(1).lacks()),
    (206, exact(&[8]).lacks()),
    (207, exact(&[4])),
    (208, exact(&[4]).told(0).lacks()),
    (209, never_0(DENIED)),
    (210, never(BAD_CLASS).align(1)),
    (211, never(BAD_CLASS).align(1)),
    (213, least(&[4]).told(8).lacks()),
    (214, never(NO_PRIVILEGE)),
    (215, never_0(NO_PRIVILEGE)),
    (216, exact(&[32]).refused_with(NtStatus::UNSUCCESSFUL, 32)),
    (221, exact(&[4]).lacks()),
    (222, never(BAD_CLASS).align(1)),
    (227, exact(&[1]).align(1).lacks()),
    (228, exact(&[20]).tell(Told::Given).lacks()),
    (229, exact(&[32]).tell(Told::Given).lacks()),
    (230, never(BAD_PARAMETER)),
    (231, never(BAD_CLASS).align(1)),
    (232, never_0(NOT_SUPPORTED)),
    (234, own().lacks()),
    (235, never_0(DENIED)),
    (236, never_0(NOT_SUPPORTED)),
    (237, never_0(NOT_SUPPORTED)),
    (238, never(BAD_CLASS).align(1)),
    (239, never(BAD_CLASS).align(1)),
    (240, never(BAD_CLASS).align(1)),
    (241, own().lacks()),
    (243, least(&[16]).lacks()),
    (244, any()),
    (247, never_0(NO_PRIVILEGE)),
    (250, multiples(8, 16, u32::MAX).lacks()),
    (252, own().lacks()),
    (253, least(&[12])),
    (254, never(BAD_CLASS).align(1)),
];

/// What is different for 32-bit code.
static SYSTEM_X86: &[(u32, Row)] = &[
    (0, exact(&[44]).align(1)),
    (2, least(&[312]).told(376).align(1).lacks()),
    (4, never(NOT_IMPLEMENTED).align(1)),
    (5, own().align(1)),
    (8, own().align(1)),
    (11, own().align(1).lacks()),
    (12, own().align(1).lacks()),
    (13, never(NOT_IMPLEMENTED).align(1)),
    (16, own().align(1).lacks()),
    (17, least(&[56]).align(1).refused_with(NtStatus::UNSUCCESSFUL, 0)),
    (18, own().align(1).lacks()),
    (21, least(&[36]).align(1).lacks()),
    (22, own().align(1).lacks()),
    (37, least(&[12]).align(1)),
    (42, per_processor(48).align(1).lacks()),
    (43, least(&[12]).align(1).lacks()),
    (50, exact(&[4]).align(1).tell(Told::Nothing).lacks()),
    (51, least(&[120]).align(1).tell(Told::Nothing)),
    (53, least(&[12]).align(1).lacks()),
    (55, least(&[4]).tell(Told::Nothing)),
    (57, own().align(1).lacks()),
    (61, per_processor(80).align(1).lacks()),
    (62, exact(&[44]).align(1)),
    (64, own().align(1).lacks()),
    (66, own().align(1).lacks()),
    (67, least(&[12]).align(1).tell(Told::Nothing).refused_with(BAD_CLASS, 0)),
    (68, least(&[20]).align(1).refused_with(BAD_CLASS, 0)),
    // Its alignment is looked at, unlike the other classes' that do not exist.
    (75, never(BAD_CLASS)),
    (77, own().align(1).lacks()),
    (79, never(BAD_PARAMETER).align(1)),
    (80, least(&[88]).align(1).lacks()),
    (81, least(&[36]).align(1).lacks()),
    (84, least(&[2068]).align(1).refused_with(BAD_CLASS, 2068)),
    (86, least(&[20]).align(1).lacks()),
    (88, never(NtStatus::INVALID_CID).align(1)),
    (90, least(&[20, 32]).align(1).lacks()),
    (92, exact(&[36]).align(1).lacks()),
    (95, least(&[28]).align(1).short(BAD_PARAMETER).tell(Told::Nothing).refused(NOT_SUPPORTED)),
    (98, least(&[56]).align(1).short(TOO_SMALL).lacks()),
    (99, least(&[52]).align(1).short(TOO_SMALL).lacks()),
    (119, least(&[36]).align(1).lacks()),
    (120, least(&[36]).align(1).lacks()),
    (123, exact(&[16]).align(1)),
    (134, any().align(1).refused_with(TOO_SMALL, 32)),
    (141, own().align(1).lacks()),
    (154, least(&[32]).align(1).lacks()),
    (157, least(&[12]).align(1).lacks()),
    (164, exact(&[32]).align(1).lacks()),
    (188, exact(&[4]).align(1).tell(Told::Nothing).lacks()),
    (192, least(&[32]).align(1).lacks()),
    (197, least(&[4]).align(1).lacks()),
    (252, own().align(1).lacks()),
    (253, least(&[12]).align(1)),
];

/// The classes 32-bit code does not have, first and last of each run.
static SYSTEM_ABSENT: &[(u32, u32)] = &[
    (56, 56),
    (69, 69),
    (73, 73),
    (104, 104),
    (106, 107),
    (109, 112),
    (114, 114),
    (116, 118),
    (121, 121),
    (125, 133),
    (135, 137),
    (140, 140),
    (142, 144),
    (146, 153),
    (155, 156),
    (158, 163),
    (165, 165),
    (167, 171),
    (173, 173),
    (175, 181),
    (183, 183),
    (186, 187),
    (190, 191),
    (193, 195),
    (199, 200),
    (202, 205),
    (209, 220),
    (222, 227),
    (230, 240),
    (242, 251),
    (254, u32::MAX),
];

/// `NtQuerySystemInformationEx`. An input of length 0 is refused before the
/// class is looked at (x64).
static SYSTEM_EX: &[(u32, Row)] = &[
    (8, own()),
    (23, per_processor(24).lacks()),
    (42, per_processor(48).lacks()),
    (61, per_processor(80).lacks()),
    (72, never(BAD_PARAMETER)),
    (73, own()),
    (83, own()),
    (100, own().lacks()),
    (107, own().input(4, u32::MAX)),
    (108, own()),
    (121, least(&[4]).lacks()),
    (141, own().lacks()),
    (160, own().lacks()),
    (165, exact(&[16]).input(8, 8).lacks()),
    (175, own().input(8, 8)),
    (178, never(NO_PRIVILEGE).input(8, 8)),
    (180, never_0(DENIED).input(1, u32::MAX)),
    (181, least(&[12]).short(TOO_SMALL).input(8, 8)),
    (194, never_0(NO_PRIVILEGE).input(1, u32::MAX)),
    (209, never_0(DENIED).input(1, u32::MAX)),
    // The input's own content is at fault: zeros, in the run.
    (210, never_0(NtStatus::INFO_LENGTH_MISMATCH).input(1, u32::MAX)),
    (211, never_0(NtStatus::INFO_LENGTH_MISMATCH).input(1, u32::MAX)),
    (222, own().input(4, 4).lacks().bad_input(NtStatus::INFO_LENGTH_MISMATCH)),
    (223, never_0(NO_PRIVILEGE).input(1, u32::MAX)),
    (230, least(&[12]).short(TOO_SMALL).input(8, 8)),
    (231, least(&[48]).input(8, u32::MAX).lacks()),
    (232, never_0(NOT_SUPPORTED).input(1, u32::MAX)),
    (238, never_0(DENIED).input(1, u32::MAX)),
    (239, never_0(BAD_PARAMETER).input(1, u32::MAX)),
    (240, never_0(BAD_PARAMETER).input(1, u32::MAX)),
    (254, never_0(NtStatus::INFO_LENGTH_MISMATCH).input(1, u32::MAX)),
];

static SYSTEM_EX_X86: &[(u32, Row)] = &[
    (8, own().align(1)),
    (42, per_processor(48).align(1).lacks()),
    (61, per_processor(80).align(1).lacks()),
    (73, own().align(1)),
    (107, own().align(1).input(4, u32::MAX)),
    (141, own().align(1).lacks()),
    (164, never_0(BAD_CLASS).align(1).input(0, u32::MAX)),
    (175, own().input(1, u32::MAX)),
    (181, least(&[12]).short(TOO_SMALL).input(1, u32::MAX)),
    (210, never_0(NtStatus::INFO_LENGTH_MISMATCH).align(1).input(1, u32::MAX)),
    (211, never_0(NtStatus::INFO_LENGTH_MISMATCH).align(1).input(1, u32::MAX)),
    (230, least(&[12]).short(TOO_SMALL).input(1, u32::MAX)),
    (231, least(&[44]).align(1).input(8, u32::MAX).lacks()),
];

static SYSTEM_EX_ABSENT: &[(u32, u32)] =
    &[(72, 72), (121, 121), (160, 160), (165, 165), (178, 180), (194, 194), (209, 209), (222, 223), (232, 240)];

/// The limited query right, which most classes ask for, the full one, and all
/// of them for the classes the full one is too little for (inferred: the run
/// shows that it is).
const LIMITED: u32 = pr::QUERY_LIMITED_INFORMATION;
const FULL: u32 = pr::QUERY_INFORMATION;
const MORE: u32 = pr::ALL_ACCESS & 0xFFFF;

const fn pexact(sizes: &'static [u32], rights: u32) -> Row {
    exact(sizes).rights(rights)
}

/// `NtQueryInformationProcess`.
static PROCESS: &[(u32, Row)] = &[
    (0, pexact(&[48, 64], LIMITED)),
    (1, pexact(&[48, 88], LIMITED)),
    (2, pexact(&[48], LIMITED)),
    (3, pexact(&[88, 96, 112], LIMITED).lacks()),
    (4, pexact(&[32], LIMITED)),
    (7, pexact(&[8], FULL)),
    (10, never(NOT_IMPLEMENTED).order(Order::Handle).rights(MORE)),
    (12, pexact(&[4], LIMITED).lacks()),
    (14, pexact(&[72], LIMITED).lacks()),
    (15, never(NtStatus::UNSUCCESSFUL).order(Order::Handle).rights(FULL)),
    (18, pexact(&[2], LIMITED).align(1).lacks()),
    (19, pexact(&[4], FULL)),
    (20, pexact(&[4, 8], LIMITED)),
    (21, pexact(&[8, 16], LIMITED)),
    (22, pexact(&[4], LIMITED)),
    (23, pexact(&[36, 48], FULL).lacks()),
    (24, pexact(&[4], LIMITED)),
    (26, pexact(&[8], LIMITED)),
    (27, own().order(Order::Handle).rights(LIMITED)),
    (28, exact(&[4]).order(Order::NoHandle)),
    (29, pexact(&[4], LIMITED)),
    (30, pexact(&[8], FULL)),
    (31, pexact(&[4], FULL)),
    (32, least(&[16]).order(Order::NoHandle).refused(BAD_PARAMETER)),
    (33, pexact(&[4], LIMITED)),
    (34, pexact(&[4], FULL).lacks()),
    (36, pexact(&[4], pr::VM_WRITE)),
    (37, pexact(&[64], LIMITED)),
    (38, pexact(&[16], LIMITED)),
    (39, pexact(&[4], LIMITED)),
    (42, multiples(32, 0, u32::MAX).refused(NtStatus::UNSUCCESSFUL).rights(FULL)),
    (43, own().order(Order::Handle).rights(LIMITED)),
    (44, pexact(&[8], FULL).refused(NtStatus::INVALID_HANDLE)),
    (45, pexact(&[4], LIMITED)),
    (46, pexact(&[4], LIMITED)),
    (47, own().align(2).order(Order::Handle).rights(LIMITED)),
    (49, pexact(&[8], LIMITED).lacks()),
    (50, own().order(Order::Handle).rights(LIMITED).lacks()),
    (51, own().rights(FULL).lacks()),
    (52, pexact(&[8], LIMITED).lacks()),
    (54, pexact(&[4], FULL).lacks()),
    (55, pexact(&[8], FULL).lacks()),
    (58, least(&[4]).rights(MORE).lacks()),
    (59, pexact(&[4], FULL).lacks()),
    (60, own().order(Order::Handle).rights(LIMITED)),
    (61, least(&[1]).align(1).order(Order::Handle).rights(LIMITED)),
    (64, own().order(Order::Handle).rights(LIMITED).lacks()),
    (65, exact(&[32]).align(8).order(Order::NoHandle).refused(NtStatus::REVISION_MISMATCH)),
    (66, multiples(8, 0, 256).order(Order::Handle).rights(LIMITED)),
    (67, multiples(8, 0, 256).order(Order::Handle).rights(LIMITED)),
    (69, pexact(&[40], LIMITED).lacks()),
    (70, pexact(&[1], LIMITED).align(1)),
    (71, pexact(&[4], LIMITED)),
    (72, never(NtStatus::OBJECT_TYPE_MISMATCH).order(Order::Handle).rights(LIMITED)),
    (73, pexact(&[3], FULL)),
    (74, pexact(&[1], LIMITED).align(1)),
    (75, pexact(&[4], LIMITED)),
    (76, any().order(Order::Handle).rights(LIMITED).lacks()),
    (77, pexact(&[12], LIMITED)),
    (79, pexact(&[8], FULL).lacks()),
    (81, never(DENIED).order(Order::NoHandle)),
    (82, least(&[8]).rights(LIMITED).lacks()),
    (84, exact(&[4]).order(Order::NoHandle).refused(DENIED)),
    (85, never(DENIED).order(Order::Handle).rights(LIMITED)),
    (87, least(&[1]).align(1).rights(LIMITED).lacks()),
    (88, any().order(Order::Handle).rights(LIMITED).lacks()),
    (89, pexact(&[8], MORE).lacks()),
    (92, pexact(&[8], LIMITED).align(8).lacks()),
    (94, pexact(&[8], LIMITED).align(8).lacks()),
    (96, least(&[4]).rights(LIMITED).lacks()),
    (97, exact(&[8]).told(8).order(Order::Own).lacks()),
    (106, exact(&[4]).order(Order::NoHandle).lacks()),
    (109, pexact(&[4], LIMITED).lacks()),
    (110, pexact(&[4], LIMITED)),
    (111, pexact(&[4], LIMITED)),
    (114, pexact(&[16], LIMITED).lacks()),
    (115, exact(&[16]).align(8).order(Order::Own).lacks()),
    (117, pexact(&[32], LIMITED).align(8).lacks()),
];

static PROCESS_X86: &[(u32, Row)] = &[
    (0, pexact(&[24, 32], LIMITED).align(1)),
    (1, pexact(&[32, 56], LIMITED).align(1)),
    (3, pexact(&[44, 48, 64], LIMITED).align(1).lacks()),
    (4, pexact(&[32], LIMITED).align(1).told(0)),
    (7, pexact(&[4], FULL).align(1)),
    (14, pexact(&[36], LIMITED).align(1).lacks()),
    (15, never(NtStatus::UNSUCCESSFUL).align(1).order(Order::Handle).rights(FULL)),
    (23, pexact(&[36, 48], FULL).align(1).told(0).lacks()),
    (26, pexact(&[4], LIMITED).align(1)),
    (27, own().align(1).order(Order::Handle).rights(LIMITED)),
    (30, pexact(&[4], FULL).align(1)),
    (37, pexact(&[48], LIMITED).align(1)),
    (38, pexact(&[16], LIMITED).align(1).told(0)),
    (42, never(NtStatus::UNSUCCESSFUL).align(1).rights(FULL)),
    (43, own().align(1).order(Order::Handle).rights(LIMITED)),
    (44, pexact(&[4], FULL).align(1).refused(NtStatus::INVALID_HANDLE)),
    (51, own().align(1).rights(FULL).lacks()),
    (60, own().align(1).order(Order::Handle).rights(LIMITED)),
    (69, pexact(&[40], LIMITED).align(1).told(0).lacks()),
    (89, pexact(&[4], MORE).align(1).lacks()),
    (94, pexact(&[8], LIMITED).align(1).told(0).lacks()),
    (117, pexact(&[24], LIMITED).align(1).lacks()),
];

static PROCESS_ABSENT: &[(u32, u32)] = &[
    (21, 21),
    (49, 49),
    (55, 55),
    (65, 65),
    (68, 68),
    (72, 76),
    (79, 81),
    (84, 84),
    (86, 87),
    (91, 93),
    (95, 96),
    (98, 109),
    (112, 116),
];

const TLIMITED: u32 = th::QUERY_LIMITED_INFORMATION;
const TFULL: u32 = th::QUERY_INFORMATION;

/// `NtQueryInformationThread`.
static THREAD: &[(u32, Row)] = &[
    (0, pexact(&[48], TLIMITED)),
    (1, pexact(&[32], TLIMITED)),
    (6, never(NOT_IMPLEMENTED).order(Order::Handle).rights(TFULL)),
    (9, pexact(&[8], TFULL)),
    (11, pexact(&[8], TFULL)),
    (12, exact(&[4]).order(Order::NoHandle)),
    (14, pexact(&[4], TLIMITED)),
    (16, pexact(&[4], TFULL)),
    (17, pexact(&[1], TFULL).loose(1)),
    (18, pexact(&[4], TFULL)),
    (20, pexact(&[4], TLIMITED)),
    (21, pexact(&[16, 24], th::GET_CONTEXT).order(Order::Handle).refused(BAD_PARAMETER)),
    (22, pexact(&[4], TLIMITED)),
    (23, pexact(&[16], TLIMITED)),
    (24, pexact(&[4], TLIMITED)),
    (25, pexact(&[4], TLIMITED)),
    (26, exact(&[16]).order(Order::NoHandle).refused(BAD_PARAMETER)),
    (29, pexact(&[716], th::GET_CONTEXT).order(Order::Handle).refused(BAD_PARAMETER)),
    (30, pexact(&[16], TLIMITED)),
    (32, pexact(&[1], TFULL).loose(1)),
    (33, pexact(&[4], TLIMITED)),
    (34, least(&[1]).loose(1).rights(TFULL)),
    (35, pexact(&[4], TLIMITED)),
    (36, pexact(&[4], TLIMITED).lacks()),
    (37, exact(&[16]).order(Order::Own).lacks()),
    (38, own().align(8).order(Order::Handle).rights(TLIMITED)),
    (39, multiples(8, 0, 256).order(Order::Handle).rights(TLIMITED)),
    (40, pexact(&[80], TLIMITED)),
    (41, pexact(&[16], TLIMITED)),
    (42, pexact(&[4], TLIMITED)),
    (43, pexact(&[4], TLIMITED)),
    (44, exact(&[16]).order(Order::Own).lacks()),
    (45, pexact(&[4], TLIMITED)),
    (49, least(&[4]).told(12).rights(TLIMITED).lacks()),
    (54, pexact(&[4], TLIMITED)),
    (55, pexact(&[4], TLIMITED)),
    (57, pexact(&[8], TFULL).lacks()),
    (58, exact(&[16]).order(Order::NoHandle).refused(BAD_PARAMETER)),
    (59, pexact(&[8], TLIMITED).lacks()),
];

static THREAD_X86: &[(u32, Row)] = &[
    (0, pexact(&[28], TLIMITED).align(1).told(28)),
    (1, pexact(&[32], TLIMITED).align(1).told(0)),
    (6, pexact(&[12], TLIMITED).align(1).lacks()),
    (9, pexact(&[4], TFULL).align(1)),
    (11, pexact(&[8], TFULL).loose(8)),
    (21, pexact(&[8, 16], th::GET_CONTEXT).align(1).refused(BAD_PARAMETER)),
    (23, pexact(&[16], TLIMITED).align(1).told(0)),
    (26, never(BAD_PARAMETER).align(1).order(Order::NoHandle)),
    (27, never(BAD_CLASS).order(Order::NoHandle)),
    (28, never(BAD_CLASS).order(Order::NoHandle)),
    (30, pexact(&[12], TLIMITED).align(1)),
    (38, own().align(1).order(Order::Handle).rights(TLIMITED)),
    (40, pexact(&[64], TLIMITED).align(1).told(64)),
    (57, pexact(&[4], TFULL).align(1).lacks()),
];

static THREAD_ABSENT: &[(u32, u32)] = &[(29, 29), (36, 36), (41, 41), (43, 43), (45, 53), (56, 56), (58, 58)];
