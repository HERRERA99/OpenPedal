//! Embeds version information into `openpedal.exe` on Windows: the product
//! name and version are what code signing checks (docs/release/code-signing-policy.md).

fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("../../assets/icons/openpedal.ico")
            .set("ProductName", "OpenPedal")
            .set("FileDescription", "OpenPedal command-line tool")
            .set("LegalCopyright", "MIT OR Apache-2.0");
        // A missing resource compiler must not break the build.
        if let Err(e) = res.compile() {
            println!("cargo:warning=version info not embedded: {e}");
        }
    }
}
