//! Gives the Windows executable the Froxel icon, and the browser version a
//! stack.

fn main() {
    println!("cargo:rerun-if-changed=packaging/icons/froxel.ico");
    #[cfg(windows)]
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("packaging/icons/froxel.ico");
        res.compile().expect("embed the Windows icon");
    }
    // A thread has 8 MB on the desktop; a wasm module has 1 MB unless it asks.
    if std::env::var("CARGO_CFG_TARGET_ARCH").as_deref() == Ok("wasm32") {
        println!("cargo:rustc-link-arg-bins=-zstack-size=16777216");
    }
}
