//! The fireworks (`FIREWORKS x y z` of the `.ls`).
//!
//! | function | what it does |
//! |---|---|
//! | `RunLevelScript` `0x48c383` | stores the launchers at `0x4a92cc` (12 B, count `0x4a9358`) |
//! | `FUN_00411340` | one step: launch, move, burst (called by `FUN_0040d0b0`, before the sparks) |
//! | `FUN_004126c0` | draws each particle as a 6-pixel square (from `FUN_004031c0`) |

use crate::sign_flag::{mul, rot_x, rot_z};
use bevy::asset::RenderAssetUsages;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;
use lm24_engine::particles::Random;

/// `0x4116f1` (`MOV EAX, 0x12c`).
pub const PARTICLES: usize = 300;
/// `0x4b0298`, `0x4b029c`, `0x4b02a0` e `0x4b02a4..ac` (`FUN_0040ce60`).
const GRAVITY: i32 = 0x28;
const CLEAR: u8 = 8;
const SCATTER: i32 = 200;
const LAUNCH_SPEED: [i32; 3] = [0, 900, 0];
/// `PlaySample(0, id, 16000, …)`.
pub const VOLUME: i32 = 16000;
/// The sprite record (`0x6f5370 = 0x6f43d0 + 100 · 0x28`).
const RECORD: usize = 100;
/// The half side in pixels (`0x412820`: ±3), on the 640×480 screen like the rest of the HUD.
const SIDE_MIDDLE_PX: f32 = 3.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Particle {
    /// `+0x00`: −1 = free.
    pub kind: i32,
    /// `+0x04`.
    pub age: i32,
    /// `+0x08..0x10` (u).
    pub pos: [i32; 3],
    /// `+0x14..0x1c` (u per step).
    pub vel: [i32; 3],
    /// `+0x20..0x22`. Nobody reads `+0x23` (`RandModulo(6) + 4`); only the random draw counts.
    pub color: [u8; 3],
}

const FREE: Particle = Particle {
    kind: -1,
    age: 0,
    pos: [0; 3],
    vel: [0; 3],
    color: [0; 3],
};

/// `SetSoundPos(pos, 0)` e `PlaySample(0, id, 16000, pitch)`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FireSound {
    pub id: u32,
    pub pitch: i32,
    pub pos_u: [i32; 3],
}

#[derive(Debug, Clone)]
pub struct Fireworks {
    /// `0x4a92cc`.
    pub launchers: Vec<[i32; 3]>,
    pub particles: Vec<Particle>,
    /// `0x6fe21c != 0 && 0x6fd854 != 0` of this frame.
    pub on: bool,
    pub sounds: Vec<FireSound>,
}

impl Default for Fireworks {
    fn default() -> Self {
        Self {
            launchers: Vec::new(),
            particles: vec![FREE; PARTICLES],
            on: false,
            sounds: Vec::new(),
        }
    }
}

/// The launchers of the `.ls`, in file order.
pub fn ls_launchers(ls: &lm24_data::ls::LevelScript) -> Vec<[i32; 3]> {
    ls.with("FIREWORKS")
        .filter_map(|c| {
            let n = |i: usize| c.arg_i64(i).map(|v| v as i32);
            Some([n(0)?, n(1)?, n(2)?])
        })
        .collect()
}

/// `0x6fd854`: no fog, in the sessions with a weather list (`FUN_0048f5c0`); otherwise from the
/// weather code.
pub fn clean_sky(f: &crate::frame_link::FrameBinding) -> bool {
    if crate::program_weather::not_written(f) {
        // Outside `1..=0x21` `FUN_00465710` does not write it: the previous race's value.
        f.previous_weather.v6fd854
    } else if f.cfg.scale == 0 {
        matches!(f.code_co, Some(1..=0x0a | 0x0d..=0x0f | 0x13..=0x14))
    } else {
        f.weather.conditions.get(f.weather.current).is_some_and(|c| !c.fog)
    }
}

impl Fireworks {
    /// `FUN_0040ce60`: all free.
    pub fn clear(&mut self) {
        self.particles.fill(FREE);
        self.sounds.clear();
    }

    /// `FUN_00411320`.
    fn place(&self) -> Option<usize> {
        self.particles.iter().position(|p| p.kind == -1)
    }

    fn sound(&mut self, id: u32, pitch: i32, pos_u: [i32; 3]) {
        self.sounds.push(FireSound { id, pitch, pos_u });
    }

    /// One step (`FUN_00411340`).
    pub fn advance(&mut self, rng: &mut impl Random) {
        if self.launchers.is_empty() || !self.on {
            return;
        }
        let l = rng.rand_module(0x1e) as usize;
        if let (Some(&base), Some(i)) = (self.launchers.get(l), self.place()) {
            self.throw(base, i, rng);
        }
        for i in 0..PARTICLES {
            self.move_one(i, rng);
        }
    }

    /// `0x41137b..0x4114ee`.
    fn throw(&mut self, base: [i32; 3], i: usize, rng: &mut impl Random) {
        let kind = match rng.rand_module(0x28) {
            r if r < 10 => 0,
            r if r < 0x14 => 3,
            r if r < 0x1e => 4,
            _ => 5,
        };
        let color = [(); 3].map(|_| rng.rand_module(0xff) as u8);
        rng.rand_module(6);
        let mut pos = base;
        for k in [0, 2] {
            pos[k] += rng.rand_module(10_000) - 5000;
        }
        let vel = LAUNCH_SPEED.map(|v| v + rng.rand_module(SCATTER));
        self.particles[i] = Particle { kind, age: 0, pos, vel, color };
        self.sound(0x25, 0, pos);
    }

    fn move_one(&mut self, i: usize, rng: &mut impl Random) {
        // The four tests of the original run in sequence: a 5 that ends becomes 2 and already moves
        // as such.
        if self.particles[i].kind == 5 {
            let p = &mut self.particles[i];
            p.age += 1;
            if p.age > 0x1e {
                p.age = 0;
                p.kind = 2;
            } else {
                walk(p, |v| (v * 5).div_euclid(3));
                let p = *p;
                if let Some(k) = self.place() {
                    let vx = p.vel[0] - 0xf + rng.rand_module(0x1e);
                    let vz = p.vel[2] - 0xf + rng.rand_module(0x1e);
                    self.particles[k] = Particle {
                        kind: 6,
                        age: p.age - 3,
                        pos: p.pos,
                        vel: [vx, p.vel[1] + 0x28, vz],
                        color: brighten(p),
                    };
                }
            }
        }
        if self.particles[i].kind == 4 {
            let p = &mut self.particles[i];
            p.age += 1;
            let p0 = *p;
            if p0.age == 3 {
                let pitch = rng.rand_module(10_000) + 20_000;
                self.sound(0x27, pitch, p0.pos);
            }
            let p = &mut self.particles[i];
            if p.age > 0x1e {
                p.kind = -1;
            } else {
                walk(p, |v| (v * 5).div_euclid(3));
                let p = *p;
                if let Some(k) = self.place() {
                    let vel = p.vel.map(|v| v - 0x32 + rng.rand_module(100));
                    self.particles[k] = Particle {
                        kind: 2,
                        age: 0,
                        pos: p.pos,
                        vel,
                        color: brighten(p),
                    };
                }
            }
        }
        if self.particles[i].kind == 3 {
            let p = &mut self.particles[i];
            p.age += 1;
            let p0 = *p;
            if p0.age == 3 {
                let pitch = rng.rand_module(10_000) + 20_000;
                self.sound(0x26, pitch, p0.pos);
            }
            let p = &mut self.particles[i];
            if p.age > 0x1e {
                p.kind = -1;
            } else {
                walk(p, |v| v * 2);
                let p = *p;
                if let Some(k) = self.place() {
                    let vx = rng.rand_module(100) - 0x32;
                    let vy = -rng.rand_module(200);
                    let vz = rng.rand_module(100) - 0x32;
                    self.particles[k] = Particle {
                        kind: 2,
                        age: 0,
                        pos: p.pos,
                        vel: [vx, vy, vz],
                        color: p.color,
                    };
                }
            }
        }
        match self.particles[i].kind {
            0 => {
                let p = &mut self.particles[i];
                p.age += 1;
                if p.age > 0x1e {
                    p.kind = -1;
                    let p = *p;
                    self.burst(p, rng);
                } else {
                    walk(p, |v| (v * 3) >> 1);
                }
            }
            2 => {
                let p = &mut self.particles[i];
                p.age += 1;
                if p.age > 0x1e {
                    p.kind = -1;
                } else {
                    move_and_clears(p, GRAVITY >> 4);
                }
            }
            6 => {
                let p = &mut self.particles[i];
                p.age += 1;
                if p.age > 0x1e {
                    p.age = 0;
                    p.kind = 2;
                } else {
                    move_and_clears(p, GRAVITY);
                }
            }
            _ => {}
        }
    }

    /// `0x411d2f..0x41265c`: the 24 directions are the rows of 4 random matrices and their
    /// opposites.
    fn burst(&mut self, p: Particle, rng: &mut impl Random) {
        let pitch = rng.rand_module(10_000) + 20_000;
        self.sound(0x24, pitch, p.pos);
        let mut dirs = Vec::with_capacity(24);
        for _ in 0..4 {
            let z = rot_z(rng.rand_module(0x1000));
            let x = rot_x(rng.rand_module(0x1000));
            let m = mul(&z, &x);
            for s in [1, -1] {
                dirs.extend(m.chunks(3).map(|l| [l[0] * s, l[1] * s, l[2] * s]));
            }
        }
        for d in &mut dirs {
            let sum: i32 = d.iter().map(|v| v.abs()).sum();
            let k = 10_000 / sum.max(1);
            *d = d.map(|v| v * k);
        }
        let one_color = rng.rand_module(10) < 8;
        for d in dirs {
            let Some(k) = self.place() else { continue };
            let color = if one_color {
                p.color
            } else {
                [(); 3].map(|_| rng.rand_module(0xff) as u8)
            };
            self.particles[k] = Particle {
                kind: 2,
                age: 0,
                pos: p.pos,
                vel: [0, 1, 2].map(|e| (d[e] >> 4) + p.vel[e]),
                color,
            };
        }
    }
}

/// `pos += f(vel)` and the gravity of the rockets.
fn walk(p: &mut Particle, f: impl Fn(i32) -> i32) {
    for k in 0..3 {
        p.pos[k] += f(p.vel[k]);
    }
    p.vel[1] -= GRAVITY;
}

fn move_and_clears(p: &mut Particle, gravity: i32) {
    for k in 0..3 {
        p.pos[k] += p.vel[k];
    }
    p.vel[1] -= gravity;
    p.color = p.color.map(|c| c.saturating_sub(CLEAR));
}

/// The trail colour of types 4 and 5: `+ age · 5`, at most 255.
fn brighten(p: Particle) -> [u8; 3] {
    p.color.map(|c| (i32::from(c) + p.age * 5).min(0xff) as u8)
}

/// The squares in world space (E): position and colour of each particle that passes the tests of
/// `FUN_004126c0`.
fn square(
    f: &Fireworks,
    cam: &Transform,
    px: f32,
    rng: &mut impl Random,
) -> Vec<(Vec3, f32, [f32; 4])> {
    if f.launchers.is_empty() || !f.on {
        return Vec::new();
    }
    let eye = cam.translation * 4096.0;
    let mut v = Vec::new();
    for p in f.particles.iter().filter(|p| p.kind != -1) {
        let world = Vec3::new(p.pos[0] as f32, p.pos[1] as f32, p.pos[2] as f32);
        let d = world - eye;
        if d.abs().max_element() >= 131_072.0 {
            continue;
        }
        let prof = d.dot(*cam.forward());
        if prof <= 256.0
            || d.dot(*cam.right()).abs() >= 32_767.0
            || d.dot(*cam.up()).abs() >= 32_767.0
        {
            continue;
        }
        let take = if p.kind == 0 { 0 } else { rng.rand_module(0x40) as u8 };
        let c = p.color.map(|c| f32::from(c.saturating_sub(take)) / 255.0);
        v.push((world / 4096.0, prof / 4096.0 * px * SIDE_MIDDLE_PX, [c[0], c[1], c[2], 1.0]));
    }
    v
}

#[derive(Component)]
pub struct BevyFireworks;

#[derive(Default)]
pub struct FireworksState {
    entity: Option<(Entity, Handle<Mesh>, Handle<StandardMaterial>)>,
    /// The track of the loaded sprite and its UV.
    track: Option<Option<u32>>,
    uv: [f32; 4],
    logged: bool,
}

/// Draws the fireworks: a single mesh, rebuilt every frame, added to the screen (`SetAlpha(2,
/// 0x80)`).
#[allow(clippy::too_many_arguments)]
pub fn draw_fireworks(
    race: Option<Res<crate::Race>>,
    drawing: Option<ResMut<crate::drawing_bevy::FrameDrawing>>,
    mut commands: Commands,
    camera: Query<(&Transform, &Projection), lm24_render_bevy::MainCamera>,
    (meshes, materials, images): (
        Option<ResMut<Assets<Mesh>>>,
        Option<ResMut<Assets<StandardMaterial>>>,
        Option<ResMut<Assets<Image>>>,
    ),
    game: Option<Res<crate::Game>>,
    choice: Option<Res<crate::menus::Choice>>,
    mut state: Local<FireworksState>,
) {
    let (Some(mut meshes), Some(mut materials), Some(mut images)) = (meshes, materials, images)
    else {
        return;
    };
    let (Some(race), Some(mut drawing)) = (race, drawing) else {
        if let Some((e, ..)) = state.entity.take() {
            commands.entity(e).try_despawn();
        }
        return;
    };
    let Ok((cam, projection)) = camera.single() else { return };
    let Projection::Perspective(perspective) = projection else { return };
    let px = 2.0 * (perspective.fov * 0.5).tan() / 480.0;
    let quads = square(&race.0.smoke.fireworks, cam, px, &mut drawing.frame_link.rng);
    if quads.is_empty() {
        if let Some((e, ..)) = &state.entity {
            commands.entity(*e).try_insert(Visibility::Hidden);
        }
        return;
    }
    if !state.logged {
        state.logged = true;
        println!("fireworks: drawing ({} particles in this frame)", quads.len());
    }
    if state.entity.is_none() {
        let h = meshes.add(Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default()));
        let m = materials.add(StandardMaterial {
            base_color: lm24_render_bevy::raw_color::rgba(1.0, 1.0, 1.0, 128.0 / 255.0),
            unlit: true,
            cull_mode: None,
            alpha_mode: AlphaMode::Add,
            // `AddToAlphaBucket` (without `AndFog`): the fog does not touch it.
            fog_enabled: false,
            ..default()
        });
        let e = commands
            .spawn((
                BevyFireworks,
                Mesh3d(h.clone()),
                MeshMaterial3d(m.clone()),
                Transform::default(),
                bevy::camera::visibility::NoFrustumCulling,
            ))
            .id();
        state.entity = Some((e, h, m));
        state.track = None;
    }
    let number = choice.as_deref().and_then(|e| e.track);
    let Some((e, h, m)) = state.entity.clone() else { return };
    if state.track != Some(number) {
        state.track = Some(number);
        let sprite = game.as_deref().and_then(|j| {
            crate::car_lights::load_record_sprites(
                j,
                number,
                &[RECORD],
                &mut images,
                &mut meshes,
            )
            .remove(&RECORD)
        });
        state.uv = sprite.as_ref().map_or([0.0, 0.0, 1.0, 1.0], |s| s.uv);
        if let Some(mut mat) = materials.get_mut(&m) {
            mat.base_color_texture = sprite.map(|s| s.image);
        }
    }
    let [u0, v0, u1, v1] = state.uv;
    let (dir, top) = (*cam.right(), *cam.up());
    let (mut pos, mut uv, mut color, mut idx) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    for (c, half, k) in quads {
        let b = pos.len() as u32;
        for (x, y, u, v) in [(-1.0, 1.0, u0, v0), (1.0, 1.0, u1, v0), (1.0, -1.0, u1, v1), (-1.0, -1.0, u0, v1)] {
            pos.push((c + dir * (x * half) + top * (y * half)).to_array());
            uv.push([u, v]);
            color.push(k);
        }
        idx.extend([b, b + 1, b + 2, b, b + 2, b + 3]);
    }
    let mut mesh = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default());
    mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, vec![[0.0, 0.0, 1.0]; pos.len()]);
    mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, pos);
    mesh.insert_attribute(Mesh::ATTRIBUTE_UV_0, uv);
    mesh.insert_attribute(Mesh::ATTRIBUTE_COLOR, color);
    mesh.insert_indices(Indices::U32(idx));
    if let Some(mut target) = meshes.get_mut(&h) {
        *target = mesh;
    }
    commands.entity(e).try_insert(Visibility::Inherited);
}

#[cfg(test)]
mod tests {
    use super::*;
    use lm24_engine::particles::Generator;

    fn fireworks() -> Fireworks {
        Fireworks {
            launchers: vec![[-131_302, 646, -120_951], [-260_830, -75, 105_790]],
            on: true,
            ..Default::default()
        }
    }

    #[test]
    fn rocket_0_goes_up_30_steps_and_bursts_in_24() {
        let mut f = fireworks();
        let mut rng = Generator::with_state(1234);
        f.particles[0] = Particle { kind: 0, age: 0, pos: [0; 3], vel: [0, 900, 0], color: [200; 3] };
        for _ in 0..30 {
            f.move_one(0, &mut rng);
        }
        // Σ (900 − 40k)·3 >> 1, k = 0..29.
        let y: i32 = (0..30).map(|k| ((900 - 40 * k) * 3) >> 1).sum();
        assert_eq!((f.particles[0].kind, f.particles[0].pos), (0, [0, y, 0]));
        f.move_one(0, &mut rng);
        let live: Vec<_> = f.particles.iter().filter(|p| p.kind != -1).collect();
        assert_eq!(live.len(), 24);
        assert!(live.iter().all(|p| p.kind == 2 && p.pos == [0, y, 0]));
        assert_eq!(f.sounds, vec![FireSound { id: 0x24, pos_u: [0, y, 0], ..f.sounds[0] }]);
        assert!((20_000..30_000).contains(&f.sounds[0].pitch));
    }

    #[test]
    fn only_throw_on_and_reserve_does_not_burst() {
        let mut f = fireworks();
        let mut rng = Generator::with_state(99);
        f.on = false;
        (0..300).for_each(|_| f.advance(&mut rng));
        assert!(f.sounds.is_empty() && f.particles.iter().all(|p| p.kind == -1));
        f.on = true;
        let mut kinds = std::collections::BTreeSet::new();
        for _ in 0..30 * 120 {
            f.advance(&mut rng);
            kinds.extend(f.particles.iter().map(|p| p.kind));
        }
        assert_eq!(kinds.into_iter().collect::<Vec<_>>(), vec![-1, 0, 2, 3, 4, 5, 6]);
        let thrown = f.sounds.iter().filter(|s| s.id == 0x25).count();
        println!("fireworks: {thrown} rockets in 120 s, {} sounds", f.sounds.len());
        assert!((150..330).contains(&thrown), "{thrown}");
        f.clear();
        assert!(f.particles.iter().all(|p| p.kind == -1));
    }

    #[test]
    fn install_launchers() {
        let root = lm24_core::game_dir::root();
        let data = lm24_core::game_dir::data_dir(&root);
        for (n, how_many) in [(2, 2), (3, 2), (4, 0), (5, 2), (6, 0), (7, 2), (9, 2), (12, 2)] {
            let name = format!("track{n:02}");
            let Ok(ls) = lm24_data::ls::LevelScript::open(data.join(&name).join(format!("{name}.ls"))) else {
                return;
            };
            let l = ls_launchers(&ls);
            assert_eq!(l.len(), how_many, "{name}");
            if n == 2 {
                assert_eq!(l[0], [-131_302, 646, -120_951]);
            }
        }
    }

    #[test]
    fn square_has_middle_side_3_pixels_any_distance() {
        let mut f = fireworks();
        let p = |z: i32| Particle { kind: 0, age: 0, pos: [0, 0, z], vel: [0; 3], color: [255, 0, 0] };
        f.particles[0] = p(-4096);
        f.particles[1] = p(-40_960);
        f.particles[2] = p(4096);
        f.particles[3] = p(-140_000);
        let q = square(&f, &Transform::default(), 0.01, &mut Generator::with_state(1));
        assert_eq!(q.len(), 2);
        assert!((q[0].1 - 0.03).abs() < 1e-6 && (q[1].1 - 0.3).abs() < 1e-5);
        assert_eq!(q[0].2, [1.0, 0.0, 0.0, 1.0]);
    }
}
