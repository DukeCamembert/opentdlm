//! `AppEffects`: the executor of `RaceFrame` (`start::FrameEffects`) over the real adapters
//! (`simulation_binding`, `frame_link`, `drawing_bevy`, `branch_binding`, `engine_screens`,
//! `sound`). It has no logic of its own: each method hands over to an adapter. What has no
//! destination in the app is counted in [`PendingDoors`] / [`AppOutput`].
//!
//! [`frame_system`] is the Bevy system that runs one frame of the original per fixed step.


use std::collections::BTreeMap;

use bevy::prelude::Vec3;

use crate::start::{unmount, FrameEffects, MountedState, Listener, Resources};
use crate::race::Race;
use crate::drawing_bevy::FrameDrawing;
use crate::engine_screens::{
    self as screens, address as door, ScreenEffects, ScreenState, MenuKey,
};
use crate::frame_link::FrameCamera;
use crate::branch_binding::{self as lr, BranchesInRace};
use crate::simulation_binding;
use crate::branches::{menu_step, replays_step, name_branch};
use crate::sound::Sound;

/// The `P::Function(address)` of `RaceFrame`.
pub mod function {
    pub const CLOCK: u32 = 0x4669e0;
    pub const RESTART: u32 = 0x4668a0;
    pub const SWAP_WEATHER: u32 = 0x48f5c0;
    pub const WEATHER_INTERPOLATES: u32 = 0x48f9c0;
    pub const POSITIONAL_SOUND: u32 = 0x429990;
    pub const DEBUG: u32 = 0x4026e0;
    pub const INTRO: u32 = 0x448df0;
    pub const VISUAL_STATE: u32 = 0x47a3f0;
    pub const INTRO1: u32 = 0x40ddc0;
    pub const INTRO1_END: u32 = 0x47a3c0;
    pub const INTRO2: u32 = 0x40e430;
    pub const FIXED_WORLD_CAMERA: u32 = 0x459550;
    pub const FIXED_PANEL_CAMERA: u32 = 0x40a780;
    pub const FIXED_NAME_CAMERA: u32 = 0x451fe0;
    pub const PREPARE: u32 = 0x42baa0;
    pub const PIT_MENU: u32 = 0x4842c0;
    pub const VIEWPORT: u32 = 0x44ffb0;
}

/// `SetViewport` (`0x44ffb0`) do `P::FixedCamera` e do `P::PlayerCamera{tipo2: false}`.
pub const VIEWPORT_FIXED_CAMERA: u32 = 0x4400_0000;
/// `SetViewport` do `P::PlayerCamera{tipo2: true}`.
pub const VIEWPORT_KIND_2: u32 = 0x4419_0000;
/// `DAT_004bd980` set by gate 3 when it opens the pit menu (`CarGateHit` `0x47cca0`).
pub const PIT_WINDOW_OPEN: i32 = 0x3c;
/// `DAT_004bd980` set by `CarSpinOut` at step `0x5a` (the car leaving the box, `0x42c34e`).
#[cfg(test)]
pub const PIT_WINDOW_EXIT: i32 = lm24_engine::pits::EXITING_WINDOW;

/// The visible counter (line of the debug HUD, `0x4026e0`) of the doors/pieces that `RaceFrame`
/// called and that have no destination.
#[derive(Debug, Default, Clone, PartialEq, Eq, bevy::prelude::Resource)]
pub struct PendingDoors {
    /// `P::Function(address)` without a door -> how many times.
    pub addresses: BTreeMap<u32, u32>,
    /// Pieces of the trait without a destination in the app (name -> how many times).
    pub pieces: BTreeMap<&'static str, u32>,
}

impl PendingDoors {
    pub fn log_address(&mut self, a: u32) {
        *self.addresses.entry(a).or_default() += 1;
    }
    pub fn log_piece(&mut self, name: &'static str) {
        *self.pieces.entry(name).or_default() += 1;
    }
    /// Only the addresses without a door (pieces without a destination do not count).
    pub fn door_total(&self) -> u32 {
        self.addresses.values().sum()
    }
    /// The line of the debug HUD; `None` if nothing is missing.
    pub fn line(&self) -> Option<String> {
        if self.addresses.is_empty() && self.pieces.is_empty() {
            return None;
        }
        let mut s = String::from("not implemented:");
        for (a, n) in &self.addresses {
            s += &format!(" {a:#x}x{n}");
        }
        for (p, n) in &self.pieces {
            s += &format!(" {p}x{n}");
        }
        Some(s)
    }
}

/// The input of the menu for the doors of the engine screens (`0x4521d0`, `0x40c200`), written by
/// the caller.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct MenuInput {
    pub key: Option<MenuKey>,
    pub confirmed: bool,
    /// `DAT_006eac30` (argument of `0x40c200`).
    pub index_6eac30: u32,
    /// Decrement of `DAT_004bd980` per frame in `0x40b7f0`.
    pub transition_step: i32,
}

/// What a frame asked for and only the caller can do, or that has no destination in the engine.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct AppOutput {
    pub exit_to_frontend: bool,
    pub teardown: bool,
    pub pause_sound: Option<bool>,
    pub pause_commentary: Option<bool>,
    pub stopped_commentary: bool,
    pub commentary: Vec<u8>,
    /// `P::FogColor`: raw channels (the tint reaches the track through `track_light`).
    pub fog_color: Option<[i32; 3]>,
    /// `P::ShowEngineScreen(kind)`.
    pub engine_screen: Option<u8>,
    /// `FUN_0047b430`/`FUN_0047a520` ran in this frame (the end of the replay).
    pub replay_end: bool,
    /// `FUN_004668a0` ran in this frame.
    pub restarted: bool,
    /// `SetViewport(param, trunc(c9fac), trunc(c9fa8))`, in order.
    pub viewport: Vec<(u32, i32, i32)>,
    /// The lines of the debug overlay (`0x4026e0`) + that of the doors not implemented.
    pub debug: Vec<String>,
    pub frame_count: u32,
    pub played_sound: bool,
    pub applied_volume: bool,
    /// The name screen opens at the exit / at the arrival (`0x42d950`, see
    /// `request_name_in_output`), not per lap.
    pub open_name: bool,
    /// The requests to the music in this frame (`P::Music`), in order.
    pub music: Vec<crate::music::MusicRequest>,
}

/// The effects of `RaceFrame` over the real adapters.
pub struct AppEffects<'a> {
    pub race: &'a mut Race,
    /// The drawing (`drawing_bevy`) and the frame (`frame_link`, in `drawing.frame_link`).
    pub drawing: &'a mut FrameDrawing,
    pub branches: &'a mut BranchesInRace,
    /// `None` = no sound (silent game / test).
    pub sound: Option<&'a mut Sound>,
    pub screen: &'a mut ScreenState,
    pub doors: &'a mut PendingDoors,
    /// Real time of the frame, for the sound.
    pub dt: f32,
    /// The key that skips the opening (`[0x6ee0c1]`).
    pub skip_opening: bool,
    /// How many of the next `SimulateCars` are the blind steps of the resume (with the `DEC
    /// 4bc828`).
    pub blind_steps: i32,
    /// `(DAT_006c9fac, DAT_006c9fa8)`: the size of the screen.
    pub canvas: [f32; 2],
    pub menu: MenuInput,
    pub output: AppOutput,
    /// The state of the setup (`6ee0d1`, `6eac30`, `6eaddc`) that `RaceTeardown` reads/writes.
    pub mounted: MountedState,
    /// The listener position asked for by `P::Listener` (in world units).
    world_listener: Option<[f32; 3]>,
    /// `0x706255` of this frame (the `FrameState::pause` after the list was decided).
    pub frame_pause: bool,
    /// The `+0x26e4` of the camera car (`DAT_004bc634`) in this frame
    /// (`FrameState::kind_current_camera`).
    pub camera_kind_26e4: u8,
    /// `DAT_004bd998 != 0` of this frame (the [`FrameState::abandoned`]).
    pub abandoned: bool,
    /// The camera that the window shows when it is not [`FrameDrawing::camera`] (that of the end,
    /// `FUN_00401c20`).
    pub window_camera: Option<crate::branches::Camera2>,
    /// The `0x6ee074` of the view; `None` = that of the chase (512 on the reference screen).
    pub view_focal: Option<f32>,
    /// Width/height of the window.
    pub ratio: f32,
}

/// `FUN_004129f0`: the centre of the rain (`x`, `z` in `u`) with the camera car.
fn rain_4129f0_center(
    p: &lm24_engine::track::NodeTrack,
    tunnels: &[[i32; 2]],
    car: &lm24_data::car_sim::CarState,
    axes: &[i16; 9],
    eye: [i32; 2],
) -> Option<[i32; 2]> {
    let pos = car.pos.map(|v| v >> 6);
    if crate::car_light::region_bits(&p.regions, pos) & 0x4000 == 0 {
        return Some(eye);
    }
    let n = p.centers_u.len() as i32;
    let &[lo, hi] = tunnels.iter().find(|t| t[0] <= car.node && car.node <= t[1] && t[1] < n)?;
    let camera = crate::chase_camera::angle_4532b0(
        i32::from(axes[2]),
        -i32::from(axes[8]),
    );
    let behind = (car.node - 2).rem_euclid(n) as usize;
    let front = (car.node + 2).rem_euclid(n) as usize;
    let (node, center) = (&p.nodes[front], p.centers_u[front]);
    let mut headings = [front, behind].map(|i| p.headings_4e[i]);
    if node.pit_lane != 0 {
        // Close to the pit lane: whether the middle of the 2nd pair of edges (`+0x12`/`+0x1e`) is
        // nearer to the car than that of the 1st.
        let d: [i32; 3] = std::array::from_fn(|k| center[k] - pos[k]);
        let middle = |k: usize| {
            node.odd_edges.iter().map(|b| ((b[k] - node.center[k] + 32) >> 6) >> 1).sum::<i32>()
        };
        let sum = |f: &dyn Fn(usize) -> i32| (0..3).map(|k| f(k).abs()).sum::<i32>();
        if sum(&|k| d[k] + middle(k)) < sum(&|k| d[k]) {
            headings = [front, behind].map(|i| p.nodes[i].angles[1]);
        }
    }
    let to_hi = headings.iter().any(|&r| {
        let v = (camera - i32::from(r)) & 0xfff;
        v < 0x401 || v > 0xbff
    });
    let mouth = p.centers_u[if to_hi { hi } else { lo } as usize];
    Some([mouth[0], mouth[2]])
}

impl<'a> AppEffects<'a> {
    /// The screen of the visibility test: the reference height (480) and the width that the window
    /// shows.
    fn view_screen(&self) -> crate::object_visibility::DrawingScreen {
        let (h, focal, ratio) = if self.screen.transition_4bc80c {
            let r = self.screen.viewport_transition.map(|v| v as f32);
            let p5 = f32::from_bits(self.screen.transition_color);
            // 1, except in a window narrower than 4:3 (the reference is squeezed to the width).
            let stretch = self.ratio / (self.canvas[0] / self.canvas[1]);
            (r[3], crate::window_focal(r[2], p5, self.canvas[0]), r[2] / r[3].max(1.0) * stretch)
        } else {
            // In the demonstration the focal length is that of the camera of this frame.
            let focal = match self.demo_camera() {
                Some(d) => d.focal,
                None => self.branches.opening_focal().or(self.view_focal),
            };
            (480.0, focal.unwrap_or(512.0), self.ratio)
        };
        let mut screen =
            crate::object_visibility::DrawingScreen::from_viewport([0.0, 0.0, h * ratio, h], focal);
        // The `0x6c9f80` follows the grid range (the default gives `FAR`; *Max Draw Distance*, the
        // whole map).
        screen.far = crate::object_visibility::far_for_lod(self.drawing.link.data_track.grid.lod);
        screen
    }

    /// The output of `DemoCamera` when it owns the view.
    fn demo_camera(&self) -> Option<crate::demo_camera::DemoCameraOutput> {
        (self.race.demo_camera_active() && !self.branches.running_intro())
            .then_some(self.drawing.demo_output)
            .flatten()
    }

    /// The camera that the window shows, in `u`.
    fn view_camera(&self) -> crate::frame::Camera {
        let mut cam = self.drawing.camera.map(|c| c.camera).unwrap_or_default();
        cam.pos = cam.pos.map(|v| v >> 6);
        if let Some(c) = self.window_camera {
            cam.pos = c.pos;
            cam.axes = c.axes;
        }
        cam
    }

    /// Regions 14 and 15 (where it does not rain) and the centre of the rain (`0x70626c/74`).
    fn prepare_rain(&mut self, cam: &crate::frame::Camera) {
        let c = &*self.race;
        let Some(p) = c.path.node_track.as_ref() else {
            return;
        };
        if self.drawing.covered.is_empty() {
            self.drawing.covered = [14, 15]
                .iter()
                .filter_map(|&i| p.regions.get(i))
                .flatten()
                .map(|q| [q.xmin, q.xmax, q.zmin, q.zmax])
                .collect();
        }
        let eye = [cam.pos[0] >> 6, cam.pos[2] >> 6];
        let demo = &self.drawing.demo;
        let vehicle = if self.branches.running_intro() {
            None
        } else if c.demo_camera_active() {
            (demo.mode_4ad85c != crate::demo_camera::DemoMode::Track)
                .then(|| c.table_car(demo.car_4bc634))
                .flatten()
        } else {
            Some(0)
        };
        let car = match vehicle {
            Some(0) => Some(&c.player.car),
            Some(k) => c.ai.get(k - 1).map(|a| &a.car),
            None => None,
        };
        let new = match car {
            Some(car) => rain_4129f0_center(p, &c.ls_tunnels, car, &cam.axes, eye),
            None => Some(eye),
        };
        // `None`: under a tile without `TUNNEL` the original does not write and the previous one
        // stays.
        if new.is_some() {
            self.drawing.rain_center = new;
        }
    }

    /// The opponents (`slot` = `k + 1`) in the visible list `0x6fd44c` of this frame, in the order
    /// of the table.
    /// The mask `0x6fd424` of the camera (`RaceRender` `0x458630..0x4586ad`: `DAT_004a7900[i]` =
    /// `1 << i` of the regions whose boxes contain the eye).
    fn camera_mask(&self, cam: &crate::frame::Camera) -> u32 {
        let pn = self.race.path.node_track.as_ref();
        pn.map_or(0, |p| {
            p.regions.iter().take(32).enumerate().fold(0u32, |m, (i, cs)| {
                let inside = cs.iter().any(|c| {
                    c.xmin <= cam.pos[0] && cam.pos[0] <= c.xmax && c.zmin <= cam.pos[2] && cam.pos[2] <= c.zmax
                });
                if inside { m | 1 << i } else { m }
            })
        })
    }

    /// The LOD of each car in this frame (the `model+0xe0` of `PrepareObjectModel`, `0x45d620`):
    /// only the cars that enter the visible list recompute it (`0x45d9eb`), with the 16 u guard and
    /// the Car Detail thresholds ([`crate::object_visibility::lod_level`]); the others keep what
    /// they had. With Max (improvement) they all stay at 0.
    fn update_lod(&mut self) {
        let n = 1 + self.race.ai.len();
        self.drawing.camera_car = self.camera_car();
        let list = self.visible_list();
        self.drawing.visible_list = (!self.drawing.view_without_cut).then(|| list.clone());
        let Some(thresholds) = self.drawing.lod_thresholds else {
            self.drawing.set_lod_levels(vec![0; n]);
            return;
        };
        let cam = self.view_camera();
        let mut levels = self.drawing.lod_levels.clone();
        levels.resize(n, 0);
        for i in list {
            let car = if i == 0 { &self.race.player.car } else { &self.race.ai[i - 1].car };
            levels[i] = crate::object_visibility::lod_level(&cam, car.pos, thresholds, levels[i]);
        }
        self.drawing.set_lod_levels(levels);
    }

    /// The visible list `0x6fd44c` of this frame (`0` = the player, `k` = opponent `k − 1`). The
    /// pre-pass of `RaceRender` (`0x458916..0x458a17`) walks the groups of `0x6fb78c` (one per loaded
    /// model) and their children; `PrepareObjectModel` appends each object that passes (`0x45df4d`).
    /// Only the track group (nothing enters) and one group per car (`FUN_00453a10`, in the order of
    /// `DAT_006eac38`, the same as the table `DAT_004bd410`), where only the `BODY` is a child. So the
    /// list is the cars in table order that pass `FUN_004135f0` ([`FrameDrawing::this_hidden`]) and
    /// the screen test ([`crate::object_visibility::car_in_list`], which asks `0x6fd54c < 32`).
    fn visible_list(&self) -> Vec<usize> {
        let cam = self.view_camera();
        let screen = self.view_screen();
        let box_j = self.race.mesh_box.unwrap_or_default();
        let pn = self.race.path.node_track.as_ref();
        let mask = self.camera_mask(&cam);
        let mut list = Vec::new();
        for t in 0..self.race.n_in_table() {
            let Some(i) = self.race.table_car(t) else {
                continue;
            };
            if self.drawing.this_hidden(i) {
                continue;
            }
            let (car, box_) = if i == 0 {
                (&self.race.player.car, box_j)
            } else {
                let Some(c) = self.race.ai.get(i - 1) else {
                    continue;
                };
                (&c.car, c.pieces.as_ref().map_or(box_j, |p| p.mesh_box))
            };
            if crate::object_visibility::car_in_list(
                &cam,
                car.pos,
                &car.orient,
                box_,
                &screen,
                list.len(),
                pn.and_then(|p| p.cell_regions.from_object(car.pos[0] >> 6, car.pos[2] >> 6)),
                mask,
            ) {
                list.push(i);
            }
        }
        list
    }

    /// The camera car (`DAT_004bc634`): without a player or in the replay, the one the demo camera
    /// follows; otherwise the player (`0`). `RaceFrame` copies its object to `0x6fd778` before each
    /// `RaceRender` (`0x451472`, `0x451a78`).
    fn camera_car(&self) -> usize {
        let c = &*self.race;
        if c.demo_camera_active() {
            c.table_car(self.drawing.demo.car_4bc634).unwrap_or(0)
        } else {
            0
        }
    }

    /// The opponents of [`Self::visible_list`].
    fn visible_opponents(&self) -> Vec<usize> {
        self.visible_list().into_iter().filter(|&i| i != 0).collect()
    }

    pub fn new(
        race: &'a mut Race,
        drawing: &'a mut FrameDrawing,
        branches: &'a mut BranchesInRace,
        sound: Option<&'a mut Sound>,
        screen: &'a mut ScreenState,
        doors: &'a mut PendingDoors,
        dt: f32,
    ) -> Self {
        Self {
            race,
            drawing,
            branches,
            sound,
            screen,
            doors,
            dt,
            skip_opening: false,
            blind_steps: 0,
            canvas: [640.0, 480.0],
            menu: MenuInput::default(),
            output: AppOutput::default(),
            mounted: MountedState {
                loaded: true,
                track_number: 0,
                dirty_sky: false,
            },
            world_listener: None,
            frame_pause: false,
            camera_kind_26e4: 0,
            abandoned: false,
            window_camera: None,
            view_focal: None,
            ratio: 640.0 / 480.0,
        }
    }

    /// `FUN_0042d950`: opens the name screen if the best time enters the top 6.
    fn name_transition(&mut self) {
        let best = lr::player_best(self.branches, self.race);
        if lr::request_name_in_output(self.branches, best) {
            self.output.open_name = true;
        }
    }

    /// Records a `P::Function` without a door.
    pub fn unimplemented_door(&mut self, address: u32) {
        self.doors.log_address(address);
    }

    fn without_destination(&mut self, piece: &'static str) {
        self.doors.log_piece(piece);
    }

    /// The session side of gate 3 with Pits On (`CarGateHit` `0x47cb93..0x47ccb3`), for the player:
    /// the sound of the gate, the opening of the pit menu and the camera cut.
    fn pit_gate(&mut self) {
        let c = &mut *self.race;
        let mut sounds = Vec::new();
        for i in 0..c.n_in_table() {
            match c.table_car(i) {
                Some(0) => {
                    if std::mem::take(&mut c.player.laps.pit_gate_sound) {
                        sounds.push(crate::race::car_668(
                            c.player.car.pos,
                            c.player.car.orient,
                            c.car_664.unwrap_or(0),
                        ));
                    }
                }
                Some(k) => {
                    if let Some(a) = c.ai.get_mut(k - 1) {
                        if std::mem::take(&mut a.laps.pit_gate_sound) {
                            sounds.push(a.p668);
                        }
                    }
                }
                None => {}
            }
        }
        if let Some(sound) = self.sound.as_deref_mut() {
            for pos in sounds {
                sound.pit_gate(pos);
            }
        }
        if !std::mem::take(&mut c.player.laps.requested_stop) || self.branches.pit_open_menu {
            return;
        }
        if c.session.dat_6ea98c != 0 {
            use lm24_engine::particles::Random;
            let n = self.drawing.frame_link.rng.rand_module(10);
            c.player.car_gate_hit_lines.push(if n < 6 { 0x9d } else { 0x9f });
        }
        self.screen.window_4bd980 = PIT_WINDOW_OPEN;
        self.screen.transition_4bc80c = true;
        self.branches.open_pit();
        // `0x47ccad`: the camera cut (`0x6fd414 = 1`).
        self.drawing.frame_link.cut_6fd414 = true;
        println!(
            "pit: gate 3 -> the menu opens (0x4bc80c = 1, 0x4bd980 = 0x{:x})",
            PIT_WINDOW_OPEN
        );
    }

    /// What the `CarSpinOut` of the player asked for in this step ([`crate::race::StopRequests`]):
    /// headlights, sound and camera cut.
    fn player_stop(&mut self) {
        let p = std::mem::take(&mut self.race.stop_requests);
        if p.headlights_40d420 {
            if let Some(f) = self.branches.replay_effects.headlights.as_mut() {
                f.player_step();
            }
        }
        if p.cut_6fd414 {
            self.drawing.frame_link.cut_6fd414 = true;
        }
        if let Some(j) = p.window_4bd980 {
            self.screen.window_4bd980 = j;
            println!("box: step 0x5a -> 0x6fd414 = 1, 0x4bd980 = {j}");
        }
    }

    fn viewport(&mut self, param: u32) {
        // `0x44ffb0(.., param, trunc(c9fac), trunc(c9fa8))`: only recorded, because in the app the
        // view and the projection belong to the Bevy camera.
        self.output
            .viewport
            .push((param, self.canvas[0] as i32, self.canvas[1] as i32));
    }

    /// The camera of the frame: computes it and keeps it in `drawing.camera`.
    fn compute_camera(&mut self) -> FrameCamera {
        // With the opening running, `RaceFrame` (`0x451462`) does not run the camera step
        // (`(*DAT_004bc640)()`).
        let from_opening = self.branches.opening_camera();
        let external = from_opening.or_else(|| {
            self.race.demo_camera_active()
                .then_some(self.drawing.demo_output).flatten().map(|d| d.camera)
        });
        if let Some(cam) = external {
            let pos = cam.pos.map(|v| v.wrapping_shl(6));
            let e = cam.axes;
            let c = FrameCamera {
                camera: crate::frame::Camera {
                    pos,
                    axes: e,
                    published: pos,
                    pull_index: None,
                    distance: None,
                },
                world: crate::simulation::pos_world_position(pos),
                raised: false,
                direction: Some([-f32::from(e[6]), -f32::from(e[7]), -f32::from(e[8])]),
                top: None,
            };
            self.drawing.camera = Some(c);
            return c;
        }
        let c = self.drawing.frame_link.camera_step(&*self.race);
        self.drawing.camera = Some(c);
        c
    }

    fn restart(&mut self) {
        self.output.restarted = true;
        self.drawing.frame_link.restart_step(self.race);
        // `FUN_004668a0`: `0x6fd860 = 0`; `FUN_00420b70` sets the `+0x44` of every object to `−1`.
        self.drawing.frame = self.drawing.frame_link.restart.drawing_frames;
        self.drawing.link.reset_stamps();
        // `FUN_0040ce60` (`4ad850/4ad84c = 0`) e o `FUN_00423450` (`4a8098 = 0`).
        self.drawing.demo.from_session();
        // `FUN_004235d0` (inside `FUN_00420940`): the opening of the mode runs again.
        self.branches.restart_opening();
    }

    /// Runs a door of the engine screens on a copy of the state (and gives it back).
    fn screen_door<R>(
        &mut self,
        f: impl FnOnce(&mut ScreenState, &mut FxScreen<'_, 'a>) -> R,
    ) -> R {
        let mut e = *self.screen;
        let r = f(&mut e, &mut FxScreen(self));
        *self.screen = e;
        r
    }
}

/// `ScreenEffects` over the app: what has a destination is handed over; the rest is counted.
struct FxScreen<'x, 'a>(&'x mut AppEffects<'a>);

impl ScreenEffects for FxScreen<'_, '_> {
    fn zbuffer_mode(&mut self, _mode: u32) {
        self.0.without_destination("zbuffer_modo");
    }
    fn menus_hud(&mut self, _p1: i32, p2: i32) {
        // The list of cars (the displacement `DAT_004a94f0` is game state).
        let cy = screens::floor(screens::floor(self.0.canvas[1]) as f32 * 0.5);
        let c = &mut *self.0.race;
        let n = (c.ai.len() + 1) as i32;
        let player = c.player_index_in_table;
        let mut list = screens::screen_1_5_list(
            &mut c.list_4a94f0_displacement,
            p2,
            n,
            cy,
            &c.arrival.frozen_table_4bda5c,
            player,
        );
        // The `car+0x5b4` of each line (the record of the name, `FUN_00489240`).
        for l in &mut list.lines {
            l.nn_5b4 = c.table_number_5b4(l.car);
        }
        // The drawing is `screen_1_5`, read by the HUD.
        c.screen_1_5_list = Some(list);
    }
    fn pause_sound(&mut self, pause: bool) {
        FrameEffects::pause_sound(self.0, pause);
    }
    fn pause_commentary(&mut self, pause: bool) {
        FrameEffects::pause_commentary(self.0, pause);
    }
    fn race_restart(&mut self) {
        self.0.restart(); // 0x4668a0 -> `frame_link::restart_step`
    }
    fn transition_per_class(&mut self) {
        self.0.name_transition();
    }
    fn list_panel(&mut self, _mod_index_10: u32) {
        // Drawn by the HUD (`screen_9_11`).
    }
    fn list_parts(&mut self) {
        // Drawn by the HUD (`screen_9_11`).
    }
    fn lap_statistics(&mut self) {
        // Drawn by the HUD (`pit_panel`).
    }
    fn canvas(&self) -> [f32; 2] {
        self.0.canvas
    }
    fn arrival_order(&mut self) {
        self.0.race.write_arrival_order();
    }
}

/// `RaceTeardown` (`0x4509f0`) over the app. Only the sound pause has its own destination; the
/// resources leave with the race.
struct AppResources<'x, 'a>(&'x mut AppEffects<'a>);

impl Resources for AppResources<'_, '_> {
    fn destroy_polygons(&mut self) {
        self.0.without_destination("teardown.polygons"); // FUN_00453620
    }
    fn destroy_fisica(&mut self) {
        self.0.without_destination("teardown.physics"); // FUN_0047a380
    }
    fn close_renderer(&mut self) {
        self.0.without_destination("teardown.renderer"); // FUN_00448e10
    }
    fn close_input(&mut self) {
        self.0.without_destination("teardown.input"); // FUN_004635a0
    }
    fn unload_sound(&mut self) {
        self.0.without_destination("teardown.sound"); // FUN_0042a1c0
    }
    fn close_capture_avi(&mut self) {
        self.0.without_destination("teardown.avi"); // FUN_0042a980
    }
    fn has_weather(&self, _qual: u8) -> bool {
        false
    }
    fn free_weather(&mut self, _qual: u8) {}
    fn write_memory(&mut self) {
        self.0.without_destination("teardown.write_memory"); // FUN_0042da90
    }
    fn sound_pause(&mut self, pause: bool) {
        FrameEffects::pause_sound(self.0, pause);
    }
}

impl FrameEffects for AppEffects<'_> {
    fn input(&mut self) {
        // `(*g_dwKeyCheckAll)()`: the input already comes in `FrameInput`.
        self.without_destination("input(KeyCheckAll)");
    }
    fn net(&mut self) {
        // `GameNetLoop(0,0)`: the app has no network.
        self.without_destination("net(GameNetLoop)");
    }
    fn frame_count(&mut self) {
        self.output.frame_count += 1; // `count` e do `FrameState`
        // `INC [0x4bcf64]` (`0x450ec9`): the request only comes with kind 5 and without the
        // formation lap (`6c15c4`), stopped (`706254`) and pause (`706255`) (`0x450ea9..0x450ec7`).
        // It is the only place where the 24 Hours clock moves.
        self.drawing.frame_link.frames += 1;
    }

    fn call_function(&mut self, address: u32) {
        use function as f;
        match address {
            f::CLOCK => {
                let n = self.drawing.frame_link.frames;
                // The `0x6fd860` that the colour recomputation stores in `0x6fe17c`.
                self.drawing.frame_link.input.frame = self.drawing.frame as i32;
                let r = self.drawing.frame_link.clock_step(n, true);
                // `0x4bcf64` already moved in this frame's `FrameCount` (with the gates of
                // `0x450eae`); here it is only read. Before, it moved here ignoring the pause.
                // `CarGateHit` reads `0x4bcf64` at gate 3 (the end by time, `0x47cbfb`).
                self.race.player.laps.cfg.race_time_elapsed = self.drawing.frame_link.frames;
                // `DAT_007062e0`: `FUN_0042b2d0` (the tyre) reads the hour of this frame.
                self.race.player.dat_7062e0 = r.hour;
                // `0x6fe21c` and `0x6fd854`: the fireworks only at night and with a clear sky.
                self.race.smoke.fireworks.on =
                    r.is_night && crate::fireworks::clean_sky(&self.drawing.frame_link);
                self.drawing.clock = Some(r);
                // The light `0x6fd79c` and the weather change with the clock: the headlights read
                // them from here.
                let e = lr::frame_inputs(&self.drawing.frame_link);
                let h = self.race.headlight_hysteresis();
                self.branches.update_headlights(e, &h);
            }
            f::RESTART => self.restart(),
            // The original separates the change (`0x48f5c0`) from the interpolation (`0x48f9c0`);
            // the adapter does both.
            f::SWAP_WEATHER => self.without_destination("weather_change(0x48f5c0)"),
            f::WEATHER_INTERPOLATES => {
                let hour = self.drawing.clock.as_ref().map_or(0, |r| r.hour);
                self.drawing.frame_link.weather_step(hour);
                // The lines of the change (`0x48f5c0`: 0xba..0xbe).
                let speech_lines = std::mem::take(&mut self.drawing.frame_link.record.with_play);
                self.race.smoke.with_play_requests.extend(speech_lines.into_iter().map(u32::from));
            }
            f::POSITIONAL_SOUND => {
                // `FUN_00429990`: the track emitters against the listener `0x4b070c` (in `u`).
                // The byte `0x4b0708` zeroes the *doppler* delta: `RaceFrame` copies the camera cut
                // (`0x6fd414`) into it when setting the listener (`0x45167d`, `0x4516d2`,
                // `0x45171e`), and nothing changes it before `CALL 0x429990` (`0x451a3d`).
                let cut_4b0708 = self.drawing.frame_link.cut_6fd414;
                let o = crate::frame_link::listener_in_u(self.world_listener.unwrap_or([0.0; 3]));
                self.drawing.frame_link.sound_step(o, cut_4b0708);
                let mut requests = EmitterRequests::default();
                crate::frame::update_samples(
                    &mut self.race.emitters_4b0774,
                    o,
                    cut_4b0708,
                    &mut requests,
                );
                if let Some(sound) = self.sound.as_deref_mut() {
                    for (i, id, volume, pos, delta) in requests.0 {
                        sound.play_emitter(i, id, volume, pos, delta);
                    }
                }
            }
            f::DEBUG => {
                let r = self.drawing.clock.clone().unwrap_or_default();
                let cam = self.drawing.camera;
                let mut lines = self
                    .drawing
                    .frame_link
                    .debug_step(&r, cam.as_ref(), 320);
                if let Some(l) = self.doors.line() {
                    lines.push(l);
                }
                self.output.debug = lines;
            }
            f::INTRO => self.drawing.frame_link.step_of_present(),
            f::VISUAL_STATE => {
                // `FUN_0047a3f0` `0x47a432`: `+0x550` to 0 in the cars that are not far.
                self.race.zero_lod_550();
                let r = &mut *self.branches;
                let intro = r.running_intro();
                lr::frame_visual_state(&*self.race, intro, &mut r.visual, &mut r.published);
                // The headlights of the session (`+0x1c3`/`+0x100`) go into the visual state, and
                // the drawing receives them with the smoke of each car.
                if !intro {
                    let pressed = self.race.player.input.loaded_action(7);
                    let in_pause = self.frame_pause || self.race.pause;
                    if let Some(f) = r.replay_effects.headlights.as_mut() {
                        if in_pause {
                            f.lights_before = pressed;
                        } else {
                            f.lights_key(pressed);
                        }
                    }
                }
                if let Some(f) = r.replay_effects.headlights.as_ref() {
                    lr::apply_headlights(&mut r.visual, &f.cars);
                }
                let factor = self.drawing.clock.as_ref().map_or(1.0, |x| x.factor);
                // The particle step reads the LOD of this frame: in the original `FUN_004062d0`
                // runs after `PrepareObjectModel`.
                self.update_lod();
                let r = &mut *self.branches;
                self.drawing
                    .turn_on_cars(&r.visual, &self.race.smoke, factor);
                // `FUN_0047a3f0` -> `FUN_00482ed0`: the tyre marks ("Skid Marks" option on).
                let c = &mut *self.race;
                // Every car of the table `DAT_004bd410` (`FUN_00482ed0`): the player and the
                // opponents.
                let e = crate::tire_marks::race_inputs(c);
                // The `DAT_004bc828` of this frame: it already went up in the simulation step.
                let c828 = c.collision_step;
                c.marks.generate_cars(&e, c828);
                // `FUN_0047a3f0` → `FUN_00482150`, right after: the rain trail of each wheel.
                let camera = self.camera_car();
                let c = &mut *self.race;
                let e = crate::rain_trail::race_inputs(c, camera);
                let regions = c.path.node_track.as_ref().map_or(&[][..], |p| p.regions.as_slice());
                let trail = &mut c.rain_trail;
                let written = crate::rain_trail::with_program_wheels(|wheels| {
                    trail.generate(&e, c828, wheels, |pos_u| {
                        crate::car_light::region_bits(regions, pos_u)
                    })
                });
                // `FUN_00482150` also writes `car+0x21c4` of the cars that enter.
                for (i, outside) in written {
                    match c.table_car(i) {
                        Some(0) => c.player.car_21c4 = outside,
                        Some(n) => {
                            if let Some(a) = c.ai.get_mut(n - 1) {
                                a.c_21c4 = outside;
                            }
                        }
                        None => {}
                    }
                }
                // `0x47a50a`: o `FUN_0047dc70`.
                self.request_car_sound();
            }
            f::INTRO1 if self.branches.opening == 1 => {
                // The blind steps and the `AiDrive` of the opening draw from the generators of the
                // frame.
                self.lend_generators();
                lr::opening_step(self.branches, self.race, self.skip_opening);
                self.return_generators();
            }
            f::INTRO2 if self.branches.opening == 2 => {
                // The return of the orbit goes to the chase camera (`FUN_0040f360`).
                let k = self.drawing.frame_link.chase_camera(&*self.race).camera;
                // The `+0xd4` of the body (minimum z of the object), which makes the orbit end at
                // `0x4bc638 − d4` = the chase distance. Without the box, derived from the `View`.
                self.branches.model_d4 = match self.race.shadow_box {
                    Some(b) => i32::from(b[4]),
                    None => {
                        crate::frame_link::CHASE_RADIUS_4BC638
                            - (self.drawing.frame_link.cfg.distance_e * 4096.0).round() as i32
                    }
                };
                self.branches.chase_camera = Some(crate::branches::Camera2 {
                    pos: k.pos.map(|v| v >> 6),
                    axes: k.axes,
                    published: k.published,
                });
                lr::opening_step(self.branches, self.race, self.skip_opening);
            }
            // no active opening of that mode: nothing to run
            f::INTRO1 | f::INTRO2 => {}
            // The end of opening 1 is inside `opening_step`.
            f::INTRO1_END => self.without_destination("intro1_end(0x47a3c0)"),
            f::PREPARE => self.prepare_frame(),
            f::PIT_MENU => {
                // `RaceFrame` only calls `0x4842c0` with `DAT_004bc80c != 0` (`FrameState::demo`).
                let r = &mut *self.branches;
                if r.pit_open_menu {
                    let keys = r.pit_keys;
                    // `0x40855c`: "GAME SAVED OK" goes down by 1 per frame.
                    r.pit.notice_6c15c8 = (r.pit.notice_6c15c8 - 1).max(0);
                    // There is a single `+0x2090`: the menu reads the live fuel of the player, and
                    // the confirmed FUEL goes back to it.
                    r.pit_car.fuel = self.race.player.c2090;
                    // The same for the steering (`+0x25b8`) and the downforce (`+0x1ed8` and the
                    // fields of the `.car` it comes from).
                    r.pit_car.direction = self.race.player.car_25b8();
                    if let Some(k) = self.race.player.car_fields {
                        r.pit_car.downforce = k[6];
                        r.pit_car.v1edc = k[7];
                        r.pit_car.v1ee0 = k[13];
                        (r.pit_car.v1ee4, r.pit_car.v1ee8) = (-k[3], -k[3]);
                    }
                    // The tyres (`+0x2180`, `+0x2704`) and the damage (`+0x1ed0`).
                    let kind = self.race.player.tire_kind();
                    (r.pit_car.tires, r.pit_car.cursor_tires) = (kind, kind);
                    r.pit_car.damage = self.race.player.car.tyre_wear;
                    let before = (r.pit_car.direction, r.pit_car.downforce);
                    menu_step(
                        &mut r.pit,
                        &keys,
                        &mut r.pit_car,
                        &mut r.pit_effects,
                        r.session_kind,
                        // The REPAIR page only with `DAT_006eae10 == 1`.
                        self.race.player.race_options.pro,
                    );
                    self.race.player.c2090 = r.pit_car.fuel;
                    // Improvement (24 Hours autosave): the first time in each stop that *SAVE GAME*
                    // can be chosen, the race saves itself.
                    let auto = !r.autosaved_this_stop
                        && crate::branches::page_5_visible(&r.pit_car, r.session_kind);
                    if auto {
                        r.autosaved_this_stop = true;
                    }
                    // *SAVE GAME* (`FUN_0042cbb0`).
                    if std::mem::take(&mut r.pit_effects.save) != 0 || auto {
                        if let Some(p) = r.race_event.as_ref() {
                            let d = crate::recorded_race::serialize(
                                &p.header,
                                self.race,
                                &mut self.drawing.frame_link,
                                self.screen,
                            );
                            match crate::recorded_race::save_in(&p.path, &d) {
                                Ok(()) => {
                                    r.pit.notice_6c15c8 = crate::recorded_race::SAVED_NOTICE;
                                    println!("24 Hours: race saved in {}", p.path.display());
                                }
                                Err(e) => println!("24 Hours: race NOT saved: {e}"),
                            }
                        }
                    }
                    for n in r.pit_effects.wheels.drain(..) {
                        self.race.stop_tires(n);
                    }
                    for f in r.pit_effects.repair.drain(..) {
                        self.race.stop_repair(f);
                    }
                    if r.pit_car.direction != before.0 {
                        self.race.player.menu_car_25b8 = Some(r.pit_car.direction);
                    }
                    if r.pit_car.downforce != before.1 {
                        self.race.player.set_downforce(r.pit_car.downforce);
                    }
                    // The `0x4bd980 = -10` of the exit comes from `CarSpinOut` step `0x5a`
                    // (`0x42c34e`): [`Self::player_stop`].
                }
            }
            f::FIXED_NAME_CAMERA => {
                if let Some(n) = self.branches.name.as_mut() {
                    name_branch(&mut n.state, &n.screen, &mut n.fx);
                }
            }
            f::FIXED_WORLD_CAMERA | f::FIXED_PANEL_CAMERA => self.unimplemented_door(address),
            f::VIEWPORT => self.viewport(VIEWPORT_FIXED_CAMERA),
            // The five doors of the engine screens.
            door::SCREEN_DRAWING_1_5 => {
                self.screen_door(|e, fx| screens::draw_screen_1_5(e, fx));
            }
            door::SCREEN_INPUT_1_5 => {
                let m = self.menu;
                self.screen_door(|e, fx| screens::screen_input_1_5(e, m.key, m.confirmed, fx));
            }
            door::LIST_9_10_11 => {
                let i = self.menu.index_6eac30;
                self.screen_door(|e, fx| screens::draw_list(e, i, fx));
            }
            door::RACE_END => {
                // Back to the finished race, where the time of the record and the results come
                // from.
                self.output.replay_end = true;
                if self.branches.replay.finish(self.race) {
                    println!("replay: finished");
                }
                self.screen_door(|e, fx| screens::race_end(e, fx));
            }
            0x42d950 => self.name_transition(),
            // `FUN_0040e920`: only once per session (`DAT_004a9694`).
            0x40e920 => {
                if self.screen.a9694 == 0 {
                    self.screen.a9694 = 1;
                    self.race.fix_arrival(self.abandoned);
                }
            }
            door::LAP_END_TRANSITION => {
                let p = self.menu.transition_step;
                self.screen_door(|e, fx| screens::lap_end_transition(e, p, fx));
                // `0x40b7f0` closes `0x4bc80c` at `-0x3c`: the pit menu stops running.
                self.branches.pit_open_menu = self.screen.transition_4bc80c;
            }
            other => self.unimplemented_door(other),
        }
    }

    fn prepare_frame(&mut self) {
        // `0x42baa0`: the two replay machines.
        let r = &mut *self.branches;
        replays_step(&mut r.replays, &mut r.replay_car, &mut r.replay_effects);
        r.replay_effects.apply_pending(self.race);
        r.frame += 1;
    }
    fn new_frame(&mut self) {
        self.without_destination("new_frame");
    }
    fn clear(&mut self) {
        self.without_destination("clear");
    }
    fn present(&mut self) {
        self.drawing.frame_link.step_of_present();
    }
    fn draw(&mut self) {
        if self.drawing.camera.is_none() {
            self.compute_camera();
        }
        let mut cam = self.drawing.camera.map(|c| c.camera).unwrap_or_default();
        // The end camera is that of the window: the track is clipped by it, not by the chase one.
        if let Some(c) = self.window_camera {
            cam.pos = c.pos.map(|v| v << 6);
            cam.axes = c.axes;
        }
        let screen = self.view_screen();
        self.drawing.link.config.grid_view =
            Some([screen.center_x as i32, (screen.focal as i32).max(1)]);
        let rel = self.drawing.clock.clone().unwrap_or_default();
        let pause = self.frame_pause || self.race.pause;
        self.drawing.link.flash_view =
            self.race.player.resource_meshes.clone().map(|meshes| {
                crate::drawing_binding::FlashView {
                    camera: self.view_camera(),
                    screen: self.view_screen(),
                    meshes,
                }
            });
        self.prepare_rain(&cam);
        self.update_lod();
        self.drawing.draw_with(cam, &rel, pause);
        // The sound of the rain, asked for in each drawn frame with rain.
        if let (Some(c), Some(sound)) = (self.drawing.link.rain.as_ref(), self.sound.as_deref_mut()) {
            sound.rain(c.storm, cam.pos.map(|v| v >> 6));
        }
        // `FUN_00413c10`: the life of the tyre marks goes down by 1 per drawing (not in pause).
        self.race.marks.age(pause);
        // The weather globals of this frame stay for the next race (P2).
        crate::program_weather::keep(crate::program_weather::written_weather(
            &self.drawing.frame_link,
        ));
        // `[0x6fd7d0]` = `FUN_00414380`, only with rain (`0x706268 ≠ 0`): the rain trail on the ground.
        let rain = self.drawing.link.rain.is_some();
        let level = self.race.player.dat_6c1ab0;
        self.race
            .rain_trail
            .draw(rain, level, cam.pos.map(|v| v >> 6), pause);
        // The severity (`dat_6c1ab0`) follows the real weather of the race. There is a single
        // `0x6eae14`.
        let (class, rain) =
            lr::severity_weather(&self.drawing.frame_link, self.drawing.rain_class());
        self.race
            .feed_from_drawing(self.drawing.frame as i32, class);
        self.race
            .turn_on_weather_severity(class, rain, self.branches.session_kind);
        // The end of the drawing routine of the car (`FUN_004044c0`, `0x40580b`) decrements the
        // cooldown `+0x21c0`.
        let visible = self.visible_opponents();
        self.drawing.outside_view =
            (1..=self.race.ai.len()).filter(|k| !visible.contains(k)).collect();
        if let Some(sound) = self.sound.as_deref_mut() {
            // The flame of the exhaust reads `car+0x21bc/0x21c0` BEFORE the decrement
            // (`FUN_004044c0`).
            let e = sound.effects.e2f;
            if let Some(f) = self.drawing.headlights.first_mut() {
                f.flame = Some((e.variant, e.cooldown));
            }
            // The opponents: headlight `k` is `ai[k - 1]`, the same `slot` as in the sound.
            for (&k, e) in &sound.effects_ai {
                if let Some(f) = self.drawing.headlights.get_mut(k) {
                    f.flame = Some((e.e2f.variant, e.e2f.cooldown));
                }
            }
            sound.player_drawing();
            for slot in visible {
                sound.ai_drawing(slot);
            }
        }
    }
    fn simulate_cars(&mut self) {
        // The pit menu (`MovePitMenu`) and `CarSpinOut` share `+0x1eb0` (the time of the stop).
        if let Some(p) = self.race.player_stop_mut() {
            p.time = self.branches.pit_car.time;
            p.closed_menu = self.branches.pit_car.closed_menu != 0;
        }
        // 1 step per call: the 161x and the repeating list. `RandModulo` (`0x6f239c`) and
        // `RandBelow` (`0x6f23a0`) are lent by the frame.
        self.branches.replay.before_step(self.race, &mut self.drawing.frame_link);
        // The 24 Hours with the opening skipped: the 161 steps of the resume (`0x4513f7`) run in
        // this same frame.
        if self.race.dat_6c15c4 && self.branches.opening == 1 && !self.race.player.released_start {
            self.race.release_start();
        }
        self.lend_generators();
        // `CarBuildPose*` reads the cut `0x6fd414` at the `+0x550` gate.
        self.race.player.cut_6fd414 = self.drawing.frame_link.cut_6fd414;
        // `AiDrive` `0x42df5b..0x42df63`: each AI car (not `DAT_004bd988`) starts with
        // `(*0x6c79b0)()` = `FUN_00402420` (`FUN_0041e570` `0x4202c4`), the headlights of the whole
        // AI from light `0x6fd79c`, the rain and the fog. The two conditions (off/on) exclude each
        // other, so running it once per step gives the same as once per car.
        if !self.race.ai.is_empty() && !self.race.replay_4bc816 {
            if let Some(f) = self.branches.replay_effects.headlights.as_mut() {
                f.step_ai();
            }
        }
        simulation_binding::call_with(self.race, 1);
        self.race.ffb_step();
        if self.blind_steps > 0 {
            self.blind_steps -= 1;
            self.race.collision_step -= 1;
        }
        self.return_generators();
        if let Some(p) = self.race.player_stop() {
            self.branches.pit_car.time = p.time;
            self.branches.pit_car.driver = p.this_step;
        }
        self.player_stop();
        self.pit_gate();
    }

    fn pos_step(&mut self) {
        // `(*DAT_004bc640)()`; the pointer is the one that `end_40db90` restores (`0x4ad6a4`).
        self.branches.pos_call_step += 1;
        // In type 8 `FUN_00423450` sets `DemoCamera` there (`FUN_00402850`); in the replay it is
        // the camera of the player.
        let replay = self.race.replay_4bc816;
        if self.race.demo_camera_active() {
            let cars = self.race.camera_cars();
            // `DAT_006fd54c`: the cars that the last drawing saw (the fixed camera leaves an empty
            // place).
            let visible = self.visible_list().len();
            let fog = lr::has_fog(&self.drawing.frame_link);
            let e = crate::demo_camera::DemoCameraInput {
                cars: &cars,
                cameras: &self.race.track_cameras,
                order: &self.race.order_in_track,
                laps_4bd96c: self.race.variant_laps(),
                fixed_car_4a9330: self
                    .race
                    .debug_tv_camera
                    .or(replay.then_some(self.race.player_index_in_table)),
                fog_6fd856: fog,
                visible_6fd54c: visible,
                pause: false,
            };
            // `DAT_006fd418/428`: the camera of the previous frame, whichever it was.
            if let Some(c) = self.drawing.camera {
                self.drawing.demo.last = Some(crate::branches::Camera2 {
                    pos: c.camera.pos.map(|v| v >> 6),
                    axes: c.camera.axes,
                    published: c.camera.published.map(|v| v >> 6),
                });
            }
            // `RandModulo` (`0x452e20`, o `0x6f239c` = `frame_link.rng`).
            let mut g = self.drawing.frame_link.rng;
            let output = crate::demo_camera::demo_camera(&mut self.drawing.demo, &e, &mut g);
            self.drawing.frame_link.rng = g;
            if output.is_some_and(|k| k.cut) {
                self.drawing.frame_link.cut_6fd414 = true;
            }
            self.drawing.demo_output = output;
        }
    }
    fn volume_sound(&mut self) {
        // `sound_SetVolume([0x6eac10])` (the Esc of the opening, `0x45113c`): undoes the half
        // volume.
        if let Some(sound) = self.sound.as_deref_mut() {
            sound.restore_screen_2_volume();
        }
        self.output.applied_volume = true;
    }
    fn music(&mut self, p: crate::music::MusicRequest) {
        // `crate::music::music_system` handles them after the frame.
        self.output.music.push(p);
    }
    fn adjust_volume(&mut self, percentage: u32) {
        // `sound_SetVolume([0x6eac10])` after `0x4726d0`/`0x472740`: the master volume.
        if let Some(sound) = self.sound.as_deref_mut() {
            sound.set_volume_master(percentage as f32 / 100.0);
        }
    }
    fn adjust_commentator_volume(&mut self, percentage: u32) {
        if let Some(sound) = self.sound.as_deref_mut() {
            sound.set_commentator_volume(percentage as f32 / 100.0);
        }
    }
    fn pause_sound(&mut self, pause: bool) {
        // Applies the pause to `Sound` (silences the race; resumes when leaving).
        if let Some(sound) = self.sound.as_deref_mut() {
            sound.pause(pause);
        }
        self.output.pause_sound = Some(pause);
    }
    fn pause_commentary(&mut self, pause: bool) {
        self.output.pause_commentary = Some(pause);
    }
    fn commentary_stop(&mut self) {
        self.output.stopped_commentary = true;
    }
    fn commentary(&mut self, index: u8) {
        self.output.commentary.push(index);
    }
    fn player_camera(&mut self, tipo2: bool) {
        self.viewport(if tipo2 {
            VIEWPORT_KIND_2
        } else {
            VIEWPORT_FIXED_CAMERA
        });
    }
    fn fixed_camera_viewport(&mut self) {
        self.viewport(VIEWPORT_FIXED_CAMERA);
    }
    fn fog_color(&mut self, channels: [i32; 3]) {
        self.output.fog_color = Some(channels);
    }
    fn listener(&mut self, origin: Listener) {
        // The camera is computed here, before the positional sound.
        let cam = self.compute_camera();
        // `DAT_006fd418/1c/20` (the eye, in `u`): the physics of the next frame reads it in the
        // sound of the contact between cars.
        self.race.camera_6fd418 =
            Some(crate::simulation::world_position(cam.world).map(|v| v >> 6));
        self.world_listener = Some(match origin {
            Listener::Camera => cam.world,
            Listener::Car => self.race.player.world_position(),
        });
    }
    fn object_lights(&mut self) {
        self.without_destination("object_lights");
    }
    fn show_engine_screen(&mut self, kind: u8) {
        self.output.engine_screen = Some(kind);
    }
    fn wait_frame_end(&mut self) {
        self.without_destination("wait_end_of_frame(vsync)");
    }
    fn diagnostics_bars(&mut self) {
        self.without_destination("diagnostic_bars");
    }
    fn play_sound(&mut self) {
        let Some(sound) = self.sound.as_deref_mut() else {
            return;
        };
        // `sound_DoSound` (step 9 of `RaceFrame`): once per game frame, after the requests;
        // silences the loops that were not asked for.
        sound.scene.do_sound();
        sound.by_frame(self.dt);
        self.output.played_sound = true;
    }
    fn capture_avi(&mut self, _by_dll: bool) {
        self.without_destination("capture_avi");
    }
    fn exit_to_frontend(&mut self) {
        // `6c9fd0 = 0`; once per mounted session.
        if self.mounted.loaded {
            self.output.exit_to_frontend = true;
        }
    }
    fn teardown(&mut self) {
        // `RaceTeardown` is idempotent (`6ee0d1`); only the call that takes it down asks to leave.
        let mut m = self.mounted;
        let executed = m.loaded;
        let _ = unmount(&mut m, &mut AppResources(self));
        self.mounted = m;
        self.output.teardown = executed;
    }
}

// ---- The Bevy system of the frame ----

use bevy::ecs::system::SystemParam;
use bevy::prelude::{
    AppExit, ButtonInput, Commands, KeyCode, Local, MessageWriter, Res, ResMut, Resource, Time,
};

use crate::start::{
    decide_branch, execute_frame, frame, MountingData, FrameInput,
    FrameState, FrameRequest, FrameBranch,
};
use crate::branch_binding::RaceSession;

/// What the frame system leaves for the tests and for `LM24_SMOKE`.
#[derive(Debug, Default, Clone, Resource)]
pub struct FrameRecord {
    /// Frames of the original that ran (one per fixed step).
    pub frames: u64,
    /// The list of the first frame and the branch that produced it.
    pub first: Vec<FrameRequest>,
    pub first_branch: Option<FrameBranch>,
    pub last: Vec<FrameRequest>,
    /// The `AppOutput` of the last frame.
    pub output: AppOutput,
    /// `P::Net` seen (recorded, does nothing: the network is out of scope).
    pub nets: u32,
    /// Times that the frame asked to leave for the front end / `Teardown`.
    pub requested_outputs: u32,
    /// Bevy cycles without a fixed step (only the sound and the view run).
    pub cycles_without_step: u64,
    /// The requests to the music of every frame since the last update.
    pub music: Vec<crate::music::MusicRequest>,
}

/// One frame of the original: `frame()` -> `execute_frame()` -> the best 6. Pure (no Bevy).
impl AppEffects<'_> {
    /// `RandModulo` (`0x6f239c`, `frame_link.rng`) and `RandBelow` (`0x6f23a0`,
    /// `frame_link.rng_weather`) are single in the original: the race borrows them during the step.
    fn lend_generators(&mut self) {
        // The 1st loan of the race: the generators go on from where the setup left them.
        if self.drawing.frame_link.inherit_from_mounting {
            self.drawing.frame_link.inherit_from_mounting = false;
            self.return_generators();
        }
        self.race.smoke.rng = self.drawing.frame_link.rng;
        self.race.smoke.rand_below =
            lm24_engine::ai::Draw::from_state(self.drawing.frame_link.rng_weather.state);
    }

    /// The opposite of [`Self::lend_generators`], after the step.
    fn return_generators(&mut self) {
        self.drawing.frame_link.rng = self.race.smoke.rng;
        self.drawing.frame_link.rng_weather =
            lm24_engine::particles::Generator::with_state(self.race.smoke.rand_below.state());
    }

    /// The sound of the cars of the frame (`FUN_0047dc70`, called by `FUN_0047a3f0` at `0x47a50a`):
    /// picks the cars near the camera, computes their `p2` and asks for the engine and the effects.
    fn request_car_sound(&mut self) {
        let impacts = std::mem::take(&mut self.race.impact_sounds);
        let fireworks = std::mem::take(&mut self.race.smoke.fireworks.sounds);
        let from_pit = std::mem::take(&mut self.branches.pit_effects.sounds);
        let camera_car = self.camera_car();
        let Some(sound) = self.sound.as_deref_mut() else {
            return;
        };
        // The `RandModulo` of `0x2f` is that of the game (`0x6f239c`).
        sound.effects.rng = self.drawing.frame_link.rng;
        for e in &impacts {
            sound.play_impact(e);
        }
        for f in &fireworks {
            sound.play_fire(f);
        }
        for id in from_pit {
            sound.play_from_pit(id, self.race.camera_6fd418.unwrap_or([0; 3]));
        }
        // Without a player car, the car of the sound is that of the camera (`DAT_004bc634`).
        let without_player = self.race.without_player();
        let p = if without_player {
            self.race.table_world_position(self.drawing.demo.car_4bc634)
        } else {
            self.race.player.world_position()
        };
        let cam = self
            .drawing
            .camera
            .map(|c| c.world)
            .or(self.world_listener)
            .unwrap_or(p);
        let cam_v = Vec3::from(cam);
        // The axes of the listener are those of the camera (`0x6fd428`: row 2 and row 0).
        let view = self.drawing.camera;
        let front = view
            .and_then(|c| c.direction)
            .map_or_else(|| Vec3::from(p) - cam_v, Vec3::from)
            .normalize_or_zero();
        let top = view.and_then(|c| c.top).map_or(Vec3::Y, Vec3::from);
        let right = front.cross(top).normalize_or_zero();
        sound.listener_and_car(cam, right.to_array(), front.to_array(), p);
        let camera_u = self
            .race
            .camera_6fd418
            .unwrap_or_else(|| crate::simulation::world_position(cam).map(|v| v >> 6));
        // The table `DAT_004bd410`: the `slot` of each entry (0 = the player, `k` = `ai[k-1]`).
        let c = &*self.race;
        let slots: Vec<Option<usize>> = (0..c.n_in_table()).map(|i| c.table_car(i)).collect();
        let car = |k: usize| if k == 0 { &c.player.car } else { &c.ai[k - 1].car };
        let dist: Vec<i32> = slots
            .iter()
            .map(|s| match *s {
                Some(k) if !car(k).far => crate::sound::camera_distance(car(k).pos, camera_u),
                _ => crate::sound::DISTANCE_OUTSIDE_SOUND,
            })
            .collect();
        // `DAT_004bc634` and its `+0x26e4` (`FUN_0047d270`): with the cut (`DAT_006fd414`) the
        // camera car outside camera 3 gets `p2 = 0`. In the replay it is the one the camera follows:
        // for an opponent, the `+0x26e4` is its own ([`crate::race::CarAi::view_26e4`]).
        let camera_slot = Some(camera_car);
        let cut = self.drawing.frame_link.cut_6fd414;
        let camera_outside_3 = match camera_car {
            0 => self.camera_kind_26e4 != 3,
            k => self.race.ai.get(k - 1).is_none_or(|c| c.view_26e4 != 3),
        };
        let requests: Vec<(usize, i32, i32)> = crate::sound::sound_four(&dist)
            .into_iter()
            .filter_map(|t| {
                let k = slots[t]?;
                let before = crate::sound::camera_distance(car(k).prev_pos, camera_u);
                let p2 = sound.car_p2(
                    k,
                    dist[t],
                    !cut,
                    camera_slot == Some(k) && camera_outside_3,
                    before,
                );
                Some((k, dist[t], p2))
            })
            .collect();
        let material_sound = c.player.material_sound;
        // With fewer than 32 channels the setup gives the opponents the `SAMPLESET` of the player.
        if sound.player_model.as_deref() != (!without_player).then_some(&*self.race.car_name) {
            sound.player_model = (!without_player).then(|| self.race.car_name.clone());
        }
        for (k, _, p2) in requests {
            sound.position(p2);
            if k == 0 {
                sound.update_player(&mut self.race.player, &self.race.car_name);
            } else {
                let c = &self.race.ai[k - 1];
                let c_25e7 = c.body.as_ref().is_some_and(|k| k.c_25e7);
                let body = c.body.as_ref().map(crate::sound::SoundBody::from_body);
                sound.update_ai(
                    k,
                    &c.model,
                    c.sound_engine,
                    &c.car,
                    c_25e7,
                    c.world_position(),
                    body,
                    &material_sound,
                );
            }
        }
        for (s, d) in slots.iter().zip(&dist) {
            if let Some(k) = *s {
                sound.keep_54c(k, *d);
            }
        }
        self.drawing.frame_link.rng = sound.effects.rng;
    }
}

pub fn run_frame(
    state: &mut FrameState,
    input: &FrameInput,
    fx: &mut AppEffects<'_>,
) -> (FrameBranch, Vec<FrameRequest>) {
    // The opening (`4a92c5` / `4a939c`) belongs to the branches: the frame reads it from them.
    state.active_intro = fx.branches.running_intro();
    state.intro_mode = fx.branches.opening as i32;
    // `DAT_004bc80c` (the pit menu, set by gate 3 and closed by `0x40b7f0`).
    state.demo = fx.branches.pit_open_menu;
    // `DAT_006fd860` (the drawing counter): the end of the demonstration at 18000 (`RaceFrame`).
    state.drawing_frames = fx.drawing.frame as i32;
    fx.mounted = state.mounted();
    let branch = decide_branch(state);
    // `RandModulo` (`0x452e20`): the Park-Miller generator of the clock.
    let mut g = fx.drawing.frame_link.rng;
    let kind_before = state.session_kind;
    let c828_before = state.c828;
    let list = frame(state, input, &mut || g.next() % 10);
    fx.blind_steps = (c828_before - state.c828).max(0) as i32;
    if std::mem::take(&mut state.count_to_zero) {
        if !fx.race.player.released_start {
            fx.race.release_start();
        }
        fx.race.player.count = 0;
    }
    fx.drawing.frame_link.rng = g;
    // Leaving the engine screen (`0x450d09..0x450d22`) changes 9/10/11 to 3/4/5 before the restart
    // (`0x4668a0`).
    if state.session_kind != kind_before {
        fx.race.change_session_kind(state.session_kind);
        // The original has a single `DAT_006ea98c`; the rewrite has copies. The branches (the
        // opening, the pit, the HUD) switch to the new kind too; `RaceSession` follows them at the
        // end of the cycle.
        fx.branches.session_kind = state.session_kind;
        // The day clock (`FUN_004669e0`) reads `6ea98c` every frame: with 11 the counter stays 0
        // (`SESSION_CLOCK_FROZEN`, the hour stopped) and with 5 the hour moves. The copy stayed at
        // 11 and the 24 Hours after qualifying stayed stuck at the base hour.
        fx.drawing.frame_link.cfg.kind = state.session_kind;
        fx.drawing.frame_link.input.kind = state.session_kind;
        // And the opening of the new kind (`DAT_004a939c`: the restart's `FUN_004235d0` writes 1
        // and the kind's init changes it to 2 on 0/1/2/9/10/11): from 9/10/11 (2, the orbit) to
        // 3/4/5 (1, the pass along the grid). The restart that follows (`0x4668a0`) arms it.
        if fx.branches.opening != 0 {
            fx.branches.opening = lr::opening_kind(state.session_kind);
        }
    }
    fx.frame_pause = state.pause;
    fx.camera_kind_26e4 = state.kind_current_camera;
    fx.abandoned = state.abandoned;
    let restarts = fx.branches.restarts;
    let in_menus = branch == FrameBranch::MenusEngineScreen;
    enter_in_screen_1_5(state, input, fx, in_menus);
    execute_frame(&list, fx);
    exit_from_screen_1_5(state, input, fx, in_menus);
    if fx.output.restarted {
        clear_end(state, fx);
    }
    playback_step(state, fx);
    opening_volume(state.session_kind, fx);
    // The restart (`0x4668a0` -> `FUN_004235d0`) sets `0x4a92c5 = 1` again in the middle of the
    // frame: the value read before must not overwrite it.
    if fx.branches.restarts != restarts {
        state.active_intro = fx.branches.running_intro();
    }
    state.mounted_guard(fx.mounted);
    // The frame left the opening (Esc / confirm): the branches follow it.
    if !state.active_intro {
        fx.branches.intro1.active = false;
        fx.branches.intro2.active = false;
    }
    // `7062e0` is the hour of the clock, in seconds of the day (the modulo is `0x15180`).
    if let Some(r) = &fx.drawing.clock {
        state.hour = r.hour;
    }
    (branch, list)
}

/// Before engine screens 1 to 5 (`RaceFrame`: `FUN_00405840` and `FUN_004521d0`): the `6c15dc`, the
/// type and the keys.
fn enter_in_screen_1_5(
    state: &FrameState,
    input: &FrameInput,
    fx: &mut AppEffects<'_>,
    in_menus: bool,
) {
    use crate::start::key;
    fx.screen.c15dc = u32::from(state.engine_screen);
    fx.screen.kind_6ea98c = state.session_kind.max(0) as u32;
    if !in_menus {
        return;
    }
    let t = |k: usize| input.keys[k];
    fx.screen.c9fd0 = 3;
    fx.menu.key = fx.screen.keys_4521d0(
        [t(key::ESQ_ARROW) || state.top, t(key::DIR_ARROW) || state.low],
        t(key::CONFIRM) || t(key::TOP_ARROW) || t(key::LOW_ARROW),
    );
    fx.menu.confirmed = t(key::CONFIRM) || state.some_button;
}

/// After engine screens 1 to 5: `6ee26c` (the scroll of the next frame), the exit (`6c9fd0 = 0`)
/// and the restart.
fn exit_from_screen_1_5(
    state: &mut FrameState,
    input: &FrameInput,
    fx: &mut AppEffects<'_>,
    in_menus: bool,
) {
    use crate::start::key;
    if !in_menus {
        return;
    }
    let t = |k: usize| input.keys[k];
    fx.screen.arg_6ee26c =
        screens::arg_6ee26c(t(key::TOP_ARROW) || state.esq, t(key::LOW_ARROW) || state.dir);
    if fx.screen.c9fd0 == 0 {
        println!("engine screen {}: leaves for the front end", state.session_kind);
        fx.exit_to_frontend();
    } else if fx.screen.f816 {
        fx.screen.f816 = false;
        state.sub_replay = true;
        state.end = false;
        state.arrival = false;
        state.automatic_driver = false;
    }
    state.engine_screen = fx.screen.c15dc != 0;
}

/// The half volume in the openings of 3/4/5 (requested by the type variant, at load
/// and at restart) and the restore when opening 1 ends on its own. Without sound the request waits.
fn opening_volume(session_kind: i32, fx: &mut AppEffects<'_>) {
    let Some(sound) = fx.sound.as_deref_mut() else {
        return;
    };
    if std::mem::take(&mut fx.branches.half_volume_requested) && matches!(session_kind, 3..=5) {
        sound.half_in_opening();
        println!("sound: opening of type {session_kind}, master volume {}", sound.scene.master_volume);
    }
    if std::mem::take(&mut fx.branches.volume_to_restore) {
        sound.restore_screen_2_volume();
        println!("sound: end of the opening, master volume {}", sound.scene.master_volume);
    }
}

/// The replay after each frame: starts with `4bc816` (the arrival of the cups and the *REPLAY* of
/// the results).
fn playback_step(state: &mut FrameState, fx: &mut AppEffects<'_>) {
    replay_step_without_copy(state, fx);
    // `DAT_004bc816` is a single byte: that of the frame rules and `Race` reads the copy.
    fx.race.replay_4bc816 = state.sub_replay;
}

fn replay_step_without_copy(state: &mut FrameState, fx: &mut AppEffects<'_>) {
    if !state.sub_replay {
        return;
    }
    let playing = fx.branches.replay.playing();
    if !playing && !fx.output.replay_end {
        let f = &mut fx.drawing.frame_link;
        if fx.branches.replay.begin(fx.race, f) {
            // `4a92a0 = 0`: the camera chooses now.
            fx.drawing.demo.time_4a92a0 = 0;
            return;
        }
        fx.call_function(door::RACE_END);
    } else if playing && (fx.race.finished_race || fx.race.session.frozen) {
        fx.call_function(door::RACE_END);
    }
    state.c68c9f4 = fx.branches.replay.index();
    if fx.output.replay_end {
        state.sub_replay = false;
        state.end = true;
        state.arrival = true;
        state.engine_screen = true;
    }
}

/// What the restart (`FUN_004668a0`) sets to 0 from the end of the event: `6c15dc` (`0x420b5a`) and
/// `9fe42c`.
fn clear_end(state: &mut FrameState, fx: &mut AppEffects<'_>) {
    state.engine_screen = false;
    state.end = false;
    state.counter_end = 0;
    state.abandoned = false;
    state.arrival = false;
    state.arrival_enters_in_top6 = false;
    state.automatic_driver = false;
    fx.screen.a9694 = 0;
    fx.branches.replay.restart();
    fx.branches.armed_arrival = false;
    fx.branches.best_in_end = None;
    fx.branches.request_name_in_output = false;
}

/// The resources that the system reads/writes (grouped because of Bevy's parameter limit).
#[derive(SystemParam)]
pub(crate) struct FrameResources<'w, 's> {
    window: bevy::prelude::Query<
        'w,
        's,
        &'static bevy::prelude::Window,
        bevy::prelude::With<bevy::window::PrimaryWindow>,
    >,
    race: Option<ResMut<'w, crate::Race>>,
    drawing: Option<ResMut<'w, FrameDrawing>>,
    branches: Option<ResMut<'w, BranchesInRace>>,
    state: Option<ResMut<'w, FrameState>>,
    input: Option<Res<'w, FrameInput>>,
    screen: Option<ResMut<'w, ScreenState>>,
    sound: Option<ResMut<'w, crate::AppSound>>,
    session: Option<ResMut<'w, RaceSession>>,
    view: Option<ResMut<'w, crate::View>>,
    game: Option<ResMut<'w, crate::Game>>,
    phase: Option<ResMut<'w, crate::menus::Phase>>,
    menus: Option<Res<'w, crate::menus::AppMenus>>,
    loading: Option<Res<'w, crate::loading::LoadingScreen>>,
    race_event: Option<ResMut<'w, crate::recorded_race::RecordableRace>>,
    intro: Option<ResMut<'w, crate::race_intro::RaceIntro>>,
}

/// `0x4bc63c` = 240 u: the height above the car at which the chase camera looks, in `E`.
pub const CHASE_E_TARGET_HEIGHT: f32 = 240.0 / 4096.0;

/// The camera of the opening in terms of the `View` (`focus`, `dist`, `el`, `az`). The position
/// comes in `>> 6`.
pub fn opening_view(a: &crate::branches::Camera2) -> Option<(Vec3, f32, f32, f32)> {
    let p = crate::simulation::pos_world_position(a.pos.map(|v| v.wrapping_shl(6)));
    let cam = Vec3::from(p);
    let e = a.axes;
    let behind = Vec3::new(f32::from(e[6]), f32::from(e[7]), f32::from(e[8]));
    if behind.length() < 1.0 {
        return None;
    }
    let behind = behind.normalize();
    let dist = 1.0;
    Some((
        cam - behind * dist,
        dist,
        behind.y.clamp(-1.0, 1.0).asin(),
        behind.z.atan2(behind.x),
    ))
}

/// `LM24_LOG_CAMERA=1`: one line per step with the eye, the car (in `u`) and the height of the car
/// on the screen.
pub fn log_frame_camera(c: &crate::race::Race, cam: &FrameCamera) {
    let p = c.player.world_position();
    let car = Vec3::new(p[0], p[1], p[2]);
    let eye = Vec3::from(cam.world);
    let target = match cam.direction {
        Some(f) => eye + Vec3::from(f),
        None => car + Vec3::Y * CHASE_E_TARGET_HEIGHT,
    };
    camera_record(c.steps, car, eye, target);
}

fn camera_record(steps: u64, car: Vec3, eye: Vec3, target: Vec3) {
    use std::sync::atomic::{AtomicU64, Ordering};
    static LAST: AtomicU64 = AtomicU64::new(u64::MAX);
    if LAST.swap(steps, Ordering::Relaxed) == steps {
        return;
    }
    let f = (target - eye).normalize_or_zero();
    let right = f.cross(Vec3::Y).normalize_or_zero();
    let top = right.cross(f);
    let r = car - eye;
    let prof = r.dot(f);
    let y = if prof > 1e-6 {
        0.5 - 0.5 * (r.dot(top) / prof) / (crate::CAMERA_FOV_HALF).tan()
    } else {
        f32::NAN
    };
    let u = |v: Vec3| (v * 4096.0).round();
    println!(
        "camera: step {steps} car_u {:?} eye_u {:?} height_on_screen {y:.3}",
        u(car).to_array(),
        u(eye).to_array()
    );
}

/// The focal length of view 2 of the player (`PUSH 0x44190000` = 612.0,
/// `0x439751`/`0x451208`/`0x4513bf`).
pub const VIEW_2_FOCAL: f32 = 612.0;

/// The `View` (the Bevy camera) follows what the frame computed (`drawing.camera`).
fn update_view(
    view: &mut crate::View,
    c: &crate::race::Race,
    cam: Option<FrameCamera>,
    opening: Option<crate::branches::Camera2>,
) {
    // Views 1 and 2 of the player rotate with the car (row 1 of the axes); the others stay upright.
    let top = match (&opening, cam) {
        (None, Some(k)) if !view.free && !view.pack => k.top,
        _ => None,
    };
    let top = top
        .map(Vec3::from)
        .filter(|v| v.length_squared() > 1e-6)
        .map(Vec3::normalize)
        .unwrap_or(Vec3::Y);
    if view.top != top {
        view.top = top;
    }
    // The opening (`0x40ddc0` grid / `0x40e430` orbit of Practice) owns the camera while it runs.
    if let Some(a) = opening {
        if !view.free && !view.pack {
            if let Some((focus, dist, el, az)) = opening_view(&a) {
                view.focus = focus;
                view.dist = dist;
                view.el = el;
                view.az = az;
            }
        }
        return;
    }
    if c.steps == 0 {
        return;
    }
    let p = c.player.world_position();
    let player = Vec3::new(p[0], p[1], p[2]);
    if !view.pack {
        view.focus = player;
        if !view.free {
            if let Some(cam) = cam {
                // `FUN_0040f360`: the chase looks at `0x4bc63c` = 240 u ABOVE the car.
                let eye = Vec3::from(cam.world);
                let mut target = player + Vec3::Y * CHASE_E_TARGET_HEIGHT;
                // With the delay, the view looks in the direction that the original kept
                // (`0x4a8090/94`).
                if let Some(f) = cam.direction {
                    let f = Vec3::from(f);
                    if f.length_squared() > 1e-6 {
                        target = eye + f.normalize() * (target - eye).length().max(1e-4);
                    }
                }
                view.focus = target;
                if std::env::var_os("LM24_LOG_CAMERA").is_some() {
                    camera_record(c.steps, player, eye, target);
                }
                let d = eye - target;
                let dist = d.length();
                if dist > 1e-6 {
                    view.dist = dist;
                    view.el = (d.y / dist).asin();
                    view.az = d.z.atan2(d.x);
                }
            }
        }
        return;
    }
    // The framing of the pack (`LM24_CAM_PACK=1`).
    let center = c.pack_center();
    view.focus = Vec3::new(center[0], center[1], center[2]);
    let radius = c.pack_radius();
    let fit = crate::distance_to_frame(
        radius,
        crate::CAMERA_FOV_HALF,
        crate::FRAMING_GAP,
    );
    if fit > view.dist {
        view.dist = fit;
    }
}

/// The player finished the event ([`Race::car_race_end`]) -> `end`, `arrival`, `t = 0` and whether
/// the best time enters the top 6.
pub fn arm_arrival(
    state: &mut FrameState,
    race: &Race,
    branches: &mut BranchesInRace,
) {
    if branches.armed_arrival
        || state.end
        || state.arrival
        || state.engine_screen
        || state.session_kind == 8
    {
        return;
    }
    if !race.finished_race {
        return;
    }
    branches.armed_arrival = true;
    branches.best_in_end = Some(race.player.laps.best_and_partial());
    state.end = true;
    state.arrival = true;
    state.counter_end = 0;
    state.arrival_enters_in_top6 = lr::enter_in_top6(branches, race.player.laps.best_lap);
}

/// The end block of `CarDynamics` (`0x4742a0`, branch `+0x21cc >= 0`, `0x474313`): the player's car
/// stopped without fuel or with too much damage ends the event.
pub fn apply_dynamics_end(state: &mut FrameState, race: &mut Race) -> bool {
    if !std::mem::take(&mut race.session.frozen) {
        return false;
    }
    state.end = true;
    state.pause = false;
    if std::mem::take(&mut race.session.dat_4bd998) == 1 {
        state.abandoned = true;
    }
    // The end screen (`FUN_0041d1e0`) opens with `end && arrival`; the original HUD calls it with
    // `9fe42c` on.
    let car = &race.player.car;
    if state.session_kind != 1 || (car.race_done && !car.tyre_flat) || state.abandoned {
        state.arrival = true;
    }
    true
}

/// `LM24_AUTO_FINISH=<s>` (for checking, not in the original): after `s` seconds of race it presses
/// the keys of the pause menu to retire.
pub fn auto_end_keys(
    mut keys: ResMut<ButtonInput<KeyCode>>,
    race: Option<Res<crate::Race>>,
    mut f: Local<u32>,
) {
    let Some(seg) = std::env::var("LM24_AUTO_FINISH")
        .ok()
        .and_then(|v| v.trim().parse::<u64>().ok())
    else {
        return;
    };
    let Some(c) = race else { return };
    if c.0.steps < seg * 30 {
        return;
    }
    // `LM24_AUTO_FINISH_ESC=1`: one more Esc after the Enter (jumps to the fade to black).
    let mut sequence = vec![
        KeyCode::Escape,
        KeyCode::ArrowDown,
        KeyCode::ArrowDown,
        KeyCode::ArrowDown,
        KeyCode::Enter,
    ];
    if std::env::var_os("LM24_AUTO_FINISH_ESC").is_some() {
        sequence.extend([KeyCode::F24, KeyCode::F24, KeyCode::Escape]);
    }
    let k = (*f / 12) as usize;
    if let Some(&t) = sequence.get(k) {
        if *f % 12 == 0 {
            println!("automatic end: key {t:?}");
            keys.press(t);
        } else if *f % 12 == 6 {
            keys.release(t);
        }
        *f += 1;
    }
}

/// **`LM24_CAM_CAR=1`** (debug): switches on the Page Up / Page Down / Home keys that change the
/// camera car ([`Race::debug_tv_camera`]).
pub fn camera_car_requested() -> bool {
    std::env::var("LM24_CAM_CAR").ok().is_some_and(|s| switch_on(&s))
}

/// **`LM24_AI_PLAYER=1`** (debug): the AI drives the player's car. `LM24_AUTO_FINISH_AI` is the old
/// name and still works. An empty value or `0` does not switch it on.
pub fn ai_drives_player_requested() -> bool {
    ["LM24_AI_PLAYER", "LM24_AUTO_FINISH_AI"]
        .iter()
        .any(|v| std::env::var(v).ok().is_some_and(|s| switch_on(&s)))
}

/// The value of a debug switch: anything but empty and `0` switches it on.
fn switch_on(value: &str) -> bool {
    let v = value.trim();
    !v.is_empty() && v != "0"
}

/// `LM24_AUTO_FINISH_CAPTURE=<png>` (for checking): a capture of the window 90 frames after the app
/// changes phase.
pub fn capture_after_end(
    mut commands: Commands,
    phase: Res<crate::menus::Phase>,
    mut seen: Local<(bool, u32, bool)>,
) {
    let Ok(destination) = std::env::var("LM24_AUTO_FINISH_CAPTURE") else {
        return;
    };
    let (esteve_in_race, after, done) = &mut *seen;
    if *phase == crate::menus::Phase::Race {
        *esteve_in_race = true;
        return;
    }
    if !*esteve_in_race || *done || *phase != crate::menus::Phase::Menus {
        return;
    }
    *after += 1;
    if *after == 90 {
        *done = true;
        println!("automatic end: capture {destination}");
        commands
            .spawn(bevy::render::view::screenshot::Screenshot::primary_window())
            .observe(bevy::render::view::screenshot::save_to_disk(destination));
    }
}

/// Resuming the 24 Hours ([`crate::recorded_race::resume`]): the weather severity is turned on
/// first.
fn resume_race(
    data: &[u8],
    race: &mut crate::race::Race,
    drawing: &mut FrameDrawing,
    screen: &mut ScreenState,
    branches: &mut BranchesInRace,
) {
    let (class, rain) = lr::severity_weather(&drawing.frame_link, drawing.rain_class());
    race.turn_on_weather_severity(class, rain, branches.session_kind);
    match crate::recorded_race::resume(data, race, &mut drawing.frame_link, screen) {
        Ok(()) => {
            branches.opening = 0;
            branches.open_pit();
            // The race was just read: this stop's autosave does not save it again (each save
            // raises the cars by the save offset).
            branches.autosaved_this_stop = true;
            if let Some(p) = race.player_stop() {
                branches.pit_car.time = p.time;
                branches.pit_car.driver = p.this_step;
                branches.pit_car.closed_menu = u8::from(p.closed_menu);
            }
            println!(
                "24 Hours: race resumed (4bcf64 {}, lap {}, position {})",
                drawing.frame_link.frames,
                race.player.laps.lap(),
                race.player_position()
            );
        }
        Err(e) => println!("24 Hours: race NOT resumed: {e}"),
    }
}

/// The single system of the frame: per fixed step of the original it fills the input, runs
/// `frame()` and executes the requests.
pub(crate) fn frame_system(
    time: Res<Time>,
    keys: Res<ButtonInput<KeyCode>>,
    map: Res<crate::input::RaceMap>,
    controller: Option<Res<crate::controller::ControllerOn>>,
    controller_map: Option<Res<crate::controller::ControllerMap>>,
    mut r: FrameResources,
    mut doors: ResMut<PendingDoors>,
    mut record: ResMut<FrameRecord>,
    mut app_output: MessageWriter<AppExit>,
    mut commands: Commands,
    mut camera_base: Local<Option<(f32, f32)>>,
    mut pending_key: Local<bool>,
    mut steering_wheel: Option<ResMut<crate::steering_wheel::SteeringWheelOn>>,
) {
    // The time of this part in the slow frame line (`fps_counter`).
    let _stopwatch = crate::fps_counter::stopwatch(crate::fps_counter::Part::Race);
    let Some(race) = r.race.as_deref_mut() else {
        return;
    };
    let race = &mut race.0;
    let Some(drawing) = r.drawing.as_deref_mut() else {
        return;
    };
    let Some(state) = r.state.as_deref_mut() else {
        return;
    };
    let Some(ent) = r.input.as_deref() else {
        return;
    };
    let Some(screen) = r.screen.as_deref_mut() else {
        return;
    };
    let Some(branches) = r.branches.as_deref_mut() else {
        // The resource is born in the 1st cycle of the race (without a menu: no opening).
        let s = r.session.as_deref().copied().unwrap_or_default();
        let mut new = BranchesInRace::new();
        let opening = if s.session_kind != 0 || s.track != 0 {
            lr::opening_kind(s.session_kind)
        } else {
            0
        };
        new.start(s, opening);
        // Each opponent's `car+0x21c8` comes from the mode variant (the race load).
        let e = lr::frame_inputs(&drawing.frame_link);
        new.start_headlights(e, race.headlight_hysteresis());
        if let Some(p) = r.race_event.as_deref_mut() {
            let resume = p.resume.take();
            new.race_event = Some(p.clone());
            if let Some(d) = resume {
                resume_race(&d, race, drawing, screen, &mut new);
                state.count = drawing.frame_link.frames;
                if let Some(i) = r.intro.as_deref_mut().filter(|_| new.opening == 0) {
                    i.active = false;
                }
            }
        }
        commands.insert_resource(new);
        return;
    };

    // The keyboard drives, alone or with the pad or the wheel (the *Controller Type* of the menu).
    let mut reading = controller.as_deref().and_then(|c| c.race_reading());
    let controller_button = controller
        .as_deref()
        .is_some_and(|c| !c.outside_race && (0..13).any(|b| c.played(b)));
    // In pause the buttons belong to the menu: the one that closes it still runs one step in this
    // frame.
    if let Some(l) = reading.as_mut().filter(|_| state.pause) {
        l.buttons = [false; 13];
    }
    // The grid is only held while the opening runs (`0x4a92c5 != 0`, `RaceFrame` does not
    // simulate): the end of the opening releases it (`race_intro::advance`), also after a restart;
    // resuming a recorded race releases it at once (`recorded_race`). Only the tools, with
    // `LM24_AUTO_START=1` (which turns the opening off), release it here.
    if !race.released_start()
        && !branches.running_intro()
        && std::env::var_os("LM24_AUTO_START").is_some()
    {
        race.release_start();
        println!("start: LM24_AUTO_START: the grid is released and the physics begins");
    }
    // The keys of the car are those of the map that screen 5 chose.
    crate::input::apply_map(&mut race.player.input, &map.0);
    race.player.input.device = crate::input::map_device(&keys, &map.0);
    // The DS4 beside the keyboard (improvement): the same device, with the map of the pad.
    race.player.input.controller = match (reading, controller_map.as_deref()) {
        (Some(l), Some(m)) => {
            l.load_in_device(&mut race.player.input.device);
            Some(m.0.clone())
        }
        _ => None,
    };
    // The wheel, with its axes and its map (improvement).
    race.player.input.steering_wheel = steering_wheel.as_deref().and_then(|v| v.to_race());
    race.player.input.update_device_in_usage();
    race.ffb_on =
        steering_wheel.as_deref().is_some_and(|v| v.with_ffb()) && !race.player.input.keyboard_in_usage;

    // The camera of the frame starts from the distance/elevation of the 1st view.
    if let Some(v) = r.view.as_deref() {
        let b = *camera_base.get_or_insert((v.dist, v.el));
        drawing.frame_link.cfg.distance_e = b.0;
        drawing.frame_link.cfg.elevation = b.1;
    }

    // `6eac30` is the track number of the session; after the teardown the frame owns it.
    if !state.unmounted {
        if let Some(s) = r.session.as_deref() {
            if s.track != 0 {
                state.track = s.track as i32;
            }
        }
    }

    // The loading screen is still there: in the original the race only starts after it.
    if r.loading.as_deref().is_some_and(|c| c.loading()) {
        return;
    }
    let dt = time.delta_secs();
    let n = race.clock.advance(dt);
    // Opening 1 is skipped with `Esc`, `Enter` (`0x7084d4`) or a button of the game device
    // (`[0x6ee0c1]`).
    *pending_key |= keys.any_just_pressed([KeyCode::Enter, KeyCode::Escape])
        || controller_button
        || steering_wheel.as_deref().is_some_and(|v| v.played_in_a_button());
    let mut skip = n > 0 && *pending_key;
    if n > 0 {
        *pending_key = false;
    }
    let mut exit = false;
    let mut open_name = false;
    // The view for the list of visible cars (`AppEffects::visible_opponents`).
    let ratio = r
        .window
        .single()
        .ok()
        .filter(|w| w.height() > 0.0)
        .map_or(640.0 / 480.0, |w| w.width() / w.height());
    let view_focal = r.view.as_deref().and_then(|v| v.focal);
    state.hud_width = crate::race_hud_bevy::hud_width(ratio);
    // **Debug (`LM24_CAM_CAR=1`):** Page Down / Page Up change the camera car (the TV cameras of
    // `DemoCamera` follow it); Home goes back to the player's camera.
    if camera_car_requested() {
        let step = if keys.just_pressed(KeyCode::PageDown) {
            1
        } else if keys.just_pressed(KeyCode::PageUp) {
            -1
        } else {
            0
        };
        if step != 0 {
            let i = race.switch_camera_car(step);
            println!("debug camera: follows car {i} of the table (Home = the player)");
        }
        if keys.just_pressed(KeyCode::Home) && race.debug_tv_camera.take().is_some() {
            println!("debug camera: back to the player's camera");
        }
    }
    for k in 0..n {
        arm_arrival(state, race, branches);
        // The clock of the Arcade reads `9fe42c` (`0x47afae`) and `9fd6cc` (`0x47afe2`), which
        // belong to the frame.
        race.session.frame_end = state.end;
        race.session.exhausted_time_9fd6cc = state.exit_menu;
        // `PlayerDrive` `0x4396e4`: the view only changes when the camera car (`DAT_004bc634`) is
        // the player.
        race.player.camera_in_player = !race.replay_4bc816
            || race.table_car(drawing.demo.car_4bc634) == Some(0);
        let mut fx = AppEffects::new(
            race,
            drawing,
            branches,
            r.sound.as_deref_mut().map(|s| &mut s.0),
            screen,
            &mut doors,
            // The sound takes the real time once per Bevy cycle, not per step.
            if k == 0 { dt } else { 0.0 },
        );
        fx.skip_opening = skip;
        skip = false;
        fx.ratio = ratio;
        fx.canvas = [state.hud_width as f32, 480.0];
        fx.view_focal = view_focal;
        // The same door of the end camera as below, with the state left by the previous frame.
        fx.window_camera = (state.end && state.arrival && !state.engine_screen)
            .then(|| crate::end_camera::end_camera(fx.race.player.car.pos));
        // The keys of the engine screen are set before it.
        fx.menu = MenuInput::default();
        state.c15c4 = fx.race.dat_6c15c4;
        // `*(DAT_004bd988 + 0x26e4)`: the view of the player (`PlayerDrive` changes it in the
        // step).
        state.camera_kind_player = fx.race.player.view_26e4;
        let (branch, list) = run_frame(state, ent, &mut fx);
        let mut output = fx.output;
        if let (Some(f), Some(v)) = (race.steering_wheel_forces.take(), steering_wheel.as_deref_mut()) {
            v.apply(&f);
        }
        // The time of the Arcade ran out (`0x47b02d..0x47b051`): the camera of the camera car goes
        // back to the chase.
        if std::mem::take(&mut race.session.exhausted_time_request) {
            // `DAT_009fd6cc = 1`: `RaceFrame` opens "continue?" (`FUN_004026e0`).
            state.exit_menu = true;
            state.kind_current_camera = 0;
            state.camera_kind_player = 0;
            race.player.view_26e4 = 0;
            // `0x47b04b`: the camera cut (`0x6fd414 = 1`).
            drawing.frame_link.cut_6fd414 = true;
            println!("arcade: time ran out (0x47b044: 9fd6cc = 1), waiting for continue");
        }
        if std::mem::take(&mut state.order_6eacf8_to_minus_1) {
            race.arrival.write_1a_input(-1);
            println!("continue?: NO (0x451b63: 6eacf8 = -1), leaving");
        }
        // The end block of `CarDynamics` in this step (the `DAT_009fe42c` that the physics wrote).
        let already_in_end = state.end;
        if apply_dynamics_end(state, race) && !already_in_end {
            println!(
                "end by CarDynamics (0x4742a0): 9fe42c = 1, gave up {} (session type {})",
                state.abandoned, state.session_kind
            );
        }
        // RETIRE / END PRACTICE (`FUN_00472620`): the end is armed without `CarGateHit`.
        if state.abandoned && !branches.armed_arrival {
            branches.armed_arrival = true;
            branches.best_in_end = Some(race.player.laps.best_and_partial());
            state.arrival_enters_in_top6 =
                lr::enter_in_top6(branches, race.player.laps.best_lap);
        }
        // The name request of the arrival opens the existing screen.
        if state.name_request {
            state.name_request = false;
            let best = lr::player_best(branches, race);
            if lr::request_name_in_output(branches, best) {
                output.open_name = true;
            }
            // After the name the session leaves.
            state.engine_screen = true;
        }
        // The automatic pilot of the arrival drives the player along the path of the AI.
        if state.automatic_driver {
            race.ai_drives_player = true;
        }
        record.frames += 1;
        if record.first.is_empty() {
            record.first = list.clone();
            record.first_branch = Some(branch);
        }
        if list.contains(&FrameRequest::Net) {
            if record.nets == 0 {
                println!("frame: P::Net: recorded, does nothing (the network is out of scope)");
            }
            record.nets += 1;
        }
        exit |= output.exit_to_frontend || output.teardown;
        open_name |= output.open_name;
        record.last = list;
        record.music.extend(output.music.iter().copied());
        record.output = output;
    }
    // The 9/10/11 -> 3/4/5 switch when leaving the engine screen (`0x450d09..0x450d22`) is already
    // in the branches; `RaceSession` (read by the HUD, the commentator and the strip) follows.
    if let Some(s) = r.session.as_deref_mut() {
        if s.session_kind != branches.session_kind && branches.session_kind != 0 {
            println!("session: the kind goes from {} to {} (DAT_006ea98c)", s.session_kind, branches.session_kind);
            s.session_kind = branches.session_kind;
        }
    }
    // **Debug (not in the original):** `LM24_AI_PLAYER=1` (or the old name `LM24_AUTO_FINISH_AI=1`):
    // the AI drives the player's car from the start and for the whole session, in any mode
    // (recordings, long races hands-free). Read on every step: it switches on again after the
    // formation lap and the pits, which clear it.
    if ai_drives_player_requested() && !race.ai_drives_player {
        race.ai_drives_player = true;
    }
    if n == 0 {
        // Bevy cycle without a fixed step: the sound is still fed with the real time.
        record.cycles_without_step += 1;
        if let Some(s) = r.sound.as_deref_mut() {
            s.0.by_frame(dt);
        }
    }

    // The end camera (`FUN_00401c20`): the HUD `0x406f00` turns it on with `9fe42c` and (`+0x513`
    // or `4bd998`).
    let from_end = (state.end && state.arrival && !state.engine_screen)
        .then(|| crate::end_camera::end_camera(race.player.car.pos));
    // The demonstration (type 8): `DemoCamera` owns the view, with its focal length.
    let demo = (race.demo_camera_active() && !branches.running_intro())
        .then_some(drawing.demo_output)
        .flatten();
    // `FUN_004135f0`: the cars that are not drawn ([`cars_without_drawing_4135f0`]).
    let hidden = if branches.running_intro() || from_end.is_some() {
        Vec::new()
    } else {
        let camera = demo
            .and_then(|_| drawing.demo.car_without_drawing_4135f0())
            .and_then(|i| race.table_car(i));
        cars_without_drawing_4135f0(race, camera, state.end)
    };
    // With the debug camera (`LM24_CAM_FREE`) the view is not that of the frame: nothing is
    // clipped.
    drawing.view_without_cut = r.view.as_deref().is_some_and(|v| v.free || v.pack);
    if drawing.view_without_cut {
        drawing.outside_view.clear();
        drawing.visible_list = None;
    }
    drawing.hide_cars(hidden);
    let from_end = from_end.or(demo.map(|d| d.camera));
    if let Some(v) = r.view.as_deref_mut() {
        // The focal length of `SetViewport` (5th argument): that of the demonstration, the 1200 of
        // the end camera, or that of the view of the player.
        let opening = branches.opening_focal();
        let focal = match demo {
            _ if opening.is_some() => opening,
            Some(d) => d.focal,
            None => from_end.map(|_| crate::end_camera::FOCAL).or_else(|| {
                (race.player.view_26e4 == 2).then_some(VIEW_2_FOCAL)
            }),
        };
        if v.focal != focal {
            if focal.is_some() && demo.is_none() && from_end.is_some() {
                println!("end camera: FUN_00401c20 (focal length 1200), around the car");
            }
            v.focal = focal;
        }
        update_view(
            v,
            race,
            drawing.camera,
            branches.opening_camera().or(from_end),
        );
    }
    if let Some(j) = r.game.as_deref_mut() {
        j.runtime.sim_steps += n as u64;
        j.runtime.frame_index += 1;
    }
    // `0x42d950`: the name screen only opens when LEAVING, and only if the best lap of the player
    // enters.
    if exit && r.menus.is_some() {
        let best = lr::player_best(branches, race);
        open_name |= lr::request_name_in_output(branches, best);
    }
    if open_name {
        if let Some(f) = r.phase.as_deref_mut() {
            *f = crate::menus::Phase::RecordName;
        }
    }
    if exit {
        record.requested_outputs += 1;
        if r.menus.is_some() {
            // The same path as `return_to_menus` -> `Phase::Menus`.
            commands.insert_resource(crate::menus::ReturnRequest);
        } else {
            // Without a front end (`LM24_NO_MENUS`): `RaceTeardown` closes the app.
            app_output.write(AppExit::Success);
        }
    }
}

/// `LM24_SMOKE` (with the installation): runs the complete `RaceFrame`, without a window, on
/// `track02`.
pub fn smoke(seconds: f32) -> i32 {
    use crate::drawing_bevy::FrameDrawing as D;
    use crate::drawing_binding::{TrackData, LOD_OMISSO};
    use lm24_engine::render::Scene;
    use lm24_engine::runtime::Runtime;
    use lm24_engine::world::World;

    println!("== frame ==");
    let rt = Runtime::boot();
    let world = if rt.installed {
        World::from_install(&rt.root, 2).ok()
    } else {
        None
    };
    let Some(world) = world else {
        println!("no installation/track02: nothing to run");
        return 0;
    };
    let mut race = crate::race::Race::from_world(
        &world,
        &rt.root,
        "LMCAR02",
        2,
        lm24_engine::frontend::RaceDuration::WithoutLimit,
    );
    race.release_start();
    let scene = Scene {
        sky: None,
        clear: None,
        fog: None,
        darkness: 0,
        drawables: Vec::new(),
        cell_colors: Vec::new(),
    };
    let mut drawing = D::with_data(scene, TrackData::from_track(&world.track, LOD_OMISSO));
    let mut branches = BranchesInRace::new();
    let mut screen = ScreenState::default();
    let mut doors = PendingDoors::default();
    let mut state = FrameState::from_mounting(MountingData {
        session_kind: 0,
        hour: 0,
        n_cars: 1 + race.ai.len() as i32,
        door: false,
    });
    let input = FrameInput::default();
    let before = race.player.world_position();
    let frames = (seconds.max(0.0) * 30.0) as u32;
    let mut first: Option<(FrameBranch, usize)> = None;
    for _ in 0..frames {
        let mut fx = AppEffects::new(
            &mut race,
            &mut drawing,
            &mut branches,
            None,
            &mut screen,
            &mut doors,
            1.0 / 30.0,
        );
        let (branch, list) = run_frame(&mut state, &input, &mut fx);
        first.get_or_insert((branch, list.len()));
    }
    let after = race.player.world_position();
    let (branch, n_requests) = first.unzip();
    println!(
        "FRAME OK branch={branch:?} requests_of_1st={n_requests:?} frames={frames} steps={} c828={} displacement={:.3} doors_missing={} addresses={:?} pieces={:?}",
        race.steps,
        state.c828,
        ((after[0] - before[0]).powi(2) + (after[2] - before[2]).powi(2)).sqrt(),
        doors.door_total(),
        doors.addresses,
        doors.pieces,
    );
    0
}


/// The requests of `FUN_00429990` in order: the `SetSoundPos` of each voice and the `PlaySample`
/// that follows (the voice, the sample, the volume, the record position in `u`, and the `delta`
/// of `SetSoundPos`).
#[derive(Default)]
struct EmitterRequests(Vec<(usize, u32, i32, [i32; 3], i32)>, [i32; 3], i32);

impl crate::frame::PositionalSound for EmitterRequests {
    fn position(&mut self, _voice: usize, pos: [i32; 3], delta: i32) {
        self.1 = pos;
        self.2 = delta;
    }
    fn play(&mut self, voice: usize, id: u32, volume: i32) {
        self.0.push((voice, id, volume, self.1, self.2));
    }
}


/// `FUN_004135f0` (the `DAT_00706258` of `RaceRender` `0x4589c2`), outside the opening and the end
/// camera: the cars hidden by the view of the player.
pub(crate) fn cars_without_drawing_4135f0(race: &Race, camera: Option<usize>, end: bool) -> Vec<usize> {
    let replay = race.replay_4bc816;
    let mut hidden = Vec::new();
    for i in 0..race.n_in_table() {
        let Some(k) = race.table_car(i) else { continue };
        let car = if k == 0 { &race.player.car } else { &race.ai[k - 1].car };
        if car.far {
            hidden.push(k);
            continue;
        }
        if k == 0 {
            let bits = race.player.laps.progress.state_bits;
            if (bits & 0x40 != 0 && bits & 0x80 == 0 && !replay) || car.tyre_flat {
                continue;
            }
        }
        if camera == Some(k) || (k == 0 && race.player.view_26e4 == 2 && !end && !replay) {
            hidden.push(k);
        }
    }
    hidden
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn debug_switch_turns_on_with_any_value_but_empty_and_zero() {
        assert!(switch_on("1") && switch_on(" yes "));
        assert!(!switch_on("") && !switch_on(" 0 "));
    }
    use crate::start::{
        execute_frame, frame, key, FrameInput, FrameState,
    };
    use crate::drawing_bevy::tests::test_scene;
    use crate::drawing_binding::TrackData;
    use crate::frame_link::Piece;

    struct World {
        race: Race,
        drawing: FrameDrawing,
        branches: BranchesInRace,
        screen: ScreenState,
        doors: PendingDoors,
    }

    fn world() -> World {
        World {
            race: simulation_binding::tests::race(2),
            drawing: FrameDrawing::with_data(test_scene(), TrackData::default()),
            branches: BranchesInRace::new(),
            screen: ScreenState::default(),
            doors: PendingDoors::default(),
        }
    }

    fn state() -> FrameState {
        FrameState {
            session_kind: 5,
            door: true,
            armed_esc: true,
            width: 640,
            height: 480,
            n_cars: 3,
            hour: 1000,
            start_hour: 1000,
            milestone_a: 50_000,
            milestone_b: 60_000,
            ..FrameState::default()
        }
    }

    fn wheel<'a>(
        m: &'a mut World,
        e: &mut FrameState,
        i: &FrameInput,
        adjust: impl FnOnce(&mut AppEffects<'a>),
    ) -> AppOutput {
        let list = frame(e, i, &mut || 9);
        let mut fx = AppEffects::new(
            &mut m.race,
            &mut m.drawing,
            &mut m.branches,
            None,
            &mut m.screen,
            &mut m.doors,
            1.0 / 60.0,
        );
        fx.frame_pause = e.pause;
        adjust(&mut fx);
        execute_frame(&list, &mut fx);
        fx.output
    }

    #[test]
    fn first_frame_continues_mounting_draws() {
        use lm24_engine::particles::Generator;
        let mut m = world();
        m.race.smoke.rng = Generator::with_state(12_345);
        m.race.smoke.rand_below = lm24_engine::ai::Draw::from_state(67_890);
        assert!(m.drawing.frame_link.inherit_from_mounting);
        let mut fx = AppEffects::new(
            &mut m.race,
            &mut m.drawing,
            &mut m.branches,
            None,
            &mut m.screen,
            &mut m.doors,
            1.0 / 60.0,
        );
        fx.lend_generators();
        assert_eq!(fx.race.smoke.rng.state, 12_345, "the setup is not lost");
        assert_eq!(fx.race.smoke.rand_below.state(), 67_890);
        assert_eq!(fx.drawing.frame_link.rng.state, 12_345);
        assert!(!fx.drawing.frame_link.inherit_from_mounting);
        fx.drawing.frame_link.rng = Generator::with_state(777);
        fx.lend_generators();
        assert_eq!(fx.race.smoke.rng.state, 777);
    }

    #[test]
    fn only_opponents_in_screen_are_visible() {
        let mut m = world();
        m.race = simulation_binding::tests::race(3);
        m.race.mesh_box = Some([-170, 170, -90, 90, -390, 390]);
        let (pos, o) = (m.race.player.car.pos, m.race.player.car.orient);
        let front = lm24_data::car_sim::local_to_world(&o, [0, 0, 4096]);
        let at = |u: i32| [0, 1, 2].map(|i| pos[i] + ((front[i] * u) >> 12) * 64);
        m.race.ai[0].car.pos = at(3000);
        m.race.ai[1].car.pos = at(-9000);
        for c in &mut m.race.ai {
            c.car.orient = o;
            c.pieces = None;
        }
        let mut fx = AppEffects::new(
            &mut m.race,
            &mut m.drawing,
            &mut m.branches,
            None,
            &mut m.screen,
            &mut m.doors,
            1.0 / 60.0,
        );
        for _ in 0..60 {
            fx.compute_camera();
        }
        assert_eq!(fx.visible_opponents(), vec![1]);
        // The `PrepareObjectModel` list is in table order and has the player: with it at table
        // index 2, opponent 1 (index 0) comes first.
        fx.race.player_index_in_table = 2;
        assert_eq!(fx.visible_list(), vec![1, 0]);
        fx.race.player_index_in_table = 0;
        assert_eq!(fx.visible_list(), vec![0, 1]);
        fx.drawing.hide_cars(vec![1]);
        assert!(fx.visible_opponents().is_empty());
    }

    /// `DAT_004bc634` (the drawing's `0x6fd778` and the car of `FUN_0047d270` in the sound): the
    /// player in the race; in the replay, the car the demo camera follows.
    #[test]
    fn the_camera_car_in_the_replay_is_the_followed_one() {
        let mut m = world();
        m.race = simulation_binding::tests::race(3);
        let fx = AppEffects::new(
            &mut m.race,
            &mut m.drawing,
            &mut m.branches,
            None,
            &mut m.screen,
            &mut m.doors,
            1.0 / 60.0,
        );
        fx.drawing.demo.car_4bc634 = 2;
        assert_eq!(fx.camera_car(), 0, "in the race it is the player");
        fx.race.replay_4bc816 = true;
        let followed = fx.race.table_car(2).unwrap();
        assert_ne!(followed, 0);
        assert_eq!(fx.camera_car(), followed);
    }

    #[test]
    fn demo_fixed_camera_reads_previous_frame_camera() {
        use crate::demo_camera::{TrackCamera, DemoMode};
        let mut m = world();
        m.race.session_grid.without_player = true;
        m.race.track_cameras =
            vec![TrackCamera { pos: [1000, 0, 0], fixed: true, axes: [0; 9], zoom: 0 }];
        m.drawing.demo.time_4a92a0 = 5;
        m.drawing.demo.mode_4ad85c = DemoMode::Track;
        m.drawing.demo.count_4b0308 = 10;
        let mut axes = [0i16; 9];
        axes[6] = -4096;
        m.drawing.camera = Some(FrameCamera {
            camera: crate::frame::Camera { pos: [0x1000_0000, 0, 0], axes, ..Default::default() },
            world: [0.0; 3],
            raised: false,
            direction: None,
            top: None,
        });
        {
            let mut fx = AppEffects::new(
                &mut m.race,
                &mut m.drawing,
                &mut m.branches,
                None,
                &mut m.screen,
                &mut m.doors,
                1.0 / 60.0,
            );
            fx.pos_step();
        }
        assert_eq!(m.drawing.demo.count_4b0308, 10 - 1 - 1);
        assert_eq!(m.drawing.demo.time_4a92a0, 4);
    }

    #[test]
    fn rain_center_in_tunnels_and_mouth_to_where_if_looks() {
        let root = lm24_core::game_dir::root();
        let mut seen = 0;
        for track in 1..=20 {
            let Ok(world) = lm24_engine::world::World::from_install(&root, track) else {
                continue;
            };
            let c = Race::from_world(&world, &root, "LMCAR02", 0, lm24_engine::frontend::RaceDuration::WithoutLimit);
            let Some(p) = c.path.node_track.as_ref() else {
                continue;
            };
            let mut car = c.player.car.clone();
            let n = p.centers_u.len() as i32;
            for &[lo, hi] in c.ls_tunnels.iter().filter(|t| t[1] < n) {
                for node in lo..=hi {
                    let at = |i: i32| p.centers_u[i.rem_euclid(n) as usize];
                    car.node = node;
                    car.pos = at(node).map(|v| v << 6);
                    if crate::car_light::region_bits(&p.regions, at(node)) & 0x4000 == 0 {
                        continue;
                    }
                    let (a, b) = (at(node - 2), at(node + 2));
                    let axes = |s: i32| {
                        crate::demo_camera::axes_of([0, 1, 2].map(|k| s * (a[k] - b[k])))
                    };
                    let mouth = |i: i32| Some([at(i)[0], at(i)[2]]);
                    let center = |s: i32| {
                        rain_4129f0_center(p, &c.ls_tunnels, &car, &axes(s), [7, 9])
                    };
                    assert_eq!(center(1), mouth(hi), "track {track} node {node} forwards");
                    assert_eq!(center(-1), mouth(lo), "track {track} node {node} backwards");
                    seen += 1;
                }
            }
            car.pos = [1 << 29; 3];
            assert_eq!(
                rain_4129f0_center(p, &c.ls_tunnels, &car, &[0; 9], [7, 9]),
                Some([7, 9])
            );
        }
        println!("tunnel nodes checked: {seen}");
    }

    #[test]
    fn demo_opening_camera_stays_over_grid() {
        use crate::race::{ls_car_ids, SessionGrid, FrontendGrid};
        let root = lm24_core::game_dir::root();
        let Ok(world) = lm24_engine::world::World::from_install(&root, 2) else {
            return;
        };
        let g = FrontendGrid {
            session_kind: 8,
            list: vec![1, 2, 3, 4, 5, 8, 9, 10],
            order: vec![0; 8],
            player: 0,
            rain_20e60: None,
            laps_20e48: 0,
            race_20e44: 300_000,
            test_car_20c78: false,
            targets_20a0c: lm24_engine::frontend::START_TARGETS,
            hour_and_scale: [0xc4e0, 0, 0],
            weather_20e4c: 0,
        };
        let grid = SessionGrid::from_frontend(&g, &ls_car_ids(&root)).unwrap();
        let mut race = Race::from_grid_world(
            &world,
            &root,
            "LMCAR02",
            &grid,
            lm24_engine::frontend::RaceDuration::WithoutLimit,
        );
        let scene = lm24_engine::render::Scene {
            sky: None,
            clear: None,
            fog: None,
            darkness: 0,
            drawables: Vec::new(),
            cell_colors: Vec::new(),
        };
        let mut drawing = FrameDrawing::with_data(
            scene,
            crate::drawing_binding::TrackData::from_track(&world.track, crate::drawing_binding::LOD_OMISSO),
        );
        let mut branches = BranchesInRace::new();
        branches.start(
            crate::branch_binding::RaceSession { session_kind: 8, track: 2, ..Default::default() },
            lr::opening_kind(8),
        );
        let mut screen = ScreenState::default();
        let mut doors = PendingDoors::default();
        let mut state = FrameState::from_mounting(MountingData {
            session_kind: 8,
            hour: 0,
            n_cars: race.ai.len() as i32,
            door: false,
        });
        let input = FrameInput::default();
        let (mut in_opening, mut in_demo, mut more_far) = (0, 0, 0.0f32);
        let places: Vec<i32> =
            (0..race.ai.len()).filter_map(|k| race.position_is_list_nn(k)).map(|(p, _)| p).collect();
        assert_eq!(places, (1..=race.ai.len() as i32).collect::<Vec<_>>());
        assert_eq!(race.list_4bd99c_car(0), Some(race.ai.len()), "the pole is the last one created");
        for f in 0..1000 {
            let opening;
            {
                let mut fx = AppEffects::new(
                    &mut race, &mut drawing, &mut branches, None, &mut screen, &mut doors, 1.0 / 30.0,
                );
                run_frame(&mut state, &input, &mut fx);
            }
            opening = branches.opening_camera();
            let demo = drawing.demo_output.map(|d| d.camera);
            let who = if opening.is_some() { "opening" } else if demo.is_some() { "demo" } else { "none" };
            let Some(cam) = opening.or(demo) else {
                continue;
            };
            let p = Vec3::from(crate::simulation::pos_world_position(cam.pos.map(|v| v.wrapping_shl(6))));
            let look = -Vec3::new(f32::from(cam.axes[6]), f32::from(cam.axes[7]), f32::from(cam.axes[8])).normalize_or_zero();
            let (dmin, ang) = race
                .ai
                .iter()
                .map(|c| {
                    let d = Vec3::from(c.world_position()) - p;
                    (d.length(), look.angle_between(d).to_degrees())
                })
                .fold((f32::MAX, 0.0), |a, b| if b.0 < a.0 { b } else { a });
            if opening.is_some() {
                in_opening += 1;
                more_far = more_far.max(dmin);
                let (position, nn) = race.position_is_list_nn(branches.intro1.index).expect("car of the list");
                assert_eq!(position, branches.intro1.index as i32 + 1, "the opening goes from the 1st to the last");
                assert!(nn > 0);
                let cf = drawing.camera.expect("camera of the frame");
                assert_eq!(cf.camera.pos, cam.pos.map(|v| v.wrapping_shl(6)), "f{f}");
            } else {
                in_demo += 1;
            }
            if f % 150 == 0 {
                println!(
                    "f{f} steps {} {who} demo_mode {:?} car {} pos {:?} look {:?} nearest_car {dmin:.3} E at {ang:.0} degrees",
                    race.steps,
                    drawing.demo.mode_4ad85c,
                    drawing.demo.car_4bc634,
                    p.to_array(),
                    look.to_array(),
                );
            }
        }
        println!("opening {in_opening} frames (furthest {more_far:.3} E), demo {in_demo}");
        assert!(in_opening > 0 && in_demo > 0, "the opening and then the demonstration");
        assert!(more_far < 5.0, "the opening over the grid, gave {more_far} E");
        let expected: Vec<u32> = (0..race.ai.len())
            .filter_map(|k| race.list_4bd99c_car(k))
            .map(|ci| race.opening_lines[&race.ai[ci - 1].model.to_ascii_uppercase()][0])
            .collect();
        println!("lines of the opening {:?} (expected {expected:?})", race.requested_opening_lines);
        assert!(expected.iter().all(|&f| f > 0));
        let said = &race.requested_opening_lines;
        assert!(!said.is_empty() && expected.starts_with(said), "{said:?}");
    }

    #[test]
    fn lf02_race_normal_in_original_order() {
        let mut m = world();
        let mut e = state();
        let s = wheel(&mut m, &mut e, &FrameInput::default(), |_| {});
        assert_eq!(
            m.drawing.frame_link.order,
            [
                Piece::Clock,
                Piece::Camera,
                Piece::PositionalSound,
                Piece::Present
            ]
        );
        assert_eq!(m.race.steps, 1, "1 step per SimulateCars");
        assert_eq!(m.branches.pos_call_step, 1);
        assert_eq!(m.drawing.frame, 1, "drew once");
        assert_eq!(m.drawing.frame_link.frames, 1);
        assert_eq!(s.frame_count, 1);
        assert!(m.doors.addresses.is_empty(), "{:?}", m.doors);
    }

    #[test]
    fn lf09_drawing_feeds_player_counter_fd860() {
        let mut m = world();
        let mut e = state();
        assert_eq!(m.race.player.counter_fd860, 0);
        wheel(&mut m, &mut e, &FrameInput::default(), |_| {});
        assert_eq!(m.drawing.frame, 1);
        assert_eq!(
            m.race.player.counter_fd860, 1,
            "= 0x6fd860 after drawing"
        );
        let mut e = state();
        e.pause = true;
        wheel(&mut m, &mut e, &FrameInput::default(), |_| {});
        assert_eq!(m.race.player.counter_fd860, m.drawing.frame as i32);
        assert_eq!(
            m.race.player.dat_6c1ab0, 0x100_0000,
            "without rain in the weather of the world, FUN_0042c930 gives 0x1000000"
        );
    }

    #[test]
    fn lights_key_does_not_alternate_headlight_in_pause() {
        use lm24_data::keydll::KEYBOARD_DEFAULTS as K;
        let mut m = world();
        let h = m.race.headlight_hysteresis();
        m.branches.start_headlights(lr::frame_inputs(&m.drawing.frame_link), h);
        let on = |m: &World| m.branches.car_headlight(0).unwrap().on;
        let before = on(&m);
        let with_key = |m: &mut World, pressed: bool, pause: bool| {
            let mut d = lm24_engine::input::Device::new();
            if pressed {
                d.load_key(K[6]);
            }
            m.race.player.input.device = d;
            let mut e = state();
            e.pause = pause;
            wheel(m, &mut e, &FrameInput::default(), |_| {});
        };
        with_key(&mut m, true, true);
        with_key(&mut m, false, true);
        assert_eq!(on(&m), before, "in pause the lights key toggled the headlight");
        with_key(&mut m, true, true);
        with_key(&mut m, true, false);
        assert_eq!(on(&m), before, "leaving the pause with the key held toggled it");
        with_key(&mut m, false, false);
        with_key(&mut m, true, false);
        assert_ne!(on(&m), before, "while running the lights key did not toggle");
    }

    #[test]
    fn lf02_pause_draws_without_simulate() {
        let mut m = world();
        let mut e = state();
        e.pause = true;
        wheel(&mut m, &mut e, &FrameInput::default(), |_| {});
        assert_eq!(m.race.steps, 0);
        assert_eq!(m.branches.pos_call_step, 1, "pos_step runs in pause");
        assert_eq!(m.drawing.frame, 0, "0x6fd860 stands still in pause");
        assert_eq!(
            m.drawing.frame_link.order,
            [Piece::Clock, Piece::Camera, Piece::Present]
        );
    }

    #[test]
    fn lf02_esc_pause_requests_sound_pause_and_from_commentary() {
        let mut m = world();
        let mut e = state();
        let mut i = FrameInput::default();
        i.keys[key::ESC] = true;
        let s = wheel(&mut m, &mut e, &i, |_| {});
        assert!(e.pause);
        assert_eq!(s.pause_sound, Some(true));
        assert_eq!(s.pause_commentary, Some(true));
    }

    #[test]
    fn lf02_second_esc_resumes() {
        use crate::start::FrameRequest as P;
        let mut e = state();
        let mut esc = FrameInput::default();
        esc.keys[key::ESC] = true;
        let free = FrameInput::default();
        frame(&mut e, &esc, &mut || 9);
        assert!(e.pause);
        frame(&mut e, &esc, &mut || 9);
        assert!(e.pause && !e.menu_armed_pause);
        frame(&mut e, &free, &mut || 9);
        assert!(e.pause && e.menu_armed_pause, "released in pause arms the menu");
        let l = frame(&mut e, &esc, &mut || 9);
        assert!(!e.pause && !e.armed_esc);
        assert!(l.contains(&P::PauseSound(false)) && l.contains(&P::PauseCommentary(false)));
    }

    #[test]
    fn lf02_gap_pause_without_drawn_menu() {
        use crate::start::FrameRequest as P;
        let mut e = state();
        let mut esc = FrameInput::default();
        esc.keys[key::ESC] = true;
        let free = FrameInput::default();
        let l1 = frame(&mut e, &esc, &mut || 9);
        assert!(e.pause && l1.contains(&P::PauseSound(true)));
        frame(&mut e, &free, &mut || 9);
        let l3 = frame(&mut e, &free, &mut || 9);
        assert!(e.pause);
        assert!(
            !l3.iter().any(|p| matches!(
                p,
                P::Function(0x472060) | P::Function(0x6fd7a4) | P::ShowEngineScreen(_)
            )),
            "no pause menu is asked for"
        );
    }

    #[test]
    fn lf02_fixed_camera() {
        let mut m = world();
        let mut e = state();
        e.only_drawing = true;
        let s = wheel(&mut m, &mut e, &FrameInput::default(), |_| {});
        assert_eq!(s.viewport, [(VIEWPORT_FIXED_CAMERA, 640, 480)]);
        assert_eq!(m.branches.pos_call_step, 1);
        assert_eq!(m.drawing.frame_link.order, [Piece::Present]);
        assert_eq!(m.race.steps, 0);
        assert_eq!(m.doors.addresses.get(&0x459550), Some(&1));
        assert_eq!(m.doors.addresses.get(&0x40a780), Some(&1));
        assert!(m.doors.line().unwrap().contains("0x459550"));
    }

    #[test]
    fn engine_1_5_lf02_screen() {
        let mut m = world();
        m.screen.c15dc = 1;
        m.screen.choice_6ee264 = 1;
        let mut e = state();
        e.session_kind = 3;
        e.engine_screen = true;
        let s = wheel(&mut m, &mut e, &FrameInput::default(), |fx| {
            fx.menu.key = Some(MenuKey::Low);
            fx.menu.confirmed = true;
        });
        assert_eq!(s.engine_screen, Some(3));
        assert_eq!(m.screen.counter_9fe430, 1, "0x405840 ran");
        assert_eq!(m.screen.choice_6ee264, 2);
        assert_eq!(s.pause_sound, Some(false));
        assert_eq!(s.pause_commentary, Some(false));
        assert_eq!(
            m.drawing.frame_link.order,
            [Piece::Present, Piece::Restart]
        );
        assert!(m.doors.addresses.is_empty(), "the 5 doors exist");
    }

    #[test]
    fn engine_9_11_lf02_screen_exits_to_3_4_5() {
        let mut m = world();
        let mut e = state();
        e.session_kind = 10;
        e.engine_screen = true;
        e.return_request = true;
        let s = wheel(&mut m, &mut e, &FrameInput::default(), |_| {});
        assert_eq!(s.engine_screen, Some(10));
        assert_eq!(m.screen.frame_4bc828, 1, "0x40c200 ran");
        assert_eq!(e.session_kind, 4);
        assert_eq!(
            m.drawing.frame_link.order,
            [Piece::Present, Piece::Restart]
        );
        assert_eq!(s.pause_sound, Some(false));
    }

    #[test]
    fn lf02_net_only_enters_and_flame_net() {
        let mut m = world();
        let mut e = state();
        e.session_kind = 7;
        e.wait_net = true;
        wheel(&mut m, &mut e, &FrameInput::default(), |_| {});
        assert_eq!(m.doors.pieces.get("net(GameNetLoop)"), Some(&1));
        assert!(m.drawing.frame_link.order.is_empty());
        assert_eq!(m.race.steps, 0);
    }

    #[test]
    fn lf02_kind_5_exits_from_intro_with_161_steps() {
        let mut m = world();
        let mut e = state();
        e.active_intro = true;
        e.intro_mode = 1;
        e.has_player = true;
        e.camera_kind_player = 2;
        let mut i = FrameInput::default();
        i.keys[key::ESC] = true;
        let s = wheel(&mut m, &mut e, &i, |_| {});
        assert_eq!(
            m.race.steps,
            161 + 1,
            "161 of the resume + 1 of the normal step"
        );
        assert_eq!(s.viewport, [(VIEWPORT_KIND_2, 640, 480)]);
        assert!(s.stopped_commentary && s.applied_volume);
        assert_eq!(
            m.branches.pos_call_step, 1,
            "only the normal step calls pos_step"
        );
    }

    #[test]
    fn lf02_function_without_door_logs_and_not_gap() {
        let mut m = world();
        let mut fx = AppEffects::new(
            &mut m.race,
            &mut m.drawing,
            &mut m.branches,
            None,
            &mut m.screen,
            &mut m.doors,
            0.0,
        );
        fx.call_function(0xdead_beef);
        fx.call_function(0xdead_beef);
        assert_eq!(m.doors.addresses.get(&0xdead_beef), Some(&2));
        assert_eq!(m.doors.door_total(), 2);
        assert!(m.doors.line().unwrap().contains("0xdeadbeefx2"));
    }

    #[test]
    fn race_lf02_doors_end_is_transition() {
        let mut m = world();
        m.screen.f816 = true;
        m.screen.transition_4bc80c = true;
        m.screen.window_4bd980 = -0x3b;
        let mut fx = AppEffects::new(
            &mut m.race,
            &mut m.drawing,
            &mut m.branches,
            None,
            &mut m.screen,
            &mut m.doors,
            0.0,
        );

        fx.call_function(door::LAP_END_TRANSITION);
        fx.call_function(door::RACE_END);
        assert_eq!(fx.output.pause_sound, Some(true));
        assert!(m.screen.end_9fe42c && !m.screen.f816);
        assert_eq!(m.screen.window_4bd980, -0x3c);
        assert!(!m.screen.transition_4bc80c, "closed at -0x3c");
        assert!(m.doors.addresses.is_empty());
    }

    #[test]
    fn gate_3_sound_also_is_from_opponents() {
        let mut m = world();
        m.race.ai[0].laps.pit_gate_sound = true;
        m.drawing.frame_link.cut_6fd414 = false;
        let mut fx = AppEffects::new(
            &mut m.race,
            &mut m.drawing,
            &mut m.branches,
            None,
            &mut m.screen,
            &mut m.doors,
            0.0,
        );
        fx.pit_gate();
        assert!(!fx.race.ai[0].laps.pit_gate_sound);
        assert!(!fx.branches.pit_open_menu && !fx.drawing.frame_link.cut_6fd414);
    }

    #[test]
    fn view_2_and_512_hide_car() {
        let mut m = world();
        let c = &mut m.race;
        assert!(cars_without_drawing_4135f0(c, None, false).is_empty());
        c.player.view_26e4 = 2;
        assert_eq!(cars_without_drawing_4135f0(c, None, false), vec![0]);
        assert!(cars_without_drawing_4135f0(c, None, true).is_empty(), "with 9fe42c it is drawn");
        c.player.laps.progress.state_bits = 0x40;
        assert!(cars_without_drawing_4135f0(c, None, false).is_empty(), "in the pit lane it is drawn");
        c.player.laps.progress.state_bits = 0xc0;
        assert_eq!(cars_without_drawing_4135f0(c, None, false), vec![0]);
        c.player.view_26e4 = 0;
        c.ai[0].car.far = true;
        assert_eq!(cars_without_drawing_4135f0(c, None, false), vec![1]);
    }

    #[test]
    fn gate_3_opens_pit_menu_and_40b7f0_closes() {
        let mut m = world();
        m.race.session.dat_6ea98c = 1;
        m.race.player.laps.requested_stop = true;
        m.race.player.laps.pit_gate_sound = true;
        m.branches.pit_car.closed_menu = 1;
        m.drawing.frame_link.cut_6fd414 = false;
        let mut fx = AppEffects::new(
            &mut m.race,
            &mut m.drawing,
            &mut m.branches,
            None,
            &mut m.screen,
            &mut m.doors,
            0.0,
        );
        fx.simulate_cars();
        assert!(fx.branches.pit_open_menu && fx.screen.transition_4bc80c);
        assert!(fx.drawing.frame_link.cut_6fd414, "0x47ccad: the pit gate is a camera cut");
        assert_eq!(fx.screen.window_4bd980, PIT_WINDOW_OPEN);
        assert_eq!(fx.branches.pit_car.closed_menu, 0, "0x4842b0 opens the menu (+0x1ec4 = 0)");
        let lines = fx.race.player.car_gate_hit_lines.clone();
        assert!(lines == [0x9d] || lines == [0x9f], "{lines:x?}");
        assert!(!fx.race.player.laps.requested_stop && !fx.race.player.laps.pit_gate_sound);

        fx.race.player.laps.requested_stop = true;
        fx.screen.window_4bd980 = 5;
        fx.simulate_cars();
        assert_eq!(fx.race.player.car_gate_hit_lines.len(), 1);
        assert_eq!(fx.screen.window_4bd980, 5);

        fx.screen.window_4bd980 = PIT_WINDOW_EXIT;
        for _ in 0..(-screens::FINAL_WINDOW + PIT_WINDOW_EXIT - 1) {
            fx.call_function(door::LAP_END_TRANSITION);
            assert!(fx.branches.pit_open_menu);
        }
        fx.call_function(door::LAP_END_TRANSITION);
        assert_eq!(fx.screen.window_4bd980, screens::FINAL_WINDOW);
        assert!(!fx.branches.pit_open_menu, "0x4bc80c closes at -0x3c");
    }

    #[test]
    fn gate_3_in_practice_not_line() {
        let mut m = world();
        m.race.session.dat_6ea98c = 0;
        m.race.player.laps.requested_stop = true;
        let mut fx = AppEffects::new(
            &mut m.race,
            &mut m.drawing,
            &mut m.branches,
            None,
            &mut m.screen,
            &mut m.doors,
            0.0,
        );
        fx.simulate_cars();
        assert!(fx.branches.pit_open_menu);
        assert!(fx.race.player.car_gate_hit_lines.is_empty());
    }

    #[test]
    fn dynamics_end_turns_on_frame_end() {
        let mut m = world();
        let mut e = state();
        e.counter_end = 7;
        assert!(!apply_dynamics_end(&mut e, &mut m.race));
        assert!(!e.end);
        let g = lm24_data::car_rest_dynamics::GlobalEnd {
            to_game: true,
            abandon_player: true,
            dat_4bd998: Some(1),
            dat_6eacf8: Some(-1),
        };
        m.race.session.apply(&g);
        assert!(apply_dynamics_end(&mut e, &mut m.race));
        assert!(e.end && e.arrival && e.abandoned && !e.pause);
        assert_eq!(e.counter_end, 7, "9fe430 is not touched");
        assert!(!m.race.session.frozen && m.race.session.dat_4bd998 == 0);
        let mut e1 = state();
        e1.session_kind = 1;
        let g1 = lm24_data::car_rest_dynamics::GlobalEnd {
            to_game: true,
            ..Default::default()
        };
        m.race.player.car.race_done = false;
        m.race.session.apply(&g1);
        assert!(apply_dynamics_end(&mut e1, &mut m.race));
        assert!(e1.end && !e1.arrival);
        m.race.player.car.race_done = true;
        m.race.player.car.tyre_flat = false;
        m.race.session.apply(&g1);
        apply_dynamics_end(&mut e1, &mut m.race);
        assert!(e1.arrival);
    }

    #[test]
    fn lf07_last_lap_arms_arrival_and_in_t_300_decides() {
        let mut m = world();
        let mut e = state();
        let i = FrameInput::default();
        arm_arrival(&mut e, &m.race, &mut m.branches);
        assert!(!e.end && !e.arrival, "the lap is not finished yet");
        let v = &mut m.race.player.laps;
        v.cfg.race_laps = 1;
        v.counted_laps = 2;
        v.progress.sim.lap = 2;
        v.best_lap = Some(3000);
        v.progress.lap_started = 2;
        v.began_lap_in_step = true;
        m.race.session.dat_6ea98c = e.session_kind;
        m.race.car_race_end();
        arm_arrival(&mut e, &m.race, &mut m.branches);
        assert!(e.end && e.arrival && e.counter_end == 0);
        let top6 = e.arrival_enters_in_top6;
        assert_eq!(top6, lr::enter_in_top6(&m.branches, Some(3000)));
        m.race.player.laps.best_lap = Some(1);
        assert_eq!(lr::player_best(&m.branches, &m.race).0, Some(3000));
        m.race.player.laps.best_lap = Some(3000);
        e.end = false;
        e.arrival = false;
        arm_arrival(&mut e, &m.race, &mut m.branches);
        assert!(!e.end, "armed only once per session");
        e.end = true;
        e.arrival = true;
        let mut open = false;
        for t in 0..=300 {
            let mut fx = AppEffects::new(
                &mut m.race,
                &mut m.drawing,
                &mut m.branches,
                None,
                &mut m.screen,
                &mut m.doors,
                0.0,
            );
            run_frame(&mut e, &i, &mut fx);
            open |= fx.output.open_name;
            assert!(e.automatic_driver, "t={t}");
        }
        assert_eq!(e.counter_end, 301);
        assert_eq!(e.name_request, top6);
        assert_eq!(e.engine_screen, !top6);
        assert_eq!(open, top6, "0x42d950 opens the name only if it enters the top 6");
        assert!(crate::start::arrival_screen(&e).is_some() || e.engine_screen);
    }

    #[test]
    fn cup_end_opens_results_and_exits_with_continue() {
        use crate::start::key;
        let mut m = world();
        m.screen = ScreenState::from_race();
        let mut e = state();
        e.session_kind = 2;
        m.race.session.dat_6ea98c = 2;
        m.race.finished_race = true;
        (e.end, e.arrival, e.counter_end) = (true, true, 300);
        let run_step = |m: &mut World, e: &mut FrameState, t: &[usize]| {
            let mut i = FrameInput::default();
            t.iter().for_each(|&k| i.keys[k] = true);
            let mut fx = AppEffects::new(
                &mut m.race,
                &mut m.drawing,
                &mut m.branches,
                None,
                &mut m.screen,
                &mut m.doors,
                0.0,
            );
            run_frame(e, &i, &mut fx);
            fx.output
        };
        run_step(&mut m, &mut e, &[]);
        assert!(e.engine_screen && !e.sub_replay);
        assert_eq!(m.screen.a9694, 1, "0x40e920 fixed the arrival");
        run_step(&mut m, &mut e, &[key::DIR_ARROW]);
        assert_eq!((m.screen.c15dc, m.screen.choice_6ee264), (1, 1));
        run_step(&mut m, &mut e, &[key::CONFIRM]);
        assert!(e.engine_screen && !m.screen.f816, "REPLAY ends at once");
        run_step(&mut m, &mut e, &[key::ESQ_ARROW]);
        assert_eq!(m.screen.choice_6ee264, 3);
        assert!(m.race.arrival.order_6eacf8.iter().all(Option::is_none));
        m.race.arrival.position_per_number_4a94f4.fill(1);
        assert!(run_step(&mut m, &mut e, &[key::CONFIRM]).exit_to_frontend);
        assert!(m.race.arrival.order_6eacf8[0].is_some());

        m.screen.choice_6ee264 = 2;
        e.automatic_driver = true;
        let s = run_step(&mut m, &mut e, &[key::CONFIRM]);
        assert!(s.restarted && !e.engine_screen && !e.end && !e.arrival);
        assert!(!e.automatic_driver && !m.branches.armed_arrival && m.screen.a9694 == 0);

        (e.end, e.arrival, e.abandoned, e.counter_end) = (true, true, true, 300);
        assert!(run_step(&mut m, &mut e, &[]).exit_to_frontend);
        assert!(!e.engine_screen);
    }

    #[test]
    fn cup_end_plays_replay_and_esc_goes_to_results() {
        use crate::start::key;
        let mut m = world();
        m.screen = ScreenState::from_race();
        let mut e = state();
        e.session_kind = 2;
        e.armed_esc = true;
        m.race.session.dat_6ea98c = 2;
        m.race.release_start();
        let run_step = |m: &mut World, e: &mut FrameState, esc: bool| {
            let mut i = FrameInput::default();
            i.keys[key::ESC] = esc;
            let mut fx = AppEffects::new(
                &mut m.race,
                &mut m.drawing,
                &mut m.branches,
                None,
                &mut m.screen,
                &mut m.doors,
                0.0,
            );
            run_frame(e, &i, &mut fx);
        };
        for _ in 0..40 {
            run_step(&mut m, &mut e, false);
        }
        (e.end, e.arrival, e.counter_end) = (true, true, 300);
        m.race.finished_race = true;
        run_step(&mut m, &mut e, false);
        assert!(e.sub_replay && !e.end && m.race.replay_4bc816 && !m.race.finished_race);
        for _ in 0..10 {
            run_step(&mut m, &mut e, false);
        }
        assert!(e.sub_replay && e.c68c9f4 == 10, "{}", e.c68c9f4);
        assert!(m.drawing.demo_output.is_some(), "the DemoCamera");
        run_step(&mut m, &mut e, true);
        assert!(!e.sub_replay && e.engine_screen && e.end);
        assert!(!m.race.replay_4bc816 && m.race.finished_race, "back to the finished race");
    }

    #[test]
    fn results_exit_alone_without_keys() {
        let mut m = world();
        let mut e = state();
        e.session_kind = 3;
        e.engine_screen = true;
        let i = FrameInput::default();
        let mut n = 0;
        loop {
            n += 1;
            let mut fx = AppEffects::new(
                &mut m.race,
                &mut m.drawing,
                &mut m.branches,
                None,
                &mut m.screen,
                &mut m.doors,
                0.0,
            );
            run_frame(&mut e, &i, &mut fx);
            if fx.output.exit_to_frontend || n > 3000 {
                break;
            }
        }
        assert_eq!(n, 0x709);
    }

    #[test]
    fn s7_f4_output_unmounts_one_time_and_normalizes_track() {
        let mut m = world();
        let mut e = state();
        e.exit_requested = true;
        e.track = 25; // > 0x14 -> 5
        let i = FrameInput::default();
        let run = |m: &mut World, e: &mut FrameState| {
            let mut fx = AppEffects::new(
                &mut m.race,
                &mut m.drawing,
                &mut m.branches,
                None,
                &mut m.screen,
                &mut m.doors,
                0.0,
            );
            let (_, list) = run_frame(e, &i, &mut fx);
            assert_eq!(
                list.last(),
                Some(&FrameRequest::Teardown),
                "{list:?}"
            );
            fx.output
        };
        let s1 = run(&mut m, &mut e);
        assert!(s1.teardown && s1.exit_to_frontend);
        assert!(e.unmounted && e.dirty_sky && e.state_to_zero);
        assert_eq!(e.track, 5);
        assert_eq!(s1.pause_sound, Some(true), "step 3: SoundPause(1)");
        let pieces = m.doors.pieces.clone();
        assert_eq!(pieces.get("teardown.polygons"), Some(&1), "{pieces:?}");
        let s2 = run(&mut m, &mut e);
        assert!(!s2.teardown, "idempotent: nothing to take down");
        assert_eq!(s2.pause_sound, None);
        assert_eq!(m.doors.pieces.get("teardown.polygons"), Some(&1));
        assert_eq!(e.track, 5, "the normalisation does not repeat");
    }

    #[test]
    fn s7_f4_without_output_has_no_teardown() {
        let mut m = world();
        let mut e = state();
        let mut fx = AppEffects::new(
            &mut m.race,
            &mut m.drawing,
            &mut m.branches,
            None,
            &mut m.screen,
            &mut m.doors,
            0.0,
        );
        let (_, list) = run_frame(&mut e, &FrameInput::default(), &mut fx);
        assert!(!list.contains(&FrameRequest::Teardown));
        assert!(!e.unmounted && !fx.output.teardown);
    }

    #[test]
    fn engine_screen_r9_output_changes_race_kind() {
        let mut m = world();
        m.race.change_session_kind(11);
        let mut e = state();
        e.session_kind = 11;
        let mut fx = AppEffects::new(
            &mut m.race,
            &mut m.drawing,
            &mut m.branches,
            None,
            &mut m.screen,
            &mut m.doors,
            0.0,
        );
        run_frame(&mut e, &FrameInput::default(), &mut fx);
        assert_eq!((fx.race.session.dat_6ea98c, fx.race.kind_raw_session), (11, 11));
        e.engine_screen = true;
        e.return_request = true;
        run_frame(&mut e, &FrameInput::default(), &mut fx);
        assert_eq!(e.session_kind, 5);
        assert_eq!((fx.race.session.dat_6ea98c, fx.race.kind_raw_session), (5, 5));
    }
}

/// The Bevy system in an `App` without a window.
#[cfg(test)]
mod tests_lf03 {
    use super::*;
    use crate::drawing_bevy::tests::test_scene;
    use crate::drawing_binding::{TrackData, LOD_OMISSO};
    use bevy::prelude::{App, MinimalPlugins};
    use bevy::time::TimeUpdateStrategy;
    use std::time::Duration;

    fn app_with(race: crate::race::Race, drawing: FrameDrawing, only_drawing: bool) -> App {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_secs_f32(
                1.0 / 30.0 + 1e-6,
            )))
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<crate::input::RaceMap>()
            .init_resource::<PendingDoors>()
            .init_resource::<FrameRecord>()
            .insert_resource(crate::Race(race))
            .insert_resource(drawing)
            .insert_resource(FrameState {
                has_player: true,
                n_cars: 3,
                only_drawing,
                ..FrameState::default()
            })
            .insert_resource(FrameInput::default())
            .insert_resource(ScreenState::default())
            .add_systems(bevy::prelude::Update, frame_system);
        let target = lm24_data::keydll::KEYBOARD_DEFAULTS[0];
        let key = None::<KeyCode>.or_else(|| {
            use KeyCode::*;
            [
                KeyA,
                KeyB,
                KeyC,
                KeyD,
                KeyE,
                KeyF,
                KeyG,
                KeyH,
                KeyI,
                KeyJ,
                KeyK,
                KeyL,
                KeyM,
                KeyN,
                KeyO,
                KeyP,
                KeyQ,
                KeyR,
                KeyS,
                KeyT,
                KeyU,
                KeyV,
                KeyW,
                KeyX,
                KeyY,
                KeyZ,
                ArrowUp,
                ArrowDown,
                ArrowLeft,
                ArrowRight,
                Space,
                ControlLeft,
                ShiftLeft,
            ]
            .into_iter()
            .find(|t| crate::menus::key_scancode(*t) == Some(target))
        });
        if let Some(t) = key {
            app.world_mut()
                .resource_mut::<ButtonInput<KeyCode>>()
                .press(t);
        }
        app
    }

    fn run(app: &mut App, n: u64) {
        for _ in 0..(n * 3 + 20) {
            if app.world().resource::<FrameRecord>().frames >= n {
                return;
            }
            app.update();
        }
    }

    fn empty_scene() -> lm24_engine::render::Scene {
        let mut c = test_scene();
        c.drawables.clear();
        c
    }

    fn move_and_logs(race: crate::race::Race, drawing: FrameDrawing) {
        let before = race.player.world_position();
        let mut app = app_with(race, drawing, false);
        run(&mut app, 120);
        let w = app.world();
        let reg = w.resource::<FrameRecord>();
        assert!(reg.frames >= 120, "{}", reg.frames);
        assert_eq!(reg.first_branch, Some(FrameBranch::Race));
        use FrameRequest as P;
        assert_eq!(reg.first.first(), Some(&P::Input));
        for p in [
            P::PrepareFrame,
            P::SimulateCars,
            P::PlaySound,
            P::Present,
        ] {
            assert!(reg.first.contains(&p), "missing {p:?}: {:?}", reg.first);
        }
        assert!(!reg.first.contains(&P::FixedCamera));
        let c = &w.resource::<crate::Race>().0;
        assert!(
            c.steps >= 120,
            "1 SimulateCars per frame: {}",
            c.steps
        );
        let after = c.player.world_position();
        assert!(
            (after[0] - before[0]).abs() + (after[2] - before[2]).abs() > 0.0,
            "the car advances: {before:?} -> {after:?}"
        );
        assert!(w.resource::<PendingDoors>().door_total() == 0);
    }


    #[test]
    fn lf03_120_frames_in_track02_if_installed() {
        let root = lm24_core::game_dir::root();
        if !lm24_core::game_dir::exists(&root) {
            return;
        }
        let Ok(world) = lm24_engine::world::World::from_install(&root, 2) else {
            return;
        };
        let mut c = crate::race::Race::from_world(
            &world,
            &root,
            "LMCAR02",
            2,
            lm24_engine::frontend::RaceDuration::WithoutLimit,
        );
        c.release_start();
        let d = FrameDrawing::with_data(
            empty_scene(),
            TrackData::from_track(&world.track, LOD_OMISSO),
        );
        move_and_logs(c, d);
    }

    #[test]
    fn lf03_cadence_30_steps_per_second_how_engine_step() {
        let c = crate::simulation_binding::tests::race(2);
        let d = FrameDrawing::with_data(empty_scene(), TrackData::default());
        let mut app = app_with(c, d, false);
        for _ in 0..31 {
            app.update();
        }
        let w = app.world();
        let steps = w.resource::<crate::Race>().0.steps;
        let fot = w.resource::<FrameRecord>().frames;
        assert_eq!(
            steps, fot,
            "1 simulation step per frame of the original"
        );
        assert!((28..=31).contains(&steps), "~30 Hz: {steps}");
    }

    #[test]
    fn lf03_camera_fixes_c828_goes_up_120() {
        let c = crate::simulation_binding::tests::race(2);
        let d = FrameDrawing::with_data(empty_scene(), TrackData::default());
        let mut app = app_with(c, d, true);
        run(&mut app, 120);
        let w = app.world();
        let reg = w.resource::<FrameRecord>();
        assert_eq!(reg.first_branch, Some(FrameBranch::FixedCamera));
        assert_eq!(
            w.resource::<FrameState>().c828 as u64,
            reg.frames,
            "c828 goes up by 1 per frame"
        );
        assert!(reg.frames >= 120);
        let p = w.resource::<PendingDoors>();
        assert!(p.addresses.contains_key(&0x459550), "{p:?}");
    }


    fn opening_app() -> App {
        let c = crate::simulation_binding::tests::race(2);
        let d = FrameDrawing::with_data(empty_scene(), TrackData::default());
        let mut app = app_with(c, d, false);
        {
            let mut b = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
            b.release_all();
            b.clear();
        }
        app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_secs_f32(
            1.0 / 60.0,
        )));
        app.insert_resource(RaceSession {
            session_kind: 5,
            track: 2,
            driver_name: [0; 16],
            rec_base: 0,
            rec_class: Some(0),
        });
        app.world_mut()
            .resource_mut::<FrameState>()
            .session_kind = 5;
        app
    }

    #[test]
    fn lap_count_30_clock_per_second_in_practice() {
        for hz in [30.0f32, 60.0, 75.0, 144.0, 240.0] {
            let c = crate::simulation_binding::tests::race(2);
            let d = FrameDrawing::with_data(empty_scene(), TrackData::default());
            let mut app = app_with(c, d, false);
            {
                let mut b = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
                b.release_all();
                b.clear();
            }
            app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_secs_f32(1.0 / hz)));
            app.insert_resource(RaceSession {
                session_kind: 0,
                track: 2,
                driver_name: [0; 16],
                rec_base: 0,
                rec_class: Some(0),
            });
            app.world_mut().resource_mut::<FrameState>().session_kind = 0;
            app.update();
            let mut n = 0;
            while app.world().resource::<BranchesInRace>().running_intro() && n < 10_000 {
                app.update();
                n += 1;
            }
            app.world_mut().resource_mut::<crate::Race>().0.release_start();
            let count = |app: &App| {
                let v = &app.world().resource::<crate::Race>().0.player.laps;
                (v.counted_steps as i64, i64::from(v.clock_2540))
            };
            for _ in 0..(hz * 4.0) as u32 {
                app.update();
            }
            let before = count(&app);
            for _ in 0..(hz * 10.0) as u32 {
                app.update();
            }
            let after = count(&app);
            println!("{hz} Hz: lap +{}, 2540 +{}", after.0 - before.0, after.1 - before.1);
            assert!((after.0 - before.0 - 300).abs() <= 1, "{hz} Hz: {}", after.0 - before.0);
            assert!((after.1 - before.1 - 300).abs() <= 1, "{hz} Hz: {}", after.1 - before.1);
        }
        assert_eq!(crate::race_hud::time_41a060(300, 2), "0:10.00");
        for le_mans in [7, 17, 27] {
            assert_eq!(crate::race_hud::time_41a060(300, le_mans), "0:18.96");
        }
    }

    #[test]
    fn practice_restart_repeats_orbit_in_system() {
        let c = crate::simulation_binding::tests::race(2);
        let d = FrameDrawing::with_data(empty_scene(), TrackData::default());
        let mut app = app_with(c, d, false);
        {
            let mut b = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
            b.release_all();
            b.clear();
        }
        app.insert_resource(RaceSession {
            session_kind: 0,
            track: 2,
            driver_name: [0; 16],
            rec_base: 0,
            rec_class: Some(0),
        });
        app.world_mut()
            .resource_mut::<FrameState>()
            .session_kind = 0;
        app.update();
        assert_eq!(app.world().resource::<BranchesInRace>().opening, 2);
        let mut n = 0;
        while app.world().resource::<BranchesInRace>().running_intro() && n < 400 {
            app.update();
            n += 1;
        }
        assert!(!app.world().resource::<BranchesInRace>().running_intro(), "1st orbit");
        app.world_mut().resource_mut::<crate::Race>().0.release_start();
        for _ in 0..10 {
            app.update();
        }
        {
            let mut e = app.world_mut().resource_mut::<FrameState>();
            e.exit_menu = true;
            e.menu_sel = 0;
        }
        app.world_mut().resource_mut::<FrameInput>().keys[crate::start::key::CONFIRM] = true;
        app.update();
        app.world_mut().resource_mut::<FrameInput>().keys[crate::start::key::CONFIRM] = false;
        let r = app.world().resource::<BranchesInRace>();
        println!("after the restart: restarts {}, running {}", r.restarts, r.running_intro());
        assert_eq!(r.restarts, 1, "0x4668a0 reached restart_opening");
        let mut frames = 0;
        let mut released_cedo = false;
        while app.world().resource::<BranchesInRace>().running_intro() && frames < 400 {
            released_cedo |= app.world().resource::<crate::Race>().0.released_start();
            app.update();
            frames += 1;
        }
        println!("orbit of the restart: {frames} cycles");
        assert!(frames > 60, "the orbit ran again ({frames} cycles)");
        assert!(!released_cedo, "the grid stayed locked during the orbit");
    }

    fn cycles_without_step(app: &App) -> u64 {
        app.world()
            .resource::<FrameRecord>()
            .cycles_without_step
    }

    #[test]
    fn lf06_cause_clock_30hz_has_cycles_without_step_60hz() {
        let mut r = lm24_core::fixed_timestep::FixedStepper::new();
        let n: Vec<u32> = (0..6).map(|_| r.advance(1.0 / 60.0)).collect();
        assert!(n.contains(&0) && n.contains(&1), "{n:?}");
    }

    #[test]
    fn opening_lf06_kind_follows_original() {
        for t in [0, 1, 2, 9, 10, 11] {
            assert_eq!(lr::opening_kind(t), 2, "type {t}");
        }
        for t in [3, 4, 5, 7, 8, 12] {
            assert_eq!(lr::opening_kind(t), 1, "type {t}");
        }
    }

    #[test]
    fn lf06_key_in_a_cycle_without_step_skips_opening() {
        let mut app = opening_app();
        app.update();
        {
            let r = app.world().resource::<BranchesInRace>();
            assert_eq!(r.opening, 1);
            assert!(r.running_intro());
        }
        let mut seen = false;
        for _ in 0..6 {
            let a = cycles_without_step(&app);
            app.update();
            if cycles_without_step(&app) > a {
                seen = true;
                break;
            }
        }
        assert!(seen, "there was never a cycle without a step");
        app.update();
        assert!(app
            .world()
            .resource::<FrameRecord>()
            .last
            .contains(&FrameRequest::Function(0x40ddc0)));
        assert!(app.world().resource::<BranchesInRace>().running_intro());
        let a = cycles_without_step(&app);
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::Enter);
        app.update();
        assert!(cycles_without_step(&app) > a, "premise: cycle without a step");
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .clear();
        app.update();
        app.update();
        assert!(
            !app.world().resource::<BranchesInRace>().running_intro(),
            "the key was lost: the opening goes on"
        );
        assert!(app.world().resource::<crate::Race>().0.steps >= 161);
    }

    #[test]
    fn s7_f4_system_output_requests_return_one_time() {
        let c = crate::simulation_binding::tests::race(2);
        let d = FrameDrawing::with_data(empty_scene(), TrackData::default());
        let mut app = app_with(c, d, false);
        app.insert_resource(RaceSession {
            session_kind: 5,
            track: 25,
            driver_name: [0; 16],
            rec_base: 0,
            rec_class: Some(0),
        });
        app.world_mut()
            .resource_mut::<FrameState>()
            .exit_requested = true;
        for _ in 0..12 {
            app.update();
        }
        let w = app.world();
        let e = w.resource::<FrameState>();
        assert!(e.unmounted && e.dirty_sky, "{e:?}");
        assert_eq!(e.track, 5);
        let reg = w.resource::<FrameRecord>();
        assert!(reg.frames >= 2, "there were frames after the exit");
        assert_eq!(reg.requested_outputs, 1, "the teardown and the transition: once");
    }

    #[test]
    fn lf03_net_is_in_op_logged() {
        let c = crate::simulation_binding::tests::race(1);
        let d = FrameDrawing::with_data(empty_scene(), TrackData::default());
        let mut app = app_with(c, d, false);
        app.world_mut()
            .resource_mut::<FrameState>()
            .session_kind = 7;
        app.world_mut()
            .resource_mut::<FrameState>()
            .wait_net = true;
        run(&mut app, 3);
        let reg = app.world().resource::<FrameRecord>();
        assert_eq!(reg.first_branch, Some(FrameBranch::Net));
        assert!(reg.nets >= 3);
        assert!(app.world().resource::<crate::Race>().0.steps <= 1);
    }
}
