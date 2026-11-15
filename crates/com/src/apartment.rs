//! Where an object lives (D319, native runs r2 to r4).

/// The calling thread's apartment.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Caller {
    /// An STA; `main` if it is the process's main STA.
    Sta { main: bool },
    /// The MTA, joined or implicit.
    Mta,
}

/// A server's threading model (Task 20's compiled codes: 0 none, 1
/// Apartment, 2 Free, 3 Both, 4 Neutral).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Model {
    /// No `ThreadingModel`: the main STA.
    Single,
    Apartment,
    Free,
    Both,
    Neutral,
}

impl Model {
    pub fn from_code(c: u32) -> Model {
        match c {
            1 => Model::Apartment,
            2 => Model::Free,
            3 => Model::Both,
            4 => Model::Neutral,
            _ => Model::Single,
        }
    }

    /// From the registry's `ThreadingModel` text (case-insensitive); an
    /// unknown text is treated as absent.
    pub fn from_text(s: impl Iterator<Item = u16> + Clone) -> Model {
        let eq = |w: &str| {
            let mut a = s.clone();
            w.bytes().all(|b| a.next().is_some_and(|c| c < 128 && (c as u8).eq_ignore_ascii_case(&b)))
                && a.next().is_none()
        };
        if eq("Apartment") {
            Model::Apartment
        } else if eq("Free") {
            Model::Free
        } else if eq("Both") {
            Model::Both
        } else if eq("Neutral") {
            Model::Neutral
        } else {
            Model::Single
        }
    }
}

/// Where the object is made and how the caller reaches it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    /// On the calling thread, returned as it is.
    Here,
    /// In the MTA (a worker of combase's when the caller is an STA); a
    /// proxy.
    Mta,
    /// In combase's host STA; a proxy.
    HostSta,
    /// In the main STA (a host main STA when there is none); a proxy.
    MainSta,
    /// On the calling thread in the neutral apartment; a neutral proxy.
    Neutral,
}

pub fn place(caller: Caller, model: Model) -> Place {
    match (caller, model) {
        (_, Model::Neutral) => Place::Neutral,
        (_, Model::Both) => Place::Here,
        (Caller::Sta { .. }, Model::Apartment) => Place::Here,
        (Caller::Sta { main: true }, Model::Single) => Place::Here,
        (Caller::Sta { main: false }, Model::Single) => Place::MainSta,
        (Caller::Sta { .. }, Model::Free) => Place::Mta,
        (Caller::Mta, Model::Free) => Place::Here,
        (Caller::Mta, Model::Apartment) => Place::HostSta,
        (Caller::Mta, Model::Single) => Place::MainSta,
    }
}
