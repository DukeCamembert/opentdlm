//! Branches of `RaceFrame` outside the normal frame: the visual state of the cars (`FUN_0047a3f0`,
//! `0x47a3f0`), the openings, the replays, the name entry and the pit menu.
//!
//! `+0x52d/+0x52e` have a single writer, which writes 0, so the `-0x80`/`-v` branches do not exist
//! here.


/// The fields of the car that `0x47a3f0` reads/writes.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct VisualCar {
    /// `+0x512`: != 0 skips the car.
    pub far: u8,
    /// `+0x30/34/38`: velocity.
    pub vel: [i32; 3],
    /// `+0x20b0`: read for `body+0xfc`.
    pub spin_20b0: i32,
    /// `+0x550` (written as 0).
    pub field_550: i32,
    /// `body(+0x554)+0xca`.
    pub body_ca: i16,
    /// `body+0x95` (written as 0).
    pub body_95: u8,
    /// `body+0x96`: the visual steering wheel (signed byte).
    pub body_96: i8,
    /// `body+0xfc`.
    pub body_fc: i32,
    /// `+0xca` of the 4 wheel objects (`+0x2768/276c/2770/2774`).
    pub wheels_ca: [i16; 4],
    /// `car+0x18/1c/20` (Q6): where the drawing puts the headlight (not a field of `0x47a3f0`).
    pub pos: [i32; 3],
    /// `car+0xa4..` (Q12, in a row): the direction of the headlight.
    pub orient: [i16; 9],
    /// `car[+0x554]+0x1c3`: headlight on (`FUN_0040d420`/`FUN_00402420`).
    pub headlight_on: bool,
    /// `car[+0x554]+0x100`: intensity of the headlight (200 on / 0 off).
    pub intensity_headlight: i32,
    /// `car+0x2654`: the smoothed value (`CarState::smooth_value`); turns on the rear light (type
    /// 0).
    pub soft_brake: i32,
    /// `car+0x5b4`: the model number (`LMCARnn` -> `nn`); `0x1f..=0x3b` gives the yellow headlight.
    pub number_5b4: i32,
    /// `car[+0x554]+0x1fc..+0x228` (`CarState::damage_zones`): the 12 values that turn the
    /// headlights off.
    pub body_damage: [i32; 12],
    /// `DAT_006eac28 != 0 && DAT_006eae10 != 0` (Pits on and `pro`): only then does damage count.
    pub damage_on: bool,
    /// The list of 128 effects of the car (`car+0x680`: smoke/dust), copied from the session.
    pub smoke: lm24_engine::particles::EffectList,
}

/// `0x6fd3fc`: the frame, published for its readers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct FrameVisual {
    pub frame: i64,
}

/// The steering wheel: `min((|vx|+|vy|+|vz|) >> 3, 0x7f)`, with the `>>3` before the ceiling.
pub fn visual_steering_wheel(vel: [i32; 3]) -> i8 {
    let l1: i64 = vel.iter().map(|&x| (x as i64).abs()).sum();
    ((l1 >> 3).min(0x7f)) as i8
}

/// `FUN_0047a3f0` (visual part): one car per entry, `None` = null pointer in the list.
pub fn update_visual_state(
    cars: &mut [Option<VisualCar>],
    frame: i64,
    published: &mut FrameVisual,
) {
    published.frame = frame; // 0x6fd3fc = [0x4bc828]
    for c in cars.iter_mut().flatten() {
        if c.far != 0 {
            continue;
        }
        c.field_550 = 0;
        c.body_96 = visual_steering_wheel(c.vel);
        c.wheels_ca = [c.body_ca; 4];
        c.body_95 = 0;
        c.body_fc = c.spin_20b0;
    }
}

/// The place of `RaceFrame` (`0x451462`): only with the opening finished (`0x4a92c5 == 0`), and
/// BEFORE drawing.
pub fn state_before_render(
    running_intro: bool,
    cars: &mut [Option<VisualCar>],
    frame: i64,
    published: &mut FrameVisual,
    render: impl FnOnce(&[Option<VisualCar>], &FrameVisual),
) -> bool {
    let ran = !running_intro;
    if ran {
        update_visual_state(cars, frame, published);
    }
    render(cars, published);
    ran
}

// ---- opening type 1 (`0x40ddc0`) and `DoRevs` (`0x47a3c0`) ----

/// `0x6ee074 = 0x45000000` (float 2048.0), written on every path of the opening.
pub const DISTANCE_6EE074: u32 = 0x4500_0000;
/// `+300` in the Y of the target (`0x40E142`).
pub const TARGET_HEIGHT: i32 = 300;
/// `0x4b037c = 0x2d`: the wait after arriving.
pub const WAIT: i32 = 0x2d;
/// "arrived" = length < `0x73a` (1850) (`0x42a750` returns a length, not an angle).
pub const ARRIVED: i32 = 0x73a;
pub const MAX_SPEED: i32 = 300;
/// The block of `RaceSimulateCars` at the end (`0xa1`).
pub const END_STEPS: usize = 161;
/// `0x49a5ac`: the INTEGER `0xB11FD3B9 = 2^39/185` (not a divisor).
pub const RECIPROCAL_185: u64 = 0xB11F_D3B9;

/// `0x4bc634`: the car of the camera.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CameraCar {
    /// `(&0x4bd99c)[i]`
    List(usize),
    /// `0x4bd988`
    Player,
}

/// What the opening reads from each car of the list `0x4bd99c`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct IntroCar {
    /// `+0x18/1c/20` (Q6, the camera uses `>> 6`).
    pub pos: [i32; 3],
    /// `+0x540`: the node of the track.
    pub node: i32,
    /// Is it the car of the player (`DAT_004bd988 == 4bd99c[i]`, `0x40e3a3`)?
    pub player: bool,
    /// `+0x265c/2660/2664` (`SHORTINTRO`/`LONGINTRO`/`LEMANSINTRO` do `lmcars.ls`).
    pub lines: [u32; 3],
}

impl IntroCar {
    /// The `com_Play` of the arrival (`0x40e396..0x40e3f6`): an opponent says `+0x265c`; the player
    /// `+0x2660`.
    pub fn line(&self, kind: i32) -> u32 {
        match (self.player, kind) {
            (false, _) => self.lines[0],
            (true, 5) => self.lines[2],
            (true, _) => self.lines[1],
        }
    }
}

/// The state of the camera of the opening (globals `0x4b03xx`/`0x6fd4xx`/`0x7062xx`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct IntroCamera {
    /// `0x4b032c/30/34`
    pub pos: [i32; 3],
    /// `0x4b0338/3c/40`
    pub target: [i32; 3],
    /// `0x4b0354/58/5c` (normalised in place)
    pub vector: [i32; 3],
    /// `0x6fd428`: the axes of the camera.
    pub axes: [i16; 9],
    /// `0x4b0360`: the wanted axes.
    pub wanted: [i16; 9],
    /// `0x6fd418/1c/20`
    pub camera: [i32; 3],
    /// `0x70626c/70/74`
    pub published: [i32; 3],
    /// `0x4b036c/6e/70`: the last `d` (the 1st frame reads `[0]` and `[2]` from here).
    pub d_previous: [i16; 3],
}

/// `0x4a92c5`, `0x4b0344`, `0x4b037c`, `0x4b0378`, `0x4b0374`, `0x4a9695`, ...
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Intro1 {
    /// `0x4b0344`
    pub index: usize,
    /// `0x4b037c`
    pub timer: i32,
    /// `0x4b0378`
    pub speed: i32,
    /// `0x4b0374`
    pub mix: i32,
    /// `0x4a9695`
    pub first: bool,
    /// `0x4a92c5 != 0`
    pub active: bool,
    /// `0x4b0380`
    pub counter: i32,
    /// `0x4b20ac != 0`: does not let the car advance.
    pub brake_20ac: bool,
    /// `0x6c1a74`
    pub flag_6c1a74: i32,
    /// `0x6ee074`
    pub distance_6ee074: u32,
    /// `0x6ee0b7`
    pub v6ee0b7: u8,
    /// `0x4bc634`
    pub camera_car: CameraCar,
    /// `0x4bc828`
    pub frame: i64,
    pub cam: IntroCamera,
}

impl Intro1 {
    /// The opening before it starts (`0x4a92c5 != 0`, `0x4a9695 != 0`).
    pub fn new() -> Self {
        Intro1 {
            index: 0,
            timer: 0,
            speed: 0,
            mix: 0,
            first: true,
            active: true,
            counter: 0,
            brake_20ac: false,
            flag_6c1a74: 0,
            distance_6ee074: 0,
            v6ee0b7: 1,
            camera_car: CameraCar::Player,
            frame: 0,
            cam: IntroCamera::default(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IntroEnd {
    Continue,
    Finished,
}

/// The external effects of the opening (sound, AI, simulation, screen).
pub trait IntroEffects {
    /// `FUN_00402420` + `FUN_0040d420` (called at the start of each frame).
    fn prologue(&mut self);
    /// `(*g_dwComPlay)(id)`.
    fn with_play(&mut self, id: u32);
    fn with_stop(&mut self);
    fn sound_set_volume(&mut self);
    fn simulate_cars(&mut self);
    /// `FUN_0044ffb0(0,0,w,h,color)`.
    fn fill_screen(&mut self, color: u32);
}

/// The block of 161 steps: each one `RaceSimulateCars` + `--0x4bc828`.
pub fn block_161(i: &mut Intro1, fx: &mut dyn IntroEffects) {
    for _ in 0..END_STEPS {
        fx.simulate_cars();
        i.frame -= 1;
    }
}

/// The 2nd block of 161 (`RaceFrame 0x4515d7`, `0x4a92c5 == 0 && kind 5`), in the frame in which
/// the opening ends.
pub fn raceframe_block_161(i: &mut Intro1, kind: i32, fx: &mut dyn IntroEffects) {
    if !i.active && kind == 5 {
        block_161(i, fx);
    }
}

fn car_pos(c: &IntroCar) -> [i32; 3] {
    c.pos.map(|v| v >> 6)
}

/// The node `+0x540 + 3`, wrapping at the count; Y `+ 300`.
pub fn node_target(car_node: i32, nodes: &[[i32; 3]]) -> [i32; 3] {
    let mut n = car_node + 3;
    if n >= nodes.len() as i32 {
        n -= nodes.len() as i32;
    }
    let p = nodes[n as usize];
    [p[0], p[1].wrapping_add(TARGET_HEIGHT), p[2]]
}

fn trunc16(v: [i32; 3]) -> [i16; 3] {
    v.map(|x| x as i16)
}

/// The axes "look at d": row 0 given, row 1 = `(-xy, 1-y^2, -zy) >> 12`, row 2 = `d`.
fn axes_to(d: [i16; 3], l0: [i16; 3]) -> [i16; 9] {
    let (x, y, z) = (d[0] as i32, d[1] as i32, d[2] as i32);
    [
        l0[0],
        l0[1],
        l0[2],
        ((x * y) >> 12).wrapping_neg() as i16,
        (0x1000i32.wrapping_sub((y * y) >> 12)) as i16,
        ((z * y) >> 12).wrapping_neg() as i16,
        d[0],
        d[1],
        d[2],
    ]
}

/// `limit = (|L*4| * 0xB11FD3B9) >> 39` (with the sign, ~ `L*4/185`).
pub fn speed_limit(length: i32) -> i32 {
    let v = length.wrapping_mul(4);
    let s = (v >> 31) as u32;
    let r = ((((v as u32) ^ s) as u64 * RECIPROCAL_185) >> 39) as u32;
    (r ^ s) as i32
}

fn common_intro_end(i: &mut Intro1, kind: i32, player_26e4: u8, fx: &mut dyn IntroEffects) {
    i.active = false; // 0x4a92c5 = 0
    if kind != 8 {
        fx.fill_screen(if player_26e4 == 2 {
            0x4419_0000
        } else {
            0x4400_0000
        });
        i.camera_car = CameraCar::Player;
    }
}

/// `0x40ddc0`: one frame of the opening camera of type 1.
pub fn intro1_step(
    i: &mut Intro1,
    cars: &[IntroCar],
    nodes: &[[i32; 3]],
    kind: i32,
    player_26e4: u8,
    fx: &mut dyn IntroEffects,
) -> IntroEnd {
    fx.prologue();
    if cars.is_empty() || nodes.is_empty() {
        return IntroEnd::Continue;
    }
    if i.first {
        i.camera_car = CameraCar::List(0);
        i.cam.target = node_target(cars[0].node, nodes);
        i.cam.pos = car_pos(&cars[0]);
        let d = [0, 1, 2].map(|k| i.cam.target[k].wrapping_sub(i.cam.pos[k]));
        i.first = false;
        i.index = 0;
        i.timer = 0;
        i.speed = 0;
        i.mix = 0;
        // 0x42a750 normalises `d` (i16) in place; row 0 comes from the previous `d` (0x4b036c/70)
        let (_, dn) = lm24_data::car_sim::normalize(d);
        let d16 = trunc16(dn);
        let ant = i.cam.d_previous;
        i.cam.axes = axes_to(d16, [(ant[2] as i32).wrapping_neg() as i16, 0, ant[0]]);
        crate::frame::reorthogonalize(&mut i.cam.axes);
        i.counter = 0x3c;
    }
    if i.timer < 1 {
        let c = &mut i.cam;
        c.vector = [
            c.pos[0].wrapping_sub(c.target[0]),
            c.pos[1].wrapping_add(TARGET_HEIGHT).wrapping_sub(c.target[1]),
            c.pos[2].wrapping_sub(c.target[2]),
        ];
        i.distance_6ee074 = DISTANCE_6EE074;
        let (l, vn) = lm24_data::car_sim::normalize(c.vector);
        c.vector = vn;
        for k in 0..3 {
            c.target[k] = c.target[k].wrapping_add(vn[k].wrapping_mul(i.speed) >> 12);
        }
        if i.speed < speed_limit(l) {
            i.speed += 5;
        } else {
            i.speed -= 10;
        }
        if i.speed > MAX_SPEED {
            i.speed = MAX_SPEED;
        }
        let d = [0, 1, 2].map(|k| c.target[k].wrapping_sub(c.pos[k]));
        c.camera = c.target;
        let (l2, dn) = lm24_data::car_sim::normalize(d);
        let d16 = trunc16(dn);
        c.d_previous = d16;
        c.wanted = axes_to(d16, [(d16[2] as i32).wrapping_neg() as i16, 0, d16[0]]);
        crate::frame::reorthogonalize(&mut c.wanted);
        for k in 0..9 {
            let m = c.axes[k];
            let delta = ((c.wanted[k] as i32 - m as i32).wrapping_mul(i.mix)) >> 12;
            c.axes[k] = (delta as i16).wrapping_add(m);
        }
        crate::frame::reorthogonalize(&mut c.axes);
        if i.mix < 0x1000 {
            i.mix += 0x14;
            if i.mix > 0x1000 {
                i.mix = 0x1000;
            }
        }
        if l2 < ARRIVED {
            i.timer = WAIT;
            // `4bd99c[4b0344]` (`0x40e39c`)
            if let Some(c) = cars.get(i.index) {
                fx.with_play(c.line(kind));
            }
        }
        c.published = c.camera;
        return IntroEnd::Continue;
    }
    // the wait
    let before = i.timer;
    i.timer -= 1;
    if i.timer == 0 {
        if i.brake_20ac {
            i.timer = before;
        } else {
            i.index += 1;
            if i.index == cars.len() {
                i.distance_6ee074 = DISTANCE_6EE074;
                fx.sound_set_volume();
                common_intro_end(i, kind, player_26e4, fx);
                if kind == 5 {
                    i.flag_6c1a74 = 0;
                    block_161(i, fx);
                }
                return IntroEnd::Finished;
            }
            let idx = i.index;
            i.camera_car = CameraCar::List(idx);
            i.cam.pos = car_pos(&cars[idx]);
            i.mix = 0;
        }
    }
    i.distance_6ee074 = DISTANCE_6EE074;
    IntroEnd::Continue
}

/// The player skips the opening (`RaceFrame`: `0x4a92c5!=0 && 0x4a939c==1` and a button or the
/// confirm key).
pub fn skip_intro(
    i: &mut Intro1,
    a939c: u8,
    key_6ee0c1: bool,
    v7084d4_e_1: bool,
    kind: i32,
    player_26e4: u8,
    fx: &mut dyn IntroEffects,
) -> bool {
    if !(i.active && a939c == 1 && (key_6ee0c1 || v7084d4_e_1)) {
        return false;
    }
    i.v6ee0b7 = 0;
    i.active = false;
    fx.with_stop();
    common_intro_end(i, kind, player_26e4, fx);
    if kind == 5 {
        block_161(i, fx);
    }
    true
}

// ---- opening type 2 (`0x40e430`), the orbit ----

/// `0x49a69c` = `0x88888889`: `(x * 0x88888889) >> 36 = x / 30`.
pub const RECIPROCAL_30: u64 = 0x8888_8889;
/// `0x4b0380 = 0x3c` in the first frame (the same counter as type 1).
pub const INITIAL_COUNTER: i32 = 0x3c;
/// The step of the angle in the sine table (`counter * 0x1e`).
pub const ANGLE_STEP: i32 = 0x1e;
/// The step of the radius/height per counter unit (`0x14`).
pub const RADIUS_STEP: i32 = 0x14;
/// `counter < -0x1d` ends the opening.
pub const COUNTER_END: i32 = -0x1d;

/// What opening 2 reads from the car (player `0x4bd988`; the model comes from the car of the camera
/// `0x4bc634`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Car2 {
    /// `+0x18/1c/20` (Q6; the reference of the look uses `>> 6`).
    pub pos: [i32; 3],
    /// `+0x26e4`
    pub view_26e4: u8,
    /// body `+0x554`: `+0xc..0x1c` (9 i16, rows of 3).
    pub body: [i16; 9],
    /// body `+0x20/24/28`.
    pub trans: [i32; 3],
    /// `i16[[0x4bc634]+0x554+0xd4]` (MOVSX; pose sub-object, not `car+0xd4`).
    pub model_d4: i16,
}

/// The race camera (`0x6fd418`, `0x6fd428`, `0x70626c`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Camera2 {
    pub pos: [i32; 3],
    pub axes: [i16; 9],
    pub published: [i32; 3],
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Intro2 {
    /// `0x4b0380` (shared with type 1)
    pub counter: i32,
    /// `0x4a9695`
    pub first: bool,
    /// `0x4a92c5 != 0`
    pub active: bool,
    /// `0x4bc63c`
    pub radius: i32,
    /// `0x4bc638`
    pub height: i32,
    /// `0x4b0374`
    pub mix: i32,
    /// `0x4b0360..`: the saved axes (target of the return).
    pub kept_axes: [i16; 9],
    /// `0x4b0384/88/8c`: the saved position.
    pub kept_pos: [i32; 3],
    /// `0x4b039c..`: the axes of the previous frame (origin of the return).
    pub previous_axes: [i16; 9],
    /// `0x4b0390/94/98`: the position of the previous frame.
    pub previous_pos: [i32; 3],
}

/// `0x4bc63c` = 240 (literal in every writer; it is the Y component of the orbit).
pub const INITIAL_RADIUS: i32 = 0xf0;
/// `0x4bc638 = [0x6eae40]`, limited to 630..=900 (component of the horizontal radius `D`).
pub const MIN_HEIGHT: i32 = 0x276;
pub const MAX_HEIGHT: i32 = 0x384;

impl Intro2 {
    /// Configuration of the binary: radius 240 and height = option `[0x6eae40]` (limited to
    /// 630..=900).
    pub fn pattern(height_option: i32) -> Self {
        Self::new(INITIAL_RADIUS, height_option.clamp(MIN_HEIGHT, MAX_HEIGHT))
    }

    pub fn new(radius: i32, height: i32) -> Self {
        Intro2 {
            counter: 0,
            first: true,
            active: true,
            radius,
            height,
            mix: 0,
            kept_axes: [0; 9],
            kept_pos: [0; 3],
            previous_axes: [0; 9],
            previous_pos: [0; 3],
        }
    }
}

/// The external effects of opening 2: headlights (`FUN_0040d420`/`FUN_00402420`) and the race
/// camera (`FUN_0040f360`).
pub trait EffectsIntro2 {
    /// `FUN_0040d420()` and then `FUN_00402420()` (reverse order of type 1), at the start of the
    /// frame.
    fn prologue(&mut self);
    /// `FUN_0040f360()`: puts the race camera in `0x6fd418/428` (only in the first frame).
    fn race_camera(&mut self, cam: &mut Camera2);
}

/// `0x4b0374 = |counter| * 0x1000 / 30` (magic `0x88888889 >> 36`, with the sign of the original).
pub fn return_mix(counter: i32) -> i32 {
    let v = counter.wrapping_mul(-0x1000);
    let s = (v >> 31) as u32;
    ((((v as u32) ^ s) as u64 * RECIPROCAL_30) >> 36) as u32 as i32 ^ s as i32
}

/// `FUN_00452fa0(M, ang)`: `M = {c,0,s, 0,0x1000,0, -s,0,c}` (sine from the table `0x4b619a`).
fn matrix_y(ang: i32) -> [i16; 9] {
    let s = lm24_data::cos::sin_exact_q12((ang & 0xfff) as usize);
    let c = lm24_data::cos::sin_exact_q12(((ang & 0xfff) + 0x400) as usize & 0xfff);
    [c, 0, s, 0, 0x1000, 0, s.wrapping_neg(), 0, c]
}

/// `0x40e430`: one frame of the opening camera of type 2.
pub fn intro2_step(
    i: &mut Intro2,
    car: &Car2,
    cam: &mut Camera2,
    fx: &mut dyn EffectsIntro2,
) -> IntroEnd {
    fx.prologue();
    if i.first {
        fx.race_camera(cam);
        i.kept_axes = cam.axes;
        i.kept_pos = cam.pos;
        i.counter = INITIAL_COUNTER;
        i.first = false;
    }
    i.counter -= 1;
    let c = i.counter;
    let model_height = (car.model_d4 as i32).wrapping_sub(i.height);
    let (x, y, z);
    if c < 0 {
        if car.view_26e4 == 0 {
            // the return: from the previous frame to the saved ones
            i.mix = return_mix(c);
            for k in 0..9 {
                let a = i.previous_axes[k];
                let delta =
                    ((i.kept_axes[k] as i32 - a as i32).wrapping_mul(i.mix)) >> 12;
                cam.axes[k] = (delta as i16).wrapping_add(a);
            }
            for k in 0..3 {
                let a = i.previous_pos[k];
                cam.pos[k] =
                    a.wrapping_add(i.kept_pos[k].wrapping_sub(a).wrapping_mul(i.mix) >> 12);
            }
            crate::frame::reorthogonalize(&mut cam.axes);
            if c == COUNTER_END {
                i.active = false;
                return IntroEnd::Finished;
            }
            return IntroEnd::Continue;
        }
        if c < COUNTER_END {
            i.active = false;
        }
        // without rotation: (0, radius, height)
        x = 0;
        y = i.radius;
        z = model_height.wrapping_add(c.wrapping_mul(-RADIUS_STEP));
    } else {
        // (the `>= 0x3d` branch cannot be reached and is not recreated)
        let a = i.radius.wrapping_add(c * RADIUS_STEP);
        let b = model_height.wrapping_add(c.wrapping_mul(-RADIUS_STEP));
        let m = matrix_y(c * ANGLE_STEP).map(i32::from);
        x = (m[1].wrapping_mul(a).wrapping_add(m[2].wrapping_mul(b))) >> 12;
        y = (m[4].wrapping_mul(a).wrapping_add(m[5].wrapping_mul(b))) >> 12;
        z = (m[7].wrapping_mul(a).wrapping_add(m[8].wrapping_mul(b))) >> 12;
    }
    let r = car.pos.map(|v| v >> 6);
    let cp = car.body.map(i32::from);
    let t = car.trans;
    let lin = |k: usize| {
        (cp[k * 3].wrapping_mul(x))
            .wrapping_add(cp[k * 3 + 1].wrapping_mul(y))
            .wrapping_add(cp[k * 3 + 2].wrapping_mul(z))
            >> 12
    };
    cam.pos = [
        lin(0).wrapping_add(t[0]),
        lin(1).wrapping_add(t[1]),
        lin(2).wrapping_add(t[2]),
    ];
    let d = [0, 1, 2].map(|k| cam.pos[k].wrapping_sub(r[k]));
    let (_, dn) = lm24_data::car_sim::normalize(d);
    let d16 = trunc16(dn);
    cam.axes = axes_to(d16, [(d16[2] as i32).wrapping_neg() as i16, 0, d16[0]]);
    crate::frame::reorthogonalize(&mut cam.axes);
    cam.published = cam.pos;
    i.previous_pos = cam.pos;
    i.previous_axes = cam.axes;
    if i.active {
        IntroEnd::Continue
    } else {
        IntroEnd::Finished
    }
}

//
// The replay machines (`InitReplays`, `0x42baa0`): one for the laps, one for the race.

/// Size of a replay block (`0xABE2C` = 704 044 B).
pub const REPLAY_BLOCK_BYTES: usize = 0xABE2C;
/// Maximum of recorded frames (`0xD2F0`).
pub const MAX_FRAMES_REPLAY: u32 = 54_000;
/// Sentinel index/time of "empty" (`0x7fffffff`; NOT 54000).
pub const EMPTY_REPLAY: u32 = 0x7fff_ffff;
pub const SLOT_BLOCK: usize = 48;
pub const TOTAL_BLOCK: usize = 0x7725C;
pub const TIME_BLOCK: usize = 0x77260;
pub const INDEX_BLOCK: usize = 0x77264;

/// The three control fields of a block (`+0x7725C` total, `+0x77260` time, `+0x77264` index).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ReplayBlock {
    pub total: u32,
    pub time: u32,
    pub index: u32,
}

/// Which block the routines `FUN_0042cdf0`/`FUN_0042c9f0` receive.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReplayTarget {
    /// `0x4bdb38 + slot*0xABE2C`
    Lap(usize),
    /// `0x615790`
    Race,
}

/// What `0x42baa0` reads/writes in the car `0x4bd988`. `r253c` covers `+0x253c..+0x254f`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ReplayCar {
    pub r253c: [i32; 5],
    /// `+0x26e4` (3 = replay)
    pub state_26e4: i32,
}

/// The two machines and their globals.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Replays {
    /// `0x4bcf4c`
    pub lap_state: i32,
    /// `0x4bc800` (0/1)
    pub slot: usize,
    /// `0x4bdb28`
    pub lap_trigger: i32,
    /// `0x4bdb2b`
    pub occupied_lap: i32,
    pub laps: [ReplayBlock; 2],
    /// `0x4bdb1c`
    pub race_state: i32,
    /// `0x4bdb2a`
    pub race_trigger: i32,
    /// `0x4bdb2c`
    pub occupied_race: i32,
    pub race: ReplayBlock,
    /// `0x6c15cc` (the door of the `.rac`; only state 2 of the race writes it, as 0)
    pub rac_door: i32,
    /// `0x6c1a78`
    pub flag_6c1a78: i32,
    /// `0x5e0bc4` (the best time)
    pub reference_5e0bc4: i32,
}

impl Default for Replays {
    fn default() -> Self {
        Replays {
            lap_state: -1,
            slot: 0,
            lap_trigger: 0,
            occupied_lap: 0,
            laps: [ReplayBlock::default(); 2],
            race_state: -1,
            race_trigger: 0,
            occupied_race: 0,
            race: ReplayBlock::default(),
            rac_door: 0,
            flag_6c1a78: 0,
            reference_5e0bc4: 0,
        }
    }
}

/// The routines called by `0x42baa0`.
pub trait ReplayEffects {
    /// `FUN_0042cdf0(block, [0x49bb98])`: builds/records the block.
    fn build(&mut self, target: ReplayTarget);
    /// `FUN_0042c9f0(block, [0x49bb98])`: reads the block back into the game.
    fn read(&mut self, target: ReplayTarget);
    /// `FUN_0044ffb0(0x6c9f9c, 0x6ee080, 0x6ee088, 0x6c9f88, 0x44000000)` (SetViewport).
    fn set_viewport(&mut self);
    /// `(*0x4bc7dc)()`
    fn callback_4bc7dc(&mut self);
    /// `(*0x6c15d0)()`
    fn callback_6c15d0(&mut self);
}

/// `0x42baa0`: one step of the two machines (per frame, `0x450efd`).
pub fn replays_step(r: &mut Replays, car: &mut ReplayCar, fx: &mut dyn ReplayEffects) {
    if r.flag_6c1a78 != 0 {
        r.flag_6c1a78 = 0;
    }
    // ---- the laps
    match r.lap_state {
        6 => {
            let s = r.slot;
            r.laps[s].total = r.laps[s].index;
            let lap = car.r253c[0];
            r.laps[s].time = if lap <= 3 {
                // lap < 0 would read before +0x253c: outside the model, 0
                usize::try_from(lap).map_or(0, |v| car.r253c[v]) as u32
            } else {
                car.r253c[4] as u32
            };
            // ALWAYS the time of slot 0 (0x534d98)
            r.slot = ((r.laps[0].time as i32) < r.reference_5e0bc4) as usize;
            r.lap_state = 0;
        }
        0 => {
            if r.lap_trigger != 0 {
                fx.build(ReplayTarget::Lap(r.slot));
                let b = &mut r.laps[r.slot];
                b.index = 0;
                b.total = MAX_FRAMES_REPLAY;
                b.time = EMPTY_REPLAY;
                r.occupied_lap = 1;
                r.lap_state = 1;
            }
        }
        2 => {
            r.slot = (r.reference_5e0bc4 <= r.laps[0].time as i32) as usize;
            r.occupied_lap = 0;
            r.lap_trigger = 0;
            r.lap_state = -1;
        }
        3 => {
            fx.read(ReplayTarget::Lap(r.slot));
            r.laps[r.slot].index = 0;
            car.state_26e4 = 3;
            r.occupied_lap = 0;
            r.lap_state = 4;
        }
        _ => {}
    }
    // ---- the race
    match r.race_state {
        0 => {
            if r.race_trigger != 0 {
                fx.build(ReplayTarget::Race);
                r.race.index = 0;
                r.race.total = MAX_FRAMES_REPLAY;
                r.race.time = EMPTY_REPLAY;
                r.occupied_race = 1;
                r.race_state = 1;
            }
        }
        2 => {
            r.race.total = r.race.index;
            r.rac_door = 0;
            r.occupied_race = 0;
            r.race_trigger = 0;
            r.race_state = -1;
        }
        3 => {
            r.lap_state = 0;
            fx.read(ReplayTarget::Race);
            r.race.index = 0;
            car.state_26e4 = 3;
            r.race_state = 4;
            r.occupied_race = 0;
            fx.set_viewport();
            fx.callback_4bc7dc();
            fx.callback_6c15d0();
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests_rb02 {
    use super::*;

    #[derive(Default)]
    struct Fx(Vec<String>);
    impl ReplayEffects for Fx {
        fn build(&mut self, a: ReplayTarget) {
            self.0.push(format!("build {a:?}"));
        }
        fn read(&mut self, a: ReplayTarget) {
            self.0.push(format!("read {a:?}"));
        }
        fn set_viewport(&mut self) {
            self.0.push("viewport".into());
        }
        fn callback_4bc7dc(&mut self) {
            self.0.push("4bc7dc".into());
        }
        fn callback_6c15d0(&mut self) {
            self.0.push("6c15d0".into());
        }
    }

    fn run_step(r: &mut Replays, c: &mut ReplayCar) -> Fx {
        let mut fx = Fx::default();
        replays_step(r, c, &mut fx);
        fx
    }

    #[test]
    fn rb02_cycle_build_puts_54000_and_empty() {
        let mut r = Replays {
            lap_state: 0,
            lap_trigger: 1,
            slot: 1,
            ..Default::default()
        };
        let mut c = ReplayCar::default();
        let fx = run_step(&mut r, &mut c);
        assert_eq!(fx.0, ["build Lap(1)"]);
        let b = r.laps[1];
        assert_eq!((b.total, b.time, b.index), (54000, 0x7fff_ffff, 0));
        assert_eq!((r.occupied_lap, r.lap_state), (1, 1));
        assert_eq!(r.laps[0], ReplayBlock::default());
        let mut r = Replays {
            lap_state: 0,
            ..Default::default()
        };
        assert!(run_step(&mut r, &mut c).0.is_empty());
        assert_eq!(r.lap_state, 0);
    }

    #[test]
    fn rb02_close_uses_always_slot_0_time() {
        let mut r = Replays {
            lap_state: 2,
            slot: 1,
            lap_trigger: 1,
            occupied_lap: 1,
            reference_5e0bc4: 100,
            ..Default::default()
        };
        r.laps[0].time = 100;
        r.laps[1].time = 5;
        let mut c = ReplayCar::default();
        run_step(&mut r, &mut c);
        assert_eq!(r.slot, 1);
        assert_eq!(
            (r.lap_trigger, r.occupied_lap, r.lap_state),
            (0, 0, -1)
        );
        r.lap_state = 2;
        r.laps[0].time = 99;
        r.laps[1].time = 1_000;
        run_step(&mut r, &mut c);
        assert_eq!(r.slot, 0);
        assert_eq!(r.race_state, -1);
    }

    #[test]
    fn rb02_read_lap_puts_index_0_and_car_in_replay() {
        let mut r = Replays {
            lap_state: 3,
            slot: 1,
            occupied_lap: 1,
            ..Default::default()
        };
        r.laps[1].index = 77;
        let mut c = ReplayCar::default();
        let fx = run_step(&mut r, &mut c);
        assert_eq!(fx.0, ["read Lap(1)"]);
        assert_eq!((r.laps[1].index, c.state_26e4), (0, 3));
        assert_eq!((r.occupied_lap, r.lap_state), (0, 4));
    }

    #[test]
    fn rb02_advance_state_6_total_time_and_slot() {
        let mut c = ReplayCar {
            r253c: [2, 0, 777, 0, 999],
            state_26e4: 0,
        };
        let mut r = Replays {
            lap_state: 6,
            slot: 1,
            reference_5e0bc4: 500,
            ..Default::default()
        };
        r.laps[1].index = 1234;
        r.laps[0].time = 400;
        run_step(&mut r, &mut c);
        assert_eq!(r.laps[1].total, 1234);
        assert_eq!(r.laps[1].time, 777);
        assert_eq!(r.slot, 1);
        assert_eq!(r.lap_state, 0);
        c.r253c[0] = 4;
        r.lap_state = 6;
        r.laps[0].time = 600;
        r.slot = 0;
        run_step(&mut r, &mut c);
        assert_eq!(r.laps[0].time, 999);
        assert_eq!(
            r.slot, 0,
            "the time compared is that of slot 0, already updated (999)"
        );
        assert_eq!(c.state_26e4, 0, "only reading marks the car");
    }

    #[test]
    fn rb02_state_6_does_not_play_in_race_nor_in_car() {
        let mut r = Replays {
            lap_state: 6,
            ..Default::default()
        };
        let mut c = ReplayCar::default();
        let before = r.race;
        run_step(&mut r, &mut c);
        assert_eq!((r.race, r.race_state), (before, -1));
    }

    #[test]
    fn rb02_stride_is_block_layout() {
        assert_eq!(REPLAY_BLOCK_BYTES, 704_044);
        assert_eq!(MAX_FRAMES_REPLAY, 0xD2F0);
        assert_ne!(MAX_FRAMES_REPLAY, EMPTY_REPLAY);
        assert!(TOTAL_BLOCK < TIME_BLOCK && TIME_BLOCK < INDEX_BLOCK);
    }

    #[test]
    fn rb02_race_builds_and_closes_without_play_in_laps() {
        let mut r = Replays {
            race_state: 0,
            race_trigger: 1,
            lap_state: 1,
            rac_door: 5,
            ..Default::default()
        };
        let mut c = ReplayCar::default();
        let fx = run_step(&mut r, &mut c);
        assert_eq!(fx.0, ["build Race"]);
        assert_eq!(
            (r.race.total, r.race.time, r.race.index),
            (54000, 0x7fff_ffff, 0)
        );
        assert_eq!((r.occupied_race, r.race_state), (1, 1));
        assert_eq!(
            r.lap_state, 1,
            "touching the race in 0/1 does not touch the laps"
        );
        r.race.index = 321;
        r.race_state = 2;
        run_step(&mut r, &mut c);
        assert_eq!(r.race.total, 321);
        assert_eq!(
            (
                r.rac_door,
                r.occupied_race,
                r.race_trigger,
                r.race_state
            ),
            (0, 0, 0, -1)
        );
    }

    #[test]
    fn rb02_race_state_3_restores_laps_0_and_flame_in_order() {
        let mut r = Replays {
            race_state: 3,
            lap_state: 4,
            occupied_race: 1,
            ..Default::default()
        };
        r.race.index = 9;
        let mut c = ReplayCar::default();
        let fx = run_step(&mut r, &mut c);
        assert_eq!(fx.0, ["read Race", "viewport", "4bc7dc", "6c15d0"]);
        assert_eq!((r.race.index, c.state_26e4), (0, 3));
        assert_eq!((r.race_state, r.occupied_race), (4, 0));
        assert_eq!(r.lap_state, 0);
    }

    #[test]
    fn rb02_states_without_action_do_not_make_nothing() {
        for e in [-1, 1, 4, 5, 7] {
            let mut r = Replays {
                lap_state: e,
                race_state: e,
                lap_trigger: 1,
                race_trigger: 1,
                ..Default::default()
            };
            let before = r;
            let mut c = ReplayCar::default();
            assert!(run_step(&mut r, &mut c).0.is_empty());
            assert_eq!(r, before);
            assert_eq!(c.state_26e4, 0);
        }
    }

    #[test]
    fn rb02_kinds_0_and_3_stay_stopped_and_flag_6c1a78_clears_if() {
        let mut r = Replays {
            flag_6c1a78: 1,
            ..Default::default()
        };
        let mut c = ReplayCar::default();
        assert!(run_step(&mut r, &mut c).0.is_empty());
        assert_eq!(r.flag_6c1a78, 0);
        r.lap_state = 0;
        r.race_state = 0;
        assert!(run_step(&mut r, &mut c).0.is_empty());
    }

    #[test]
    fn rb02_dead_door_never_is_writing_not_zero() {
        let mut c = ReplayCar::default();
        for e in -1..=7 {
            let mut r = Replays {
                lap_state: e,
                race_state: e,
                lap_trigger: 1,
                race_trigger: 1,
                rac_door: 0,
                ..Default::default()
            };
            run_step(&mut r, &mut c);
            assert_eq!(r.rac_door, 0);
        }
        let mut r = Replays {
            race_state: 2,
            rac_door: 1,
            ..Default::default()
        };
        run_step(&mut r, &mut c);
        assert_eq!(r.rac_door, 0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn car(vel: [i32; 3]) -> VisualCar {
        VisualCar {
            vel,
            body_ca: 0x55,
            spin_20b0: 0x321,
            body_95: 9,
            ..Default::default()
        }
    }

    #[test]
    fn steering_wheel_is_l1_shift3_with_ceiling_7f() {
        assert_eq!(visual_steering_wheel([100, 0, 0]), 12);
        assert_eq!(visual_steering_wheel([1000, 0, 0]), 0x7d);
        assert_eq!(visual_steering_wheel([1100, 0, 0]), 0x7f);
        assert_eq!(visual_steering_wheel([30, -30, 40]), 12);
        assert_eq!(visual_steering_wheel([0x3f8, 0, 0]), 0x7f);
        assert_eq!(visual_steering_wheel([0x400, 0, 0]), 0x7f);
        assert_eq!(visual_steering_wheel([-0x3f0, 0, 0]), 0x7e);
    }

    #[test]
    fn steering_wheel_never_and_negative() {
        for v in [[-5000, 0, 0], [0, -1, 0], [i32::MIN, 0, 0]] {
            assert!(visual_steering_wheel(v) >= 0);
        }
    }

    #[test]
    fn four_wheels_receive_body_ca_and_spin_95_550() {
        let mut cs = [Some(VisualCar {
            field_550: 7,
            ..car([100, 0, 0])
        })];
        let mut pub_ = FrameVisual::default();
        update_visual_state(&mut cs, 42, &mut pub_);
        let c = cs[0].unwrap();
        assert_eq!(c.wheels_ca, [0x55; 4]);
        assert_eq!(c.body_96, 12);
        assert_eq!(c.body_95, 0);
        assert_eq!(c.body_fc, 0x321);
        assert_eq!(c.field_550, 0);
        assert_eq!(pub_.frame, 42);
    }

    #[test]
    fn far_skips_car_and_null_and_ignored() {
        let original = VisualCar {
            far: 1,
            field_550: 7,
            ..car([100, 0, 0])
        };
        let mut cs = [Some(original), None];
        update_visual_state(&mut cs, 1, &mut FrameVisual::default());
        assert_eq!(cs[0], Some(original));
        assert_eq!(cs[1], None);
    }

    #[test]
    fn order_and_state_before_render_and_intro_skips() {
        let mut cs = [Some(car([100, 0, 0]))];
        let mut p = FrameVisual::default();
        let mut seen = None;
        let ran = state_before_render(false, &mut cs, 3, &mut p, |c, f| {
            seen = Some((c[0].unwrap().body_96, f.frame));
        });
        assert!(ran);
        assert_eq!(seen, Some((12, 3)));
        let mut cs2 = [Some(car([100, 0, 0]))];
        let mut p2 = FrameVisual::default();
        let mut seen2 = None;
        let ran = state_before_render(true, &mut cs2, 9, &mut p2, |c, f| {
            seen2 = Some((c[0].unwrap().body_96, f.frame));
        });
        assert!(!ran);
        assert_eq!(seen2, Some((0, 0)));
    }


    #[derive(Default)]
    struct Fx {
        prologues: usize,
        with_play: usize,
        lines: Vec<u32>,
        with_stop: usize,
        volume: usize,
        simulated: usize,
        screen: Vec<u32>,
    }
    impl IntroEffects for Fx {
        fn prologue(&mut self) {
            self.prologues += 1;
        }
        fn with_play(&mut self, id: u32) {
            self.with_play += 1;
            self.lines.push(id);
        }
        fn with_stop(&mut self) {
            self.with_stop += 1;
        }
        fn sound_set_volume(&mut self) {
            self.volume += 1;
        }
        fn simulate_cars(&mut self) {
            self.simulated += 1;
        }
        fn fill_screen(&mut self, color: u32) {
            self.screen.push(color);
        }
    }

    fn world(n: usize) -> (Vec<IntroCar>, Vec<[i32; 3]>) {
        (vec![IntroCar::default(); n], vec![[0, -300, 0]; 10])
    }

    fn run(i: &mut Intro1, cs: &[IntroCar], ns: &[[i32; 3]], kind: i32, fx: &mut Fx, n: usize) {
        for _ in 0..n {
            intro1_step(i, cs, ns, kind, 0, fx);
        }
    }

    #[test]
    fn in_is_plus_3_with_wrap_by_count() {
        let mut nodes = vec![[0; 3]; 341];
        nodes[1] = [11, 22, 33];
        nodes[342 % 341 + 1] = [0; 3];
        assert_eq!(node_target(339, &nodes), [11, 22 + 300, 33]); // 339+3=342 >= 341 -> 1
        nodes[340] = [7, 8, 9];
        assert_eq!(node_target(337, &nodes), [7, 8 + 300, 9]);
        nodes[0] = [4, 5, 6];
        assert_eq!(node_target(338, &nodes), [4, 5 + 300, 6]); // 341 >= 341 -> 0
    }

    #[test]
    fn first_frame_puts_target_of_in_more_300_clears_state_and_counter_3c() {
        let mut nodes = vec![[0; 3]; 341];
        nodes[1] = [1000, 2000, 3000];
        let cs = [
            IntroCar {
                pos: [64 * 5, 64 * 6, 64 * 7],
                node: 339,
                ..IntroCar::default()
            },
            IntroCar::default(),
        ];
        let mut i = Intro1::new();
        i.speed = 77;
        i.mix = 99;
        let mut fx = Fx::default();
        intro1_step(&mut i, &cs, &nodes, 1, 0, &mut fx);
        assert!(!i.first);
        assert_eq!(i.counter, 0x3c);
        assert_eq!(i.camera_car, CameraCar::List(0));
        assert_eq!(i.cam.pos, [5, 6, 7]); // >> 6
        assert_eq!(i.cam.target[1] != 2000, true);
        assert_eq!(i.speed, 5);
        assert_eq!(i.mix, 0x14);
        assert_eq!(fx.prologues, 1);
    }

    #[test]
    fn by_target_frame_y_and_from_car_more_300_is_not_from_node() {
        let (cs, ns) = world(1);
        let mut cs = cs;
        cs[0].pos = [0, -300 << 6, 0];
        let mut i = Intro1::new();
        i.first = false;
        i.cam.pos = [0, -300, 0];
        i.cam.target = [0, 0, 0];
        intro1_step(&mut i, &cs, &ns, 1, 0, &mut Fx::default());
        assert_eq!(i.cam.vector, [0x1000, 0, 0]);
    }

    #[test]
    fn after_of_arrive_wait_45_frames_and_45_advances() {
        let (cs, ns) = world(2);
        let mut i = Intro1::new();
        let mut fx = Fx::default();
        intro1_step(&mut i, &cs, &ns, 1, 0, &mut fx);
        assert_eq!((i.timer, fx.with_play), (45, 1));
        run(&mut i, &cs, &ns, 1, &mut fx, 44);
        assert_eq!((i.index, i.timer), (0, 1));
        intro1_step(&mut i, &cs, &ns, 1, 0, &mut fx); // o 45.o
        assert_eq!(i.index, 1);
        assert_eq!(i.camera_car, CameraCar::List(1));
        assert_eq!((i.timer, i.mix), (0, 0));
        assert_eq!(fx.with_play, 1);
    }

    #[test]
    fn arrival_line_and_from_list_car() {
        let (mut cs, ns) = world(2);
        cs[0].lines = [15, 46, 78];
        cs[1].lines = [17, 48, 80];
        cs[1].player = true;
        for (kind, expected) in [(1, vec![15, 48]), (5, vec![15, 80]), (8, vec![15, 48])] {
            let mut i = Intro1::new();
            let mut fx = Fx::default();
            run(&mut i, &cs, &ns, kind, &mut fx, 1 + 45 + 1);
            assert_eq!(fx.lines, expected, "type {kind}");
        }
    }

    #[test]
    fn far_not_flame_with_play_nor_arms_wait() {
        let (mut cs, ns) = world(1);
        cs[0].pos = [64 * 5000, 0, 0];
        let mut i = Intro1::new();
        let mut fx = Fx::default();
        intro1_step(&mut i, &cs, &ns, 1, 0, &mut fx);
        assert_eq!((i.timer, fx.with_play), (0, 0));
    }

    #[test]
    fn speed_limit_is_l_x4_over_185_and_not_one_divider() {
        assert_eq!(speed_limit(0), 0);
        assert_eq!(speed_limit(185), 4);
        assert_eq!(speed_limit(1850), 40);
        assert_eq!(speed_limit(100_000), 2162);
    }

    #[test]
    fn speed_plus_5_near_limit_minus_10_above_is_ceiling_300() {
        let (mut cs, ns) = world(1);
        cs[0].pos = [64 * 100_000, 0, 0];
        let mut i = Intro1::new();
        i.first = false;
        i.cam.pos = [100_000, 0, 0];
        i.speed = 100;
        intro1_step(&mut i, &cs, &ns, 1, 0, &mut Fx::default());
        assert_eq!(i.speed, 105);
        i.speed = 298; // +5 = 303 -> 300
        intro1_step(&mut i, &cs, &ns, 1, 0, &mut Fx::default());
        assert_eq!(i.speed, 300);
        let mut j = Intro1::new();
        j.first = false;
        j.cam.pos = [0, -300, 0];
        j.cam.target = [0, 0, 0];
        j.speed = 100;
        let (cs2, ns2) = world(1);
        intro1_step(&mut j, &cs2, &ns2, 1, 0, &mut Fx::default());
        assert_eq!(j.speed, 90);
    }

    #[test]
    fn mix_goes_up_0x14_per_frame_and_to_in_0x1000() {
        let (mut cs, ns) = world(1);
        cs[0].pos = [64 * 20_000, 0, 0];
        let mut i = Intro1::new();
        let mut fx = Fx::default();
        intro1_step(&mut i, &cs, &ns, 1, 0, &mut fx);
        assert_eq!(i.mix, 0x14);
        run(&mut i, &cs, &ns, 1, &mut fx, 9);
        assert_eq!(i.mix, 0x14 * 10);
        i.mix = 0x1000 - 0x0a;
        run(&mut i, &cs, &ns, 1, &mut fx, 1);
        assert_eq!(i.mix, 0x1000);
        run(&mut i, &cs, &ns, 1, &mut fx, 3);
        assert_eq!(i.mix, 0x1000);
    }

    fn until_to_end(kind: i32, p26e4: u8, fx: &mut Fx) -> Intro1 {
        let (cs, ns) = world(1);
        let mut i = Intro1::new();
        intro1_step(&mut i, &cs, &ns, kind, p26e4, fx);
        for _ in 0..44 {
            assert_eq!(
                intro1_step(&mut i, &cs, &ns, kind, p26e4, fx),
                IntroEnd::Continue
            );
            assert!(i.active);
        }
        assert_eq!(
            intro1_step(&mut i, &cs, &ns, kind, p26e4, fx),
            IntroEnd::Finished
        );
        i
    }

    #[test]
    fn end_clears_intro_puts_player_and_fills_screen_only_in_different_kind_8() {
        let mut fx = Fx::default();
        let i = until_to_end(1, 0, &mut fx);
        assert!(!i.active);
        assert_eq!(i.camera_car, CameraCar::Player);
        assert_eq!(
            (fx.screen.clone(), fx.volume, fx.simulated),
            (vec![0x4400_0000], 1, 0)
        );
        assert_eq!(i.distance_6ee074, DISTANCE_6EE074);
        let mut fx2 = Fx::default();
        until_to_end(1, 2, &mut fx2);
        assert_eq!(fx2.screen, vec![0x4419_0000]); // +0x26e4 == 2
        let mut fx8 = Fx::default();
        let i8_ = until_to_end(8, 0, &mut fx8);
        assert!(fx8.screen.is_empty());
        assert_ne!(i8_.camera_car, CameraCar::Player);
        assert!(!i8_.active);
    }

    #[test]
    fn kind_5_runs_161_steps_and_decrements_161_other_no() {
        let mut fx = Fx::default();
        let i = until_to_end(5, 0, &mut fx);
        assert_eq!((fx.simulated, i.frame), (161, -161));
        let mut fx1 = Fx::default();
        let i1 = until_to_end(1, 0, &mut fx1);
        assert_eq!((fx1.simulated, i1.frame), (0, 0));
    }

    #[test]
    fn in_frame_in_that_intro_finishes_kind_5_makes_161_more_161_and_minus_322() {
        let mut fx = Fx::default();
        let mut i = until_to_end(5, 0, &mut fx);
        raceframe_block_161(&mut i, 5, &mut fx); // 0x4515d7
        assert_eq!((fx.simulated, i.frame), (322, -322));
        let mut fx2 = Fx::default();
        let mut i2 = until_to_end(1, 0, &mut fx2);
        raceframe_block_161(&mut i2, 1, &mut fx2);
        assert_eq!(fx2.simulated, 0);
    }

    #[test]
    fn brakes_4b20ac_does_not_advance_car_and_to_release_advances() {
        let (cs, ns) = world(2);
        let mut i = Intro1::new();
        let mut fx = Fx::default();
        intro1_step(&mut i, &cs, &ns, 1, 0, &mut fx);
        i.brake_20ac = true;
        run(&mut i, &cs, &ns, 1, &mut fx, 200);
        assert_eq!((i.index, i.timer), (0, 1));
        assert_eq!(fx.with_play, 1);
        i.brake_20ac = false;
        intro1_step(&mut i, &cs, &ns, 1, 0, &mut fx);
        assert_eq!(i.index, 1);
    }

    #[test]
    fn player_skips_intro_only_with_939c_1_and_key() {
        let mut fx = Fx::default();
        let mut i = Intro1::new();
        assert!(!skip_intro(&mut i, 2, true, false, 1, 0, &mut fx));
        assert!(!skip_intro(&mut i, 1, false, false, 1, 0, &mut fx));
        assert!(i.active);
        assert!(skip_intro(&mut i, 1, false, true, 1, 0, &mut fx));
        assert!(!i.active);
        assert_eq!((i.v6ee0b7, fx.with_stop), (0, 1));
        assert_eq!(i.camera_car, CameraCar::Player);
    }

    #[test]
    fn kind_5_jump_runs_161_without_volume_nor_6c1a74() {
        let mut fx = Fx::default();
        let mut i = Intro1::new();
        i.flag_6c1a74 = 7;
        let f0 = i.frame;
        assert!(skip_intro(&mut i, 1, true, false, 5, 0, &mut fx));
        assert_eq!((fx.simulated, fx.volume, fx.with_stop), (161, 0, 1));
        assert_eq!(i.frame, f0 - 161);
        assert_eq!(i.flag_6c1a74, 7);
        let mut fx = Fx::default();
        let mut i = Intro1::new();
        assert!(skip_intro(&mut i, 1, true, false, 8, 0, &mut fx));
        assert!(fx.screen.is_empty() && fx.simulated == 0);
    }

    #[test]
    fn the_32_bit_vector_and_normalized_before_of_truncate_i16() {
        let mut ns = vec![[0; 3]; 10];
        ns[3] = [65536, -300, 0];
        let cs = [IntroCar::default()];
        let mut i = Intro1::new();
        intro1_step(&mut i, &cs, &ns, 1, 0, &mut Fx::default());
        assert_eq!(&i.cam.axes[6..9], &[0x1000, 0, 0]);
    }

    #[test]
    fn first_frame_axes_stay_reortonormais_and_look_to_target() {
        let mut ns = vec![[0; 3]; 10];
        ns[3] = [4000, -300, 0];
        let cs = [IntroCar::default()];
        let mut i = Intro1::new();
        intro1_step(&mut i, &cs, &ns, 1, 0, &mut Fx::default());
        let e = i.cam.axes;
        assert!(
            (e[6] as i32 - 0x1000).abs() < 16 && e[7].abs() < 16 && e[8].abs() < 16,
            "{e:?}"
        );
    }


    const ID: [i16; 9] = [0x1000, 0, 0, 0, 0x1000, 0, 0, 0, 0x1000];

    #[derive(Default)]
    struct Fx2 {
        log: Vec<&'static str>,
        axes: [i16; 9],
        pos: [i32; 3],
    }
    impl EffectsIntro2 for Fx2 {
        fn prologue(&mut self) {
            self.log.push("prologue");
        }
        fn race_camera(&mut self, cam: &mut Camera2) {
            self.log.push("camera");
            cam.axes = self.axes;
            cam.pos = self.pos;
        }
    }

    fn car2(pit: u8) -> Car2 {
        Car2 {
            pos: [64 * 10, 64 * 20, 64 * 30],
            view_26e4: pit,
            body: ID,
            trans: [1000, 2000, 3000],
            model_d4: 500,
        }
    }

    #[test]
    fn rb06_pattern_uses_radius_240_and_limited_height_630_900() {
        let i = Intro2::pattern(700);
        assert_eq!((i.radius, i.height), (240, 700));
        assert_eq!(Intro2::pattern(100).height, 630);
        assert_eq!(Intro2::pattern(5000).height, 900);
    }

    #[test]
    fn rb06_radius_and_y_and_height_enters_in_horizontal_radius() {
        let mut cam = Camera2::default();
        let mut i = intro2(1);
        i.radius = 240;
        i.height = 630;
        let mut c = car2(0);
        c.model_d4 = 1000;
        c.trans = [0, 0, 0];
        intro2_step(&mut i, &c, &mut cam, &mut Fx2::default());
        assert_eq!(cam.pos, [0, 240, 370]);
    }

    #[test]
    fn rb06_matrix_y_has_positive_sine_in_m2_and_negative_in_m6() {
        let m = matrix_y(0x100);
        let s = sin(0x100) as i16;
        assert_eq!((m[2], m[6], m[4]), (s, -s, 0x1000));
        assert_eq!((m[1], m[3], m[5], m[7]), (0, 0, 0, 0));
        assert_eq!(m[0], m[8]);
    }

    #[test]
    fn rb06_mix_in_minus_1d_is_3959() {
        assert_eq!(return_mix(-0x1d), 3959);
    }

    fn intro2(counter: i32) -> Intro2 {
        let mut i = Intro2::new(300, 100);
        i.first = false;
        i.counter = counter;
        i
    }

    fn sin(a: i32) -> i32 {
        lm24_data::cos::sin_exact_q12((a & 0xfff) as usize) as i32
    }

    #[test]
    fn rb06_first_frame_guard_axes_and_position_and_counter_stays_59() {
        let mut fx = Fx2 {
            axes: [1, 2, 3, 4, 5, 6, 7, 8, 9],
            pos: [11, 22, 33],
            ..Default::default()
        };
        let mut i = Intro2::new(300, 100);
        let mut cam = Camera2::default();
        intro2_step(&mut i, &car2(0), &mut cam, &mut fx);
        assert_eq!(i.kept_axes, [1, 2, 3, 4, 5, 6, 7, 8, 9]);
        assert_eq!(i.kept_pos, [11, 22, 33]);
        assert!(!i.first);
        assert_eq!(i.counter, 0x3b);
    }

    #[test]
    fn rb06_order_is_race_prologue_camera_and_only_after_decrement() {
        let mut fx = Fx2::default();
        let mut i = Intro2::new(300, 100);
        intro2_step(&mut i, &car2(0), &mut Camera2::default(), &mut fx);
        assert_eq!(fx.log, ["prologue", "camera"]);
        intro2_step(&mut i, &car2(0), &mut Camera2::default(), &mut fx);
        assert_eq!(fx.log, ["prologue", "camera", "prologue"]);
        assert_eq!(i.counter, 0x3a);
    }

    #[test]
    fn rb06_angle_is_counter_times_0x1e_and_axis_x_and_sin_times_height() {
        let mut cam = Camera2::default();
        let mut fx = Fx2::default();
        let mut i = intro2(60);
        intro2_step(&mut i, &car2(0), &mut cam, &mut fx);
        let c = 59;
        let b = (500 - 100) - c * 0x14;
        assert_eq!(cam.pos[0], 1000 + ((sin(c * 0x1e) * b) >> 12));
        assert_ne!(cam.pos[0], 1000 + ((sin(c) * b) >> 12));
        intro2_step(&mut i, &car2(0), &mut cam, &mut fx);
        let c = 58;
        let b = (500 - 100) - c * 0x14;
        assert_eq!(cam.pos[0], 1000 + ((sin(c * 0x1e) * b) >> 12));
    }

    #[test]
    fn rb06_radius_and_distance_and_height_subtracts_to_d4() {
        let mut cam = Camera2::default();
        let mut i = intro2(1);
        intro2_step(&mut i, &car2(0), &mut cam, &mut Fx2::default());
        assert_eq!(cam.pos, [1000, 2000 + 300, 3000 + (500 - 100)]);
        let mut i = intro2(1);
        i.radius = 700;
        i.height = 40;
        intro2_step(&mut i, &car2(0), &mut cam, &mut Fx2::default());
        assert_eq!(cam.pos, [1000, 2000 + 700, 3000 + (500 - 40)]);
    }

    #[test]
    fn rb06_complete_orbit_x_sin_d_y_radius_more_20c_z_cos_d() {
        let mut cam = Camera2::default();
        let mut i = intro2(60);
        intro2_step(&mut i, &car2(0), &mut cam, &mut Fx2::default());
        let c = 59;
        let ebp = 300 + c * 0x14;
        let d = 500 - 100 - c * 0x14;
        let ang = c * 0x1e;
        let cos = sin(ang + 0x400);
        assert_eq!(
            cam.pos,
            [
                1000 + ((sin(ang) * d) >> 12),
                2000 + ((0x1000 * ebp) >> 12),
                3000 + ((cos * d) >> 12)
            ]
        );
    }

    #[test]
    fn rb06_model_d4_is_i16_with_sign() {
        let mut cam = Camera2::default();
        let mut i = intro2(1);
        let mut c = car2(0);
        c.model_d4 = -50;
        c.trans = [0, 0, 0];
        intro2_step(&mut i, &c, &mut cam, &mut Fx2::default());
        assert_eq!(cam.pos, [0, 300, -50 - 100]);
    }

    #[test]
    fn rb06_camera_is_put_in_car_world_by_body_matrix() {
        let mut c = car2(0);
        c.body = [0, 0x1000, 0, 0x1000, 0, 0, 0, 0, 0x1000];
        c.trans = [0, 0, 0];
        let mut cam = Camera2::default();
        let mut i = intro2(1);
        intro2_step(&mut i, &c, &mut cam, &mut Fx2::default());
        assert_eq!(cam.pos, [300, 0, 400]);
    }

    #[test]
    fn rb06_end_in_return_and_in_minus_1d_and_returns() {
        let mut i = intro2(-0x1c);
        i.previous_pos = [5, 5, 5];
        i.previous_axes = ID;
        i.kept_axes = ID;
        let mut cam = Camera2::default();
        assert_eq!(
            intro2_step(&mut i, &car2(0), &mut cam, &mut Fx2::default()),
            IntroEnd::Finished
        );
        assert!(!i.active);
        assert_eq!(i.counter, -0x1d);
        assert_eq!(cam.published, [0, 0, 0]);
        assert_eq!(i.previous_pos, [5, 5, 5]);
        let mut i = intro2(-0x1b);
        i.previous_axes = ID;
        i.kept_axes = ID;
        assert_eq!(
            intro2_step(
                &mut i,
                &car2(0),
                &mut Camera2::default(),
                &mut Fx2::default()
            ),
            IntroEnd::Continue
        );
        assert!(i.active);
    }

    #[test]
    fn rb06_minus_1e_with_car_in_orbit_puts_end_but_does_not_return() {
        let mut i = intro2(-0x1d);
        let mut cam = Camera2::default();
        intro2_step(&mut i, &car2(3), &mut cam, &mut Fx2::default());
        assert_eq!(i.counter, -0x1e);
        assert!(!i.active); // 0x4a92c5 = 0
        assert_eq!(cam.published, cam.pos);
        assert_ne!(cam.published, [0, 0, 0]);
        let mut i = intro2(-0x1c);
        intro2_step(
            &mut i,
            &car2(3),
            &mut Camera2::default(),
            &mut Fx2::default(),
        );
        assert!(i.active);
    }

    #[test]
    fn rb06_mix_and_abs_counter_times_0x1000_over_30_and_does_not_arrive_0x1000() {
        assert_eq!(return_mix(-0x1d), 3959);
        assert_eq!(return_mix(-1), 136);
        assert_eq!(return_mix(-30), 0x1000);
    }

    #[test]
    fn rb06_return_interpolates_from_previous_frame_to_kept() {
        let mut i = intro2(-0x1b); // -> -0x1c
        i.previous_axes = ID;
        i.kept_axes = ID;
        i.previous_pos = [100, 0, -100];
        i.kept_pos = [8292, 0, 4096 - 100];
        let mut cam = Camera2::default();
        intro2_step(&mut i, &car2(0), &mut cam, &mut Fx2::default());
        let m = return_mix(-0x1c);
        assert_eq!(i.mix, m);
        assert_eq!(cam.pos[0], 100 + ((8192 * m) >> 12));
        assert_eq!(cam.pos[2], -100 + ((4096 * m) >> 12));
        assert_eq!(cam.axes, ID);
        assert_eq!(i.previous_pos, [100, 0, -100]);
    }

    #[test]
    fn rb06_pit_zero_only_returns_and_different_of_zero_orbit_without_rotation() {
        let mut ant = Camera2::default();
        let mut i = intro2(0);
        i.previous_axes = ID;
        i.kept_axes = ID;
        intro2_step(&mut i, &car2(0), &mut ant, &mut Fx2::default());
        assert_eq!(ant.published, [0, 0, 0]);

        let mut cam = Camera2::default();
        let mut i = intro2(0);
        intro2_step(&mut i, &car2(3), &mut cam, &mut Fx2::default());
        assert_eq!(cam.pos, [1000, 2000 + 300, 3000 + (500 - 100) + 0x14]);
        assert_eq!(cam.published, cam.pos);
        assert_eq!(i.previous_pos, cam.pos);
    }

    #[test]
    fn rb06_looks_to_car_with_line_2_equal_direction() {
        let mut c = car2(0);
        c.trans = [0, 0, 0];
        c.pos = [0, 0, 0];
        let mut cam = Camera2::default();
        let mut i = intro2(1); // c=0: pos = (0, 300, 400)
        intro2_step(&mut i, &c, &mut cam, &mut Fx2::default());
        let e = cam.axes;
        assert!(
            (e[7] as i32 - 2458).abs() < 24 && (e[8] as i32 - 3277).abs() < 24,
            "{e:?}"
        );
        assert!((e[6] as i32).abs() < 24);
    }
}

// ---- The name entry of a record (`0x40a780`, `0x451fe0`, `0x42d730`) ----

/// `< 0xf`: the maximum is 15 characters (NUL in the 16th).
pub const MAX_NAME: usize = 15;
/// The value at `0x49a704` (the period of the blinking `_`).
pub const PERIOD_BLINKS: i64 = 30;
/// Bytes of the `.rec`: 6 classes x 0x80, from `0x4bcc48`.
pub const REC_BYTES: usize = 0x300;
pub const REC_BYTE_CLASS: usize = 0x80;
/// Offsets inside the class block.
pub const REC_NAMES: usize = 0x18;
pub const REC_EXTRA: usize = 0x78;

/// `0x6ee270[0..0x100]`: the set of valid characters, `A-Z0-9` and the space (the rest at 0).
pub fn charset_6ee270() -> [u8; 256] {
    let mut t = [0u8; 256];
    for (i, c) in b"ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789 ".iter().enumerate() {
        t[i] = *c;
    }
    t
}

/// The name being edited (`0x4bd940`, `0x4bd950`, `0x4bd958`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NameInput {
    pub name: [u8; 16],
    pub length: usize,
    /// Position 1..6 in the table; `-1` = does not enter.
    pub position: i32,
}

impl Default for NameInput {
    fn default() -> Self {
        Self {
            name: [0; 16],
            length: 0,
            position: -1,
        }
    }
}

/// Class block of the `.rec` (0x80 B): 6 times (+0x00), 6 names of 16 B (+0x18), 2 dwords (+0x78).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RecClass {
    pub times: [u32; 6],
    pub names: [[u8; 16]; 6],
    pub extra: [u32; 2],
}

/// Everything that the drawing/reading pair touches.
#[derive(Clone, Debug)]
pub struct NameState {
    pub input: NameInput,
    /// `0x4bcc48`: as 6 classes.
    pub rec: [RecClass; 6],
    /// `0x4bdb24`: the CLASS (0..5); the track is `track`.
    pub class: usize,
    /// `0x6eac30`.
    pub track: usize,
    /// `0x4bc618` / `0x4bc61c` / `0x4bc620`.
    pub time: u32,
    pub time_61c: u32,
    pub time_620: u32,
    /// `0x4bc610` / `0x4bcc3c`.
    pub key: u8,
    pub new_key: bool,
    /// `0x4bc81c` (replay/name mode) / `0x6c15dc` (confirmed) / `0x4bc828` (frame).
    pub replay_mode: bool,
    pub confirmed: bool,
    pub frame: i64,
    /// `0x6ee270`.
    pub charset: [u8; 256],
}

impl NameState {
    pub fn new() -> Self {
        Self {
            input: NameInput::default(),
            rec: [RecClass::default(); 6],
            class: 0,
            track: 0,
            time: 0,
            time_61c: 0,
            time_620: 0,
            key: 0,
            new_key: false,
            replay_mode: true,
            confirmed: false,
            frame: 0,
            charset: charset_6ee270(),
        }
    }
}

/// What the drawing asks for (screen, `0x6c9f8c/90/94/98`, `0x6eac28`, `0x6eae10`).
#[derive(Clone, Copy, Debug, Default)]
pub struct NameScreen {
    pub w: i32,          // 0x6c9f8c
    pub h: i32,          // 0x6c9f94
    pub width_98: i32, // 0x6c9f98
    pub mode_6eac28: i32,
    pub flag_6eae10: i32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NameIcon {
    /// `0x708910`
    A,
    /// `0x70cf10`
    B,
}

pub const WHITE_COLOR: u32 = 0xffff_ffff;
pub const PLAYER_COLOR: u32 = 0;

/// The routines: drawing (`0x40a780`), BufferSwap, keyboard and the `.rec`.
pub trait NameEffects {
    /// `panel(0,0,0x6c9f98,0x32,0x11,0x56,0xf1,0xb,0x2e,0x7f)` + `background(0x6fb738,...)`.
    fn background(&mut self);
    /// The name of the track (index 0..20, x `0x40` in `0x70ec10`), at (0x16, 1).
    fn track_name(&mut self, index: usize);
    /// `FUN_00403860(0x11,5)` e `FUN_00403090(0x6c9f98-0x39,5)`.
    fn pre_icon(&mut self, x_403090: i32);
    fn icon(&mut self, i: NameIcon);
    fn panel(&mut self, kind: u32, x: i32, y: i32, w: i32, h: i32);
    /// `&0x70a910` (title, "ENTER NAME"): `FUN_0048f340(0x6fb738, y, 1, ...)`, centred on the
    /// screen.
    fn title(&mut self, y: i32);
    fn text(&mut self, x: i32, y: i32, s: &str, color: u32);
    /// `FUN_0041a060` formats the ticks.
    fn time(&mut self, x: i32, y: i32, ticks: u32, color: u32);
    /// `panel(0, 0x6c9f94-0x32, ...)`.
    fn close_panel(&mut self, y: i32);
    /// `BufferSwap(n)`.
    fn buffer_swap(&mut self, n: i32);
    /// `0x7084d4 == 1`.
    fn pressed_enter(&mut self) -> bool;
    /// `KeyCheckAll()`.
    fn key_check_all(&mut self);
    /// Rewrites the whole `.rec` (0x300 B).
    fn save_rec(&mut self, bytes: &[u8; REC_BYTES]);
    /// `FUN_0040db90`: `0x4bc640 = 0x4ad6a4 ; 0x6c9f54 = 0`.
    fn end_40db90(&mut self);
}

/// The name of the track: `n > 10 -> n -= 10`; `+10` if the track is in 11..20 or 31..40.
pub fn track_name_index(track: usize) -> usize {
    let mut n = track;
    while n > 10 {
        n -= 10;
    }
    if (11..=20).contains(&track) || (31..=40).contains(&track) {
        n += 10;
    }
    n
}

fn name_text(n: &[u8; 16]) -> String {
    let f = n.iter().position(|&b| b == 0).unwrap_or(16);
    String::from_utf8_lossy(&n[..f]).into_owned()
}

/// `0x40a780`. With `position < 1` (does not enter) the original never draws: only the heading.
pub fn draw_input(s: &NameState, e: &NameScreen, fx: &mut dyn NameEffects) {
    let pos = s.input.position;
    let x = e.w - 0xba;
    let xn = e.w - 0xb4;
    let xt = e.w + 0xb4;
    fx.background();
    fx.track_name(track_name_index(s.track));
    fx.pre_icon(e.width_98 - 0x39);
    if e.mode_6eac28 == 0 || (e.mode_6eac28 == 1 && e.flag_6eae10 == 0) {
        fx.icon(NameIcon::A);
    } else if e.mode_6eac28 == 1 && e.flag_6eae10 == 1 {
        fx.icon(NameIcon::B);
    }
    fx.panel(0x2b, x, e.h - 0xd2, 0x174, 0x1e);
    fx.title(e.h - 0xd2);
    let mut y = e.h - 0xb2;
    let cl = &s.rec[s.class];
    if pos != 1 && pos - 1 >= 0 {
        for i in 1..pos {
            fx.panel(0x29, x, y, 0x174, 0x14);
            let k = (i - 1) as usize;
            fx.text(
                xn,
                y + 1,
                &format!("{} {}", i, name_text(&cl.names[k])),
                WHITE_COLOR,
            );
            fx.time(xt, y + 1, cl.times[k], WHITE_COLOR);
            y += 0x14;
        }
    }
    fx.panel(0x2b, x, y, 0x174, 0x14);
    let name = name_text(&s.input.name);
    let line = if s.frame % PERIOD_BLINKS < PERIOD_BLINKS / 2 {
        format!("{pos} {name}.")
    } else {
        format!("{pos} {name}")
    };
    fx.text(xn, y + 1, &line, PLAYER_COLOR);
    fx.time(xt, y + 1, s.time, PLAYER_COLOR);
    if (1..6).contains(&pos) {
        // lines pos+1..6: show the OLD slots pos..5 (the table before the insertion)
        for n in (pos + 1)..=6 {
            y += 0x14;
            fx.panel(0x29, x, y, 0x174, 0x14);
            let k = (n - 2) as usize;
            fx.text(
                xn,
                y + 1,
                &format!("{} {}", n, name_text(&cl.names[k])),
                WHITE_COLOR,
            );
            fx.time(xt, y + 1, cl.times[k], WHITE_COLOR);
        }
    }
    fx.close_panel(e.h - 0x32);
}

/// Backspace (`FUN_004643b0`, only with `0x4bc81c != 0`): deletes the last one; does not arm
/// `0x4bcc3c`.
pub fn clear_last(s: &mut NameState) {
    let e = &mut s.input;
    if s.replay_mode && e.length != 0 {
        e.length -= 1;
        e.name[e.length.min(15)] = 0;
    }
}

/// `FUN_0042d730(pos, name, 16)`: inserts at `pos` (1..6), moves `pos..5 -> pos+1..6`, writes the
/// time and the name.
pub fn insert_and_serialize(s: &mut NameState) -> [u8; REC_BYTES] {
    let pos = s.input.position as usize;
    let name = s.input.name;
    let (t, a, b) = (s.time, s.time_61c, s.time_620);
    let c = &mut s.rec[s.class];
    for i in (pos..6).rev() {
        c.times[i] = c.times[i - 1];
        c.names[i] = c.names[i - 1];
    }
    c.times[pos - 1] = t;
    c.names[pos - 1] = name;
    if pos == 1 {
        c.extra = [a, b];
    }
    let mut out = [0u8; REC_BYTES];
    for (k, cl) in s.rec.iter().enumerate() {
        let base = k * REC_BYTE_CLASS;
        for i in 0..6 {
            out[base + i * 4..base + i * 4 + 4].copy_from_slice(&cl.times[i].to_le_bytes());
            out[base + REC_NAMES + i * 16..base + REC_NAMES + i * 16 + 16]
                .copy_from_slice(&cl.names[i]);
        }
        for i in 0..2 {
            out[base + REC_EXTRA + i * 4..base + REC_EXTRA + i * 4 + 4]
                .copy_from_slice(&cl.extra[i].to_le_bytes());
        }
    }
    out
}

/// `0x451fe0`. Returns `true` when Enter closed the entry.
pub fn input_step(s: &mut NameState, fx: &mut dyn NameEffects) -> bool {
    if fx.pressed_enter() {
        while fx.pressed_enter() {
            fx.key_check_all();
        }
        // a length > 15 is not protected in the original; here it does not crash
        let c = s.input.length.min(15);
        s.input.name[c] = 0;
        if s.input.position == -1 {
            s.confirmed = true;
            s.replay_mode = false;
        } else {
            s.replay_mode = false;
            s.confirmed = true;
            let rec = insert_and_serialize(s);
            fx.save_rec(&rec);
        }
        s.input.name[0] = 0;
        s.input.length = 0;
        fx.end_40db90();
        true
    } else {
        if s.new_key {
            let c = s.input.length;
            if c < MAX_NAME && s.charset.contains(&s.key) {
                s.input.name[c] = s.key;
                s.input.length = c + 1;
                s.input.name[c + 1] = 0;
            }
            s.new_key = false;
        }
        false
    }
}

/// The `0x4bc81c != 0` branch of `RaceFrame` (only with `0x6c15dc == 0`): `0x40a780`,
/// `BufferSwap(1)`, `0x451fe0`.
pub fn name_branch(s: &mut NameState, e: &NameScreen, fx: &mut dyn NameEffects) {
    if s.confirmed {
        return;
    }
    draw_input(s, e, fx);
    fx.buffer_swap(1);
    input_step(s, fx);
    s.frame += 1;
}

#[cfg(test)]
mod tests_rb03 {
    use super::*;

    #[derive(Default)]
    struct Fx {
        log: Vec<String>,
        enter: u32,
        checks: u32,
        rec: Option<Vec<u8>>,
    }
    impl NameEffects for Fx {
        fn background(&mut self) {
            self.log.push("background".into());
        }
        fn track_name(&mut self, i: usize) {
            self.log.push(format!("track {i}"));
        }
        fn pre_icon(&mut self, x: i32) {
            self.log.push(format!("pre {x}"));
        }
        fn icon(&mut self, i: NameIcon) {
            self.log.push(format!("icon {i:?}"));
        }
        fn panel(&mut self, t: u32, x: i32, y: i32, w: i32, h: i32) {
            self.log
                .push(format!("panel {t:#x} {x} {y} {w:#x} {h:#x}"));
        }
        fn title(&mut self, _y: i32) {
            self.log.push("title".into());
        }
        fn text(&mut self, x: i32, y: i32, s: &str, c: u32) {
            self.log.push(format!("text {x} {y} {s} {c:#x}"));
        }
        fn time(&mut self, x: i32, y: i32, t: u32, c: u32) {
            self.log.push(format!("time {x} {y} {t} {c:#x}"));
        }
        fn close_panel(&mut self, y: i32) {
            self.log.push(format!("close {y}"));
        }
        fn buffer_swap(&mut self, n: i32) {
            self.log.push(format!("swap {n}"));
        }
        fn pressed_enter(&mut self) -> bool {
            if self.enter > 0 {
                self.enter -= 1;
                true
            } else {
                false
            }
        }
        fn key_check_all(&mut self) {
            self.checks += 1;
        }
        fn save_rec(&mut self, b: &[u8; REC_BYTES]) {
            self.log.push("save".into());
            self.rec = Some(b.to_vec());
        }
        fn end_40db90(&mut self) {
            self.log.push("end".into());
        }
    }

    fn key(s: &mut NameState, fx: &mut Fx, c: u8) {
        s.key = c;
        s.new_key = true;
        input_step(s, fx);
    }

    fn name16(t: &str) -> [u8; 16] {
        let mut n = [0u8; 16];
        n[..t.len()].copy_from_slice(t.as_bytes());
        n
    }

    fn table() -> NameState {
        let mut s = NameState::new();
        s.class = 2;
        for i in 0..6 {
            s.rec[2].times[i] = 100 + i as u32;
            s.rec[2].names[i] = name16(&format!("N{}", i + 1));
        }
        s.time = 99;
        s.time_61c = 7;
        s.time_620 = 8;
        s
    }

    #[test]
    fn rb03_limit_and_15_and_16_does_not_enter() {
        let mut s = NameState::new();
        let mut fx = Fx::default();
        for _ in 0..16 {
            key(&mut s, &mut fx, b'A');
        }
        assert_eq!(s.input.length, 15);
        assert_eq!(s.input.name[15], 0);
        assert!(!s.new_key);
    }

    #[test]
    fn rb03_only_enter_table_keys() {
        let mut s = NameState::new();
        let mut fx = Fx::default();
        key(&mut s, &mut fx, 0x41);
        key(&mut s, &mut fx, 0x01);
        key(&mut s, &mut fx, b'a');
        key(&mut s, &mut fx, b' ');
        assert_eq!(s.input.length, 2);
        assert_eq!(&s.input.name[..3], b"A \0");
        s.key = b'B';
        input_step(&mut s, &mut fx);
        assert_eq!(s.input.length, 2);
    }

    #[test]
    fn rb03_backspace_clears_last_only_in_mode_name_and_without_arm_key() {
        let mut s = NameState::new();
        let mut fx = Fx::default();
        key(&mut s, &mut fx, b'A');
        key(&mut s, &mut fx, b'B');
        clear_last(&mut s);
        assert_eq!((s.input.length, s.input.name[1]), (1, 0));
        assert!(!s.new_key);
        clear_last(&mut s);
        clear_last(&mut s);
        assert_eq!(s.input.length, 0);
        key(&mut s, &mut fx, b'C');
        s.replay_mode = false;
        clear_last(&mut s);
        assert_eq!(s.input.length, 1);
    }

    #[test]
    fn rb03_enter_inserts_in_slot_3_shifts_and_rewrites_0x300() {
        let mut s = table();
        s.input.position = 3;
        s.input.name = name16("EU");
        s.input.length = 2;
        let mut fx = Fx {
            enter: 1,
            ..Default::default()
        };
        assert!(input_step(&mut s, &mut fx));
        let c = &s.rec[2];
        assert_eq!(c.times, [100, 101, 99, 102, 103, 104]);
        assert_eq!(name_text(&c.names[2]), "EU");
        assert_eq!(name_text(&c.names[3]), "N3");
        assert_eq!(name_text(&c.names[5]), "N5");
        assert_eq!(c.extra, [0, 0]); // only with pos == 1
        let rec = fx.rec.unwrap();
        assert_eq!(rec.len(), 0x300);
        assert_eq!(&rec[0x100 + 8..0x100 + 12], &99u32.to_le_bytes());
        assert_eq!(&rec[0x100 + 0x18 + 32..0x100 + 0x18 + 34], b"EU");
        assert_eq!(&rec[0..0x100], &[0u8; 0x100]);
    }

    #[test]
    fn rb03_pos_1_saves_also_61c_and_620() {
        let mut s = table();
        s.input.position = 1;
        let mut fx = Fx {
            enter: 1,
            ..Default::default()
        };
        input_step(&mut s, &mut fx);
        assert_eq!(s.rec[2].times, [99, 100, 101, 102, 103, 104]);
        assert_eq!(s.rec[2].extra, [7, 8]);
        let rec = fx.rec.unwrap();
        assert_eq!(&rec[0x100 + 0x78..0x100 + 0x80], &[7, 0, 0, 0, 8, 0, 0, 0]);
    }

    #[test]
    fn rb03_pos_minus_1_does_not_save_but_closes() {
        let mut s = table();
        s.input.position = -1;
        let before = s.rec;
        let mut fx = Fx {
            enter: 1,
            ..Default::default()
        };
        assert!(input_step(&mut s, &mut fx));
        assert!(fx.rec.is_none());
        assert_eq!(s.rec, before);
        assert!(s.confirmed && !s.replay_mode);
        assert_eq!(fx.log, ["end"]);
    }

    #[test]
    fn rb03_enter_wait_release_before_of_close() {
        let mut s = table();
        s.input.position = 2;
        let mut fx = Fx {
            enter: 4,
            ..Default::default()
        };
        input_step(&mut s, &mut fx);
        assert_eq!(fx.checks, 3);
        assert_eq!(fx.enter, 0);
        let g = fx.log.iter().position(|l| l == "save").unwrap();
        assert!(g < fx.log.len());
    }

    #[test]
    fn rb03_blinks_has_period_30() {
        let mut s = table();
        s.input.position = 1;
        s.input.name = name16("AB");
        let e = NameScreen {
            w: 400,
            h: 300,
            width_98: 200,
            ..Default::default()
        };
        let with = |frame: i64, s: &mut NameState| {
            s.frame = frame;
            let mut fx = Fx::default();
            draw_input(s, &e, &mut fx);
            fx.log.iter().any(|l| l.contains("1 AB. "))
        };
        assert!(with(0, &mut s));
        assert!(!with(15, &mut s));
        assert!(with(30, &mut s));
        assert!(with(44, &mut s));
        assert!(!with(45, &mut s));
    }

    #[test]
    fn rb03_drawing_pos_3_uses_old_lines_and_class() {
        let mut s = table();
        s.input.position = 3;
        s.input.name = name16("EU");
        s.track = 13;
        let e = NameScreen {
            w: 400,
            h: 300,
            width_98: 200,
            mode_6eac28: 1,
            flag_6eae10: 1,
        };
        let mut fx = Fx::default();
        draw_input(&s, &e, &mut fx);
        let l = &fx.log;
        assert_eq!(l[0], "background");
        assert_eq!(l[1], "track 13"); // 13 -> 3 -> +10
        assert_eq!(l[2], format!("pre {}", 200 - 0x39));
        assert_eq!(l[3], "icon B");
        assert_eq!(l[4], "panel 0x2b 214 90 0x174 0x1e"); // h - 0xd2
        assert_eq!(l[5], "title");
        assert_eq!(l[6], "panel 0x29 214 122 0x174 0x14");
        assert_eq!(l[7], "text 220 123 1 N1 0xffffffff");
        assert_eq!(l[8], "time 580 123 100 0xffffffff");
        assert_eq!(l[9], "panel 0x29 214 142 0x174 0x14");
        assert_eq!(l[10], "text 220 143 2 N2 0xffffffff");
        assert_eq!(l[12], "panel 0x2b 214 162 0x174 0x14");
        assert!(l[13].starts_with("text 220 163 3 EU") && l[13].ends_with(" 0x0"));
        assert_eq!(l[14], "time 580 163 99 0x0");
        assert_eq!(l[16], "text 220 183 4 N3 0xffffffff");
        assert_eq!(l[17], "time 580 183 102 0xffffffff");
        assert_eq!(l[22], "text 220 223 6 N5 0xffffffff");
        assert_eq!(l[24], format!("close {}", 300 - 0x32));
        assert_eq!(l.len(), 25);
    }

    #[test]
    fn rb03_pos_1_does_not_draw_previous_and_pos_6_does_not_draw_finals() {
        let e = NameScreen {
            w: 400,
            h: 300,
            width_98: 200,
            ..Default::default()
        };
        let count = |pos: i32| {
            let mut s = table();
            s.input.position = pos;
            let mut fx = Fx::default();
            draw_input(&s, &e, &mut fx);
            fx.log
                .iter()
                .filter(|l| l.starts_with("panel 0x29"))
                .count()
        };
        assert_eq!(count(1), 5);
        assert_eq!(count(6), 5);
        assert_eq!(count(2), 5);
    }

    #[test]
    fn rb03_icon_depends_from_6eac28_and_6eae10() {
        let ic = |m: i32, f: i32| {
            let mut s = table();
            s.input.position = 1;
            let e = NameScreen {
                mode_6eac28: m,
                flag_6eae10: f,
                ..Default::default()
            };
            let mut fx = Fx::default();
            draw_input(&s, &e, &mut fx);
            fx.log.iter().find(|l| l.starts_with("icon")).cloned()
        };
        assert_eq!(ic(0, 1).as_deref(), Some("icon A"));
        assert_eq!(ic(1, 0).as_deref(), Some("icon A"));
        assert_eq!(ic(1, 1).as_deref(), Some("icon B"));
        assert_eq!(ic(2, 1), None);
    }

    #[test]
    fn track_name_rb03_index_goes_from_1_20() {
        assert_eq!(track_name_index(5), 5);
        assert_eq!(track_name_index(10), 10);
        assert_eq!(track_name_index(11), 11);
        assert_eq!(track_name_index(20), 10 + 10);
        assert_eq!(track_name_index(21), 1);
        assert_eq!(track_name_index(33), 13);
        assert_eq!(track_name_index(41), 1);
    }

    #[test]
    fn rb03_close_clears_name_length_and_states() {
        let mut s = table();
        s.input.position = 4;
        s.input.name = name16("ABC");
        s.input.length = 3;
        let mut fx = Fx {
            enter: 1,
            ..Default::default()
        };
        input_step(&mut s, &mut fx);
        assert_eq!((s.input.name[0], s.input.length), (0, 0));
        assert!(!s.replay_mode && s.confirmed);
        assert_eq!(fx.log.last().unwrap(), "end");
        assert_eq!(name_text(&s.rec[2].names[3]), "ABC");
    }

    #[test]
    fn branch_rb03_order_is_drawing_swap_reading_and_after_frame() {
        let mut s = table();
        s.input.position = 6;
        let e = NameScreen::default();
        let mut fx = Fx {
            enter: 1,
            ..Default::default()
        };
        name_branch(&mut s, &e, &mut fx);
        let p = |k: &str| fx.log.iter().position(|l| l.starts_with(k)).unwrap();
        assert!(p("background") < p("swap 1"));
        assert!(p("swap 1") < p("save"));
        assert_eq!(s.frame, 1);
        let n = fx.log.len();
        name_branch(&mut s, &e, &mut fx);
        assert_eq!((fx.log.len(), s.frame), (n, 1));
    }
}

// ---- The list of visible models ----

use crate::race_drawing::Model;

/// An entry of the visible list `0x6fd44c` (what `PrepareObjectModel` fills).
#[derive(Clone, Debug, Default)]
pub struct VisibleObject {
    /// `*(obj-8)+0x20 == 0x49efb8` and `+0x24 == 0x49ed88`; the others are skipped.
    pub common_class: bool,
    /// `obj == 0x6fd778`.
    pub is_camera: bool,
    pub model: Model,
    /// `model+0xd4`.
    pub model_d4: u32,
    /// `model+0xe0`.
    pub model_e0: u32,
    /// `model+0xb8 != 0`.
    pub has_b8: bool,
    /// `objecto+0xf8`.
    pub alpha_f8: u8,
}

/// The first 6 axes copied, the last 3 negated.
pub fn background_axes(e: &[i16; 9]) -> [i16; 9] {
    let mut o = *e;
    for k in 6..9 {
        o[k] = e[k].wrapping_neg();
    }
    o
}

#[cfg(test)]
mod tests_rb01 {
    use super::*;

    #[test]
    fn rb01_camera_6_first_equal_and_3_last_denied() {
        let e = [1, 2, 3, 4, 5, 6, 7, -8, 9];
        assert_eq!(background_axes(&e), [1, 2, 3, 4, 5, 6, -7, 8, -9]);
    }
}

//
// The pit menu (`MovePitMenu` 0x4842c0, constructor 0x4851a0).

/// Number of pages (`0x4a4c60`).
pub const PIT_PAGES: usize = 7;
/// 1 % of fuel on the `0x1000000` scale (`0x28f5c`).
pub const FUEL_STEP: i32 = 0x28f5c;
pub const FUEL_SCALE: i32 = 0x100_0000;
/// Time cost of the tyres (`0xb4`) and of the downforce/repair (`0x78`).
pub const TIRE_TIME: i32 = 0xb4;
pub const DOWNFORCE_TIME: i32 = 0x78;
/// `car+0x1eb8` at the start of the stop.
pub const STOPPED_DRIVER: i32 = 0x3c;
/// Divisor of `+0x534` (`[0x49ac00]`).
pub const DIVIDER_534: i32 = 925;

/// The fields of the car (`0x4bd988`) that the menu touches.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PitCar {
    pub time: i32,        // +0x1eb0
    pub driver: i32,       // +0x1eb8
    pub closed_menu: u8,  // +0x1ec4
    pub damage: i32,         // +0x1ed0
    pub downforce: i32,    // +0x1ed8
    pub v1edc: i32,        // +0x1edc
    pub v1ee0: i32,        // +0x1ee0
    pub v1ee4: i32,        // +0x1ee4
    pub v1ee8: i32,        // +0x1ee8
    pub fuel: i32,  // +0x2090
    pub v20d4: i32,        // +0x20d4
    pub v2114: i32,        // +0x2114
    pub tires: i32,        // +0x2180
    pub direction: i32,     // +0x25b8
    pub cursor_tires: i32, // +0x2704
    pub v534: i32,         // +0x534
}

/// The 5 keys, raw level (the menu computes the edge of up/down/Enter).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PitKeys {
    pub esq: bool,
    pub dir: bool,
    pub top: bool,
    pub low: bool,
    pub enter: bool,
}

/// The sound flags (`0xa2203c/3d/3e`) and the counter `0xa22038`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PitSounds {
    pub tires: bool,
    pub bips: i32,
    pub downforce: bool,
    pub direction: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PitAction {
    Nothing,
    Tires(i32),
    Direction(i32),
    Downforce(i32),
    Repair,
    FuelConfirms,
    FuelEsq,
    FuelDir,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PitItem {
    pub label: &'static str,
    pub time: i32,
    pub c: PitAction,
    pub a: PitAction,
    pub b: PitAction,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PitPage {
    pub title: &'static str,
    /// Only page 2 has a function (`LAB_00484e90`).
    pub function: bool,
    pub items: Vec<PitItem>,
}

fn item(label: &'static str, time: i32, c: PitAction) -> PitItem {
    PitItem {
        label,
        time,
        c,
        a: PitAction::Nothing,
        b: PitAction::Nothing,
    }
}

/// The table of 7 pages of the constructor `0x4851a0` (English texts).
pub fn pit_pages() -> [PitPage; PIT_PAGES] {
    use PitAction::*;
    let cancel = item("CANCEL", 0, Nothing);
    let pag = |title, function, items| PitPage {
        title,
        function,
        items,
    };
    [
        pag(
            "TYRES",
            false,
            vec![
                item("HARD", TIRE_TIME, Tires(0)),
                item("SOFT", TIRE_TIME, Tires(1)),
                item("INTERS", TIRE_TIME, Tires(2)),
                item("WETS", TIRE_TIME, Tires(3)),
                cancel,
            ],
        ),
        pag(
            "STEERING",
            false,
            vec![
                item("SLOW", 0, Direction(3)),
                item("NORMAL", 0, Direction(4)),
                item("FAST", 0, Direction(5)),
                cancel,
            ],
        ),
        pag(
            "FUEL",
            true,
            vec![
                PitItem {
                    label: "FUEL",
                    time: 0,
                    c: FuelConfirms,
                    a: FuelEsq,
                    b: FuelDir,
                },
                cancel,
            ],
        ),
        pag(
            "DOWNFORCE",
            false,
            vec![
                item("LOW", DOWNFORCE_TIME, Downforce(0)),
                item("MEDIUM", DOWNFORCE_TIME, Downforce(1)),
                item("HIGH", DOWNFORCE_TIME, Downforce(2)),
                cancel,
            ],
        ),
        // +0 of item 0 and the counter `0xa1dc24`, written by the runner (`PitMenu::shown_time`)
        pag(
            "DAMAGE",
            false,
            vec![item("REPAIR CAR", 0, Repair), cancel],
        ),
        pag("SAVE GAME", false, vec![item("SAVE GAME", 0, Nothing)]),
        pag("DONE", false, vec![item("LEAVE PITS", 0, Nothing)]),
    ]
}

/// What the menu asks of the rest of the game.
pub trait PitEffects {
    /// `PlaySample` at the listener `0x6fd418`: ids `0x33..0x37`.
    fn sound(&mut self, id: u32);
    /// `FUN_0042d6d0(car, n)`: the 4 wheel blocks (`+0x26e8/2708/2728/2748`).
    fn wheels(&mut self, n: i32);
    /// `FUN_0042cbb0`: save (`.lma`/`.lmp`); it is not the restart.
    fn save(&mut self);
    /// `FUN_0047b4f0(car, f)`: animated repair (`f == 0` = end).
    fn repair(&mut self, f: f32);
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PitMenu {
    pub page: usize, // 0xa1ab50
    pub item: usize,   // 0xa1ab54
    pub open: bool,
    pub sounds: PitSounds,
    pub tire_balance: i32,    // 0xa22034
    pub shown_time: i32, // 0xa1dc24
    pub fuel_sel: i32,       // 0xa1ab58
    pub fuel_cost: i32,     // 0xa1c4cc
    pub active_rep: bool,    // 0xa22020
    pub rep_total: i32,      // 0xa22024
    pub remaining_rep: i32,   // 0xa22028
    pub notice_6c15c8: i32,
    pub latch: [bool; 3],
    pub pages: [PitPage; PIT_PAGES],
}

impl Default for PitMenu {
    fn default() -> Self {
        PitMenu {
            page: 0,
            item: 0,
            open: false,
            sounds: PitSounds::default(),
            tire_balance: 0,
            shown_time: 0,
            fuel_sel: 0,
            fuel_cost: 0,
            active_rep: false,
            rep_total: 0,
            remaining_rep: 0,
            notice_6c15c8: 0,
            latch: [false; 3],
            pages: pit_pages(),
        }
    }
}

impl PitMenu {
    /// The opening of the menu (`CarGateHit` 0x47cc75..0x47ccb3 + hook `LAB_004842b0`): `+0x1ec4 =
    /// 0`, `+0x1eb0 = 0`.
    pub fn open(&mut self, car: &mut PitCar) {
        car.closed_menu = 0;
        car.time = 0;
        self.tire_balance = 0;
    }

    /// `pct` of the fuel to add (`trunc((sel - 2090) / 2^24 * 100)`).
    pub fn pct_fuel(&self, car: &PitCar) -> i32 {
        (((self.fuel_sel - car.fuel) as i64 * 100) >> 24) as i32
    }

    fn recompute_cost(&mut self, car: &PitCar) {
        let p = self.pct_fuel(car);
        self.fuel_cost = if p == 0 { 0 } else { 3 * p + 0x1e };
    }

    fn page_function(&mut self, car: &PitCar) {
        // LAB_00484e90 (only page 2)
        if self.pages[self.page].function {
            self.fuel_sel = car.fuel;
            self.fuel_cost = 0;
        }
    }

    fn downforce(&mut self, car: &mut PitCar, n: i32) {
        let (d20d4, d2114, k) = match n {
            0 => ((car.v1ee0 >> 12) + 4, car.v1edc, 4000),
            1 => ((car.v1ee0 >> 12) + 2, car.v1edc + 0x32, 25000),
            _ => (car.v1ee0 >> 12, car.v1edc + 0x64, 46000),
        };
        car.downforce = n;
        car.v20d4 = d20d4;
        car.v2114 = d2114;
        car.v534 = (k - car.v1ee4 - car.v1ee8 + 150 * car.v1edc) / DIVIDER_534;
        self.sounds.downforce = true;
        car.time = car.time.max(DOWNFORCE_TIME);
    }

    fn action(&mut self, a: PitAction, car: &mut PitCar, fx: &mut dyn PitEffects) {
        match a {
            PitAction::Nothing => {}
            PitAction::Tires(n) => {
                car.tires = n;
                self.sounds.tires = true;
                fx.wheels(n);
                if self.tire_balance < TIRE_TIME {
                    if self.tire_balance == 0 {
                        if car.time < TIRE_TIME {
                            car.time = TIRE_TIME;
                            self.tire_balance = TIRE_TIME;
                        }
                    } else {
                        car.time += TIRE_TIME;
                        self.tire_balance += TIRE_TIME;
                    }
                }
            }
            PitAction::Direction(v) => {
                car.direction = v;
                self.sounds.direction = true;
            }
            PitAction::Downforce(n) => self.downforce(car, n),
            PitAction::Repair => {
                if car.damage != 0 || self.active_rep {
                    let t = car.damage + 0x3c;
                    car.time = car.time.max(t);
                    if car.time < self.shown_time {
                        car.time += self.shown_time;
                    }
                    self.remaining_rep = t;
                    self.active_rep = true;
                    self.rep_total = t;
                }
            }
            PitAction::FuelEsq => {
                self.fuel_sel = (self.fuel_sel - FUEL_STEP).max(0).max(car.fuel);
                self.recompute_cost(car);
            }
            PitAction::FuelDir => {
                self.fuel_sel = (self.fuel_sel + FUEL_STEP).min(FUEL_SCALE);
                self.recompute_cost(car);
            }
            PitAction::FuelConfirms => {
                car.fuel = self.fuel_sel;
                if car.time < self.fuel_cost {
                    car.time = self.fuel_cost;
                }
                self.sounds.bips = self.fuel_cost;
            }
        }
    }
}

/// Page 5 (*SAVE GAME*) of the pit menu: only in the 24 Hours, stopped and with no service running.
pub(crate) fn page_5_visible(car: &PitCar, kind: i32) -> bool {
    kind == 5 && car.driver == STOPPED_DRIVER && car.time == 0
}

/// `MovePitMenu` (`0x4842c0`). `race` = `0x6eae10 == 1` (page 4 exists only in the race).
pub fn menu_step(
    m: &mut PitMenu,
    keys: &PitKeys,
    car: &mut PitCar,
    fx: &mut dyn PitEffects,
    kind: i32,
    race: bool,
) {
    if car.driver == STOPPED_DRIVER {
        if m.sounds.tires {
            fx.sound(0x34);
            m.sounds.tires = false;
        }
        if m.sounds.bips > 0 {
            m.sounds.bips -= 1;
            fx.sound(0x33);
        }
        if m.sounds.downforce {
            fx.sound(0x37);
            m.sounds.downforce = false;
        }
        if m.sounds.direction {
            fx.sound(0x36);
            m.sounds.direction = false;
        }
    }
    m.shown_time = if car.damage < 1 { 0 } else { car.damage + 0x3c };
    if m.tire_balance != 0 {
        m.tire_balance -= 1;
    }
    if m.active_rep && car.driver == STOPPED_DRIVER {
        fx.sound(0x35);
        m.remaining_rep -= 1;
        if m.remaining_rep == 0 {
            fx.repair(0.0);
            car.damage = 0; // FUN_0047b4f0 with f == 0
            m.active_rep = false;
        } else {
            fx.repair((m.rep_total - m.remaining_rep) as f32 / m.rep_total as f32);
        }
    }
    if car.closed_menu != 0 {
        return;
    }

    // left/right: level; up/down/Enter: edge 0->1
    let raw = [keys.top, keys.low, keys.enter];
    let mut ed = [false; 3];
    for i in 0..3 {
        ed[i] = raw[i] && !m.latch[i];
        m.latch[i] = raw[i];
    }
    let (top, low, enter) = (ed[0], ed[1], ed[2]);

    if !m.open {
        if keys.esq || keys.dir {
            m.notice_6c15c8 = 0;
        }
        let ok5 = page_5_visible(car, kind);
        if top {
            let mut p = (m.page + PIT_PAGES - 1) % PIT_PAGES;
            if p == 5 && !ok5 {
                p = 4;
            }
            if p == 4 && !race {
                p = 3;
            }
            m.page = p;
            m.page_function(car);
            m.notice_6c15c8 = 0;
        }
        if low {
            let mut p = (m.page + 1) % PIT_PAGES;
            if p == 4 && !race {
                p = 5;
            }
            if p == 5 && !ok5 {
                p = 6;
            }
            m.page = p;
            m.page_function(car);
            m.notice_6c15c8 = 0;
        }
        if enter {
            match m.page {
                6 => {
                    car.closed_menu = 1;
                    m.page = 0;
                    m.sounds.tires = false;
                    m.sounds.downforce = false;
                    m.sounds.direction = false;
                }
                5 => fx.save(),
                p => {
                    m.page_function(car);
                    m.item = match p {
                        0 => car.cursor_tires.max(0) as usize,
                        1 => (car.direction - 3).max(0) as usize,
                        3 => car.downforce.max(0) as usize,
                        _ => 0,
                    };
                    m.notice_6c15c8 = 0;
                    m.open = true;
                }
            }
        }
    } else {
        let n = m.pages[m.page].items.len();
        let it = m.pages[m.page].items[m.item.min(n - 1)];
        if keys.esq && it.a != PitAction::Nothing {
            m.action(it.a, car, fx);
        }
        if keys.dir && it.b != PitAction::Nothing {
            m.action(it.b, car, fx);
        }
        if top {
            m.item = (m.item + n - 1) % n;
        }
        if low {
            m.item = (m.item + 1) % n;
        }
        if enter {
            m.action(it.c, car, fx);
            m.open = false;
        }
    }
}

#[cfg(test)]
mod tests_rb04 {
    use super::*;

    #[derive(Default)]
    struct Fx {
        ev: Vec<String>,
    }
    impl PitEffects for Fx {
        fn sound(&mut self, id: u32) {
            self.ev.push(format!("sound{id:x}"));
        }
        fn wheels(&mut self, n: i32) {
            self.ev.push(format!("wheels{n}"));
        }
        fn save(&mut self) {
            self.ev.push("save".into());
        }
        fn repair(&mut self, f: f32) {
            self.ev.push(format!("rep{f:.2}"));
        }
    }

    fn car() -> PitCar {
        PitCar {
            driver: STOPPED_DRIVER,
            ..Default::default()
        }
    }
    fn k_enter() -> PitKeys {
        PitKeys {
            enter: true,
            ..Default::default()
        }
    }
    fn k_top() -> PitKeys {
        PitKeys {
            top: true,
            ..Default::default()
        }
    }
    fn k_low() -> PitKeys {
        PitKeys {
            low: true,
            ..Default::default()
        }
    }
    fn nothing() -> PitKeys {
        PitKeys::default()
    }
    fn play(m: &mut PitMenu, t: PitKeys, c: &mut PitCar, fx: &mut Fx, kind: i32, corr: bool) {
        menu_step(m, &t, c, fx, kind, corr);
        menu_step(m, &nothing(), c, fx, kind, corr);
    }
    fn open(m: &mut PitMenu, pag: usize, c: &mut PitCar, fx: &mut Fx) {
        m.page = pag;
        play(m, k_enter(), c, fx, 5, true);
        assert!(m.open || pag >= 5);
    }

    #[test]
    fn rb04_seven_pages_with_5_4_2_4_2_1_1_items() {
        let p = pit_pages();
        let n: Vec<_> = p.iter().map(|x| x.items.len()).collect();
        assert_eq!(n, [5, 4, 2, 4, 2, 1, 1]);
        assert_eq!(PIT_PAGES, 7);
        assert_eq!(p[2].items[0].a, PitAction::FuelEsq);
        assert!(p.iter().enumerate().all(|(i, x)| x.function == (i == 2)));
        assert_eq!(p[0].items[0].time, 0xb4);
        assert_eq!(p[3].items[2].time, 0x78);
        assert_eq!(p[1].items[0].time, 0);
    }

    #[test]
    fn rb04_wrap_is_modular_never_minus_1() {
        let (mut m, mut c, mut fx) = (PitMenu::default(), car(), Fx::default());
        play(&mut m, k_top(), &mut c, &mut fx, 5, true);
        assert_eq!(m.page, 6);
        play(&mut m, k_low(), &mut c, &mut fx, 5, true);
        assert_eq!(m.page, 0);
        play(&mut m, k_top(), &mut c, &mut fx, 1, true);
        assert_eq!(m.page, 6);
    }

    #[test]
    fn page_4_rb04_jumps_is_from_5() {
        let (mut m, mut c, mut fx) = (PitMenu::default(), car(), Fx::default());
        m.page = 3;
        play(&mut m, k_low(), &mut c, &mut fx, 5, false);
        assert_eq!(m.page, 5);
        m.page = 3;
        play(&mut m, k_low(), &mut c, &mut fx, 1, false);
        assert_eq!(m.page, 6);
        m.page = 6;
        play(&mut m, k_top(), &mut c, &mut fx, 1, false); // 5 -> 4 -> 3
        assert_eq!(m.page, 3);
        m.page = 3;
        play(&mut m, k_low(), &mut c, &mut fx, 1, true);
        assert_eq!(m.page, 4);
        c.time = 1;
        play(&mut m, k_low(), &mut c, &mut fx, 5, true);
        assert_eq!(m.page, 6);
    }

    #[test]
    fn rb04_tires_add_b4_and_move_in_wheels_only_if_balance_for_less_that_b4() {
        for n in 0..4 {
            let (mut m, mut c, mut fx) = (PitMenu::default(), car(), Fx::default());
            open(&mut m, 0, &mut c, &mut fx);
            m.item = n;
            play(&mut m, k_enter(), &mut c, &mut fx, 5, true);
            assert_eq!(c.tires, n as i32);
            assert!(fx.ev.contains(&format!("wheels{n}")));
            assert_eq!(c.time, 0xb4);
        }
        let (mut m, mut c, mut fx) = (PitMenu::default(), car(), Fx::default());
        c.time = 0x100;
        m.tire_balance = 100;
        m.action(PitAction::Tires(1), &mut c, &mut fx);
        assert_eq!((c.time, m.tire_balance), (0x100 + 0xb4, 100 + 0xb4));
        m.action(PitAction::Tires(2), &mut c, &mut fx);
        assert_eq!(c.time, 0x100 + 0xb4);
    }

    #[test]
    fn rb04_direction_puts_3_4_5_and_sound_36() {
        for (i, v) in [3, 4, 5].into_iter().enumerate() {
            let (mut m, mut c, mut fx) = (PitMenu::default(), car(), Fx::default());
            open(&mut m, 1, &mut c, &mut fx);
            m.item = i;
            play(&mut m, k_enter(), &mut c, &mut fx, 5, true);
            assert_eq!(c.direction, v);
            menu_step(&mut m, &nothing(), &mut c, &mut fx, 5, true);
            assert!(fx.ev.contains(&"sound36".to_string()));
        }
    }

    #[test]
    fn list_rb04_cursor_starts_in_current_value() {
        let (mut m, mut c, mut fx) = (PitMenu::default(), car(), Fx::default());
        c.direction = 5;
        open(&mut m, 1, &mut c, &mut fx);
        assert_eq!(m.item, 2);
        m.open = false;
        c.downforce = 1;
        open(&mut m, 3, &mut c, &mut fx);
        assert_eq!(m.item, 1);
        m.open = false;
        c.cursor_tires = 3;
        open(&mut m, 0, &mut c, &mut fx);
        assert_eq!(m.item, 3);
    }

    #[test]
    fn rb04_downforce_puts_1ed8_formula_534_sound_37_and_time_78() {
        let ks = [4000, 25000, 46000];
        for n in 0..3 {
            let (mut m, mut c, mut fx) = (PitMenu::default(), car(), Fx::default());
            c.v1edc = 10;
            c.v1ee0 = 0x3000;
            c.v1ee4 = 100;
            c.v1ee8 = 200;
            c.downforce = 9;
            open(&mut m, 3, &mut c, &mut fx);
            m.item = n as usize;
            play(&mut m, k_enter(), &mut c, &mut fx, 5, true);
            assert_eq!(c.downforce, n);
            assert_eq!(c.v534, (ks[n as usize] - 100 - 200 + 1500) / 925);
            assert_eq!(c.v20d4, 3 + [4, 2, 0][n as usize]);
            assert_eq!(c.v2114, 10 + [0, 0x32, 0x64][n as usize]);
            assert_eq!(c.time, 0x78);
            assert!(fx.ev.contains(&"sound37".to_string()));
        }
    }

    #[test]
    fn rb04_save_in_page_5_does_not_open_list_nor_restarts() {
        let (mut m, mut c, mut fx) = (PitMenu::default(), car(), Fx::default());
        m.page = 5;
        play(&mut m, k_enter(), &mut c, &mut fx, 5, true);
        assert_eq!(fx.ev, ["save"]);
        assert!(!m.open);
        assert_eq!((m.page, c.closed_menu), (5, 0));
    }

    #[test]
    fn rb04_exit_in_page_6_closes_lap_0_and_clears_3_flags() {
        let (mut m, mut c, mut fx) = (PitMenu::default(), car(), Fx::default());
        m.page = 6;
        m.sounds.tires = true;
        m.sounds.downforce = true;
        m.sounds.direction = true;
        c.driver = 0;
        menu_step(&mut m, &k_enter(), &mut c, &mut fx, 5, true);
        assert_eq!((c.closed_menu, m.page), (1, 0));
        assert_eq!(m.sounds, PitSounds::default());
        menu_step(&mut m, &k_low(), &mut c, &mut fx, 5, true);
        assert_eq!(m.page, 0);
    }

    #[test]
    fn rb04_each_sound_plays_one_time_and_only_with_driver_3c() {
        let (mut m, mut c, mut fx) = (PitMenu::default(), car(), Fx::default());
        m.sounds = PitSounds {
            tires: true,
            bips: 2,
            downforce: true,
            direction: true,
        };
        c.driver = 5;
        menu_step(&mut m, &nothing(), &mut c, &mut fx, 5, true);
        assert!(fx.ev.is_empty());
        c.driver = STOPPED_DRIVER;
        for _ in 0..4 {
            menu_step(&mut m, &nothing(), &mut c, &mut fx, 5, true);
        }
        let n = |s: &str| fx.ev.iter().filter(|e| *e == s).count();
        assert_eq!((n("sound34"), n("sound37"), n("sound36")), (1, 1, 1));
        assert_eq!(n("sound33"), 2);
        assert_eq!(m.sounds.bips, 0);
    }

    #[test]
    fn rb04_enter_in_page_opens_list_and_enter_in_list_closes() {
        let (mut m, mut c, mut fx) = (PitMenu::default(), car(), Fx::default());
        menu_step(&mut m, &k_enter(), &mut c, &mut fx, 5, true);
        assert!(m.open);
        menu_step(&mut m, &k_enter(), &mut c, &mut fx, 5, true);
        assert!(m.open);
        menu_step(&mut m, &nothing(), &mut c, &mut fx, 5, true);
        menu_step(&mut m, &k_enter(), &mut c, &mut fx, 5, true);
        assert!(!m.open);
    }

    #[test]
    fn rb04_enter_in_page_page_flame_function_is_not_callback_c() {
        let (mut m, mut c, mut fx) = (PitMenu::default(), car(), Fx::default());
        c.fuel = 0x400000;
        m.fuel_sel = 7;
        m.fuel_cost = 9;
        m.page = 2;
        play(&mut m, k_enter(), &mut c, &mut fx, 5, true);
        assert!(m.open);
        assert_eq!((m.fuel_sel, m.fuel_cost), (0x400000, 0));
        assert_eq!(c.time, 0);
        assert_eq!(m.sounds.bips, 0);
    }

    #[test]
    fn rb04_esq_dir_are_level_in_list_and_zero_6c15c8_in_page() {
        let (mut m, mut c, mut fx) = (PitMenu::default(), car(), Fx::default());
        m.notice_6c15c8 = 5;
        menu_step(
            &mut m,
            &PitKeys {
                esq: true,
                ..Default::default()
            },
            &mut c,
            &mut fx,
            5,
            true,
        );
        assert_eq!(m.notice_6c15c8, 0);
        open(&mut m, 2, &mut c, &mut fx);
        m.fuel_sel = 10 * FUEL_STEP;
        let dir = PitKeys {
            dir: true,
            ..Default::default()
        };
        for _ in 0..3 {
            menu_step(&mut m, &dir, &mut c, &mut fx, 5, true);
        }
        assert_eq!(m.fuel_sel, 13 * FUEL_STEP);
        assert_eq!(m.pct_fuel(&c), 12);
        assert_eq!(m.fuel_cost, 3 * 12 + 0x1e);
    }

    #[test]
    fn rb04_fuel_esq_does_not_go_down_current_dir_below_limits_scale_and_c_confirms() {
        let (mut m, mut c, mut fx) = (PitMenu::default(), car(), Fx::default());
        c.fuel = 5 * FUEL_STEP;
        m.fuel_sel = 6 * FUEL_STEP;
        m.action(PitAction::FuelEsq, &mut c, &mut fx);
        m.action(PitAction::FuelEsq, &mut c, &mut fx);
        assert_eq!(m.fuel_sel, 5 * FUEL_STEP);
        assert_eq!(m.fuel_cost, 0);
        m.fuel_sel = FUEL_SCALE - 10;
        m.action(PitAction::FuelDir, &mut c, &mut fx);
        assert_eq!(m.fuel_sel, FUEL_SCALE);
        m.action(PitAction::FuelConfirms, &mut c, &mut fx);
        assert_eq!(c.fuel, FUEL_SCALE);
        assert_eq!(m.sounds.bips, m.fuel_cost);
        assert_eq!(c.time, m.fuel_cost);
    }

    #[test]
    fn rb04_shown_time_is_0_to_damage_less_that_1_and_damage_more_3c_else() {
        let (mut m, mut c, mut fx) = (PitMenu::default(), car(), Fx::default());
        for (d, expected) in [(-30, 0), (0, 0), (1, 0x3d), (100, 0x3c + 100)] {
            c.damage = d;
            menu_step(&mut m, &nothing(), &mut c, &mut fx, 5, true);
            assert_eq!(m.shown_time, expected, "damage {d}");
        }
    }

    #[test]
    fn rb04_repair_animates_and_in_end_zeros_damage() {
        let (mut m, mut c, mut fx) = (PitMenu::default(), car(), Fx::default());
        c.damage = 1;
        m.action(PitAction::Repair, &mut c, &mut fx);
        assert_eq!((m.rep_total, m.remaining_rep, c.time), (0x3d, 0x3d, 0x3d));
        menu_step(&mut m, &nothing(), &mut c, &mut fx, 5, true);
        assert_eq!(fx.ev[0], "sound35");
        assert_eq!(fx.ev[1], format!("rep{:.2}", 1.0 / 61.0));
        for _ in 0..60 {
            menu_step(&mut m, &nothing(), &mut c, &mut fx, 5, true);
        }
        assert_eq!(fx.ev.last().unwrap(), "rep0.00");
        assert!(!m.active_rep);
        assert_eq!(c.damage, 0);
        let mut c2 = car();
        let mut m2 = PitMenu::default();
        m2.action(PitAction::Repair, &mut c2, &mut fx);
        assert!(!m2.active_rep);
    }

    #[test]
    fn rb04_opening_puts_open_menu_time_0_and_balance_0() {
        let (mut m, mut c) = (PitMenu::default(), car());
        c.closed_menu = 1;
        c.time = 99;
        m.tire_balance = 50;
        m.open(&mut c);
        assert_eq!((c.closed_menu, c.time, m.tire_balance), (0, 0, 0));
    }

    #[test]
    fn tire_rb04_balance_decreases_1_per_frame() {
        let (mut m, mut c, mut fx) = (PitMenu::default(), car(), Fx::default());
        m.tire_balance = 3;
        for _ in 0..5 {
            menu_step(&mut m, &nothing(), &mut c, &mut fx, 5, true);
        }
        assert_eq!(m.tire_balance, 0);
    }
}
