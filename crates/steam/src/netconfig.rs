//! The functions a game gives the client as networking config values (D1052),
//! with `SetConfigValue` or in the options a connection or a listen socket
//! starts with (D1053).
//!
//! The client keeps such a function where it was set (the process, a listen
//! socket, a connection), works out which one a connection uses when it raises a
//! callback, and calls it from `ISteamNetworkingSockets::RunCallbacks`. So the
//! engine does not follow the scopes: the client gets one host function for each
//! pair of a config value and a guest function, and what it calls says which
//! guest function it wanted. A closed connection leaves nothing here, and a game
//! that sets the same functions for every connection takes no more of them.

use steam_abi::{Arg, Method, net_config};

use crate::{CallError, Engine, Host, Memory};

/// A host function given to the client in place of a guest one; its number is
/// its place in the list.
#[derive(Debug)]
pub(crate) struct NetFunction {
    value: i32,
    pub(crate) guest: u64,
    host: u64,
}

/// What the client gets for a method's option array (`Arg::NetOptions`, D1053).
#[derive(Debug)]
pub(crate) enum NetOptions {
    /// The guest's own: there is none, or no function is in it.
    AsTheyAre,
    /// A copy with the host's functions, alive until the call is over.
    Copied(CopiedOptions),
    /// One of its functions cannot be given to the client: the method is not
    /// called and returns 0, the invalid handle.
    Refused,
}

/// A method's arguments with the address of the copy among them.
#[derive(Debug)]
pub(crate) struct CopiedOptions {
    pub(crate) args: Vec<u64>,
    _options: Vec<[u64; net_config::OPTION_WORDS]>,
}

impl Engine {
    /// What the client gets for the guest function `guest` in config value
    /// `value`: NULL stays NULL. `None`, logged once, when the client may not
    /// have it: it would call the guest's code itself.
    pub(crate) fn net_function(&self, host: &dyn Host, log: &dyn Fn(&str), value: i32, guest: u64) -> Option<u64> {
        if guest == 0 {
            return Some(0);
        }
        let Some(callback) = net_config::callback(value).and_then(steam_abi::callback) else {
            let why = if value == net_config::CREATE_SIGNALING {
                "the client waits for its answer"
            } else {
                "its struct is not known"
            };
            self.once(log, format!("steam: networking config value {value} takes no function here: {why} (D1052)"));
            return None;
        };
        let mut st = self.lock();
        if let Some(f) = st.net_functions.iter().find(|f| (f.value, f.guest) == (value, guest)) {
            return Some(f.host);
        }
        let n = st.net_functions.len();
        let Some(address) = host.net_callback_fn(n, callback.linux_size) else {
            drop(st);
            self.once(
                log,
                format!("steam: no host function for networking callback function {n}; it is not set (D1052)"),
            );
            return None;
        };
        st.net_functions.push(NetFunction { value, guest, host: address });
        Some(address)
    }

    /// The callback that host function `n` gets.
    pub(crate) fn net_callback_id(&self, n: usize) -> Option<i32> {
        self.lock().net_functions.get(n).and_then(|f| net_config::callback(f.value))
    }

    /// The option array among the arguments of `m`. NULL and a count of 0 or less
    /// are the client's to answer; more than [`net_config::MAX_OPTIONS`], and an
    /// array the guest cannot read, is a fault before the client is called.
    pub(crate) fn net_options(
        &self,
        host: &dyn Host,
        mem: &dyn Memory,
        log: &dyn Fn(&str),
        m: &Method,
        args: &[u64],
    ) -> Result<NetOptions, CallError> {
        let Some((at, count)) = m.args.iter().enumerate().find_map(|(i, a)| match a {
            Arg::NetOptions(n) => Some((i, usize::from(*n))),
            _ => None,
        }) else {
            return Ok(NetOptions::AsTheyAre);
        };
        let guest = *args.get(at).ok_or(CallError::NotBridged)?;
        let count = *args.get(count).ok_or(CallError::NotBridged)? as i32;
        if guest == 0 || count <= 0 {
            return Ok(NetOptions::AsTheyAre);
        }
        if count as u32 > net_config::MAX_OPTIONS {
            return Err(CallError::Fault);
        }
        let mut bytes = vec![0u8; count as usize * net_config::OPTION_SIZE];
        mem.read(guest, &mut bytes).map_err(|_| CallError::Fault)?;
        let mut options: Vec<[u64; net_config::OPTION_WORDS]> =
            bytes.as_chunks::<8>().0.as_chunks().0.iter().map(|o| o.map(u64::from_le_bytes)).collect();
        let mut copied = false;
        for [head, data] in &mut options {
            // The value in the low half, its data type in the high one.
            let (value, kind) = (*head as i32, (*head >> 32) as i32);
            if kind == net_config::TYPE_PTR {
                let Some(f) = self.net_function(host, log, value, *data) else { return Ok(NetOptions::Refused) };
                *data = f;
                copied = true;
            }
        }
        if !copied {
            return Ok(NetOptions::AsTheyAre);
        }
        let mut args = args.to_vec();
        args[at] = options.as_ptr() as u64;
        Ok(NetOptions::Copied(CopiedOptions { args, _options: options }))
    }

    /// Whether `scope` is a sockets interface, logged once: the client takes the
    /// address there for its own inner object's, which the interface it hands
    /// out is not (D1052).
    fn sockets_scope(&self, log: &dyn Fn(&str), m: &Method, scope: u64) -> bool {
        let sockets = scope as i32 == net_config::SCOPE_SOCKETS;
        if sockets {
            self.once(log, format!("steam: {} for one sockets interface is not forwarded (D1052)", m.name));
        }
        sockets
    }

    /// SetConfigValue. `args`: the value, the scope and its object, the data
    /// type and the address of the data; for a function that is the address of
    /// the pointer, and NULL there clears what was set.
    pub(crate) fn net_config_set(
        &self,
        host: &dyn Host,
        mem: &dyn Memory,
        log: &dyn Fn(&str),
        m: &Method,
        address: u64,
        args: &[u64],
    ) -> Result<u64, CallError> {
        let &[value, scope, object, kind, data] = args else { return Err(CallError::NotBridged) };
        if self.sockets_scope(log, m, scope) {
            return Ok(0);
        }
        // The client's copy of the pointer, alive until the call is over.
        let function;
        let mut data = data;
        if kind as i32 == net_config::TYPE_PTR && data != 0 {
            let mut guest = [0u8; 8];
            mem.read(data, &mut guest).map_err(|_| CallError::Fault)?;
            let Some(f) = self.net_function(host, log, value as i32, u64::from_le_bytes(guest)) else { return Ok(0) };
            function = Box::new(f);
            data = &raw const *function as u64;
        }
        let r = host.call(m.name, address, m.linux, &[value, scope, object, kind, data]);
        Ok(u64::from(r & 0xff != 0))
    }

    /// GetConfigValue. `args`: the value, the scope and its object, then where
    /// the data type, the data and its size go. A function comes back as the
    /// guest's own, never as a host address.
    pub(crate) fn net_config_get(
        &self,
        host: &dyn Host,
        mem: &dyn Memory,
        log: &dyn Fn(&str),
        m: &Method,
        address: u64,
        args: &[u64],
    ) -> Result<u64, CallError> {
        let &[value, scope, _, _, data, _] = args else { return Err(CallError::NotBridged) };
        if self.sockets_scope(log, m, scope) {
            return Ok(u64::from(net_config::BAD_SCOPE_OBJ as u32));
        }
        let r = host.call(m.name, address, m.linux, args) as u32;
        let value = value as i32;
        let function = net_config::callback(value).is_some() || value == net_config::CREATE_SIGNALING;
        if function && data != 0 && matches!(r as i32, net_config::OK | net_config::OK_INHERITED) {
            let mut bytes = [0u8; 8];
            mem.read(data, &mut bytes).map_err(|_| CallError::Fault)?;
            let given = u64::from_le_bytes(bytes);
            let guest = self.lock().net_functions.iter().find(|f| f.host == given).map_or(0, |f| f.guest);
            if guest == 0 && given != 0 {
                self.once(
                    log,
                    format!("steam: networking config value {value} holds a function of the client's (D1052)"),
                );
            }
            mem.write(data, &guest.to_le_bytes()).map_err(|_| CallError::Fault)?;
        }
        Ok(u64::from(r))
    }
}
