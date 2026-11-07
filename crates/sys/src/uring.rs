//! io_uring capability probes (M9 Task 02, D218, D227).
//!
//! Built on the `io-uring` crate. A probe creates a ring, asks the kernel which
//! opcodes it implements, and drops the ring, which closes it. The probe
//! submits no request.

use std::fs;
use std::io;

use io_uring::{IoUring, Probe, opcode};

/// Opcode numbers the reactor needs (D218), from the crate's opcode table.
pub const OP_READ: u8 = opcode::Read::CODE;
pub const OP_WRITE: u8 = opcode::Write::CODE;
pub const OP_POLL_ADD: u8 = opcode::PollAdd::CODE;
pub const OP_TIMEOUT: u8 = opcode::Timeout::CODE;
pub const OP_ASYNC_CANCEL: u8 = opcode::AsyncCancel::CODE;

/// The opcodes a kernel reports as implemented.
pub struct Opcodes(Probe);

impl std::fmt::Debug for Opcodes {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Opcodes(..)")
    }
}

impl Opcodes {
    /// Whether the kernel implements `op`.
    pub fn supported(&self, op: u8) -> bool {
        self.0.is_supported(op)
    }
}

/// Create a ring with `entries` submission slots. Dropping it closes it.
pub fn setup(entries: u32) -> io::Result<IoUring> {
    IoUring::new(entries)
}

/// Ask a live ring which opcodes the kernel implements.
pub fn opcodes(ring: &IoUring) -> io::Result<Opcodes> {
    let mut probe = Probe::new();
    ring.submitter().register_probe(&mut probe)?;
    Ok(Opcodes(probe))
}

/// The value of `/proc/sys/kernel/io_uring_disabled` (0 enabled, 1 for
/// unprivileged users only, 2 disabled), or `None` if it is absent.
pub fn disabled_sysctl() -> Option<u32> {
    fs::read_to_string("/proc/sys/kernel/io_uring_disabled").ok()?.trim().parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn setup_and_probe_when_the_kernel_offers_io_uring() {
        // A host without io_uring is classified by `platform`; only an
        // unexpected error kind fails here.
        match setup(8) {
            Ok(ring) => {
                let ops = opcodes(&ring).expect("a live ring answers the probe");
                assert!(ops.supported(OP_READ) && ops.supported(OP_WRITE));
                assert!(!ops.supported(255), "no opcode 255 exists");
            }
            Err(e) => assert!(matches!(e.raw_os_error(), Some(38 | 1 | 13)), "unexpected io_uring_setup error: {e}"),
        }
    }

    #[test]
    fn opcode_numbers_match_the_uapi_enum() {
        assert_eq!((OP_POLL_ADD, OP_TIMEOUT, OP_ASYNC_CANCEL, OP_READ, OP_WRITE), (6, 11, 14, 22, 23));
    }

    #[test]
    fn a_zero_entry_ring_is_refused_without_leaking() {
        assert!(setup(0).is_err());
    }
}
