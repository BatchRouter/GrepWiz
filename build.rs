fn main() {
    println!("cargo:rerun-if-changed=assets/grepwiz.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        for binary in ["gwz", "grepwiz", "grepwiz-desktop"] {
            winresource::WindowsResource::new()
                .set_icon("assets/grepwiz.ico")
                .set("CompanyName", "BatchRouter")
                .set("ProductName", "GrepWiz")
                .set(
                    "FileDescription",
                    "File content search and replacement previews",
                )
                .set("OriginalFilename", &format!("{binary}.exe"))
                .compile_for(binary)
                .expect("compile the GrepWiz Windows icon resource");
        }
    }
}
