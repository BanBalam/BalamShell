fn main() {
    println!("cargo:rerun-if-changed=../shell/res");
    let mut r = winresource::WindowsResource::new();
    r.set_icon("../shell/res/balam.ico")
        .set_manifest_file("../shell/res/balam.manifest")
        .set("ProductName", "Balam Boot")
        .set("FileDescription", "Balam Shell — Resilient Session Supervisor")
        .set("CompanyName", "BanBalam")
        .set("OriginalFilename", "balam-boot.exe")
        .set("InternalName", "balam-boot")
        .set("LegalCopyright", "BanBalam, GPL-3.0");
    if let Err(e) = r.compile() {
        println!("cargo:warning=no icon: {e}");
    }
}
