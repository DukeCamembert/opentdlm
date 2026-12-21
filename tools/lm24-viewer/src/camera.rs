//! **The viewer camera**: orbits a focus (the whole track or the car).
//!
//! - right (or middle) button and drag → turn and tilt;
//! - mouse wheel → zoom in / out;
//! - `W A S D` → move the focus over the ground, `Space` / `Ctrl` → up / down, `Shift` → faster;
//! - arrow keys → turn and tilt; `R` → reset the view.
//!
//! The view is reset when the track changes, not when the car, the sky or the darkness change.
//!
//! The **orbit** (button on the left panel) turns the camera around the car by itself, at the chosen
//! speed; the mouse and the keys still change the distance and the tilt.
//!
//! The mouse and the keys only count when egui does not want them (over a panel, or typing). The
//! 3D camera is the one `lm24_render_bevy::draw` creates; here only its `Transform` and its
//! `viewport` (the free area between the panels) are changed.

use bevy::camera::Viewport;
use bevy::input::mouse::{AccumulatedMouseMotion, AccumulatedMouseScroll, MouseScrollUnit};
use bevy::prelude::*;
use bevy::window::PrimaryWindow;
use bevy_egui::input::{egui_wants_any_keyboard_input, egui_wants_any_pointer_input};

use crate::scene::UiOverlayCamera;
use crate::state::State;

/// The orbit view.
#[derive(Resource, Debug, Clone, Copy)]
pub struct View {
    pub focus: Vec3,
    pub azimuth: f32,
    pub elevation: f32,
    pub distance: f32,
    /// The scene radius (gives the speed and the limits).
    pub radius: f32,
}

impl Default for View {
    fn default() -> Self {
        Self {
            focus: Vec3::ZERO,
            azimuth: 0.8,
            elevation: 0.6,
            distance: 10.0,
            radius: 10.0,
        }
    }
}

/// The free screen area (between the egui panels), in logical pixels.
#[derive(Resource, Debug, Clone, Copy, Default)]
pub struct FreeArea {
    pub left: f32,
    pub right: f32,
    pub top: f32,
    pub bottom: f32,
}

/// The automatic orbit: the camera turns around the focus at `degrees_per_second` (negative = the
/// other way).
#[derive(Resource, Debug, Clone, Copy)]
pub struct Orbit {
    pub on: bool,
    pub degrees_per_second: f32,
}

impl Default for Orbit {
    fn default() -> Self {
        Self { on: false, degrees_per_second: 20.0 }
    }
}

/// Turns the view while the orbit is on. When it is switched on, the focus goes to the car (if any).
pub fn orbit(
    orbit: Res<Orbit>,
    state: Res<State>,
    time: Res<Time>,
    mut view: ResMut<View>,
    mut was_on: Local<bool>,
) {
    if orbit.on && !*was_on {
        if let Some(p) = state.info.as_ref().and_then(|i| i.car_at) {
            view.focus = p;
        }
    }
    *was_on = orbit.on;
    if orbit.on {
        view.azimuth += orbit.degrees_per_second.to_radians() * time.delta_secs();
    }
}

/// Asks for the view to be reset (after building another track, or with `R`).
#[derive(Resource, Debug, Clone, Copy, Default)]
pub struct ResetView(pub bool);

impl View {
    /// The starting view for the built scene: the car seen from behind and above, or the whole
    /// track from afar.
    pub fn for_state(state: &State) -> Option<Self> {
        let info = state.info.as_ref()?;
        Some(match info.car_at {
            Some(p) => Self {
                focus: p,
                // Behind the car: local `z` is the front, the camera sits at `−z`.
                azimuth: info.heading + std::f32::consts::PI,
                elevation: 0.35,
                distance: 1.2,
                radius: 2.0,
            },
            None => Self {
                focus: info.center,
                azimuth: 0.8,
                elevation: 0.7,
                distance: info.radius * 1.6,
                radius: info.radius,
            },
        })
    }

    /// The camera position.
    pub fn eye(&self) -> Vec3 {
        let (sa, ca) = self.azimuth.sin_cos();
        let (se, ce) = self.elevation.sin_cos();
        self.focus + Vec3::new(sa * ce, se, ca * ce) * self.distance
    }
}

/// Resets the view when another track has just been built (`scene::rebuild` asks) or with `R`.
pub fn reset(state: Res<State>, mut requested: ResMut<ResetView>, mut view: ResMut<View>) {
    if !requested.0 {
        return;
    }
    requested.0 = false;
    if let Some(v) = View::for_state(&state) {
        *view = v;
    }
}

/// The mouse: dragging with the right (or middle) button turns; the wheel zooms.
pub fn mouse(
    buttons: Res<ButtonInput<MouseButton>>,
    motion: Res<AccumulatedMouseMotion>,
    wheel: Res<AccumulatedMouseScroll>,
    mut view: ResMut<View>,
) {
    if buttons.pressed(MouseButton::Right) || buttons.pressed(MouseButton::Middle) {
        let d = motion.delta;
        view.azimuth -= d.x * 0.005;
        view.elevation = (view.elevation + d.y * 0.005).clamp(-1.5, 1.5);
    }
    let steps = match wheel.unit {
        MouseScrollUnit::Line => wheel.delta.y,
        MouseScrollUnit::Pixel => wheel.delta.y / 40.0,
    };
    if steps != 0.0 {
        let min = view.radius * 0.005;
        view.distance = (view.distance * 0.88f32.powf(steps)).clamp(min, view.radius * 20.0);
    }
}

/// The camera keys.
pub fn keys(
    keys: Res<ButtonInput<KeyCode>>,
    time: Res<Time>,
    mut view: ResMut<View>,
    mut reset: ResMut<ResetView>,
) {
    let dt = time.delta_secs();
    let fast = if keys.pressed(KeyCode::ShiftLeft) || keys.pressed(KeyCode::ShiftRight) {
        4.0
    } else {
        1.0
    };
    let turn = 1.6 * dt;
    if keys.pressed(KeyCode::ArrowLeft) {
        view.azimuth += turn;
    }
    if keys.pressed(KeyCode::ArrowRight) {
        view.azimuth -= turn;
    }
    if keys.pressed(KeyCode::ArrowUp) {
        view.elevation = (view.elevation + turn).min(1.5);
    }
    if keys.pressed(KeyCode::ArrowDown) {
        view.elevation = (view.elevation - turn).max(-1.5);
    }
    // Move over the ground, relative to where the camera looks.
    let (sa, ca) = view.azimuth.sin_cos();
    let forward = -Vec3::new(sa, 0.0, ca);
    let side = Vec3::new(ca, 0.0, -sa);
    let step = view.distance.max(view.radius * 0.02) * 0.8 * dt * fast;
    let mut d = Vec3::ZERO;
    if keys.pressed(KeyCode::KeyW) {
        d += forward;
    }
    if keys.pressed(KeyCode::KeyS) {
        d -= forward;
    }
    if keys.pressed(KeyCode::KeyD) {
        d += side;
    }
    if keys.pressed(KeyCode::KeyA) {
        d -= side;
    }
    if keys.pressed(KeyCode::Space) {
        d += Vec3::Y;
    }
    if keys.pressed(KeyCode::ControlLeft) || keys.pressed(KeyCode::ControlRight) {
        d -= Vec3::Y;
    }
    view.focus += d * step;
    if keys.just_pressed(KeyCode::KeyR) {
        reset.0 = true;
    }
}

/// Applies the view to the 3D camera and fits it into the free area between the panels.
pub fn apply(
    view: Res<View>,
    area: Res<FreeArea>,
    window: Single<&Window, With<PrimaryWindow>>,
    mut cameras: Query<(&mut Transform, &mut Camera), (With<Camera3d>, Without<UiOverlayCamera>, Without<lm24_render_bevy::LayerCamera>)>,
) {
    let scale = window.scale_factor();
    let (w, h) = (window.physical_width(), window.physical_height());
    let x0 = (area.left * scale) as u32;
    let y0 = (area.top * scale) as u32;
    let x1 = w.saturating_sub((area.right * scale) as u32);
    let y1 = h.saturating_sub((area.bottom * scale) as u32);
    let viewport = (x1 > x0 + 8 && y1 > y0 + 8).then(|| Viewport {
        physical_position: UVec2::new(x0, y0),
        physical_size: UVec2::new(x1 - x0, y1 - y0),
        ..default()
    });
    for (mut t, mut c) in &mut cameras {
        *t = Transform::from_translation(view.eye()).looking_at(view.focus, Vec3::Y);
        c.viewport = viewport.clone();
    }
}

/// The camera systems (the mouse and the keys only when egui does not want them).
pub fn register(app: &mut App) {
    app.init_resource::<View>()
        .init_resource::<FreeArea>()
        .init_resource::<ResetView>()
        .init_resource::<Orbit>()
        .add_systems(
            Update,
            (
                reset,
                orbit,
                mouse.run_if(not(egui_wants_any_pointer_input)),
                keys.run_if(not(egui_wants_any_keyboard_input)),
                apply,
            )
                .chain()
                .after(crate::scene::rebuild),
        );
}
