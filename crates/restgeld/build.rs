//! Windows only (design D13): puts the icon into restgeld.exe and gives its main thread the stack
//! size it has on Linux. For every other target this does nothing.

fn main() {
    println!("cargo::rerun-if-changed=build.rs");
    println!("cargo::rerun-if-changed=windows");

    // `NotWindows` for other targets; on Windows a missing resource compiler fails the build.
    if let Err(e) = embed_resource::compile("windows/restgeld.rc", embed_resource::ParamsIncludeDirs(["windows"]))
        .manifest_required()
    {
        panic!("cannot embed the Windows icon: {e}");
    }

    let target = |key: &str, value: &str| std::env::var(key).is_ok_and(|v| v == value);
    if target("CARGO_CFG_TARGET_OS", "windows") && target("CARGO_CFG_TARGET_ENV", "msvc") {
        // Windows gives the main thread 1 MiB, Linux 8 MiB; GPUI lays out on the main thread.
        println!("cargo::rustc-link-arg-bins=/STACK:8388608");
    }
}
