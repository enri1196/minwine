// D157 exact private polynomial adapters and checked caller-owned workspaces.
struct PolynomialWords {
    address: u64,
    words: usize,
}
impl crt::math::polynomial::Storage for PolynomialWords {
    fn len(&self) -> usize { self.words }
    fn read(&self, index: usize) -> u64 {
        assert!(index < self.words);
        ptr::GuestPtr::<u64>::new(self.address).add(index).read()
    }
    fn write(&mut self, index: usize, value: u64) {
        assert!(index < self.words);
        ptr::GuestPtr::<u64>::new(self.address).add(index).write(value);
    }
}

fn polynomial(format: Format, bits: u64, table: u64, degree: i32, name: &[u8], state: State) -> u64 {
    if degree < 0 {
        crate::invalid::parameter_for(state);
        crate::errno::set_in(state, crate::errno::EINVAL);
        return 0;
    }
    let coefficient = |index: usize| {
        if format == Format::Binary32 { u64::from(ptr::GuestPtr::<u32>::new(table).add(index).read()) }
        else { ptr::GuestPtr::<u64>::new(table).add(index).read() }
    };
    let words = crt::math::polynomial::required_words(format, bits, degree).expect("native polynomial extent");
    let environment = crt::math::Environment::from_mxcsr(intrinsics::mxcsr());
    let out = if words <= 1920 {
        // Complete binary64 degree0..32 range needs <1920 words, including
        // all alignment, products and carries. Bad pointers allocate nothing.
        let mut local = [0u64; 1920];
        crt::math::polynomial::evaluate(format, bits, degree, coefficient, environment, &mut local[..words])
    } else {
        let bytes = (words as u64).checked_mul(8).and_then(|b| b.checked_add(16)).expect("checked native degree size");
        let Some(workspace) = crate::imports::HeapBlock::new(bytes) else {
            guest_common::rt::fail_fast(nt_types::NtStatus::NO_MEMORY);
        };
        // The PTD retains ownership even if guest SEH unwinds a coefficient
        // pointer fault. Thread cleanup releases every interrupted workspace.
        let allocation = workspace.into_raw();
        let head = guest_common::field!(crate::errno::ptd(), Ptd.polynomial_allocations).addr();
        ptr::write_u64(allocation, ptr::read_u64(head));
        ptr::write_u64(head, allocation);
        let mut storage = PolynomialWords { address: allocation + 16, words };
        let result = crt::math::polynomial::evaluate(format, bits, degree, coefficient, environment, &mut storage);
        let mut link = head;
        while ptr::read_u64(link) != allocation {
            link = ptr::read_u64(link);
            assert_ne!(link, 0, "owned polynomial allocation");
        }
        ptr::write_u64(link, ptr::read_u64(allocation));
        // Unlinked: the PTD's no more.
        drop(crate::imports::HeapBlock::from_raw(allocation));
        result
    }.expect("proved polynomial workspace bound");
    // Function::Fma selects an ordinary floating result in the shared handler
    // boundary. Numeric evaluation and error policy above are polynomial-only.
    finish_outcome_for(format, Function::Fma, [bits, 0, 0], name, out, f64::from(degree), state)
}

macro_rules! polynomial_exports {
    ($name:ident, $ordinary:ident, $ty:ty, $format:ident, $state:ident) => {
        #[unsafe(no_mangle)]
        pub extern "C" fn $name(x: $ty, table: Ptr, degree: i32) -> $ty {
            <$ty>::from_bits(polynomial(Format::$format, x.to_bits() as u64, nt_types::wide(table), degree,
                concat!(stringify!($ordinary), "\0").as_bytes(), State::$state) as _)
        }
    };
}
polynomial_exports!(_dpoly, _dpoly, f64, Binary64, App);
polynomial_exports!(_ldpoly, _ldpoly, f64, Binary64, App);
polynomial_exports!(_fdpoly, _fdpoly, f32, Binary32, App);
polynomial_exports!(_o__dpoly, _dpoly, f64, Binary64, Os);
polynomial_exports!(_o__ldpoly, _ldpoly, f64, Binary64, Os);
polynomial_exports!(_o__fdpoly, _fdpoly, f32, Binary32, Os);
