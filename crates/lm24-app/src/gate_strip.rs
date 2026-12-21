//! The chequered strip of the next gate (`FUN_00416240`).
//!
//! In every race frame the original draws a strip of black and white squares hanging over the track
//! at the next gate (`DAT_004bc7e0[DAT_009fd700]`), half transparent and waving. It is called by
//! `FUN_004031c0` (the `DAT_006fd7ac` hook), only in modes `0x6ea98c` 0 and 1.

use bevy::prelude::*;

/// The columns of the strip (`a = 0..=0x11`).
pub const COLUMNS: i32 = 18;
/// The rows of the strip (`b = 10..=0xf`).
pub const LINES: std::ops::Range<i32> = 10..16;
/// The height of the 1st row above the edge (`0x3e8`), in u.
pub const BASE_HEIGHT: i32 = 1000;
/// The height of each row (`0x64`), in u.
pub const LINE_HEIGHT: i32 = 100;
/// The maximum alpha (`0x40`, out of 255).
pub const MAXIMUM_ALPHA: i32 = 0x40;
/// Up to this distance (`max(|Δx|, |Δz|)`, u) the alpha is the maximum.
pub const FULL_DISTANCE: i32 = 0x8000;
/// Beyond this (u) `FUN_00415dd0` does not draw the cell.
pub const CROP_LIMIT: i32 = 0x10000;
/// `DAT_004a497c`: the number of gates that `9fd700` goes through.
pub const GATE_MODULE: usize = 3;

/// `0x4b619a[i & 0xfff]` (Q12).
fn sine(i: i32) -> i32 {
    lm24_data::cos::sin_exact_q12((i & 0xfff) as usize) as i32
}

/// The vertex `(a, b)` of the strip, in absolute u.
pub fn vertex(l: [i32; 3], r: [i32; 3], a: i32, b: i32, height: i32, t: i32) -> [i32; 3] {
    let (dx, dy, dz) = (r[0] - l[0], r[1] - l[1], r[2] - l[2]);
    let s = sine(((t & 15) + a + b) << 8);
    [
        l[0] + ((a * dx) >> 4) + (((dz >> 4) * s) >> 12),
        l[1] + ((a * dy) >> 4) + height,
        l[2] + ((a * dz) >> 4) - (((dx >> 4) * s) >> 12),
    ]
}

/// The alpha (0..=64) of a cell with the corner `p`, seen from `eye` (u).
pub fn alpha(p: [i32; 3], eye: [i32; 3]) -> i32 {
    let m = (p[0] - eye[0]).abs().max((p[2] - eye[2]).abs());
    (MAXIMUM_ALPHA - ((m - FULL_DISTANCE) >> 7)).clamp(0, MAXIMUM_ALPHA)
}

/// A cell of the strip: the 4 corners `(a,b)`, `(a+1,b)`, `(a,b+1)`, `(a+1,b+1)` in u.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Cell {
    pub corners: [[i32; 3]; 4],
    pub white: bool,
    pub alpha: u8,
}

/// The visible cells of the strip between the edges `l` and `r` (u), with the eye `eye` (u) and the
/// step counter.
pub fn cells(l: [i32; 3], r: [i32; 3], eye: [i32; 3], t: i32) -> Vec<Cell> {
    let mut out = Vec::new();
    for a in 0..COLUMNS {
        let mut height = BASE_HEIGHT;
        for b in LINES {
            let v0 = vertex(l, r, a, b, height, t);
            let v1 = vertex(l, r, a + 1, b, height, t);
            let v2 = vertex(l, r, a, b + 1, height + LINE_HEIGHT, t);
            let v3 = vertex(l, r, a + 1, b + 1, height + LINE_HEIGHT, t);
            height += LINE_HEIGHT;
            let far = (v3[0] - eye[0]).abs() > CROP_LIMIT
                || (v3[2] - eye[2]).abs() > CROP_LIMIT;
            let n = alpha(v3, eye);
            if far || n == 0 {
                continue;
            }
            out.push(Cell {
                corners: [v0, v1, v2, v3],
                white: (((b >> 1) & 1) + (a >> 1)) & 1 == 0,
                alpha: n as u8,
            });
        }
    }
    out
}

/// `DAT_009fd700` (the index of the gate with the strip), following the player's crossings as the
/// original does.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NextGate {
    /// `None` = this mode does not draw the strip.
    pub gate: Option<usize>,
    /// The flags `+0x208d/e` (gate 1/2 already passed in this lap).
    passed: [bool; 3],
}

impl NextGate {
    /// The value at the start of the session (`FUN_00425b50` in mode 0: `9fd700 = 1`).
    pub fn start(mode: i32) -> Self {
        NextGate {
            gate: (mode == 0).then_some(1),
            passed: [false; 3],
        }
    }

    /// A crossing of gate `k` in the direction `sense` (`+1` forwards).
    pub fn crossing(&mut self, k: usize, sense: i32) {
        if self.gate.is_none() || sense <= 0 {
            return;
        }
        match k {
            // New lap (`+0x253c` goes up): `9fd700 = 1 % 3` in mode 0.
            0 => {
                self.passed = [false; 3];
                self.gate = Some(1 % GATE_MODULE);
            }
            // Gate 1/2 for the 1st time in this lap, with a record (in Practice there always is
            // one).
            1 | 2 if !self.passed[k] => {
                self.passed[k] = true;
                self.gate = Some((k + 1) % GATE_MODULE);
            }
            _ => {}
        }
    }
}

/// The node of the strip: `gate − 1`, wrapping around (`+ DAT_006c1ab4[1]`).
pub fn strip_node(gate_node: i32, n_nodes: usize) -> Option<usize> {
    if n_nodes == 0 {
        return None;
    }
    let n = n_nodes as i32;
    Some((gate_node - 1).rem_euclid(n) as usize)
}

/// The mesh of the cells (positions in E = u/4096, vertex colours with alpha).
pub fn mesh(cells: &[Cell]) -> Mesh {
    use bevy::render::mesh::{Indices, PrimitiveTopology};
    let mut pos = Vec::with_capacity(cells.len() * 4);
    let mut color = Vec::with_capacity(cells.len() * 4);
    let mut idx = Vec::with_capacity(cells.len() * 6);
    for c in cells {
        let base = pos.len() as u32;
        let k = if c.white { 1.0 } else { 0.0 };
        let a = f32::from(c.alpha) / 255.0;
        for p in c.corners {
            pos.push([p[0] as f32 / 4096.0, p[1] as f32 / 4096.0, p[2] as f32 / 4096.0]);
            color.push([k, k, k, a]);
        }
        idx.extend_from_slice(&[base, base + 1, base + 3, base, base + 3, base + 2]);
    }
    let mut m = Mesh::new(
        PrimitiveTopology::TriangleList,
        bevy::asset::RenderAssetUsages::default(),
    );
    m.insert_attribute(Mesh::ATTRIBUTE_NORMAL, vec![[0.0, 1.0, 0.0]; pos.len()]);
    m.insert_attribute(Mesh::ATTRIBUTE_POSITION, pos);
    m.insert_attribute(Mesh::ATTRIBUTE_COLOR, color);
    m.insert_indices(Indices::U32(idx));
    m
}

/// The state of the system: the entity, the mesh and `9fd700`.
#[derive(Default)]
pub struct StripState {
    entity: Option<(Entity, Handle<Mesh>)>,
    next: NextGate,
    read: usize,
    last_step: u64,
    started: bool,
    logged: Option<usize>,
}

#[derive(Component)]
pub struct GateStrip;

/// Draws the strip of the next gate (a single object, rebuilt every frame).
pub fn draw_strip(
    mut commands: Commands,
    race: Option<Res<crate::Race>>,
    session: Option<Res<crate::branch_binding::RaceSession>>,
    camera: Query<&GlobalTransform, lm24_render_bevy::MainCamera>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut state: Local<StripState>,
) {
    // No race (back in the menus): the entity was deleted; drop it and start again in the next
    // race.
    let Some(race) = race else {
        if let Some((e, _)) = state.entity.take() {
            commands.entity(e).try_despawn();
        }
        state.started = false;
        state.logged = None;
        return;
    };
    let (entity, mesh_h) = state
        .entity
        .get_or_insert_with(|| {
            let h = meshes.add(mesh(&[]));
            let m = materials.add(StandardMaterial {
                base_color: Color::WHITE,
                unlit: true,
                cull_mode: None,
                alpha_mode: AlphaMode::Blend,
                ..default()
            });
            let e = commands
                .spawn((
                    GateStrip,
                    Mesh3d(h.clone()),
                    MeshMaterial3d(m),
                    Transform::default(),
                    Visibility::Hidden,
                ))
                .id();
            (e, h)
        })
        .clone();
    // `try_insert`: in the frame of the return to the menus the entity may already be deleted.
    let hide = |commands: &mut Commands| {
        commands.entity(entity).try_insert(Visibility::Hidden);
    };
    let mode = session.as_deref().map_or(0, |s| s.session_kind);
    let c = &race.0;
    let laps = &c.player.laps;
    // Restart: `FUN_00425b50` sets `9fd700 = 1` again.
    if !state.started || c.steps < state.last_step || laps.crossings.len() < state.read
    {
        state.started = true;
        state.next = NextGate::start(mode);
        state.read = 0;
    }
    state.last_step = c.steps;
    let read = state.read;
    for &(k, s) in laps.crossings.get(read..).unwrap_or(&[]) {
        state.next.crossing(k, s);
    }
    state.read = laps.crossings.len();
    // Type 1: `9fd700` is that of the Time Attack bonuses.
    if mode == 1 {
        state.next.gate = usize::try_from(c.session.dat_9fd700).ok();
    }
    let (Some(index), Some(pn), Ok(cam)) =
        (state.next.gate, laps.node_track.as_ref(), camera.single())
    else {
        return hide(&mut commands);
    };
    let Some(node) = laps
        .gates
        .gates
        .nodes
        .get(index)
        .and_then(|&g| strip_node(g, pn.nodes.len()))
        .and_then(|i| pn.nodes.get(i))
    else {
        return hide(&mut commands);
    };
    if state.logged != Some(index) {
        state.logged = Some(index);
        println!(
            "gate strip: gate {index} (node {}), edges {:?} u",
            laps.gates.gates.nodes[index],
            node.edges.map(|p| p.map(|v| v >> 6))
        );
    }
    let [l, r] = node.edges.map(|p| p.map(|v| v >> 6));
    let o = cam.translation() * 4096.0;
    let eye = [o.x as i32, o.y as i32, o.z as i32];
    let t = (c.steps & 15) as i32;
    let cs = cells(l, r, eye, t);
    if cs.is_empty() {
        return hide(&mut commands);
    }
    if let Some(mut m) = meshes.get_mut(&mesh_h) {
        *m = mesh(&cs);
    }
    commands.entity(entity).try_insert(Visibility::Inherited);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strip_has_18_per_6_cells_to_near() {
        let l = [0, 0, 0];
        let r = [3200, 0, 0];
        let cs = cells(l, r, [1600, 0, -2000], 0);
        assert_eq!(cs.len(), 18 * 6);
        assert!(cs.iter().all(|c| c.alpha == 64));
    }

    #[test]
    fn the_1000_1600_lines_gap_above_edge() {
        let l = [0, 500, 0];
        let r = [3200, 500, 0];
        let cs = cells(l, r, [0, 0, 0], 0);
        let ys: Vec<i32> = cs.iter().flat_map(|c| c.corners.map(|p| p[1])).collect();
        assert_eq!(*ys.iter().min().unwrap(), 1500);
        assert_eq!(*ys.iter().max().unwrap(), 2100);
    }

    #[test]
    fn column_17_passes_edge_in_two_sixteen_grandparents() {
        let l = [0, 0, 0];
        let r = [1600, 0, 0];
        assert_eq!(vertex(l, r, 18, 10, 1000, 0)[0], 1800);
        assert_eq!(vertex(l, r, 16, 10, 1000, 0)[0], 1600);
    }

    #[test]
    fn wave_exits_perpendicular_with_amplitude_of_one_cell() {
        let l = [0, 0, 0];
        let r = [1600, 0, 0];
        let v = vertex(l, r, 0, 4, 1000, 0);
        assert_eq!(v[2], -100);
        assert_eq!(v[0], 0);
        assert_eq!(vertex(l, r, 0, 0, 1000, 4)[2], -100);
        assert_eq!(vertex(l, r, 0, 0, 1000, 0)[2], 0);
    }

    #[test]
    fn alpha_some_between_32768_is_40960() {
        assert_eq!(alpha([0x8000, 0, 0], [0, 0, 0]), 64);
        assert_eq!(alpha([0x8000 + 128 * 32, 0, 0], [0, 0, 0]), 32);
        assert_eq!(alpha([0, 0, -40960], [0, 0, 0]), 0);
    }

    #[test]
    fn checker_is_from_2_per_2() {
        let cs = cells([0, 0, 0], [3200, 0, 0], [0, 0, 0], 0);
        assert!(!cs[0].white);
        assert!(!cs[6 * 1].white); // a = 1, b = 10
        assert!(cs[6 * 2].white); // a = 2, b = 10
        assert!(cs[2].white); // a = 0, b = 12
    }

    #[test]
    fn in_practice_strip_follows_1_2_0_1() {
        let mut p = NextGate::start(0);
        assert_eq!(p.gate, Some(1));
        p.crossing(0, 1);
        assert_eq!(p.gate, Some(1));
        p.crossing(1, 1);
        assert_eq!(p.gate, Some(2));
        p.crossing(1, 1);
        assert_eq!(p.gate, Some(2));
        p.crossing(2, 1);
        assert_eq!(p.gate, Some(0));
        p.crossing(2, -1);
        assert_eq!(p.gate, Some(0));
        p.crossing(0, 1);
        assert_eq!(p.gate, Some(1));
    }

    #[test]
    fn other_modes_do_not_draw() {
        assert_eq!(NextGate::start(5).gate, None);
        assert_eq!(NextGate::start(1).gate, None);
    }

    #[test]
    fn strip_node_and_previous_to_gate() {
        assert_eq!(strip_node(86, 341), Some(85));
        assert_eq!(strip_node(0, 341), Some(340));
    }
}
