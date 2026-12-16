//! The data of screen 1 (*Video Options*).
//!
//! The engine has the original rule (the list of modes is that of the chosen adapter, up to `0x40`)
//! but cannot query the machine. This module is the host:
//!
//! | What | From where | The original |
//! |---|---|---|
//! | The adapters | the adapter used by wgpu (`RenderAdapterInfo`) | `enum.dll` (Glide +
//! DirectDraw) |
//! | The modes | the modes of the main monitor | the DirectDraw modes |

use bevy::prelude::*;
use bevy::window::{Monitor, PrimaryMonitor, PrimaryWindow};
use lm24_engine::frontend::{self, DisplayMode, Options, MODE_MAXIMUM};
use lm24_engine::video::Resolution;

use crate::menus::AppMenus;
use crate::Game;

/// A video adapter and its modes (in the original, an entry of `0x3238` bytes).
#[derive(Debug, Clone, PartialEq)]
pub struct VideoAdapter {
    pub name: String,
    pub modes: Vec<Resolution>,
}

/// The monitor modes as the list of screen 1: without repeats (winit gives one per refresh rate and
/// bit depth).
pub fn monitor_modes(sizes: impl IntoIterator<Item = (u32, u32)>) -> Vec<Resolution> {
    let mut modes: Vec<Resolution> = sizes
        .into_iter()
        .map(|(l, a)| Resolution::new(l, a))
        .filter(|r| r.is_valid())
        .collect();
    modes.sort_by_key(|r| (r.width, r.height));
    modes.dedup();
    modes.truncate(MODE_MAXIMUM);
    modes
}

/// The initial mode of an adapter: the requested one (`LM24_RES`) if it is in the list; else the
/// size of the main monitor (improvement); else the 1st `800×600` (the original's default), else
/// the 1st one.
pub fn initial_mode(modes: &[Resolution], request: Option<Resolution>) -> usize {
    initial_mode_with_monitor(modes, request, monitor_size())
}

/// [`initial_mode`] with the given monitor size (tests have no monitor).
pub fn initial_mode_with_monitor(modes: &[Resolution], request: Option<Resolution>, monitor: Option<Resolution>) -> usize {
    let position = |r: Resolution| modes.iter().position(|m| *m == r);
    request
        .and_then(position)
        .or_else(|| monitor.and_then(position))
        .or_else(|| position(Resolution::new(800, 600)))
        .unwrap_or(0)
}

/// The physical size of the main monitor, if known yet.
pub fn monitor_size() -> Option<Resolution> {
    MONITOR.get().map(|&(w, h)| Resolution::new(w, h))
}

/// The state of screen 1 on the app side (a Bevy resource).
#[derive(Resource, Debug, Clone, Default)]
pub struct MenuVideo {
    /// The adapters and the modes of each one.
    pub adapters: Vec<VideoAdapter>,
    /// The current mode of each adapter (in the original, `+0x3254 + adapter×0x3238`).
    pub current_mode: Vec<usize>,
    /// The adapter whose modes are in `Options` (to notice the change).
    pub adapter: usize,
    /// The screen of the previous frame (to notice entering and leaving screen 1).
    pub screen: u8,
    /// The resolution and display mode on entering screen 1 (`None` outside it).
    pub to_enter: Option<(Resolution, DisplayMode)>,
    /// How many times the mode list was rebuilt (for tests and the log).
    pub swaps: u32,
}

impl MenuVideo {
    /// With a list of adapters: the current mode of each one is the [`initial_mode`].
    pub fn with(adapters: Vec<VideoAdapter>, request: Option<Resolution>) -> Self {
        let current_mode = adapters
            .iter()
            .map(|a| initial_mode(&a.modes, request))
            .collect();
        Self {
            adapters,
            current_mode,
            ..Default::default()
        }
    }

    /// Fills `Options` (start-up): the names, and the modes and mode of the chosen adapter.
    pub fn fill(&mut self, o: &mut Options) {
        if self.adapters.is_empty() {
            return;
        }
        o.adapters = self.adapters.iter().map(|a| a.name.clone()).collect();
        o.adapter = o.adapter.min(self.adapters.len() - 1);
        self.put_modes(o);
    }

    /// After the profile sets `mode` (`lemans.ini`): it becomes the current mode of the chosen
    /// adapter.
    pub fn after_profile(&mut self, o: &mut Options) {
        if self.adapters.is_empty() {
            return;
        }
        if o.adapter != self.adapter {
            self.put_modes(o);
            return;
        }
        o.mode = o.mode.min(o.mode_list().len().saturating_sub(1));
        o.video.resolution = o.resolution();
        self.current_mode[self.adapter] = o.mode;
    }

    /// Every frame: if the adapter changed, rebuilds the list and sets the current mode of the new
    /// adapter.
    pub fn sync(&mut self, o: &mut Options) -> bool {
        if self.adapters.is_empty() {
            return false;
        }
        if o.adapter != self.adapter && o.adapter < self.adapters.len() {
            self.put_modes(o);
            self.swaps += 1;
            return true;
        }
        if let Some(m) = self.current_mode.get_mut(self.adapter) {
            *m = o.mode;
        }
        false
    }

    fn put_modes(&mut self, o: &mut Options) {
        self.adapter = o.adapter;
        let a = &self.adapters[o.adapter];
        o.modes = a.modes.iter().take(MODE_MAXIMUM).copied().collect();
        o.mode = self.current_mode[o.adapter].min(o.mode_list().len().saturating_sub(1));
        o.video.resolution = o.resolution();
    }

    /// Entering and leaving screen 1. Returns the resolution and display mode to apply to the
    /// window when leaving with another mode or display mode.
    pub fn screen_step(&mut self, screen: u8, o: &Options) -> Option<(Resolution, DisplayMode)> {
        let before = std::mem::replace(&mut self.screen, screen);
        let now = (o.resolution(), o.display_mode);
        if screen == frontend::VIDEO_OPTIONS && before != frontend::VIDEO_OPTIONS {
            self.to_enter = Some(now);
            return None;
        }
        if before == frontend::VIDEO_OPTIONS && screen != frontend::VIDEO_OPTIONS {
            let input = self.to_enter.take();
            if input != Some(now) {
                return Some(now);
            }
        }
        None
    }
}

/// The `LM24_RES` request as a resolution (only the form `<W>x<H>`).
pub fn requested_resolution() -> Option<Resolution> {
    let v = std::env::var("LM24_RES").ok()?;
    let (l, a) = v.trim().split_once(['x', 'X'])?;
    Some(Resolution::new(
        l.trim().parse().ok()?,
        a.trim().parse().ok()?,
    ))
}

/// The machine's list (start-up, outside tests): the wgpu adapter and the modes of the main
/// monitor.
pub fn from_machine(
    adapter: Option<&bevy::render::renderer::RenderAdapterInfo>,
    monitores: &Query<&Monitor, With<PrimaryMonitor>>,
) -> Vec<VideoAdapter> {
    let monitor = monitores.iter().next();
    if let Some(m) = monitor {
        let _ = MONITOR.set((m.physical_width, m.physical_height));
        let _ = VIDEO_MODES.set(m.video_modes.clone());
    }
    let modes = monitor
        .map(|m| {
            monitor_modes(
                m.video_modes
                    .iter()
                    .map(|v| (v.physical_size.x, v.physical_size.y)),
            )
        })
        .unwrap_or_default();
    println!(
        "frontend: adapter {:?}; monitor {:?} with {} video modes ({} different sizes)",
        adapter.map(|a| a.name.as_str()),
        monitor.and_then(|m| m.name.as_deref()),
        monitor.map(|m| m.video_modes.len()).unwrap_or(0),
        modes.len()
    );
    match adapter {
        Some(a) if !modes.is_empty() => vec![VideoAdapter {
            name: a.name.clone(),
            modes,
        }],
        _ => Vec::new(),
    }
}

/// Sets the window to `r` physical pixels (with Windows scaling, a logical size would not be the
/// requested one), in the display mode `mode` (improvement): a window with borders, a window
/// without borders of that size centred on the monitor (at the monitor's resolution it covers
/// it all), or exclusive full screen in the monitor's video mode of that size (the one with the
/// highest refresh rate; without one, the current mode).
pub fn apply_resolution(j: &mut Window, r: Resolution, mode: DisplayMode) {
    use bevy::window::{MonitorSelection, VideoModeSelection, WindowMode, WindowPosition};
    j.resolution.set_physical_resolution(r.width, r.height);
    j.title = format!("Open TDLM ({}x{})", r.width, r.height);
    j.decorations = mode != DisplayMode::Borderless;
    if mode == DisplayMode::Borderless {
        j.position = WindowPosition::Centered(MonitorSelection::Current);
    }
    j.mode = match mode {
        DisplayMode::Windowed | DisplayMode::Borderless => WindowMode::Windowed,
        DisplayMode::Fullscreen => WindowMode::Fullscreen(
            MonitorSelection::Current,
            video_mode_for(r).map_or(VideoModeSelection::Current, VideoModeSelection::Specific),
        ),
    };
}

/// The display mode of a window (from its `WindowMode`).
pub fn window_display_mode(j: &Window) -> DisplayMode {
    match j.mode {
        bevy::window::WindowMode::Windowed if !j.decorations => DisplayMode::Borderless,
        bevy::window::WindowMode::Windowed => DisplayMode::Windowed,
        bevy::window::WindowMode::BorderlessFullscreen(_) => DisplayMode::Borderless,
        bevy::window::WindowMode::Fullscreen(..) => DisplayMode::Fullscreen,
    }
}

/// The monitor's video mode of size `r` with the highest refresh rate.
fn video_mode_for(r: Resolution) -> Option<bevy::window::VideoMode> {
    VIDEO_MODES
        .get()?
        .iter()
        .filter(|v| v.physical_size.x == r.width && v.physical_size.y == r.height)
        .max_by_key(|v| (v.refresh_rate_millihertz, v.bit_depth))
        .copied()
}

/// The video modes of the main monitor (for exclusive full screen).
static VIDEO_MODES: std::sync::OnceLock<Vec<bevy::window::VideoMode>> = std::sync::OnceLock::new();

/// The physical size of the main monitor (read at start-up, in [`from_machine`]).
static MONITOR: std::sync::OnceLock<(u32, u32)> = std::sync::OnceLock::new();

/// The system of screen 1 (after `frontend_step`): rebuilds the list when the adapter changes and
/// applies the resolution on leaving.
pub fn video_per_frame(
    frontend: Option<ResMut<AppMenus>>,
    video: Option<ResMut<MenuVideo>>,
    mut game: ResMut<Game>,
    mut windows: Query<&mut Window, With<PrimaryWindow>>,
    monitores: Query<&Monitor, With<PrimaryMonitor>>,
    mut applied: Local<Option<(Resolution, DisplayMode)>>,
) {
    // The monitor may appear after start-up: without its size the window would never go full
    // screen.
    if let Some(m) = monitores.iter().next() {
        let _ = MONITOR.set((m.physical_width, m.physical_height));
        let _ = VIDEO_MODES.set(m.video_modes.clone());
    }
    let (Some(mut frontend), Some(mut video)) = (frontend, video) else {
        return;
    };
    let menus = &mut frontend.0.menus;
    if video.sync(&mut menus.options) {
        println!(
            "frontend: adapter {} ({}) — {} modes, mode {} = {}x{}",
            menus.options.adapter,
            menus
                .options
                .adapters
                .get(menus.options.adapter)
                .map(String::as_str)
                .unwrap_or("?"),
            menus.options.modes.len(),
            menus.options.mode,
            menus.options.resolution().width,
            menus.options.resolution().height
        );
    }
    if let Some((r, mode)) = video.screen_step(menus.screen, &menus.options) {
        game.video.resolution = r;
        match windows.iter_mut().next() {
            Some(mut j) => {
                apply_resolution(&mut j, r, mode);
                println!(
                    "frontend: leaving screen 1 — the window goes to {}x{} ({:?})",
                    r.width, r.height, mode
                );
            }
            None => println!(
                "frontend: leaving screen 1 — mode {}x{} (no window)",
                r.width, r.height
            ),
        }
        *applied = Some((r, mode));
    }
    // Safety net: outside screen 1 the window must have the chosen resolution.
    if menus.screen != frontend::VIDEO_OPTIONS {
        let want = menus.options.resolution();
        let mode = menus.options.display_mode;
        if want.is_valid() && *applied != Some((want, mode)) {
            if let Some(mut j) = windows.iter_mut().next() {
                if (
                    j.resolution.physical_width(),
                    j.resolution.physical_height(),
                ) != (want.width, want.height)
                    || window_display_mode(&j) != mode
                {
                    apply_resolution(&mut j, want, mode);
                    println!(
                        "frontend: the window goes to {}x{} ({:?}, menu choice)",
                        want.width, want.height, mode
                    );
                }
                j.title = format!(
                    "Open TDLM ({}x{})",
                    j.resolution.physical_width(),
                    j.resolution.physical_height()
                );
                game.video.resolution = want;
                *applied = Some((want, mode));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn r(l: u32, a: u32) -> Resolution {
        Resolution::new(l, a)
    }

    #[test]
    fn monitor_modes_are_single_per_order_and_until_64() {
        let m = monitor_modes([(1024, 768), (800, 600), (1024, 768), (640, 480), (800, 600)]);
        assert_eq!(m, vec![r(640, 480), r(800, 600), r(1024, 768)]);
        let many = monitor_modes((0..100).map(|i| (640 + i, 480)));
        assert_eq!(many.len(), MODE_MAXIMUM);
        assert_eq!(many[0], r(640, 480));
        assert!(
            monitor_modes([(0, 0)]).is_empty(),
            "an invalid size is dropped"
        );
    }

    #[test]
    fn initial_mode_is_the_request_else_800x600_else_0() {
        let modes = [r(640, 480), r(800, 600), r(1920, 1080)];
        assert_eq!(initial_mode_with_monitor(&modes, None, None), 1, "the original default");
        assert_eq!(initial_mode_with_monitor(&modes, Some(r(1920, 1080)), None), 2, "LM24_RES");
        assert_eq!(initial_mode_with_monitor(&modes, Some(r(1234, 567)), None), 1, "request outside the list");
        assert_eq!(initial_mode_with_monitor(&[r(1024, 768), r(1280, 720)], None, None), 0);
        assert_eq!(initial_mode_with_monitor(&[], None, None), 0);
    }

    #[test]
    fn initial_mode_prefers_the_monitor_size() {
        let modes = [r(640, 480), r(800, 600), r(1920, 1080)];
        let monitor = Some(r(1920, 1080));
        assert_eq!(initial_mode_with_monitor(&modes, None, monitor), 2);
        assert_eq!(initial_mode_with_monitor(&modes, Some(r(640, 480)), monitor), 0, "LM24_RES wins");
        assert_eq!(initial_mode_with_monitor(&modes, None, Some(r(2560, 1440))), 1, "outside the list: 800x600");
    }

    #[test]
    fn exit_from_screen_1_only_applies_if_mode_changed() {
        let mut v = MenuVideo::with(
            vec![VideoAdapter {
                name: "A".into(),
                modes: vec![r(640, 480), r(800, 600)],
            }],
            None,
        );
        let mut o = Options::default();
        v.fill(&mut o);
        assert_eq!((o.mode, o.resolution()), (1, r(800, 600)));
        assert_eq!(v.screen_step(frontend::VIDEO_OPTIONS, &o), None);
        assert_eq!(
            v.screen_step(frontend::OPTIONS, &o),
            None,
            "without a change it does not apply"
        );
        v.screen_step(frontend::VIDEO_OPTIONS, &o);
        assert!(o.cycle_resolution(-1));
        assert_eq!(v.screen_step(frontend::OPTIONS, &o), Some((r(640, 480), DisplayMode::Windowed)));
        // Changing only the display mode also applies.
        v.screen_step(frontend::VIDEO_OPTIONS, &o);
        assert!(o.cycle_display_mode(2));
        assert_eq!(v.screen_step(frontend::OPTIONS, &o), Some((r(640, 480), DisplayMode::Fullscreen)));
    }
}
