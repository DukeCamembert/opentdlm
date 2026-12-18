//! Puts the project's icon (`icon/opentdlm.ico`, this project's own drawing) into the `.exe` as
//! resource 1. `window_icon.rs` reads it from there for the window.

fn main() {
    println!("cargo:rerun-if-changed=icon/opentdlm.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut res = winresource::WindowsResource::new();
        res.set_icon_with_id("icon/opentdlm.ico", "1");
        if let Err(e) = res.compile() {
            // Without the Windows SDK resource compiler the game still builds, without an icon.
            println!("cargo:warning=icon not added to the .exe: {e}");
        }
    }
}
