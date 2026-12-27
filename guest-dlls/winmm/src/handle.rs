//! winmm's handles, and the others it passes on, each as a type of its own
//! (D1338). A value of one of these types is what the program or an import
//! gave: nothing says that it names something until its table is asked.

pub use guest_common::handle::HModule;

guest_common::handle_types! {
    /// `HWAVEOUT`: an open stream, by the address of its block. Most
    /// functions that take one take a device's number in its place.
    HWaveOut;
    /// `HWAVEIN`: no value is one (D1189).
    HWaveIn;
    /// `HMIDIOUT`: no value is one (D510); a function that takes a device's
    /// number in its place reads it as that.
    HMidiOut;
    /// `HMIDISTRM`: no value is one (D510).
    HMidiStream;
    /// `HMMIO`: an open multimedia file, by the address of its block. What
    /// `mmioOpen` answers can also be TRUE or an error code (D1189).
    HMmio;
    /// `HRSRC`: a resource that was found.
    HResource;
    /// `HGLOBAL`: a global memory block, or a loaded resource.
    HGlobal;
}
