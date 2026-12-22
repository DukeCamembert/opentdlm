//! **The images** (the «Images» tab): the track and car textures, the frontend pack images, the
//! loading screens and the map of the track script.
//!
//! Everything is read from the installation when picked (nothing is stored in the repository). The
//! [`Source::Folder`] source reads the `.tga` and `.f24` files of any folder typed in the interface
//! (with its subfolders), for example that of another version of the game. Images are shown with
//! hard pixels (no filtering), at the chosen scale.

use std::path::{Path, PathBuf};

use bevy::prelude::*;
use bevy_egui::egui;

use lm24_data::f24::{ChannelOrder, F24Image};
use lm24_data::ls::LevelScript;
use lm24_data::pck::{fnv1a, PckFile};
use lm24_data::tex::{TexFile, Texture};
use lm24_data::tex_cars::CarTexFile;
use lm24_data::tga::TgaImage;

use crate::state::State;

/// Where the images come from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    /// The chosen track's `.tex`.
    TrackTex,
    /// `lmcars.tex`.
    CarTex,
    /// The `.f24` images of `lemans.pck` (the frontend pack).
    Pack,
    /// The loose `.f24` files of `Data\Frontend`.
    FrontendF24,
    /// The `.tga` files of `Data\Gfx\Loading`.
    Loading,
    /// The map of the chosen track's `.ls` (the command positions).
    Script,
    /// The `.tga` and `.f24` files of any folder ([`Images::folder`]) and its subfolders.
    Folder,
}

impl Source {
    /// All of them, in list order.
    pub const ALL: [Source; 7] = [
        Source::TrackTex,
        Source::CarTex,
        Source::Pack,
        Source::FrontendF24,
        Source::Loading,
        Source::Script,
        Source::Folder,
    ];

    /// The name in the interface.
    pub fn name(self) -> &'static str {
        match self {
            Source::TrackTex => "Track textures (.tex)",
            Source::CarTex => "Car textures (lmcars.tex)",
            Source::Pack => "Frontend pack (lemans.pck)",
            Source::FrontendF24 => "Frontend images (.f24)",
            Source::Loading => "Loading screens (.tga)",
            Source::Script => "Track script map (.ls)",
            Source::Folder => "TGA and F24 files (any folder)",
        }
    }

    /// Whether it depends on the chosen track.
    fn per_track(self) -> bool {
        matches!(self, Source::TrackTex | Source::Script)
    }
}

/// A list entry.
#[derive(Debug, Clone)]
pub struct Entry {
    pub name: String,
    pub note: String,
}

/// A point of the script map (`x`, `z` in the game world) and its command.
#[derive(Debug, Clone, Copy)]
pub struct Marker {
    pub x: f32,
    pub z: f32,
    pub kind: &'static str,
}

/// The state of the «Images» tab.
#[derive(Resource)]
pub struct Images {
    /// Whether the «Images» tab is open (otherwise, the 3D scene).
    pub open: bool,
    pub source: Source,
    pub list: Vec<Entry>,
    pub chosen: Option<usize>,
    pub filter: String,
    /// The chosen image, already in egui.
    pub texture: Option<egui::TextureHandle>,
    /// Its size, in pixels.
    pub size: [usize; 2],
    /// What is known about it (format, palette, hash).
    pub detail: Vec<(&'static str, String)>,
    /// The scale (`0` = fit the area).
    pub scale: f32,
    /// The script points (source `Script`).
    pub markers: Vec<Marker>,
    pub error: Option<String>,
    /// The folder of the [`Source::Folder`] source (empty = the installation's `Data`, set on the
    /// first read).
    pub folder: String,
    /// Goes up on each «Read» of the folder, so the list is read again.
    pub folder_reads: usize,
    /// Which (source, track or folder read) the list was read for.
    read_for: Option<(Source, usize)>,
    /// The entry that is decoded.
    decoded: Option<usize>,
}

impl Default for Images {
    fn default() -> Self {
        Self {
            open: false,
            source: Source::TrackTex,
            list: Vec::new(),
            chosen: None,
            filter: String::new(),
            texture: None,
            size: [0, 0],
            detail: Vec::new(),
            scale: 0.0,
            markers: Vec::new(),
            error: None,
            folder: String::new(),
            folder_reads: 0,
            read_for: None,
            decoded: None,
        }
    }
}

fn data(state: &State) -> PathBuf {
    lm24_core::game_dir::data_dir(&state.root)
}

fn track_tex(state: &State) -> Option<PathBuf> {
    let p = state.current_track()?;
    Some(data(state).join(&p.dir_name).join(format!("{}.tex", p.dir_name)))
}

fn track_ls(state: &State) -> Option<PathBuf> {
    let p = state.current_track()?;
    Some(data(state).join(&p.dir_name).join(format!("{}.ls", p.dir_name)))
}

fn pack(state: &State) -> PathBuf {
    data(state).join("Frontend").join("lemans.pck")
}

/// The `.tga` and `.f24` files of `root` and its subfolders, as paths relative to `root`, by name.
pub fn images_in_folder(root: &Path) -> Vec<PathBuf> {
    let mut v = Vec::new();
    let mut pending = vec![root.to_path_buf()];
    while let Some(folder) = pending.pop() {
        for e in std::fs::read_dir(&folder).into_iter().flatten().flatten() {
            let p = e.path();
            if p.is_dir() {
                pending.push(p);
            } else if is_image(&p) {
                if let Ok(rel) = p.strip_prefix(root) {
                    v.push(rel.to_path_buf());
                }
            }
        }
    }
    v.sort_by_key(|p| p.to_string_lossy().to_lowercase());
    v
}

/// `.tga` or `.f24`, ignoring case (the installation has `track16.F24`).
fn is_image(p: &Path) -> bool {
    p.extension()
        .and_then(|s| s.to_str())
        .is_some_and(|s| s.eq_ignore_ascii_case("tga") || s.eq_ignore_ascii_case("f24"))
}

/// The files of a folder with extension `ext`, by name.
fn files(folder: &Path, ext: &str) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.extension()
                .and_then(|s| s.to_str())
                .is_some_and(|s| s.eq_ignore_ascii_case(ext))
        })
        .collect();
    v.sort();
    v
}

fn texture_note(t: &Texture, has_data: bool) -> String {
    format!(
        "{}×{} {:?}{}",
        t.width,
        t.height,
        t.format,
        if has_data { "" } else { " · no data" }
    )
}

/// The script points that have a position.
pub fn markers_of_ls(ls: &LevelScript) -> Vec<Marker> {
    let mut out = Vec::new();
    for c in &ls.commands {
        // The index of `x` (`z` is `+2`).
        let (base, kind) = match c.keyword.as_str() {
            "CAMERAFOLLOW" => (0, "CAMERAFOLLOW"),
            "CAMERAFIXED" => (0, "CAMERAFIXED"),
            "FIREWORKS" => (0, "FIREWORKS"),
            "POINTSOUND" => (1, "POINTSOUND"),
            "LOADMOVER" => (1, "LOADMOVER"),
            "CHECKPOINT" => (1, "CHECKPOINT"),
            _ => continue,
        };
        if let (Some(x), Some(z)) = (c.arg_f64(base), c.arg_f64(base + 2)) {
            out.push(Marker {
                x: x as f32,
                z: z as f32,
                kind,
            });
        }
    }
    out
}

/// The colour of each map point type.
pub fn marker_color(kind: &str) -> egui::Color32 {
    match kind {
        "CAMERAFOLLOW" => egui::Color32::from_rgb(64, 115, 255),
        "CAMERAFIXED" => egui::Color32::from_rgb(51, 217, 230),
        "FIREWORKS" => egui::Color32::from_rgb(255, 217, 51),
        "POINTSOUND" => egui::Color32::from_rgb(140, 140, 153),
        "LOADMOVER" => egui::Color32::from_rgb(255, 64, 64),
        "CHECKPOINT" => egui::Color32::from_rgb(90, 220, 90),
        _ => egui::Color32::WHITE,
    }
}

impl Images {
    /// Reads the list again if the source (or the track, for per-track sources) changed.
    pub fn update_list(&mut self, state: &State) {
        if self.source == Source::Folder && self.folder.trim().is_empty() {
            self.folder = data(state).display().to_string();
        }
        let key = (
            self.source,
            match self.source {
                f if f.per_track() => state.track,
                Source::Folder => self.folder_reads,
                _ => 0,
            },
        );
        if self.read_for == Some(key) {
            return;
        }
        self.read_for = Some(key);
        self.list.clear();
        self.chosen = None;
        self.decoded = None;
        self.texture = None;
        self.detail.clear();
        self.markers.clear();
        self.error = None;
        match self.read_list(state) {
            Ok(l) => {
                self.list = l;
                if !self.list.is_empty() {
                    self.chosen = Some(0);
                }
            }
            Err(e) => self.error = Some(e),
        }
    }

    fn read_list(&mut self, state: &State) -> Result<Vec<Entry>, String> {
        Ok(match self.source {
            Source::TrackTex => {
                let p = track_tex(state).ok_or("no track")?;
                let tex = TexFile::open(&p).map_err(|e| format!("{}: {e}", p.display()))?;
                tex.textures
                    .iter()
                    .map(|t| Entry {
                        name: t.name().to_string(),
                        note: texture_note(t, tex.base_level_has_data(t)),
                    })
                    .collect()
            }
            Source::CarTex => {
                let p = lm24_core::game_dir::cars_tex(&state.root);
                let tex = CarTexFile::open(&p).map_err(|e| format!("{}: {e}", p.display()))?;
                tex.textures
                    .iter()
                    .map(|t| Entry {
                        name: t.name().to_string(),
                        note: texture_note(t, tex.base_level_has_data(t)),
                    })
                    .collect()
            }
            Source::Pack => {
                let p = pack(state);
                let pck = PckFile::open(&p).map_err(|e| format!("{}: {e}", p.display()))?;
                pck.entries
                    .iter()
                    .filter(|e| e.extension().unwrap_or_default() == "f24")
                    .map(|e| Entry {
                        name: e.name.clone(),
                        note: format!("{} bytes", e.size),
                    })
                    .collect()
            }
            Source::FrontendF24 => files(&data(state).join("Frontend"), "f24")
                .into_iter()
                .map(|p| Entry {
                    name: p.file_name().unwrap_or_default().to_string_lossy().into_owned(),
                    note: String::new(),
                })
                .collect(),
            Source::Loading => files(&data(state).join("Gfx").join("Loading"), "tga")
                .into_iter()
                .map(|p| Entry {
                    name: p.file_name().unwrap_or_default().to_string_lossy().into_owned(),
                    note: String::new(),
                })
                .collect(),
            Source::Folder => {
                let root = PathBuf::from(self.folder.trim());
                if !root.is_dir() {
                    return Err(format!("{}: not a folder", root.display()));
                }
                images_in_folder(&root)
                    .into_iter()
                    .map(|rel| Entry {
                        note: std::fs::metadata(root.join(&rel))
                            .map(|m| format!("{} bytes", m.len()))
                            .unwrap_or_default(),
                        name: rel.to_string_lossy().into_owned(),
                    })
                    .collect()
            }
            Source::Script => {
                let p = track_ls(state).ok_or("no track")?;
                let ls = LevelScript::open(&p).map_err(|e| format!("{}: {e}", p.display()))?;
                self.markers = markers_of_ls(&ls);
                let mut kinds: Vec<(&'static str, usize)> = Vec::new();
                for m in &self.markers {
                    match kinds.iter_mut().find(|(t, _)| *t == m.kind) {
                        Some((_, n)) => *n += 1,
                        None => kinds.push((m.kind, 1)),
                    }
                }
                kinds
                    .into_iter()
                    .map(|(t, n)| Entry {
                        name: t.to_string(),
                        note: format!("{n} points"),
                    })
                    .collect()
            }
        })
    }

    /// Decodes the chosen entry, if not done yet.
    pub fn decode(&mut self, state: &State, ctx: &egui::Context) {
        if self.source == Source::Script || self.chosen == self.decoded {
            return;
        }
        self.decoded = self.chosen;
        self.texture = None;
        self.detail.clear();
        let Some(i) = self.chosen else {
            return;
        };
        match self.read_image(state, i) {
            Ok((w, h, rgba, detail)) => {
                self.detail = detail;
                self.detail.push(("Pixel hash", format!("{:#018X}", fnv1a(&rgba))));
                let img = egui::ColorImage::from_rgba_unmultiplied([w, h], &rgba);
                self.texture =
                    Some(ctx.load_texture(format!("image-{i}"), img, egui::TextureOptions::NEAREST));
                self.size = [w, h];
                self.error = None;
            }
            Err(e) => self.error = Some(e),
        }
    }

    #[allow(clippy::type_complexity)]
    fn read_image(
        &self,
        state: &State,
        i: usize,
    ) -> Result<(usize, usize, Vec<u8>, Vec<(&'static str, String)>), String> {
        let name = self.list.get(i).map(|e| e.name.clone()).unwrap_or_default();
        match self.source {
            Source::TrackTex => {
                let p = track_tex(state).ok_or("no track")?;
                let tex = TexFile::open(&p).map_err(|e| e.to_string())?;
                let t = tex.textures.get(i).ok_or("out of the list")?;
                let rgba = tex.decode_base_rgba8(t).ok_or_else(|| {
                    format!("'{}' does not decode (format {:?})", t.name(), t.format)
                })?;
                Ok((
                    t.width as usize,
                    t.height as usize,
                    rgba,
                    vec![
                        ("Name", t.name().to_string()),
                        ("Size", format!("{}×{}", t.width, t.height)),
                        ("Format", format!("{:?}", t.format)),
                        ("Colour key", if t.has_color_key() { "yes" } else { "no" }.to_string()),
                    ],
                ))
            }
            Source::CarTex => {
                let p = lm24_core::game_dir::cars_tex(&state.root);
                let tex = CarTexFile::open(&p).map_err(|e| e.to_string())?;
                let t = tex.textures.get(i).ok_or("out of the list")?;
                let rgba = tex.decode_base_rgba8(t).ok_or_else(|| {
                    format!("'{}' does not decode (format {:?})", t.name(), t.format)
                })?;
                Ok((
                    t.width as usize,
                    t.height as usize,
                    rgba,
                    vec![
                        ("Name", t.name().to_string()),
                        ("Record", i.to_string()),
                        ("Size", format!("{}×{}", t.width, t.height)),
                        ("Format", format!("{:?}", t.format)),
                        (
                            "Palette",
                            if t.palette_index == u32::MAX {
                                "no palette".to_string()
                            } else {
                                format!("#{}", t.palette_index)
                            },
                        ),
                        ("Colour key", if t.has_color_key() { "yes" } else { "no" }.to_string()),
                    ],
                ))
            }
            Source::Pack => {
                let pck = PckFile::open(pack(state)).map_err(|e| e.to_string())?;
                let e = pck.entry(&name).ok_or_else(|| format!("'{name}' is not in the pack"))?;
                let img = F24Image::parse(pck.data_of(e)).map_err(|e| e.to_string())?;
                let (w, h) = (img.width(), img.height());
                Ok((
                    w as usize,
                    h as usize,
                    img.to_rgba8(ChannelOrder::Rgb),
                    vec![("Resource", name), ("Size", format!("{w}×{h}"))],
                ))
            }
            Source::FrontendF24 => {
                let p = data(state).join("Frontend").join(&name);
                let img = F24Image::open(&p).map_err(|e| e.to_string())?;
                let (w, h) = (img.width(), img.height());
                Ok((
                    w as usize,
                    h as usize,
                    img.to_rgba8(ChannelOrder::Rgb),
                    vec![("File", name), ("Size", format!("{w}×{h}"))],
                ))
            }
            Source::Loading => {
                let p = data(state).join("Gfx").join("Loading").join(&name);
                let img = TgaImage::open(&p).map_err(|e| e.to_string())?;
                Ok((
                    img.width as usize,
                    img.height as usize,
                    img.rgba.clone(),
                    vec![("File", name), ("Size", format!("{}×{}", img.width, img.height))],
                ))
            }
            Source::Folder => {
                let p = Path::new(self.folder.trim()).join(&name);
                let tga = p
                    .extension()
                    .and_then(|s| s.to_str())
                    .is_some_and(|s| s.eq_ignore_ascii_case("tga"));
                let (w, h, rgba, format) = if tga {
                    let img = TgaImage::open(&p).map_err(|e| e.to_string())?;
                    (img.width as usize, img.height as usize, img.rgba, "TGA")
                } else {
                    let img = F24Image::open(&p).map_err(|e| e.to_string())?;
                    let (w, h) = (img.width() as usize, img.height() as usize);
                    (w, h, img.to_rgba8(ChannelOrder::Rgb), "F24")
                };
                Ok((
                    w,
                    h,
                    rgba,
                    vec![
                        ("File", name),
                        ("Format", format.to_string()),
                        ("Size", format!("{w}×{h}")),
                    ],
                ))
            }
            Source::Script => Err("the script is not an image".to_string()),
        }
    }
}

/// Draws the script map in the free area (coloured points and the camera route).
pub fn draw_map(ui: &mut egui::Ui, markers: &[Marker], highlight: Option<&str>) {
    let rect = ui.available_rect_before_wrap();
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 0.0, egui::Color32::from_gray(18));
    if markers.is_empty() {
        return;
    }
    let (mut x0, mut x1, mut z0, mut z1) = (f32::MAX, f32::MIN, f32::MAX, f32::MIN);
    for m in markers {
        x0 = x0.min(m.x);
        x1 = x1.max(m.x);
        z0 = z0.min(m.z);
        z1 = z1.max(m.z);
    }
    let margin = 24.0;
    let (lx, lz) = ((x1 - x0).max(1.0), (z1 - z0).max(1.0));
    let scale = ((rect.width() - 2.0 * margin) / lx).min((rect.height() - 2.0 * margin) / lz);
    let center = rect.center();
    let point = |x: f32, z: f32| {
        egui::pos2(
            center.x + (x - (x0 + x1) * 0.5) * scale,
            // World `z` grows upwards on the map.
            center.y - (z - (z0 + z1) * 0.5) * scale,
        )
    };
    let route: Vec<egui::Pos2> = markers
        .iter()
        .filter(|m| m.kind == "CAMERAFOLLOW")
        .map(|m| point(m.x, m.z))
        .collect();
    painter.add(egui::Shape::line(
        route,
        egui::Stroke::new(1.5, marker_color("CAMERAFOLLOW").gamma_multiply(0.6)),
    ));
    for m in markers {
        let on = highlight.is_none_or(|r| r == m.kind);
        let color = marker_color(m.kind);
        let (radius, color) = if on { (3.5, color) } else { (2.0, color.gamma_multiply(0.25)) };
        painter.circle_filled(point(m.x, m.z), radius, color);
    }
    ui.allocate_rect(rect, egui::Sense::hover());
}

#[cfg(test)]
mod tests {
    use super::*;

    /// With the installation: every source gives a list and its first image decodes (the script
    /// map has points). No window: the `egui::Context` lives on its own.
    #[test]
    fn every_source_lists_and_decodes_with_the_installation() {
        let state = State::at_startup(&[]);
        if state.tracks.is_empty() {
            eprintln!("no installation: test skipped");
            return;
        }
        let ctx = egui::Context::default();
        for f in Source::ALL {
            let mut im = Images {
                source: f,
                ..Images::default()
            };
            im.update_list(&state);
            assert!(im.error.is_none(), "{f:?}: {:?}", im.error);
            assert!(!im.list.is_empty(), "{f:?}: empty list");
            if f == Source::Script {
                assert!(!im.markers.is_empty());
                println!("{f:?}: {} types, {} points", im.list.len(), im.markers.len());
                continue;
            }
            // The first entry that decodes (some .tex records have no data).
            let mut done = None;
            for i in 0..im.list.len() {
                im.chosen = Some(i);
                im.decode(&state, &ctx);
                if im.texture.is_some() {
                    done = Some(i);
                    break;
                }
            }
            let i = done.unwrap_or_else(|| panic!("{f:?}: no image decoded"));
            println!(
                "{f:?}: {} entries, entry {i} ('{}') is {}x{}",
                im.list.len(),
                im.list[i].name,
                im.size[0],
                im.size[1]
            );
        }
    }

    /// The free folder finds the `.tga` and `.f24` files in the subfolders (with the extension in
    /// capitals) and leaves the rest out. No installation: a temporary folder with empty files.
    #[test]
    fn the_free_folder_sees_the_subfolders() {
        let root = std::env::temp_dir().join(format!("lm24_viewer_folder_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("Frontend").join("Demo")).unwrap();
        for f in ["a.tga", "Frontend/b.f24", "Frontend/Demo/C.F24", "Frontend/readme.txt"] {
            std::fs::write(root.join(f), b"").unwrap();
        }
        let v: Vec<String> = images_in_folder(&root)
            .iter()
            .map(|p| p.to_string_lossy().replace('\\', "/"))
            .collect();
        let _ = std::fs::remove_dir_all(&root);
        assert_eq!(v, ["a.tga", "Frontend/b.f24", "Frontend/Demo/C.F24"]);
    }

    /// Every image of the folder `LM24_IMAGE_FOLDER` reads (e.g. the `Data` of another version of
    /// the game). Ignored: it needs the folder.
    #[test]
    #[ignore]
    fn every_image_of_the_folder_reads() {
        let folder = std::env::var("LM24_IMAGE_FOLDER").expect("LM24_IMAGE_FOLDER");
        let state = State::at_startup(&[]);
        let ctx = egui::Context::default();
        let mut im = Images {
            source: Source::Folder,
            folder,
            ..Images::default()
        };
        im.update_list(&state);
        assert!(im.error.is_none(), "{:?}", im.error);
        let mut failures = Vec::new();
        for i in 0..im.list.len() {
            im.chosen = Some(i);
            im.decode(&state, &ctx);
            if im.texture.is_none() {
                failures.push(format!("{}: {:?}", im.list[i].name, im.error));
            }
        }
        println!("{} images, {} failures", im.list.len(), failures.len());
        assert!(failures.is_empty(), "{failures:#?}");
    }

    #[test]
    fn only_the_tex_and_the_script_are_per_track() {
        let per_track: Vec<Source> = Source::ALL.into_iter().filter(|f| f.per_track()).collect();
        assert_eq!(per_track, vec![Source::TrackTex, Source::Script]);
    }
}
