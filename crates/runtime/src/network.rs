//! Window-bridge operation 116 (D737): sensapi's IsNetworkAlive, from the
//! host's network interfaces (`sys::net`, judged by `nt_layer::network`).
use crate::{Runtime, vm::Host};
use nt_types::window::network as sel;

type R = std::result::Result<u64, u32>;

const INVALID_PARAMETER: u32 = 87;

impl<H: Host> Runtime<H> {
    /// The network operation; `None` for another operation. sensapi's, not
    /// a user32 call: it gives the thread no queue.
    pub(crate) fn network_call(&self, operation: u32, a: [u64; 12]) -> Option<R> {
        (operation == nt_types::window::NETWORK).then(|| match a[0] {
            sel::ALIVE => {
                let list = sys::net::interfaces(std::path::Path::new(sys::net::NET));
                let pairs: Option<Vec<_>> = list.map(|l| l.iter().map(|i| (i.flags, i.kind)).collect());
                nt_layer::network::alive(pairs.as_deref()).map(u64::from)
            }
            _ => Err(INVALID_PARAMETER),
        })
    }
}
