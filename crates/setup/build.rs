use std::path::{Path, PathBuf};

fn main() {
    println!("cargo:rerun-if-changed=../shell/res");
    println!("cargo:rerun-if-env-changed=BALAM_SETUP_PAYLOAD");
    println!("cargo:rustc-check-cfg=cfg(has_embedded_payload)");

    let out_dir = PathBuf::from(std::env::var_os("OUT_DIR").expect("OUT_DIR"));
    let dst = out_dir.join("payload.zip");

    if let Ok(payload_path) = std::env::var("BALAM_SETUP_PAYLOAD") {
        let p = Path::new(&payload_path);
        println!("cargo:rerun-if-changed={}", p.display());
        if p.is_file() {
            std::fs::copy(p, &dst).expect("copy BALAM_SETUP_PAYLOAD to OUT_DIR/payload.zip");
            println!("cargo:rustc-cfg=has_embedded_payload");
        } else {
            panic!("BALAM_SETUP_PAYLOAD does not exist: {}", p.display());
        }
    } else {
        // Clean dev/test build without embedded bundle so `cargo test --workspace --locked` always passes.
        std::fs::write(&dst, b"").expect("write empty placeholder payload");
    }

    let mut r = winresource::WindowsResource::new();
    r.set_icon("../shell/res/smooth.ico")
        .set_manifest_file("../shell/res/smooth.manifest")
        .set("ProductName", "Balam Shell Setup")
        .set("FileDescription", "Balam Shell — Liquid Glass Installer for Windows 11")
        .set("CompanyName", "BanBalam & Smooth contributors")
        .set("OriginalFilename", "BalamShell-Setup-x64.exe")
        .set("InternalName", "balam-setup")
        .set("LegalCopyright", "BanBalam & Smooth contributors, GPL-3.0");
    if let Err(e) = r.compile() {
        println!("cargo:warning=no icon: {e}");
    }
}
