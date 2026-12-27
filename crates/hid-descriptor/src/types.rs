//! What a program gives the report functions and what they answer (`hidpi.h`),
//! each a type of its own (D1361): three of the arguments are `USHORT`s side
//! by side.

/// `HIDP_REPORT_TYPE`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum ReportType {
    Input = 0,
    Output = 1,
    Feature = 2,
}

impl ReportType {
    /// The one a program gives.
    pub fn given(kind: u32) -> Result<ReportType, Status> {
        [ReportType::Input, ReportType::Output, ReportType::Feature]
            .into_iter()
            .find(|t| *t as u32 == kind)
            .ok_or(Status::INVALID_REPORT_TYPE)
    }
}

/// A usage page. In a search 0 is any page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(transparent)]
pub struct UsagePage(pub u16);

impl UsagePage {
    pub const ANY: UsagePage = UsagePage(0);

    /// Does a search for it find `page`?
    pub fn finds(self, page: UsagePage) -> bool {
        self == UsagePage::ANY || self == page
    }
}

/// A usage of some page. In a search of caps 0 is any usage.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(transparent)]
pub struct Usage(pub u16);

impl Usage {
    pub const ANY: Usage = Usage(0);
}

/// Which link collection a search is for: a node's number, or one of the two
/// constants.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(transparent)]
pub struct LinkCollection(pub u16);

impl LinkCollection {
    /// `HIDP_LINK_COLLECTION_UNSPECIFIED`: any of them.
    pub const UNSPECIFIED: LinkCollection = LinkCollection(0);
    /// `HIDP_LINK_COLLECTION_ROOT`: node 0, the top-level collection itself.
    pub const ROOT: LinkCollection = LinkCollection(0xFFFF);

    /// Does a search for it find what is in `node`?
    pub fn finds(self, node: u16) -> bool {
        match self {
            LinkCollection::UNSPECIFIED => true,
            LinkCollection::ROOT => node == 0,
            LinkCollection(n) => node == n,
        }
    }
}

/// `hidpi.h`'s `NTSTATUS` values.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(transparent)]
#[must_use]
pub struct Status(u32);

impl Status {
    pub const SUCCESS: Status = Status(0x0011_0000);
    pub const NULL: Status = Status(0x8011_0001);
    pub const INVALID_PREPARSED_DATA: Status = Status(0xC011_0001);
    pub const INVALID_REPORT_TYPE: Status = Status(0xC011_0002);
    pub const INVALID_REPORT_LENGTH: Status = Status(0xC011_0003);
    pub const USAGE_NOT_FOUND: Status = Status(0xC011_0004);
    pub const VALUE_OUT_OF_RANGE: Status = Status(0xC011_0005);
    pub const BAD_LOG_PHY_VALUES: Status = Status(0xC011_0006);
    pub const BUFFER_TOO_SMALL: Status = Status(0xC011_0007);
    pub const INCOMPATIBLE_REPORT_ID: Status = Status(0xC011_000A);
    pub const REPORT_DOES_NOT_EXIST: Status = Status(0xC011_0010);
}

impl From<Result<(), Status>> for Status {
    fn from(r: Result<(), Status>) -> Status {
        r.err().unwrap_or(Status::SUCCESS)
    }
}
