//! `WINTRUST_DATA.pSignatureSettings` (D1015): which signature is checked, by
//! which policy, and what is reported back.

use certs::status;
use certs::trust::{Strong, Verdict};
use guest_common::field;
use nt_types::abi::{CertStrongSignPara, WintrustData, WintrustSignatureSettings};

use crate::ptr::{self, GuestPtr};

const WSS_VERIFY_SPECIFIC: u32 = 0x1;
const WSS_GET_SECONDARY_SIG_COUNT: u32 = 0x2;
const WSS_VERIFY_SEALING: u32 = 0x4;
const CERT_STRONG_SIGN_SERIALIZED_INFO_CHOICE: u32 = 1;
const CERT_STRONG_SIGN_OID_INFO_CHOICE: u32 = 2;
/// The longest OID `pszOID` is read for; the two Learn names are 22 bytes.
const MAX_OID: usize = 64;

/// What the program's `WINTRUST_SIGNATURE_SETTINGS` ask.
#[derive(Clone, Copy)]
pub struct Settings {
    at: GuestPtr<WintrustSignatureSettings>,
    flags: u32,
    /// The signature verified: `dwIndex` with `WSS_VERIFY_SPECIFIC`, else 0.
    pub index: u32,
    pub strong: Option<Strong>,
}

impl Settings {
    /// `data`'s signature settings: `None` when its `cbStruct` stops before
    /// `pSignatureSettings` or that is NULL (Learn: the member is optional). A
    /// short structure or crypto policy, an unknown policy choice or OID:
    /// `E_INVALIDARG` (inferred). Sealing and a serialized policy are not
    /// supported (limits `wintrust-sealing`, `wintrust-strong-sign`).
    pub fn of(data: GuestPtr<WintrustData>) -> Result<Option<Settings>, Verdict> {
        if (field!(data, WintrustData.cb_struct).read() as usize) < size_of::<WintrustData>() {
            return Ok(None);
        }
        let at = field!(data, WintrustData.p_signature_settings).cast::<GuestPtr<WintrustSignatureSettings>>().read();
        if at.is_null() {
            return Ok(None);
        }
        if (field!(at, WintrustSignatureSettings.cb_struct).read() as usize) < size_of::<WintrustSignatureSettings>() {
            return Err(Verdict::of(status::E_INVALIDARG));
        }
        let flags = field!(at, WintrustSignatureSettings.dw_flags).read();
        if flags & WSS_VERIFY_SEALING != 0 {
            return Err(Verdict::of(status::HRESULT_NOT_SUPPORTED));
        }
        let index =
            if flags & WSS_VERIFY_SPECIFIC != 0 { field!(at, WintrustSignatureSettings.dw_index).read() } else { 0 };
        let policy = field!(at, WintrustSignatureSettings.p_crypto_policy).cast::<GuestPtr<CertStrongSignPara>>();
        Ok(Some(Settings { at, flags, index, strong: strong(policy.read())? }))
    }

    /// Store what the program asked for: the number of secondary signatures if
    /// it did, and the index verified (both whatever the verdict: inferred).
    pub fn report(&self, secondary: u32) {
        if self.flags & WSS_GET_SECONDARY_SIG_COUNT != 0 {
            field!(self.at, WintrustSignatureSettings.c_secondary_sigs).write(secondary);
        }
        field!(self.at, WintrustSignatureSettings.dw_verified_sig_index).write(self.index);
    }
}

/// The policy that `para` names, `None` for a NULL one.
fn strong(para: GuestPtr<CertStrongSignPara>) -> Result<Option<Strong>, Verdict> {
    let bad = Verdict::of(status::E_INVALIDARG);
    if para.is_null() {
        return Ok(None);
    }
    if (field!(para, CertStrongSignPara.cb_size).read() as usize) < size_of::<CertStrongSignPara>() {
        return Err(bad);
    }
    let oid = field!(para, CertStrongSignPara.p_choice).cast::<GuestPtr<u8>>().read();
    match field!(para, CertStrongSignPara.dw_info_choice).read() {
        CERT_STRONG_SIGN_OID_INFO_CHOICE if !oid.is_null() => {
            let len = (0..MAX_OID).find(|&i| oid.add(i).read() == 0).ok_or(bad)?;
            let mut text = [0u8; MAX_OID];
            ptr::read_bytes_into(oid, &mut text[..len]);
            Strong::of_oid(&text[..len]).ok_or(bad).map(Some)
        }
        CERT_STRONG_SIGN_SERIALIZED_INFO_CHOICE => Err(Verdict::of(status::HRESULT_NOT_SUPPORTED)),
        _ => Err(bad),
    }
}
