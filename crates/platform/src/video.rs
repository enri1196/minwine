//! Owned SDL commands. Windows policy and HWND validation live in nt-layer.
pub use sys::sdl::WindowEvent;
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Command {
    Create { id: u64, title: String, width: i32, height: i32 },
    Show { id: u64, visible: bool },
    Destroy { id: u64 },
}
impl Command {
    pub(crate) fn run(self, owner: &mut sys::sdl::Owner) -> Result<Vec<u8>, String> {
        let create = matches!(self, Self::Create { .. });
        match self {
            Self::Create { id, title, width, height } => owner.create_window(id, &title, width, height)?,
            Self::Show { id, visible } => owner.show_window(id, visible)?,
            Self::Destroy { id } => owner.destroy_window(id),
        }
        Ok(if create { owner.initialize_video()?.into_bytes() } else { Vec::new() })
    }
}
