//! Embeds the icon and the version information in `xbolt.exe`: Windows
//! targets, optimized builds only (debug builds skip the resource compiler).

fn main() {
    const ICON: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../assets/icon.ico");
    println!("cargo:rerun-if-changed={ICON}");
    println!("cargo:rerun-if-changed=build.rs");
    let windows = std::env::var("CARGO_CFG_TARGET_OS").is_ok_and(|os| os == "windows");
    // PROFILE is only "debug" or "release"; custom profiles (release-no-lto)
    // are told apart by their optimization level.
    let optimized = std::env::var("OPT_LEVEL").is_ok_and(|l| l == "3");
    if !windows || !optimized {
        return;
    }
    // FileVersion and ProductVersion come from the package version.
    let mut res = winresource::WindowsResource::new();
    res.set_icon(ICON)
        .set("ProductName", "xbolt")
        .set("FileDescription", env!("CARGO_PKG_DESCRIPTION"))
        .set("InternalName", "xbolt")
        .set("OriginalFilename", "xbolt.exe")
        .set("LegalCopyright", env!("CARGO_PKG_LICENSE"))
        .set("CompanyName", "Thoughts-with-friends")
        .set_language(0x0409);
    if let Err(e) = res.compile() {
        eprintln!("embedding the Windows resources: {e}");
        std::process::exit(1);
    }
}
