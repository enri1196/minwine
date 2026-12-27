// D157 exact private polynomial adapters and checked caller-owned workspaces.
struct PolynomialWords {
    words: GuestPtr<u64>,
    len: usize,
}
impl crt::math::polynomial::Storage for PolynomialWords {
    fn len(&self) -> usize { self.len }
    fn read(&self, index: usize) -> u64 {
        assert!(index < self.len);
        self.words.add(index).read()
    }
    fn write(&mut self, index: usize, value: u64) {
        assert!(index < self.len);
        self.words.add(index).write(value);
    }
}

fn polynomial<T: Float>(x: T, table: GuestPtr<T>, degree: i32, name: &[u8], state: State) -> T {
    if degree < 0 {
        return invalid::fail_in(state, T::of(0));
    }
    let bits = x.bits();
    let coefficient = |index: usize| table.add(index).read().bits();
    let words = crt::math::polynomial::required_words(T::FORMAT, bits, degree).expect("native polynomial extent");
    let environment = crt::math::Environment::from_mxcsr(intrinsics::mxcsr());
    let out = if words <= 1920 {
        // Complete binary64 degree0..32 range needs <1920 words, including
        // all alignment, products and carries. Bad pointers allocate nothing.
        let mut local = [0u64; 1920];
        crt::math::polynomial::evaluate(T::FORMAT, bits, degree, coefficient, environment, &mut local[..words])
    } else {
        let bytes = (words as u64)
            .checked_mul(8)
            .and_then(|b| b.checked_add(size_of::<Workspace>() as u64))
            .expect("checked native degree size");
        let Some(workspace) = crate::imports::HeapBlock::new(bytes) else {
            guest_common::rt::fail_fast(nt_types::NtStatus::NO_MEMORY);
        };
        // The PTD retains ownership even if guest SEH unwinds a coefficient
        // pointer fault. Thread cleanup releases every interrupted workspace.
        let workspace = GuestPtr::<Workspace>::new(workspace.into_raw());
        let head = field!(crate::errno::ptd(), Ptd.polynomial_allocations);
        field!(workspace, Workspace.next).write(head.read());
        head.write(workspace);
        let mut storage = PolynomialWords { words: workspace.add(1).cast(), len: words };
        let result =
            crt::math::polynomial::evaluate(T::FORMAT, bits, degree, coefficient, environment, &mut storage);
        let mut link = head;
        loop {
            let at = link.read();
            assert!(!at.is_null(), "owned polynomial allocation");
            let next = field!(at, Workspace.next);
            if at == workspace {
                link.write(next.read());
                break;
            }
            link = next;
        }
        // Unlinked: the PTD's no more.
        drop(crate::imports::HeapBlock::from_raw(workspace.addr()));
        result
    }.expect("proved polynomial workspace bound");
    // Function::Fma selects an ordinary floating result in the shared handler
    // boundary. Numeric evaluation and error policy above are polynomial-only.
    T::of(finish_outcome_for(T::FORMAT, Function::Fma, [bits, 0, 0], name, out, f64::from(degree), state))
}

macro_rules! polynomial_exports {
    ($name:ident, $ordinary:ident, $ty:ty, $state:ident) => {
        #[unsafe(no_mangle)]
        pub extern "C" fn $name(x: $ty, table: GuestPtr<$ty>, degree: i32) -> $ty {
            polynomial(x, table, degree, concat!(stringify!($ordinary), "\0").as_bytes(), State::$state)
        }
    };
}
polynomial_exports!(_dpoly, _dpoly, f64, App);
polynomial_exports!(_ldpoly, _ldpoly, f64, App);
polynomial_exports!(_fdpoly, _fdpoly, f32, App);
polynomial_exports!(_o__dpoly, _dpoly, f64, Os);
polynomial_exports!(_o__ldpoly, _ldpoly, f64, Os);
polynomial_exports!(_o__fdpoly, _fdpoly, f32, Os);
