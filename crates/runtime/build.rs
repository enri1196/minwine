//! Compiles the system default activation context (D316) once, here, rather
//! than at every process start (D1066): `$OUT_DIR/system_default.actctx`,
//! which `src/actctx.rs` includes.

use std::path::Path;

use manifest::compile::{self, Ident, Source};
use manifest::{Error, blob, store};

/// The built-in Common-Controls 5.82 manifest, in the prefix's store.
struct Comctl5 {
    path: String,
}

impl Source for Comctl5 {
    fn text(&self, _: usize) -> &str {
        store::COMCTL5
    }
    fn dir(&self, _: usize) -> &str {
        store::FILES_DIR
    }
    fn manifest_path(&self, _: usize) -> &str {
        &self.path
    }
    fn flags(&self, _: usize) -> u32 {
        blob::ASM_STORE
    }
    fn load(&mut self, _: usize, _: &Ident) -> Result<Option<usize>, Error> {
        Ok(None)
    }
}

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    let (name, _) = store::FILES.iter().find(|(_, text)| *text == store::COMCTL5).expect("5.82 is in the store");
    let mut source = Comctl5 { path: format!(r"{}\{name}", store::DIR) };
    let roster = compile::roster(&mut source).expect("the built-in 5.82 manifest has no dependencies");
    let len = compile::compile(&source, &roster, &mut []).expect("the built-in 5.82 manifest compiles");
    let mut out = vec![0u8; len];
    compile::compile(&source, &roster, &mut out).expect("the built-in 5.82 manifest compiles");
    let dir = std::env::var_os("OUT_DIR").expect("set by cargo");
    std::fs::write(Path::new(&dir).join("system_default.actctx"), out).expect("write the context");
}
