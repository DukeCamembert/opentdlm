//! The race music from a media app on the PC (Spotify, browser, VLC…): the *Media App* value of the
//! *Music Source* line (improvement over the original). The game does not play the sound: it
//! commands the player that Windows considers active, through the same controls as the ⏯ ⏭ keys
//! (`GlobalSystemMediaTransportControls`), and its volume in the volume mixer. Everything is local:
//! no account and no network.

use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use lm24_engine::cd_music::{CdMode, Stretch};

use crate::music::Reader;

/// How often the state of the app is read again.
const PERIOD: Duration = Duration::from_millis(300);
/// For how long, after a skip with the music paused, the app is paused again (some players start by
/// themselves).
const WATCH: Duration = Duration::from_secs(3);
/// The most that the end of the race waits for the app (pause and restore the volume).
const END_WAIT: Duration = Duration::from_millis(1500);

/// What the app says about itself.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AppState {
    /// The title of the song.
    pub title: Option<String>,
    /// The CD MODE that matches the app's repeat and shuffle.
    pub mode: Option<CdMode>,
    pub playing: bool,
}

/// The commands the thread gives the app (Windows, or a fake player in the tests).
trait Controls {
    /// Reads again the active app, its state and the volume of the new outputs.
    fn read(&mut self) -> AppState;
    fn play(&mut self);
    fn pause(&mut self);
    fn skip(&mut self, go_up: bool);
    fn mode(&mut self, mode: CdMode);
    /// 0..1.
    fn volume(&mut self, v: f32);
    fn restore_volume(&mut self);
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Request {
    Play,
    Pause,
    Skip(bool),
    Mode(CdMode),
    Volume(f32),
}

/// The command thread: handles the requests in order and reads the state. It ends (and pauses the
/// app) when the sender closes.
fn work(mut c: impl Controls, requests: Receiver<Request>, state: Arc<Mutex<AppState>>) {
    let mut want_play = false;
    let mut watch: Option<Instant> = None;
    *state.lock().unwrap() = c.read();
    loop {
        match requests.recv_timeout(PERIOD) {
            Ok(Request::Play) => {
                want_play = true;
                c.play();
            }
            Ok(Request::Pause) => {
                want_play = false;
                c.pause();
            }
            Ok(Request::Skip(go_up)) => {
                c.skip(go_up);
                if !want_play {
                    watch = Some(Instant::now());
                }
            }
            Ok(Request::Mode(m)) => c.mode(m),
            Ok(Request::Volume(v)) => c.volume(v),
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => break,
        }
        let e = c.read();
        if e.playing && !want_play && watch.is_some_and(|t| t.elapsed() < WATCH) {
            c.pause();
        }
        *state.lock().unwrap() = e;
    }
    c.pause();
    c.restore_volume();
}

/// The media app as the race's player. It has no numbered tracks: the app moves to the next song by
/// itself.
pub struct AppReader {
    /// `None` only during `Drop`.
    requests: Option<Sender<Request>>,
    state: Arc<Mutex<AppState>>,
    /// Signals that the thread ended.
    end: Mutex<Receiver<()>>,
}

impl AppReader {
    /// `create` already runs in the thread (the Windows objects stay there).
    fn with<C: Controls>(create: impl FnOnce() -> Option<C> + Send + 'static) -> Self {
        let (requests, receive) = channel();
        let (warn, end) = channel();
        let state = Arc::new(Mutex::new(AppState::default()));
        let shared = state.clone();
        std::thread::spawn(move || {
            if let Some(c) = create() {
                work(c, receive, shared);
            }
            let _ = warn.send(());
        });
        AppReader {
            requests: Some(requests),
            state,
            end: Mutex::new(end),
        }
    }

    fn request(&self, p: Request) {
        if let Some(t) = &self.requests {
            let _ = t.send(p);
        }
    }
}

impl Drop for AppReader {
    fn drop(&mut self) {
        self.requests = None;
        if let Ok(f) = self.end.lock() {
            let _ = f.recv_timeout(END_WAIT);
        }
    }
}

impl Reader for AppReader {
    fn strips(&self) -> Vec<u32> {
        Vec::new()
    }
    fn play(&mut self, _: Stretch) -> bool {
        false
    }
    fn playing_strip(&self) -> u32 {
        0
    }
    fn finished(&mut self) -> bool {
        false
    }
    fn start(&mut self) {
        self.request(Request::Play);
    }
    fn volume(&mut self, v: f32) {
        self.request(Request::Volume(v.clamp(0.0, 1.0)));
    }
    fn pause(&mut self) {
        self.request(Request::Pause);
    }
    fn continue_(&mut self) {
        self.request(Request::Play);
    }
    fn skip(&mut self, go_up: bool) -> bool {
        self.request(Request::Skip(go_up));
        true
    }
    fn change_mode(&mut self, mode: CdMode) {
        self.request(Request::Mode(mode));
    }
    fn mode(&self) -> Option<CdMode> {
        self.state.lock().ok()?.mode
    }
    fn title(&self) -> Option<String> {
        self.state.lock().ok()?.title.clone()
    }
    fn name(&self) -> String {
        "Windows multimedia app".into()
    }
}

/// The title as the game font can write it: capitals, like the other pause texts, and Latin-1 only.
fn title_to_pause(t: &str) -> Option<String> {
    let s: String = t
        .chars()
        .map(|c| match c {
            '‘' | '’' => '\'',
            '“' | '”' => '"',
            '–' | '—' => '-',
            c => c,
        })
        .flat_map(char::to_uppercase)
        .map(|c| if u32::from(c) < 256 { c } else { '?' })
        .filter(|c| !c.is_control())
        .collect();
    let s = s.trim();
    (!s.is_empty()).then(|| s.to_string())
}

/// Is the app `aumid` (the name it gives Windows) the one of the process with the executable `exe`?
fn and_the_app(aumid: &str, process_aumid: Option<&str>, exe: &str, shortcut: Option<&str>) -> bool {
    let family = |s: &str| s.split('!').next().unwrap_or("").to_lowercase();
    if let Some(p) = process_aumid {
        return family(p) == family(aumid);
    }
    let name = exe_name(exe);
    if name.is_empty() || aumid.contains('!') {
        return false;
    }
    if let Some(a) = shortcut {
        if exe_name(a).eq_ignore_ascii_case(&name) {
            return true;
        }
        let (a, exe) = (a.to_lowercase(), exe.to_lowercase());
        // Many different programs live in the Windows folder.
        return a
            .rfind('\\')
            .is_some_and(|f| exe.starts_with(&a[..=f]) && !a.contains(r"\windows\"));
    }
    let app = aumid.rsplit('\\').next().unwrap_or(aumid);
    app.split('.').next().is_some_and(|n| n.eq_ignore_ascii_case(&name))
}

/// `C:\x\brave.exe` → `brave`.
fn exe_name(path: &str) -> String {
    std::path::Path::new(path)
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default()
}

#[cfg(not(windows))]
pub fn open() -> Option<Box<dyn Reader>> {
    None
}

#[cfg(windows)]
pub fn open() -> Option<Box<dyn Reader>> {
    Some(Box::new(AppReader::with(from_windows::WindowApp::open)))
}

#[cfg(windows)]
mod from_windows {
    use super::*;
    use windows::core::{Interface, Result, HSTRING, PWSTR};
    use windows::Media::Control::{
        GlobalSystemMediaTransportControlsSession as Session,
        GlobalSystemMediaTransportControlsSessionManager as Manager,
        GlobalSystemMediaTransportControlsSessionPlaybackStatus as State,
    };
    use windows::Media::MediaPlaybackAutoRepeatMode as Repeat;
    use windows::Win32::Foundation::{CloseHandle, ERROR_SUCCESS, PROPERTYKEY};
    use windows::Win32::Media::Audio::{
        eRender, IAudioSessionControl2, IAudioSessionManager2, IMMDeviceEnumerator,
        ISimpleAudioVolume, MMDeviceEnumerator, DEVICE_STATE_ACTIVE,
    };
    use windows::Win32::Storage::Packaging::Appx::GetApplicationUserModelId;
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CoTaskMemFree, CLSCTX_ALL, COINIT_MULTITHREADED,
    };
    use windows::Win32::System::Threading::{
        OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32,
        PROCESS_QUERY_LIMITED_INFORMATION,
    };
    use windows::Win32::UI::Shell::{IShellItem2, SHCreateItemFromParsingName};

    /// `System.Link.TargetParsingPath`: the executable of a shortcut.
    const SHORTCUT_TARGET: PROPERTYKEY = PROPERTYKEY {
        fmtid: windows::core::GUID::from_u128(0xb9b4b3fc_2b51_4a42_b5d8_324146afcf25),
        pid: 2,
    };

    /// A sound output of the app in the mixer, with the volume it had before the game changed it.
    struct Output {
        id: String,
        volume: ISimpleAudioVolume,
        before: f32,
    }

    pub struct WindowApp {
        manager: Manager,
        session: Option<Session>,
        aumid: String,
        shortcut: Option<String>,
        outputs: Vec<Output>,
        target: Option<f32>,
        last_title: String,
    }

    impl WindowApp {
        pub fn open() -> Option<Self> {
            // SAFETY: this thread is ours and has not used COM yet.
            let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
            match Manager::RequestAsync().and_then(|o| o.join()) {
                Ok(manager) => Some(WindowApp {
                    manager,
                    session: None,
                    aumid: String::new(),
                    shortcut: None,
                    outputs: Vec::new(),
                    target: None,
                    last_title: String::new(),
                }),
                Err(e) => {
                    println!("music: Windows did not give the media controls: {e}");
                    None
                }
            }
        }

        /// Keeps the same app while it is open; otherwise, the one Windows gives as active.
        fn search(&mut self) {
            if self.session.is_some() {
                let still = self.manager.GetSessions().ok().and_then(|l| {
                    l.into_iter().find(|s| {
                        s.SourceAppUserModelId().is_ok_and(|i| i.to_string_lossy() == self.aumid)
                    })
                });
                if still.is_some() {
                    self.session = still;
                    return;
                }
                println!("music: the app '{}' closed", self.aumid);
                self.session = None;
                self.outputs.clear();
            }
            let Ok(s) = self.manager.GetCurrentSession() else {
                return;
            };
            let Ok(id) = s.SourceAppUserModelId() else {
                return;
            };
            self.aumid = id.to_string_lossy();
            self.shortcut = shortcut_exe(&self.aumid);
            println!(
                "music: app '{}' (exe {})",
                self.aumid,
                self.shortcut.as_deref().unwrap_or("?")
            );
            self.session = Some(s);
        }

        /// A command to the app; a refusal is logged.
        fn controller(
            &mut self,
            name: &str,
            f: impl FnOnce(&Session) -> Result<bool>,
        ) {
            let Some(s) = &self.session else {
                println!("music: {name}: no media app open");
                return;
            };
            match f(s) {
                Ok(true) => {}
                Ok(false) => println!("music: '{}' refused: {name}", self.aumid),
                Err(e) => println!("music: {name} failed: {e}"),
            }
        }

        /// Adds the new sound outputs of the app and sets the requested volume on them. The known
        /// ones stay as they are.
        fn new_outputs(&mut self) -> Result<()> {
            let Some(target) = self.target.filter(|_| self.session.is_some()) else {
                return Ok(());
            };
            // SAFETY: COM calls in a thread with COM open; the texts are ours and are freed here.
            unsafe {
                let e: IMMDeviceEnumerator =
                    CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
                let signs = e.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE)?;
                for i in 0..signs.GetCount()? {
                    let Ok(g) = signs
                        .Item(i)
                        .and_then(|p| p.Activate::<IAudioSessionManager2>(CLSCTX_ALL, None))
                    else {
                        continue;
                    };
                    let list = g.GetSessionEnumerator()?;
                    for k in 0..list.GetCount()? {
                        let c: IAudioSessionControl2 = list.GetSession(k)?.cast()?;
                        let id = text(c.GetSessionInstanceIdentifier()?);
                        if self.outputs.iter().any(|s| s.id == id) {
                            continue;
                        }
                        let Some((exe, aumid)) = c.GetProcessId().ok().and_then(process) else {
                            continue;
                        };
                        if !and_the_app(
                            &self.aumid,
                            aumid.as_deref(),
                            &exe,
                            self.shortcut.as_deref(),
                        ) {
                            continue;
                        }
                        let volume: ISimpleAudioVolume = c.cast()?;
                        let before = volume.GetMasterVolume()?;
                        volume.SetMasterVolume(target, std::ptr::null())?;
                        println!("music: volume of {}: {before:.2} -> {target:.2}", exe_name(&exe));
                        self.outputs.push(Output { id, volume, before });
                    }
                }
            }
            Ok(())
        }
    }

    impl Controls for WindowApp {
        fn read(&mut self) -> AppState {
            self.search();
            if let Err(e) = self.new_outputs() {
                println!("music: the Windows mixer failed: {e}");
            }
            let Some(s) = &self.session else {
                return AppState::default();
            };
            let info = s.GetPlaybackInfo().ok();
            let repeat = info
                .as_ref()
                .and_then(|i| i.AutoRepeatMode().ok()?.Value().ok());
            let random = info
                .as_ref()
                .and_then(|i| i.IsShuffleActive().ok()?.Value().ok());
            let p = s.TryGetMediaPropertiesAsync().and_then(|o| o.join()).ok();
            let title = p.as_ref().and_then(|p| p.Title().ok()).unwrap_or_default();
            let title = title.to_string_lossy();
            if title != self.last_title {
                let artist = p.and_then(|p| p.Artist().ok()).unwrap_or_default();
                println!("music: {} ({title} - {artist})", self.aumid);
                self.last_title.clone_from(&title);
            }
            AppState {
                title: title_to_pause(&title),
                mode: app_mode(repeat, random),
                playing: info
                    .and_then(|i| i.PlaybackStatus().ok())
                    .is_some_and(|e| e == State::Playing),
            }
        }
        fn play(&mut self) {
            self.controller("play", |s| s.TryPlayAsync()?.join());
        }
        fn pause(&mut self) {
            self.controller("pause", |s| s.TryPauseAsync()?.join());
        }
        fn skip(&mut self, go_up: bool) {
            if go_up {
                self.controller("next", |s| s.TrySkipNextAsync()?.join());
            } else {
                self.controller("previous", |s| s.TrySkipPreviousAsync()?.join());
            }
        }
        fn mode(&mut self, mode: CdMode) {
            let (repeat, random) = mode_controls(mode);
            // Tidal answers yes to these requests without obeying; only these flags say that it
            // does not accept them.
            let accept = self.session.as_ref().and_then(|s| {
                let c = s.GetPlaybackInfo().ok()?.Controls().ok()?;
                Some(c.IsRepeatEnabled().ok()? && c.IsShuffleEnabled().ok()?)
            });
            if accept == Some(false) {
                println!("music: '{}' says it does not accept the CD MODE", self.aumid);
            }
            self.controller("shuffle", |s| s.TryChangeShuffleActiveAsync(random)?.join());
            self.controller("repeat", |s| s.TryChangeAutoRepeatModeAsync(repeat)?.join());
        }
        fn volume(&mut self, v: f32) {
            self.target = Some(v);
            for s in &self.outputs {
                // SAFETY: the interface lives in the `Output`.
                let _ = unsafe { s.volume.SetMasterVolume(v, std::ptr::null()) };
            }
        }
        fn restore_volume(&mut self) {
            self.target = None;
            for s in self.outputs.drain(..) {
                // SAFETY: as above.
                let _ = unsafe { s.volume.SetMasterVolume(s.before, std::ptr::null()) };
            }
        }
    }

    /// The repeat and shuffle of each CD MODE.
    pub(super) fn mode_controls(mode: CdMode) -> (Repeat, bool) {
        match mode {
            CdMode::RepeatStrip => (Repeat::Track, false),
            CdMode::RepeatCd => (Repeat::List, false),
            CdMode::ToRandom => (Repeat::List, true),
        }
    }

    /// The CD MODE of the app; `None` if it does not say.
    pub(super) fn app_mode(repeat: Option<Repeat>, random: Option<bool>) -> Option<CdMode> {
        match (repeat, random) {
            (None, None) => None,
            (Some(Repeat::Track), _) => Some(CdMode::RepeatStrip),
            (_, Some(true)) => Some(CdMode::ToRandom),
            _ => Some(CdMode::RepeatCd),
        }
    }

    /// A text allocated by Windows.
    unsafe fn text(p: PWSTR) -> String {
        let s = p.to_string().unwrap_or_default();
        CoTaskMemFree(Some(p.0 as *const _));
        s
    }

    /// The executable of the app's Start menu shortcut (its name may not say it: Firefox's is a
    /// number).
    fn shortcut_exe(aumid: &str) -> Option<String> {
        let name = HSTRING::from(format!("shell:AppsFolder\\{aumid}"));
        // SAFETY: the name lives during the call; the returned text is freed.
        unsafe {
            let i: IShellItem2 = SHCreateItemFromParsingName(&name, None).ok()?;
            let exe = text(i.GetString(&SHORTCUT_TARGET).ok()?);
            (!exe.is_empty()).then_some(exe)
        }
    }

    /// The executable and (for a Store app) the app name of the process.
    fn process(pid: u32) -> Option<(String, Option<String>)> {
        // SAFETY: the sizes are those of the buffers and the process handle is closed.
        unsafe {
            let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
            let mut b = [0u16; 1024];
            let mut n = b.len() as u32;
            let exe = QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, PWSTR(b.as_mut_ptr()), &mut n)
                .is_ok()
                .then(|| String::from_utf16_lossy(&b[..n as usize]));
            let mut n = b.len() as u32;
            let aumid = (GetApplicationUserModelId(h, &mut n, Some(PWSTR(b.as_mut_ptr())))
                == ERROR_SUCCESS)
                .then(|| String::from_utf16_lossy(&b[..(n as usize).saturating_sub(1)]));
            let _ = CloseHandle(h);
            Some((exe?, aumid))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::music::{MusicState, RaceMusic, MusicRequest};

    #[derive(Clone, Default)]
    struct False(Arc<Mutex<(Vec<String>, AppState)>>);

    impl False {
        fn log(&self, s: impl Into<String>, playing: Option<bool>) {
            let mut g = self.0.lock().unwrap();
            g.0.push(s.into());
            g.1.playing = playing.unwrap_or(g.1.playing);
        }
        fn controls(&self) -> Vec<String> {
            self.0.lock().unwrap().0.clone()
        }
        fn wait(&self, n: usize) -> Vec<String> {
            let t = Instant::now();
            while self.controls().len() < n && t.elapsed() < Duration::from_secs(2) {
                std::thread::sleep(Duration::from_millis(5));
            }
            self.controls()
        }
    }

    impl Controls for False {
        fn read(&mut self) -> AppState {
            self.0.lock().unwrap().1.clone()
        }
        fn play(&mut self) {
            self.log("play", Some(true));
        }
        fn pause(&mut self) {
            self.log("pause", Some(false));
        }
        fn skip(&mut self, go_up: bool) {
            self.log(if go_up { "next" } else { "previous" }, Some(true));
        }
        fn mode(&mut self, mode: CdMode) {
            self.log(format!("{mode:?}"), None);
        }
        fn volume(&mut self, v: f32) {
            self.log(format!("volume {v}"), None);
        }
        fn restore_volume(&mut self) {
            self.log("restore", None);
        }
    }

    #[test]
    fn race_and_pause_drive_app() {
        let f = False::default();
        f.0.lock().unwrap().1.title = Some("TITULO".into());
        f.0.lock().unwrap().1.mode = Some(CdMode::RepeatCd);
        let g = f.clone();
        let l = AppReader::with(move || Some(g));
        let mut m = RaceMusic::with_reader(Some(Box::new(l)), 0.5, 1);
        m.music_pause = true;
        assert_eq!(f.wait(2), ["play", "volume 0.5"], "the start of the race does not change the mode");
        std::thread::sleep(Duration::from_millis(50));

        let mut e = MusicState::default();
        m.run_step(&mut e, true, &mut |_| unreachable!());
        assert_eq!(e.strip_text(0), "CD TRACK - TITULO");
        m.request(MusicRequest::OpenPause, &mut e);
        assert_eq!(e.mode, CdMode::RepeatCd, "the mode is the app's");
        m.request(MusicRequest::Strip { go_up: true }, &mut e);
        assert_eq!(f.wait(5)[2..], ["pause", "next", "pause"]);
        m.request(MusicRequest::Strip { go_up: false }, &mut e);
        assert_eq!(f.wait(7)[5..], ["previous", "pause"]);
        m.request(MusicRequest::Mode { go_up: true }, &mut e);
        m.request(MusicRequest::Volume(40), &mut e);
        m.request(MusicRequest::ClosePause, &mut e);
        assert_eq!(f.wait(10)[7..], ["ToRandom", "volume 0.4", "play"]);
        drop(m);
        assert_eq!(f.controls()[10..], ["pause", "restore"]);
    }

    #[test]
    fn without_windows_race_controls_follows_without_music() {
        let l = AppReader::with(|| None::<False>);
        let mut m = RaceMusic::with_reader(Some(Box::new(l)), 0.5, 1);
        let mut e = MusicState::default();
        m.request(MusicRequest::Strip { go_up: true }, &mut e);
        m.run_step(&mut e, true, &mut |_| unreachable!());
        assert_eq!(e.title, None);
    }

    #[test]
    fn title_writes_if_with_game_letter() {
        let t = |s| title_to_pause(s);
        assert_eq!(t("Don’t Stop — São").as_deref(), Some("DON'T STOP - SÃO"));
        assert_eq!(t("夜 a").as_deref(), Some("? A"));
        assert_eq!(t("  "), None);
    }

    #[test]
    fn app_finds_if_by_process() {
        let spotify = r"C:\Users\x\Spotify\Spotify.exe";
        assert!(and_the_app("Spotify.exe", None, spotify, None));
        let shop = "SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify";
        assert!(and_the_app(shop, Some(shop), spotify, None));
        assert!(!and_the_app(shop, None, spotify, None));
        let fox = r"C:\Program Files\Mozilla Firefox\firefox.exe";
        assert!(and_the_app("308046B0AF4A39CB", None, fox, Some(fox)));
        assert!(!and_the_app("308046B0AF4A39CB", None, fox, None));
        assert!(and_the_app("Brave.IGXOUZ", None, r"C:\b\brave.exe", None));
        assert!(and_the_app(r"{6D80}\VideoLAN\VLC\vlc.exe", None, r"C:\v\vlc.exe", None));
        let tidal = Some(r"C:\Users\x\TIDAL\TIDAL.exe");
        let reader = r"C:\Users\x\tidal\app-2.48.0\win\TIDALPlayer.exe";
        assert!(and_the_app("with.squirrel.TIDAL.TIDAL", None, reader, tidal));
        assert!(!and_the_app("with.squirrel.TIDAL.TIDAL", None, spotify, tidal));
        let from_windows = Some(r"C:\Windows\System32\a.exe");
        assert!(!and_the_app("a", None, r"C:\Windows\System32\b.exe", from_windows));
        assert!(!and_the_app("Spotify.exe", None, r"C:\j\lm24-app.exe", None));
        assert!(!and_the_app("Spotify.exe", Some("Other!App"), spotify, None));
        assert_eq!(exe_name(r"C:\x y\brave.exe"), "brave");
    }

    #[cfg(windows)]
    #[test]
    fn cd_mode_and_app_replay_correspond_if() {
        use super::from_windows::{mode_controls, app_mode};
        use windows::Media::MediaPlaybackAutoRepeatMode as R;
        for m in [CdMode::RepeatStrip, CdMode::RepeatCd, CdMode::ToRandom] {
            let (r, a) = mode_controls(m);
            assert_eq!(app_mode(Some(r), Some(a)), Some(m));
        }
        assert_eq!(app_mode(None, None), None);
        assert_eq!(app_mode(Some(R::None), Some(false)), Some(CdMode::RepeatCd));
    }

    #[cfg(windows)]
    #[test]
    #[ignore = "depends on what is playing on the PC"]
    fn active_app_this_pc() {
        let mut a = super::from_windows::WindowApp::open().expect("the media controls");
        println!("{:?}", a.read());
    }

    #[cfg(windows)]
    #[test]
    #[ignore = "changes the app that is playing on the PC"]
    fn drive_active_app() {
        let mut a = super::from_windows::WindowApp::open().expect("the media controls");
        let mut run_step = |name: &str, f: &mut dyn FnMut(&mut super::from_windows::WindowApp)| {
            f(&mut a);
            std::thread::sleep(Duration::from_millis(800));
            println!("{name}: {:?}", a.read());
        };
        run_step("start", &mut |_| {});
        run_step("volume 0.4", &mut |a| a.volume(0.4));
        run_step("pause", &mut |a| a.pause());
        run_step("play", &mut |a| a.play());
        run_step("next", &mut |a| a.skip(true));
        run_step("previous", &mut |a| a.skip(false));
        for m in [CdMode::RepeatStrip, CdMode::ToRandom, CdMode::RepeatCd] {
            run_step(&format!("{m:?}"), &mut |a| a.mode(m));
        }
        run_step("volume 0.7", &mut |a| a.volume(0.7));
        run_step("restore", &mut |a| a.restore_volume());
    }
}
