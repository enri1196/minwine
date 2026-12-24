//! Manifests on arbitrary bytes (D313): decoding, the namespace-aware walk,
//! dependency resolution against the built-in store, compiling and
//! re-reading the compiled context must refuse anything malformed with an
//! `Error`, never panic, overflow or run past their bounds. The input is
//! also read as a compiled context, which `Blob::new` must validate.

#![no_main]

use libfuzzer_sys::fuzz_target;
use manifest::blob::{self, Blob};
use manifest::compile::{self, Ident, Source};
use manifest::{store, text};

struct Fuzz<'a> {
    texts: Vec<(&'a str, u32)>,
}

impl Source for Fuzz<'_> {
    fn text(&self, i: usize) -> &str {
        self.texts[i].0
    }
    fn dir(&self, _i: usize) -> &str {
        r"C:\app"
    }
    fn manifest_path(&self, _i: usize) -> &str {
        r"C:\app\a.exe.manifest"
    }
    fn flags(&self, i: usize) -> u32 {
        self.texts[i].1
    }
    fn load(&mut self, _from: usize, id: &Ident) -> Result<Option<usize>, manifest::Error> {
        let mut buf = [0u8; 400];
        let Some(name) = store::file_name(id, store::AMD64, &mut buf) else { return Ok(None) };
        let Some(&(_, t)) = store::FILES.iter().find(|(n, _)| *n == name) else { return Ok(None) };
        if let Some(i) = self.texts.iter().position(|x| x.0 == t) {
            return Ok(Some(i));
        }
        self.texts.push((t, blob::ASM_STORE));
        Ok(Some(self.texts.len() - 1))
    }
}

fuzz_target!(|data: &[u8]| {
    if let Ok(b) = Blob::new(data) {
        let _ = b.find(blob::S_DLL, "comctl32.dll".encode_utf16());
        let _ = b.find(blob::S_CLASS, "Button".encode_utf16());
        let _ = b.find_com(&[0; 16]);
        let _ = manifest::policy::os(Some(&b));
        let _ = manifest::policy::ansi_code_page(Some(&b));
        for i in 0..b.count(blob::S_ASSEMBLY) {
            let a = b.assembly(i);
            let _ = b.units(a.identity).count();
        }
    }
    let mut scratch = vec![0u8; text::scratch_len(data)];
    let Ok(doc) = text::decode(data, &mut scratch) else { return };
    let mut src = Fuzz { texts: vec![(doc, 0)] };
    let Ok(r) = compile::roster(&mut src) else { return };
    let Ok(n) = compile::compile(&src, &r, &mut []) else { return };
    let mut out = vec![0u8; n];
    let n2 = compile::compile(&src, &r, &mut out).expect("the measured size fits");
    assert_eq!(n, n2);
    let b = Blob::new(&out).expect("a compiled context validates");
    let _ = b.find(blob::S_DLL, "comctl32.dll".encode_utf16());
    let _ = manifest::policy::ansi_code_page(Some(&b));
});
