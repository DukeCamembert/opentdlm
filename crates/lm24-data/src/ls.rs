//! Parser of the `.ls` ("level script").
//!
//! The `.ls` is plain text with bit `0x80` of each byte toggled (see [`crate::obfuscation`]).
//! Decoded, it is a script by lines: the first word is the command and the rest are its arguments,
//! separated by spaces; `;` starts a comment.

use std::fmt;
use std::path::Path;

use crate::obfuscation;

/// An instruction of a line: command + arguments.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LsCommand {
    /// Line number in the file (1-based), for messages.
    pub line: usize,
    /// The command (first word), e.g. `SETMATERIAL`.
    pub keyword: String,
    /// The arguments (the other words), in order.
    pub args: Vec<String>,
}

impl LsCommand {
    /// Argument `i` as text.
    pub fn arg(&self, i: usize) -> Option<&str> {
        self.args.get(i).map(String::as_str)
    }

    /// Argument `i` as an integer (accepts decimal; ignores what is not a number).
    pub fn arg_i64(&self, i: usize) -> Option<i64> {
        self.arg(i)?.parse().ok()
    }

    /// Argument `i` as a floating-point number.
    pub fn arg_f64(&self, i: usize) -> Option<f64> {
        self.arg(i)?.parse().ok()
    }
}

/// Error opening a `.ls`.
#[derive(Debug)]
pub enum LsError {
    /// Input/output failure.
    Io(std::io::Error),
}

impl fmt::Display for LsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            LsError::Io(e) => write!(f, "I/O error: {e}"),
        }
    }
}

impl std::error::Error for LsError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        let LsError::Io(e) = self;
        Some(e)
    }
}

impl From<std::io::Error> for LsError {
    fn from(e: std::io::Error) -> Self {
        LsError::Io(e)
    }
}

/// A parsed `.ls`.
#[derive(Debug, Clone, Default)]
pub struct LevelScript {
    /// The instructions, in file order.
    pub commands: Vec<LsCommand>,
    /// Number of lines of the file (including empty ones and comments).
    pub line_count: usize,
}

impl LevelScript {
    /// Parses text already decoded (without obfuscation).
    pub fn parse(text: &str) -> Self {
        let mut commands = Vec::new();
        let mut line_count = 0;

        for (i, raw) in text.lines().enumerate() {
            line_count = i + 1;

            // Everything after ';' is a comment.
            let content = match raw.find(';') {
                Some(p) => &raw[..p],
                None => raw,
            };
            let content = content.trim();
            if content.is_empty() {
                continue;
            }
            // Only a line whose first character is an ASCII letter is an instruction. This ignores
            // captions (`<-- ... -->`) and garbage.
            if !content.chars().next().unwrap().is_ascii_alphabetic() {
                continue;
            }

            let mut it = content.split_whitespace();
            let keyword = it.next().unwrap().to_string();
            let args = it.map(str::to_string).collect();

            commands.push(LsCommand {
                line: i + 1,
                keyword,
                args,
            });
        }

        Self {
            commands,
            line_count,
        }
    }

    /// Decodes the obfuscation (XOR `0x80`) and parses.
    pub fn from_obfuscated(bytes: &[u8]) -> Self {
        let decoded = obfuscation::toggle_high_bit(bytes);
        Self::parse(&String::from_utf8_lossy(&decoded))
    }

    /// Opens and parses a `.ls` from disk (decoding the obfuscation).
    pub fn open(path: impl AsRef<Path>) -> Result<Self, LsError> {
        Ok(Self::from_obfuscated(&std::fs::read(path)?))
    }

    /// The instructions with that command (e.g. `"SETMATERIAL"`).
    pub fn with(&self, keyword: &str) -> impl Iterator<Item = &LsCommand> + '_ {
        let keyword = keyword.to_owned();
        self.commands.iter().filter(move |c| c.keyword == keyword)
    }

    /// The targets of the `INCLUDE` instructions, in order.
    pub fn includes(&self) -> Vec<String> {
        self.commands
            .iter()
            .filter(|c| c.keyword == "INCLUDE")
            .filter_map(|c| c.args.first().cloned())
            .collect()
    }

    /// `FUN_0042c930` (called by the race startup `FUN_004235d0`) always overwrites the WF
    /// (`+0x00`) and the SAF of some materials of the `.ls`.
    pub const OVERLAY_0042C930: [(usize, i32, i32); 2] =
        [(2, 0xED8, 0x1158), (5, 0xC80, 0x12C0)];

    /// All the `SETMATERIAL`, typed.
    pub fn materials(&self) -> Result<Vec<Material>, LsParseError> {
        self.with("SETMATERIAL").map(Material::parse).collect()
    }

    /// The elasticity `E` (field 5) of each `SETMATERIAL`, in `.ls` order (=
    /// `DAT_004bcf7c[material·0x60]`).
    pub fn elasticities(&self) -> Vec<f32> {
        self.with("SETMATERIAL")
            .map(|c| Material::parse(c).map_or(0.0, |m| m.elasticity))
            .collect()
    }

    /// `E`, `BF` and `MaxBF` (Q12) of each `SETMATERIAL`, in `.ls` order, for
    /// `car_contacts::resolve_contact`.
    pub fn contact_materials(&self) -> Vec<crate::car_contacts::ContactMaterial> {
        use crate::car_contacts::{elasticity_q12, ContactMaterial};
        let mut t = vec![ContactMaterial::default(); 12];
        for c in self.with("SETMATERIAL") {
            let Ok(m) = Material::parse(c) else { continue };
            let Some(slot) =
                crate::ls_actions::material_kind(&m.name).and_then(|k| t.get_mut(usize::from(k)))
            else {
                continue;
            };
            *slot = ContactMaterial {
                elasticity: elasticity_q12(m.elasticity),
                body_friction: elasticity_q12(m.body_friction),
                // `+0x28` (`4bcf88`) = `(MaxBF*0x83)>>12` (`RunLevelScript` 0x48a430, token 11).
                max_friction: (elasticity_q12(m.max_friction) * 0x83) >> 12,
                y_half: false,
                // `tab 0x4bcf6c[m*0x60]` = +0x00 = WF of each `SETMATERIAL`.
                sum_a18b88: elasticity_q12(m.wheel_friction),
                sparks: crate::car_table_material::BodyMaterial::from_ls(&m)
                    .is_some_and(|c| c.bool_65),
            };
        }
        for (kind, wf, _) in Self::OVERLAY_0042C930 {
            t[kind].sum_a18b88 = wf as _;
        }
        t
    }

    /// The height fields per wheel (`car_wheel_height::MaterialFields`) of each `SETMATERIAL`,
    /// indexed by type (12 rows of `0x60`).
    pub fn material_fields(&self) -> Vec<crate::car_wheel_height::MaterialFields> {
        use crate::car_wheel_height::MaterialFields;
        use crate::car_contacts::elasticity_q12;
        let standard = crate::car_table_material::BodyMaterial::default();
        let mut t = vec![
            MaterialFields {
                wf: standard.grip_0c,
                roughness: standard.roughness_20,
                threshold: standard.threshold_34,
            };
            12
        ];
        for c in self.with("SETMATERIAL") {
            let Ok(m) = Material::parse(c) else { continue };
            if let Some(slot) =
                crate::ls_actions::material_kind(&m.name).and_then(|k| t.get_mut(usize::from(k)))
            {
                *slot = MaterialFields {
                    wf: elasticity_q12(m.wheel_friction) as i32,
                    roughness: m.roughness,
                    threshold: elasticity_q12(m.normal_threshold) as i32,
                };
            }
        }
        for (kind, wf, _) in Self::OVERLAY_0042C930 {
            t[kind].wf = wf;
        }
        t
    }

    /// The columns the force feedback reads (`FUN_00483a40`), by type: WF (`+0x6c`), Res (`+0x70`),
    /// BD (`+0x8c`, raw `float`) and BMMin/BMMax.
    pub fn ffb_materials(&self) -> Vec<crate::car_ffb::FfbMaterials> {
        let (surface, res) = (self.surface_tables(), self.resistances_q12());
        let mut t: Vec<_> = surface
            .iter()
            .zip(res)
            .map(|(s, i_70)| crate::car_ffb::FfbMaterials { i_6c: s.grip, i_70, f_8c: 0.0, s_90: 0, s_92: 0 })
            .collect();
        for c in self.with("SETMATERIAL") {
            let Ok(m) = Material::parse(c) else { continue };
            if let Some(slot) =
                crate::ls_actions::material_kind(&m.name).and_then(|k| t.get_mut(usize::from(k)))
            {
                slot.f_8c = m.bump_distance;
                slot.s_90 = m.bump_mag_min as i16;
                slot.s_92 = m.bump_mag_max as i16;
            }
        }
        t
    }

    /// The 3 columns of the surface table the wheel block reads, by type (12 rows): `grip` =
    /// `4bcf6c` (WF, Q12), `effort` = `4bcf74`, slip allowance = `4bcf84`.
    pub fn surface_tables(&self) -> Vec<crate::car_tire::SurfaceTable> {
        use crate::car_contacts::elasticity_q12;
        use crate::car_tire::SurfaceTable;
        let mut t = vec![SurfaceTable::default(); 12];
        for c in self.with("SETMATERIAL") {
            let Ok(m) = Material::parse(c) else { continue };
            if let Some(slot) =
                crate::ls_actions::material_kind(&m.name).and_then(|k| t.get_mut(usize::from(k)))
            {
                *slot = SurfaceTable {
                    grip: elasticity_q12(m.wheel_friction) as i32,
                    effort: m.slip,
                    gap: elasticity_q12(m.slip_angle_factor) as i32,
                };
            }
        }
        for (kind, wf, saf) in Self::OVERLAY_0042C930 {
            t[kind].grip = wf;
            t[kind].gap = saf;
        }
        t
    }

    /// The resistance `Res` (field 2) of each `SETMATERIAL` in Q12 (the game's `Decimal` reader,
    /// truncating digit by digit).
    pub fn resistances_q12(&self) -> Vec<i32> {
        let mut t = vec![0i32; 12];
        for c in self.with("SETMATERIAL") {
            let Ok(m) = Material::parse(c) else { continue };
            if let Some(slot) =
                crate::ls_actions::material_kind(&m.name).and_then(|k| t.get_mut(usize::from(k)))
            {
                // The game's `Decimal` reader (`FUN_0048a140`, digit by digit, truncating): 0.15 →
                // 409 + 204 = 613, not `round(0.15·4096)`.
                *slot = crate::car_contacts::elasticity_q12(m.resistance) as i32;
            }
        }
        t
    }

    /// All the `SETFIRE`.
    pub fn fires(&self) -> Result<Vec<Fire>, LsParseError> {
        self.with("SETFIRE").map(Fire::parse).collect()
    }

    /// All the `SETSPRAY`.
    pub fn sprays(&self) -> Result<Vec<Spray>, LsParseError> {
        self.with("SETSPRAY").map(Spray::parse).collect()
    }

    /// All the `LOADMOVER`.
    pub fn load_movers(&self) -> Result<Vec<LoadMove>, LsParseError> {
        self.with("LOADMOVER").map(LoadMove::parse).collect()
    }

    /// Count of instructions per command (for inspection).
    pub fn keyword_counts(&self) -> std::collections::BTreeMap<String, usize> {
        let mut map = std::collections::BTreeMap::new();
        for c in &self.commands {
            *map.entry(c.keyword.clone()).or_insert(0) += 1;
        }
        map
    }
}

//
// Typed commands
//

/// Error turning a command into a typed structure.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LsParseError {
    pub line: usize,
    pub keyword: String,
    pub detail: String,
}

impl fmt::Display for LsParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "line {}: {}: {}", self.line, self.keyword, self.detail)
    }
}

impl std::error::Error for LsParseError {}

fn field(cmd: &LsCommand, i: usize) -> Result<f64, LsParseError> {
    cmd.arg(i)
        .and_then(|s| s.parse::<f64>().ok())
        .ok_or_else(|| LsParseError {
            line: cmd.line,
            keyword: cmd.keyword.clone(),
            detail: format!("field {i} missing or not numeric"),
        })
}

/// Expects a command, checking the keyword.
fn expect(cmd: &LsCommand, keyword: &str) -> Result<(), LsParseError> {
    if cmd.keyword == keyword {
        Ok(())
    } else {
        Err(LsParseError {
            line: cmd.line,
            keyword: cmd.keyword.clone(),
            detail: format!("expected {keyword}"),
        })
    }
}

/// The *Skid* block of a material (skid colour).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Skid {
    pub on: i32,
    pub r: i32,
    pub g: i32,
    pub b: i32,
}

/// `SETMATERIAL <name> …`: the characteristics of a track material. Only the first 16 fields
/// (WF…SkidB) are always positional.
#[derive(Debug, Clone, PartialEq)]
pub struct Material {
    pub name: String,
    /// WF: wheel friction.
    pub wheel_friction: f32,
    /// Res: resistance.
    pub resistance: f32,
    /// Slip.
    pub slip: i32,
    /// BF: body friction.
    pub body_friction: f32,
    /// E: elasticity.
    pub elasticity: f32,
    /// R: roughness.
    pub roughness: i32,
    /// BD: bump distance.
    pub bump_distance: f32,
    /// BMMin: minimum bump magnitude.
    pub bump_mag_min: i32,
    /// BMMax: maximum bump magnitude.
    pub bump_mag_max: i32,
    /// SAF: slip angle factor.
    pub slip_angle_factor: f32,
    /// MaxBF: maximum friction.
    pub max_friction: f32,
    /// NT: normal threshold.
    pub normal_threshold: f32,
    /// The Skid block (On + colour).
    pub skid: Skid,
    /// The next fields (Clouds/Others) as they came, untyped.
    pub extra: Vec<String>,
}

impl Material {
    /// Number of numeric fields always present (`WF`…`SkidB`).
    pub const FIXED_FIELDS: usize = 16;

    pub fn parse(cmd: &LsCommand) -> Result<Self, LsParseError> {
        expect(cmd, "SETMATERIAL")?;
        let name = cmd
            .arg(0)
            .ok_or_else(|| LsParseError {
                line: cmd.line,
                keyword: cmd.keyword.clone(),
                detail: "material name missing".into(),
            })?
            .to_string();
        Ok(Self {
            name,
            wheel_friction: field(cmd, 1)? as f32,
            resistance: field(cmd, 2)? as f32,
            slip: field(cmd, 3)? as i32,
            body_friction: field(cmd, 4)? as f32,
            elasticity: field(cmd, 5)? as f32,
            roughness: field(cmd, 6)? as i32,
            bump_distance: field(cmd, 7)? as f32,
            bump_mag_min: field(cmd, 8)? as i32,
            bump_mag_max: field(cmd, 9)? as i32,
            slip_angle_factor: field(cmd, 10)? as f32,
            max_friction: field(cmd, 11)? as f32,
            normal_threshold: field(cmd, 12)? as f32,
            skid: Skid {
                on: field(cmd, 13)? as i32,
                r: field(cmd, 14)? as i32,
                g: field(cmd, 15)? as i32,
                b: field(cmd, 16)? as i32,
            },
            extra: cmd
                .args
                .get(17..)
                .map(<[String]>::to_vec)
                .unwrap_or_default(),
        })
    }
}

/// `SETFIRE <Lf> <dX> <dY> <dZ>`.
#[derive(Debug, Clone, PartialEq)]
pub struct Fire {
    pub life: f32,
    pub dx: f32,
    pub dy: f32,
    pub dz: f32,
}

impl Fire {
    pub fn parse(cmd: &LsCommand) -> Result<Self, LsParseError> {
        expect(cmd, "SETFIRE")?;
        Ok(Self {
            life: field(cmd, 0)? as f32,
            dx: field(cmd, 1)? as f32,
            dy: field(cmd, 2)? as f32,
            dz: field(cmd, 3)? as f32,
        })
    }
}

/// `SETSPRAY <Lf> <dX> <dY> <dZ> <S1> <S2> <R> <G> <B>`.
#[derive(Debug, Clone, PartialEq)]
pub struct Spray {
    pub life: f32,
    pub dx: f32,
    pub dy: f32,
    pub dz: f32,
    pub size1: f32,
    pub size2: f32,
    pub r: i32,
    pub g: i32,
    pub b: i32,
}

impl Spray {
    pub fn parse(cmd: &LsCommand) -> Result<Self, LsParseError> {
        expect(cmd, "SETSPRAY")?;
        Ok(Self {
            life: field(cmd, 0)? as f32,
            dx: field(cmd, 1)? as f32,
            dy: field(cmd, 2)? as f32,
            dz: field(cmd, 3)? as f32,
            size1: field(cmd, 4)? as f32,
            size2: field(cmd, 5)? as f32,
            r: field(cmd, 6)? as i32,
            g: field(cmd, 7)? as i32,
            b: field(cmd, 8)? as i32,
        })
    }
}

/// `LOADMOVER <name> <x> <y> <z> <mass> <inertia> <xang> <yang> <zang>`.
#[derive(Debug, Clone, PartialEq)]
pub struct LoadMove {
    pub name: String,
    pub x: f32,
    pub y: f32,
    pub z: f32,
    pub mass: f32,
    pub inertia: f32,
    pub xang: f32,
    pub yang: f32,
    pub zang: f32,
}

impl LoadMove {
    pub fn parse(cmd: &LsCommand) -> Result<Self, LsParseError> {
        expect(cmd, "LOADMOVER")?;
        let name = cmd
            .arg(0)
            .ok_or_else(|| LsParseError {
                line: cmd.line,
                keyword: cmd.keyword.clone(),
                detail: "name missing".into(),
            })?
            .to_string();
        Ok(Self {
            name,
            x: field(cmd, 1)? as f32,
            y: field(cmd, 2)? as f32,
            z: field(cmd, 3)? as f32,
            mass: field(cmd, 4)? as f32,
            inertia: field(cmd, 5)? as f32,
            xang: field(cmd, 6)? as f32,
            yang: field(cmd, 7)? as f32,
            zang: field(cmd, 8)? as f32,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = "\
INCLUDE lmcars\\lmcars.ls

; a comment
; another
        <-- field caption -->
SETMATERIAL TARMAC 0.90 0.00 0
LOADMOVER CRATE 115936 2580 62385 3 600 0 0 0
CAMERAFOLLOW -371550 2365 170293 2   ; inline comment
";

    #[test]
    fn parses_commands_and_skips_comments_and_legend() {
        let ls = LevelScript::parse(SAMPLE);
        assert_eq!(ls.commands.len(), 4);
        assert_eq!(ls.commands[0].keyword, "INCLUDE");
        assert_eq!(ls.commands[0].args, vec!["lmcars\\lmcars.ls"]);
        assert_eq!(ls.commands[1].keyword, "SETMATERIAL");
        assert_eq!(ls.commands[1].args[0], "TARMAC");
        assert_eq!(ls.commands[2].keyword, "LOADMOVER");
        assert_eq!(ls.commands[2].args.len(), 9);
        assert_eq!(ls.commands[3].keyword, "CAMERAFOLLOW");
    }

    #[test]
    fn inline_comment_is_stripped() {
        let ls = LevelScript::parse("CAMERAFOLLOW -1 2 3 2   ; this is a comment\n");
        assert_eq!(ls.commands.len(), 1);
        assert_eq!(ls.commands[0].args, vec!["-1", "2", "3", "2"]);
    }

    #[test]
    fn numeric_accessors() {
        let ls = LevelScript::parse("LOADMOVER CRATE 115936 2.5\n");
        let c = &ls.commands[0];
        assert_eq!(c.arg(0), Some("CRATE"));
        assert_eq!(c.arg_i64(1), Some(115936));
        assert_eq!(c.arg_f64(2), Some(2.5));
        assert_eq!(c.arg_i64(2), None);
        assert_eq!(c.arg(9), None);
    }

    #[test]
    fn ignores_non_ascii_and_legend_lines() {
        let ls = LevelScript::parse("\u{8A}\n<TAB>  <-- caption -->\nSETMATERIAL TARMAC 1\n");
        assert_eq!(ls.commands.len(), 1);
        assert_eq!(ls.commands[0].keyword, "SETMATERIAL");
    }

    #[test]
    fn decodes_obfuscation() {
        let mut bytes = SAMPLE.as_bytes().to_vec();
        obfuscation::toggle_high_bit_in_place(&mut bytes);
        let ls = LevelScript::from_obfuscated(&bytes);
        assert_eq!(ls.commands.len(), 4);
        assert_eq!(ls.includes(), vec!["lmcars\\lmcars.ls".to_string()]);
    }

    #[test]
    fn parses_material_with_leading_fields_extra_and() {
        let ls = LevelScript::parse(
            "SETMATERIAL TARMAC 0.90 0.00 0 0.2 0.3 64 2000.0 100 600 2.0 30.0 0.1 1 2 3 4 104 7 8 9\n",
        );
        let m = Material::parse(&ls.commands[0]).unwrap();
        assert_eq!(m.name, "TARMAC");
        assert!((m.wheel_friction - 0.90).abs() < 1e-6);
        assert!((m.bump_distance - 2000.0).abs() < 1e-3);
        assert_eq!(m.slip, 0);
        assert_eq!(m.bump_mag_max, 600);
        assert_eq!(
            m.skid,
            Skid {
                on: 1,
                r: 2,
                g: 3,
                b: 4
            }
        );
        assert_eq!(m.extra, vec!["104", "7", "8", "9"]);
    }

    #[test]
    fn contact_materials_bring_wf_in_q12_to_a18b88() {
        let ls = LevelScript::parse(
            "SETMATERIAL TARMAC 0.90 0.00 0 0.2 0.3 64 2000.0 100 600 2.0 30.0 0.1 0 0 0 0\n\
             SETMATERIAL SAND 0.5 0.00 0 0.2 0.3 64 2000.0 100 600 2.0 30.0 0.1 0 0 0 0\n",
        );
        let m = ls.contact_materials();
        assert_eq!(m.len(), 12);
        assert_eq!(m[2].sum_a18b88, 0xED8);
        assert_eq!(m[1].sum_a18b88, 0x800);
    }

    #[test]
    fn contact_friction_max_materials_is_maxbf_times_0x83_shr_12() {
        // MaxBF = 30.0 → Q12 122880 → (122880*0x83)>>12 = 3930.
        let ls = LevelScript::parse(
            "SETMATERIAL TARMAC 0.90 0.00 0 0.2 0.3 64 2000.0 100 600 2.0 30.0 0.1 0 0 0 0\n",
        );
        assert_eq!(ls.contact_materials()[2].max_friction, 3930);
        let m = Material::parse(&ls.commands[0]).unwrap();
        let expected = (crate::car_contacts::elasticity_q12(m.max_friction) * 0x83) >> 12;
        assert_eq!(ls.contact_materials()[2].max_friction, expected);
    }

    #[test]
    fn surface_table_brings_wf_slip_and_saf() {
        let ls = LevelScript::parse(
            "SETMATERIAL TARMAC 0.90 0.00 7 0.2 0.3 64 2000.0 100 600 2.0 30.0 0.1 0 0 0 0\n\
             SETMATERIAL SAND 0.90 0.00 7 0.2 0.3 64 2000.0 100 600 2.0 30.0 0.1 0 0 0 0\n",
        );
        let t = ls.surface_tables();
        assert_eq!(t.len(), 12);
        assert_eq!((t[1].grip, t[1].effort, t[1].gap), (3686, 7, 8192));
        assert_eq!((t[2].grip, t[2].effort, t[2].gap), (0xED8, 7, 0x1158));
        assert_eq!((t[5].grip, t[5].gap), (0xC80, 0x12C0));
        assert_eq!(t[7], crate::car_tire::SurfaceTable::default());
    }

    #[test]
    fn material_fields_bring_wf_roughness_and_threshold() {
        let ls = LevelScript::parse(
            "SETMATERIAL TARMAC 0.90 0.00 0 0.2 0.3 64 2000.0 100 600 2.0 30.0 0.1 0 0 0 0\n\
             SETMATERIAL SAND 0.5 0.00 0 0.2 0.3 128 2000.0 100 600 2.0 30.0 0.5 0 0 0 0\n",
        );
        let t = ls.material_fields();
        assert_eq!(t.len(), 12);
        assert_eq!((t[2].wf, t[2].roughness, t[2].threshold), (0xED8, 64, 409));
        assert_eq!((t[1].wf, t[1].roughness, t[1].threshold), (0x800, 128, 0x800));
        assert_eq!((t[7].wf, t[7].roughness, t[7].threshold), (0, 0, 0xbb8));
    }

    #[test]
    fn material_missing_leading_fields_fails() {
        let ls = LevelScript::parse("SETMATERIAL X 1 2 3 4 5 6 7 8 9 10\n");
        assert!(Material::parse(&ls.commands[0]).is_err());
    }

    #[test]
    fn parses_fire_spray_and_loadmover() {
        let ls = LevelScript::parse(
            "SETFIRE 31 20 15 20\n\
             SETSPRAY 15 30 10 30 50 150 90 80 70\n\
             LOADMOVER CRATE 115936 2580 62385 3 600 0 0 0\n",
        );
        let f = Fire::parse(&ls.commands[0]).unwrap();
        assert_eq!((f.life, f.dz), (31.0, 20.0));
        let s = Spray::parse(&ls.commands[1]).unwrap();
        assert_eq!((s.size2, s.b), (150.0, 70));
        let lm = LoadMove::parse(&ls.commands[2]).unwrap();
        assert_eq!(lm.name, "CRATE");
        assert_eq!((lm.mass, lm.inertia, lm.zang), (3.0, 600.0, 0.0));
    }
}
