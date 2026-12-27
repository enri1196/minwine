//! `WinHttpCrackUrl` (D750 item 12): `inet::winhttp::crack` over the URL in
//! guest memory, the components returned as Learn describes (D737's rules,
//! shared with wininet's `InternetCrackUrlW`), with WinHTTP's own: only
//! `http` and `https`, its scheme numbers, the query and fragment in the
//! path when no extra information is asked for, and `ICU_REJECT_USERPWD`.

use http_host::url::{Url, components};
use inet::Want;
use nt_types::abi::UrlComponents;

use crate::ERROR_INVALID_PARAMETER;
use crate::ptr::{self, GuestPtr, GuestSlice};

/// `ICU_DECODE`, `ICU_ESCAPE`, `ICU_REJECT_USERPWD` (SDK).
const ICU_DECODE: u32 = 0x1000_0000;
const ICU_ESCAPE: u32 = 0x8000_0000;
const ICU_REJECT_USERPWD: u32 = 0x4000;

pub(crate) fn crack(url: GuestPtr<u16>, len: u32, flags: u32, uc: GuestPtr<UrlComponents>) -> Result<(), u32> {
    if url.is_null() || uc.is_null() || flags & !(ICU_DECODE | ICU_ESCAPE | ICU_REJECT_USERPWD) != 0 {
        return Err(ERROR_INVALID_PARAMETER);
    }
    let c = components(uc)?;
    let text = Url(if len == 0 { ptr::wide_str(url) } else { GuestSlice::new(url, len as usize) });
    let mut parts = inet::winhttp::crack(&text, flags & ICU_REJECT_USERPWD != 0)?;
    // Learn: with no extra information asked for, the path carries the
    // query and fragment.
    if inet::want(c.extra_info == 0, c.extra_info_length) == Want::Nothing {
        parts.path.len += parts.extra.len;
    }
    let decode = flags & (ICU_DECODE | ICU_ESCAPE) != 0;
    text.fill(&parts, decode, c, uc)
}
