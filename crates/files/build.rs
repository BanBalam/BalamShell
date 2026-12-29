fn main() {
    println!("cargo:rerun-if-changed=../shell/res");
    let mut r = winresource::WindowsResource::new();
    r.set_icon("../shell/res/balam.ico")
        .set_manifest_file("../shell/res/balam.manifest")
        .set("ProductName", "Balam Files")
        .set("FileDescription", "Balam Files — Liquid Glass File Manager for Windows 11")
        .set("CompanyName", "BanBalam")
        .set("OriginalFilename", "balam-files.exe")
        .set("InternalName", "balam-files")
        .set("LegalCopyright", "BanBalam, GPL-3.0");
    if let Err(e) = r.compile() {
        println!("cargo:warning=no icon: {e}");
    }
}
