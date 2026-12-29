fn main() {
    println!("cargo:rerun-if-changed=../shell/res");
    let mut r = winresource::WindowsResource::new();
    r.set_icon("../shell/res/balam.ico")
        .set_manifest_file("../shell/res/balam.manifest")
        .set("ProductName", "Balam Shell Launcher")
        .set("FileDescription", "Balam Shell — Instant-Start Watchdog & RAM Optimizer")
        .set("CompanyName", "BanBalam")
        .set("OriginalFilename", "balam-launcher.exe")
        .set("InternalName", "balam-launcher")
        .set("LegalCopyright", "BanBalam, GPL-3.0");
    if let Err(e) = r.compile() {
        println!("cargo:warning=no icon: {e}");
    }
}
