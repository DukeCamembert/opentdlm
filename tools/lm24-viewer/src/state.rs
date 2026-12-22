//! **The viewer state**: what is chosen (track, sky, darkness, car) and what the last scene build
//! returned. The interface (`ui.rs`) changes the choices and sets [`State::requested`]; the scene
//! (`scene.rs`) rebuilds and writes [`State::info`].

use std::path::{Path, PathBuf};

use bevy::prelude::*;
use lm24_core::game_dir::Track;
use lm24_data::car_table::CarTable;

use crate::sheet::{car_number, CarSheet};

/// A sky from the `Data\Colour` folder (the `.coN` index the frontend passes to the game).
#[derive(Debug, Clone)]
pub struct Sky {
    /// The index (`N` of `.coN`).
    pub index: u32,
    /// The name stored in the file.
    pub name: String,
}

/// A car of `lmcars.trk`, with the readable name from the frontend table when there is one.
#[derive(Debug, Clone)]
pub struct ListedCar {
    /// The section (`LMCAR45`).
    pub section: String,
    /// `team / model` from the `frontend.dll` table (empty outside the 44).
    pub readable: String,
}

/// What the last build gave (for the information panel).
#[derive(Debug, Clone, Default)]
pub struct SceneInfo {
    /// The draw summary (`lm24_render_bevy::Summary`), as rows.
    pub drawing: Vec<(&'static str, String)>,
    /// The engine scene summary (`Scene::summary`).
    pub scene: String,
    /// Where the car's place came from and how many wheels found ground.
    pub start: Option<String>,
    /// The car sheet (when a car is on the grid).
    pub sheet: Option<CarSheet>,
    /// The centre of the track box and its radius (for the camera).
    pub center: Vec3,
    pub radius: f32,
    /// Where the car is (the camera focus when a car is on the grid).
    pub car_at: Option<Vec3>,
    /// The car heading (radians, so the camera starts behind it).
    pub heading: f32,
}

/// The viewer state.
#[derive(Resource)]
pub struct State {
    /// The game installation root.
    pub root: PathBuf,
    /// The installed tracks.
    pub tracks: Vec<Track>,
    /// The chosen track (index into [`State::tracks`]).
    pub track: usize,
    /// The skies (`Data\Colour\*.coN`).
    pub skies: Vec<Sky>,
    /// The chosen sky (`None` = the one of the `june.ws` condition, like the game without frontend).
    pub sky: Option<usize>,
    /// The darkness (`0` = day; `> 0` = the lit night version), `DAT_006c9c7c`.
    pub darkness: u8,
    /// The cars of `lmcars.trk`.
    pub cars: Vec<ListedCar>,
    /// The car on the grid (`None` = track only).
    pub car: Option<usize>,
    /// The car's headlights on (`effects.rs`).
    pub headlights: bool,
    /// The brake temperature (`car+0x20b0`, 0..`0x1000`), the disc colour (`wheels.rs`).
    pub brakes: i32,
    /// The damage in the 12 body zones (0..[`crate::effects::MAX_DAMAGE`], `effects.rs`).
    pub damage: i32,
    /// The forced car LOD strip (`None` = the game's with the car close, the finest; `Some(0..3)` =
    /// that strip; [`lm24_engine::car::Car::forced_lod`]). Rebuilds the scene.
    pub car_lod: Option<u32>,
    /// The triangle edges drawn over the scene (Bevy's `WireframePlugin`).
    pub wireframe: bool,
    /// Texture filtering: bilinear (as the translator creates them) or the nearest pixel.
    pub bilinear: bool,
    /// How many scene builds have run (the filtering is reapplied to the new textures).
    pub builds: u32,
    /// The car list filter (free text).
    pub filter: String,
    /// Requests a new scene build.
    pub requested: bool,
    /// What the last build gave.
    pub info: Option<SceneInfo>,
    /// The error of the last build.
    pub error: Option<String>,
    /// The `frontend.dll` table (read once).
    pub frontend: Option<CarTable>,
}

/// The installation root: `LM24_GAME_DIR`, the saved root, or the default path.
pub fn game_root() -> PathBuf {
    lm24_core::game_dir::root()
}

/// The skies of the `Data\Colour` folder, by index.
fn read_skies(root: &Path) -> Vec<Sky> {
    let Ok(set) =
        lm24_data::colour::ColourSet::load(lm24_core::game_dir::data_dir(root).join("Colour"))
    else {
        return Vec::new();
    };
    let mut v: Vec<Sky> = set
        .indices()
        .into_iter()
        .map(|i| Sky {
            index: i,
            name: set.name(i).unwrap_or("").trim().to_string(),
        })
        .collect();
    v.sort_by_key(|c| c.index);
    v
}

/// The cars of `lmcars.trk`, with the readable frontend name.
fn read_cars(root: &Path, frontend: Option<&CarTable>) -> Vec<ListedCar> {
    let Ok(b) = std::fs::read(lm24_core::game_dir::cars_trk(root)) else {
        return Vec::new();
    };
    lm24_engine::car::Car::names(&b)
        .into_iter()
        .map(|section| {
            let readable = car_number(&section)
                .and_then(|n| frontend?.car(n))
                .map(|c| format!("{} / {}", c.team, c.model))
                .unwrap_or_default();
            ListedCar { section, readable }
        })
        .collect()
}

impl State {
    /// The start-up state: reads the lists from the installation and applies the command line
    /// (`trackNN.trk` picks the track; `CAR=<LMCARnn|number>` puts a car on the grid).
    pub fn at_startup(args: &[String]) -> Self {
        let root = game_root();
        let tracks = lm24_core::game_dir::tracks(&root);
        let frontend = CarTable::open(root.join("Bin").join("frontend.dll")).ok();
        let cars = read_cars(&root, frontend.as_ref());
        let skies = read_skies(&root);

        // The track from the arguments (`...\trackNN\trackNN.trk`), otherwise the first one.
        let track = args
            .iter()
            .skip(1)
            .find_map(|a| {
                let p = Path::new(a);
                let name = p.file_stem()?.to_str()?.to_ascii_lowercase();
                tracks.iter().position(|t| t.dir_name.eq_ignore_ascii_case(&name))
            })
            .unwrap_or(0);
        // The car: `CAR=<LMCARnn|number>`; the `lmcars.trk` argument puts the first one.
        let wanted_car = std::env::var("CAR").ok();
        let opened_cars = args.iter().skip(1).any(|a| {
            Path::new(a)
                .file_stem()
                .and_then(|s| s.to_str())
                .is_some_and(|s| s.eq_ignore_ascii_case("lmcars"))
        });
        let car = match wanted_car.as_deref().map(str::trim) {
            Some(c) if !c.is_empty() => cars.iter().position(|k| {
                k.section.eq_ignore_ascii_case(c)
                    || car_number(&k.section).map(|n| n.to_string()).as_deref() == Some(c)
            }),
            _ if opened_cars && !cars.is_empty() => Some(0),
            _ => None,
        };

        Self {
            root,
            tracks,
            track,
            skies,
            sky: None,
            darkness: 0,
            cars,
            car,
            headlights: false,
            brakes: 0,
            damage: 0,
            car_lod: None,
            wireframe: false,
            bilinear: true,
            builds: 0,
            filter: String::new(),
            requested: true,
            info: None,
            error: None,
            frontend,
        }
    }

    /// The chosen track.
    pub fn current_track(&self) -> Option<&Track> {
        self.tracks.get(self.track)
    }
}
