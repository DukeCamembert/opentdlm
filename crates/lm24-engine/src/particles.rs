//! Particles: the effects of the car (dust, rain spray, smoke).
//!
//! Each car has a fixed list of 128 effects of `0x30` bytes at `car+0x680` ([`EFFECTS_PER_CAR`]);
//! an entry of kind `-1` is free. Writers and stepping:
//!
//! | function | address | effect |
//! |---|---|---|
//! | `SpawnSurfaceEffect` | `0x42ab30` | dust of the track material (the kind comes from the
//! `.trk`) |
//! | `SpawnWheelSmoke` | `0x42ac40` | smoke (kind `999`) |
//! | `SpawnWheelSmoke2` | `0x42ad80` | dark smoke (kind `0x3e6`) |
//! | `SpawnWheelSpray` | `0x42aec0` | rain spray (kind `0x3e5`) |
//! | `FUN_0040d190` | `0x40d190` | advances all effects by one frame |
//! | `FUN_004062d0` | `0x4062d0` | draws them |
//!
//! The numbers come from the track's `.ls` script (`SETMATERIAL`, `SETFIRE`, `SETSPRAY`). Pure
//! Rust: projection and drawing are done by `lm24-app`.

use std::fmt::Write as _;

use lm24_data::race_drawing::{
    faded_particle_color, spray_interval, effect_step, particle_uv,
    smoke_life, EFFECTS_PER_CAR, SMOKE_KIND, SMOKE_KIND_2, SPRAY_KIND,
};

//
// Constants
//

/// Kind of a free entry (`-1`).
pub const FREE: i32 = -1;

/// Kind of the waterfall (`SETWATERFALL` / `WATERFALL`): `0x3e4`. Shares the path of the smoke
/// (drift from the entry, fixed size, texture `0x6a`).
pub const CASCADE_KIND: i32 = 0x3e4;

/// Kind of the `TARMAC` material in the table of 12 records (`lm24_data::ls_actions::MATERIALS`).
/// The only one that sprays in the rain (`0x433e37`).
pub const MATERIAL_KIND_TARMAC: u8 = 2;

/// How many material kinds the table has (`0..=11`).
pub const MATERIAL_KINDS: usize = 12;

/// How many fields the `Clouds` block of `SETMATERIAL` has (including `Life`).
pub const CLOUD_FIELDS: usize = 12;

/// Threshold of strong skidding (forces the clouds with `Always == 0`): `2·(|slip0| + |slip1|) >
/// 0xab3` (`0x4338c4`).
pub const SKID_THRESHOLD: i32 = 0xab3;

/// Minimum speed for dust/spray (`0x433dd3`).
pub const PO_MINIMUM_SPEED: i32 = 3000;

/// Numerator of the dust interval: `frame % max(1, 20000/speed) == 0` (`0x433ddf`, `0x433df3`).
pub const TIME_STEP_SCALE: i32 = 20000;

/// Base half width of the smoke (`100 + trunc(progress · 50)`).
pub const SMOKE_BASE_SIZE: i32 = 100;
/// Growth of the smoke half width (`_DAT_0049a758` = `50.0`).
pub const SMOKE_STEP_SIZE: i32 = 50;

/// Colour of the second smoke (`SpawnWheelSmoke2`, `0x42ae1a`): fixed dark grey.
pub const SMOKE_2_COLOR: [u8; 3] = [0x40, 0x40, 0x40];

/// Maximum alpha (`_DAT_0049a6ac` = `255.0`).
pub const MAXIMUM_ALPHA: f32 = 255.0;

/// Minimum depth of a particle (`0xff`): closer than this it is not drawn.
pub const MINIMUM_DEPTH: i32 = 0xff;

/// Maximum of the smoke colour ramp (`_DAT_00499e9c` = `31.0`).
pub const RAMP_MAXIMUM: f32 = 31.0;

/// Period of the spray start factor (`_DAT_0049a724` = `2²⁴`).
pub const START_PERIOD: f32 = 16_777_216.0;
/// Scale of the spray start factor (`_DAT_0049a720` ≈ `0.15`).
pub const START_SCALE: f32 = 0.15;

/// Mask of the rotation angle (`0x1f` = 32 steps per turn).
pub const ROTATION_STEPS: i32 = 0x1f;
/// Shift of each rotation step (`<< 7`).
pub const ANGLE_STEP: i32 = 7;

/// Smoke colour ramp, R (`0x6fd821..0x6fd840`, 32 entries, `FUN_0045a7d0`).
pub const SMOKE_R_RAMP: [u8; 32] = [
    0x00, 0x10, 0x21, 0x29, 0x39, 0x42, 0x52, 0x5a, 0x6b, 0x7b, 0x84, 0x94, 0x9c, 0xa5, 0xb5, 0xbd,
    0xc6, 0xce, 0xd6, 0xde, 0xe7, 0xef, 0xf7, 0xf7, 0xf7, 0xf7, 0xf7, 0xf7, 0xf7, 0xf7, 0xf7, 0xf7,
];
/// Smoke colour ramp, G (`0x6fd801..0x6fd820`).
pub const SMOKE_G_RAMP: [u8; 32] = [
    0x00, 0x00, 0x00, 0x08, 0x08, 0x10, 0x10, 0x18, 0x18, 0x21, 0x29, 0x29, 0x31, 0x39, 0x42, 0x4a,
    0x52, 0x5a, 0x63, 0x6b, 0x7b, 0x84, 0x8c, 0x9c, 0xad, 0xbd, 0xc6, 0xce, 0xd6, 0xde, 0xe7, 0xef,
];
/// Smoke colour ramp, B (`0x6fd7e1..0x6fd800`).
pub const SMOKE_B_RAMP: [u8; 32] = [
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x08, 0x08, 0x10, 0x10, 0x10, 0x18, 0x21, 0x21, 0x29, 0x31, 0x39, 0x42, 0x4a,
];

/// Smoke colour at birth (index 31 of the ramps, as `SpawnWheelSmoke` writes it at `0x42ad1a`).
pub const SMOKE_COLOR_TO_SPAWN: [u8; 3] = [
    SMOKE_R_RAMP[31],
    SMOKE_G_RAMP[31],
    SMOKE_B_RAMP[31],
];

/// The frame counter of the drawing (`DAT_006fd860`) comes from outside, so it is not a constant
/// here.
pub const PO_FIRST_FRAME: u32 = 0;

//
// Random numbers (`RandModulo`, `0x452e20`)
//

/// The engine's `RandModulo(n)`: the minimal Park–Miller generator (`a = 16807`, `m = 2³¹−1`) with
/// Schrage's trick (`q = 127773`, `r = 2836`); the same as `RandBelow` (`0x452eb0`) with another
/// state.
pub trait Random {
    /// The next `RandModulo(n)`.
    fn rand_module(&mut self, n: i32) -> i32;
}

/// The engine's generator (the state of `RandModulo`, `DAT_006f239c`). The initial state is passed
/// in, so tests are deterministic.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Generator {
    /// The state (`DAT_006f239c`).
    pub state: i32,
}

impl Generator {
    /// A generator with the given state.
    pub fn with_state(state: i32) -> Self {
        Self { state }
    }

    /// The next Park–Miller number.
    pub fn next(&mut self) -> i32 {
        let hi = self.state / 127_773;
        let lo = self.state % 127_773;
        let t = 16_807 * lo - 2_836 * hi;
        self.state = if t > 0 { t } else { t + 0x7fff_ffff };
        self.state
    }
}

impl Random for Generator {
    fn rand_module(&mut self, n: i32) -> i32 {
        if n > 0 {
            self.next().rem_euclid(n)
        } else {
            n
        }
    }
}

//
// Parameters (from the `.ls`)
//

/// The *Clouds* block of a `SETMATERIAL`: the cloud of the material. The 12 fields are in the order
/// of the `.ls`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Cloud {
    /// `Life` (`+0x34`), in frames.
    pub life: i32,
    /// `Size1` (`+0x38`): base size.
    pub size_1: i32,
    /// `Size2` (`+0x3c`): growth with progress.
    pub size_2: i32,
    /// `R`, `G`, `B` (`+0x40/41/42`).
    pub color: [u8; 3],
    /// `dX`, `dY`, `dZ` (`+0x44/48/4c`).
    pub derive: [i32; 3],
    /// `TextureMode` (`+0x50`): the mode of `SetAlpha`.
    pub alpha_mode: i32,
    /// `TextureId` (`+0x54`): texture index (the particle `UV`).
    pub texture: i32,
    /// `Always` (`+0x58`): `true` = the cloud always appears; `false` = only with strong skidding.
    pub always: bool,
}

impl Cloud {
    /// The cloud of the `extra` block of a `SETMATERIAL`. `None` if `extra` is empty or `Life` is
    /// not `> 0` (the gate of `RunLevelScript`).
    pub fn from_extra(extra: &[String]) -> Option<Self> {
        let nums: Vec<i32> = extra
            .iter()
            .take(CLOUD_FIELDS)
            .filter_map(|t| t.trim().parse::<i32>().ok())
            .collect();
        if nums.len() < CLOUD_FIELDS {
            return None;
        }
        let n = Self {
            life: nums[0],
            size_1: nums[1],
            size_2: nums[2],
            color: [
                nums[3].clamp(0, 255) as u8,
                nums[4].clamp(0, 255) as u8,
                nums[5].clamp(0, 255) as u8,
            ],
            derive: [nums[6], nums[7], nums[8]],
            alpha_mode: nums[9],
            texture: nums[10],
            always: nums[11] != 0,
        };
        (n.life > 0).then_some(n)
    }
}

/// Table of clouds by material kind (the 12 records of `0x60` at `0x4bcf6c`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Clouds {
    /// The clouds by kind (`None` = no cloud).
    pub by_kind: [Option<Cloud>; MATERIAL_KINDS],
}

impl Default for Clouds {
    fn default() -> Self {
        Self {
            by_kind: [None; MATERIAL_KINDS],
        }
    }
}

impl Clouds {
    /// An empty table.
    pub fn new() -> Self {
        Self::default()
    }

    /// The cloud of a kind (`0..=11`).
    pub fn get(&self, kind: i32) -> Option<Cloud> {
        usize::try_from(kind)
            .ok()
            .and_then(|t| self.by_kind.get(t).copied().flatten())
    }

    /// Sets the cloud of a kind.
    pub fn set(&mut self, kind: u8, cloud: Cloud) {
        if let Some(slot) = self.by_kind.get_mut(kind as usize) {
            *slot = Some(cloud);
        }
    }

    /// How many clouds the table has.
    pub fn how_many(&self) -> usize {
        self.by_kind.iter().filter(|n| n.is_some()).count()
    }
}

/// Smoke parameters, from `SETFIRE` of the `.ls` (`Lf dX dY dZ`): `0x6fd844` (life), `0x6fd848`,
/// `0x6fd84c` and `0x6fd850` (drift).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct SmokeParameters {
    /// `Lf`: base of the life (each particle lives half of it plus a random part).
    pub base_life: i32,
    /// `dX`, `dY`, `dZ`.
    pub derive: [i32; 3],
}

impl SmokeParameters {
    /// Reads the 4 fields of `SETFIRE` (raw integers).
    pub fn from_fields(fields: &[i32]) -> Option<Self> {
        (fields.len() >= 4).then(|| Self {
            base_life: fields[0],
            derive: [fields[1], fields[2], fields[3]],
        })
    }
}

/// Spray parameters, from `SETSPRAY` of the `.ls` (`Lf dX dY dZ S1 S2 R G B`), stored from
/// `0x7062b8`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct SprayParameters {
    /// `Lf`: life in frames.
    pub life: i32,
    /// `dX`, `dY`, `dZ` (`dY` is a coefficient: see [`Self::derive_in_y`]).
    pub derive: [i32; 3],
    /// `S1`: base size.
    pub size_1: i32,
    /// `S2`: growth with progress.
    pub size_2: i32,
    /// `R`, `G`, `B`.
    pub color: [u8; 3],
}

impl SprayParameters {
    /// Reads the 9 fields of `SETSPRAY` (raw integers).
    pub fn from_fields(fields: &[i32]) -> Option<Self> {
        (fields.len() >= 9).then(|| Self {
            life: fields[0],
            derive: [fields[1], fields[2], fields[3]],
            size_1: fields[4],
            size_2: fields[5],
            color: [
                fields[6].clamp(0, 255) as u8,
                fields[7].clamp(0, 255) as u8,
                fields[8].clamp(0, 255) as u8,
            ],
        })
    }

    /// The `Y` drift that `SpawnWheelSpray` writes (`0x42afa3`): `(|speed|/1000) / (rain_class + 1)
    /// · dY`.
    pub fn derive_in_y(&self, speed: i32, rain_class: u8) -> i32 {
        let v = speed.abs().min(1000);
        let f = v as f32 / 1000.0;
        let scale = f / (rain_class as f32 + 1.0);
        truncate(scale * self.derive[1] as f32)
    }
}

/// Truncation to zero (`(int)` of MSVC).
pub fn truncate(x: f32) -> i32 {
    x.trunc() as i32
}

/// Index in the smoke colour ramp for a progress: `trunc((1 − progress) · 31)`.
pub fn ramp_index(progress: f32) -> usize {
    let p = progress.clamp(0.0, 1.0);
    truncate((1.0 - p) * RAMP_MAXIMUM).clamp(0, 31) as usize
}

/// Start factor of the spray: `min(1, (1 − c/2²⁴)/0.15)`, with `c` = `DAT_006c1ab0` (drawing clock,
/// in frames). It is `1` in almost every frame.
pub fn start_factor(clock: i32) -> f32 {
    ((1.0 - clock as f32 / START_PERIOD) / START_SCALE).min(1.0)
}

/// Rotation angle of a particle, in `1/4096` of a turn: `sense == 0` → `(counter & 0x1f) << 7`;
/// otherwise `(counter & 0x1f)·−0x80 + 0xfff` (`0x406a26`).
pub fn effect_angle(counter: i32, sense: i32) -> i32 {
    let this_step = (counter & ROTATION_STEPS) << ANGLE_STEP;
    if sense == 0 {
        this_step
    } else {
        (counter & ROTATION_STEPS) * -0x80 + 0xfff
    }
}

//
// State of the car and the weather
//

/// Position and orientation of the car body, to turn a local point into a world point. The matrix
/// is `body+0xa4..0xb4` (9 `i16` in Q12, row by row).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CarBody {
    /// `car+0x18/0x1c/0x20` (the position, without the `>> 6`).
    pub position: [i32; 3],
    /// `body+0xa4..0xb4` in Q12, row by row (`[m00,m01,m02, m10,m11,m12, m20,m21,m22]`).
    pub axes: [i16; 9],
    /// `car+0x206c/0x2070/0x2074`: the smoke point (local).
    pub smoke_point: [i32; 3],
    /// `[car+0x2770]+0x20/24/28` and `[car+0x2774]+0x20/24/28`: the 2 points of dust/spray (local).
    pub po_points: [[i32; 3]; 2],
    /// Material kind of the ground under the 2 wheels (`+0x2794` and `+0x278c`).
    pub wheel_material: [u8; 2],
}

impl Default for CarBody {
    fn default() -> Self {
        Self {
            position: [0, 0, 0],
            axes: [4096, 0, 0, 0, 4096, 0, 0, 0, 4096],
            smoke_point: [0, 0, 0],
            po_points: [[0, 0, 0], [0, 0, 0]],
            wheel_material: [0, 0],
        }
    }
}

impl CarBody {
    /// Local → world: `R · v >> 12 + (position >> 6)` (`0x434149`–`0x4341ef`).
    pub fn location_to_world(&self, v: [i32; 3]) -> [i32; 3] {
        let m = &self.axes;
        let mut out = [0i32; 3];
        for i in 0..3 {
            let sum = (m[i * 3] as i32) * v[0]
                + (m[i * 3 + 1] as i32) * v[1]
                + (m[i * 3 + 2] as i32) * v[2];
            out[i] = (sum >> 12) + (self.position[i] >> 6);
        }
        out
    }
}

/// The car state the original checks to create effects (`CarUpdateBodyAi`/`CarUpdateBodyPlayer`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct CarEffectState {
    /// `+0x262c`: longitudinal speed (signed).
    pub speed: i32,
    /// `+0x1e9c`: serious damage (flat tyre; `CarState::tyre_flat`). Creates smoke + dark smoke
    /// (`0x433a0c`).
    pub low_damage: bool,
    /// `+0x1e9d`: medium damage (`CarState::tyre_worn`: tyre wear in (0xc8, 0xfa] or `+0x2094>>12`
    /// in [0xe00, 0xfff)). Creates dark smoke.
    pub mean_damage: bool,
    /// `+0x21c4`: the car is off the track.
    pub outside_track: bool,
    /// Skidding: the sum of the magnitudes of the two slip values (`2·(|a| + |b|) > 0xab3`,
    /// `0x4338c4`).
    pub skid: i32,
}

impl CarEffectState {
    /// Links the two damages to the session's `CarState`: `low_damage` ← `tyre_flat` (`+0x1e9c`),
    /// `mean_damage` ← `tyre_worn` (`+0x1e9d`).
    pub fn from_car_state(car: &lm24_data::car_sim::CarState) -> Self {
        Self {
            speed: car.ai_speed,
            low_damage: car.tyre_flat,
            mean_damage: car.tyre_worn,
            ..Self::default()
        }
    }

    /// Whether the skidding is strong (forces the clouds with `Always == 0`).
    pub fn strong_skid(&self) -> bool {
        2 * self.skid > SKID_THRESHOLD
    }
}

/// The weather and drawing state the particles depend on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TimeState {
    /// `DAT_00706268`: the *rain* column of the weather condition of the `.ws`
    /// (`lm24_data::race_drawing`).
    pub rain: bool,
    /// `DAT_006eae14`: rain intensity class, `0..=3` (`lm24_data::race_drawing::intensity_class`).
    pub rain_class: u8,
    /// `DAT_006eade4`: the effects switch (`1` = on).
    pub effects_on: bool,
    /// `DAT_006fd860`: the frame counter of the drawing.
    pub frame: u32,
}

impl Default for TimeState {
    fn default() -> Self {
        Self {
            rain: false,
            rain_class: 0,
            effects_on: true,
            frame: PO_FIRST_FRAME,
        }
    }
}

//
// The effect entry and the list
//

/// An entry of the effects list (a particle).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Effect {
    /// `+0x00`: the kind (`-1` = free).
    pub kind: i32,
    /// `+0x04`: the life counter.
    pub counter: i32,
    /// `+0x08`: the life.
    pub life: i32,
    /// `+0x0c..0x14`: world position.
    pub position: [i32; 3],
    /// `+0x18..0x20`: drift.
    pub derive: [i32; 3],
    /// `+0x24..0x26`: colour.
    pub color: [u8; 3],
    /// `+0x28`: progress `0.0 → 1.0`.
    pub progress: f32,
    /// `+0x2c`: rotation sense (`0`/`1`).
    pub sense: i32,
}

impl Effect {
    /// A free entry.
    pub const fn free() -> Self {
        Self {
            kind: FREE,
            counter: 0,
            life: 0,
            position: [0, 0, 0],
            derive: [0, 0, 0],
            color: [0, 0, 0],
            progress: 0.0,
            sense: 0,
        }
    }

    /// Whether the entry is free.
    pub fn this_free(&self) -> bool {
        self.kind == FREE
    }

    /// Whether the kind is a track material (`0..=11`).
    pub fn is_from_material(&self) -> bool {
        (0..MATERIAL_KINDS as i32).contains(&self.kind)
    }
}

/// The list of 128 effects of a car (`car+0x680`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EffectList {
    /// The 128 entries, in the original's order.
    pub effects: [Effect; EFFECTS_PER_CAR],
}

impl Default for EffectList {
    fn default() -> Self {
        Self::new()
    }
}

impl EffectList {
    /// A list with every entry free.
    pub const fn new() -> Self {
        Self {
            effects: [Effect::free(); EFFECTS_PER_CAR],
        }
    }

    /// How many entries are alive.
    pub fn live(&self) -> usize {
        self.effects.iter().filter(|e| !e.this_free()).count()
    }

    /// How many entries are free.
    pub fn free(&self) -> usize {
        EFFECTS_PER_CAR - self.live()
    }

    /// How many live entries of a kind.
    pub fn from_kind(&self, kind: i32) -> usize {
        self.effects
            .iter()
            .filter(|e| e.kind == kind && !e.this_free())
            .count()
    }

    /// Writes an entry and returns its index (the `RandModulo(0x80)` of the `Spawn*` functions).
    fn write(&mut self, rng: &mut impl Random, mut new: Effect) -> Option<usize> {
        let i = rng.rand_module(EFFECTS_PER_CAR as i32) as usize;
        // The original overwrites the drawn entry, alive or not.
        new.sense = rng.rand_module(2);
        new.counter = 0;
        self.effects[i] = new;
        Some(i)
    }

    /// Advances one frame (`FUN_0040d190`). `clouds` gives the drift of the material kinds, read
    /// from the table every frame as in the original.
    pub fn advance(&mut self, clouds: &Clouds, rng: &mut impl Random) {
        for e in self.effects.iter_mut() {
            if e.this_free() {
                continue;
            }
            if e.life == e.counter {
                e.kind = FREE;
                continue;
            }
            e.counter += 1;
            e.progress = 1.0 - (e.life - e.counter) as f32 / e.life as f32;
            if e.kind == SMOKE_KIND {
                let i = ramp_index(e.progress);
                e.color = [SMOKE_R_RAMP[i], SMOKE_G_RAMP[i], SMOKE_B_RAMP[i]];
            }
            let d = if e.is_from_material() {
                clouds.get(e.kind).map(|n| n.derive).unwrap_or([0, 0, 0])
            } else {
                e.derive
            };
            e.position[0] = e.position[0] + d[0] - rng.rand_module(d[0] * 2);
            e.position[1] += d[1];
            e.position[2] = e.position[2] + d[2] - rng.rand_module(d[2] * 2);
        }
    }

    /// A text summary.
    pub fn summary(&self) -> String {
        let mut s = String::new();
        let _ = write!(
            s,
            "effects: {} alive of {} (free {})",
            self.live(),
            EFFECTS_PER_CAR,
            self.free()
        );
        for kind in [SPRAY_KIND, SMOKE_KIND_2, SMOKE_KIND, CASCADE_KIND] {
            let n = self.from_kind(kind);
            if n > 0 {
                let _ = write!(s, ", kind {kind} × {n}");
            }
        }
        for kind in 0..MATERIAL_KINDS as i32 {
            let n = self.from_kind(kind);
            if n > 0 {
                let _ = write!(s, ", material {kind} × {n}");
            }
        }
        s
    }
}

//
// The emitter
//

/// What one frame created (the count of each thing).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct EmissionSummary {
    /// Smoke particles (kind `999`).
    pub smoke: usize,
    /// Dark smoke particles (kind `0x3e6`).
    pub smoke_2: usize,
    /// Material dust particles.
    pub po: usize,
    /// Spray particles (kind `0x3e5`).
    pub spray: usize,
}

impl EmissionSummary {
    /// Total of particles created.
    pub fn total(&self) -> usize {
        self.smoke + self.smoke_2 + self.po + self.spray
    }

    /// A text summary.
    pub fn summary(&self) -> String {
        format!(
            "emission: {} (smoke {}, smoke2 {}, dust {}, spray {})",
            self.total(),
            self.smoke,
            self.smoke_2,
            self.po,
            self.spray
        )
    }
}

/// The dust interval: `max(1, 20000/speed)` (`0x433ddf`–`0x433df1`).
pub fn po_step(speed: i32) -> u32 {
    if speed <= 0 {
        return 1;
    }
    let p = TIME_STEP_SCALE / speed;
    if p == 0 {
        1
    } else {
        p as u32
    }
}

/// Creates the effects of a car in a frame, with the gates of `CarUpdateBodyAi`
/// (`0x433900`–`0x434400`) / `CarUpdateBodyPlayer`. Returns what was created. The LOD and the
/// frustum cut are up to the caller.
#[allow(clippy::too_many_arguments)]
pub fn light(
    list: &mut EffectList,
    body: &CarBody,
    state: &CarEffectState,
    time: &TimeState,
    clouds: &Clouds,
    smoke: &SmokeParameters,
    spray: &SprayParameters,
    rng: &mut impl Random,
) -> EmissionSummary {
    let mut r = EmissionSummary::default();

    // --- 1. Smoke (skidding): `0x433a0c`/`0x433a1a` and `0x433b46`/`0x433b54`: 2× (smoke + dark
    // smoke).
    if state.low_damage {
        for _ in 0..2 {
            if emit_smoke(list, body, state, smoke, rng).is_some() {
                r.smoke += 1;
            }
            if emit_smoke_2(list, body, state, smoke, rng).is_some() {
                r.smoke_2 += 1;
            }
        }
    }
    // `0x433c8e`/`0x433dba`: 2× dark smoke.
    if state.mean_damage {
        for _ in 0..2 {
            if emit_smoke_2(list, body, state, smoke, rng).is_some() {
                r.smoke_2 += 1;
            }
        }
    }

    // --- 2. Dust and spray (high speed)
    if time.effects_on && state.speed > PO_MINIMUM_SPEED {
        let this_step = po_step(state.speed);
        // The `IDIV` at `0x433df3`: `frame % this_step == 0`.
        if time.frame.is_multiple_of(this_step) {
            if !time.rain || state.outside_track {
                // Material dust, at the 2 wheels.
                for i in 0..2 {
                    let kind = body.wheel_material[i] as i32;
                    if emit_po(list, body, i, kind, clouds, state, rng).is_some() {
                        r.po += 1;
                    }
                }
            } else {
                // In the rain and on the track: spray only on `TARMAC` (kind 2, `0x433e37`).
                for i in 0..2 {
                    if body.wheel_material[i] as i32 == MATERIAL_KIND_TARMAC as i32
                        && emit_spray(list, body, i, state, time, spray, rng).is_some()
                    {
                        r.spray += 1;
                    }
                }
            }
        }
    }

    r
}

/// A jitter on three axes: `x += RandModulo(2·middle) − middle`, `y += RandModulo(middle)`, `z +=
/// RandModulo(middle)`, in this order of calls.
fn with_jitter(base: [i32; 3], middle: i32, rng: &mut impl Random) -> [i32; 3] {
    [
        base[0] + rng.rand_module(middle * 2) - middle,
        base[1] + rng.rand_module(middle),
        base[2] + rng.rand_module(middle),
    ]
}

/// Smoke (`SpawnWheelSmoke`, `0x42ac40`): kind `999`, at the smoke point with jitter `×100`, ramp
/// colour index 31 and the life of [`smoke_life`].
fn emit_smoke(
    list: &mut EffectList,
    body: &CarBody,
    state: &CarEffectState,
    smoke: &SmokeParameters,
    rng: &mut impl Random,
) -> Option<usize> {
    let life = smoke_life(state.speed, smoke.base_life);
    if life <= 0 {
        return None;
    }
    let local = with_jitter(body.smoke_point, 100, rng);
    list.write(
        rng,
        Effect {
            kind: SMOKE_KIND,
            counter: 0,
            life,
            position: body.location_to_world(local),
            derive: smoke.derive,
            color: SMOKE_COLOR_TO_SPAWN,
            progress: 0.0,
            sense: 0,
        },
    )
}

/// Dark smoke (`SpawnWheelSmoke2`, `0x42ad80`): kind `0x3e6`, colour `(0x40,0x40,0x40)`.
fn emit_smoke_2(
    list: &mut EffectList,
    body: &CarBody,
    state: &CarEffectState,
    smoke: &SmokeParameters,
    rng: &mut impl Random,
) -> Option<usize> {
    let life = smoke_life(state.speed, smoke.base_life);
    if life <= 0 {
        return None;
    }
    let local = with_jitter(body.smoke_point, 100, rng);
    list.write(
        rng,
        Effect {
            kind: SMOKE_KIND_2,
            counter: 0,
            life,
            position: body.location_to_world(local),
            derive: smoke.derive,
            color: SMOKE_2_COLOR,
            progress: 0.0,
            sense: 0,
        },
    )
}

/// Material dust (`SpawnSurfaceEffect`, `0x42ab30`). The gate is `force || cloud.always`
/// (`0x42ab3a`).
fn emit_po(
    list: &mut EffectList,
    body: &CarBody,
    wheel: usize,
    kind: i32,
    clouds: &Clouds,
    state: &CarEffectState,
    rng: &mut impl Random,
) -> Option<usize> {
    let cloud = clouds.get(kind)?;
    if !state.strong_skid() && !cloud.always {
        return None;
    }
    let local = with_jitter(body.po_points[wheel], 50, rng);
    list.write(
        rng,
        Effect {
            kind,
            counter: 0,
            life: cloud.life,
            position: body.location_to_world(local),
            derive: cloud.derive,
            color: cloud.color,
            progress: 0.0,
            sense: 0,
        },
    )
}

/// Rain spray (`SpawnWheelSpray`, `0x42aec0`): kind `0x3e5`. The gate is `frame % (class + 1) == 0`
/// (`0x42aee0`), with [`TimeState::rain_class`].
fn emit_spray(
    list: &mut EffectList,
    body: &CarBody,
    wheel: usize,
    state: &CarEffectState,
    time: &TimeState,
    spray: &SprayParameters,
    rng: &mut impl Random,
) -> Option<usize> {
    if spray.life <= 0 || !spray_interval(time.rain_class, time.frame) {
        return None;
    }
    let local = with_jitter(body.po_points[wheel], 50, rng);
    list.write(
        rng,
        Effect {
            kind: SPRAY_KIND,
            counter: 0,
            life: spray.life,
            position: body.location_to_world(local),
            derive: [
                spray.derive[0],
                spray.derive_in_y(state.speed, time.rain_class),
                spray.derive[2],
            ],
            color: spray.color,
            progress: 0.0,
            sense: 0,
        },
    )
}

//
// Requests of the car body (`Event` of `car_body_effects`): the position is already in WORLD space.

/// `SpawnWheelSmoke` (`dark == false`, kind `999`) / `SpawnWheelSmoke2` (`dark == true`, kind
/// `0x3e6`) at a world position. `None` if the life is `<= 0`.
pub fn light_smoke_in(
    list: &mut EffectList,
    pos_world: [i32; 3],
    speed: i32,
    smoke: &SmokeParameters,
    dark: bool,
    rng: &mut impl Random,
) -> Option<usize> {
    let life = smoke_life(speed, smoke.base_life);
    if life <= 0 {
        return None;
    }
    let (kind, color) = if dark {
        (SMOKE_KIND_2, SMOKE_2_COLOR)
    } else {
        (SMOKE_KIND, SMOKE_COLOR_TO_SPAWN)
    };
    list.write(
        rng,
        Effect {
            kind,
            counter: 0,
            life,
            position: pos_world,
            derive: smoke.derive,
            color,
            progress: 0.0,
            sense: 0,
        },
    )
}

/// `SpawnWheelSpray` (kind `0x3e5`) at a world position, with the gates of [`emit_spray`].
pub fn light_spray_in(
    list: &mut EffectList,
    pos_world: [i32; 3],
    speed: i32,
    time: &TimeState,
    spray: &SprayParameters,
    rng: &mut impl Random,
) -> Option<usize> {
    if spray.life <= 0 || !spray_interval(time.rain_class, time.frame) {
        return None;
    }
    list.write(
        rng,
        Effect {
            kind: SPRAY_KIND,
            counter: 0,
            life: spray.life,
            position: pos_world,
            derive: [
                spray.derive[0],
                spray.derive_in_y(speed, time.rain_class),
                spray.derive[2],
            ],
            color: spray.color,
            progress: 0.0,
            sense: 0,
        },
    )
}

/// `SpawnSurfaceEffect(car, pos, kind, force)` at a world position; the gate is `force ||
/// cloud.always` and the `kind` having a cloud (like [`emit_po`]).
pub fn light_surface_in(
    list: &mut EffectList,
    pos_world: [i32; 3],
    kind: i32,
    force: bool,
    clouds: &Clouds,
    rng: &mut impl Random,
) -> Option<usize> {
    let cloud = clouds.get(kind)?;
    if !force && !cloud.always {
        return None;
    }
    list.write(
        rng,
        Effect {
            kind,
            counter: 0,
            life: cloud.life,
            position: pos_world,
            derive: cloud.derive,
            color: cloud.color,
            progress: 0.0,
            sense: 0,
        },
    )
}

//
// Drawing
//

/// What is needed to draw a particle, except what depends on the camera (the screen projection is
/// done by `lm24-app`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Drawing {
    /// The particle kind.
    pub kind: i32,
    /// World position.
    pub position: [i32; 3],
    /// Index of the `UV` in the engine table (`0x6f43e0`, stride `0x28`).
    pub uv: i32,
    /// Half width (the original's unit, used directly in the projection).
    pub width_half: i32,
    /// Colour already dimmed by the time of day.
    pub color: [u8; 3],
    /// O **alfa** (`0..=255`).
    pub alpha: u8,
    /// Alpha mode (first argument of `SetAlpha`).
    pub alpha_mode: i32,
    /// Rotation angle, in `1/4096` of a turn.
    pub angle: i32,
    /// Rotation sense.
    pub sense: i32,
    /// Minimum depth (`0xff`): closer than this it is not drawn.
    pub minimum_depth: i32,
}

impl Drawing {
}

/// Half width of an effect, by kind. Not for the spray, whose size comes from `SETSPRAY`
/// ([`spray_width_half`]); use [`effect_width_half`] when the kind is unknown.
pub fn width_half(effect: &Effect, cloud: Option<&Cloud>) -> i32 {
    let p = effect.progress.clamp(0.0, 1.0);
    match effect.kind {
        SMOKE_KIND | SMOKE_KIND_2 | CASCADE_KIND => {
            SMOKE_BASE_SIZE + truncate(p * SMOKE_STEP_SIZE as f32)
        }
        SPRAY_KIND => 0,
        // Material kinds (and any other): `Size1`/`Size2` of the cloud.
        _ => cloud
            .map(|n| n.size_1 + truncate(p * n.size_2 as f32))
            .unwrap_or(0),
    }
}

/// Half width of the spray, from `SETSPRAY`.
pub fn spray_width_half(effect: &Effect, spray: &SprayParameters) -> i32 {
    let p = effect.progress.clamp(0.0, 1.0);
    spray.size_1 + truncate(p * spray.size_2 as f32)
}

/// Alpha mode of an effect: spray and smoke `2`, dark smoke `3`, material the `TextureMode` of the
/// cloud.
pub fn alpha_mode(effect: &Effect, cloud: Option<&Cloud>) -> i32 {
    match effect.kind {
        SPRAY_KIND | SMOKE_KIND | CASCADE_KIND => 2,
        SMOKE_KIND_2 => 3,
        _ => cloud.map(|n| n.alpha_mode).unwrap_or(0),
    }
}

/// Half width of any effect.
pub fn effect_width_half(
    effect: &Effect,
    cloud: Option<&Cloud>,
    spray: &SprayParameters,
) -> i32 {
    if effect.kind == SPRAY_KIND {
        spray_width_half(effect, spray)
    } else {
        width_half(effect, cloud)
    }
}

/// Lists the effects ready to draw (`FUN_004062d0`).
///
/// - `this_step`: the LOD (1 of every N entries), see [`effect_step`];
/// - `clock`: `DAT_006c1ab0` (for the spray start factor).
pub fn drawings(
    list: &EffectList,
    clouds: &Clouds,
    spray: &SprayParameters,
    this_step: usize,
    clock: i32,
    day_factor: f32,
) -> Vec<Drawing> {
    let this_step = this_step.max(1);
    let mut out = Vec::new();
    let mut i = 0usize;
    while i < list.effects.len() {
        let e = &list.effects[i];
        i += this_step;
        if e.this_free() {
            continue;
        }
        let cloud = if e.is_from_material() {
            clouds.get(e.kind)
        } else {
            None
        };
        let p = e.progress.clamp(0.0, 1.0);
        let mut alpha = truncate((1.0 - p) * MAXIMUM_ALPHA).clamp(0, 255) as u8;
        if e.kind == SPRAY_KIND {
            alpha = (alpha as f32 * start_factor(clock)).clamp(0.0, 255.0) as u8;
        }
        let color = [
            faded_particle_color(e.color[0], day_factor),
            faded_particle_color(e.color[1], day_factor),
            faded_particle_color(e.color[2], day_factor),
        ];
        out.push(Drawing {
            kind: e.kind,
            position: e.position,
            uv: particle_uv(e.kind, cloud.map(|n| n.texture).unwrap_or(0)),
            width_half: effect_width_half(e, cloud.as_ref(), spray),
            color,
            alpha,
            alpha_mode: alpha_mode(e, cloud.as_ref()),
            angle: effect_angle(e.counter, e.sense),
            sense: e.sense,
            minimum_depth: MINIMUM_DEPTH,
        });
    }
    out
}

/// LOD of the effects of a car: `None` = the car draws no particles. Wraps
/// `lm24_data::race_drawing::effect_step`.
pub fn lod_step(mode_e0: i32, is_camera_car: bool) -> Option<usize> {
    effect_step(mode_e0, is_camera_car)
}

/// A text summary of a list of [`Drawing`].
pub fn drawing_summary(ds: &[Drawing]) -> String {
    let mut s = String::new();
    let _ = write!(s, "particles to draw: {}", ds.len());
    let opaque = ds.iter().filter(|d| d.alpha >= 128).count();
    let _ = write!(s, " (with alpha >= 128: {opaque})");
    let kinds: Vec<i32> = {
        let mut t: Vec<i32> = ds.iter().map(|d| d.kind).collect();
        t.sort_unstable();
        t.dedup();
        t
    };
    let _ = write!(s, "; kinds {kinds:?}");
    if let Some(min) = ds.iter().map(|d| d.width_half).min() {
        let max = ds.iter().map(|d| d.width_half).max().unwrap_or(min);
        let _ = write!(s, "; half width {min}..{max}");
    }
    s
}

//
// Tests (synthetic, no installation needed)
//

#[cfg(test)]
mod tests {
    use super::*;

    struct Counter {
        i: i32,
    }

    impl Counter {
        fn new() -> Self {
            Self { i: 0 }
        }
    }

    impl Random for Counter {
        fn rand_module(&mut self, n: i32) -> i32 {
            if n > 0 {
                self.i += 1;
                self.i % n
            } else {
                n
            }
        }
    }

    #[test]
    fn new_body_requests_write_in_given_position() {
        let mut list = EffectList::new();
        let mut rng = Counter::new();
        let smoke = SmokeParameters::from_fields(&[31, 20, 15, 20]).unwrap();
        let i = light_smoke_in(&mut list, [1, 2, 3], 500, &smoke, false, &mut rng).unwrap();
        assert_eq!(list.effects[i].position, [1, 2, 3]);
        assert_eq!(list.effects[i].kind, SMOKE_KIND);
        let i = light_smoke_in(&mut list, [4, 5, 6], 500, &smoke, true, &mut rng).unwrap();
        assert_eq!(list.effects[i].kind, SMOKE_KIND_2);
        let clouds = Clouds::new();
        assert!(light_surface_in(&mut list, [0; 3], 4, true, &clouds, &mut rng).is_none());
        let spray = SprayParameters::default();
        let t = TimeState::default();
        assert!(light_spray_in(&mut list, [0; 3], 500, &t, &spray, &mut rng).is_none());
    }


    #[test]
    fn generator_and_engine_park_miller() {
        let mut g = Generator::with_state(1);
        assert_eq!(g.next(), 16807);
        assert_eq!(g.next(), 282_475_249);
        assert_eq!(g.next(), 1_622_650_073);
        let mut g = Generator::with_state(1);
        for _ in 0..10_000 {
            let s = g.next();
            assert!(
                (1..=0x7fff_ffff).contains(&s),
                "state out of range: {s}"
            );
        }
    }

    #[test]
    fn rand_module_returns_argument_when_is_not_positive() {
        let mut g = Generator::with_state(12345);
        assert_eq!(g.rand_module(0), 0);
        assert_eq!(g.rand_module(-7), -7);
        assert_eq!(g.rand_module(-2), -2);
    }

    #[test]
    fn rand_module_stays_always_in_interval() {
        let mut g = Generator::with_state(99);
        for n in [1, 2, 7, 100, 200, 0x80] {
            for _ in 0..200 {
                let v = g.rand_module(n);
                assert!((0..n).contains(&v), "rand_modulo({n}) = {v}");
            }
        }
    }


    fn tarmac_extra() -> Vec<String> {
        [
            "30", "100", "150", "32", "32", "32", "20", "5", "20", "2", "104", "0", "1", "0",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect()
    }

    #[test]
    fn read_setmaterial_token_cloud() {
        let n = Cloud::from_extra(&tarmac_extra()).expect("TARMAC has a cloud");
        assert_eq!(n.life, 30);
        assert_eq!(n.size_1, 100);
        assert_eq!(n.size_2, 150);
        assert_eq!(n.color, [32, 32, 32]);
        assert_eq!(n.derive, [20, 5, 20]);
        assert_eq!(n.alpha_mode, 2);
        assert_eq!(n.texture, 104);
        assert!(!n.always, "TARMAC only makes dust when skidding (Always = 0)");
    }

    #[test]
    fn one_extra_without_clouds_not_from_cloud() {
        assert_eq!(Cloud::from_extra(&[]), None);
        let wood: Vec<String> = ["0", "0", "0", "0", "0", "0"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        assert_eq!(Cloud::from_extra(&wood), None);
    }

    #[test]
    fn cloud_table_is_indexed_by_trk_kind() {
        let mut t = Clouds::new();
        assert_eq!(t.how_many(), 0);
        t.set(2, Cloud::from_extra(&tarmac_extra()).unwrap());
        assert_eq!(t.how_many(), 1);
        assert!(t.get(2).is_some());
        assert!(t.get(1).is_none());
        assert!(t.get(-1).is_none());
        assert!(t.get(99).is_none());
    }


    #[test]
    fn read_setfire_and_setspray() {
        let f = SmokeParameters::from_fields(&[31, 20, 15, 20]).unwrap();
        assert_eq!(f.base_life, 31);
        assert_eq!(f.derive, [20, 15, 20]);
        assert_eq!(SmokeParameters::from_fields(&[1, 2, 3]), None);

        let s = SprayParameters::from_fields(&[15, 30, 10, 30, 50, 150, 90, 90, 90]).unwrap();
        assert_eq!(s.life, 15);
        assert_eq!(s.derive, [30, 10, 30]);
        assert_eq!(s.size_1, 50);
        assert_eq!(s.size_2, 150);
        assert_eq!(s.color, [90, 90, 90]);
        assert_eq!(SprayParameters::from_fields(&[1, 2, 3]), None);
    }

    #[test]
    fn derives_in_spray_y_depends_from_speed_and_from_rain_class() {
        // `(|v|/1000)/(class+1) · dY` (o `0x42afa3`).
        let s = SprayParameters::from_fields(&[15, 30, 10, 30, 50, 150, 90, 90, 90]).unwrap();
        assert_eq!(s.derive_in_y(0, 0), 0);
        assert_eq!(s.derive_in_y(500, 0), 5);
        assert_eq!(s.derive_in_y(500, 1), 2); // 0,5/2 · 10 = 2,5 → 2
        assert_eq!(s.derive_in_y(1000, 0), 10);
        assert_eq!(s.derive_in_y(4000, 0), 10);
        assert_eq!(s.derive_in_y(-500, 0), 5);
    }


    #[test]
    fn one_effect_lives_life_and_after_dies() {
        let mut list = EffectList::new();
        let mut rng = Counter::new();
        let clouds = Clouds::new();
        let mut e = Effect::free();
        e.kind = 0;
        e.life = 3;
        list.effects[7] = e;

        list.advance(&clouds, &mut rng);
        assert_eq!(list.effects[7].counter, 1);
        assert!((list.effects[7].progress - 1.0 / 3.0).abs() < 1e-6);
        list.advance(&clouds, &mut rng);
        list.advance(&clouds, &mut rng);
        assert_eq!(list.effects[7].counter, 3, "not dead yet");
        list.advance(&clouds, &mut rng);
        assert!(list.effects[7].this_free());
        assert_eq!(list.live(), 0);
    }

    #[test]
    fn derives_from_smoke_uses_input_dx_and_from_material_table() {
        let clouds = {
            let mut n = Clouds::new();
            n.set(2, Cloud::from_extra(&tarmac_extra()).unwrap());
            n
        };
        let mut list = EffectList::new();
        let mut e = Effect::free();
        e.kind = 2;
        e.life = 10;
        e.derive = [0, 0, 0];
        list.effects[0] = e;

        struct Fixed(i32);
        impl Random for Fixed {
            fn rand_module(&mut self, n: i32) -> i32 {
                if n > 0 {
                    self.0.rem_euclid(n)
                } else {
                    n
                }
            }
        }
        let mut rng = Fixed(0); // `rand_module(n)` = 0 → `x += dX − 0 = pos + 20`
        list.advance(&clouds, &mut rng);
        assert_eq!(list.effects[0].position[0], 20, "x += dX (with rand at 0)");
        assert_eq!(list.effects[0].position[1], 5, "y += dY");
        assert_eq!(list.effects[0].position[2], 20, "z += dZ");
    }

    #[test]
    fn smoke_color_comes_from_ramp_32_and_finishes_to_zero() {
        assert_eq!(SMOKE_R_RAMP.len(), 32);
        assert_eq!(SMOKE_G_RAMP.len(), 32);
        assert_eq!(SMOKE_B_RAMP.len(), 32);
        assert_eq!(ramp_index(0.0), 31);
        assert_eq!(SMOKE_COLOR_TO_SPAWN, [0xf7, 0xef, 0x4a]);
        assert_eq!(ramp_index(1.0), 0);
        assert_eq!(
            [SMOKE_R_RAMP[0], SMOKE_G_RAMP[0], SMOKE_B_RAMP[0]],
            [0, 0, 0]
        );
        assert_eq!(ramp_index(0.5), 15);
        assert_eq!(ramp_index(-1.0), 31);
        assert_eq!(ramp_index(2.0), 0);
    }

    #[test]
    fn smoke_color_changes_with_progress() {
        let clouds = Clouds::new();
        let mut rng = Generator::with_state(7);
        let mut list = EffectList::new();
        let mut e = Effect::free();
        e.kind = SMOKE_KIND;
        e.life = 4;
        list.effects[3] = e;
        list.advance(&clouds, &mut rng);
        list.advance(&clouds, &mut rng);
        assert_eq!(
            list.effects[3].color,
            [
                SMOKE_R_RAMP[15],
                SMOKE_G_RAMP[15],
                SMOKE_B_RAMP[15]
            ]
        );
    }


    fn test_body() -> CarBody {
        CarBody {
            position: [0, 0, 0],
            axes: [4096, 0, 0, 0, 4096, 0, 0, 0, 4096],
            smoke_point: [10, 20, 30],
            po_points: [[1, 2, 3], [4, 5, 6]],
            wheel_material: [MATERIAL_KIND_TARMAC, 1],
        }
    }

    fn clouds_with_tarmac() -> Clouds {
        let mut n = Clouds::new();
        n.set(
            MATERIAL_KIND_TARMAC,
            Cloud::from_extra(&tarmac_extra()).unwrap(),
        );
        n
    }

    fn test_smoke() -> SmokeParameters {
        SmokeParameters::from_fields(&[31, 20, 15, 20]).unwrap()
    }

    fn test_spray() -> SprayParameters {
        SprayParameters::from_fields(&[15, 30, 10, 30, 50, 150, 90, 90, 90]).unwrap()
    }

    #[test]
    fn without_skid_and_stopped_does_not_light_nothing() {
        let mut list = EffectList::new();
        let mut rng = Counter::new();
        let r = light(
            &mut list,
            &test_body(),
            &CarEffectState::default(),
            &TimeState::default(),
            &clouds_with_tarmac(),
            &test_smoke(),
            &test_spray(),
            &mut rng,
        );
        assert_eq!(r.total(), 0);
        assert_eq!(list.live(), 0);
    }

    #[test]
    fn state_comes_from_car_state_flags() {
        let mut car = lm24_data::car_sim::CarState::at_rest();
        car.tyre_flat = true;
        car.tyre_worn = false;
        car.ai_speed = 1234;
        let e = CarEffectState::from_car_state(&car);
        assert!(e.low_damage && !e.mean_damage);
        assert_eq!(e.speed, 1234);
        assert!(!e.outside_track && e.skid == 0);
        car.tyre_flat = false;
        car.tyre_worn = true;
        let e = CarEffectState::from_car_state(&car);
        assert!(!e.low_damage && e.mean_damage);
    }

    #[test]
    fn front_flag_lights_smoke_and_dark_smoke() {
        let mut list = EffectList::new();
        let mut rng = Counter::new();
        let state = CarEffectState {
            low_damage: true,
            ..Default::default()
        };
        let r = light(
            &mut list,
            &test_body(),
            &state,
            &TimeState::default(),
            &clouds_with_tarmac(),
            &test_smoke(),
            &test_spray(),
            &mut rng,
        );
        assert_eq!(r.smoke, 2);
        assert_eq!(r.smoke_2, 2);
        assert_eq!(r.po, 0);
        assert_eq!(r.spray, 0);
        assert_eq!(list.from_kind(SMOKE_KIND), 2);
        assert_eq!(list.from_kind(SMOKE_KIND_2), 2);
        for e in list.effects.iter().filter(|e| e.kind == SMOKE_KIND) {
            assert_eq!(e.color, SMOKE_COLOR_TO_SPAWN);
        }
    }

    #[test]
    fn rear_flag_lights_only_dark_smoke() {
        let mut list = EffectList::new();
        let mut rng = Counter::new();
        let state = CarEffectState {
            mean_damage: true,
            ..Default::default()
        };
        let r = light(
            &mut list,
            &test_body(),
            &state,
            &TimeState::default(),
            &clouds_with_tarmac(),
            &test_smoke(),
            &test_spray(),
            &mut rng,
        );
        assert_eq!((r.smoke, r.smoke_2), (0, 2));
        assert_eq!(list.from_kind(SMOKE_KIND_2), 2);
    }

    #[test]
    fn smoke_life_depends_from_speed() {
        let mut list = EffectList::new();
        let mut rng = Counter::new();
        let mut state = CarEffectState {
            low_damage: true,
            speed: 1000,
            ..Default::default()
        };
        let r = light(
            &mut list,
            &test_body(),
            &state,
            &TimeState::default(),
            &clouds_with_tarmac(),
            &test_smoke(),
            &test_spray(),
            &mut rng,
        );
        assert!(r.smoke > 0);
        for e in list.effects.iter().filter(|e| e.kind == SMOKE_KIND) {
            assert_eq!(e.life, smoke_life(1000, 31));
        }
        state.speed = 0;
        let mut list2 = EffectList::new();
        light(
            &mut list2,
            &test_body(),
            &state,
            &TimeState::default(),
            &clouds_with_tarmac(),
            &test_smoke(),
            &test_spray(),
            &mut rng,
        );
        let v_stopped = list2
            .effects
            .iter()
            .find(|e| e.kind == SMOKE_KIND)
            .unwrap()
            .life;
        assert!(v_stopped > smoke_life(1000, 31));
    }

    #[test]
    fn po_needs_from_speed_and_from_material_always_or_skid() {
        let mut rng = Counter::new();
        let state = CarEffectState {
            speed: 5000,
            ..Default::default()
        };
        let mut list = EffectList::new();
        let r = light(
            &mut list,
            &test_body(),
            &state,
            &TimeState::default(),
            &clouds_with_tarmac(),
            &test_smoke(),
            &test_spray(),
            &mut rng,
        );
        assert_eq!(r.po, 0, "TARMAC has Always = 0 and there is no skidding");

        let state = CarEffectState {
            speed: 5000,
            skid: SKID_THRESHOLD, // 2·0xab3 > 0xab3
            ..Default::default()
        };
        let mut body = test_body();
        body.wheel_material = [MATERIAL_KIND_TARMAC, MATERIAL_KIND_TARMAC];
        let mut list = EffectList::new();
        let r = light(
            &mut list,
            &body,
            &state,
            &TimeState::default(),
            &clouds_with_tarmac(),
            &test_smoke(),
            &test_spray(),
            &mut rng,
        );
        assert_eq!(r.po, 2, "both wheels make dust when skidding");
        assert_eq!(list.from_kind(MATERIAL_KIND_TARMAC as i32), 2);
    }

    #[test]
    fn one_material_that_exits_always_does_not_need_from_skid() {
        let neve: Vec<String> = [
            "30", "100", "150", "43", "32", "17", "20", "15", "20", "2", "104", "1", "0", "0",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        let mut clouds = Clouds::new();
        clouds.set(6, Cloud::from_extra(&neve).unwrap());
        assert!(clouds.get(6).unwrap().always);

        let mut body = test_body();
        body.wheel_material = [6, 6];
        let state = CarEffectState {
            speed: 9000,
            ..Default::default()
        };
        let mut list = EffectList::new();
        let mut rng = Counter::new();
        let r = light(
            &mut list,
            &body,
            &state,
            &TimeState::default(),
            &clouds,
            &test_smoke(),
            &test_spray(),
            &mut rng,
        );
        assert_eq!(r.po, 2, "snow always appears");
    }

    #[test]
    fn rain_swap_po_by_spray_is_only_in_tarmac() {
        let time = TimeState {
            rain: true,
            rain_class: 0,
            effects_on: true,
            frame: 0,
        };
        let state = CarEffectState {
            speed: 5000,
            ..Default::default()
        };
        let mut list = EffectList::new();
        let mut rng = Counter::new();
        let r = light(
            &mut list,
            &test_body(),
            &state,
            &time,
            &clouds_with_tarmac(),
            &test_smoke(),
            &test_spray(),
            &mut rng,
        );
        assert_eq!(r.spray, 1, "only the TARMAC wheel");
        assert_eq!(r.po, 0, "no dust in the rain or on the track");
        assert_eq!(list.from_kind(SPRAY_KIND), 1);

        let state_outside = CarEffectState {
            outside_track: true,
            ..state
        };
        let mut list = EffectList::new();
        let r = light(
            &mut list,
            &test_body(),
            &state_outside,
            &time,
            &clouds_with_tarmac(),
            &test_smoke(),
            &test_spray(),
            &mut rng,
        );
        assert_eq!(r.spray, 0);
    }

    #[test]
    fn po_step_goes_down_with_speed() {
        // `max(1, 20000/velocidade)`.
        assert_eq!(po_step(3001), 6);
        assert_eq!(po_step(5000), 4);
        assert_eq!(po_step(10_000), 2);
        assert_eq!(po_step(20_000), 1);
        assert_eq!(po_step(100_000), 1);
        assert_eq!(po_step(1), 20_000);
        assert_eq!(po_step(0), 1);
    }

    #[test]
    fn spray_is_braked_by_frame_and_by_rain_class() {
        let state = CarEffectState {
            speed: 5000,
            ..Default::default()
        };
        let mut n = 0;
        for f in 0..8u32 {
            let time = TimeState {
                rain: true,
                rain_class: 3,
                effects_on: true,
                frame: f,
            };
            let mut list = EffectList::new();
            let mut rng = Counter::new();
            let r = light(
                &mut list,
                &test_body(),
                &state,
                &time,
                &clouds_with_tarmac(),
                &test_smoke(),
                &test_spray(),
                &mut rng,
            );
            n += r.spray;
        }
        assert_eq!(n, 2, "frames 0 and 4");
    }

    #[test]
    fn effect_switch_turns_off_po() {
        let time = TimeState {
            effects_on: false,
            ..Default::default()
        };
        let state = CarEffectState {
            speed: 9000,
            skid: SKID_THRESHOLD,
            ..Default::default()
        };
        let mut list = EffectList::new();
        let mut rng = Counter::new();
        let r = light(
            &mut list,
            &test_body(),
            &state,
            &time,
            &clouds_with_tarmac(),
            &test_smoke(),
            &test_spray(),
            &mut rng,
        );
        assert_eq!(r.po, 0);
        let state2 = CarEffectState {
            low_damage: true,
            ..state
        };
        let mut list = EffectList::new();
        let r = light(
            &mut list,
            &test_body(),
            &state2,
            &time,
            &clouds_with_tarmac(),
            &test_smoke(),
            &test_spray(),
            &mut rng,
        );
        assert_eq!(r.smoke, 2);
    }

    #[test]
    fn positions_exit_in_world_by_body_matrix() {
        let body = CarBody {
            position: [64, 128, 192], // >>6 = (1, 2, 3)
            axes: [0, 0, 4096, 0, 4096, 0, -4096, 0, 0],
            ..Default::default()
        };
        let m = body.location_to_world([0, 0, 10]);
        assert_eq!(m, [1 + 10, 2, 3]);
        let m = body.location_to_world([0, 5, 0]);
        assert_eq!(m, [1, 2 + 5, 3]);
        let m = body.location_to_world([1, 0, 0]);
        assert_eq!(m, [1, 2, 3 - 1]);
    }

    #[test]
    fn matrix_per_default_and_identity() {
        let body = CarBody {
            position: [6 << 6, 0, 0],
            ..Default::default()
        };
        assert_eq!(body.location_to_world([3, -4, 5]), [9, -4, 5]);
    }


    #[test]
    fn rotation_angle_has_32_steps_and_two_directions() {
        assert_eq!(effect_angle(0, 0), 0);
        assert_eq!(effect_angle(1, 0), 128);
        assert_eq!(effect_angle(31, 0), 3968);
        assert_eq!(effect_angle(32, 0), 0, "32 steps = one turn");
        assert_eq!(effect_angle(0, 1), 0xfff);
        assert_eq!(effect_angle(1, 1), 0xfff - 128);
        assert_eq!(effect_angle(31, 1), 0xfff - 3968);
        for c in 0..64 {
            for s in [0, 1] {
                let a = effect_angle(c, s);
                assert!((0..4096).contains(&a), "c={c} s={s} a={a}");
            }
        }
    }

    #[test]
    fn half_width_grows_with_progress() {
        let cloud = Cloud::from_extra(&tarmac_extra()).unwrap();
        let mut e = Effect::free();
        e.kind = SMOKE_KIND;
        e.progress = 0.0;
        assert_eq!(width_half(&e, None), 100);
        e.progress = 1.0;
        assert_eq!(width_half(&e, None), 150);
        e.kind = SMOKE_KIND_2;
        assert_eq!(width_half(&e, None), 150);
        e.kind = 2;
        e.progress = 0.0;
        assert_eq!(width_half(&e, Some(&cloud)), 100);
        e.progress = 1.0;
        assert_eq!(width_half(&e, Some(&cloud)), 250, "100 + 150");

        let spray = test_spray();
        let mut e = Effect::free();
        e.kind = SPRAY_KIND;
        e.progress = 0.0;
        assert_eq!(spray_width_half(&e, &spray), 50);
        e.progress = 1.0;
        assert_eq!(spray_width_half(&e, &spray), 200, "50 + 150");
    }

    #[test]
    fn alpha_mode_and_from_original() {
        let cloud = Cloud::from_extra(&tarmac_extra()).unwrap();
        let mut e = Effect::free();
        for (kind, expected) in [
            (SPRAY_KIND, 2),
            (SMOKE_KIND, 2),
            (SMOKE_KIND_2, 3),
            (CASCADE_KIND, 2),
        ] {
            e.kind = kind;
            assert_eq!(alpha_mode(&e, None), expected, "type {kind}");
        }
        e.kind = 2;
        assert_eq!(alpha_mode(&e, Some(&cloud)), 2);
    }

    #[test]
    fn alpha_goes_down_with_progress_and_uv_and_from_kind() {
        let clouds = clouds_with_tarmac();
        let spray = test_spray();
        let mut list = EffectList::new();
        let mut e = Effect::free();
        e.kind = SMOKE_KIND;
        e.life = 10;
        e.progress = 0.0;
        list.effects[0] = e;
        e.kind = SPRAY_KIND;
        e.progress = 0.5;
        list.effects[1] = e;
        e.kind = 2;
        e.progress = 1.0;
        e.color = [32, 32, 32];
        list.effects[2] = e;

        let ds = drawings(&list, &clouds, &spray, 1, 0, 1.0);
        assert_eq!(ds.len(), 3);
        assert_eq!(ds[0].uv, 0x6a, "the smoke");
        assert_eq!(ds[1].uv, 0x6b, "o spray");
        assert_eq!(ds[2].uv, 104, "the material, the TextureId of the cloud");
        assert_eq!(ds[0].alpha, 255);
        assert_eq!(ds[1].alpha, 127, "trunc((1−0,5)·255)");
        assert_eq!(ds[2].alpha, 0);
        assert_eq!(ds[2].color, [32, 32, 32]);
    }

    #[test]
    fn lod_skips_inputs_and_withdraws_in_step_5() {
        let clouds = Clouds::new();
        let spray = test_spray();
        let mut list = EffectList::new();
        for i in [0usize, 1, 2, 3] {
            let mut e = Effect::free();
            e.kind = 2;
            e.life = 5;
            list.effects[i] = e;
        }
        assert_eq!(drawings(&list, &clouds, &spray, 2, 0, 1.0).len(), 2);
        assert_eq!(drawings(&list, &clouds, &spray, 3, 0, 1.0).len(), 2);
        assert_eq!(lod_step(0, true), Some(2));
        assert_eq!(lod_step(0, false), Some(3));
        assert_eq!(lod_step(2, false), None);
    }

    #[test]
    fn day_factor_fades_color() {
        let clouds = clouds_with_tarmac();
        let spray = test_spray();
        let mut list = EffectList::new();
        let mut e = Effect::free();
        e.kind = 2;
        e.color = [64, 64, 64];
        e.life = 5;
        list.effects[0] = e;
        let from_day = drawings(&list, &clouds, &spray, 1, 0, 1.0);
        let from_night = drawings(&list, &clouds, &spray, 1, 0, 0.0);
        assert_eq!(from_day[0].color, [64, 64, 64]);
        assert_eq!(from_night[0].color, [32, 32, 32]);
    }

    #[test]
    fn summary_live_count_and_kinds() {
        let mut list = EffectList::new();
        let mut e = Effect::free();
        e.kind = SMOKE_KIND;
        e.life = 3;
        list.effects[0] = e;
        e.kind = SPRAY_KIND;
        list.effects[1] = e;
        let s = list.summary();
        assert!(s.contains("2 alive of 128"), "{s}");
        assert!(s.contains("kind 997"), "{s}");
        assert!(s.contains("kind 999"), "{s}");
    }

    #[test]
    fn list_this_all_free_to_spawn() {
        let list = EffectList::new();
        assert_eq!(list.live(), 0);
        assert_eq!(list.free(), EFFECTS_PER_CAR);
        assert_eq!(EFFECTS_PER_CAR, 128);
    }

    #[test]
    fn spray_start_factor_holds_1_almost_always() {
        assert_eq!(start_factor(0), 1.0);
        assert_eq!(start_factor(1_000_000), 1.0);
        assert!(start_factor(16_777_216) < 0.01);
    }
}
