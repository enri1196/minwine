//! comctl32's LoadIconWithScaleDown choice of an icon image (D434).
//!
//! Windows' documentation: the function loads an image larger than the
//! size asked and scales it down, rather than a smaller one scaled up; with
//! no larger image it takes the closest smaller one. Among images of one
//! size the deepest colour wins. PNG images take part like DIBs (D441).
//!
//! It also parses icon and cursor directories, user32's and comctl32's
//! (D688 rule 12): a format, read from a copy of its bytes, never viewed in
//! place. A directory is a 6-byte header (`NEWHEADER` of an RT_GROUP_ICON or
//! RT_GROUP_CURSOR resource, `ICONDIR` of a `.ico` file), then its entries:
//! 14 bytes each in a resource (`GRPICONDIRENTRY`, the documentation's
//! `RESDIR`), 16 in a file (`ICONDIRENTRY`).

use nt_types::abi::Plain;

/// One image of an icon directory.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Image {
    /// Width and height in pixels (a directory's 0 is 256).
    pub w: u32,
    pub h: u32,
    /// Bits per pixel.
    pub bits: u16,
    /// The image's data is missing (no RT_ICON of its id, or outside its
    /// file): never chosen.
    pub missing: bool,
}

/// A directory entry's size byte: 0 is 256.
pub fn dir_size(b: u8) -> u32 {
    if b == 0 { 256 } else { u32::from(b) }
}

/// The index of the image LoadIconWithScaleDown takes for `cx` by `cy`
/// among `n` images: the smallest that covers both (by area), else the
/// largest; the deepest colour among equal sizes, then the first. Missing
/// images are left out. `None` when no image is left.
pub fn scale_down_choice(n: usize, image: impl Fn(usize) -> Image, cx: u32, cy: u32) -> Option<usize> {
    let mut best: Option<(usize, Image)> = None;
    for i in 0..n {
        let im = image(i);
        if im.missing {
            continue;
        }
        let better = match best {
            None => true,
            Some((_, b)) => {
                let covers = |x: &Image| x.w >= cx && x.h >= cy;
                let area = |x: &Image| u64::from(x.w) * u64::from(x.h);
                match (covers(&im), covers(&b)) {
                    (true, false) => true,
                    (false, true) => false,
                    // Both cover: the smaller; neither: the larger.
                    (c, _) => {
                        let (a, ab) = (area(&im), area(&b));
                        if a == ab { im.bits > b.bits } else { (a < ab) == c }
                    }
                }
            }
        };
        if better {
            best = Some((i, im));
        }
    }
    best.map(|(i, _)| i)
}

nt_types::abi_struct! {
    #[layout(size = 6, no_padding, plain)]
    /// A directory's header: `NEWHEADER` (`Reserved`, `ResType`,
    /// `ResCount`) or `ICONDIR` (`idReserved`, `idType`, `idCount`), the
    /// same three words. Before: user32 `LookupIconIdFromDirectoryEx` and
    /// comctl32 `from_module` and `from_ico` read the type at 2 and the
    /// count at 4.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct DirHeader {
        pub reserved: u16 = 0,
        /// 1 for icons, 2 for cursors.
        pub ty: u16 = 2,
        /// The entries that follow.
        pub count: u16 = 4,
    }
}

nt_types::abi_struct! {
    #[layout(size = 14, no_padding, plain)]
    /// A group resource's entry: `GRPICONDIRENTRY`, packed to 2 as the
    /// resource compiler lays it out (`dwBytesInRes` at 8, `nId` at 12).
    /// Before: user32 read the size at 0 and 1 (an icon's bytes) or 0 and 2
    /// (a cursor's words), the bit count at 6 and the id at 12; comctl32
    /// the bytes at 0 and 1 and the id at 12.
    #[repr(C, packed(2))]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct GroupEntry {
        /// `union { ICONRESDIR Icon; CURSORDIR Cursor; }`: an icon's width,
        /// height, colour count and reserved byte, or a cursor's width and
        /// height words.
        pub size: [u8; 4] = 0,
        pub planes: u16 = 4,
        pub bit_count: u16 = 6,
        pub bytes_in_res: u32 = 8,
        /// The RT_ICON or RT_CURSOR resource's id.
        pub id: u16 = 12,
    }
}

nt_types::abi_struct! {
    #[layout(size = 16, no_padding, plain)]
    /// A `.ico` file's entry: `ICONDIRENTRY`. Before: comctl32 `from_ico`
    /// read the size bytes at 0 and 1, the image's length at 8 and its
    /// offset in the file at 12.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct FileEntry {
        pub width: u8 = 0,
        pub height: u8 = 1,
        pub color_count: u8 = 2,
        pub reserved: u8 = 3,
        pub planes: u16 = 4,
        pub bit_count: u16 = 6,
        pub bytes_in_res: u32 = 8,
        pub image_offset: u32 = 12,
    }
}

impl DirHeader {
    pub const ICON: u16 = 1;
    pub const CURSOR: u16 = 2;

    /// The header at the start of `bytes`; `None` if there are fewer than 6.
    pub fn parse(bytes: &[u8]) -> Option<DirHeader> {
        DirHeader::read_from(bytes)
    }
}

impl GroupEntry {
    /// The entry at the start of `bytes`; `None` if there are fewer than 14.
    pub fn parse(bytes: &[u8]) -> Option<GroupEntry> {
        GroupEntry::read_from(bytes)
    }

    /// An icon's width and height: its size bytes, 0 meaning 256.
    pub fn icon_size(&self) -> (u32, u32) {
        (dir_size(self.size[0]), dir_size(self.size[1]))
    }

    /// A cursor's width and height: its size words, the height halved (it
    /// counts the AND and XOR masks).
    pub fn cursor_size(&self) -> (u32, u32) {
        let word = |i: usize| u32::from(u16::from_le_bytes([self.size[i], self.size[i + 1]]));
        (word(0), word(2) / 2)
    }
}

impl FileEntry {
    /// The entry at the start of `bytes`; `None` if there are fewer than 16.
    pub fn parse(bytes: &[u8]) -> Option<FileEntry> {
        FileEntry::read_from(bytes)
    }

    /// Width and height: the size bytes, 0 meaning 256.
    pub fn size(&self) -> (u32, u32) {
        (dir_size(self.width), dir_size(self.height))
    }

    /// The image's offset and length in a file of `file_len` bytes: `None`
    /// when it reaches past the end or is shorter than 8 bytes (no image
    /// header).
    pub fn span(&self, file_len: u64) -> Option<(u64, u64)> {
        let (off, len) = (u64::from(self.image_offset), u64::from(self.bytes_in_res));
        (off.checked_add(len).is_some_and(|end| end <= file_len) && len >= 8).then_some((off, len))
    }
}
