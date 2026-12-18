//! Puts the project's icon (`../lm24-app/icon/opentdlm.ico`, this project's own drawing) into
//! `OpenTDLM-Setup.exe`, so the downloaded setup and the uninstaller show it.

fn main() {
    println!("cargo:rerun-if-changed=../lm24-app/icon/opentdlm.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut res = winresource::WindowsResource::new();
        res.set_icon_with_id("../lm24-app/icon/opentdlm.ico", "1");
        if let Err(e) = res.compile() {
            // Without the Windows SDK resource compiler the setup still builds, without an icon.
            println!("cargo:warning=icon not added to the .exe: {e}");
        }
    }
}
