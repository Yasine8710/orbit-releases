//! Embeds the release build of the app (and Orbit's icon) into the installer. A build without it still compiles (an empty payload),
//! so `cargo build --workspace` keeps working; the installer then refuses to install and says why.
use std::path::PathBuf;

fn main() {
    // The installer shows Orbit's icon too.
    println!("cargo:rerun-if-changed=../../ui/assets/icon.ico");
    #[cfg(windows)]
    winresource::WindowsResource::new()
        .set_icon("../../ui/assets/icon.ico")
        .compile()
        .expect("embed the setup icon");
    let out = PathBuf::from(std::env::var("OUT_DIR").unwrap()).join("orbit.exe");
    let app = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap())
        .join("../../target/release/orbit.exe");
    println!("cargo:rerun-if-changed={}", app.display());
    match std::fs::copy(&app, &out) {
        Ok(_) => {}
        Err(_) => std::fs::write(&out, []).unwrap(),
    }
}
