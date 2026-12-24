//! The actions of the `.ls` commands: what the engine does with each one.
//!
//! [`crate::ls`] separates the instructions; this module says what each command means, from the
//! game's interpreter `RunLevelScript` (`0x48a430`): a chain of comparisons in which each command
//! reads its fields from the file cursor and writes them to a global or a structure. Fields are
//! read as tokens, integers or decimals in 12-bit fixed point.

use std::collections::{BTreeMap, BTreeSet};

use crate::ls::LevelScript;

//
// Fields and commands
//

/// How a field of the `.ls` is read (and so its unit).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reader {
    /// `FUN_00489f90`: a token (name/model). Stops at the space.
    Token,
    /// `FUN_0048a390`: a file path (letters, digits, `\`, `.`, `_`; converted to lower case). Only
    /// `INCLUDE`.
    TrackPath,
    /// `FUN_0048a040`: raw integer (`-` allowed).
    Int,
    /// `FUN_0048a0e0`: raw unsigned integer.
    IntWithoutSign,
    /// `FUN_0048a140` / `FUN_0048a260`: a decimal read as 12-bit fixed point (`4096 = 1.0`); `a260`
    /// stores it as `f32`.
    Decimal,
}

impl Reader {
    /// Short name for the reports.
    pub fn name(self) -> &'static str {
        match self {
            Reader::Token => "token",
            Reader::TrackPath => "path",
            Reader::Int => "int",
            Reader::IntWithoutSign => "int+",
            Reader::Decimal => "fixed12",
        }
    }
}

/// Which scope the command belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scope {
    /// Always valid (the track script / the engine).
    General,
    /// Only has an effect after a `CAR`: it writes to the last car created
    /// (`(&0x004bd410)[(0x006c235c - 1) * 6]`).
    Car,
}

/// The number of fields of a command.
#[derive(Debug, Clone, Copy)]
pub enum Shape {
    /// Always the same number of fields (in this order).
    Fixed(&'static [Reader]),
    /// The number varies; the text says how it is counted.
    Variable(&'static str),
}

/// A `.ls` command and what the engine does with it.
#[derive(Debug, Clone, Copy)]
pub struct Controller {
    /// The keyword, as in the `.ls`.
    pub name: &'static str,
    /// The fields the engine reads (without the keyword).
    pub shape: Shape,
    /// Where it writes (global/structure, with the address), as text.
    pub write: &'static str,
    /// When that is used.
    pub when: &'static str,
    /// The scope.
    pub scope: Scope,
}

use Reader::{TrackPath, Decimal, Int, IntWithoutSign, Token};

/// The command table of the interpreter `RunLevelScript` (`0x48a430`): all those it compares, in
/// the order it compares them.
pub const CONTROLS: &[Controller] = &[
    Controller {
        name: "INCLUDE",
        shape: Shape::Fixed(&[TrackPath]),
        write: "opens the file: `..\\data\\` + the path (0x004a6670 + the target) and calls `RunLevelScript(new, 1)`, recursive",
        when: "at load time, right after the line with the `INCLUDE`",
        scope: Scope::General,
    },
    Controller {
        name: "LOADMOVER",
        shape: Shape::Fixed(&[Token, Int, Int, Int, Int, Int, Int, Int, Int]),
        write: "entity of `0x5a0` B (class 0x0049bc78): +0x24/+0x28/+0x2c = x/y/z, +0x10 = mass, +8 = inertia, +0x6c/+0x70/+0x74 = angles; `FUN_00485c90` builds the matrix and does `position >> 6`; registered in `(&0x004bd410)[0x006c2364 * 6 + 4]`",
        when: "at load time; the entity enters the object simulation",
        scope: Scope::General,
    },
    Controller {
        name: "FIREWORKS",
        shape: Shape::Fixed(&[Int, Int, Int]),
        write: "`(&0x004a92cc)[0x004a9358 * 3]` onwards (+0/+4/+8); count in `0x004a9358`",
        when: "in the race (fireworks)",
        scope: Scope::General,
    },
    Controller {
        name: "CHECKPOINT",
        shape: Shape::Fixed(&[Int]),
        write: "`(&0x004bc7e0)[0x006c2360]`; count in `0x006c2360`",
        when: "in the race (progress/laps)",
        scope: Scope::General,
    },
    Controller {
        name: "CAMERAFOLLOW",
        shape: Shape::Fixed(&[Int, Int, Int, Int]),
        write: "`(&0x004a809c)[0x004a9354 * 9]` = x, +0xa0 = y, +0xa4 = z, +0xbc = the 4th field; sets `(&0x004a80ba)[idx * 0x12] = 0` ('follow')",
        when: "in the race (the camera that follows the car)",
        scope: Scope::General,
    },
    Controller {
        name: "CAMERAFIXED",
        shape: Shape::Fixed(&[Int, Int, Int, Int, Int, Int, Int, Int, Int, Int, Int, Int]),
        write: "`(&0x004a809c)[0x004a9354 * 9]` = x, +0xa0 = y, +0xa4 = z (`i32`); then **9 `i16`** at `+0x0c..+0x1c` of the same `0x24` B record; sets `(&0x004a80ba)[idx * 0x12] = 1` ('fixed'). The files have **13** tokens (12 read + 1 ignored)",
        when: "in the race (still camera): 3 positions + 9 orientation fields",
        scope: Scope::General,
    },
    Controller {
        name: "POINTSOUND",
        shape: Shape::Fixed(&[Int, Int, Int, Int]),
        write: "`(&0x004b0798)[0x004b0770 * 0x10]` onwards (+0/+4/+8/+0xc); count in `0x004b0770`",
        when: "in the race (a sound at a point of the track)",
        scope: Scope::General,
    },
    Controller {
        name: "CG1",
        shape: Shape::Fixed(&[Int, Int]),
        write: "`0x00a2296c`, `0x00a22968` (globals that `CAR` applies in `FUN_004551e0`)",
        when: "in the next `CAR` (only the last `CG1` before the `CAR` counts)",
        scope: Scope::General,
    },
    Controller {
        name: "CG2",
        shape: Shape::Fixed(&[Int, Int]),
        write: "`0x00a22964`, `0x00a22960` (like `CG1`)",
        when: "in the next `CAR`",
        scope: Scope::General,
    },
    Controller {
        name: "CAR",
        shape: Shape::Fixed(&[Token]),
        write: "**creates a car** with `FUN_00489240` (0x27ac B): loads the model `LMCARnn`, puts it in `(&0x004bd410)[0x006c235c * 6]` and `(&0x004bd414)[0x006c235c * 6]`, and `0x006c235c` becomes the 'current car' (`+0x14` and `+0x554 + 0xf0`); limit of 0x30 cars. The car **number** comes from **characters 5 and 6** of the name (`param_3[5]`/`param_3[6]` of `LMCARnn`) and goes to `+0x90`",
        when: "at load time; then **all** the commands of `Car` scope write to the last car",
        scope: Scope::General,
    },
    Controller {
        name: "GLARE",
        shape: Shape::Fixed(&[Int, Int, Int, Int, Int]),
        write: "in the **current car**: `+0x1f88 + i*4` = the 1st field (i = `+0x1f84`, which is incremented); then 3 **interpolated** values (`(100-a)*A + a*B` / 100) at `+0x1fe8 + i*8` (`i16`), `+0x1fea`, `+0x1fec`; and the 5th at `+0x1fb8 + i*4`",
        when: "in the race (positions/glows of the car lights)",
        scope: Scope::Car,
    },
    Controller {
        name: "SAMPLESET",
        shape: Shape::Fixed(&[Int]),
        write: "in the **current car**: `+0x2658` = (byte) the field",
        when: "in the race (choice of the engine sound sample/mesh)",
        scope: Scope::Car,
    },
    Controller {
        name: "SHORTINTRO",
        shape: Shape::Fixed(&[IntWithoutSign]),
        write: "in the **current car**: `+0x265c`",
        when: "at load time (short entry animation)",
        scope: Scope::Car,
    },
    Controller {
        name: "LONGINTRO",
        shape: Shape::Fixed(&[IntWithoutSign]),
        write: "in the **current car**: `+0x2660`",
        when: "at load time (long entry animation)",
        scope: Scope::Car,
    },
    Controller {
        name: "LEMANSINTRO",
        shape: Shape::Fixed(&[IntWithoutSign]),
        write: "in the **current car**: `+0x2664`",
        when: "at load time (Le Mans entry animation)",
        scope: Scope::Car,
    },
    Controller {
        name: "CAMPOS",
        shape: Shape::Fixed(&[Int, Int, Int]),
        write: "in the **current car**: 3 `i32` at `+0x2048/+0x204c/+0x2050`, **interpolated** between two limits of the car with the field's percentage (`(100-a)*A + a*B` / 100)",
        when: "in the race (position of the camera/car mesh)",
        scope: Scope::Car,
    },
    Controller {
        name: "CAMPOS2",
        shape: Shape::Fixed(&[Int, Int, Int]),
        write: "in the **current car**: 3 `i32` at `+0x2054/+0x2058/+0x205c` (like `CAMPOS`)",
        when: "in the race",
        scope: Scope::Car,
    },
    Controller {
        name: "CAMPOS3",
        shape: Shape::Fixed(&[Int, Int, Int]),
        write: "in the **current car**: 3 `i32` at `+0x2060/+0x2064/+0x2068` (like `CAMPOS`)",
        when: "in the race",
        scope: Scope::Car,
    },
    Controller {
        name: "AISPEED",
        shape: Shape::Fixed(&[Int, Int]),
        write: "in the **current car**: `+0x2184` = the 2nd field, **but only** when the 1st field equals the track number (`DAT_006eac30`, minus `0x14` above `0x14`); otherwise the 2nd is read and discarded",
        when: "in the race (AI speed, per car and per track)",
        scope: Scope::Car,
    },
    Controller {
        name: "QUALIFY",
        shape: Shape::Fixed(&[Int, Int, Int, Int]),
        write: "in the **current car**: `+0x24f0` = the 2nd field, **only** when the 1st matches the track number (`DAT_006eac30`, minus `0x14` above `0x14`; `0x48b6fe..0x48b753`); the other 2 are always read",
        when: "in the race (qualifying time/state)",
        scope: Scope::Car,
    },
    Controller {
        name: "SPLITS",
        shape: Shape::Fixed(&[Decimal, Decimal]),
        write: "`0x006c1ab8`, `0x006c1abc`: **`f32`** (the field is 12-bit fixed point, `a260` divides by 4096)",
        when: "in the race (sector times)",
        scope: Scope::General,
    },
    Controller {
        name: "MAXSPEED",
        shape: Shape::Fixed(&[Int]),
        write: "in the **current car**: `+0x5a0` = `(v * 0x2d2a8 / 3600) * 0x40 / 30` (with `v` in km/h)",
        when: "in the race (the car's top speed)",
        scope: Scope::Car,
    },
    Controller {
        name: "NONIGHT",
        shape: Shape::Fixed(&[]),
        write: "**nothing**: the `NONIGHT` path is just a `JMP` to the end of the instruction (`0x0048c883: JZ 0x0048c52f`, the same target as an empty line). It is recognised and **does nothing** in this version. The two globals the script startup prepares (`0x004a9370` = 0x400 and `0x004a9374` = 0xc00) are only written in the `exe`",
        when: "—",
        scope: Scope::General,
    },
    Controller {
        name: "SETFIRE",
        shape: Shape::Fixed(&[Int, Int, Int, Int]),
        write: "`0x006fd844`, `0x006fd848`, `0x006fd84c`, `0x006fd850`",
        when: "in the race (the car fire; `Lf dX dY dZ`)",
        scope: Scope::General,
    },
    Controller {
        name: "FIREPOS",
        shape: Shape::Fixed(&[Int, Int, Int]),
        write: "in the **current car**: 3 `i32` at `+0x206c/+0x2070/+0x2074`, **interpolated** (`(100-a)*A + a*B` / 100)",
        when: "in the race (where the fire starts on the car)",
        scope: Scope::Car,
    },
    Controller {
        name: "SETSPRAY",
        shape: Shape::Fixed(&[Int, Int, Int, Int, Int, Int, Int, Int, Int]),
        write: "`0x007062b8`, `0x007062bc`, `0x007062c0`, `0x007062c4`, \
                  `0x007062c8`, `0x007062cc` (`i32`) e `0x007062d0/.d1/.d2` (**bytes**)",
        when: "in the race (the spray: `Lf dX dY dZ S1 S2 R G B`)",
        scope: Scope::General,
    },
    Controller {
        name: "SETWATERFALL",
        shape: Shape::Fixed(&[Int, Int, Int, Int, Int, Int, Int, Int, Int]),
        write: "`0x007062fc`, `0x00706300`, `0x00706304` (`i32`), \
                  `0x00706308/.09/.0a` (**bytes**), `0x0070630c`, `0x00706310`, \
                  `0x00706314` (`i32`)",
        when: "only `0x00706300`/`0x00706304` have a reader (`0x4065e5`/`0x4065c7`: the size of particle `0x3e4`, which no code creates); the other 7 have none. No `.ls` uses this command: dead data",
        scope: Scope::General,
    },
    Controller {
        name: "WATERFALL",
        shape: Shape::Fixed(&[Int, Int, Int]),
        write: "`(&0x00706318)[0x00706460 * 0xc]` and +4/+8 (**max. 4**; the 5th does a `return`)",
        when: "— **no reader**: the table `0x00706318` is only referenced here and the count `0x00706460` is only read by this command; no `.ls` uses it",
        scope: Scope::General,
    },
    Controller {
        name: "SETMATERIAL",
        shape: Shape::Variable(
            "1 token (the name -> type) and then 16 to 30 numbers: the 12 fixed ones + the Skid switch + 3 Skid values (only if the switch is != 0) + the cloud counter + 11 cloud values (only if the counter is > 0) + 2 (S/Out)",
        ),
        write: "**table of 12 records of `0x60` (96) B** at `0x004bcf6c`, in the record of the **type** given by the name (see [`MATERIALS`]): +0x00 WF, +0x04 Res, +0x08 Slip, +0x0c BF, +0x10 E, +0x14 R, +0x20 BD (`f32`), +0x24 BMMin, +0x26 BMMax (`i16`), +0x18 SAF, +0x1c MaxBF (`*131/4096`), +0x28 NT, +0x30 SkidOn, +0x2c/.2d/.2e Skid R/G/B, +0x34 clouds, +0x38 Life, +0x3c Size1, +0x40/.41/.42 colour R/G/B, +0x44/.48/.4c dX/dY/dZ, +0x50 mode, +0x54 texture id, +0x58 'always', +0x59 S, +0x5a Out",
        when: "in the physics (the wheel reads `trk_material[+3]` -> this record, `FUN_00483a40`), in the body (`CarUpdateBody*`), in the particle cloud and in the sound (`MATERIALSOUND`)",
        scope: Scope::General,
    },
    Controller {
        name: "MATERIALSOUND",
        shape: Shape::Fixed(&[Token, Int]),
        write: "1 token (the name -> type) and an integer at `(&0x004bcfc8)[type * 0x60]` (the sound of the type)",
        when: "in the race (wheel sound per material)",
        scope: Scope::General,
    },
    Controller {
        name: "FIRE14",
        shape: Shape::Fixed(&[]),
        write: "`0x006fd7e0 = 1`",
        when: "— **no reader** in `lemans.exe` (only writes: this command and the resets `0x420a88`/`0x4231ff`); dead data",
        scope: Scope::General,
    },
    Controller {
        name: "BELOW14",
        shape: Shape::Fixed(&[]),
        write: "`0x006fd408 = 1`",
        when: "— **no reader** in `lemans.exe` (only writes: this command and the resets `0x420a8f`/`0x423206`); dead data",
        scope: Scope::General,
    },
    Controller {
        name: "BELOW15",
        shape: Shape::Fixed(&[]),
        write: "`0x006fd409 = 1`",
        when: "— **no reader** in `lemans.exe` (only writes: this command and the resets `0x420a96`/`0x42320d`); dead data",
        scope: Scope::General,
    },
    Controller {
        name: "DARK14",
        shape: Shape::Fixed(&[]),
        write: "`0x0070628c = 1`",
        when: "— **no reader** in `lemans.exe` (only writes: this command and the resets `0x420a9d`/`0x423214`); dead data",
        scope: Scope::General,
    },
    Controller {
        name: "LIT15",
        shape: Shape::Fixed(&[]),
        write: "`0x0070628d = 1`",
        when: "— **no reader** in `lemans.exe` (only writes: this command and the resets `0x420aa4`/`0x42321b`); dead data",
        scope: Scope::General,
    },
    Controller {
        name: "EXIT",
        shape: Shape::Fixed(&[]),
        write: "prints `Leaving early!` (0x004a6420) and **leaves the script**",
        when: "at load time, immediately",
        scope: Scope::General,
    },
    Controller {
        name: "WCONDNUM",
        shape: Shape::Fixed(&[Int]),
        write: "`0x00a281c8` = number of conditions; `0x00a281cc = 0`; prepares the weather table (`FUN_00496660`)",
        when: "when the `.ws`/weather is loaded",
        scope: Scope::General,
    },
    Controller {
        name: "WCOND",
        shape: Shape::Fixed(&[Int, Int, Int, Decimal, Int, Int, Int, Int, Int]),
        write: "a `0x18` B record per condition at `*0x00a281b4`: +0/.1/.2 (**bytes**), +4 (**`f32`** = the 4th field, fog distance), +8/+0xa/+0xc (**`u16`** = the fog colour R/G/B), +0x10 and +0x14 (`i32`); count in `0x00a281cc`",
        when: "when loading the weather",
        scope: Scope::General,
    },
    Controller {
        name: "WCONDTABLE",
        shape: Shape::Variable(
            "1 + N*N: an integer (the row) and then `WCONDNUM` integers (the row of the `N x N` matrix)",
        ),
        write: "`(*(*0x00a281b8) + (*0x00a281b8)[2] * linha)[i * 4]`",
        when: "when loading the weather",
        scope: Scope::General,
    },
    Controller {
        name: "CROWDNAME",
        shape: Shape::Fixed(&[Token]),
        write: "`(&0x0070635c)[0x0070645c * 0x40]` (a 0x40 string); count in `0x0070645c`, **max. 4** (`4 < 0x0070645c` -> error 'Too many crowd names')",
        when: "in the race (name of the crowd)",
        scope: Scope::General,
    },
    Controller {
        name: "SPEEDUP",
        shape: Shape::Fixed(&[Decimal]),
        write: "`0x006c1a6c` (**`f32`**; it was `1.0` at startup)",
        when: "in the race (speeds up time)",
        scope: Scope::General,
    },
    Controller {
        name: "SLOWDOWN",
        shape: Shape::Fixed(&[Decimal]),
        write: "`0x006c15e0` (**`f32`**; it was `1.0` at startup)",
        when: "in the race (slows time down)",
        scope: Scope::General,
    },
    Controller {
        name: "SCROLLSPEED",
        shape: Shape::Fixed(&[Int, Decimal, Decimal, Int, Int, Int, Int]),
        write: "`(&0x006fb790)[index * 4]` and +4 (**`f32`**), and 4 `i16` in the same `16` B record (at `+0x08/+0x0a/+0x0c/+0x0e`)",
        when: "at load time **and** in the mesh reader of the `.trk` (`ReadTrackMeshRecords`, which reads the same `0x006fb790`): the offset of the scrolling textures",
        scope: Scope::General,
    },
    Controller {
        name: "MISSEDPITSEGMENT",
        shape: Shape::Fixed(&[Int]),
        write: "`0x004bd3f4`",
        when: "in the race (missing pit segment)",
        scope: Scope::General,
    },
    Controller {
        name: "SWAPPIT",
        shape: Shape::Fixed(&[Int]),
        write: "`0x004bd984 = (campo != 0)`",
        when: "in the race (swap the side of the pits)",
        scope: Scope::General,
    },
    Controller {
        name: "TUNNEL",
        shape: Shape::Fixed(&[Int, Int]),
        write: "`(&0x004a93ac)[0x004a935c * 2]` and `(&0x004a93b0)[...]`; count in `0x004a935c`",
        when: "in the race (tunnels)",
        scope: Scope::General,
    },
    Controller {
        name: "NARROWPIT",
        shape: Shape::Fixed(&[]),
        write: "`0x004bd954 = 1` (**reads no field**; the files have 1 number, which is ignored)",
        when: "in the race",
        scope: Scope::General,
    },
    Controller {
        name: "NARROWPIT2",
        shape: Shape::Fixed(&[]),
        write: "`0x004bd955 = 1`",
        when: "in the race",
        scope: Scope::General,
    },
];

/// The command with that name, if known.
pub fn controller(name: &str) -> Option<&'static Controller> {
    CONTROLS.iter().find(|c| c.name == name)
}

/// Whether the command is known and its scope.
pub fn scope(name: &str) -> Option<Scope> {
    controller(name).map(|c| c.scope)
}

/// Whether a token of the `.ls` is glued to the start of the next instruction: digits (with an
/// optional `-`) followed at once by letters, sometimes with a corrupted character between them.
pub fn stuck_token(t: &str) -> bool {
    let cs: Vec<char> = t.chars().collect();
    let mut i = 0;
    if cs.first() == Some(&'-') {
        i += 1;
    }
    let d0 = i;
    while cs.get(i).is_some_and(|c| c.is_ascii_digit()) {
        i += 1;
    }
    if i == d0 {
        return false;
    }
    // A non-ASCII character (the corrupted byte left in place of the separator).
    if cs.get(i).is_some_and(|c| !c.is_ascii()) {
        i += 1;
    }
    let l0 = i;
    while cs.get(i).is_some_and(|c| c.is_ascii_uppercase()) {
        i += 1;
    }
    i - l0 >= 2 && i == cs.len()
}

/// How many instructions of this `.ls` have a glued token (see [`stuck_token`]).
pub fn glued_lines(ls: &LevelScript) -> usize {
    ls.commands
        .iter()
        .filter(|c| c.args.iter().any(|a| stuck_token(a)))
        .count()
}

//
// The 11 material types
//

/// The names `SETMATERIAL` accepts, with the type index the engine gives them (the row of the table
/// at `0x004bcf6c`).
pub const MATERIALS: &[(&str, u8)] = &[
    ("SOLID", 0),
    ("SAND", 1),
    ("TARMAC", 2),
    ("LIQUID", 4),
    ("WOOD", 5),
    ("SNOW", 6),
    ("WATER", 7),
    ("GRAVEL", 8),
    ("ROUGHSAND", 9),
    ("ROCK", 10),
    ("SPECIAL", 11),
];

/// The material type of a name, if `SETMATERIAL` knows it.
pub fn material_kind(name: &str) -> Option<u8> {
    MATERIALS
        .iter()
        .find(|(n, _)| n.eq_ignore_ascii_case(name))
        .map(|(_, t)| *t)
}

//
// The 3 forms of SETMATERIAL
//

/// The three forms `SETMATERIAL` takes in the real files (126 materials of the 14 tracks).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MaterialShape {
    /// 16 numbers: the 12 fixed ones + the *Skid* switch (`0`) + the cloud counter + `S`/`Out`.
    WithoutSkidWithoutClouds,
    /// 19 numbers: with *Skid* (switch + R/G/B) and without clouds.
    WithSkidWithoutClouds,
    /// 30 numbers: with *Skid* and the 11 cloud values.
    WithSkidWithClouds,
}

/// The form of the `SETMATERIAL` from the number of numeric fields (without the name). `None` if it
/// is none of the three.
pub fn material_shape(numeric_fields: usize) -> Option<MaterialShape> {
    match numeric_fields {
        16 => Some(MaterialShape::WithoutSkidWithoutClouds),
        19 => Some(MaterialShape::WithSkidWithoutClouds),
        30 => Some(MaterialShape::WithSkidWithClouds),
        _ => None,
    }
}

//
// Report (used by the example and the tests)
//

/// What was seen of a `SETMATERIAL` in a real file: the name, the number of numeric fields and the
/// form.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ObservedMaterial {
    /// The material name (the 1st token).
    pub name: String,
    /// The matching type, if the engine knows it.
    pub kind: Option<u8>,
    /// How many numeric fields came after the name.
    pub numeric_fields: usize,
    /// The form, if it is one of the three.
    pub shape: Option<MaterialShape>,
}

/// The (distinct) field counts a command had in a file.
pub type Widths = BTreeMap<String, BTreeSet<usize>>;

/// The summary of a `.ls`: counts, widths and the materials seen.
#[derive(Debug, Clone, Default)]
pub struct Report {
    /// How many instructions of each command.
    pub counts: BTreeMap<String, usize>,
    /// The distinct numbers of fields each command had.
    pub widths: Widths,
    /// The `SETMATERIAL`, typed.
    pub materials: Vec<ObservedMaterial>,
    /// The commands the interpreter does not know (should be zero).
    pub unknown: Vec<String>,
}

/// Summarises a parsed `.ls`.
pub fn report(ls: &LevelScript) -> Report {
    let mut r = Report::default();

    for c in &ls.commands {
        *r.counts.entry(c.keyword.clone()).or_insert(0) += 1;
        r.widths
            .entry(c.keyword.clone())
            .or_default()
            .insert(c.args.len());

        if controller(&c.keyword).is_none() && !r.unknown.contains(&c.keyword) {
            r.unknown.push(c.keyword.clone());
        }

        if c.keyword == "SETMATERIAL" {
            r.materials.push(observed_material(c));
        }
    }

    r
}

/// Types a `SETMATERIAL`.
pub fn observed_material(c: &crate::ls::LsCommand) -> ObservedMaterial {
    let name = c.arg(0).unwrap_or("").to_string();
    let numeric = c.args.len().saturating_sub(1);
    ObservedMaterial {
        kind: material_kind(&name),
        name,
        numeric_fields: numeric,
        shape: material_shape(numeric),
    }
}

//
// Notes
//
// `LOADMOVER` has one more token in the files than the engine reads (`0x0048c3dc`): the last one is
// ignored.
//

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_command_of_the_table_is_unique() {
        let mut seen = std::collections::BTreeSet::new();
        for c in CONTROLS {
            assert!(seen.insert(c.name), "repeated command: {}", c.name);
        }
    }

    #[test]
    fn material_names_are_known_and_indexable() {
        assert_eq!(material_kind("TARMAC"), Some(2));
        assert_eq!(material_kind("tarmac"), Some(2));
        assert_eq!(material_kind("SPECIAL"), Some(11));
        assert_eq!(material_kind("NADA"), None);
    }

    #[test]
    fn material_shapes_are_the_three_measured_ones() {
        assert_eq!(material_shape(16), Some(MaterialShape::WithoutSkidWithoutClouds));
        assert_eq!(material_shape(19), Some(MaterialShape::WithSkidWithoutClouds));
        assert_eq!(material_shape(30), Some(MaterialShape::WithSkidWithClouds));
        assert_eq!(material_shape(20), None);
    }

    #[test]
    fn report_counts_commands_and_materials() {
        let ls = LevelScript::parse(
            "INCLUDE x\\y.ls\n\
             SETMATERIAL TARMAC 1 2 3 4 5 6 7 8 9 10 11 12 1 2 3 4\n\
             LOADMOVER CAIXA 1 2 3 4 5 6 7 8\n\
             NAOEXISTE 1 2\n",
        );
        let r = report(&ls);
        assert_eq!(r.counts.get("LOADMOVER"), Some(&1));
        assert_eq!(r.counts.get("SETMATERIAL"), Some(&1));
        assert_eq!(r.materials.len(), 1);
        assert_eq!(r.materials[0].name, "TARMAC");
        assert_eq!(r.materials[0].kind, Some(2));
        assert_eq!(r.materials[0].numeric_fields, 16);
        assert_eq!(r.unknown, vec!["NAOEXISTE".to_string()]);
        assert_eq!(
            r.widths["LOADMOVER"].iter().copied().collect::<Vec<_>>(),
            vec![9]
        );
    }
}
