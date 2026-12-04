//! Embeds the icon and the version information in `xbolt.exe` (Windows only).

fn main() {
    const ICON: &str = "../../assets/icon.ico";
    println!("cargo:rerun-if-changed={ICON}");
    println!("cargo:rerun-if-changed=build.rs");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    // FileVersion and ProductVersion come from the package version.
    let mut res = winresource::WindowsResource::new();
    res.set_icon(ICON)
        .set("ProductName", "xbolt")
        .set("FileDescription", "xbolt: a translation tool for Bethesda game mods")
        .set("InternalName", "xbolt")
        .set("OriginalFilename", "xbolt.exe")
        .set("LegalCopyright", "MIT OR Apache-2.0")
        .set("CompanyName", "Thoughts-with-friends");
    #[expect(clippy::expect_used, reason = "a build script reports errors by panicking")]
    res.compile().expect("embedding the Windows resources");
}
