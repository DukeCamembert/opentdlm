
use lm24_data::race_drawing::{
    environment_layer_runs, RAIN_DROPS,
    RAIN_GRID_STEP_PER_DEFAULT,
};

/// A screen splash of table `0x706820` (0x1c B). It is not a streak: the streaks are the lines of
/// the grid.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Drop {
    /// `+0x00`: TTL (`rand(5)+2` = 2..6); `-1` = free.
    pub ttl: i32,
    /// `+0x04`: age (0 at birth, `++` per frame).
    pub age: i32,
    /// `+0x08`/`+0x0c`: centre on screen (px).
    pub x: i32,
    pub y: i32,
    /// `+0x10`: amplitude `rand(20)`.
    pub amplitude: i32,
    /// `+0x14`: the current half diagonal `amp*(ttl-age)/ttl`.
    pub deviation: i32,
    /// `+0x18..0x1a`: grey `rand(0x80)+0x40` (alpha 0 at the vertices).
    pub color: u8,
}

impl Default for Drop {
    fn default() -> Self {
        Drop {
            ttl: -1,
            age: 0,
            x: 0,
            y: 0,
            amplitude: 0,
            deviation: 0,
            color: 0,
        }
    }
}

impl Drop {
    pub fn live(&self) -> bool {
        self.ttl != -1
    }
}

/// The state of the rain.
#[derive(Clone, Debug)]
pub struct Rain {
    /// `0x706268` (column `R` of `WCOND`).
    pub on: bool,
    /// `0x706260`: the step of the grid (`u`): 200/250/500 by class, or the *RainDensity* of the
    /// list.
    pub density: i32,
    /// `0x6eae14` (0..3): how many splashes are born.
    pub class: u8,
    /// `0x6eae00 == 3` (storm) chooses the sound id.
    pub storm: bool,
    /// `0x706784`, the hash counter (once per call with the layer running, not paused/stopped).
    pub counter: i32,
    /// `0x706255` (pause) and `0x706254` (stopped): they only block births/splashes/counter.
    pub pause: bool,
    pub stopped: bool,
    /// `0x6fd424 & 0xc000 != 0` (camera in regions 14/15): no splashes are born.
    pub camera_inside: bool,
    /// `0x6fd414 != 0`: the hash branch without the linear terms.
    pub camera_moved: bool,
    /// The world box of the grid `[min_x, max_x, min_z, max_z]` ([`rain_box`]).
    pub box_: [i32; 4],
    /// The boxes `[x0, x1, z0, z1]` of regions 14 and 15 of the `.trk` (under a roof): no streaks.
    pub covered: Vec<[i32; 4]>,
    /// Width/height of the screen (px) for the splashes.
    pub screen: [i32; 2],
    /// `0x706820`, 256 fixed records.
    pub drops: [Drop; RAIN_DROPS],
}

impl Default for Rain {
    fn default() -> Self {
        Rain {
            on: false,
            density: RAIN_GRID_STEP_PER_DEFAULT as i32,
            class: 3,
            storm: false,
            counter: 0,
            pause: false,
            stopped: false,
            camera_inside: false,
            camera_moved: false,
            box_: [0; 4],
            covered: Vec::new(),
            screen: [640, 480],
            drops: [Drop::default(); RAIN_DROPS],
        }
    }
}

/// The reach of the rain grid in front of the camera (`0x70677c`).
pub const RAIN_RANGE: f32 = 5000.0;

/// The box of the grid (`0x45b6a0..0x45b940`): the one around the centre (`0x70626c/274`) and the
/// two points ahead.
pub fn rain_box(center: [i32; 2], front: [f32; 2], this_step: i32) -> [i32; 4] {
    let [cx, cz] = center.map(|v| v as f32);
    let k = std::f32::consts::FRAC_1_SQRT_2 * RAIN_RANGE;
    let (s, d) = ((front[0] + front[1]) * k, (front[0] - front[1]) * k);
    let (x, z) = ([cx, cx + d, cx + s], [cz, cz + s, cz - d]);
    let side = |v: [f32; 3], f: fn(f32, f32) -> f32| {
        grid_ancora(f(f(v[0], v[1]), v[2]) as i32, this_step.max(1))
    };
    [side(x, f32::min), side(x, f32::max), side(z, f32::min), side(z, f32::max)]
}
/// The height offset between the ends of the streak (`0x70676c`).
pub const STREAK_HEIGHT: i32 = 500;
/// The period of the hash (`0x706780`).
const P_HASH: i32 = 10000;

/// The hash of the binary: `(X*Z*0xe4571 [+Z-X] + P - C*O) mod P`, remainder corrected to >= 0.
pub fn streak_hash(x: i32, z: i32, counter: i32, camera_moved: bool) -> i32 {
    let mut v = z.wrapping_mul(x.wrapping_mul(0xe4571));
    if !camera_moved {
        v = v.wrapping_add(z).wrapping_sub(x);
    }
    v = v
        .wrapping_add(P_HASH)
        .wrapping_sub(counter.wrapping_mul(STREAK_HEIGHT));
    let r = v.wrapping_rem(P_HASH);
    r + ((r >> 31) & P_HASH)
}

/// Anchors down to multiples of the step: `step*(n/step + ((n%step)>>31))`.
pub fn grid_ancora(n: i32, this_step: i32) -> i32 {
    this_step * (n / this_step + ((n % this_step) >> 31))
}

/// What the rain calls on the renderer.
pub trait RainDrawer {
    /// The `g_dwGfxDrawLine` of a vertical streak at the grid point `(x, z)`: ends at `h+500` and
    /// `h`.
    fn draw_line(&mut self, x: i32, z: i32, h: i32);
    /// The `g_dwGfxDrawClipPrimT(4, texture)` of a screen splash.
    fn draw_clip_prim_t(&mut self, n: u32, texture: u32, g: &Drop);
    /// Receives the class `0x6eae14` (0..3).
    fn class(&mut self, class: u8);
}

/// Sounds of the rain: sample `0x23` (normal) / `0x29` (storm), in step 12 of `RaceRender`.
pub const RAIN_SOUND: u32 = 0x23;
pub const STORM_SOUND: u32 = 0x29;

/// The rain sound: `SetSoundPos` + one `PlaySample(0, id, vol, hz)` per frame.
pub trait RainSound {
    fn play(&mut self, sample: u32);
}

/// The texture of the rain quad.
pub const QUAD_TEXTURE: u32 = 0x6f53e8;

/// `DrawAmbientLayer`: without `0x706268` nothing (neither drops nor sound). `rand` =
/// `RandModulo(n)`.
pub fn draw_rain(
    c: &mut Rain,
    d: &mut dyn RainDrawer,
    sound: &mut dyn RainSound,
    rand: &mut dyn FnMut(u32) -> u32,
) {
    if !environment_layer_runs(c.on) {
        return;
    }
    let class = c.class;
    d.class(class);
    // Pass 1: the streaks of the grid. The original splits the box into rectangles outside the
    // covered ones.
    let this_step = c.density.max(1);
    let covered = |x: i32, z: i32| {
        c.covered.iter().any(|q| x >= q[0] && x <= q[1] && z >= q[2] && z <= q[3])
    };
    let [min_x, max_x, min_z, max_z] = c.box_;
    let ax = grid_ancora(min_x, this_step);
    let mut z = grid_ancora(min_z, this_step);
    while z < max_z {
        let mut x = ax;
        while x < max_x {
            if !covered(x, z) {
                d.draw_line(x, z, streak_hash(x, z, c.counter, c.camera_moved));
            }
            x += this_step;
        }
        z += this_step;
    }
    // Pass 2: splashes (birth + ageing), blocked by pause/stopped.
    if !c.pause && !c.stopped {
        c.counter = c.counter.wrapping_add(1);
        if !c.camera_inside {
            let k = rand(3) as i32 - class as i32;
            if k >= 0 {
                for _ in 0..=k {
                    if let Some(g) = c.drops.iter_mut().find(|g| !g.live()) {
                        g.ttl = rand(5) as i32 + 2;
                        g.age = 0;
                        g.color = (rand(0x80) + 0x40) as u8;
                        g.x = rand((c.screen[0] - 40).max(1) as u32) as i32 + 20;
                        g.y = rand((c.screen[1] - 40).max(1) as u32) as i32 + 20;
                        g.amplitude = rand(0x14) as i32;
                    }
                }
            }
        }
        for g in c.drops.iter_mut().filter(|g| g.live()) {
            g.age += 1;
            if g.age == g.ttl {
                g.ttl = -1;
                continue;
            }
            g.deviation = g.amplitude * (g.ttl - g.age) / g.ttl;
            d.draw_clip_prim_t(4, QUAD_TEXTURE, g);
        }
    }
    // Sound (in the caller in the binary): one per frame, guarded only by `on`.
    sound.play(if c.storm {
        STORM_SOUND
    } else {
        RAIN_SOUND
    });
}


/// A cell of the grid (`0x6f5810`, step `0x138`); only the region (`+0x40`) matters here.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Cell {
    /// `+0x40`: region bits.
    pub region: u32,
}

/// The grid (`0x6f5810`).
#[derive(Clone, Debug, Default)]
pub struct Grid {
    /// The original's index: `0x6f5810 + x*0x138 + z*4` = `x * COLUMN_STEP + z`.
    pub cells: Vec<Cell>,
    /// `0x6fb728`.
    pub width: usize,
    /// `0x6fb720`.
    pub height: usize,
    /// `0x6fb72c/730`.
    pub origin: [i32; 2],
    /// `0x6fd7b8` (raw; default `0x55`). The `0x70678c` is `lod / 5` (see [`lod_in_cells`]).
    pub lod: i32,
}

/// The camera as the grid sees it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct DrawingCamera {
    /// `0x6fd436` (`m[2][1]`).
    pub pitch: i32,
    /// The 4 vertices of the polygon (P0..P3 of [`frustum_quad`]), in cells.
    pub quad: [[f64; 2]; 4],
    /// `−2 · m[2][0] · lod` and `−2 · m[2][2] · lod`: the front of the camera, which chooses the
    /// sweep axis.
    pub direction: [i32; 2],
    /// The cell of the camera `(0x6fd418 - 0x6fb72c) >> 13`, `(0x6fd420 - 0x6fb730) >> 13` (centre
    /// of the 10x10 block).
    pub cell: [i32; 2],
}

/// The pitch guard: `|pitch| > 0xbb8` draws the 10x10 block instead of the frustum.
pub const GRID_PITCH_MAXIMUM: i32 = 0xbb8;
/// `0x138`: the step (in bytes) of a column `x` = 78 dwords.
pub const COLUMN_STEP: usize = 78;

/// `0x70678c = 0x6fd7b8 / 5` (truncated towards zero; `0x49fe18 = 0x66666667`).
pub fn lod_in_cells(lod: i32) -> i32 {
    lod / 5
}

/// **Improvement *Max Draw Distance*** (screen 8; not in the original): the `0x6fd7b8` that takes the
/// range to the whole map. The frustum polygon goes `D` cells ahead of the camera, and from one grid
/// cell to another there are never more than `width + height`; so that `D` (x 5, the scale of
/// `0x6fd7b8`) catches every cell ahead, anywhere on the track. It never goes below the original's
/// default (`0x55` = 17 cells). The 10x10 block of a steeply pitched camera (`GRID_PITCH_MAXIMUM`)
/// stays as in the original. The 200-cell ceiling keeps the half width (`center_x · D · 0x2000 /
/// focal`, [`frustum_quad`], already computed in `i64`) inside an `i32`.
pub fn whole_map_lod(width: usize, height: usize) -> i32 {
    let cells = (width + height).min(200) as i32;
    (cells * 5).max(crate::drawing_binding::LOD_OMISSO)
}

/// The polygon P0..P3 (in cells) of `0x461c25..0x461dc6`. `cam`/`origin` in world units.
pub fn frustum_quad(
    lod: i32,
    cam: [i32; 2],
    origin: [i32; 2],
    m: [[i16; 3]; 3],
    f_6c9f58: i32,
    f_6ee074: i32,
) -> [[i32; 2]; 4] {
    let lod2 = lod_in_cells(lod);
    let l = |a: i16| i32::from(a);
    let r = if l(m[0][0]).abs() + l(m[0][2]).abs() >= l(m[1][0]).abs() + l(m[1][2]).abs() {
        0
    } else {
        1
    };
    let (ux, uz) = (l(m[r][0]), l(m[r][2]));
    // In `i64`: within the original's range (up to 20 cells) `esc · u` fits in an `i32` and the result
    // is the same; with *Max Draw Distance* (`D` ≈ 138, `esc` ≈ 700,000) `esc · 4096` went past `2^31`,
    // wrapped around and bent the polygon with the camera angle (flickering cells).
    let esc = if f_6ee074 == 0 {
        0
    } else {
        (i64::from(f_6c9f58) * i64::from(lod2) << 13) / i64::from(f_6ee074)
    };
    let hx = (esc * i64::from(ux) >> 12) as i32;
    let hz = (esc * i64::from(uz) >> 12) as i32;
    let (dx, dz) = (cam[0] - origin[0], cam[1] - origin[1]);
    // The far point in world units; `h` (also in world units, `cx*D*0x2000/focal`) is added BEFORE
    // converting to cells.
    let cx = dx - 2 * l(m[2][0]) * lod2;
    let cz = dz - 2 * l(m[2][2]) * lod2;
    let bx = (dx + 6 * l(m[2][0])) >> 13;
    let bz = (dz + 6 * l(m[2][2])) >> 13;
    let (ax, az) = (if hx < 0 { -1 } else { 2 }, if hz < 0 { -1 } else { 2 });
    let (px, pz) = (if hx < 0 { 2 } else { -1 }, if hz < 0 { 2 } else { -1 });
    [
        [bx + ax, bz + az],
        [(cx + hx) >> 13, (cz + hz) >> 13],
        [(cx - hx) >> 13, (cz - hz) >> 13],
        [bx + px, bz + pz],
    ]
}

/// What the grid calls (`DrawTrackTile` `0x460fc0`).
pub trait TrackDrawer {
    fn draw_cell(&mut self, x: usize, y: usize, c: &Cell, lod: i32);
}

/// The interval `[lo, hi]` of the polygon on line `y` (not clipped yet).
fn line_extension(q: &[[f64; 2]; 4], y: f64) -> Option<(f64, f64)> {
    let (mut lo, mut hi) = (f64::INFINITY, f64::NEG_INFINITY);
    for i in 0..4 {
        let (a, b) = (q[i], q[(i + 1) % 4]);
        if y < a[1].min(b[1]) || y > a[1].max(b[1]) {
            continue;
        }
        if a[1] == b[1] {
            lo = lo.min(a[0]).min(b[0]);
            hi = hi.max(a[0]).max(b[0]);
        } else {
            let x = a[0] + (b[0] - a[0]) * (y - a[1]) / (b[1] - a[1]);
            lo = lo.min(x);
            hi = hi.max(x);
        }
    }
    (lo <= hi).then_some((lo, hi))
}

/// `DrawTrackTiles`: returns the number of drawn cells. The mask `regions` (`0x6fd424`) excludes
/// cells.
pub fn draw_grid(
    g: &Grid,
    camera: &DrawingCamera,
    regions: u32,
    d: &mut dyn TrackDrawer,
) -> u32 {
    if g.width == 0 || g.height == 0 {
        return 0;
    }
    let lod = lod_in_cells(g.lod);
    let mut n = 0;
    let mut try_ = |x: usize, z: usize, d: &mut dyn TrackDrawer| {
        if x < g.width && z < g.height {
            if let Some(c) = g.cells.get(x * COLUMN_STEP + z) {
                if c.region & regions == 0 {
                    d.draw_cell(x, z, c, lod);
                    n += 1;
                }
            }
        }
    };
    if camera.pitch.abs() > GRID_PITCH_MAXIMUM {
        // The 10x10 block: celX-5..celX+4, celZ-5..celZ+4.
        for dx in -5..5 {
            for dz in -5..5 {
                let (x, z) = (camera.cell[0] + dx, camera.cell[1] + dz);
                if x >= 0 && z >= 0 {
                    try_(x as usize, z as usize, d);
                }
            }
        }
        return n;
    }
    // The major axis (`0x461f..`): `|dx| < |dz|` sweeps rows of z, else columns of x.
    let [dx, dz] = camera.direction;
    let by_z = dx.abs() < dz.abs();
    let (go_down, n_largest, n_less) = if by_z {
        (dz < 1, g.height, g.width)
    } else {
        (dx < 1, g.width, g.height)
    };
    // The polygon with the major axis at `[1]`.
    let q = camera.quad.map(|p| if by_z { p } else { [p[1], p[0]] });
    let min = q.iter().map(|p| p[1]).fold(f64::INFINITY, f64::min).max(0.0) as i64;
    let max = q.iter().map(|p| p[1]).fold(f64::NEG_INFINITY, f64::max).min(n_largest as f64) as i64;
    for k in min..max {
        let Some((lo, hi)) = line_extension(&q, (k + i64::from(go_down)) as f64) else {
            continue;
        };
        let a = lo.floor().max(0.0) as usize;
        let b = hi.floor().clamp(0.0, n_less as f64) as usize;
        for m in a..b {
            let (x, z) = if by_z { (m, k as usize) } else { (k as usize, m) };
            try_(x, z, d);
        }
    }
    n
}


/// A face of the cell: a polygon of 3..5 corners (fan, `DrawPrim` type 6). `n = next - first`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CellFace {
    /// `+0x00`: first vertex.
    pub first: usize,
    /// `+0x1c`: the `first` of the next face (or the end of the list).
    pub next: usize,
    /// The `material` of the record (`+0x08`): the engine id is `material + 8`.
    pub material: i32,
}

impl CellFace {
    /// The number of corners.
    pub fn corners(&self) -> usize {
        self.next.saturating_sub(self.first)
    }
}

/// A panel (`0x24` B) of the cell. `material` is the `material + 8` that is already the engine id;
/// `None` = no material.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Panel {
    pub material: Option<i32>,
    /// It has no effect on the size of the sprite.
    pub bits_22c: u32,
}

/// The cell with what `DrawTrackTile` draws; extends [`Cell`].
#[derive(Clone, Debug, Default)]
pub struct DetailedCell {
    pub cell: Cell,
    pub faces: Vec<CellFace>,
    pub objects: Vec<Panel>,
}

/// What the cell calls on the renderer.
pub trait CellDrawer {
    /// `SetTexSource(id)` for the next face (rule of the faces: `material + 8`).
    fn set_tex_source(&mut self, id: i32);
    /// A triangle of the fan, by vertex indices.
    fn triangle(&mut self, v: [usize; 3]);
    /// A panel sprite; `texture` is the index in the `.tex` (rule of the panels: `id - 99`).
    fn sprite(&mut self, texture: usize, p: &Panel);
}

/// What the cell did.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CellReport {
    pub triangles: u32,
    pub sprites: u32,
}

/// The triangles `(0,k,k+1)` of a fan of `n` corners, added to `first`.
pub fn fan_triangles(first: usize, n: usize) -> Vec<[usize; 3]> {
    (1..n.saturating_sub(1))
        .map(|k| [first, first + k, first + k + 1])
        .collect()
}

/// `DrawTrackTile`: region, fan of the faces, `material + 8`, panels.
pub fn draw_detailed_cell(
    c: &DetailedCell,
    regions: u32,
    d: &mut dyn CellDrawer,
) -> CellReport {
    let mut r = CellReport::default();
    if c.cell.region & regions != 0 {
        return r;
    }
    for f in &c.faces {
        d.set_tex_source(f.material + 8);
        for t in fan_triangles(f.first, f.corners()) {
            d.triangle(t);
            r.triangles += 1;
        }
    }
    for p in &c.objects {
        if let Some(t) = p.material.and_then(lm24_engine::world::panel_texture) {
            d.sprite(t, p);
            r.sprites += 1;
        }
    }
    r
}

#[cfg(test)]
mod tests_dr04 {
    use super::*;

    #[derive(Default)]
    struct R {
        tex: Vec<i32>,
        tris: Vec<[usize; 3]>,
        sprites: Vec<usize>,
    }
    impl CellDrawer for R {
        fn set_tex_source(&mut self, id: i32) {
            self.tex.push(id);
        }
        fn triangle(&mut self, v: [usize; 3]) {
            self.tris.push(v);
        }
        fn sprite(&mut self, t: usize, _: &Panel) {
            self.sprites.push(t);
        }
    }
    fn face(p: usize, n: usize, m: i32) -> CellFace {
        CellFace {
            first: p,
            next: p + n,
            material: m,
        }
    }
    fn cel(faces: Vec<CellFace>, objects: Vec<Panel>) -> DetailedCell {
        DetailedCell {
            cell: Cell { region: 0 },
            faces,
            objects,
        }
    }
    fn panel(m: Option<i32>) -> Panel {
        Panel {
            material: m,
            bits_22c: 0,
        }
    }

    #[test]
    fn cell_3_faces_2_panels() {
        let c = cel(
            vec![face(0, 3, 1), face(3, 3, 1), face(6, 3, 1)],
            vec![panel(Some(134)), panel(Some(135))],
        );
        let mut d = R::default();
        let r = draw_detailed_cell(&c, 1, &mut d);
        assert_eq!((r.triangles, r.sprites), (3, 2));
        assert_eq!(d.tex.len(), 3);
    }

    #[test]
    fn cell_fan_4_is_5_corners() {
        let c = cel(vec![face(10, 4, 0), face(20, 5, 0)], vec![]);
        let mut d = R::default();
        draw_detailed_cell(&c, 1, &mut d);
        assert_eq!(
            d.tris,
            [
                [10, 11, 12],
                [10, 12, 13],
                [20, 21, 22],
                [20, 22, 23],
                [20, 23, 24]
            ]
        );
    }

    #[test]
    fn cell_n_exits_from_next_first() {
        let f = CellFace {
            first: 7,
            next: 12,
            material: 0,
        };
        assert_eq!(f.corners(), 5);
        assert_eq!(fan_triangles(7, 5).len(), 3);
        assert!(fan_triangles(0, 2).is_empty());
    }

    #[test]
    fn texture_cell_two_rules_not_if_swap() {
        let c = cel(vec![face(0, 3, 26)], vec![panel(Some(134))]);
        let mut d = R::default();
        draw_detailed_cell(&c, 1, &mut d);
        assert_eq!(d.tex, [34]); // face: material + 8
        assert_eq!(d.sprites, [35]);
    }

    #[test]
    fn region_cell() {
        let mut c = cel(vec![face(0, 3, 0)], vec![panel(Some(134))]);
        c.cell.region = 2;
        let mut d = R::default();
        assert_eq!(
            draw_detailed_cell(&c, 3, &mut d),
            CellReport::default()
        );
        assert!(d.tris.is_empty() && d.sprites.is_empty());
        assert_eq!(draw_detailed_cell(&c, 1, &mut d).triangles, 1);
        c.cell.region = 0;
        assert_eq!(
            draw_detailed_cell(&c, u32::MAX, &mut d).triangles,
            1
        );
    }

    #[test]
    fn cell_panel_without_material_or_id_low_does_not_draw() {
        let c = cel(vec![], vec![panel(None), panel(Some(50))]);
        let mut d = R::default();
        assert_eq!(draw_detailed_cell(&c, 1, &mut d).sprites, 0);
    }

    #[test]
    fn cell_n_raw_without_limit() {
        assert_eq!(fan_triangles(0, 7).len(), 5);
        assert!(fan_triangles(5, 0).is_empty());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct RegP(Vec<(usize, usize, i32)>);
    impl TrackDrawer for RegP {
        fn draw_cell(&mut self, x: usize, y: usize, _: &Cell, lod: i32) {
            self.0.push((x, y, lod));
        }
    }

    fn grid(l: usize, a: usize) -> Grid {
        Grid {
            cells: vec![Cell { region: 0 }; l * COLUMN_STEP],
            width: l,
            height: a,
            origin: [0, 0],
            lod: 0,
        }
    }
    fn cam_all() -> DrawingCamera {
        DrawingCamera {
            pitch: 0,
            quad: [[-5.0, -5.0], [50.0, -5.0], [50.0, 50.0], [-5.0, 50.0]],
            cell: [0, 0],
            direction: [0, 1],
        }
    }
    fn cam_in(x: f64, y: f64) -> DrawingCamera {
        DrawingCamera {
            pitch: 0,
            quad: [
                [x, y],
                [x + 1.0, y],
                [x + 1.0, y + 1.0],
                [x, y + 1.0],
            ],
            cell: [0, 0],
            direction: [0, 1],
        }
    }

    #[test]
    fn empty_grid_not_flame() {
        let mut d = RegP::default();
        assert_eq!(draw_grid(&grid(0, 4), &cam_all(), 1, &mut d), 0);
        assert_eq!(draw_grid(&grid(4, 0), &cam_all(), 1, &mut d), 0);
        assert!(d.0.is_empty());
    }

    #[test]
    fn grid_pitch_above_bb8_is_block_10x10() {
        let g = grid(20, 20);
        let mut d = RegP::default();
        let c = DrawingCamera {
            pitch: 0xbb9,
            cell: [10, 10],
            quad: [[0.0; 2]; 4],
            direction: [0, 1],
        };
        assert_eq!(draw_grid(&g, &c, 0, &mut d), 100);
        let xs: Vec<_> = d.0.iter().map(|c| c.0).collect();
        assert_eq!(
            (*xs.iter().min().unwrap(), *xs.iter().max().unwrap()),
            (5, 14)
        );
        for p in [0xbb8, -0xbb8] {
            let mut d = RegP::default();
            let c = DrawingCamera {
                pitch: p,
                ..cam_all()
            };
            assert_eq!(draw_grid(&g, &c, 0, &mut d), 400, "pitch {p:#x}");
        }
        let mut d = RegP::default();
        let c = DrawingCamera {
            pitch: -0xbb9,
            cell: [0, 0],
            ..cam_all()
        };
        assert_eq!(draw_grid(&g, &c, 0, &mut d), 25);
    }

    #[test]
    fn frustum_grid() {
        let g = grid(8, 8);
        let mut d = RegP::default();
        assert_eq!(draw_grid(&g, &cam_in(5.0, 3.0), 0, &mut d), 1);
        assert_eq!(d.0, [(5, 3, 0)]);
    }

    #[test]
    fn grid_mask_excludes() {
        let mut g = grid(2, 2);
        g.cells[0].region = 0b1;
        let mut d = RegP::default();
        let n = draw_grid(&g, &cam_all(), 0b1, &mut d);
        assert_eq!(n, 3);
        assert!(!d.0.iter().any(|c| (c.0, c.1) == (0, 0)));
        g.cells[0].region = 0b10;
        let mut d = RegP::default();
        assert_eq!(draw_grid(&g, &cam_all(), 0b1, &mut d), 4);
    }

    #[test]
    fn grid_cut_goes_until_count_minus_1() {
        let mut d = RegP::default();
        assert_eq!(draw_grid(&grid(5, 3), &cam_all(), 0, &mut d), 15);
        assert!(d.0.iter().any(|c| (c.0, c.1) == (0, 0)));
        assert!(d.0.iter().any(|c| (c.0, c.1) == (4, 2)));
        assert!(!d.0.iter().any(|c| c.0 >= 5 || c.1 >= 3));
    }

    #[test]
    fn grid_x1_and_open() {
        let g = grid(8, 8);
        let c = DrawingCamera {
            pitch: 0,
            quad: [[2.0, 1.0], [4.0, 1.0], [4.0, 2.0], [2.0, 2.0]],
            cell: [0, 0],
            direction: [0, 1],
        };
        let mut d = RegP::default();
        draw_grid(&g, &c, 0, &mut d);
        let o: Vec<_> = d.0.iter().map(|c| (c.0, c.1)).collect();
        assert_eq!(o, [(2, 1), (3, 1)]);
    }

    #[test]
    fn grid_sweeps_by_axis_of_front() {
        let g = grid(8, 8);
        let mut c = DrawingCamera {
            pitch: 0,
            quad: [[2.0, 0.0], [4.0, 4.0], [1.0, 4.0], [2.0, 0.0]],
            cell: [0, 0],
            direction: [0, 1],
        };
        let line = |c: &DrawingCamera, z: usize| {
            let mut d = RegP::default();
            draw_grid(&g, c, 0, &mut d);
            d.0.iter().filter(|p| p.1 == z).map(|p| p.0).collect::<Vec<_>>()
        };
        assert_eq!((line(&c, 0), line(&c, 3)), (vec![], vec![1, 2]));
        c.direction = [0, -1];
        assert_eq!((line(&c, 0), line(&c, 3)), (vec![1], vec![1, 2, 3]));
        c.direction = [1, 0];
        assert_eq!(line(&c, 3), vec![2, 3]);
    }

    #[test]
    fn grid_lod_is_divided_per_5() {
        assert_eq!(lod_in_cells(0x55), 17);
        // The improvement: the whole map (width + height), never less than the original.
        assert_eq!(lod_in_cells(whole_map_lod(60, 78)), 138);
        assert_eq!(whole_map_lod(3, 3), 0x55);
        assert_eq!(lod_in_cells(-7), -1);
        let mut g = grid(2, 1);
        g.lod = 0x55;
        let mut d = RegP::default();
        draw_grid(&g, &cam_all(), 0, &mut d);
        assert!(d.0.iter().all(|c| c.2 == 17) && d.0.len() == 2);
    }

    #[test]
    fn grid_index_x_times_78_more_z() {
        let mut g = grid(3, 3);
        g.cells[2 * COLUMN_STEP + 1].region = 1;
        let mut d = RegP::default();
        assert_eq!(draw_grid(&g, &cam_all(), 1, &mut d), 8);
        assert!(!d.0.iter().any(|c| (c.0, c.1) == (2, 1)));
    }

    #[test]
    fn matrix_identity_frustum_polygon() {
        let m = [[4096, 0, 0], [0, 4096, 0], [0, 0, 4096]];
        let q = frustum_quad(85, [0x10000, 0x10000], [0, 0], m, 1, 17);
        assert_eq!(q, [[10, 13], [9, -9], [7, -9], [7, 10]]);
        let m2 = [[0, 0, 4095], [4096, 0, 0], [0, 0, 4096]];
        let q2 = frustum_quad(85, [0x10000, 0x10000], [0, 0], m2, 1, 17);
        assert_eq!(q2[1][0] - q2[2][0], 2);
    }

    #[test]
    fn frustum_half_width_with_center_x_is_real_focal() {
        let m = [[4096, 0, 0], [0, 4096, 0], [0, 0, 4096]];
        let q = frustum_quad(85, [0x10000, 0x10000], [0, 0], m, 320, 512);
        assert_eq!((q[1][0], q[2][0]), (18, -3));
        let mn = [[-4096, 0, 0], [0, 4096, 0], [0, 0, 4096]];
        let qn = frustum_quad(85, [0x10000, 0x10000], [0, 0], mn, 320, 512);
        assert_eq!((qn[0][0], qn[3][0]), (7, 10));
    }

    #[test]
    fn max_draw_distance_frustum_does_not_overflow() {
        // D = 138: esc = 320*138*0x2000/512 = 706560; esc*4096 goes past 2^31 in i32.
        let m = [[4096, 0, 0], [0, 4096, 0], [0, 0, 4096]];
        let q = frustum_quad(138 * 5, [0x10000, 0x10000], [0, 0], m, 320, 512);
        // far x = 65536 -> (65536 +- 706560) >> 13 = 94 / -79.
        assert_eq!((q[1][0], q[2][0]), (94, -79));
    }

    #[test]
    fn grid_order_is_per_lines() {
        let mut d = RegP::default();
        draw_grid(&grid(2, 2), &cam_all(), 1, &mut d);
        let o: Vec<_> = d.0.iter().map(|c| (c.0, c.1)).collect();
        assert_eq!(o, [(0, 0), (1, 0), (0, 1), (1, 1)]);
    }

    #[derive(Default)]
    struct RegC {
        lines: Vec<(i32, i32, i32)>,
        quads: Vec<(u32, u32)>,
        classes: Vec<u8>,
    }
    impl RainDrawer for RegC {
        fn draw_line(&mut self, x: i32, z: i32, h: i32) {
            self.lines.push((x, z, h));
        }
        fn draw_clip_prim_t(&mut self, n: u32, t: u32, _: &Drop) {
            self.quads.push((n, t));
        }
        fn class(&mut self, c: u8) {
            self.classes.push(c);
        }
    }
    #[derive(Default)]
    struct RegS(Vec<u32>);
    impl RainSound for RegS {
        fn play(&mut self, t: u32) {
            self.0.push(t);
        }
    }

    fn rain(on: bool, dens: i32) -> Rain {
        let mut c = Rain {
            on,
            density: dens,
            class: lm24_data::race_drawing::intensity_class(dens.max(0) as u32),
            ..Default::default()
        };
        c.box_ = [0, 1000, 0, 600];
        c.screen = [640, 480];
        c
    }

    fn max(n: u32) -> u32 {
        n - 1
    }

    fn run(c: &mut Rain, r: &mut dyn FnMut(u32) -> u32) -> (RegC, RegS) {
        let (mut d, mut s) = (RegC::default(), RegS::default());
        draw_rain(c, &mut d, &mut s, r);
        (d, s)
    }

    #[test]
    fn door_rain() {
        let (d, s) = run(&mut rain(false, 200), &mut max);
        assert!(
            d.lines.is_empty() && d.quads.is_empty() && d.classes.is_empty() && s.0.is_empty()
        );
        let (d, s) = run(&mut rain(true, 200), &mut max);
        assert_eq!(d.lines.len(), 15);
        assert_eq!(d.quads.len(), 3);
        assert_eq!(s.0.len(), 1);
    }

    #[test]
    fn density_rain() {
        let (d, _) = run(&mut rain(true, 250), &mut max);
        assert_eq!(d.classes, [1]);
        let (d, _) = run(&mut rain(true, 500), &mut max);
        assert_eq!(d.classes, [2]);
        assert_eq!(d.lines.len(), 2 * 2);
        assert_eq!((d.lines[1].0 - d.lines[0].0), 500);
    }

    #[test]
    fn rain_box_stays_front_camera() {
        assert_eq!(rain_box([1000, 2000], [0.0, 1.0], 100), [-2600, 4500, 2000, 5500]);
        let r = std::f32::consts::FRAC_1_SQRT_2;
        assert_eq!(rain_box([0, 0], [r, r], 1000), [0, 5000, 0, 5000].map(|v: i32| v - v % 1000));
    }

    #[test]
    fn rain_does_not_fall_in_covered_regions() {
        let mut c = rain(true, 200);
        let (d, _) = run(&mut c, &mut max);
        let all = d.lines.len();
        c.covered = vec![[0, 200, 0, 200]];
        let (d, _) = run(&mut c, &mut max);
        assert_eq!(all - d.lines.len(), 4);
        assert!(d.lines.iter().all(|l| l.0 > 200 || l.1 > 200));
    }

    #[test]
    fn grid_rain_ancora() {
        assert_eq!(grid_ancora(450, 200), 400);
        assert_eq!(grid_ancora(-50, 200), -200);
        assert_eq!(grid_ancora(-400, 200), -400);
    }

    #[test]
    fn drop_rain() {
        assert_eq!(Rain::default().drops.len(), 256);
        let mut c = rain(true, 200);
        let (d, _) = run(&mut c, &mut max);
        assert_eq!(d.quads, [(4, 0x6f53e8); 3]);
        let g = c.drops[0];
        assert_eq!((g.ttl, g.age, g.amplitude, g.deviation), (6, 1, 19, 15));
        assert_eq!((g.x, g.y, g.color), (619, 459, 0xbf));
        assert!(!c.drops[3].live());
        let mut n = 1;
        while c.drops[0].live() {
            run(&mut c, &mut |_| 0);
            n += 1;
        }
        assert_eq!(n, 6);
    }

    #[test]
    fn rain_class_3_never_spawns() {
        let mut c = rain(true, 100_000);
        run(&mut c, &mut max);
        assert!(c.drops.iter().all(|g| !g.live()));
    }

    #[test]
    fn rain_pause_brakes_splashs_and_counter_but_not_streaks_nor_sound() {
        let mut c = rain(true, 200);
        c.pause = true;
        let (d, s) = run(&mut c, &mut max);
        assert_eq!((d.lines.len(), d.quads.len(), c.counter), (15, 0, 0));
        assert_eq!(s.0.len(), 1);
        c.pause = false;
        c.camera_inside = true;
        run(&mut c, &mut max);
        assert!(c.drops.iter().all(|g| !g.live()));
        assert_eq!(c.counter, 1);
    }

    #[test]
    fn rain_jitter_is_deterministic() {
        assert_eq!(
            streak_hash(2, 3, 0, false),
            (2 * 3 * 0xe4571 + 3 - 2 + 10000) % 10000
        );
        assert_eq!(
            streak_hash(2, 3, 0, true),
            (2 * 3 * 0xe4571 + 10000) % 10000
        );
        assert_eq!(streak_hash(0, 0, 3, true), 8500);
        let (a, _) = run(&mut rain(true, 200), &mut max);
        let (b, _) = run(&mut rain(true, 200), &mut max);
        assert_eq!(a.lines, b.lines);
        assert_eq!(a.lines[0], (0, 0, streak_hash(0, 0, 0, false)));
    }

    #[test]
    fn two_rain_families() {
        let (d, _) = run(&mut rain(true, 200), &mut |n| {
            if n == 3 {
                0
            } else {
                n - 1
            }
        });
        assert_eq!(d.quads, [(4, 0x6f53e8)]);
        assert_eq!(d.lines.len(), 15);
    }

    #[test]
    fn sound_rain() {
        let mut c = rain(true, 200);
        c.storm = true;
        let (_, s1) = run(&mut c, &mut max);
        c.storm = false;
        let (_, s2) = run(&mut c, &mut max);
        assert_eq!((s1.0, s2.0), (vec![0x29], vec![0x23]));
        let (_, s3) = run(&mut c, &mut max);
        assert_eq!(s3.0, [0x23]);
    }
}

// ---- the sky (`DrawSky`, 0x45a130) ----

/// Inputs of `DrawSky`. `fog` = `0x6fd859 != 0`, `has_sky` = `0x6eaddc >= 1`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Sky {
    pub color: [u8; 3],
    pub fog: bool,
    pub has_sky: bool,
    pub far: f32,
}

/// One of the 5 bands (`0x6f4f60/38/10/88/b0`); `visible` = the quad passes the frustum.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SkyBand {
    pub texture: u32,
    pub corners: [[f32; 3]; 4],
    pub visible: bool,
}

pub trait SkyDrawer {
    /// `SetFogMode(0)` only when `fog_off`; then `SetAlpha(0,0)`, `SetZBufferMode(0)`,
    /// `SetDepthMask(1)`.
    fn state(&mut self, fog_off: bool);
    fn clear(&mut self, color: [u8; 3]);
    fn band(&mut self, texture: u32, corners: [[f32; 3]; 4]);
}

/// `DrawSky`: always the state; without a sky only the `clear`; with a sky the visible bands
/// (texture `& 0xffff`).
pub fn draw_sky(c: &Sky, bands: &[SkyBand], d: &mut dyn SkyDrawer) -> u32 {
    d.state(!c.fog);
    if !c.has_sky {
        d.clear(c.color);
        return 0;
    }
    let mut n = 0;
    for b in bands.iter().filter(|b| b.visible) {
        d.band(b.texture & 0xffff, b.corners);
        n += 1;
    }
    n
}

/// The `far` of `DrawSky`: `0x6c9f60` = 128.0 (its only writer is `0x462e0f`).
pub const SKY_FAR: i32 = 128;
pub use lm24_engine::render::{sky_corners, BAND_SKY, BACKGROUND_SKY};
#[cfg(test)]
use lm24_engine::render::{rotate_corner, SKY_H, SKY_HW};
/// The textures of the 5 bands, in submission order (`0x6f4f60/38/10/88/b0`).
pub const TEXTURE_SKY: [u32; 5] = [0x6f4f60, 0x6f4f38, 0x6f4f10, 0x6f4f88, 0x6f4fb0];

/// The `RaceRender` matrix for the sky (`0x6fd43a`): a copy of `0x6fd428` with the 3rd row negated.
pub fn sky_matrix(m: [i16; 9]) -> [i16; 9] {
    let mut r = m;
    for v in &mut r[6..9] {
        *v = v.wrapping_neg();
    }
    r
}

/// The inline test of a plane: submitted if some corner has `z' >= far`.
pub fn visible_sky_band(c: &[[i32; 3]; 8], idx: [usize; 4]) -> bool {
    idx.iter().any(|&i| c[i][2] >= SKY_FAR)
}

/// Inputs of the sky box: the matrix `0x6fd43a` (with the 3rd row already negated) and `d` =
/// `0x6fd41c`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SkyBox {
    pub matrix: [i16; 9],
    pub d: i32,
    /// Group B (`0x6fd95c/5d/5e`) of the flat background.
    pub background_color: [u8; 3],
}

/// The full `DrawSky`: 5 bands (only the visible ones, only with a sky) and the 6th quad (the
/// background).
pub fn draw_sky_box(
    c: &Sky,
    k: &SkyBox,
    d: &mut dyn SkyDrawer,
    background: &mut dyn FnMut([u8; 3], [[f32; 3]; 4]),
) -> u32 {
    let cs = sky_corners(&k.matrix, k.d);
    let f = |i: usize| [cs[i][0] as f32, cs[i][1] as f32, cs[i][2] as f32];
    let bands: Vec<SkyBand> = (0..5)
        .map(|b| SkyBand {
            texture: TEXTURE_SKY[b],
            corners: BAND_SKY[b].map(f),
            visible: visible_sky_band(&cs, BAND_SKY[b]),
        })
        .collect();
    let n = draw_sky(c, &bands, d);
    if visible_sky_band(&cs, BACKGROUND_SKY) {
        background(k.background_color, BACKGROUND_SKY.map(f));
    }
    n
}

#[cfg(test)]
mod tests_dr02_box {
    use super::*;

    const ID: [i16; 9] = [4096, 0, 0, 0, 4096, 0, 0, 0, 4096];

    #[derive(Default)]
    struct R(Vec<u32>);
    impl SkyDrawer for R {
        fn state(&mut self, _: bool) {}
        fn clear(&mut self, _: [u8; 3]) {}
        fn band(&mut self, t: u32, _: [[f32; 3]; 4]) {
            self.0.push(t);
        }
    }
    fn sky() -> Sky {
        Sky {
            color: [1, 2, 3],
            fog: false,
            has_sky: true,
            far: 128.0,
        }
    }

    #[test]
    fn box_sky_eight_corners() {
        let c = sky_corners(&ID, 1000);
        assert_eq!(c[0], [-SKY_HW, 0, -SKY_HW]);
        assert_eq!(c[3], [SKY_HW, SKY_H, -SKY_HW]);
        assert_eq!(c[4], [-SKY_HW, -1000, SKY_HW]);
        assert_eq!(c[7], [SKY_HW, SKY_H - 1000, SKY_HW]);
    }

    #[test]
    fn sky_third_matrix_denied_line_is_rotation_without_translation() {
        let m = sky_matrix(ID);
        assert_eq!(&m[6..], &[0, 0, -4096]);
        assert_eq!(rotate_corner(&m, [10, 20, 30]), [10, 20, -30]);
        assert_eq!(
            rotate_corner(&[2048, 0, 0, 0, 0, 0, 0, 0, 0], [3, 0, 0]),
            [1, 0, 0]
        );
    }

    #[test]
    fn sky_one_corner_128_suffices_and_127_no() {
        let mut c = [[0i32; 3]; 8];
        c[1][2] = 127;
        assert!(!visible_sky_band(&c, [1, 0, 2, 3]));
        c[3][2] = 128;
        assert!(visible_sky_band(&c, [1, 0, 2, 3]));
    }

    #[test]
    fn sky_identity_only_sees_face_z_more_hw() {
        let mut d = R::default();
        let k = SkyBox {
            matrix: ID,
            d: 0,
            background_color: [0, 0x80, 0xff],
        };
        let mut backgrounds = vec![];
        let n = draw_sky_box(&sky(), &k, &mut d, &mut |c, _| backgrounds.push(c));
        assert_eq!(n, 4);
        assert_eq!(d.0, [0x4f38, 0x4f10, 0x4f88, 0x4fb0]);
        assert_eq!(backgrounds, [[0, 0x80, 0xff]]);
    }

    #[test]
    fn sky_everything_behind_nothing_is_submitted_and_without_sky_only_background() {
        let k = SkyBox {
            matrix: sky_matrix(ID),
            d: 0,
            background_color: [9, 9, 9],
        };
        let mut d = R::default();
        let mut f = 0;
        let n = draw_sky_box(&sky(), &k, &mut d, &mut |_, _| f += 1);
        assert_eq!((n, f), (4, 1));
        let mut without = sky();
        without.has_sky = false;
        let mut d = R::default();
        let mut f = 0;
        assert_eq!(draw_sky_box(&without, &k, &mut d, &mut |_, _| f += 1), 0);
        assert_eq!((d.0.len(), f), (0, 1));
    }
}

#[cfg(test)]
mod tests_dr02 {
    use super::*;

    #[derive(Default)]
    struct R {
        ev: Vec<String>,
    }
    impl SkyDrawer for R {
        fn state(&mut self, f: bool) {
            self.ev.push(format!("state:{f}"));
        }
        fn clear(&mut self, c: [u8; 3]) {
            self.ev.push(format!("clear:{c:?}"));
        }
        fn band(&mut self, t: u32, _: [[f32; 3]; 4]) {
            self.ev.push(format!("band:{t:x}"));
        }
    }
    fn sky(has: bool, nev: bool) -> Sky {
        Sky {
            color: [10, 20, 30],
            fog: nev,
            has_sky: has,
            far: 1.0,
        }
    }
    fn band(t: u32, v: bool) -> SkyBand {
        SkyBand {
            texture: t,
            corners: [[0.0; 3]; 4],
            visible: v,
        }
    }
    fn five(v: bool) -> Vec<SkyBand> {
        [0x6f4f60u32, 0x6f4f38, 0x6f4f10, 0x6f4f88, 0x6f4fb0]
            .iter()
            .map(|&t| band(t, v))
            .collect()
    }

    #[test]
    fn sky_state_fog_only_if_fog_zero() {
        let mut d = R::default();
        draw_sky(&sky(false, false), &[], &mut d);
        assert_eq!(d.ev[0], "state:true");
        let mut d = R::default();
        draw_sky(&sky(false, true), &[], &mut d);
        assert_eq!(d.ev[0], "state:false");
    }

    #[test]
    fn sky_clear_with_color() {
        let mut d = R::default();
        draw_sky(&sky(false, false), &five(true), &mut d);
        assert_eq!(d.ev[1], "clear:[10, 20, 30]");
    }

    #[test]
    fn sky_without_sky_only_clear() {
        let mut d = R::default();
        let n = draw_sky(&sky(false, false), &five(true), &mut d);
        assert_eq!(n, 0);
        assert!(d.ev.iter().all(|e| !e.starts_with("band")));
    }

    #[test]
    fn sky_with_sky_5_bands_masked_texture() {
        let mut d = R::default();
        let mut b = five(true);
        b[0].texture |= 0xabcd0000;
        let n = draw_sky(&sky(true, false), &b, &mut d);
        assert_eq!(n, 5);
        assert_eq!(
            d.ev[1..],
            [
                "band:4f60",
                "band:4f38",
                "band:4f10",
                "band:4f88",
                "band:4fb0"
            ]
        );
        assert!(!d.ev.iter().any(|e| e.starts_with("clear")));
    }

    #[test]
    fn sky_band_outside_frustum_is_not_submitted() {
        let mut d = R::default();
        let mut b = five(true);
        b[2].visible = false;
        assert_eq!(draw_sky(&sky(true, false), &b, &mut d), 4);
        assert_eq!(d.ev.len(), 5);
    }

    #[test]
    fn sky_state_before_bands() {
        let mut d = R::default();
        draw_sky(&sky(true, true), &five(true), &mut d);
        assert!(d.ev[0].starts_with("state"));
        assert!(d.ev[1..].iter().all(|e| e.starts_with("band")));
    }
}

// ---- the transparencies and the count (`RaceRender` steps 8-9) ----

use lm24_data::race_drawing::{model_routine, Routine};

/// An object of the transparent pass: alpha `+0xf8` (0..255) and material `model+0xd4`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ObjectAlpha {
    pub alpha: u8,
    pub material: u32,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Transparencies {
    /// `0x6eadd8`.
    pub on: bool,
    pub objects: Vec<ObjectAlpha>,
    /// `0x6c9f54`: while paused it skips `(*0x6fd7ac)` and `DrawAlphas`.
    pub pause: bool,
}

pub trait AlphaDrawer {
    fn set_wrap(&mut self, mode: u32);
    fn set_alpha(&mut self, mode: u32, value: u8);
    fn blend(&mut self, material: u32, variant: Routine);
    fn end_poly_count(&mut self);
    fn start_poly_count(&mut self);
    /// `(*0x6fd7b4)(object)`: one per object, with 1 argument (index in the list).
    fn pointer_7b4(&mut self, object: usize);
    /// `(*0x6fd7ac)()`, without arguments.
    fn pointer_7ac(&mut self);
    fn draw_alphas(&mut self);
}

/// The `SetWrap` mode of the transparent pass: `PUSH 0x1` at `0x458ef8` (the `0` is that of the
/// sky).
const WRAP_MODE: u32 = 1;

pub fn draw_transparencies(t: &Transparencies, d: &mut dyn AlphaDrawer) {
    if t.on {
        d.set_wrap(WRAP_MODE);
        for o in &t.objects {
            d.set_alpha(2, o.alpha);
            d.blend(o.material, model_routine(o.material));
        }
        d.set_alpha(0, 0);
    }
    d.end_poly_count();
    for i in 0..t.objects.len() {
        d.pointer_7b4(i);
    }
    if !t.pause {
        d.pointer_7ac();
    }
    d.start_poly_count();
    if !t.pause {
        d.draw_alphas();
    }
}

#[cfg(test)]
mod tests_dr07 {
    use super::*;

    #[derive(Default)]
    struct R {
        ev: Vec<String>,
    }
    impl AlphaDrawer for R {
        fn set_wrap(&mut self, _: u32) {
            self.ev.push("set_wrap".into());
        }
        fn set_alpha(&mut self, m: u32, v: u8) {
            self.ev.push(format!("alpha({m},{v})"));
        }
        fn blend(&mut self, _: u32, v: Routine) {
            self.ev.push(format!("blend:{v:?}"));
        }
        fn end_poly_count(&mut self) {
            self.ev.push("end".into());
        }
        fn start_poly_count(&mut self) {
            self.ev.push("start".into());
        }
        fn pointer_7b4(&mut self, o: usize) {
            self.ev.push(format!("7b4({o})"));
        }
        fn pointer_7ac(&mut self) {
            self.ev.push("7ac".into());
        }
        fn draw_alphas(&mut self) {
            self.ev.push("alphas".into());
        }
    }
    fn obj(alpha: u8, material: u32) -> ObjectAlpha {
        ObjectAlpha { alpha, material }
    }
    fn run(on: bool, objects: Vec<ObjectAlpha>) -> Vec<String> {
        let mut d = R::default();
        draw_transparencies(
            &Transparencies {
                on,
                objects,
                pause: false,
            },
            &mut d,
        );
        d.ev
    }

    #[test]
    fn transp_door_turned_off_only_count() {
        assert_eq!(
            run(false, vec![obj(1, 0)]),
            ["end", "7b4(0)", "7ac", "start", "alphas"]
        );
        assert!(run(true, vec![]).contains(&"set_wrap".to_string()));
    }

    #[test]
    fn transp_pause_skips_7ac_and_alphas() {
        let mut d = R::default();
        let t = Transparencies {
            on: false,
            objects: vec![obj(1, 0)],
            pause: true,
        };
        draw_transparencies(&t, &mut d);
        assert_eq!(d.ev, ["end", "7b4(0)", "start"]);
    }

    #[test]
    fn transp_wrap_uses_mode_1() {
        assert_eq!(WRAP_MODE, 1);
    }

    #[test]
    fn transp_alpha_per_object() {
        let ev = run(true, vec![obj(128, 0), obj(7, 0)]);
        assert!(ev.contains(&"alpha(2,128)".to_string()));
        assert_eq!(ev.iter().filter(|e| e.starts_with("alpha(2,")).count(), 2);
    }

    #[test]
    fn transp_rest_and_last_alpha() {
        let ev = run(true, vec![obj(9, 0)]);
        let last = ev.iter().rev().find(|e| e.starts_with("alpha(")).unwrap();
        assert_eq!(last, "alpha(0,0)");
    }

    #[test]
    fn transp_equal_variant_to_opaque() {
        let ev = run(true, vec![obj(1, 0), obj(1, 0x10), obj(1, 1)]);
        let b: Vec<_> = ev.iter().filter(|e| e.starts_with("blend")).collect();
        assert_eq!(b, ["blend:Direct", "blend:Layered", "blend:Clip"]);
    }

    #[test]
    fn transp_complete_order() {
        let ev = run(true, vec![obj(5, 0), obj(6, 0x10)]);
        assert_eq!(
            ev,
            [
                "set_wrap",
                "alpha(2,5)",
                "blend:Direct",
                "alpha(2,6)",
                "blend:Layered",
                "alpha(0,0)",
                "end",
                "7b4(0)",
                "7b4(1)",
                "7ac",
                "start",
                "alphas"
            ]
        );
    }

    #[test]
    fn transp_count_end_before_start_is_alphas_in_end() {
        let ev = run(true, vec![obj(1, 0)]);
        let p = |s: &str| ev.iter().position(|e| e == s).unwrap();
        assert!(p("end") < p("start"));
        assert_eq!(p("alphas"), ev.len() - 1);
        assert!(p("alphas") > ev.iter().rposition(|e| e.starts_with("blend")).unwrap());
    }
}

// ---- the world objects (`SetupObjectRender` 0x45df90 and its callees) ----

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct WorldObject {
    /// It is the object of the camera car (`0x6fd778`): without the modulo of 4 frames.
    pub is_camera: bool,
    /// `model+0xe0`.
    pub model_e0: u32,
    /// `model+0xb8 != 0` (has lights for the shadow).
    pub lights: bool,
    /// `+0x44`: stamp of the last `DrawObjectSprites` (`-1` in the loader).
    pub frame: i32,
    pub alpha: u8,
}

pub trait ObjectDrawer {
    /// `SetupObjectRender` `0x45df90`.
    fn setup_object_render(&mut self, i: usize);
    /// `FUN_0042a870` (render state).
    fn render_state(&mut self, i: usize);
    /// `DrawObjectSprites` `0x45fa90`.
    fn draw_object_sprites(&mut self, i: usize);
    /// `FUN_0045e4e0` (shadow/reflection).
    fn shadow(&mut self, i: usize);
    /// `DrawObjectOverlay` `0x4605c0`.
    fn draw_object_overlay(&mut self, i: usize);
    /// `DrawObjectQuads` `0x45fba0` with `object+offset` (0x104/0x108/0x10c/0x110).
    fn draw_object_quads(&mut self, i: usize, offset: u32);
}

/// The 4 parts of the model, in order.
pub const OBJECT_PARTS: [u32; 4] = [0x104, 0x108, 0x10c, 0x110];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ObjectReport {
    pub drawn: usize,
    pub with_face_pieces: usize,
}

/// `objects` = the visible table `0x6fd44c` (the index is the slot `i`); `frame` = `0x6fd860`.
pub fn draw_objects(
    objects: &mut [WorldObject],
    frame: i64,
    frame_light: i32,
    blocked_overlay: bool,
    d: &mut dyn ObjectDrawer,
) -> ObjectReport {
    let mut r = ObjectReport::default();
    for (i, o) in objects.iter_mut().enumerate() {
        let complete = o.frame < frame_light;
        let own = o.is_camera || (i as i64 + frame) & 3 == 0;
        let e0 = o.model_e0 == 0;
        if complete || (e0 && own) {
            d.setup_object_render(i);
            d.render_state(i);
            d.draw_object_sprites(i);
            o.frame = frame as i32;
            if e0 && own && o.lights {
                d.shadow(i);
            }
            r.with_face_pieces += 1;
        }
        if !blocked_overlay && e0 {
            d.draw_object_overlay(i);
        }
        for off in OBJECT_PARTS {
            d.draw_object_quads(i, off);
        }
        r.drawn += 1;
    }
    r
}

#[cfg(test)]
mod tests_dr05 {
    use super::*;

    #[derive(Default)]
    struct R {
        ev: Vec<String>,
    }
    impl ObjectDrawer for R {
        fn setup_object_render(&mut self, i: usize) {
            self.ev.push(format!("setup{i}"));
        }
        fn render_state(&mut self, i: usize) {
            self.ev.push(format!("state{i}"));
        }
        fn draw_object_sprites(&mut self, i: usize) {
            self.ev.push(format!("sprites{i}"));
        }
        fn shadow(&mut self, i: usize) {
            self.ev.push(format!("shadow{i}"));
        }
        fn draw_object_overlay(&mut self, i: usize) {
            self.ev.push(format!("overlay{i}"));
        }
        fn draw_object_quads(&mut self, i: usize, o: u32) {
            self.ev.push(format!("quads{i}:{o:x}"));
        }
    }
    fn obj() -> WorldObject {
        WorldObject {
            lights: true,
            ..Default::default()
        }
    }
    fn run_l(os: &[WorldObject], frame: i64, light: i32, bloq: bool) -> Vec<String> {
        let mut d = R::default();
        let mut v = os.to_vec();
        draw_objects(&mut v, frame, light, bloq, &mut d);
        d.ev
    }
    fn run(os: &[WorldObject], frame: i64, bloq: bool) -> Vec<String> {
        run_l(os, frame, 0, bloq)
    }
    fn has(ev: &[String], s: &str) -> bool {
        ev.iter().any(|e| e == s)
    }

    #[test]
    fn objects_pieces_faces_each_4_frames() {
        let o = [obj()];
        assert!(has(&run(&o, 0, false), "sprites0"));
        assert!(!has(&run(&o, 1, false), "sprites0"));
        assert!(has(&run(&o, 4, false), "sprites0"));
        let cam = [WorldObject {
            is_camera: true,
            ..obj()
        }];
        for f in 0..4 {
            assert!(has(&run(&cam, f, false), "sprites0"));
        }
        let two = [obj(); 2];
        assert!(has(&run(&two, 3, false), "sprites1"));
    }

    #[test]
    fn render_objects_state_inside_gate() {
        let o = [obj()];
        assert!(!has(&run(&o, 1, false), "state0"));
        assert!(has(&run(&o, 4, false), "state0"));
    }

    #[test]
    fn objects_shadow_only_with_e0_zero_gate_is_lights() {
        let mut o = obj();
        assert!(has(&run(&[o], 0, false), "shadow0"));
        assert!(!has(&run(&[o], 1, false), "shadow0"));
        o.model_e0 = 1;
        assert!(!has(&run(&[o], 0, false), "shadow0"));
        let without = WorldObject {
            lights: false,
            ..obj()
        };
        assert!(!has(&run(&[without], 0, false), "shadow0"));
        let ev = run_l(&[WorldObject { frame: -1, ..obj() }], 1, 0, false);
        assert!(has(&ev, "sprites0") && !has(&ev, "shadow0"));
    }

    #[test]
    fn complete_objects_when_more_old_that_light() {
        let o = WorldObject {
            frame: -1,
            model_e0: 5,
            ..obj()
        };
        let ev = run_l(&[o], 1, 0, false);
        assert!(has(&ev, "setup0") && has(&ev, "state0") && has(&ev, "sprites0"));
        assert!(!has(&ev, "shadow0") && !has(&ev, "overlay0"));
        let b = WorldObject { frame: 0, ..o };
        assert!(!has(&run_l(&[b], 0, 0, false), "setup0"));
    }

    #[test]
    fn objects_sprites_stamps_frame_and_lap_to_cheap_branch() {
        let mut v = vec![WorldObject { frame: -1, ..obj() }];
        let mut d = R::default();
        draw_objects(&mut v, 7, 7, false, &mut d);
        assert_eq!(v[0].frame, 7);
        let mut d2 = R::default();
        draw_objects(&mut v, 9, 7, false, &mut d2); // (0+9)&3 != 0
        assert!(!has(&d2.ev, "sprites0"));
        let mut d3 = R::default();
        draw_objects(&mut v, 10, 10, false, &mut d3);
        assert!(has(&d3.ev, "sprites0") && v[0].frame == 10);
    }

    #[test]
    fn objects_four_parts_always_per_order() {
        let o = [obj()];
        for f in 0..4 {
            let q: Vec<_> = run(&o, f, true)
                .into_iter()
                .filter(|e| e.starts_with("quads"))
                .collect();
            assert_eq!(q, ["quads0:104", "quads0:108", "quads0:10c", "quads0:110"]);
        }
    }

    #[test]
    fn objects_overlay_only_without_lock_is_with_e0_zero() {
        let mut o = obj();
        assert!(has(&run(&[o], 1, false), "overlay0"));
        assert!(!has(&run(&[o], 1, true), "overlay0"));
        o.model_e0 = 3;
        assert!(!has(&run(&[o], 1, false), "overlay0"));
    }

    #[test]
    fn objects_complete_order() {
        assert_eq!(
            run(&[obj()], 0, false),
            [
                "setup0",
                "state0",
                "sprites0",
                "shadow0",
                "overlay0",
                "quads0:104",
                "quads0:108",
                "quads0:10c",
                "quads0:110"
            ]
        );
    }
}

// ---- the models and the 3 passes (`DrawModelMesh*`/`DrawModelBlend*`) ----

use lm24_engine::car::{MaterialClass, TextureResolution};

/// The material type of a code (`+0x0d & 0x1f`).
pub type MaterialKind = MaterialClass;

/// `DAT_004a7900[code] & 0x7a3c0` textured, `& 0x400` transparent, else flat.
pub fn material_code(code: u8) -> MaterialKind {
    MaterialClass::from_code(code & 0x1f)
}

/// A face of a model ready to draw.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ModelFace {
    /// The number of corners of the fan (3 or 4): `piVar[5] - *piVar`.
    pub corners: usize,
    /// The first corner (vertex index).
    pub first: usize,
    /// The material code of the face (`+0x0d & 0x1f`).
    pub code: u8,
    /// The texture of the face (`+0x10`), not that of the group.
    pub texture: TextureResolution,
    /// The bit `0x80` (headlight): the face is always drawn.
    pub without_cull: bool,
    /// The `+0x0e` of `CullModelGroups`/`MaskModelGroups`: the face passed (`0x8000`).
    pub passed_cull: bool,
    /// `+0x0e` != `0x8000`: it needs partial clipping (`DrawClipPrim`).
    pub partial_crop: bool,
}

/// The model: the faces of the LOD range (`geometry()` already chose it; the order is kept).
#[derive(Clone, Debug, Default)]
pub struct Model {
    pub faces: Vec<ModelFace>,
}

/// A submission to the renderer.
#[derive(Clone, Debug, PartialEq)]
pub struct ModelSubmission {
    pub variant: Routine,
    /// `true` = the `DrawModelBlend*` pass.
    pub blend: bool,
    pub kind: MaterialKind,
    /// Only in the textured one (`DrawPrimT`): the texture of the face, passed as it came.
    pub texture: Option<TextureResolution>,
    /// A triangle of the fan.
    pub triangle: [usize; 3],
    /// `DrawClipPrim*` (Clip with `+0x0e != 0x8000`; Layered through `ProjectClipPrim`).
    pub crop: bool,
}

pub trait ModelDrawer {
    fn set_alpha(&mut self, mode: u32, value: u8);
    fn submit(&mut self, s: &ModelSubmission);
}

/// What the drawing did (for the tests).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ModelReport {
    pub faces: usize,
    pub triangles: usize,
    pub cut: usize,
}

/// One pass of the model (`alpha` = the `Blend`). Per face: without `without_cull`, the one that
/// failed the cull is skipped.
pub fn draw_model(
    m: &Model,
    v: Routine,
    alpha: bool,
    d: &mut dyn ModelDrawer,
) -> ModelReport {
    let mut r = ModelReport::default();
    for f in &m.faces {
        if !f.without_cull && !f.passed_cull {
            r.cut += 1;
            continue;
        }
        let mut kind = material_code(f.code);
        if alpha {
            // `DrawModelBlend*`: filter `0x4a7900[code] & 0x608` (codes 3, 9, 10); always
            // `DrawPrimT`.
            if (1u32 << (f.code & 0x1f)) & 0x608 == 0 {
                continue;
            }
            kind = MaterialKind::Textured;
        } else if kind == MaterialKind::Transparent {
            d.set_alpha(1, 0x80);
        }
        let crop = match v {
            Routine::Direct => false,
            Routine::Clip => f.partial_crop,
            // `+0x0e == 0x8000` -> no clipping; 0x8010 (crosses the near plane) -> the slow path.
            Routine::Layered => f.partial_crop,
        };
        for t in fan_triangles(f.first, f.corners) {
            d.submit(&ModelSubmission {
                variant: v,
                blend: alpha,
                kind,
                texture: (!alpha && kind == MaterialKind::Textured).then_some(f.texture),
                triangle: t,
                crop,
            });
            r.triangles += 1;
        }
        r.faces += 1;
    }
    r
}

/// Both passes of a model: the opaque one and, only with `0x6eadd8 == 1`, the `Blend` after it.
pub fn draw_model_in_passes(
    m: &Model,
    material_d4: u32,
    transparencies_on: bool,
    d: &mut dyn ModelDrawer,
) -> (ModelReport, Option<ModelReport>) {
    let v = model_routine(material_d4);
    let a = draw_model(m, v, false, d);
    let b = transparencies_on.then(|| draw_model(m, v, true, d));
    (a, b)
}

#[cfg(test)]
mod tests_dr06 {
    use super::*;
    use lm24_engine::car::Car;

    #[derive(Default)]
    struct R {
        v: Vec<ModelSubmission>,
        alphas: Vec<(u32, u8)>,
    }
    impl ModelDrawer for R {
        fn set_alpha(&mut self, mode: u32, value: u8) {
            self.alphas.push((mode, value));
        }
        fn submit(&mut self, s: &ModelSubmission) {
            self.v.push(s.clone());
        }
    }

    fn face(corners: usize, code: u8) -> ModelFace {
        ModelFace {
            corners,
            first: 10,
            code,
            texture: TextureResolution::Invalid { index: 7 },
            without_cull: false,
            passed_cull: true,
            partial_crop: false,
        }
    }
    fn model(f: Vec<ModelFace>) -> Model {
        Model { faces: f }
    }

    #[test]
    fn model_variant_comes_from_d4() {
        assert_eq!(model_routine(0), Routine::Direct);
        assert_eq!(model_routine(1), Routine::Clip);
        assert_eq!(model_routine(0x10), Routine::Layered);
        assert_eq!(model_routine(0x11), Routine::Layered);
    }

    #[test]
    fn material_model_code() {
        for c in [6, 8, 9, 13] {
            assert_eq!(material_code(c), MaterialKind::Textured, "{c}");
        }
        assert_eq!(material_code(10), MaterialKind::Transparent);
        for c in [0, 1, 2, 3, 11, 12, 14] {
            assert_eq!(material_code(c), MaterialKind::Smooth, "{c}");
        }
        assert_eq!(material_code(0x80 | 6), MaterialKind::Textured);
    }

    #[test]
    fn model_kind_decides_prim_and_alpha() {
        let mut r = R::default();
        draw_model(
            &model(vec![face(3, 6), face(3, 10), face(3, 0)]),
            Routine::Direct,
            false,
            &mut r,
        );
        assert_eq!(r.v[0].kind, MaterialKind::Textured);
        assert!(r.v[0].texture.is_some());
        assert_eq!(r.v[1].kind, MaterialKind::Transparent);
        assert!(r.v[1].texture.is_none());
        assert_eq!(r.v[2].kind, MaterialKind::Smooth);
        assert!(
            r.v[2].texture.is_none(),
            "the flat one never has a texture (the shell)"
        );
        assert_eq!(r.alphas, vec![(1, 0x80)]);
    }

    #[test]
    fn the_4_corner_model_fan_are_two_triangles() {
        let mut r = R::default();
        let rel = draw_model(
            &model(vec![face(4, 6), face(3, 6)]),
            Routine::Direct,
            false,
            &mut r,
        );
        let t: Vec<_> = r.v.iter().map(|s| s.triangle).collect();
        assert_eq!(t, vec![[10, 11, 12], [10, 12, 13], [10, 11, 12]]);
        assert_eq!((rel.faces, rel.triangles), (2, 3));
    }

    #[test]
    fn model_three_passes_crop_from_different_mode() {
        let mut f = face(3, 6);
        f.partial_crop = true;
        let m = model(vec![f, face(3, 6)]);
        let rec = |v| {
            let mut r = R::default();
            draw_model(&m, v, false, &mut r);
            r.v.iter().map(|s| s.crop).collect::<Vec<_>>()
        };
        assert_eq!(rec(Routine::Direct), vec![false, false]);
        assert_eq!(rec(Routine::Clip), vec![true, false]);
        assert_eq!(rec(Routine::Layered), vec![true, false]);
    }

    #[test]
    fn model_blend_filter_0x608_always_textured_without_set_alpha() {
        let m = model(vec![face(3, 6), face(3, 10), face(3, 3), face(3, 9)]);
        let mut r = R::default();
        draw_model(&m, Routine::Direct, true, &mut r);
        assert!(r.alphas.is_empty());
        assert_eq!(r.v.len(), 3, "only codes 3, 9, 10");
        assert!(r
            .v
            .iter()
            .all(|s| s.blend && s.kind == MaterialKind::Textured && s.texture.is_none()));
    }

    #[test]
    fn model_blend_only_with_6eadd8_is_after_opaque() {
        let m = model(vec![face(3, 10)]);
        let mut r = R::default();
        let (_, b) = draw_model_in_passes(&m, 0, false, &mut r);
        assert!(b.is_none());
        assert!(r.v.iter().all(|s| !s.blend));
        let mut r = R::default();
        let (_, b) = draw_model_in_passes(&m, 1, true, &mut r);
        assert!(b.is_some());
        assert_eq!(
            r.v.iter().map(|s| s.blend).collect::<Vec<_>>(),
            vec![false, true]
        );
        assert!(r.v.iter().all(|s| s.variant == Routine::Clip));
    }

    #[test]
    fn model_face_outside_cull_does_not_arrive_but_without_cull_arrives_always() {
        let mut outside = face(3, 6);
        outside.passed_cull = false;
        let mut headlight = outside;
        headlight.without_cull = true;
        let mut r = R::default();
        let rel = draw_model(&model(vec![outside, headlight]), Routine::Direct, false, &mut r);
        assert_eq!((rel.faces, rel.cut, r.v.len()), (1, 1, 1));
    }

    #[test]
    fn face_model_texture_passes_such_how_came() {
        let mut r = R::default();
        let rel = draw_model(&model(vec![face(3, 6)]), Routine::Direct, false, &mut r);
        assert_eq!(rel.faces, 1);
        assert_eq!(
            r.v[0].texture,
            Some(TextureResolution::Invalid { index: 7 })
        );
    }

    fn real_cars() -> Option<Vec<Car>> {
        let root = lm24_core::game_dir::root();
        if !lm24_core::game_dir::exists(&root) {
            eprintln!("[skip] no game installation");
            return None;
        }
        let b = std::fs::read(lm24_core::game_dir::cars_trk(&root)).ok()?;
        Some(
            Car::names(&b)
                .iter()
                .map(|n| Car::from_bytes(&b, n).unwrap())
                .collect(),
        )
    }

    fn classes(c: &Car, from: usize, until: usize) -> [usize; 3] {
        let mut k = [0; 3];
        for t in &c.triangles()[from..until] {
            match material_code(t.code) {
                MaterialKind::Smooth => k[0] += 1,
                MaterialKind::Textured => k[1] += 1,
                MaterialKind::Transparent => k[2] += 1,
            }
        }
        k
    }

    #[test]
    fn real_model_classes_and_face_count() {
        let Some(cs) = real_cars() else { return };
        let per_ = |n: &str| cs.iter().find(|c| c.name == n).unwrap();
        let all = |c: &Car| classes(c, 0, c.triangles().len());
        assert_eq!(all(per_("LMCAR01")), [455, 625, 0]);
        assert_eq!(all(per_("LMCAR08")), [503, 529, 8]);
        assert_eq!(per_("LMCAR08").triangles().len(), 1040);
        assert_eq!(
            per_("LMCAR02").mesh.faces.len(),
            1057,
            "+0x22 = faces, not groups"
        );
        for (n, expected) in [
            ("LMCAR03", [81, 417, 4]),
            ("LMCAR67", [202, 164, 7]),
            ("LMCAR08", [109, 364, 4]),
            ("LMCAR01", [87, 397, 0]),
        ] {
            let c = per_(n);
            let (from, until) = c.lod_strip(0);
            assert_eq!(classes(c, from, until), expected, "{n}");
        }
    }

    #[test]
    fn real_model_strip_and_without_cull() {
        let Some(cs) = real_cars() else { return };
        let per_ = |n: &str| cs.iter().find(|c| c.name == n).unwrap();
        for (n, tam) in [("LMCAR03", 502), ("LMCAR67", 373), ("LMCAR01", 484)] {
            let (from, until) = per_(n).lod_strip(0);
            assert_eq!(until - from, tam, "{n}");
        }
        let without_cull = |c: &Car| {
            let (from, until) = c.lod_strip(0);
            c.triangles()[from..until]
                .iter()
                .filter(|t| t.without_cull)
                .count()
        };
        assert_eq!(without_cull(per_("LMCAR02")), 24);
        for n in ["LMCAR03", "LMCAR08", "LMCAR67"] {
            assert_eq!(without_cull(per_(n)), 0, "{n}");
        }
        assert_eq!(cs.iter().map(without_cull).sum::<usize>(), 221);
    }
}

// ---- the effects (`FUN_0045d380`, step 11); the sun (step 10) is in `sun.rs` ----
/// An entry of the list `0x706540` (`CameraFlashDesc`, 0x10 B): the crowd flash, `{i32 x, y, z}` in
/// world units.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Effect {
    pub x: i32,
    pub y: i32,
    pub z: i32,
}

/// The limit of the list (`CMP [0x706720], 0x1e`).
pub const MAX_EFFECTS: usize = 30;

/// The camera for the effects: position `0x6fd418/41c/420`, rows `0x6fd43a/440/446` (the 3rd
/// already negated), focal length.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct EffectView {
    pub camera: [i32; 3],
    pub line1: [i16; 3],
    pub line2: [i16; 3],
    pub neg_line3: [i16; 3],
    pub focal: f32,
    pub center: [f32; 2],
}

/// A projected quad: centre, half edge `h` and depth.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ProjectedEffect {
    pub sx: f32,
    pub sy: f32,
    pub h: f32,
    pub depth: f32,
}

pub trait EffectDrawer {
    /// `DrawClipPrimT(4, DAT_006f53c0, buf)` do *flash* `e`.
    fn clip_prim_t(&mut self, e: &Effect, p: &ProjectedEffect);
}

fn dot_q12(l: [i16; 3], d: [i64; 3]) -> f32 {
    ((l[0] as i64 * d[0] + l[1] as i64 * d[1] + l[2] as i64 * d[2]) >> 12) as f32
}

/// `0x45d44c`-`0x45d4ff`: `depth = (l3.d >> 12) - 100`; `depth <= 128` clips; `h =
/// focal*200/depth`.
pub fn project_effect(e: &Effect, v: &EffectView) -> Option<ProjectedEffect> {
    let d = [
        e.x as i64 - v.camera[0] as i64,
        e.y as i64 - v.camera[1] as i64,
        e.z as i64 - v.camera[2] as i64,
    ];
    let depth = dot_q12(v.neg_line3, d) - 100.0;
    if depth <= 128.0 {
        return None;
    }
    Some(ProjectedEffect {
        sx: v.focal * dot_q12(v.line1, d) / depth + v.center[0],
        sy: v.center[1] - v.focal * dot_q12(v.line2, d) / depth,
        h: v.focal * 200.0 / depth,
        depth: depth,
    })
}

/// Only without fog (`0x6fd856 == 0`) and not paused; one quad per entry (max 30), in order 0..n.
pub fn draw_effects(
    fog: bool,
    pause: bool,
    effects: &[Effect],
    view: &EffectView,
    d: &mut dyn EffectDrawer,
) -> usize {
    if fog || pause {
        return 0;
    }
    let mut n = 0;
    for (e, p) in effects
        .iter()
        .take(MAX_EFFECTS)
        .filter_map(|e| project_effect(e, view).map(|p| (e, p)))
    {
        d.clip_prim_t(e, &p);
        n += 1;
    }
    n
}

#[cfg(test)]
mod tests_dr08 {
    use super::*;

    #[derive(Default)]
    struct R {
        ev: Vec<String>,
    }
    impl EffectDrawer for R {
        fn clip_prim_t(&mut self, _: &Effect, _: &ProjectedEffect) {
            self.ev.push("effect".into());
        }
    }
    fn n(ev: &[String], s: &str) -> usize {
        ev.iter().filter(|e| *e == s).count()
    }
    fn view() -> EffectView {
        EffectView {
            camera: [0, 0, 0],
            line1: [4096, 0, 0],
            line2: [0, 4096, 0],
            neg_line3: [0, 0, 4096],
            focal: 500.0,
            center: [320.0, 240.0],
        }
    }
    fn list(k: usize) -> Vec<Effect> {
        vec![
            Effect {
                x: 0,
                y: 0,
                z: 1000
            };
            k
        ]
    }

    #[test]
    fn effects_with_fog_no() {
        let mut d = R::default();
        assert_eq!(
            draw_effects(true, false, &list(5), &view(), &mut d),
            0
        );
        assert_eq!(n(&d.ev, "effect"), 0);
    }

    #[test]
    fn effects_without_fog_is_without_pause_all() {
        let mut d = R::default();
        draw_effects(false, false, &list(5), &view(), &mut d);
        assert_eq!(n(&d.ev, "effect"), 5);
    }

    #[test]
    fn effects_in_pause_no() {
        let mut d = R::default();
        draw_effects(false, true, &list(5), &view(), &mut d);
        assert_eq!(n(&d.ev, "effect"), 0);
    }

    #[test]
    fn effects_max_30_is_crop_per_depth() {
        let mut d = R::default();
        assert_eq!(
            draw_effects(false, false, &list(40), &view(), &mut d),
            30
        );
        let v = view();
        assert!(project_effect(&Effect { x: 0, y: 0, z: 228 }, &v).is_none());
        assert!(project_effect(&Effect { x: 0, y: 0, z: 229 }, &v).is_some());
    }

    #[test]
    fn effect_size_is_only_perspective() {
        let p = project_effect(
            &Effect {
                x: 0,
                y: 0,
                z: 1100,
            },
            &view(),
        )
        .unwrap();
        assert_eq!(p.depth, 1000.0);
        assert_eq!(p.h, 500.0 * 200.0 / 1000.0);
        assert_eq!((p.sx, p.sy), (320.0, 240.0));
        let q = project_effect(
            &Effect {
                x: 100,
                y: 100,
                z: 1100,
            },
            &view(),
        )
        .unwrap();
        assert_eq!((q.sx, q.sy), (370.0, 190.0));
    }

}
