//! `BCryptGetFipsAlgorithmMode` (D572, D574 item 9, D576 item 6): the
//! prefix registry's FIPS policy, read at every call.

/// The key, as `NtOpenKey` takes it.
pub const KEY: &str = r"\Registry\Machine\System\CurrentControlSet\Control\Lsa\FipsAlgorithmPolicy";
/// The value.
pub const VALUE: &str = "Enabled";
/// `REG_DWORD`.
pub const REG_DWORD: u32 = 4;

/// The `BOOLEAN` written for a value of type `ty` holding `data`: 1 for a
/// nonzero REG_DWORD, else 0 (another type or size, an absent value or key
/// all read as off).
pub fn enabled(ty: u32, data: &[u8]) -> u8 {
    match (ty, data) {
        (REG_DWORD, [a, b, c, d]) => u8::from(u32::from_le_bytes([*a, *b, *c, *d]) != 0),
        _ => 0,
    }
}
