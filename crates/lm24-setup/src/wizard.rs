//! The installer window: one page per step, with Back / Next at the bottom.

use crate::detect::{self, Found};
use crate::install::{self, Done, GameSource, Plan};
use crate::theme;
use crate::update;
use eframe::egui;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

/// The progress of the work running on its own thread.
#[derive(Default)]
struct Work {
    step: String,
    fraction: f32,
    /// `Some` when finished.
    result: Option<Result<Done, String>>,
    /// Uninstall: what could not be removed, when finished.
    leftovers: Option<Vec<String>>,
}

/// The update check ([`update::check`]), on its own thread.
#[derive(Default, Clone)]
enum UpdateCheck {
    #[default]
    NotStarted,
    Checking,
    Done(update::Found),
    Failed(String),
}

/// The download of a newer installer ([`update::download`]), on its own thread.
#[derive(Default)]
struct Download {
    fraction: f32,
    /// `Some` when finished: the downloaded installer, checked.
    result: Option<Result<PathBuf, String>>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Page {
    Welcome,
    Folder,
    Game,
    Ready,
    Working,
    Finished,
    // Uninstall
    ConfirmRemove,
    Removing,
    Removed,
    // Launcher (the installed shortcuts)
    Launcher,
    // Update
    Update,
    Downloading,
}

/// Where the game comes from, as chosen on the Game page.
#[derive(Clone, PartialEq, Eq)]
enum Choice {
    Found(usize),
    OtherFolder,
    Disc,
}

pub struct Wizard {
    page: Page,
    /// The game's `.exe`, the other files the installer carries (FFmpeg, the licence texts: path
    /// inside the install folder and bytes) and this program without them (install only).
    game: Option<Arc<Vec<u8>>>,
    extras: Arc<Vec<(String, Vec<u8>)>>,
    setup: Arc<Vec<u8>>,
    folder: String,
    found: Vec<Found>,
    choice: Choice,
    other_folder: String,
    disc: String,
    start_menu: bool,
    desktop: bool,
    launch: bool,
    error: Option<String>,
    work: Arc<Mutex<Work>>,
    /// Uninstall: the install folder and whether to delete the game copy.
    remove_folder: PathBuf,
    remove_game_copy: bool,
    has_game_copy: bool,
    /// The update check and the download of a newer installer.
    update: Arc<Mutex<UpdateCheck>>,
    download: Arc<Mutex<Download>>,
    /// The page the Update page goes back to (`None`: it closes the window).
    update_back: Option<Page>,
    /// Fonts and colours applied (on the first frame).
    themed: bool,
}

impl Wizard {
    /// The installer. `game` is `None` when this file carries no game (then only an error page).
    pub fn installer(game: Option<Vec<u8>>, extras: Vec<(String, Vec<u8>)>, setup: Vec<u8>) -> Self {
        let found = detect::installs();
        let choice = if found.is_empty() { Choice::Disc } else { Choice::Found(0) };
        Self {
            page: Page::Welcome,
            game: game.map(Arc::new),
            extras: Arc::new(extras),
            setup: Arc::new(setup),
            // An update goes where Open TDLM already is.
            folder: install::installed_folder()
                .or_else(install::default_folder)
                .map(|p| p.display().to_string())
                .unwrap_or_default(),
            found,
            choice,
            other_folder: String::new(),
            disc: String::new(),
            start_menu: true,
            desktop: true,
            launch: true,
            error: None,
            work: Arc::default(),
            remove_folder: PathBuf::new(),
            remove_game_copy: false,
            has_game_copy: false,
            update: Arc::default(),
            download: Arc::default(),
            update_back: None,
            themed: false,
        }
    }

    /// The launcher: *Play* and *Check for Updates*.
    pub fn launcher() -> Self {
        Self { page: Page::Launcher, ..Self::installer(None, Vec::new(), Vec::new()) }
    }

    /// The game next to this program (the install folder).
    fn installed_game() -> Option<PathBuf> {
        let exe = std::env::current_exe().ok()?.parent()?.join(install::GAME_EXE);
        exe.is_file().then_some(exe)
    }

    /// The update check alone (`--check-update`).
    pub fn updater() -> Self {
        Self { page: Page::Update, ..Self::installer(None, Vec::new(), Vec::new()) }
    }

    /// Starts the update check once: on the Welcome page of an installer that carries the game,
    /// when the launcher opens, and on the Update page.
    fn maybe_check_for_update(&mut self, ctx: &egui::Context) {
        let wanted = (self.page == Page::Welcome && self.game.is_some())
            || self.page == Page::Launcher
            || self.page == Page::Update;
        let mut state = self.update.lock().unwrap();
        if !wanted || !matches!(*state, UpdateCheck::NotStarted) {
            return;
        }
        *state = UpdateCheck::Checking;
        let (update, ctx) = (self.update.clone(), ctx.clone());
        std::thread::spawn(move || {
            let found = match update::check() {
                Ok(f) => UpdateCheck::Done(f),
                Err(e) => UpdateCheck::Failed(e),
            };
            *update.lock().unwrap() = found;
            ctx.request_repaint();
        });
    }

    /// The newer release found, if any.
    /// The notice of a newer release (Welcome and Launcher pages); *See what's new* opens the
    /// Update page, which goes back to `back`.
    fn newer_release_notice(&mut self, ui: &mut egui::Ui, back: Page) {
        let Some(r) = self.newer_release() else { return };
        ui.add_space(12.0);
        egui::Frame::new().fill(theme::NIGHT).corner_radius(4).inner_margin(10).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.colored_label(theme::CREAM, format!("A newer version of Open TDLM is available: {}.", r.version));
                if ui.button("See what's new").clicked() {
                    self.update_back = Some(back);
                    self.page = Page::Update;
                }
            });
        });
    }

    fn newer_release(&self) -> Option<update::Release> {
        match &*self.update.lock().unwrap() {
            UpdateCheck::Done(update::Found::Newer(r)) => Some(r.clone()),
            _ => None,
        }
    }

    fn start_download(&mut self, release: update::Release, ctx: &egui::Context) {
        let (download, ctx) = (self.download.clone(), ctx.clone());
        *download.lock().unwrap() = Download::default();
        std::thread::spawn(move || {
            let result = update::download(&release, &mut |f| {
                download.lock().unwrap().fraction = f;
                ctx.request_repaint();
            });
            download.lock().unwrap().result = Some(result);
            ctx.request_repaint();
        });
        self.page = Page::Downloading;
    }

    /// The uninstaller for the install in `folder`.
    pub fn uninstaller(folder: PathBuf) -> Self {
        let has_game_copy = install::has_game_copy(&install::read_list(&folder));
        Self {
            page: Page::ConfirmRemove,
            remove_folder: folder,
            has_game_copy,
            ..Self::installer(None, Vec::new(), Vec::new())
        }
    }

    /// Checks the current page; `Err` keeps the wizard on it.
    fn check(&self) -> Result<(), String> {
        match self.page {
            Page::Folder if self.folder.trim().is_empty() => Err("Choose a folder.".into()),
            Page::Game => match &self.choice {
                Choice::Found(_) => Ok(()),
                Choice::OtherFolder => detect::check_install(PathBuf::from(self.other_folder.trim()).as_path()),
                Choice::Disc => {
                    if self.disc.trim().is_empty() {
                        Err("Choose the disc or the .iso image.".into())
                    } else {
                        detect::check_disc(PathBuf::from(self.disc.trim()).as_path())
                    }
                }
            },
            _ => Ok(()),
        }
    }

    fn source(&self) -> GameSource {
        match &self.choice {
            Choice::Found(i) => GameSource::Installed(self.found[*i].root.clone()),
            Choice::OtherFolder => GameSource::Installed(PathBuf::from(self.other_folder.trim())),
            Choice::Disc => GameSource::Disc(PathBuf::from(self.disc.trim())),
        }
    }

    fn start_install(&mut self, ctx: &egui::Context) {
        let Some(game) = self.game.clone() else { return };
        let plan = Plan {
            folder: PathBuf::from(self.folder.trim()),
            source: self.source(),
            start_menu: self.start_menu,
            desktop: self.desktop,
        };
        let (extras, setup, work, ctx) = (self.extras.clone(), self.setup.clone(), self.work.clone(), ctx.clone());
        *work.lock().unwrap() = Work::default();
        std::thread::spawn(move || {
            let result = install::install(&plan, &game, &extras, &setup, &mut |step, fraction| {
                let mut w = work.lock().unwrap();
                w.step = step.to_string();
                w.fraction = fraction;
                ctx.request_repaint();
            });
            work.lock().unwrap().result = Some(result);
            ctx.request_repaint();
        });
        self.page = Page::Working;
    }

    fn start_uninstall(&mut self, ctx: &egui::Context) {
        let (folder, remove_copy) = (self.remove_folder.clone(), self.remove_game_copy);
        let (work, ctx) = (self.work.clone(), ctx.clone());
        std::thread::spawn(move || {
            let left = install::uninstall(&folder, remove_copy, &mut |step, fraction| {
                let mut w = work.lock().unwrap();
                w.step = step.to_string();
                w.fraction = fraction;
                ctx.request_repaint();
            });
            work.lock().unwrap().leftovers = Some(left);
            ctx.request_repaint();
        });
        self.page = Page::Removing;
    }

    fn body(&mut self, ui: &mut egui::Ui) {
        match self.page {
            Page::Welcome => {
                theme::heading(ui, "Welcome to Open TDLM");
                ui.label(
                    "Open TDLM is a rewrite of the engine of Le Mans 24 Hours (Test Drive: Le Mans, 1999). \
                     It comes with no game files: it uses the files of your own copy of the original game, \
                     either an installed game or the original disc (or its .iso image).",
                );
                ui.add_space(6.0);
                ui.label("Open TDLM is installed for your Windows user only and needs no administrator rights.");
                ui.label("It never writes to the folder of the original game.");
                ui.add_space(6.0);
                ui.label("Single-player and offline only. Not affiliated with or endorsed by the rights holders.");
                if self.game.is_none() {
                    ui.add_space(10.0);
                    ui.colored_label(
                        theme::RED_LIGHT,
                        "This setup file does not contain the game. Download OpenTDLM-Setup.exe again from \
                         the project's Releases page.",
                    );
                }
                self.newer_release_notice(ui, Page::Welcome);
            }
            Page::Folder => {
                theme::heading(ui, "Install folder");
                ui.label("Open TDLM will be installed in this folder:");
                ui.horizontal(|ui| {
                    ui.add(egui::TextEdit::singleline(&mut self.folder).desired_width(ui.available_width() - 100.0));
                    if ui.button("Browse...").clicked() {
                        if let Some(p) = rfd::FileDialog::new().set_title("Install folder").pick_folder() {
                            self.folder = p.join(install::APP_NAME).display().to_string();
                        }
                    }
                });
                ui.add_space(6.0);
                ui.label("Your saves and options are kept apart, in %LOCALAPPDATA%\\Le Mans 24 Hours\\profile.");
            }
            Page::Game => {
                theme::heading(ui, "The original game");
                ui.label("Where should Open TDLM take the game files from?");
                ui.add_space(4.0);
                egui::Frame::new().fill(theme::NIGHT).corner_radius(4).inner_margin(10).show(ui, |ui| {
                ui.set_width(ui.available_width());
                for i in 0..self.found.len() {
                    let f = &self.found[i];
                    let mut text = format!("The game in {} ({})", f.root.display(), f.how);
                    if f.known_exe == Some(false) {
                        text += " - different version of lemans.exe";
                    }
                    ui.radio_value(&mut self.choice, Choice::Found(i), text);
                }
                ui.radio_value(&mut self.choice, Choice::OtherFolder, "Another installed copy of the game");
                if self.choice == Choice::OtherFolder {
                    ui.horizontal(|ui| {
                        ui.add_space(20.0);
                        ui.add(egui::TextEdit::singleline(&mut self.other_folder).desired_width(300.0));
                        if ui.button("Browse...").clicked() {
                            if let Some(p) = rfd::FileDialog::new()
                                .set_title("The folder of the game (with Bin and Data)")
                                .pick_folder()
                            {
                                self.other_folder = p.display().to_string();
                            }
                        }
                    });
                }
                ui.radio_value(&mut self.choice, Choice::Disc, "Copy the game from the original disc or its .iso image");
                if self.choice == Choice::Disc {
                    ui.horizontal(|ui| {
                        ui.add_space(20.0);
                        ui.add(egui::TextEdit::singleline(&mut self.disc).desired_width(200.0));
                        if ui.button("Disc...").clicked() {
                            if let Some(p) = rfd::FileDialog::new().set_title("The disc drive").pick_folder() {
                                self.disc = p.display().to_string();
                            }
                        }
                        if ui.button(".iso...").clicked() {
                            if let Some(p) = rfd::FileDialog::new()
                                .set_title("The disc image")
                                .add_filter("Disc image", &["iso"])
                                .pick_file()
                            {
                                self.disc = p.display().to_string();
                            }
                        }
                    });
                    ui.horizontal(|ui| {
                        ui.add_space(20.0);
                        ui.label(
                            egui::RichText::new("The files go to %LOCALAPPDATA%\\Le Mans 24 Hours\\game (about 600 MB).")
                                .small()
                                .color(theme::SKY),
                        );
                    });
                }
                });
            }
            Page::Ready => {
                theme::heading(ui, "Ready to install");
                ui.label(format!("Program folder: {}", self.folder.trim()));
                ui.label(match self.source() {
                    GameSource::Installed(p) => format!("Game files: read from {}", p.display()),
                    GameSource::Disc(p) => format!("Game files: copied from {}", p.display()),
                });
                ui.add_space(8.0);
                ui.checkbox(&mut self.start_menu, "Add a shortcut to the Start menu");
                ui.checkbox(&mut self.desktop, "Add a shortcut to the desktop");
            }
            Page::Working | Page::Removing => {
                theme::heading(ui, if self.page == Page::Working { "Installing" } else { "Uninstalling" });
                ui.add_space(12.0);
                let (step, fraction) = {
                    let w = self.work.lock().unwrap();
                    (w.step.clone(), w.fraction)
                };
                ui.label(step);
                ui.add(egui::ProgressBar::new(fraction).show_percentage().fill(theme::RED).desired_width(440.0));
                let finished = {
                    let w = self.work.lock().unwrap();
                    w.result.is_some() || w.leftovers.is_some()
                };
                if finished {
                    self.page = if self.page == Page::Working { Page::Finished } else { Page::Removed };
                }
            }
            Page::Finished => {
                let result = self.work.lock().unwrap().result.clone();
                match result {
                    Some(Ok(done)) => {
                        theme::heading(ui, "Open TDLM is installed");
                        ui.label(format!("Program: {}", done.game_exe.display()));
                        ui.label(format!("Game files: {}", done.game_root.display()));
                        if done.known_exe == Some(false) {
                            ui.add_space(6.0);
                            ui.colored_label(
                                theme::CREAM,
                                "This copy's lemans.exe is not the version Open TDLM was made from. \
                                 Some values read from it may be wrong.",
                            );
                        }
                        ui.add_space(8.0);
                        ui.label("To remove it later, use Settings > Apps > Installed apps > Open TDLM.");
                        ui.add_space(8.0);
                        ui.checkbox(&mut self.launch, "Start Open TDLM now");
                    }
                    Some(Err(e)) => {
                        theme::heading(ui, "The installation failed");
                        ui.colored_label(theme::RED_LIGHT, e);
                    }
                    None => {}
                }
            }
            Page::ConfirmRemove => {
                theme::heading(ui, "Uninstall Open TDLM");
                ui.label(format!("Open TDLM will be removed from {}.", self.remove_folder.display()));
                ui.label("Your saves and options (%LOCALAPPDATA%\\Le Mans 24 Hours\\profile) are kept.");
                ui.label("The original game is not touched.");
                if self.has_game_copy {
                    ui.add_space(8.0);
                    ui.checkbox(
                        &mut self.remove_game_copy,
                        "Also delete the game files copied from the disc (%LOCALAPPDATA%\\Le Mans 24 Hours\\game)",
                    );
                }
            }
            Page::Removed => {
                let left = self.work.lock().unwrap().leftovers.clone().unwrap_or_default();
                theme::heading(ui, "Open TDLM was removed");
                if !left.is_empty() {
                    ui.add_space(8.0);
                    ui.label("These could not be removed:");
                    for l in left {
                        ui.label(l);
                    }
                }
            }
            Page::Launcher => {
                theme::heading(ui, "Open TDLM");
                ui.label(concat!("Version ", env!("CARGO_PKG_VERSION")));
                ui.add_space(8.0);
                let root = lm24_core::game_dir::root();
                if lm24_core::game_dir::exists(&root) {
                    ui.label(format!("Game files: {}", root.display()));
                } else {
                    ui.colored_label(
                        theme::RED_LIGHT,
                        "The files of the original game were not found. Run OpenTDLM-Setup.exe again to choose them.",
                    );
                }
                ui.add_space(8.0);
                ui.label("Your saves and options are in %LOCALAPPDATA%\\Le Mans 24 Hours\\profile.");
                if Self::installed_game().is_none() {
                    ui.add_space(8.0);
                    ui.colored_label(theme::RED_LIGHT, format!("{} is not next to this program.", install::GAME_EXE));
                }
                // The check started when the launcher opened; a failure (offline) shows nothing here.
                self.newer_release_notice(ui, Page::Launcher);
            }
            Page::Update => {
                theme::heading(ui, "Updates");
                let state = self.update.lock().unwrap().clone();
                match state {
                    UpdateCheck::NotStarted | UpdateCheck::Checking => {
                        ui.horizontal(|ui| {
                            ui.spinner();
                            ui.label("Looking for a newer version on GitHub...");
                        });
                    }
                    UpdateCheck::Done(update::Found::UpToDate) => {
                        ui.label(concat!("Open TDLM is up to date (version ", env!("CARGO_PKG_VERSION"), ")."));
                    }
                    UpdateCheck::Done(update::Found::Newer(r)) => {
                        ui.label(format!(
                            "Version {} is available. You have version {}.",
                            r.version,
                            env!("CARGO_PKG_VERSION")
                        ));
                        if !r.notes.trim().is_empty() {
                            ui.add_space(6.0);
                            egui::Frame::new().fill(theme::NIGHT).corner_radius(4).inner_margin(10).show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                egui::ScrollArea::vertical().max_height(170.0).show(ui, |ui| {
                                    ui.label(r.notes.trim());
                                });
                            });
                        }
                        ui.add_space(6.0);
                        ui.label(
                            "Update downloads the new OpenTDLM-Setup.exe, checks it and opens it. \
                             Your saves and options are kept.",
                        );
                        if !r.page.is_empty() {
                            ui.hyperlink_to("The release on GitHub", &r.page);
                        }
                    }
                    UpdateCheck::Failed(e) => {
                        ui.colored_label(theme::RED_LIGHT, e);
                        ui.label("Check your internet connection, or look at the project's Releases page.");
                    }
                }
            }
            Page::Downloading => {
                theme::heading(ui, "Downloading the update");
                ui.add_space(12.0);
                let (fraction, result) = {
                    let d = self.download.lock().unwrap();
                    (d.fraction, d.result.clone())
                };
                match result {
                    None => {
                        ui.label(format!("Downloading {}", update::SETUP_ASSET));
                        ui.add(egui::ProgressBar::new(fraction).show_percentage().fill(theme::RED).desired_width(440.0));
                    }
                    Some(Ok(path)) => {
                        // The new installer takes over (once); this window closes.
                        let started = std::process::Command::new(&path).spawn();
                        let mut d = self.download.lock().unwrap();
                        match started {
                            Ok(_) => {
                                d.result = Some(Err(String::new()));
                                ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                            }
                            Err(e) => d.result = Some(Err(format!("{}: {e}", path.display()))),
                        }
                    }
                    Some(Err(e)) => {
                        ui.colored_label(theme::RED_LIGHT, e);
                    }
                }
            }
        }
        if let Some(e) = &self.error {
            ui.add_space(10.0);
            ui.colored_label(theme::RED_LIGHT, e);
        }
    }

    fn buttons(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let close = |ctx: &egui::Context| ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            match self.page {
                Page::Welcome | Page::Folder | Page::Game => {
                    let next_ok = self.page != Page::Welcome || self.game.is_some();
                    if ui.add_enabled(next_ok, theme::primary("Next >")).clicked() {
                        match self.check() {
                            Ok(()) => {
                                self.error = None;
                                self.page = match self.page {
                                    Page::Welcome => Page::Folder,
                                    Page::Folder => Page::Game,
                                    _ => Page::Ready,
                                };
                            }
                            Err(e) => self.error = Some(e),
                        }
                    }
                    if self.page != Page::Welcome && ui.add(theme::secondary("< Back")).clicked() {
                        self.error = None;
                        self.page = if self.page == Page::Game { Page::Folder } else { Page::Welcome };
                    }
                    if ui.add(theme::secondary("Cancel")).clicked() {
                        close(ctx);
                    }
                }
                Page::Ready => {
                    if ui.add(theme::primary("Install")).clicked() {
                        self.start_install(ctx);
                    }
                    if ui.add(theme::secondary("< Back")).clicked() {
                        self.page = Page::Game;
                    }
                    if ui.add(theme::secondary("Cancel")).clicked() {
                        close(ctx);
                    }
                }
                Page::Working | Page::Removing => {}
                Page::Finished => {
                    if ui.add(theme::primary("Finish")).clicked() {
                        let done = self.work.lock().unwrap().result.clone();
                        if let (true, Some(Ok(done))) = (self.launch, done) {
                            let dir = done.game_exe.parent().map(PathBuf::from).unwrap_or_default();
                            let _ = std::process::Command::new(&done.game_exe).current_dir(dir).spawn();
                        }
                        close(ctx);
                    }
                }
                Page::ConfirmRemove => {
                    if ui.add(theme::primary("Uninstall")).clicked() {
                        self.start_uninstall(ctx);
                    }
                    if ui.add(theme::secondary("Cancel")).clicked() {
                        close(ctx);
                    }
                }
                Page::Removed => {
                    if ui.add(theme::primary("Close")).clicked() {
                        close(ctx);
                    }
                }
                Page::Launcher => {
                    if ui.add_enabled(Self::installed_game().is_some(), theme::primary("Play")).clicked() {
                        if let Some(exe) = Self::installed_game() {
                            let dir = exe.parent().map(PathBuf::from).unwrap_or_default();
                            match std::process::Command::new(&exe).current_dir(dir).spawn() {
                                Ok(_) => close(ctx),
                                Err(e) => self.error = Some(format!("{}: {e}", exe.display())),
                            }
                        }
                    }
                    if ui.add(theme::secondary("Check for Updates")).clicked() {
                        // Checks again each time.
                        *self.update.lock().unwrap() = UpdateCheck::NotStarted;
                        self.update_back = Some(Page::Launcher);
                        self.error = None;
                        self.page = Page::Update;
                    }
                }
                Page::Update => {
                    if let Some(r) = self.newer_release() {
                        if ui.add(theme::primary("Update")).clicked() {
                            self.start_download(r, ctx);
                        }
                        if ui.add(theme::secondary("Not now")).clicked() {
                            match self.update_back {
                                Some(back) => {
                                    if matches!(back, Page::Welcome | Page::Launcher) {
                                        // Hides the notice on the Welcome or Launcher page.
                                        *self.update.lock().unwrap() = UpdateCheck::Done(update::Found::UpToDate);
                                    }
                                    self.page = back;
                                }
                                None => close(ctx),
                            }
                        }
                    } else if let Some(back) = self.update_back {
                        if ui.add(theme::primary("< Back")).clicked() {
                            self.page = back;
                        }
                    } else if ui.add(theme::primary("Close")).clicked() {
                        close(ctx);
                    }
                }
                Page::Downloading => {
                    let failed = matches!(&self.download.lock().unwrap().result, Some(Err(e)) if !e.is_empty());
                    if failed && ui.add(theme::primary("Close")).clicked() {
                        close(ctx);
                    }
                }
            }
        });
    }
}

impl Wizard {
    /// The steps listed in the sidebar, and which one is current.
    fn steps(&self) -> (&'static [&'static str], usize) {
        const INSTALL: &[&str] = &["Welcome", "Install folder", "Original game", "Ready", "Installing", "Finished"];
        const REMOVE: &[&str] = &["Confirm", "Removing", "Finished"];
        const UPDATE: &[&str] = &["Check for updates", "Download", "Install"];
        match self.page {
            Page::Welcome => (INSTALL, 0),
            Page::Folder => (INSTALL, 1),
            Page::Game => (INSTALL, 2),
            Page::Ready => (INSTALL, 3),
            Page::Working => (INSTALL, 4),
            Page::Finished => (INSTALL, 5),
            Page::ConfirmRemove => (REMOVE, 0),
            Page::Removing => (REMOVE, 1),
            Page::Removed => (REMOVE, 2),
            Page::Launcher => (&[], 0),
            Page::Update => (UPDATE, 0),
            Page::Downloading => (UPDATE, 1),
        }
    }

    fn sidebar(&self, ui: &mut egui::Ui) {
        let rect = ui.max_rect();
        let painter = ui.painter_at(rect);
        theme::vertical_gradient(&painter, rect, theme::NIGHT, theme::DEEP);
        theme::stripes(&painter, rect);
        let mark = theme::wordmark(&painter, rect.left_top() + egui::vec2(18.0, 22.0), 30.0);
        let (steps, current) = self.steps();
        let mut y = rect.top() + 22.0 + mark.y + 26.0;
        for (i, step) in steps.iter().enumerate() {
            let (color, font) = if i == current {
                (theme::WHITE, egui::FontId::new(15.0, theme::strong()))
            } else if i < current {
                (theme::GREEN.lerp_to_gamma(theme::WHITE, 0.45), egui::FontId::proportional(14.0))
            } else {
                (theme::WHITE.gamma_multiply(0.45), egui::FontId::proportional(14.0))
            };
            if i == current {
                painter.rect_filled(
                    egui::Rect::from_min_size(egui::pos2(rect.left(), y - 4.0), egui::vec2(5.0, 24.0)),
                    0.0,
                    theme::RED,
                );
            }
            if i < current {
                // A check mark (the Segoe UI font has no such character).
                let (x, cy) = (rect.left() + 20.0, y + 10.0);
                painter.line_segment([egui::pos2(x, cy), egui::pos2(x + 3.5, cy + 3.5)], egui::Stroke::new(2.0, color));
                painter.line_segment([egui::pos2(x + 3.5, cy + 3.5), egui::pos2(x + 10.0, cy - 4.0)], egui::Stroke::new(2.0, color));
            } else {
                painter.circle_filled(egui::pos2(rect.left() + 24.0, y + 10.0), if i == current { 3.5 } else { 2.5 }, color);
            }
            painter.text(egui::pos2(rect.left() + 38.0, y), egui::Align2::LEFT_TOP, *step, font, color);
            y += 30.0;
        }
        painter.text(
            egui::pos2(rect.left() + 18.0, rect.bottom() - 16.0),
            egui::Align2::LEFT_BOTTOM,
            concat!("version ", env!("CARGO_PKG_VERSION")),
            egui::FontId::proportional(11.5),
            theme::WHITE.gamma_multiply(0.6),
        );
    }
}

impl eframe::App for Wizard {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        if !self.themed {
            theme::apply(&ctx);
            self.themed = true;
        }
        self.maybe_check_for_update(&ctx);
        egui::Panel::left("steps")
            .exact_size(220.0)
            .resizable(false)
            .show_separator_line(false)
            .frame(egui::Frame::NONE)
            .show(ui, |ui| {
                ui.allocate_space(ui.available_size());
                self.sidebar(ui);
            });
        egui::Panel::bottom("buttons")
            .exact_size(56.0)
            .show_separator_line(false)
            .frame(egui::Frame::new().fill(theme::DEEP).inner_margin(egui::Margin::symmetric(18, 12)))
            .show(ui, |ui| self.buttons(ui, &ctx));
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(theme::INK).inner_margin(egui::Margin { left: 28, right: 24, top: 26, bottom: 12 }))
            .show(ui, |ui| {
                egui::ScrollArea::vertical().show(ui, |ui| self.body(ui));
            });
    }
}

/// Opens the window and runs until it is closed.
pub fn run(wizard: Wizard, title: &str) -> Result<(), String> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([780.0, 480.0])
            .with_resizable(false)
            .with_title(title),
        ..Default::default()
    };
    eframe::run_native(title, options, Box::new(|_| Ok(Box::new(wizard)))).map_err(|e| e.to_string())
}
