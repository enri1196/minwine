//! The random source of key generation and randomized signing (D579, D617
//! item 1): `bcrypt.dll` hands in a closure over Task 35's `BCryptGenRandom`
//! path (`\Device\CNG`), host tests a deterministic one (deterministic keys
//! belong to tests only).

use core::fmt;

/// The source failed; the operation answers with the status it saw.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Failed(pub u32);

impl fmt::Display for Failed {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "random source failed: {:#x}", self.0)
    }
}

impl core::error::Error for Failed {}

/// A `rand_core` generator over `fill`, which fills a buffer and answers an
/// NTSTATUS. The first failure is kept for the caller.
pub struct Rng<'a> {
    fill: &'a mut dyn FnMut(&mut [u8]) -> u32,
    pub failure: Option<u32>,
}

impl fmt::Debug for Rng<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Rng").field("failure", &self.failure).finish()
    }
}

impl<'a> Rng<'a> {
    pub fn new(fill: &'a mut dyn FnMut(&mut [u8]) -> u32) -> Rng<'a> {
        Rng { fill, failure: None }
    }

    /// Fill `dst`, keeping a failure.
    pub fn bytes(&mut self, dst: &mut [u8]) -> Result<(), u32> {
        let st = (self.fill)(dst);
        if st != 0 {
            self.failure.get_or_insert(st);
            return Err(st);
        }
        Ok(())
    }
}

impl rand_core::TryRng for Rng<'_> {
    type Error = Failed;

    fn try_next_u32(&mut self) -> Result<u32, Failed> {
        let mut b = [0u8; 4];
        self.bytes(&mut b).map_err(Failed)?;
        Ok(u32::from_le_bytes(b))
    }

    fn try_next_u64(&mut self) -> Result<u64, Failed> {
        let mut b = [0u8; 8];
        self.bytes(&mut b).map_err(Failed)?;
        Ok(u64::from_le_bytes(b))
    }

    fn try_fill_bytes(&mut self, dst: &mut [u8]) -> Result<(), Failed> {
        self.bytes(dst).map_err(Failed)
    }
}

impl rand_core::TryCryptoRng for Rng<'_> {}
