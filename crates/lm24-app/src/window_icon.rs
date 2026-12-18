//! **The window icon**: the project's icon ("24h", `crates/lm24-app/icon/opentdlm.ico`), which
//! `build.rs` puts into the `.exe` as resource 1. Explorer and the shortcuts show it from there; the
//! winit window does not pick it up by itself, so it is given here (`WM_SETICON`, large and small).
//!
//! The icon is this project's own drawing (made by `tools/icon/make_icon.py`); it does not come from
//! the game.

use bevy::prelude::*;
use bevy::window::{PrimaryWindow, RawHandleWrapper};

/// Adds the system that gives the primary window its icon.
pub fn plugin(app: &mut App) {
    app.add_systems(Update, set_icon.run_if(not(resource_exists::<IconSet>)));
}

/// Present once the icon was given (or could not be): the system then stops running.
#[derive(Resource)]
struct IconSet;

fn set_icon(mut commands: Commands, windows: Query<&RawHandleWrapper, With<PrimaryWindow>>) {
    // The window's handle appears a few frames after start.
    let Ok(handle) = windows.single() else { return };
    match platform::set(handle) {
        Ok(()) => info!("window icon: resource 1 of the .exe"),
        Err(e) => warn!("window icon: {e}"),
    }
    commands.insert_resource(IconSet);
}

#[cfg(windows)]
mod platform {
    use bevy::window::RawHandleWrapper;
    use raw_window_handle::RawWindowHandle;
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetSystemMetrics, LoadImageW, PostMessageW, ICON_BIG, ICON_SMALL, IMAGE_ICON, LR_DEFAULTCOLOR, SM_CXICON,
        SM_CXSMICON, WM_SETICON,
    };

    pub fn set(handle: &RawHandleWrapper) -> Result<(), String> {
        let RawWindowHandle::Win32(w) = handle.get_window_handle() else {
            return Err("not a Win32 window".into());
        };
        let hwnd = w.hwnd.get() as windows_sys::Win32::Foundation::HWND;
        // SAFETY: `GetModuleHandleW(null)` is this `.exe`; resource 1 is asked for by number
        // (`MAKEINTRESOURCE(1)`); `hwnd` is the live window of this process. The icons stay alive
        // while the window lives (the window does not copy them), so they are not destroyed.
        // `PostMessageW`, not `SendMessageW`: this system runs on a Bevy worker thread while the window
        // belongs to the main thread, which waits for the frame to end. `SendMessageW` waited for its
        // reply and the two threads waited for each other: the game froze at startup.
        unsafe {
            let exe = GetModuleHandleW(std::ptr::null());
            let load = |side: i32| LoadImageW(exe, 1 as *const u16, IMAGE_ICON, side, side, LR_DEFAULTCOLOR);
            let large = load(GetSystemMetrics(SM_CXICON));
            let small = load(GetSystemMetrics(SM_CXSMICON));
            if large.is_null() && small.is_null() {
                return Err("the .exe has no resource 1 (did build.rs not add it?)".into());
            }
            if !large.is_null() {
                PostMessageW(hwnd, WM_SETICON, ICON_BIG as usize, large as isize);
            }
            if !small.is_null() {
                PostMessageW(hwnd, WM_SETICON, ICON_SMALL as usize, small as isize);
            }
        }
        Ok(())
    }
}

#[cfg(not(windows))]
mod platform {
    pub fn set(_: &bevy::window::RawHandleWrapper) -> Result<(), String> {
        Err("only on Windows".into())
    }
}
