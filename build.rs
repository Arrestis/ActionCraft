// Embeds the app icon and version info into the Windows .exe. Does nothing on other platforms.
fn main() {
    println!("cargo:rerun-if-changed=assets/icon.ico");
    // rerun whenever the code changes (that's when the .exe gets rebuilt), so a locked one is freed
    println!("cargo:rerun-if-changed=src");
    #[cfg(windows)]
    free_locked_exe();
    // Hybrid laptops (NVIDIA Optimus / AMD PowerXpress): these two exported values tell the graphics
    // driver to run ActionCraft on the discrete GPU instead of the integrated one.
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") && std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        println!("cargo:rustc-link-arg-bins=/EXPORT:NvOptimusEnablement");
        println!("cargo:rustc-link-arg-bins=/EXPORT:AmdPowerXpressRequestHighPerformance");
    }
    #[cfg(windows)]
    {
        let target_os = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
        let icon = std::path::Path::new("assets/icon.ico");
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

/// Windows won't let the linker overwrite an .exe that is still running (ActionCraft left open while
/// a new build is made), but it does allow renaming it. So if the old one is in use, move it aside
/// to `actioncraft.old-<time>.exe` (the open window keeps working), and tidy up older ones that are
/// no longer running.
#[cfg(windows)]
fn free_locked_exe() {
    let Ok(out) = std::env::var("OUT_DIR") else { return };
    // OUT_DIR = <target>/<profile>/build/<pkg>-<hash>/out
    let Some(dir) = std::path::Path::new(&out).ancestors().nth(3) else { return };
    // the linker writes deps/actioncraft.exe and cargo hard-links it to <profile>/actioncraft.exe:
    // a running copy locks both names, so both are checked
    for d in [dir.to_path_buf(), dir.join("deps")] {
        let exe = d.join("actioncraft.exe");
        if let Ok(entries) = std::fs::read_dir(&d) {
            for e in entries.flatten() {
                let name = e.file_name().to_string_lossy().to_string();
                if name.starts_with("actioncraft.old-") && name.ends_with(".exe") {
                    let _ = std::fs::remove_file(e.path()); // fails quietly while it's still running
                }
            }
        }
        if exe.exists() && std::fs::OpenOptions::new().write(true).open(&exe).is_err() {
            let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|t| t.as_nanos()).unwrap_or(0);
            let aside = d.join(format!("actioncraft.old-{stamp}.exe"));
            match std::fs::rename(&exe, &aside) {
                Ok(()) => println!("cargo:warning=ActionCraft was still open, so its old program file was moved aside to {}", aside.display()),
                Err(e) => println!("cargo:warning=ActionCraft is still open and its program file couldn't be moved aside ({e}); close it and build again"),
            }
        }
    }
}
