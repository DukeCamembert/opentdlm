//! **The car sheet** (the right-hand panel when a car is on the grid).
//!
//! Everything is read from the installed game: the row of the `frontend.dll` table, the
//! `default.cl` groups, the `Settings\<car>.car` setup, the livery record in `lmcars.tex` and the
//! mesh counts the engine read. Nothing comes from a hand-written list.

use std::path::Path;

use lm24_data::car_fields;
use lm24_data::car_settings::{self, CarSettings};
use lm24_data::car_table::{CarTable, FrontendCar};
use lm24_engine::car::Car;

/// The setup of the car's `.car` file.
#[derive(Debug, Clone)]
pub struct CarSetup {
    /// The file name (e.g. `LMCAR74.car`).
    pub file: String,
    /// How many fields the file had (27 = 108 B, or 26 = 104 B).
    pub fields: usize,
    /// The 27 values, already clamped.
    pub values: [i32; car_settings::FIELDS],
}

/// A car sheet, ready for the panel.
#[derive(Debug, Clone, Default)]
pub struct CarSheet {
    /// The section (`LMCAR45`).
    pub name: String,
    /// The row of the `frontend.dll` table (`None` = not among the 44, or the table was not read).
    pub frontend: Option<FrontendCar>,
    /// Whether the `frontend.dll` table was read.
    pub frontend_read: bool,
    /// The `default.cl` groups the car is in (`g0 LE MANS RACE`, ...).
    pub groups: Vec<String>,
    /// Whether `default.cl` was read.
    pub cl_read: bool,
    /// The `.car` setup (`None` = no file).
    pub setup: Option<CarSetup>,
    /// The livery record in `lmcars.tex` (`99 − n`), with its name and format.
    pub livery: Option<String>,
    /// Body vertices.
    pub vertices: usize,
    /// Body faces.
    pub faces: usize,
    /// Faces without culling (the engine draws both sides).
    pub without_cull: usize,
    /// Material records of the section.
    pub materials: usize,
    /// The faces of each LOD strip (`pre[4..7]`).
    pub faces_per_strip: [usize; 4],
}

/// The car number in the section name: `LMCAR07` → `Some(7)`; anything else → `None`.
pub fn car_number(name: &str) -> Option<u32> {
    name.strip_prefix("LMCAR")
        .or_else(|| name.strip_prefix("lmcar"))
        .and_then(|n| n.parse().ok())
}

/// The **livery** record in `lmcars.tex`: **`99 − n`**.
pub fn livery_record(car_name: &str) -> Option<usize> {
    car_number(car_name).map(|n| 99usize.saturating_sub(n as usize))
}

impl CarSheet {
    /// Reads the sheet of `car` from the installation at `root`.
    pub fn read(
        root: &Path,
        car: &Car,
        frontend: Option<&CarTable>,
        tex: Option<&lm24_data::tex_cars::CarTexFile>,
    ) -> Self {
        let name = car.name.clone();
        let number = car_number(&name);
        let folder = lm24_core::game_dir::cars_trk(root)
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_default();

        let list = car_settings::open_cl(folder.join("default.cl")).ok();
        let groups = match (&list, number) {
            (Some(l), Some(n)) => l
                .groups
                .iter()
                .enumerate()
                .filter(|(_, g)| g.cars.contains(&(n as u16)))
                .map(|(i, g)| {
                    if g.label.is_empty() {
                        format!("g{i}")
                    } else {
                        format!("g{i} {}", g.label)
                    }
                })
                .collect(),
            _ => Vec::new(),
        };

        let car_path = folder.join("Settings").join(format!("{name}.car"));
        let setup = std::fs::read(&car_path)
            .ok()
            .and_then(|b| CarSettings::parse(&b).ok())
            .map(|s| CarSetup {
                file: format!("{name}.car"),
                fields: s.len(),
                values: s.sanitized(),
            });

        let livery = livery_record(&name).and_then(|i| {
            let t = tex?.textures.get(i)?;
            let palette = if t.palette_index == u32::MAX {
                "no palette".to_string()
            } else {
                format!("palette #{}", t.palette_index)
            };
            Some(format!("record {i} '{}' ({:?}, {palette})", t.name(), t.format))
        });

        let mut faces_per_strip = [0usize; 4];
        for (k, n) in faces_per_strip.iter_mut().enumerate() {
            let (a, b) = car.lod_strip(k as u32);
            *n = b.saturating_sub(a);
        }

        Self {
            frontend: match (frontend, number) {
                (Some(t), Some(n)) => t.car(n).cloned(),
                _ => None,
            },
            frontend_read: frontend.is_some(),
            groups,
            cl_read: list.is_some(),
            setup,
            livery,
            vertices: car.mesh.vertices.len(),
            faces: car.mesh.faces.len(),
            without_cull: car
                .mesh
                .faces
                .iter()
                .filter(|f| f.first >= 0 && f.without_cull())
                .count(),
            materials: car.materials.len(),
            faces_per_strip,
            name,
        }
    }

    /// The panel rows (label, value).
    pub fn rows(&self) -> Vec<(&'static str, String)> {
        let mut v = Vec::new();
        v.push((
            "Frontend",
            match (self.frontend_read, &self.frontend) {
                (false, _) => "could not read Bin\\frontend.dll".to_string(),
                (true, Some(c)) => format!("{} / {}", c.team, c.model),
                (true, None) => "not among the 44 cars of the table".to_string(),
            },
        ));
        if let Some(c) = &self.frontend {
            v.push((
                "Bars",
                format!(
                    "Speed {} · Accel {} · Handling {} · Brake {}",
                    c.speed, c.acceleration, c.stability, c.braking
                ),
            ));
        }
        v.push((
            "Grid",
            if !self.cl_read {
                "could not read default.cl".to_string()
            } else if self.groups.is_empty() {
                "in no default.cl group".to_string()
            } else {
                let in_g0 = self.groups.iter().any(|g| g.starts_with("g0"));
                format!(
                    "{}{}",
                    self.groups.join(", "),
                    if in_g0 { "" } else { " (not in g0, the only one the game reads)" }
                )
            },
        ));
        v.push((
            "Setup",
            match &self.setup {
                None => "no .car (the engine uses default.car)".to_string(),
                Some(a) => {
                    let x = &a.values;
                    let gears = if x[20] == car_settings::MIN[20] { 5 } else { 6 };
                    let tyre = ["HARD", "SOFT", "INTERS", "WETS"]
                        .get(x[10].clamp(0, 3) as usize)
                        .copied()
                        .unwrap_or("?");
                    format!(
                        "{} ({} fields) · {gears} gears · {tyre} tyres · brakes {} · rpm \
                         {}/{}/{} · power {} · AI {:.2}",
                        a.file,
                        a.fields,
                        x[8],
                        car_fields::rpm(x[22]),
                        car_fields::rpm(x[23]),
                        car_fields::rpm(x[24]),
                        car_fields::power(x[12]),
                        x[26] as f32 / 4096.0
                    )
                }
            },
        ));
        v.push((
            "Livery",
            self.livery.clone().unwrap_or_else(|| "no record".to_string()),
        ));
        v.push((
            "Mesh",
            format!(
                "{} vertices · {} faces ({} without culling) · {} materials",
                self.vertices, self.faces, self.without_cull, self.materials
            ),
        ));
        v.push((
            "LOD strips",
            format!(
                "{} / {} / {} / {} faces",
                self.faces_per_strip[0],
                self.faces_per_strip[1],
                self.faces_per_strip[2],
                self.faces_per_strip[3]
            ),
        ));
        v
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn number_and_livery_come_from_the_section_name() {
        assert_eq!(car_number("LMCAR07"), Some(7));
        assert_eq!(car_number("lmcar45"), Some(45));
        assert_eq!(car_number("BODY"), None);
        assert_eq!(livery_record("LMCAR02"), Some(97));
        assert_eq!(livery_record("XYZ"), None);
    }
}
