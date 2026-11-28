//! Compiles the Slint UI, bundles the gettext translations in `i18n/` and,
//! on Windows, embeds the app icon and version info into the executable.

fn main() {
    let config = slint_build::CompilerConfiguration::new()
        .with_style("fluent".into())
        .with_bundled_translations("../../i18n")
        // Element metadata for `slint::testing::ElementHandle`, used by the
        // UI geometry tests. Release builds stay lean.
        .with_debug_info(std::env::var("PROFILE").as_deref() != Ok("release"));
    slint_build::compile_with_config("ui/app.slint", config).expect("Slint UI must compile");
    println!("cargo:rerun-if-changed=../../i18n");
    println!("cargo:rerun-if-changed=../../assets/icons/openpedal.ico");

    // `CARGO_CFG_TARGET_OS` is the *target*, so cross builds behave correctly.
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("../../assets/icons/openpedal.ico")
            .set("ProductName", "OpenPedal")
            .set("FileDescription", "OpenPedal - pedal configuration")
            .set("LegalCopyright", "MIT OR Apache-2.0");
        // A missing resource compiler must not break the build: the window
        // icon is still set at runtime from the Slint `icon` property.
        if let Err(e) = res.compile() {
            println!("cargo:warning=executable icon not embedded: {e}");
        }
    }
}
