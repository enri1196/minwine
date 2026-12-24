//! The server list requests of a 32-bit game (D1180, D1183): an
//! `HServerListRequest` is a pointer of the client's that nobody reads, so the game
//! gets a small number for it.

/// The most requests a game has at a time: as many as the host has response
/// objects for (D915).
pub const MOST: usize = 1024;

/// One number's request.
#[derive(Clone, Copy, Debug)]
struct Place {
    /// The client's, 0 while the method that asks for it has not returned.
    request: u64,
    /// The game's response object.
    response: u32,
    taken: bool,
}

const FREE: Place = Place { request: 0, response: 0, taken: false };

/// The numbers, each its place in the table plus 1; 0 is NULL's.
///
/// A number is taken before the client is asked ([`Requests::reserve`]) and given
/// back before the client releases the request ([`Requests::take`]): so the client
/// never has a request the game cannot name, and an address the client uses again
/// never meets its old number.
#[derive(Debug)]
pub struct Requests([Place; MOST]);

impl Default for Requests {
    fn default() -> Requests {
        Requests::new()
    }
}

impl Requests {
    pub const fn new() -> Requests {
        Requests([FREE; MOST])
    }

    fn number(&self, is: impl Fn(&Place) -> bool) -> Option<u32> {
        self.0.iter().position(|p| p.taken && is(p)).map(|n| n as u32 + 1)
    }

    fn place(&mut self, number: u32) -> Option<&mut Place> {
        self.0.get_mut((number as usize).wrapping_sub(1)).filter(|p| p.taken)
    }

    /// The place of a request with `response` whose method has not returned: that
    /// of `number` if it is one.
    fn pending(&self, number: u32, response: u32) -> Option<u32> {
        let waits = |p: &Place| p.request == 0 && p.response == response;
        let own = self.0.get((number as usize).wrapping_sub(1)).is_some_and(|p| p.taken && waits(p));
        if own { Some(number) } else { self.number(waits) }
    }

    /// A number for the request a method is about to ask for, whose response object
    /// is the game's `response`; `None` when all are taken.
    pub fn reserve(&mut self, response: u32) -> Option<u32> {
        let n = self.0.iter().position(|p| !p.taken)?;
        self.0[n] = Place { request: 0, response, taken: true };
        Some(n as u32 + 1)
    }

    /// The method that reserved `number` for `response` returned `request`: the
    /// game's number of it, 0 for NULL.
    pub fn returned(&mut self, number: u32, response: u32, request: u64) -> u32 {
        // Known already: a call to the response object came first (`called`), maybe
        // under the number of another method that has not returned yet, which then
        // finds this one's place.
        if request != 0
            && let Some(n) = self.number(|p| p.request == request)
        {
            return n;
        }
        if let Some(n) = self.pending(number, response) {
            self.0[n as usize - 1] = if request == 0 { FREE } else { Place { request, response, taken: true } };
            return if request == 0 { 0 } else { n };
        }
        // A late call of a request released before this one gave the place that one's
        // address. Or the game released this one in such a call: it is NULL.
        match self.place(number).filter(|p| p.response == response && request != 0) {
            Some(p) => {
                p.request = request;
                number
            }
            None => 0,
        }
    }

    /// The number of the client's `request` in a call to `response`; `None` for one
    /// the game has released. The client may call before the method that asked has
    /// returned, on another thread.
    pub fn called(&mut self, response: u32, request: u64) -> Option<u32> {
        if request == 0 {
            return Some(0);
        }
        let known = self.number(|p| p.request == request);
        known.or_else(|| {
            let n = self.pending(0, response)?;
            self.0[n as usize - 1].request = request;
            Some(n)
        })
    }

    /// The client's request of the game's `number`; NULL for any that is none.
    pub fn get(&self, number: u32) -> u64 {
        self.0.get((number as usize).wrapping_sub(1)).map_or(0, |p| p.request)
    }

    /// The same for a game that releases it: `number` is free from here on.
    pub fn take(&mut self, number: u32) -> u64 {
        match self.place(number).filter(|p| p.request != 0) {
            Some(p) => core::mem::replace(p, FREE).request,
            None => 0,
        }
    }
}

#[cfg(test)]
mod tests {
    extern crate std;

    use std::assert_eq;
    use std::boxed::Box;

    use super::*;

    const A: u64 = 0x7F00_0000_1000;
    const B: u64 = 0x7F00_0000_2000;

    #[test]
    fn a_request_has_one_number_until_it_is_released() {
        let mut r = Box::new(Requests::new());
        let n = r.reserve(0x5000).unwrap();
        assert_eq!((n, r.get(n)), (1, 0), "nothing to name yet");
        assert_eq!(r.take(n), 0, "nor to release");
        assert_eq!(r.returned(n, 0x5000, A), n);
        assert_eq!((r.get(n), r.called(0x5000, A)), (A, Some(n)));
        assert_eq!((r.get(0), r.get(2), r.get(u32::MAX), r.called(0x5000, 0)), (0, 0, 0, Some(0)));

        // Released: the number is free before the client is asked, so the same
        // address is another request, which a late release does not touch.
        assert_eq!(r.take(n), A);
        assert_eq!((r.get(n), r.take(n)), (0, 0));
        assert_eq!(r.called(0x5000, A), None, "a call that was on its way");
        let other = r.reserve(0x6000).unwrap();
        assert_eq!(r.returned(other, 0x6000, A), other);
        assert_eq!(r.called(0x6000, A), Some(other));
    }

    /// The client is not asked without a number, and one it refuses is free again.
    #[test]
    fn no_request_without_a_number() {
        let mut r = Box::new(Requests::new());
        for n in 1..=MOST as u32 {
            assert_eq!(r.reserve(1), Some(n));
            assert_eq!(r.returned(n, 1, A + u64::from(n)), n);
        }
        assert_eq!(r.reserve(1), None);
        assert_eq!(r.take(7), A + 7);
        assert_eq!(r.reserve(1), Some(7));
        assert_eq!(r.returned(7, 1, 0), 0);
        assert_eq!(r.reserve(2), Some(7));
    }

    /// Another thread runs the client's first calls before the method returned.
    #[test]
    fn a_call_may_come_before_the_method_returned() {
        let mut r = Box::new(Requests::new());
        let n = r.reserve(0x5000).unwrap();
        assert_eq!(r.called(0x6000, A), None, "another object's");
        assert_eq!(r.called(0x5000, A), Some(n));
        assert_eq!(r.returned(n, 0x5000, A), n);

        // Two methods with one response object: each call says which it is for.
        let (x, y) = (r.reserve(0x7000).unwrap(), r.reserve(0x7000).unwrap());
        assert_eq!(r.called(0x7000, B), Some(x), "it is y's");
        assert_eq!(r.returned(y, 0x7000, B), x);
        assert_eq!(r.returned(x, 0x7000, B + 8), y);
        assert_eq!((r.get(x), r.get(y)), (B, B + 8));

        // The game releases it in that call.
        let z = r.reserve(0x8000).unwrap();
        assert_eq!(r.called(0x8000, 0x99), Some(z));
        assert_eq!(r.take(z), 0x99);
        assert_eq!(r.returned(z, 0x8000, 0x99), 0);

        // The call was a released request's: the place gets the right one.
        let z = r.reserve(0x8000).unwrap();
        assert_eq!(r.called(0x8000, 0x99), Some(z));
        assert_eq!(r.returned(z, 0x8000, 0x100), z);
        assert_eq!((r.get(z), r.called(0x8000, 0x99)), (0x100, None));
    }
}
