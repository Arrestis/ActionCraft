// Embeds the app icon and version info into the Windows .exe. Does nothing on other platforms.
fn main() {
    println!("cargo:rerun-if-changed=packaging/icons/actioncraft.ico");
    #[cfg(windows)]
    {
        let target_os = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
        let icon = std::path::Path::new("packaging/icons/actioncraft.ico");
        if target_os == "windows" && icon.exists() {
            let mut res = winresource::WindowsResource::new();
            res.set_icon(icon.to_str().unwrap())
                .set("ProductName", "ActionCraft")
                .set("FileDescription", "ActionCraft - action figure maker for 3D printing")
                .set("LegalCopyright", "GPL-3.0-or-later, ActionCraft contributors");
            if let Err(e) = res.compile() {
                // a missing resource compiler shouldn't stop the build; the exe just has no icon
                println!("cargo:warning=could not embed the Windows icon: {e}");
            }
        }
    }
}
