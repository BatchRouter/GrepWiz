fn main() {
    println!("cargo:rerun-if-changed=assets/grepwiz.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        winresource::WindowsResource::new()
            .set_icon("assets/grepwiz.ico")
            .set("CompanyName", "BatchRouter")
            .set("ProductName", "GrepWiz")
            .set(
                "FileDescription",
                "File content search and replacement previews",
            )
            .set("OriginalFilename", "grepwiz.exe")
            .compile_for("grepwiz")
            .expect("compile the GrepWiz Windows icon resource");
    }
}
