//! Compiles the `FinTS` product registration number into the crate, hidden from `strings`
//! (add-fints-sync, design D6). Without a number the crate builds all the same.

use std::{env, fs, path::Path};

include!("src/product_number/rules.rs");

/// Where the maintainer keeps the number, relative to the workspace root (git-ignored).
const FILE: &str = "data/fints/product-registration.txt";

fn main() {
    println!("cargo::rerun-if-changed=build.rs");
    println!("cargo::rerun-if-changed=src/product_number/rules.rs");
    println!("cargo::rerun-if-env-changed={VARIABLE}");

    let manifest = env::var("CARGO_MANIFEST_DIR").expect("cargo sets CARGO_MANIFEST_DIR");
    let root = Path::new(&manifest).join("../..");
    let file = root.join(FILE);
    // Cargo reruns a script on every build when a watched path is missing, so watch the
    // deepest folder that exists; a clone without `data/` watches nothing.
    if let Some(existing) = file.ancestors().take(3).find(|path| path.exists()) {
        println!("cargo::rerun-if-changed={}", existing.display());
    }

    let variable = env::var(VARIABLE).ok();
    let from_file = fs::read_to_string(&file).ok();
    let number = match resolve(variable.as_deref(), from_file.as_deref()) {
        Ok(number) => number,
        Err(message) => panic!("{message}"),
    };
    // Only where the variable is set (the release workflow), so local builds stay quiet.
    if variable.is_some() {
        let state = if number.is_some() { "embedded" } else { "not embedded, the variable is empty" };
        println!("cargo::warning=FinTS product number: {state}");
    }

    let notice = notice_for(number.is_some());
    let masked = match number {
        Some(number) => format!("Some(&{:?})", mask(number.as_bytes())),
        None => "None".to_owned(),
    };
    let out = env::var("OUT_DIR").expect("cargo sets OUT_DIR");
    // `#[used]` keeps the notice in the binary although nothing reads it.
    let generated =
        format!("const MASKED: Option<&[u8]> = {masked};\n#[used]\nstatic NOTICE_IN_BINARY: &str = {notice:?};\n");
    fs::write(Path::new(&out).join("product_number.rs"), generated).expect("OUT_DIR is writable");
}
