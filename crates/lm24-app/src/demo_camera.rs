//! The demo camera (`DemoCamera` `FUN_00402850`, the hook `DAT_004bc640` that `FUN_00423450`
//! installs in type 8), with the trackside camera `FUN_00412cd0`, and the order of the cars on the
//! track `FUN_00474b90` that it reads.
//!
//! Every `4a92a0` frames (60 or 90) it picks a random car (`RandModulo(6c235c)`, up to `3·n` tries,
//! only moving ones, `|+0x262c| >= 0x88e`) and a kind of view: trackside, on board, from the
//! neighbouring car or the end camera.

use lm24_data::car_sim::normalize;
use lm24_engine::particles::Random;

use crate::branches::Camera2;

/// `0x6c66`: the distance (sum of absolute values, `u`) beyond which there is no trackside camera.
pub const NEAR_CAMERA: i32 = 0x6c66;
/// `0x88e`: below this (`|+0x262c|`) the car is stopped and is not picked.
pub const MINIMUM_SPEED: i32 = 0x88e;
/// `0x3c`: the gap (`DAT_004bc718`) that allows the neighbour view.
pub const NEIGHBOR_INTERVAL: i32 = 0x3c;
/// `0x43960000`: the on-board focal length.
pub const FOCAL_TO_EDGE: f32 = 300.0;
/// `0x44bb8000`: the focal length of the neighbour view.
pub const NEIGHBOR_FOCAL: f32 = 1500.0;
/// `0x5c`: the factor of `DAT_006c1aa8` in the gap wrap-around (`FUN_00474b90`).
pub const LAP_FACTOR: i32 = 0x5c;
/// `DAT_004a4938`: the divisor of the gap (`× 0xb11fd3b9 >> 39`, ≈ / 185).
pub const INTERVAL_MAGIC: u64 = 0xb11f_d3b9;

/// A trackside camera (`0x4a809c + i·0x24`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TrackCamera {
    /// `+0x00..+0x08`: the position in `u`.
    pub pos: [i32; 3],
    /// `+0x1e` (`0x4a80ba`): 1 = fixed (`CAMERAFIXED`), 0 = follows (`CAMERAFOLLOW`).
    pub fixed: bool,
    /// `+0x0c..+0x1c` (`0x4a80a8`): the 9 `i16` of the orientation of the fixed camera.
    pub axes: [i16; 9],
    /// `+0x20` (`0x4a80bc`): the 4th field of `CAMERAFOLLOW` (0 without zoom, 2 = up to 8172).
    pub zoom: i32,
}

/// The cameras of the track's `.ls`, in file order (`DAT_004a9354` counts both kinds).
pub fn ls_cameras(ls: &lm24_data::ls::LevelScript) -> Vec<TrackCamera> {
    let i = |c: &lm24_data::ls::LsCommand, k: usize| c.arg_i64(k).unwrap_or(0) as i32;
    ls.commands
        .iter()
        .filter_map(|c| match c.keyword.as_str() {
            "CAMERAFOLLOW" => Some(TrackCamera {
                pos: [i(c, 0), i(c, 1), i(c, 2)],
                fixed: false,
                axes: [0; 9],
                zoom: i(c, 3),
            }),
            "CAMERAFIXED" => Some(TrackCamera {
                pos: [i(c, 0), i(c, 1), i(c, 2)],
                fixed: true,
                axes: std::array::from_fn(|k| i(c, 3 + k) as i16),
                zoom: 0,
            }),
            _ => None,
        })
        .collect()
}

/// `FUN_00474b90(0)`: the order of the cars on the track (`DAT_004bc658`, table indices), the index
/// of each one and the gaps.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct OrderInTrack {
    pub list_4bc658: Vec<usize>,
    pub index_544: Vec<usize>,
    pub interval_4bc718: Vec<i32>,
}

impl OrderInTrack {
    /// One step, after the classification (`0x47b365`). `table` is `DAT_004bd998` (1-based).
    pub fn run_step(
        &mut self,
        count_6c1a74: i32,
        kind_6ea98c: i32,
        table: &[Option<usize>],
        lap_2550: &[i32],
        length_1aa8: i32,
    ) {
        let n = lap_2550.len();
        if self.list_4bc658.len() != n {
            self.list_4bc658 = (0..n).collect();
            self.index_544 = vec![0; n];
            self.interval_4bc718 = vec![0; n];
        }
        let l = &mut self.list_4bc658;
        if count_6c1a74 < 0 {
            if n > 2 && kind_6ea98c != 9 {
                for i in 0..n - 1 {
                    for j in i + 1..n {
                        if lap_2550[l[j]] < lap_2550[l[i]] {
                            l.swap(i, j);
                        }
                    }
                }
            }
        } else {
            for (i, e) in l.iter_mut().enumerate() {
                if let Some(Some(k)) = table.get(n - i) {
                    *e = *k;
                }
            }
        }
        for i in 0..n {
            let car = l[i];
            self.index_544[car] = i;
            let prox = l[(i + 1) % n];
            let (a, b) = (lap_2550[car], lap_2550[prox]);
            let mut d = b.wrapping_sub(a);
            if b < a {
                d = d.wrapping_add(length_1aa8.wrapping_mul(LAP_FACTOR));
            }
            let s = d >> 31;
            let q = (u64::from((d ^ s) as u32) * INTERVAL_MAGIC) >> 39;
            self.interval_4bc718[i] = (q as u32 as i32) ^ s;
        }
    }
}

/// What the camera reads from each car of the table.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct CameraCar {
    /// `+0x18..+0x20` (`raw`).
    pub pos: [i32; 3],
    /// `+0x30..+0x38`.
    pub vel: [i32; 3],
    /// `+0xa4..+0xb4`.
    pub orient: [i16; 9],
    /// `+0x262c`.
    pub ai_speed: i32,
    /// `+0x2534`.
    pub lap_2534: i32,
    /// `+0x25e5`.
    pub finished_25e5: bool,
    /// `+0x2670`.
    pub lost_2670: bool,
    /// `+0x2048/204c/2050` (o `CAMPOS` do `lmcars.ls`).
    pub fields_2048: [i32; 3],
}

/// The mode (`DAT_004ad85c`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DemoMode {
    /// 0: the trackside camera (`FUN_00412cd0`).
    #[default]
    Track,
    /// 1: on board.
    ToEdge,
    /// 2: the end camera (`FUN_00401c20`).
    End,
    /// 4: from the neighbouring car.
    Neighbor,
}

/// The camera state (globals that last between races, as in the original).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct DemoCameraState {
    /// `DAT_004a92a0`: the frames until the next choice.
    pub time_4a92a0: i32,
    /// `DAT_004a92b8`: the last one drawn.
    pub drawn_4a92b8: usize,
    /// `DAT_004bc634` (the table index).
    pub car_4bc634: usize,
    /// `DAT_004ad850`, `DAT_004ad84c` (`0` no `FUN_0040ce60`).
    pub car_4ad850: usize,
    pub camera_4ad84c: i32,
    pub mode_4ad85c: DemoMode,
    pub mode_4ad860: DemoMode,
    /// `DAT_004b030c`: the neighbour of mode 4.
    pub neighbor_4b030c: usize,
    /// `DAT_004a8098`: the trackside camera.
    pub camera_4a8098: usize,
    /// `DAT_004b0308`: the countdown of the fixed camera before changing.
    pub count_4b0308: i32,
    /// `DAT_006fd418/428`: the camera of the previous frame (the fixed one reads the 3rd row).
    pub last: Option<Camera2>,
}

/// The camera state between races. In the original [`DemoCameraState`] are globals of `lemans.exe`
/// that nobody resets.
#[derive(Debug, Clone, Default, bevy::prelude::Resource)]
pub struct KeptDemoCamera(pub DemoCameraState);

impl KeptDemoCamera {
    /// What the next race receives.
    pub fn to_race(&self) -> DemoCameraState {
        DemoCameraState { last: None, ..self.0.clone() }
    }
}

impl DemoCameraState {
    /// `FUN_004135f0` (`DAT_00706258`), the demo and replay part: the car (table index) of the
    /// camera.
    pub fn car_without_drawing_4135f0(&self) -> Option<usize> {
        match self.mode_4ad85c {
            DemoMode::ToEdge => Some(self.car_4bc634),
            DemoMode::Neighbor => Some(self.neighbor_4b030c),
            DemoMode::Track | DemoMode::End => None,
        }
    }

    /// O `FUN_0040ce60` (`4ad850 = 0`, `4ad84c = 0`) e o `FUN_00423450` (`4a8098 = 0`).
    pub fn from_session(&mut self) {
        self.car_4ad850 = 0;
        self.camera_4ad84c = 0;
        self.camera_4a8098 = 0;
    }
}

/// What one frame of the camera returns.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DemoCameraOutput {
    pub camera: Camera2,
    /// `DAT_006ee074`; `None` = that of the chase camera (`DAT_006c9fb0`).
    pub focal: Option<f32>,
    /// `DAT_006fd414 = 1`: the camera cut.
    pub cut: bool,
}

/// The input of a frame.
pub struct DemoCameraInput<'a> {
    pub cars: &'a [CameraCar],
    pub cameras: &'a [TrackCamera],
    pub order: &'a OrderInTrack,
    /// `DAT_004bd96c`.
    pub laps_4bd96c: i32,
    /// `DAT_006fd856`: the fog. `4a8080 != 0`: always follows car `4a9330` of the table (the
    /// replay).
    pub fixed_car_4a9330: Option<usize>,
    pub fog_6fd856: bool,
    /// `DAT_006fd54c`: how many objects the drawing saw.
    pub visible_6fd54c: usize,
    /// `DAT_00706254`/`DAT_00706255`: the pause (neither picks nor counts).
    pub pause: bool,
}

fn abs(v: i32) -> i32 {
    v.wrapping_abs()
}

/// The orientation looking from the camera to the target (`FUN_00412cd0` / mode 4): the 3rd row is
/// the normalised `d`.
pub fn axes_of(d: [i32; 3]) -> [i16; 9] {
    let (_, n) = normalize(d);
    let (x, y, z) = (n[0] as i16, n[1] as i16, n[2] as i16);
    let yy = i32::from(y);
    let mut m = [
        z.wrapping_neg(),
        0,
        x,
        (-(i32::from(x) * yy >> 12)) as i16,
        (0x1000 - (yy * yy >> 12)) as i16,
        (-(i32::from(z) * yy >> 12)) as i16,
        x,
        y,
        z,
    ];
    crate::frame::reorthogonalize(&mut m);
    m
}

/// One frame of `DemoCamera` (type 8, without `4a92c8`). `rng` is the game's `RandModulo`.
pub fn demo_camera(
    s: &mut DemoCameraState,
    e: &DemoCameraInput,
    rng: &mut impl Random,
) -> Option<DemoCameraOutput> {
    let n = e.cars.len();
    if n == 0 {
        return None;
    }
    let mut cut = false;
    if !e.pause {
        if s.time_4a92a0 == 0 {
            choose(s, e, rng);
            cut = true;
        } else {
            s.time_4a92a0 -= 1;
        }
    }
    let car = e.cars[s.car_4bc634.min(n - 1)];
    let eye_of = |p: [i32; 3]| p.map(|v| v >> 6);
    let (camera, focal) = match s.mode_4ad85c {
        DemoMode::Track => track_camera(s, e, &car, cut),
        DemoMode::ToEdge if !e.fog_6fd856 => {
            let o = car.orient.map(i32::from);
            let c = car.fields_2048;
            let p = eye_of(car.pos);
            let line = |k: usize| (o[k] * c[0] + o[k + 1] * c[1] + o[k + 2] * c[2]) >> 12;
            let eye = [line(0) + p[0], line(3) + p[1] - 100, line(6) + p[2]];
            let m = car.orient;
            let axes = [
                m[0].wrapping_neg(),
                m[3].wrapping_neg(),
                m[6].wrapping_neg(),
                m[1],
                m[4],
                m[7],
                m[2].wrapping_neg(),
                m[5].wrapping_neg(),
                m[8].wrapping_neg(),
            ];
            (Camera2 { pos: eye, axes, published: eye }, Some(FOCAL_TO_EDGE))
        }
        DemoMode::ToEdge | DemoMode::End => {
            if s.mode_4ad85c == DemoMode::ToEdge {
                s.mode_4ad85c = DemoMode::End;
                s.mode_4ad860 = DemoMode::End;
            }
            (crate::end_camera::end_camera(car.pos), Some(crate::end_camera::FOCAL))
        }
        DemoMode::Neighbor => {
            let v = e.cars[s.neighbor_4b030c.min(n - 1)];
            let p = eye_of(v.pos);
            let eye = [p[0], p[1] + 0x32, p[2]];
            let d = std::array::from_fn(|k| (v.pos[k] - car.pos[k]) >> 6);
            (Camera2 { pos: eye, axes: axes_of(d), published: eye }, Some(NEIGHBOR_FOCAL))
        }
    };
    s.last = Some(camera);
    Some(DemoCameraOutput { camera, focal, cut })
}

/// The choice (`0x402873..0x402cdf`, with `DAT_004a92a0 == 0`).
fn choose(s: &mut DemoCameraState, e: &DemoCameraInput, rng: &mut impl Random) {
    let n = e.cars.len();
    let laps = e.laps_4bd96c;
    let mut attempts = 0usize;
    loop {
        if let Some(idx) = e.fixed_car_4a9330 {
            (s.drawn_4a92b8, s.car_4bc634) = (idx, idx);
            break;
        }
        let idx = rng.rand_module(n as i32) as usize;
        s.drawn_4a92b8 = idx;
        s.car_4bc634 = idx;
        if n * 3 < attempts {
            s.car_4bc634 = s.car_4ad850;
            s.drawn_4a92b8 = s.car_4ad850;
            break;
        }
        attempts += 1;
        let c = &e.cars[idx];
        let other = (abs(c.ai_speed) < MINIMUM_SPEED && c.lap_2534 <= laps)
            || c.finished_25e5
            || laps < c.lap_2534
            || c.lost_2670;
        if !other {
            break;
        }
    }
    let car = e.cars[s.car_4bc634.min(n - 1)];
    // The nearest trackside camera (with the car slightly ahead: `+0x30 >> 2`).
    let mut near = None;
    let mut best = NEAR_CAMERA;
    for (u, c) in e.cameras.iter().enumerate() {
        let d = abs(c.pos[0] - ((car.pos[0] >> 6) + (car.vel[0] >> 2)))
            + abs(c.pos[1] - (car.pos[1] >> 6))
            + abs(c.pos[2] - ((car.pos[2] >> 6) + (car.vel[2] >> 2)));
        if d < best {
            best = d;
            near = Some(u);
        }
    }
    let time = |rng: &mut dyn FnMut(i32) -> i32| rng(2) * 0x1e + 0x3c;
    let mut r = |k: i32| rng.rand_module(k);
    // Type 8 (`0x402a4a`): the neighbour, 1 time in 3 or without a camera.
    let mut neighbor = false;
    if (near.is_none() || r(6) < 2) && n >= 2 {
        let k = e.order.index_544.get(s.car_4bc634).copied().unwrap_or(0);
        let gap = |i: usize| e.order.interval_4bc718.get(i).copied().unwrap_or(i32::MAX);
        let list = &e.order.list_4bc658;
        let choice = if gap(k) < NEIGHBOR_INTERVAL {
            Some(if k + 1 > n - 1 { 0 } else { k + 1 })
        } else {
            let a = if k == 0 { n - 1 } else { k - 1 };
            (gap(a) < NEIGHBOR_INTERVAL).then_some(a)
        };
        if let Some(i) = choice.and_then(|i| list.get(i).copied()) {
            s.neighbor_4b030c = i;
            s.mode_4ad85c = DemoMode::Neighbor;
            s.time_4a92a0 = time(&mut r);
            neighbor = true;
        }
    }
    if !neighbor {
        match near {
            p if p.is_none() || r(5) < 2 => {
                s.mode_4ad85c = if r(2) == 0 { DemoMode::ToEdge } else { DemoMode::End };
                s.time_4a92a0 = time(&mut r);
            }
            Some(u) => {
                let u = u as i32;
                if s.camera_4ad84c == u && s.drawn_4a92b8 != s.car_4ad850 && s.mode_4ad860 == DemoMode::Track
                {
                    s.car_4bc634 = s.car_4ad850;
                    s.time_4a92a0 = time(&mut r);
                } else if s.camera_4ad84c == u
                    && s.drawn_4a92b8 == s.car_4ad850
                    && s.mode_4ad860 == DemoMode::Track
                {
                    s.time_4a92a0 = time(&mut r);
                } else {
                    s.car_4bc634 = s.drawn_4a92b8;
                    s.car_4ad850 = s.drawn_4a92b8;
                    s.camera_4ad84c = u;
                    s.camera_4a8098 = u as usize;
                    s.time_4a92a0 = time(&mut r);
                }
                s.mode_4ad85c = DemoMode::Track;
            }
            None => unreachable!(),
        }
    }
    s.mode_4ad860 = s.mode_4ad85c;
}

/// `FUN_00412cd0`: the trackside camera `4a8098`.
fn track_camera(
    s: &mut DemoCameraState,
    e: &DemoCameraInput,
    car: &CameraCar,
    cut: bool,
) -> (Camera2, Option<f32>) {
    if cut {
        s.count_4b0308 = 0x1e;
    }
    let Some(c) = e.cameras.get(s.camera_4a8098).copied() else {
        return (crate::end_camera::end_camera(car.pos), Some(crate::end_camera::FOCAL));
    };
    if c.fixed {
        // `0x412d0b..`: the normalised camera position against the 3rd row of the previous frame.
        let (_, d) = normalize(c.pos);
        let r = s.last.map_or([0i16; 9], |u| u.axes).map(i32::from);
        let sum = i64::from((r[6] * d[0] >> 12) + (r[7] * d[1] >> 12)) + i64::from(r[8] * d[2] >> 12);
        if sum >= 0 {
            s.count_4b0308 = 0x1e;
        } else {
            s.count_4b0308 -= 1;
            if s.count_4b0308 == 0 {
                s.time_4a92a0 = 0;
            }
        }
        if e.visible_6fd54c == 0 {
            s.count_4b0308 -= 1;
            if s.count_4b0308 == 0 {
                s.time_4a92a0 = 0;
            }
        } else {
            s.count_4b0308 = 0xf;
        }
        return (Camera2 { pos: c.pos, axes: c.axes, published: c.pos }, None);
    }
    let p = car.pos.map(|v| v >> 6);
    let (dist, _) = normalize([p[0] - c.pos[0], 0, p[2] - c.pos[2]]);
    let dist = dist.clamp(1, 0x7fff);
    let focal = if c.zoom != 0 {
        let f = f32::from((dist >> 1) as i16);
        Some(if c.zoom == 2 {
            if f > 8172.0 {
                8172.0
            } else if f < 512.0 {
                512.0
            } else {
                f
            }
        } else if f > 1024.0 {
            1024.0
        } else if f < 512.0 {
            512.0
        } else {
            f
        })
    } else {
        None
    };
    let d = [c.pos[0] - p[0], c.pos[1] - (car.pos[1] >> 6), c.pos[2] - p[2]];
    (Camera2 { pos: c.pos, axes: axes_of(d), published: c.pos }, focal)
}

#[cfg(test)]
mod tests {
    use super::*;
    use lm24_engine::particles::Generator;

    #[test]
    fn camera_state_passes_to_next_demo() {
        let mut e = DemoCameraState {
            time_4a92a0: 47,
            drawn_4a92b8: 3,
            car_4bc634: 3,
            car_4ad850: 5,
            camera_4ad84c: 2,
            camera_4a8098: 4,
            ..Default::default()
        };
        e.last = Some(Camera2 { pos: [1; 3], axes: [0; 9], published: [1; 3] });
        let g = KeptDemoCamera(e.clone());
        let mut next = g.to_race();
        next.from_session();
        assert_eq!(next.time_4a92a0, 47, "4a92a0 is not reset");
        assert_eq!((next.drawn_4a92b8, next.car_4bc634), (3, 3));
        assert_eq!((next.car_4ad850, next.camera_4ad84c, next.camera_4a8098), (0, 0, 0));
        assert_eq!(next.last, None);
    }

    fn car(x: i32, v: i32) -> CameraCar {
        CameraCar {
            pos: [x << 6, 0, 0],
            vel: [0, 0, 0],
            orient: [0x1000, 0, 0, 0, 0x1000, 0, 0, 0, 0x1000],
            ai_speed: v,
            fields_2048: [0, 50, 100],
            ..Default::default()
        }
    }

    #[test]
    fn order_in_track_and_intervals() {
        let mut o = OrderInTrack::default();
        o.run_step(-1, 8, &[], &[1850, 370, 0], 100);
        assert_eq!(o.list_4bc658, vec![2, 1, 0]);
        assert_eq!(o.index_544, vec![2, 1, 0]);
        assert_eq!(o.interval_4bc718[0], 2);
        assert_eq!(o.interval_4bc718[1], 8);
        // 0 − 1850 + 9200 = 7350 → 39.
        assert_eq!(o.interval_4bc718[2], 39);
    }

    #[test]
    fn before_start_order_and_inverted_standings() {
        let mut o = OrderInTrack::default();
        o.run_step(5, 8, &[None, Some(1), Some(0), Some(2)], &[0, 0, 0], 100);
        assert_eq!(o.list_4bc658, vec![2, 0, 1]);
    }

    #[test]
    fn choose_one_car_that_moves() {
        let cars = [car(0, 0), car(1000, 5000), car(2000, 0)];
        let mut o = OrderInTrack::default();
        o.run_step(-1, 8, &[], &[0, 30000, 60000], 100);
        let e = DemoCameraInput {
            cars: &cars,
            cameras: &[],
            order: &o,
            laps_4bd96c: 999,
            fixed_car_4a9330: None,
            fog_6fd856: false,
            visible_6fd54c: 1,
            pause: false,
        };
        let mut s = DemoCameraState::default();
        let mut g = Generator::with_state(1);
        let output = demo_camera(&mut s, &e, &mut g).unwrap();
        assert!(output.cut);
        assert_eq!(s.car_4bc634, 1);
        assert!(matches!(s.mode_4ad85c, DemoMode::ToEdge | DemoMode::End));
        assert!(s.time_4a92a0 == 60 || s.time_4a92a0 == 90);
        let t = s.time_4a92a0;
        let second = demo_camera(&mut s, &e, &mut g).unwrap();
        assert!(!second.cut);
        assert_eq!(s.time_4a92a0, t - 1);
    }

    #[test]
    fn to_edge_eye_and_car_fields() {
        let cars = [car(1000, 5000)];
        let o = OrderInTrack::default();
        let e = DemoCameraInput {
            cars: &cars,
            cameras: &[],
            order: &o,
            laps_4bd96c: 999,
            fixed_car_4a9330: None,
            fog_6fd856: false,
            visible_6fd54c: 1,
            pause: false,
        };
        let mut s = DemoCameraState { time_4a92a0: 10, mode_4ad85c: DemoMode::ToEdge, ..Default::default() };
        let r = demo_camera(&mut s, &e, &mut Generator::with_state(1)).unwrap();
        assert_eq!(r.camera.pos, [1000, -50, 100]);
        assert_eq!(&r.camera.axes[6..], &[0, 0, -0x1000]);
        assert_eq!(r.focal, Some(FOCAL_TO_EDGE));
        let e2 = DemoCameraInput { fog_6fd856: true, ..e };
        demo_camera(&mut s, &e2, &mut Generator::with_state(1)).unwrap();
        assert_eq!(s.mode_4ad85c, DemoMode::End);
    }

    #[test]
    fn track_camera_follows_car_with_zoom() {
        let cars = [car(3000, 5000)];
        let o = OrderInTrack::default();
        let cams = [TrackCamera { pos: [0, 0, 0], fixed: false, axes: [0; 9], zoom: 1 }];
        let e = DemoCameraInput {
            cars: &cars,
            cameras: &cams,
            order: &o,
            laps_4bd96c: 999,
            fixed_car_4a9330: None,
            fog_6fd856: false,
            visible_6fd54c: 1,
            pause: false,
        };
        let mut s = DemoCameraState { time_4a92a0: 10, ..Default::default() };
        let r = demo_camera(&mut s, &e, &mut Generator::with_state(1)).unwrap();
        assert_eq!(r.camera.pos, [0, 0, 0]);
        assert_eq!(r.focal, Some(1024.0));
        assert!(r.camera.axes[6] < -4000, "the 3rd row points from the car to the camera");
    }

    #[test]
    fn camera_car_not_if_draws() {
        let at = |mode| DemoCameraState {
            mode_4ad85c: mode,
            car_4bc634: 3,
            neighbor_4b030c: 5,
            ..Default::default()
        };
        assert_eq!(at(DemoMode::ToEdge).car_without_drawing_4135f0(), Some(3));
        assert_eq!(at(DemoMode::Neighbor).car_without_drawing_4135f0(), Some(5));
        assert_eq!(at(DemoMode::Track).car_without_drawing_4135f0(), None);
        assert_eq!(at(DemoMode::End).car_without_drawing_4135f0(), None);
    }
}
