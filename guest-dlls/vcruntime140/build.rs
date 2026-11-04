fn main() {
    // D103, D166: vcruntime140 imports ntdll (raising, unwinding, FLS, the
    // heap) and ucrtbase (`terminate`, `abort`, `malloc`, `free`). The mem
    // functions are guest-common's, and `__C_specific_handler`, `strchr` and
    // `strstr` are export forwarders, not imports.
    guest_build::configure(guest_build::Dll { image_base: 0x3ff8_0400_0000, imports: &["ntdll", "ucrtbase"] });
}
