//! The race HUD in the Bevy window. Translates the [`HudController`] of the pure module
//! [`crate::race_hud`] into UI nodes, in pixels of the original scaled by the height of the window
//! ([`HudScreen`]): nothing is stretched, and each piece stays at its margin or at the centre, as
//! the original does with the `W` and the `Cx` of the screen.
//!
//! - Sprites: record of the table of the `.trk` (`track_table`), texture = id `99 + n` = the `n`-th
//!   of
//!   the `.tex` of the track, with the uv rectangle of the record.
//! - Labels: `FUN_0048f420` (centred) in the font `0x6fb74c` (table 3 of the `.trk`).
//! - Times: `FUN_0041a060`, right aligned in the font of the timer (`0x6fb738`, table 1),
//!   `M:SS.cc`.
//! - Bars (`FUN_004195f0`): background RGB(23,65,67), fill RGB(9,237,251).
//! - Gear and speed use table 6 (`DAT_006fb748`), the timer 1, the split 2 and the arrows 0.

use bevy::asset::RenderAssetUsages;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension};
use lm24_data::tex::TexFile;
use lm24_data::trk::TrkFile;

use crate::race_hud::{
    arm_in_meta, arm_in_gate, stopwatch, top_strip, visible_strip,
    last_time_lines, right_panel, left_panel, label,
    track_table, game_speed, x_aligned, Align, Bar, HudController,
    StopwatchInput, InstrumentInput, HudFont, LapHistory, LapPanel,
    HudRecord, RecordSplits, SpeedSmoother, FULL_BAR, BACKGROUND_FUEL,
    BEST_LABEL, LAP_LABEL_RECORD, LAST_LABEL_TIMES, RPM_MAX_WIDTH, WIDTH_FUEL_MAX,
};
use crate::branch_binding::RaceSession;
use crate::menus::{Phase, AppMenus};

/// The height of the virtual screen of the HUD (`DAT_006c9f94` at 640x480).
const HEIGHT: i32 = 480;

/// **Debug (not in the original):** the key that hides and shows the race HUD (clean recordings).
pub const HIDE_HUD_KEY: KeyCode = KeyCode::F10;

/// 0 = not read yet; 1 = visible; 2 = hidden. Starts hidden with `LM24_NO_HUD=1`.
static HUD_HIDDEN: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);

/// The race HUD is hidden ([`HIDE_HUD_KEY`] or `LM24_NO_HUD=1`).
pub fn hud_hidden() -> bool {
    use std::sync::atomic::Ordering::Relaxed;
    match HUD_HIDDEN.load(Relaxed) {
        0 => {
            let yes = std::env::var("LM24_NO_HUD").ok().is_some_and(|v| no_hud_on(&v));
            HUD_HIDDEN.store(u8::from(yes) + 1, Relaxed);
            yes
        }
        v => v == 2,
    }
}

/// The value of `LM24_NO_HUD`: anything but empty and `0` switches it on.
fn no_hud_on(value: &str) -> bool {
    let v = value.trim();
    !v.is_empty() && v != "0"
}

/// The width `W` of the virtual screen of the HUD for a window: the height is always 480 and the
/// width follows the proportion.
pub fn hud_width(ratio: f32) -> i32 {
    if ratio.is_finite() {
        ((HEIGHT as f32 * ratio).round() as i32).max(640)
    } else {
        640
    }
}

/// The virtual screen of the HUD: `W` (`DAT_006c9f98`), `Cx` (`DAT_006c9f8c`, `W/2`) and the window
/// pixels per unit.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HudScreen {
    pub w: i32,
    pub cx: i32,
    pub scale: (f32, f32),
}

impl HudScreen {
    pub fn from_window(width: f32, height: f32) -> HudScreen {
        let height = height.max(1.0);
        let w = hud_width(width / height);
        HudScreen {
            w,
            cx: w / 2,
            scale: (width / w as f32, height / HEIGHT as f32),
        }
    }

    /// The reference screen `(W, 480)` of the rectangles of `engine_screens`.
    pub fn canvas(&self) -> [f32; 2] {
        [self.w as f32, HEIGHT as f32]
    }
}

/// Marks the entities of the HUD (rebuilt in every frame; if they come out the same, the previous
/// tree stays, see [`swap_the_hud`]).
#[derive(Component)]
pub struct HudPiece;

/// The root made in this frame, until [`swap_the_hud`] compares it with the previous frame's.
#[derive(Component)]
pub struct NewHudRoot;

/// The `ImageNode` of a piece: the color, the image, the atlas (only whether there is one), the
/// flips, the rectangle, the mode and the box.
type ImageView = (Color, AssetId<Image>, bool, bool, bool, Option<Rect>, NodeImageMode, VisualBox);

/// The HUD roots of the previous frame.
type OldHudRoots = (With<HudPiece>, Without<ChildOf>, Without<NewHudRoot>);

/// What is seen of a HUD piece, to compare two trees: the depth, the `Node`, the image (field by
/// field: `ImageNode` has no `PartialEq`), the background color, the add material (by content:
/// each frame makes a new one) and the draw orders.
#[derive(PartialEq)]
struct PieceView {
    depth: u32,
    node: Node,
    image: Option<ImageView>,
    background: Option<Color>,
    sum: Option<Option<(Vec4, Vec4, AssetId<Image>)>>,
    z: Option<i32>,
    z_global: Option<i32>,
}

type PieceParts<'a> = (
    &'a Node,
    Option<&'a ImageNode>,
    Option<&'a BackgroundColor>,
    Option<&'a MaterialNode<lm24_render_bevy::ui_add::SumInUi>>,
    Option<&'a ZIndex>,
    Option<&'a GlobalZIndex>,
    Option<&'a Children>,
);

/// The tree from `root`, in the order of the children (the drawing order).
fn tree_view(
    root: Entity,
    pieces: &Query<PieceParts>,
    sums: Option<&Assets<lm24_render_bevy::ui_add::SumInUi>>,
) -> Vec<PieceView> {
    let mut v = Vec::new();
    let mut stack = vec![(root, 0u32)];
    while let Some((e, depth)) = stack.pop() {
        let Ok((node, image, background, sum, z, zg, children)) = pieces.get(e) else {
            continue;
        };
        v.push(PieceView {
            depth,
            node: node.clone(),
            image: image.map(|i| {
                (
                    i.color,
                    i.image.id(),
                    i.texture_atlas.is_some(),
                    i.flip_x,
                    i.flip_y,
                    i.rect,
                    i.image_mode.clone(),
                    i.visual_box,
                )
            }),
            background: background.map(|b| b.0),
            sum: sum.map(|m| sums.and_then(|a| a.get(&m.0)).map(|x| (x.color, x.rect, x.texture.id()))),
            z: z.map(|z| z.0),
            z_global: zg.map(|z| z.0),
        });
        if let Some(c) = children {
            stack.extend(c.iter().rev().map(|c| (c, depth + 1)));
        }
    }
    v
}

/// How many times [`swap_the_hud`] kept the previous tree (`[0]`) and how many times it swapped it
/// (`[1]`), for the `frame_measure` instrument.
pub static HUD_SWAPS: [std::sync::atomic::AtomicU32; 2] =
    [std::sync::atomic::AtomicU32::new(0), std::sync::atomic::AtomicU32::new(0)];

/// Only one HUD tree stays: if this frame's is the same as the previous one, the new one is
/// despawned and the old one stays (Bevy does not redo the layout, the boxes or the materials); if
/// it changed, the old one is despawned. Runs right after [`draw_race_hud`], which still runs in
/// every frame.
pub fn swap_the_hud(
    mut commands: Commands,
    new_roots: Query<Entity, With<NewHudRoot>>,
    old_roots: Query<Entity, OldHudRoots>,
    pieces: Query<PieceParts>,
    sums: Option<Res<Assets<lm24_render_bevy::ui_add::SumInUi>>>,
) {
    let Some(new) = new_roots.iter().next() else {
        return;
    };
    let old: Vec<Entity> = old_roots.iter().collect();
    let same = match old.as_slice() {
        [o] => {
            let a = tree_view(*o, &pieces, sums.as_deref());
            let b = tree_view(new, &pieces, sums.as_deref());
            // A material that is not in the assets cannot be compared: rebuild.
            a == b && !b.iter().any(|p| p.sum == Some(None))
        }
        _ => false,
    };
    HUD_SWAPS[usize::from(!same)].fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    if same {
        commands.entity(new).despawn();
    } else {
        for o in old {
            commands.entity(o).despawn();
        }
        commands.entity(new).remove::<NewHudRoot>();
    }
}

/// The `ZIndex` of the top strip: below that of any HUD command (`index − total`).
const TOP_STRIP_Z: i32 = -(1 << 20);

thread_local! {
    /// The root of this frame (see [`piece`]); set at the start of [`draw_race_hud`].
    static HUD_ROOT: std::cell::Cell<Option<Entity>> = const { std::cell::Cell::new(None) };
}

/// A piece of the HUD: child of the root of the frame. Bevy sorts the UI roots with an unstable
/// sort, so only the children of one root keep the drawing order.
fn piece() -> (HudPiece, ChildOf) {
    let root = HUD_ROOT
        .with(std::cell::Cell::get)
        .expect("piece() outside draw_race_hud");
    (HudPiece, ChildOf(root))
}

/// A sprite ready to draw: position/size in pixels of the original and the rectangle in pixels of
/// the texture.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SpritePx {
    pub x: i32,
    pub y: i32,
    pub width: f32,
    pub height: f32,
    /// `(u0*w, v0*h, u1*w, v1*h)` in the texture.
    pub rect: [f32; 4],
}

/// Translates the commands into sprites. `tex_dims[n]` = (width, height) of the `n`-th texture of
/// the `.tex`.
pub fn translate_controls(
    cmds: &[HudController],
    records: &[HudRecord],
    tex_dims: &[(u32, u32)],
) -> (Vec<SpritePx>, usize) {
    let mut v = Vec::new();
    let mut omitted = 0;
    for c in cmds {
        let HudController::Sprite { record, x, y } = c else {
            omitted += 1;
            continue;
        };
        let Some(r) = records.get(*record) else {
            omitted += 1;
            continue;
        };
        let Some((w, h)) = r.index_in_tex().and_then(|i| tex_dims.get(i)).copied() else {
            omitted += 1;
            continue;
        };
        let [u0, v0, u1, v1] = r.uv;
        v.push(SpritePx {
            x: *x,
            y: *y,
            width: f32::from(r.width),
            height: f32::from(r.height),
            rect: [u0 * w as f32, v0 * h as f32, u1 * w as f32, v1 * h as f32],
        });
    }
    (v, omitted)
}

/// What is loaded once per race.
struct Loaded {
    records: Vec<HudRecord>,
    dims: Vec<(u32, u32)>,
    images: Vec<Option<Handle<Image>>>,
    /// The fonts of the `.trk` in use: (font, block of `0x1800` bytes, "flag" = height).
    fonts: Vec<(HudFont, Vec<u8>, i16)>,
}

#[derive(Default)]
pub struct HudState {
    loaded: Option<Option<Loaded>>,
    /// The table of the model names (`crate::model_names`), read from `lemans.exe` once; empty if
    /// it cannot be read.
    model_names: Option<Vec<crate::model_names::ModelNames>>,
    /// Dynamic texts already rasterised (times, gear, speed): text -> (image, width, height).
    texts: std::collections::HashMap<String, (Handle<Image>, f32, f32)>,
    /// The finished laps (`LapHistory::observe`), for the "last times" panel.
    history: LapHistory,
    /// State per engine step of the timer/speed.
    smoother: SpeedSmoother,
    shown_vel: i32,
    panel: LapPanel,
    last_step: u64,
    n_times: usize,
    n_crossings: usize,
    /// `+0x208c/d/e`: `[finish line, gate 1, gate 2]` of this lap (see `draw_race_hud`).
    gates: [bool; 3],
    /// `DAT_004bc624`: the lap record (from the `.rec` or the defaults of Practice; see
    /// `record_in_start`).
    lap_record: Option<u32>,
    /// The starting `DAT_004bcc40`: the loaded record, or 10000 (`FUN_0042ddf0`).
    start_bcc40: i32,
    /// The notices of `FUN_0041b240` ([`crate::race_notices`]).
    notices: crate::race_notices::NoticeState,
    /// The record of this race was already read (reset on restart).
    loaded_record: bool,
    /// Raw `DAT_004bc624/628/62c` (`-1` = no time) as they were left: they are globals of the game,
    /// so they go from one race to the next.
    raw_record: [i32; 3],
    /// The line of the 1st frame of the arrival was already given (reset outside the arrival).
    given_arrival_line: bool,
    reference: Option<u32>,
    last_in_gate: Option<u32>,
    /// Splits of the record (`DAT_004bc628/62c`) and of the current lap.
    splits: RecordSplits,
    /// `DAT_004b06c0` kept between frames (only advances with `POSITION_ON_STRIP`).
    counter_4b06c0: i32,
    /// The `0x6fd860` (the drawing counter) of the last strip: `FUN_0041bdc0` runs once per
    /// `RaceFrame` (30 per second), and this system once per Bevy cycle (60 to 240).
    last_strip_frame: i64,
    /// The `0x6fd860` of the last 24 Hours overlay and what it drew: `FUN_0041a510` runs once per
    /// `RaceFrame`; screen frames without a new `RaceFrame` repeat it.
    last_overlay_frame: i64,
    overlay_controls: Vec<crate::race_hud::HudController>,
    /// `DAT_006c1a78`: 1 in the `CarGateHit` of the player (0x47c9ac), 0 in `FUN_0042baa0` at the
    /// start of each `RaceFrame`.
    flag_6c1a78: bool,
    /// `scars.dat` (`Data\Gfx`), read once; `Some(None)` if it could not be read.
    scars: Option<Option<lm24_data::gfx_dat::GfxDat>>,
    /// The icons already made, by `nn` (`None` = no icon for that model).
    icons: std::collections::HashMap<i32, Option<Handle<Image>>>,
    /// The top overlay of the 24 Hours (`DAT_004b05c4..0x4b06b0`).
    overlay: crate::overlay_24h::OverlayState,
    /// How many `DAT_006c1a98 = 1` of `CarGateHit` the overlay already read
    /// (`StepSession::counter_6c1a98`).
    read_6c1a98: u32,
    /// The `StepSession::season_40ce60` seen: when it changes, `FUN_0040ce60` ran.
    season_40ce60: u32,
    /// The strip of the Challenge (`DAT_004a92c0`, `4a92ac`, `4a9368`, `4a9378`).
    ribbon: crate::challenge_ribbon::RibbonState,
    /// The `0x6fd860` of the last ribbon: it moves once per `RaceFrame`, not per Bevy cycle.
    last_frame_of_ribbon: i64,
    /// The credits of the demonstration (`4a92c4`/`4a92a8`/`4a92a4`); `None` until type 8 starts.
    credits: Option<crate::attract_credits::CreditsState>,
    /// The texts of the credits of `lemans.exe` (read once; `Some(None)` = no installation).
    credits_texts: Option<Option<crate::attract_credits::CreditsTexts>>,
}

/// Reads the table of the model names (`crate::model_names`) of `lemans.exe` once.
fn ensure_names(state: &mut HudState, game: Option<&crate::Game>) {
    if state.model_names.is_some() {
        return;
    }
    let read = game.map_or_else(
        || Err("no game".to_string()),
        |j| crate::model_names::from_install(&j.runtime.root),
    );
    match &read {
        Ok(n) => println!(
            "model names: {} records of lemans.exe ({} with a team)",
            n.len(),
            n.iter().filter(|r| !r[1].is_empty()).count()
        ),
        Err(e) => println!("model names: none ({e})"),
    }
    state.model_names = Some(read.unwrap_or_default());
}

/// The icon of model `nn` (`d3ddll.dll` `LoadSmallCarTexture`): the record `CAR_ICON_RECORD[nn]` of
/// `scars.dat`.
fn ensure_icon(
    state: &mut HudState,
    game: Option<&crate::Game>,
    nn: i32,
    images: &mut Assets<Image>,
) {
    if state.icons.contains_key(&nn) {
        return;
    }
    if state.scars.is_none() {
        let read = game.and_then(|j| {
            let p = j.runtime.root.join("Data").join("Gfx").join("scars.dat");
            lm24_data::gfx_dat::GfxDat::open(&p)
                .map_err(|e| println!("hud: scars.dat could not be read ({}): {e:?}", p.display()))
                .ok()
        });
        state.scars = Some(read);
    }
    let done = usize::try_from(nn)
        .ok()
        .and_then(lm24_data::gfx_dat::icon_record)
        .and_then(|r| {
            let d = state.scars.as_ref()?.as_ref()?;
            let im = d.image(r)?;
            Some(image(
                u32::from(im.width),
                u32::from(im.height),
                im.rgba8_how_icon(d.data()),
                images,
            ))
        });
    println!("hud: icon of nn {nn}: {}", if done.is_some() { "made" } else { "no icon" });
    state.icons.insert(nn, done);
}

/// One glyph (or several) of a font of the `.trk` as UI nodes.
#[allow(clippy::too_many_arguments)]
fn draw_text_trk(
    commands: &mut Commands,
    c: &Loaded,
    scale: (f32, f32),
    (x, y): (i32, i32),
    text: &str,
    font: HudFont,
    alignment: Align,
    color: (u8, u8, u8),
    alpha: u8,
) {
    draw_text_trk_with(
        commands,
        c,
        scale,
        (x, y),
        text,
        font,
        alignment,
        color,
        alpha,
        crate::race_hud::SPACING,
    );
}

/// `FUN_0048f1a0`: text enlarged by `factor` (Q12, `0x2000` = 2x) and centred at `(x, y)`.
#[allow(clippy::too_many_arguments)]
fn draw_text_enlarged_trk(
    commands: &mut Commands,
    mut sum: Option<&mut Assets<lm24_render_bevy::ui_add::SumInUi>>,
    c: &Loaded,
    (sx, sy): (f32, f32),
    (x, y): (i32, i32),
    text: &str,
    font: HudFont,
    (r, g, b): (u8, u8, u8),
    alpha: u8,
    spacing: i32,
    factor: i32,
) {
    let Some((_, block, flag)) = c.fonts.iter().find(|f| f.0 == font) else {
        return;
    };
    let e_w = if *flag == 0xd { spacing - 1 } else { spacing };
    let w = crate::race_hud::compose_text_with(block, text, e_w).1;
    let mut px = x - ((w * factor) >> 13);
    let mut py = y - ((factor * i32::from(*flag)) >> 13);
    if *flag == 0xd {
        py -= 2;
    }
    for ch in text.chars() {
        let ch = u32::from(ch).min(255) as u8;
        let Some(gl) = crate::race_hud::TrkGlyph::from_block(block, ch) else {
            px += ((spacing + crate::race_hud::ADVANCE_WITHOUT_EXTRA_GLYPH) * factor) >> 12;
            continue;
        };
        let lw = (i32::from(gl.width) * factor) >> 12;
        let lh = (i32::from(gl.height) * factor) >> 12;
        if let Some(i) = gl.index_in_tex() {
            if let (Some(Some(img)), Some((tw, th))) = (c.images.get(i), c.dims.get(i)) {
                let [u0, v0, u1, v1] = gl.uv;
                let (tw, th) = (*tw as f32, *th as f32);
                let node = Node {
                    position_type: PositionType::Absolute,
                    left: Val::Px(px as f32 * sx),
                    top: Val::Px(py as f32 * sy),
                    width: Val::Px(lw as f32 * sx),
                    height: Val::Px(lh as f32 * sy),
                    ..default()
                };
                if let Some(sums) = sum.as_deref_mut() {
                    let m = lm24_render_bevy::ui_add::SumInUi::from_bytes(
                        img.clone(),
                        [u0, v0, u1, v1],
                        (r, g, b),
                        alpha,
                    );
                    commands.spawn((piece(), node, MaterialNode(sums.add(m))));
                    px += ((i32::from(gl.width) + spacing) * factor) >> 12;
                    continue;
                }
                commands.spawn((
                    piece(),
                    node,
                    ImageNode {
                        image: img.clone(),
                        color: lm24_render_bevy::raw_color::rgba_u8(r, g, b, alpha),
                        rect: Some(Rect::new(tw * u0, th * v0, tw * u1, th * v1)),
                        image_mode: NodeImageMode::Stretch,
                        ..default()
                    },
                ));
            }
        }
        px += ((i32::from(gl.width) + spacing) * factor) >> 12;
    }
}

/// [`draw_text_trk`] with the spacing between glyphs (the 4th argument of `FUN_0048ee70`).
#[allow(clippy::too_many_arguments)]
fn draw_text_trk_with(
    commands: &mut Commands,
    c: &Loaded,
    (sx, sy): (f32, f32),
    (x, y): (i32, i32),
    text: &str,
    font: HudFont,
    alignment: Align,
    (r, g, b): (u8, u8, u8),
    alpha: u8,
    spacing: i32,
) {
    for gl in text_glyphs(c, (x, y), text, font, alignment, spacing) {
        commands.spawn((
            piece(),
            Node {
                position_type: PositionType::Absolute,
                left: Val::Px(gl.x as f32 * sx),
                top: Val::Px(gl.y as f32 * sy),
                width: Val::Px(gl.w * sx),
                height: Val::Px(gl.h * sy),
                ..default()
            },
            ImageNode {
                image: gl.image,
                color: lm24_render_bevy::raw_color::rgba_u8(r, g, b, alpha),
                rect: Some(gl.rect),
                image_mode: NodeImageMode::Stretch,
                ..default()
            },
        ));
    }
}

/// A glyph ready for the screen: the corner and the size in pixels of the original, the page of the
/// `.tex` and the rectangle in it.
struct GlyphPx {
    x: i32,
    y: i32,
    w: f32,
    h: f32,
    image: Handle<Image>,
    rect: Rect,
    uv: [f32; 4],
}

/// Where each glyph of `text` goes (`FUN_0048ee70`, with the alignment of the caller).
#[derive(Default)]
struct PiecesOfContinue(Vec<crate::pit_panel::PitPiece>);

impl crate::frame::Debug for PiecesOfContinue {
    fn zbuffer(&mut self, _mode: u32) {}
    fn panel(&mut self, id: u16, x: i32, y: i32, w: i32, h: i32) {
        self.0.push(crate::pit_panel::PitPiece::Bar {
            id: u32::from(id),
            x,
            y,
            w,
            h,
        });
    }
    fn text(&mut self, center: Option<i32>, y: i32, s: &str) {
        use crate::pit_panel::PitPiece as P;
        self.0.push(match center {
            None => P::Centered {
                font: HudFont::Split,
                y,
                spacing: 1,
                text: s.to_string(),
            },
            Some(x) => P::Text {
                font: HudFont::Split,
                x,
                y,
                align: Align::Center,
                text: s.to_string(),
                color: (0xff, 0xff, 0xff),
                sum: None,
                spacing: 1,
            },
        });
    }
}

/// The width of the text by `FUN_0048edd0` (the same sum as the alignment of [`text_glyphs`]).
fn text_width(c: &Loaded, font: HudFont, text: &str, spacing: i32) -> i32 {
    let Some((_, block, flag)) = c.fonts.iter().find(|f| f.0 == font) else {
        return 0;
    };
    let e = if *flag == 0xd { spacing - 1 } else { spacing };
    crate::race_hud::compose_text_with(block, text, e).1
}

/// CD TRACK with the title of the song (the *Media App* source, improvement): cut with "..." to fit
/// the line.
fn title_that_fits(c: &Loaded, text: &str) -> String {
    let Some((_, block, _)) = c.fonts.iter().find(|f| f.0 == HudFont::Split) else {
        return text.to_string();
    };
    let has = |ch| crate::race_hud::TrkGlyph::from_block(block, u32::from(ch).min(255) as u8).is_some();
    let text: String = text
        .chars()
        .map(|ch| if has(ch) { ch } else { without_accent(ch) })
        .collect();
    cut_to_fit(&text, crate::pause_menu::BAR_WIDTH - 16, |t| {
        text_width(c, HudFont::Split, t, crate::race_hud::SPACING)
    })
}

/// `text`, or its longest beginning that fits in `maximum` with "..." at the end.
fn cut_to_fit(text: &str, maximum: i32, width: impl Fn(&str) -> i32) -> String {
    if width(text) <= maximum {
        return text.to_string();
    }
    let mut t = text.to_string();
    while t.pop().is_some() {
        let short = format!("{}...", t.trim_end());
        if width(&short) <= maximum {
            return short;
        }
    }
    String::new()
}

/// The Latin-1 capital letter without the accent.
fn without_accent(ch: char) -> char {
    match ch {
        'À'..='Å' => 'A',
        'Ç' => 'C',
        'È'..='Ë' => 'E',
        'Ì'..='Ï' => 'I',
        'Ñ' => 'N',
        'Ò'..='Ö' => 'O',
        'Ù'..='Ü' => 'U',
        'Ý' => 'Y',
        c => c,
    }
}

fn text_glyphs(
    c: &Loaded,
    (x, y): (i32, i32),
    text: &str,
    font: HudFont,
    alignment: Align,
    spacing: i32,
) -> Vec<GlyphPx> {
    let mut v = Vec::new();
    let Some((_, block, flag)) = c.fonts.iter().find(|f| f.0 == font) else {
        return v;
    };
    let (glyphs, width) = crate::race_hud::compose_text_with(block, text, spacing);
    // The width of the alignment is that of `FUN_0048edd0`: with the line height 0xd it uses the
    // spacing - 1.
    let width = if *flag == 0xd {
        crate::race_hud::compose_text_with(block, text, spacing - 1).1
    } else {
        width
    };
    let x0 = x_aligned(x, width, alignment);
    // `FUN_0048ee70`: if the line height (`font+0x1800`) is 0xd, it goes up 2 px.
    let y = if *flag == 0xd { y - 2 } else { y };
    for (dx, gl) in glyphs {
        let Some(i) = gl.index_in_tex() else {
            continue;
        };
        let (Some(Some(img)), Some((w, h))) = (c.images.get(i), c.dims.get(i)) else {
            continue;
        };
        let [u0, v0, u1, v1] = gl.uv;
        let (w, h) = (*w as f32, *h as f32);
        v.push(GlyphPx {
            x: x0 + dx,
            y,
            w: f32::from(gl.width),
            h: f32::from(gl.height),
            image: img.clone(),
            rect: Rect::new(w * u0, h * v0, w * u1, h * v1),
            uv: gl.uv,
        });
    }
    v
}

/// Loads the fonts/records of the `.trk` once per race (the HUD and the pause menu).
fn ensure_loaded(
    state: &mut HudState,
    game: Option<&crate::Game>,
    choice: Option<&crate::menus::Choice>,
    images: &mut Assets<Image>,
) {
    if state.loaded.is_none() {
        state.loaded = Some(match (game, choice) {
            (Some(j), Some(e)) => load(j, e, images),
            _ => None,
        });
    }
}

/// A [`crate::pause_menu::Box`] (horizontal gradient of `FUN_00406df0`) in pixels of the original.
fn gradient_box(
    commands: &mut Commands,
    cache: &mut std::collections::HashMap<String, (Handle<Image>, f32, f32)>,
    images: &mut Assets<Image>,
    c: &crate::pause_menu::Box,
    (sx, sy): (f32, f32),
) -> Option<Entity> {
    if c.w <= 0 || c.h <= 0 {
        return None;
    }
    let h = gradient_image(cache, images, c);
    let e = commands.spawn((
        piece(),
        Node {
            position_type: PositionType::Absolute,
            left: Val::Px(c.x as f32 * sx),
            top: Val::Px(c.y as f32 * sy),
            width: Val::Px(c.w as f32 * sx),
            height: Val::Px(c.h as f32 * sy),
            ..default()
        },
        ImageNode {
            image: h,
            image_mode: NodeImageMode::Stretch,
            ..default()
        },
    ));
    Some(e.id())
}

/// The image of a triangle of `DrawPrim(3)` with the colour of the vertices interpolated
/// (barycentric at the pixel centre).
fn triangle_image(
    cache: &mut std::collections::HashMap<String, (Handle<Image>, f32, f32)>,
    images: &mut Assets<Image>,
    points: [(i32, i32); 3],
    colors: [(u8, u8, u8); 3],
) -> (Handle<Image>, i32, i32, i32, i32) {
    let x0 = points.iter().map(|p| p.0).min().unwrap_or(0);
    let y0 = points.iter().map(|p| p.1).min().unwrap_or(0);
    let x1 = points.iter().map(|p| p.0).max().unwrap_or(0);
    let y1 = points.iter().map(|p| p.1).max().unwrap_or(0);
    let (w, h) = ((x1 - x0).max(1), (y1 - y0).max(1));
    let key = format!("triangle:{points:?}:{colors:?}");
    let handle = cache
        .entry(key)
        .or_insert_with(|| {
            let p: Vec<(f32, f32)> =
                points.iter().map(|&(x, y)| ((x - x0) as f32, (y - y0) as f32)).collect();
            let area = (p[1].0 - p[0].0) * (p[2].1 - p[0].1) - (p[2].0 - p[0].0) * (p[1].1 - p[0].1);
            let mut rgba = Vec::with_capacity((w * h) as usize * 4);
            for j in 0..h {
                for i in 0..w {
                    let (px, py) = (i as f32 + 0.5, j as f32 + 0.5);
                    let weight = |a: (f32, f32), b: (f32, f32)| {
                        ((b.0 - a.0) * (py - a.1) - (px - a.0) * (b.1 - a.1)) / area
                    };
                    let l0 = weight(p[1], p[2]);
                    let l1 = weight(p[2], p[0]);
                    let l2 = 1.0 - l0 - l1;
                    if area == 0.0 || l0 < 0.0 || l1 < 0.0 || l2 < 0.0 {
                        rgba.extend_from_slice(&[0, 0, 0, 0]);
                        continue;
                    }
                    let c = |f: fn(&(u8, u8, u8)) -> u8| {
                        (l0 * f32::from(f(&colors[0])) + l1 * f32::from(f(&colors[1]))
                            + l2 * f32::from(f(&colors[2])))
                        .round() as u8
                    };
                    rgba.extend_from_slice(&[c(|c| c.0), c(|c| c.1), c(|c| c.2), 255]);
                }
            }
            (image(w as u32, h as u32, rgba, images), w as f32, h as f32)
        })
        .0
        .clone();
    (handle, x0, y0, w, h)
}

/// The `w x 1` image of a [`crate::pause_menu::Box`], kept in `cache`.
fn gradient_image(
    cache: &mut std::collections::HashMap<String, (Handle<Image>, f32, f32)>,
    images: &mut Assets<Image>,
    c: &crate::pause_menu::Box,
) -> Handle<Image> {
    let key = format!("degrade:{}:{:?}:{:?}", c.w, c.left, c.right);
    cache
        .entry(key)
        .or_insert_with(|| {
            let mut rgba = Vec::with_capacity(c.w as usize * 4);
            for k in 0..c.w {
                let t = (k as f32 + 0.5) / c.w as f32;
                let l = |a: u8, b: u8| (f32::from(a) + (f32::from(b) - f32::from(a)) * t).round() as u8;
                rgba.extend_from_slice(&[
                    l(c.left.0, c.right.0),
                    l(c.left.1, c.right.1),
                    l(c.left.2, c.right.2),
                    255,
                ]);
            }
            (image(c.w as u32, 1, rgba, images), c.w as f32, 1.0)
        })
        .0
        .clone()
}

/// A solid rectangle in pixels of the original.
fn rectangle(
    commands: &mut Commands,
    (x, y, w, h): (f32, f32, f32, f32),
    (sx, sy): (f32, f32),
    (r, g, b): (u8, u8, u8),
) -> Option<Entity> {
    if w <= 0.0 || h <= 0.0 {
        return None;
    }
    let e = commands.spawn((
        piece(),
        Node {
            position_type: PositionType::Absolute,
            left: Val::Px(x * sx),
            top: Val::Px(y * sy),
            width: Val::Px(w * sx),
            height: Val::Px(h * sy),
            ..default()
        },
        BackgroundColor(lm24_render_bevy::raw_color::rgb_u8(r, g, b)),
    ));
    Some(e.id())
}

/// A raw image for the HUD (`lm24_render_bevy::raw_color`): the HUD is drawn on the 3D camera,
/// whose target applies the colour curve.
fn flag_image(
    cache: &mut std::collections::HashMap<String, (Handle<Image>, f32, f32)>,
    images: &mut Assets<Image>,
    square: &[[[f32; 2]; 4]],
    canvas: &HudScreen,
) -> (Handle<Image>, f32, f32) {
    let (sx, sy) = canvas.scale;
    let ys = || square.iter().flatten().map(|p| p[1]);
    let y0 = ys().fold(f32::MAX, f32::min).floor();
    let h = (ys().fold(f32::MIN, f32::max).ceil() - y0).max(1.0);
    let (l, a) = ((canvas.w as f32 * sx).ceil().max(1.0) as i32, (h * sy).ceil().max(1.0) as i32);
    let mut rgba = vec![0u8; (l * a) as usize * 4];
    for q in square {
        let p = q.map(|[x, y]| [x * sx, (y - y0) * sy]);
        let limits = |k: usize, max: i32| {
            let v = p.map(|c| c[k]);
            let less = v.into_iter().fold(f32::MAX, f32::min).floor() as i32;
            let largest = v.into_iter().fold(f32::MIN, f32::max).ceil() as i32;
            less.clamp(0, max)..largest.clamp(0, max)
        };
        for j in limits(1, a) {
            for i in limits(0, l) {
                let (x, y) = (i as f32 + 0.5, j as f32 + 0.5);
                let inside = (0..4).all(|k| {
                    let (u, v) = (p[k], p[(k + 1) % 4]);
                    (v[0] - u[0]) * (y - u[1]) - (v[1] - u[1]) * (x - u[0]) >= 0.0
                });
                if inside {
                    let o = ((j * l + i) * 4) as usize;
                    rgba[o..o + 4].copy_from_slice(&[0x33, 0x33, 0x33, 0xff]);
                }
            }
        }
    }
    let new = raw_image(l as u32, a as u32, rgba);
    let key = "flag of the grid list";
    if let Some((handle, ..)) = cache.get(key) {
        if let Some(mut old) = images.get_mut(handle) {
            *old = new;
            return (handle.clone(), y0, h);
        }
    }
    let handle = images.add(new);
    cache.insert(key.into(), (handle.clone(), l as f32, a as f32));
    (handle, y0, h)
}

fn image(l: u32, a: u32, rgba: Vec<u8>, images: &mut Assets<Image>) -> Handle<Image> {
    images.add(raw_image(l, a, rgba))
}

fn raw_image(l: u32, a: u32, rgba: Vec<u8>) -> Image {
    Image::new(
        Extent3d {
            width: l.max(1),
            height: a.max(1),
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        if rgba.is_empty() { vec![0; 4] } else { rgba },
        lm24_render_bevy::raw_color::FORMAT,
        RenderAssetUsages::default(),
    )
}

fn load(
    game: &crate::Game,
    choice: &crate::menus::Choice,
    images: &mut Assets<Image>,
) -> Option<Loaded> {
    let track = match choice.track {
        Some(n) => game.runtime.tracks.iter().find(|t| t.number == n),
        None => game.runtime.tracks.first(),
    }?;
    let folder = game.runtime.root.join("Data").join(&track.dir_name);
    let trk = TrkFile::open(folder.join(format!("{}.trk", track.dir_name))).ok()?;
    let tex = TexFile::open(folder.join(format!("{}.tex", track.dir_name))).ok()?;
    let records = track_table(&trk);
    let dims = tex.textures.iter().map(|t| (t.width, t.height)).collect();
    // The fonts of the `.trk` (tables 0, 1, 2 and 6) and the pages that their glyphs use.
    let mut fonts = Vec::new();
    let mut pages: Vec<usize> = Vec::new();
    for f in [
        HudFont::Arrows,
        HudFont::Stopwatch,
        HudFont::Split,
        HudFont::Panel,
        HudFont::Label,
        HudFont::Panel4,
        HudFont::Panel5,
    ] {
        let Some(block) = trk.light_block(f.table()) else {
            continue;
        };
        for ch in 0x20..=0xffu8 {
            if let Some(i) =
                crate::race_hud::TrkGlyph::from_block(block, ch).and_then(|g| g.index_in_tex())
            {
                pages.push(i);
            }
        }
        fonts.push((f, block.to_vec(), trk.light_flags[f.table()]));
    }
    // Only decodes the textures used by some record or glyph of the HUD.
    let mut handles: Vec<Option<Handle<Image>>> = vec![None; tex.textures.len()];
    let records_i = records.iter().filter_map(HudRecord::index_in_tex);
    for i in records_i.chain(pages) {
        let Some(i) = Some(i).filter(|i| *i < tex.textures.len()) else {
            continue;
        };
        if handles[i].is_some() {
            continue;
        }
        let t = &tex.textures[i];
        if let Some(rgba) = tex.decode_base_rgba8(t) {
            handles[i] = Some(images.add(Image::new(
                Extent3d {
                    width: t.width,
                    height: t.height,
                    depth_or_array_layers: 1,
                },
                TextureDimension::D2,
                rgba,
                lm24_render_bevy::raw_color::FORMAT,
                RenderAssetUsages::default(),
            )));
        }
    }
    Some(Loaded {
        records,
        dims,
        images: handles,
        fonts,
    })
}

/// The colour of the top and bottom bands of `DrawNameEntry` (`FUN_00406df0(..., 0x11,0x56,0xf1,
/// 0xb,0x2e,0x7f)`).
const NAME_STRIP: ((u8, u8, u8), (u8, u8, u8)) = ((0x11, 0x56, 0xf1), (0x0b, 0x2e, 0x7f));
/// The side of the sprites of `FUN_00403860`/`FUN_00403090` (`x..x+0x28`, `y..y+0x28`).
const NAME_SPRITE_SIDE: f32 = 40.0;

/// The text of one language without the remaining `#`: `FUN_0048ee70` does not draw the `#`.
fn name_text_in_language(text: &str, language: u8) -> String {
    crate::pause_menu::language_section(text, language).replace('#', "")
}

/// `DrawNameEntry` (`0x40a780`): the pieces that `EffectsRealName` gathered, in the same order.
fn draw_name_screen(
    commands: &mut Commands,
    state: &mut HudState,
    images: &mut Assets<Image>,
    canvas: &HudScreen,
    drawing: &[crate::branch_binding::NameDrawing],
    language: u8,
    track_6eac30: i32,
) {
    use crate::branch_binding::NameDrawing as D;
    use crate::pause_menu::{panel_boxes, Bar, Box};
    let scale = canvas.scale;
    // The table is laid out for a width of 640, around the centre.
    let dx = canvas.cx - crate::race_hud::CX_640X480;
    let HudState {
        loaded, texts, ..
    } = state;
    let c = loaded.as_ref().and_then(Option::as_ref);
    for d in drawing {
        match d {
            D::Strip { y } => {
                let box_ = Box {
                    x: 0,
                    y: *y,
                    w: canvas.w,
                    h: 0x32,
                    left: NAME_STRIP.0,
                    right: NAME_STRIP.1,
                };
                gradient_box(commands, texts, images, &box_, scale);
            }
            D::Panel { id, x, y, w, h } => {
                if let Some(b) = Bar::from_id(*id) {
                    for box_ in panel_boxes(b, *x + dx, *y, *w, *h) {
                        gradient_box(commands, texts, images, &box_, scale);
                    }
                }
            }
            D::Centered {
                font,
                y,
                spacing,
                text,
            } => {
                if let Some(c) = c {
                    draw_text_trk_with(
                        commands,
                        c,
                        scale,
                        (canvas.cx, *y),
                        &name_text_in_language(text, language),
                        *font,
                        Align::Center,
                        (0xff, 0xff, 0xff),
                        0xff,
                        *spacing,
                    );
                }
            }
            D::Text { x, y, text, color } => {
                if let Some(c) = c {
                    draw_text_trk_with(
                        commands,
                        c,
                        scale,
                        (*x + dx, *y),
                        text,
                        HudFont::Split,
                        Align::Left,
                        *color,
                        0xff,
                        1,
                    );
                }
            }
            D::Time { x, y, ticks, color } => {
                if let Some(c) = c {
                    draw_text_trk(
                        commands,
                        c,
                        scale,
                        (*x + dx, *y),
                        // `FUN_0041a060` (called by `FUN_0040a780`): on track 7, `v * 1.9`.
                        &crate::race_hud::time_text(Some(*ticks), track_6eac30),
                        HudFont::Split,
                        Align::Right,
                        *color,
                        0xff,
                    );
                }
            }
            D::Sprite { record, x, y } => {
                let Some(c) = c else { continue };
                let x = crate::pit_panel::sprite_x(*record, *x, canvas.w);
                let Some(r) = c.records.get(*record) else {
                    continue;
                };
                let Some(i) = r.index_in_tex() else { continue };
                let (Some(Some(img)), Some((tw, th))) = (c.images.get(i), c.dims.get(i)) else {
                    continue;
                };
                let [u0, v0, u1, v1] = r.uv;
                let (tw, th) = (*tw as f32, *th as f32);
                commands.spawn((
                    piece(),
                    Node {
                        position_type: PositionType::Absolute,
                        left: Val::Px(x as f32 * scale.0),
                        top: Val::Px(*y as f32 * scale.1),
                        width: Val::Px(NAME_SPRITE_SIDE * scale.0),
                        height: Val::Px(NAME_SPRITE_SIDE * scale.1),
                        ..default()
                    },
                    ImageNode {
                        image: img.clone(),
                        rect: Some(Rect::new(tw * u0, th * v0, tw * u1, th * v1)),
                        image_mode: NodeImageMode::Stretch,
                        ..default()
                    },
                ));
            }
        }
    }
}

/// The parts of the Bevy window (in logical pixels, `width x height`) that are outside the `hole`
/// (the view of the race).
pub fn crops_outside_window(width: f32, height: f32, hole: Option<Rect>) -> Vec<Rect> {
    let Some(b) = hole else {
        return vec![Rect::new(0.0, 0.0, width, height)];
    };
    [
        Rect::new(0.0, 0.0, width, b.min.y),
        Rect::new(0.0, b.max.y, width, height),
        Rect::new(0.0, b.min.y, b.min.x, b.max.y),
        Rect::new(b.max.x, b.min.y, width, b.max.y),
    ]
    .into_iter()
    .filter(|r| r.width() > 0.0 && r.height() > 0.0)
    .collect()
}

#[cfg(test)]
mod pit_panel_tests {
    use super::*;

    #[test]
    fn crops_cover_that_stays_outside_pit_window() {
        let b = Rect::new(0.0, 57.0, 228.0, 423.0);
        let r = crops_outside_window(640.0, 480.0, Some(b));
        assert_eq!(
            r,
            [
                Rect::new(0.0, 0.0, 640.0, 57.0),
                Rect::new(0.0, 423.0, 640.0, 480.0),
                Rect::new(228.0, 57.0, 640.0, 423.0),
            ]
        );
        let area: f32 = r.iter().map(|r| r.width() * r.height()).sum();
        assert_eq!(area, 640.0 * 480.0 - 228.0 * 366.0);
        assert_eq!(
            crops_outside_window(640.0, 480.0, None),
            [Rect::new(0.0, 0.0, 640.0, 480.0)]
        );
    }
}

/// What a node of the pit panel shows.
enum PanelContent {
    Color(Color),
    Image(ImageNode),
    Sum(Handle<lm24_render_bevy::ui_add::SumInUi>),
}

/// `FUN_0040ac00` ([`crate::pit_panel`]). The original draws it on the whole screen before the
/// `SetViewport` of the view.
#[allow(clippy::too_many_arguments)]
fn draw_pit_panel(
    commands: &mut Commands,
    state: &mut HudState,
    images: &mut Assets<Image>,
    mut sums: Option<&mut Assets<lm24_render_bevy::ui_add::SumInUi>>,
    canvas: &HudScreen,
    pieces: &[crate::pit_panel::PitPiece],
    crops: &[Rect],
    track_6eac30: i32,
) {
    use crate::pause_menu::{panel_boxes, Bar, Box};
    use crate::pit_panel::PitPiece as P;
    use PanelContent as K;
    let (sx, sy) = canvas.scale;
    let HudState {
        loaded,
        texts,
        icons,
        ..
    } = state;
    let c = loaded.as_ref().and_then(Option::as_ref);
    // (x, y, w, h) in pixels of the original and the content.
    let mut nodes: Vec<(f32, f32, f32, f32, K)> = Vec::new();
    let box_ = |texts: &mut std::collections::HashMap<String, (Handle<Image>, f32, f32)>,
                 images: &mut Assets<Image>,
                 nodes: &mut Vec<(f32, f32, f32, f32, K)>,
                 cx: &Box| {
        if cx.w > 0 && cx.h > 0 {
            let image = gradient_image(texts, images, cx);
            nodes.push((
                cx.x as f32,
                cx.y as f32,
                cx.w as f32,
                cx.h as f32,
                K::Image(ImageNode {
                    image,
                    image_mode: NodeImageMode::Stretch,
                    ..default()
                }),
            ));
        }
    };
    let glyphs = |nodes: &mut Vec<(f32, f32, f32, f32, K)>,
                  sums: Option<&mut Assets<lm24_render_bevy::ui_add::SumInUi>>,
                  gls: Vec<GlyphPx>,
                  (r, g, b): (u8, u8, u8),
                  sum: Option<u8>| {
        let mut sums = sums;
        for gl in gls {
            let k = match sum {
                None => K::Image(ImageNode {
                    image: gl.image,
                    color: lm24_render_bevy::raw_color::rgba_u8(r, g, b, 0xff),
                    rect: Some(gl.rect),
                    image_mode: NodeImageMode::Stretch,
                    ..default()
                }),
                Some(a) => {
                    let Some(s) = sums.as_deref_mut() else { continue };
                    K::Sum(s.add(lm24_render_bevy::ui_add::SumInUi::from_bytes(
                        gl.image,
                        gl.uv,
                        (r, g, b),
                        a,
                    )))
                }
            };
            nodes.push((gl.x as f32, gl.y as f32, gl.w, gl.h, k));
        }
    };
    for p in pieces {
        match p {
            P::Background { blue } => nodes.push((
                0.0,
                0.0,
                canvas.w as f32,
                HEIGHT as f32,
                K::Color(lm24_render_bevy::raw_color::rgb_u8(0, 0, *blue)),
            )),
            P::Strip { y, h } => box_(
                texts,
                images,
                &mut nodes,
                &Box {
                    x: 0,
                    y: *y,
                    w: canvas.w,
                    h: *h,
                    left: NAME_STRIP.0,
                    right: NAME_STRIP.1,
                },
            ),
            P::Bar { id, x, y, w, h } => {
                if let Some(b) = Bar::from_id(*id) {
                    for cx in panel_boxes(b, *x, *y, *w, *h) {
                        box_(texts, images, &mut nodes, &cx);
                    }
                }
            }
            P::Centered {
                font,
                y,
                spacing,
                text,
            } => {
                if let Some(c) = c {
                    let gls = text_glyphs(
                        c,
                        (canvas.cx, *y),
                        text,
                        *font,
                        Align::Center,
                        *spacing,
                    );
                    glyphs(&mut nodes, sums.as_deref_mut(), gls, (0xff, 0xff, 0xff), None);
                }
            }
            P::Text {
                font,
                x,
                y,
                align,
                text,
                color,
                sum,
                spacing,
            } => {
                if let Some(c) = c {
                    let gls = text_glyphs(c, (*x, *y), text, *font, *align, *spacing);
                    glyphs(&mut nodes, sums.as_deref_mut(), gls, *color, *sum);
                }
            }
            P::Triangle { points, colors } => {
                let (image, x, y, w, h) = triangle_image(texts, images, *points, *colors);
                nodes.push((
                    x as f32,
                    y as f32,
                    w as f32,
                    h as f32,
                    K::Image(ImageNode {
                        image,
                        image_mode: NodeImageMode::Stretch,
                        ..default()
                    }),
                ));
            }
            P::Time { font, x, y, ticks } => {
                if let Some(c) = c {
                    let t = crate::race_hud::time_text(u32::try_from(*ticks).ok(), track_6eac30);
                    let gls = text_glyphs(
                        c,
                        (*x, *y),
                        &t,
                        *font,
                        Align::Center,
                        crate::race_hud::SPACING,
                    );
                    glyphs(&mut nodes, sums.as_deref_mut(), gls, (0xff, 0xff, 0xff), None);
                }
            }
            // Like `HudController::Icon`: `flip_y` is the `v = 1` that the original puts on top.
            P::Icon { nn, x, y } => {
                let Some(Some(img)) = icons.get(nn) else { continue };
                nodes.push((
                    *x as f32,
                    *y as f32,
                    128.0,
                    32.0,
                    K::Image(ImageNode {
                        image: img.clone(),
                        flip_y: true,
                        image_mode: NodeImageMode::Stretch,
                        ..default()
                    }),
                ));
            }
            P::Flag { square } => {
                let (image, y, h) = flag_image(texts, images, square, canvas);
                nodes.push((
                    0.0,
                    y,
                    canvas.w as f32,
                    h,
                    K::Image(ImageNode {
                        image,
                        image_mode: NodeImageMode::Stretch,
                        ..default()
                    }),
                ));
            }
            P::Sprite { record, x, y } => {
                let Some(c) = c else { continue };
                let Some(i) = c.records.get(*record).and_then(HudRecord::index_in_tex) else {
                    continue;
                };
                let (Some(Some(img)), Some((tw, th))) = (c.images.get(i), c.dims.get(i)) else {
                    continue;
                };
                let [u0, v0, u1, v1] = c.records[*record].uv;
                let (tw, th) = (*tw as f32, *th as f32);
                nodes.push((
                    *x as f32,
                    *y as f32,
                    NAME_SPRITE_SIDE,
                    NAME_SPRITE_SIDE,
                    K::Image(ImageNode {
                        image: img.clone(),
                        rect: Some(Rect::new(tw * u0, th * v0, tw * u1, th * v1)),
                        image_mode: NodeImageMode::Stretch,
                        ..default()
                    }),
                ));
            }
        }
    }
    for r in crops {
        let parent = commands
            .spawn((
                piece(),
                Node {
                    position_type: PositionType::Absolute,
                    left: Val::Px(r.min.x),
                    top: Val::Px(r.min.y),
                    width: Val::Px(r.width()),
                    height: Val::Px(r.height()),
                    overflow: Overflow::clip(),
                    ..default()
                },
                GlobalZIndex(-1),
            ))
            .id();
        for (x, y, w, h, k) in &nodes {
            let node = Node {
                position_type: PositionType::Absolute,
                left: Val::Px(x * sx - r.min.x),
                top: Val::Px(y * sy - r.min.y),
                width: Val::Px(w * sx),
                height: Val::Px(h * sy),
                ..default()
            };
            let mut e = commands.spawn((node, ChildOf(parent)));
            match k {
                K::Color(color) => e.insert(BackgroundColor(*color)),
                K::Image(i) => e.insert(i.clone()),
                K::Sum(m) => e.insert(MaterialNode(m.clone())),
            };
        }
    }
}

/// The `com_Play` that the HUD asked for in this frame (line `0x5e` of Time Attack, `0x407e66`).
#[derive(Debug, Default, bevy::prelude::Resource)]
pub struct HudLines(pub Vec<u32>);

/// The system: rebuilds the pieces of the HUD in every frame.
#[allow(clippy::too_many_arguments)]
pub fn draw_race_hud(
    mut commands: Commands,
    phase: Res<Phase>,
    session: Option<Res<RaceSession>>,
    race: Option<Res<crate::Race>>,
    game: Option<Res<crate::Game>>,
    choice: Option<Res<crate::menus::Choice>>,
    window: Query<&Window, With<bevy::window::PrimaryWindow>>,
    mut images: ResMut<Assets<Image>>,
    mut state: Local<HudState>,
    frontend: Option<Res<AppMenus>>,
    frame: Option<Res<crate::start::FrameState>>,
    branches: Option<Res<crate::branch_binding::BranchesInRace>>,
    (intro, mut lines, mut drawing, music): (
        Option<Res<crate::race_intro::RaceIntro>>,
        Option<ResMut<HudLines>>,
        Option<ResMut<crate::drawing_bevy::FrameDrawing>>,
        Option<Res<crate::music::MusicState>>,
    ),
    mut sums: Option<ResMut<Assets<lm24_render_bevy::ui_add::SumInUi>>>,
    screen: Option<Res<crate::engine_screens::ScreenState>>,
    keys: Option<Res<ButtonInput<KeyCode>>>,
) {
    // The time of this part in the slow frame line (`fps_counter`).
    let _stopwatch = crate::fps_counter::stopwatch(crate::fps_counter::Part::Hud);
    if keys.is_some_and(|t| t.just_pressed(HIDE_HUD_KEY)) {
        let hidden = !hud_hidden();
        HUD_HIDDEN.store(u8::from(hidden) + 1, std::sync::atomic::Ordering::Relaxed);
        println!("hud: {} (F10, debug)", if hidden { "hidden" } else { "visible" });
    }
    let canvas = window
        .iter()
        .next()
        .map_or_else(|| HudScreen::from_window(640.0, 480.0), |w| HudScreen::from_window(w.width(), w.height()));
    // The root of the frame (the whole screen, at `(0, 0)`): the pieces are its children
    // ([`piece`]). The previous frame's stay until [`swap_the_hud`] sees whether they changed.
    let root = commands
        .spawn((
            HudPiece,
            NewHudRoot,
            if hud_hidden() { Visibility::Hidden } else { Visibility::Inherited },
            Node {
                position_type: PositionType::Absolute,
                left: Val::Px(0.0),
                top: Val::Px(0.0),
                width: Val::Percent(100.0),
                height: Val::Percent(100.0),
                ..default()
            },
        ))
        .id();
    HUD_ROOT.with(|r| r.set(Some(root)));
    // In the name screen (`0x4bc81c`) `RaceFrame` does not call the HUD (`0x406f00`): only
    // `DrawNameEntry`.
    if *phase == Phase::RecordName {
        let name = branches.as_deref().and_then(|r| r.name.as_ref());
        if let (Some(n), Some(_)) = (name, window.iter().next()) {
            ensure_loaded(&mut state, game.as_deref(), choice.as_deref(), &mut images);
            let language = frontend.as_deref().map_or(0, |f| f.0.menus.options.language);
            draw_name_screen(
                &mut commands,
                &mut state,
                &mut images,
                &canvas,
                &n.fx.drawing,
                language,
                choice.as_deref().and_then(|e| e.track).map_or(0, |n| n as i32),
            );
        }
        return;
    }
    // Engine screens 1-5 (`RaceFrame` with `DAT_006c15dc` on and type 1..5): `GfxClearBuffers(0, 0,
    // 0)` and the table.
    if *phase == Phase::Race {
        if let (Some(e), Some(cr), Some(w)) = (
            screen.as_deref()
                .filter(|e| e.c15dc != 0 && (1..=5).contains(&e.kind_6ea98c)),
            race.as_deref(),
            window.iter().next(),
        ) {
            if let Some(list) = cr.0.screen_1_5_list.as_ref() {
                ensure_loaded(&mut state, game.as_deref(), choice.as_deref(), &mut images);
                let data = crate::screen_1_5::Screen15Data {
                    language: frontend.as_deref().map_or(0, |f| f.0.menus.options.language),
                    choice: e.choice_6ee264,
                    kind_6ea98c: e.kind_6ea98c,
                    track_6eac30: choice.as_deref().and_then(|e| e.track).map_or(0, |n| n as i32),
                };
                ensure_names(&mut state, game.as_deref());
                for l in &list.lines {
                    ensure_icon(&mut state, game.as_deref(), l.nn_5b4 as i32, &mut images);
                }
                let names = state.model_names.clone().unwrap_or_default();
                let mut p = crate::screen_1_5::screen_1_5_pieces(&data, list, &names);
                crate::pit_panel::centra_in_screen(&mut p.screen, canvas.w);
                crate::pit_panel::centra_in_screen(&mut p.list, canvas.w);
                let scale = canvas.scale;
                let everything = [Rect::new(0.0, 0.0, w.width(), w.height())];
                draw_pit_panel(
                    &mut commands,
                    &mut state,
                    &mut images,
                    sums.as_deref_mut(),
                    &canvas,
                    &p.screen,
                    &everything,
                    choice.as_deref().and_then(|e| e.track).map_or(0, |n| n as i32),
                );
                // The list inside the clip `(0, cy - 0x96, w, 273)`.
                let (y, a) = p.cut;
                let cut = [Rect::new(
                    0.0,
                    y as f32 * scale.1,
                    w.width(),
                    (y + a) as f32 * scale.1,
                )];
                draw_pit_panel(
                    &mut commands,
                    &mut state,
                    &mut images,
                    sums.as_deref_mut(),
                    &canvas,
                    &p.list,
                    &cut,
                    choice.as_deref().and_then(|e| e.track).map_or(0, |n| n as i32),
                );
                return;
            }
        }
    }
    // The grid list (9/10/11): `GfxClearBuffers(0, 0, 0)` and `FUN_0040c200`, and nothing else.
    if *phase == Phase::Race {
        if let (Some(e), Some(f), Some(cr), Some(w)) = (
            screen.as_deref().filter(|e| e.c15dc != 0),
            frame.as_deref().filter(|f| f.engine_screen && (9..=11).contains(&f.session_kind)),
            race.as_deref(),
            window.iter().next(),
        ) {
            ensure_loaded(&mut state, game.as_deref(), choice.as_deref(), &mut images);
            ensure_names(&mut state, game.as_deref());
            let cars = cr.0.grid_list_cars();
            for c in cars.iter().flatten() {
                ensure_icon(&mut state, game.as_deref(), c.nn, &mut images);
            }
            let track = choice.as_deref().and_then(|e| e.track).map_or(0, |n| n as i32);
            let data = crate::screen_9_11::GridData {
                language: frontend.as_deref().map_or(0, |f| f.0.menus.options.language),
                track_6eac30: track,
                scroll: f.drawn_scroll,
                // `DAT_004bc828`: the steps of the race and the frames of this list.
                frame: cr.0.collision_step.wrapping_add(e.frame_4bc828 as i32),
                player_position: cr.0.player_position(),
            };
            let names = state.model_names.clone().unwrap_or_default();
            let p = crate::screen_9_11::pieces(&data, &cars, &names, canvas.w);
            draw_pit_panel(
                &mut commands,
                &mut state,
                &mut images,
                sums.as_deref_mut(),
                &canvas,
                &p,
                &[Rect::new(0.0, 0.0, w.width(), w.height())],
                track,
            );
            return;
        }
    }
    // In the arrival the HUD is replaced by the banner (`FUN_0041b5b0`) and then by the fade to
    // black.
    if *phase == Phase::Race {
        if let Some((c, f)) = frame
            .as_deref()
            .and_then(|f| crate::start::arrival_screen(f).map(|c| (c, f)))
        {
            // `t == 0`: the line by position (once per arrival).
            if !state.given_arrival_line {
                state.given_arrival_line = true;
                let position = race.as_deref().map_or(0x7fff_ffff, |c| c.0.player_position());
                if let (Some(id), Some(fl)) = (
                    crate::start::arrival_line(f.session_kind, f.abandoned, position),
                    lines.as_deref_mut(),
                ) {
                    fl.0.push(id);
                }
            }
            if let (Some(cr), Some(_)) = (race.as_deref(), window.iter().next()) {
                ensure_loaded(&mut state, game.as_deref(), choice.as_deref(), &mut images);
                if let Some(Some(loaded)) = state.loaded.as_ref() {
                    let scale = canvas.scale;
                    let language = frontend.as_deref().map_or(0, |f| f.0.menus.options.language);
                    let line = loaded
                        .fonts
                        .iter()
                        .find(|x| x.0 == HudFont::Arrows)
                        .map_or(0, |x| i32::from(x.2));
                    let texts = crate::start::arrival_banner(
                        f.session_kind,
                        f.abandoned,
                        cr.0.player_position(),
                        language,
                        c.banner_scale,
                        (canvas.cx, HEIGHT / 2),
                        |t| text_width(loaded, HudFont::Arrows, t, 1),
                        line,
                    );
                    for t in texts.iter().filter(|_| c.banner_scale > 0.0) {
                        draw_text_enlarged_trk(
                            &mut commands,
                            None,
                            loaded,
                            scale,
                            (t.x, t.y),
                            &t.text,
                            t.font,
                            crate::start::BANNER_ARRIVAL_COLOR,
                            crate::start::BANNER_ARRIVAL_ALPHA,
                            1,
                            t.factor,
                        );
                    }
                }
            }
            if c.darkening > 0 {
                commands.spawn((
                    piece(),
                    Node {
                        position_type: PositionType::Absolute,
                        left: Val::Px(0.0),
                        top: Val::Px(0.0),
                        width: Val::Percent(100.0),
                        height: Val::Percent(100.0),
                        ..default()
                    },
                    BackgroundColor(lm24_render_bevy::raw_color::rgba(
                        0.0,
                        0.0,
                        0.0,
                        f32::from(c.darkening) / 255.0,
                    )),
                ));
            }
            return;
        }
        state.given_arrival_line = false;
    }
    // The replay (`4bc816`): only the symbol of `FUN_0040c310`, further down.
    let replay = frame.as_deref().is_some_and(|f| f.sub_replay);
    // The 3-2-1 of the start (`FUN_00419ef0`): the digit `floor(c/30) + 1` at the centre, font
    // `0x6fb734` at 2x.
    if *phase == Phase::Race && !replay {
        if let (Some(cr), Some(_)) = (race.as_deref(), window.iter().next()) {
            // In type 5 `RaceRender` (`0x45945e`) calls `FUN_00406d20` instead: no 3-2-1, only the
            // "GO".
            let c = &cr.0;
            let request = if c.kind_raw_session == 5 {
                let language = frontend.as_deref().map_or(0, |f| f.0.menus.options.language);
                crate::race_intro::go_alpha(c.dat_4bcc30).map(|alpha| {
                    let t = crate::race_hud::in_hud_language(crate::race_intro::TEXT_GO, language);
                    (t, alpha, HudFont::Stopwatch, HEIGHT / 2 - 5)
                })
            } else {
                crate::race_intro::count_digit(c.player.effective_count()).map(
                    |(n, alpha)| {
                        (char::from(b'0' + n).to_string(), alpha, HudFont::Arrows, HEIGHT / 2)
                    },
                )
            };
            if let Some((text, alpha, font, y)) = request {
                ensure_loaded(&mut state, game.as_deref(), choice.as_deref(), &mut images);
                if let Some(Some(c)) = state.loaded.as_ref() {
                    let scale = canvas.scale;
                    // `FUN_0048f1a0(0x6fb734, round(0x6c9f58), round(0x6c9f5c), 1, …, 0x2000)`.
                    draw_text_enlarged_trk(
                        &mut commands,
                        sums.as_deref_mut(),
                        c,
                        scale,
                        (canvas.cx, y),
                        &text,
                        font,
                        (0x80, 0x80, 0x80),
                        alpha,
                        1,
                        0x2000,
                    );
                }
            }
        }
    }
    // The panel of the pit menu (`FUN_0040ac00`): `0x40b7f0` draws it in every frame with
    // `0x4bc80c` on.
    if *phase == Phase::Race {
        if let (Some(e), Some(r), Some(cr), Some(w)) = (
            screen.as_deref().filter(|e| e.transition_4bc80c),
            branches.as_deref(),
            race.as_deref(),
            window.iter().next(),
        ) {
            ensure_loaded(&mut state, game.as_deref(), choice.as_deref(), &mut images);
            let data = crate::pit_panel::PanelData {
                language: frontend.as_deref().map_or(0, |f| f.0.menus.options.language),
                pro_6eae10: i32::from(cr.0.player.race_options.pro),
                session_6ea98c: r.session_kind,
                track_6eac30: choice.as_deref().and_then(|e| e.track).map_or(0, |n| n as i32),
                laps_253c: cr.0.player.laps.counted_laps as i32,
                // The `+0x2558` of the player, from the classification of the step
                // (`FUN_00479780`).
                position_2558: cr.0.player_position(),
                // `car+0x1eac`: the steps standing in the box.
                time_1eac: cr.0.player_stop().map_or(0, |p| p.stopped),
            };
            let mut pieces = crate::pit_panel::panel_pieces(&r.pit, &r.pit_car, &data);
            pieces.extend(crate::pit_panel::saved_notice(
                r.pit.notice_6c15c8,
                data.language,
            ));
            crate::pit_panel::centra_in_screen(&mut pieces, canvas.w);
            // The hole: the same `Camera::viewport` that `apply_camera` gives to the 3D view.
            let sf = w.scale_factor();
            let hole = crate::window_viewport(
                e.viewport_transition,
                canvas.canvas(),
                UVec2::new(w.physical_width(), w.physical_height()),
            )
            .map(|v| {
                let p = v.physical_position.as_vec2() / sf;
                Rect::from_corners(p, p + v.physical_size.as_vec2() / sf)
            });
            let crops = crops_outside_window(w.width(), w.height(), hole);
            draw_pit_panel(
                &mut commands,
                &mut state,
                &mut images,
                sums.as_deref_mut(),
                &canvas,
                &pieces,
                &crops,
                choice.as_deref().and_then(|e| e.track).map_or(0, |n| n as i32),
            );
        }
    }
    // Pause menu: `DoUserPauseMenu` (0x472060): heading, items and volume bars.
    if *phase == Phase::Race {
        if let (Some(fg), Some(_)) = (
            frame.as_deref().filter(|f| f.pause),
            window.iter().next(),
        ) {
            let scale = canvas.scale;
            ensure_loaded(&mut state, game.as_deref(), choice.as_deref(), &mut images);
            let language = frontend.as_deref().map_or(0, |f| f.0.menus.options.language);
            let page = fg.menu.page;
            let items = crate::pause_menu::items(page);
            let (cx, cy) = (canvas.cx, HEIGHT / 2);
            let (x0, yc, yt, ys) = crate::pause_menu::geometry(items.len(), cx, cy);
            use crate::pause_menu::{bar_boxes, text_position, Bar, BAR_WIDTH};
            let mut boxes = bar_boxes(Bar::Header, x0, yc, BAR_WIDTH);
            for (n, y) in ys.iter().enumerate() {
                let b = if n as u32 == fg.menu.item {
                    Bar::Chosen
                } else {
                    Bar::Item
                };
                boxes.extend(bar_boxes(b, x0, *y, BAR_WIDTH));
                // `FUN_00472e10`: the volume bar over the bar of the item (page 0xb).
                boxes.extend(crate::pause_menu::volume_bar(&fg.menu, n as u32, x0, *y));
            }
            for c in &boxes {
                gradient_box(&mut commands, &mut state.texts, &mut images, c, scale);
            }
            if let Some(Some(c)) = state.loaded.as_ref() {
                let title = crate::pause_menu::language_section(
                    crate::pause_menu::title(page),
                    language,
                );
                draw_text_trk(
                    &mut commands,
                    c,
                    scale,
                    (canvas.cx, yt),
                    title,
                    HudFont::Split,
                    Align::Center,
                    (0xff, 0xff, 0),
                    0xff,
                );
                for (n, (it, y)) in items.iter().zip(&ys).enumerate() {
                    let (tx, ty) = text_position(n as u32 == fg.menu.item, cx, *y);
                    // Items 3 and 4 of page 0xb are the buffers `0x9cfa68`/`0x9cfb78`, written when
                    // the pause opens and by the arrows.
                    let text = match (page, n, music.as_deref()) {
                        (crate::pause_menu::AUDIO_PAGE, 3, Some(m)) if m.title.is_some() => {
                            title_that_fits(c, &m.strip_text(language))
                        }
                        (crate::pause_menu::AUDIO_PAGE, 3, Some(m)) => m.strip_text(language),
                        (crate::pause_menu::AUDIO_PAGE, 4, Some(m)) => m.mode_text(language),
                        _ => it.text(language),
                    };
                    draw_text_trk(
                        &mut commands,
                        c,
                        scale,
                        (tx, ty),
                        &text,
                        HudFont::Split,
                        Align::Center,
                        (0xff, 0xff, 0xff),
                        0xff,
                    );
                }
            }
        }
    }
    // The "continue?" of Time Attack (`FUN_004026e0`): `RaceFrame` draws it after `RaceRender`.
    if *phase == Phase::Race {
        if let (Some(f), Some(w)) = (frame.as_deref().filter(|f| f.exit_menu), window.iter().next()) {
            ensure_loaded(&mut state, game.as_deref(), choice.as_deref(), &mut images);
            let language = frontend.as_deref().map_or(0, |f| f.0.menus.options.language);
            let t = crate::frame::DebugText::of_continue(language, f.menu_sel);
            let mut pieces = PiecesOfContinue::default();
            crate::frame::draw_debug(&t, canvas.cx, &mut pieces);
            let everything = [Rect::new(0.0, 0.0, w.width(), w.height())];
            draw_pit_panel(
                &mut commands,
                &mut state,
                &mut images,
                sums.as_deref_mut(),
                &canvas,
                &pieces.0,
                &everything,
                choice.as_deref().and_then(|e| e.track).map_or(0, |n| n as i32),
            );
        }
    }
    // With the opening running (`0x4a92c5 != 0`) the hook `0x406f00` skips the whole HUD
    // (`0x4070c3..0x4070cb`) and draws only the caption of the car.
    let only_opening = branches.as_deref().is_some_and(|r| r.opening == 1 && r.running_intro());
    if !only_opening
        && (intro.as_deref().is_some_and(|i| i.active) || branches.as_deref().is_some_and(|r| r.running_intro()))
    {
        return;
    }
    let mode = session.as_deref().map_or(0, |s| s.session_kind);
    // The replay (`DAT_004bc816 != 0`): branches 1, 2, 3, 9, 10 and 11 of `FUN_00406f00` only go to
    // `FUN_0040c310` (the symbol, drawn with the countdown), without band, panels, speedometer or
    // clock. The symbol and the notices (`FUN_0041b240`) still run.
    let in_replay =
        frame.as_deref().is_some_and(|f| f.sub_replay) && matches!(mode, 1 | 2 | 3 | 9 | 10 | 11);
    // The pit menu open (`DAT_004bc80c`): each branch tests it before drawing and jumps to the
    // common end `0x40849e` (`0x407165`, `0x407374`, `0x407579`, `0x407719`, `0x4078a4`, `0x407a18`,
    // `0x407c2a`, `0x407f1e`, `0x40829a`; type 5 at `0x41d614`), which only sets the view to the full
    // screen (`0x408501`) and draws the *SAVE GAME* notice (`0x6c15c8`, on the pit panel). No band,
    // panels, speedometer, boxes or clock; the notices (`FUN_0041b240`) and the replay symbol still
    // run.
    let pit_open = screen.as_deref().is_some_and(|e| e.transition_4bc80c);
    let only_opening_or_replay = only_opening || in_replay || pit_open;
    let practice = mode == 0 && !only_opening && !pit_open;
    // `DAT_006eac30`: the track (the times of `FUN_0041a060`/`FUN_0041a2a0` on track 7).
    let track_6eac30 = choice.as_deref().and_then(|e| e.track).map_or(0, |n| n as i32);
    // Time Attack (`0x407bd9`): the top band, the bonus, the position, the laps, the car panel and
    // the clock.
    let time_attack = mode == 1 && !only_opening_or_replay;
    // The boxes of the HUD (`FUN_0041bb40`): the championship (3, 4), the 24 Hours (5) and
    // qualifying (9, 10, 11).
    let with_boxes = matches!(mode, 3 | 4 | 5 | 9 | 10 | 11) && !only_opening_or_replay;
    let with_overlay = matches!(mode, 3 | 4 | 5) && !only_opening_or_replay;
    // The Challenge (`0x407eea`, type 2).
    let challenge = mode == 2 && !only_opening_or_replay;
    // The demonstration (`0x4080eb`, type 8): bars, icons, credits and the title.
    let attract = mode == 8 && !only_opening;
    let (true, true, Some(race), Some(_)) = (
        *phase == Phase::Race,
        practice
            || time_attack
            || challenge
            || with_boxes
            || attract
            || only_opening
            || in_replay
            || pit_open,
        race,
        window.iter().next(),
    ) else {
        return;
    };
    let (sx, sy) = canvas.scale;

    // The finished laps, for the values of the right panel ("last times").
    state.history.observe(&race.0.player.laps);

    // The top band (the 33 lines of each branch of `FUN_00406f00`): only with `9fe42c` at 0.
    let fg = frame.as_deref().copied().unwrap_or_default();
    let transition = screen.as_deref().is_some_and(|e| e.transition_4bc80c);
    if visible_strip(fg.end && fg.arrival, transition, fg.only_drawing, fg.sub_replay)
        && !with_boxes
        && !attract
        && !only_opening
    {
        // The strip is the first thing of each branch (in the Challenge `0x407f3a`, before the
        // position, the panels and the ribbon `0x4080d4`): it stays below everything. The commands
        // get a negative `ZIndex` by index (see the commands loop); without this, the strip sat at
        // 0, over the panels, the icons and the ribbon.
        for l in top_strip(canvas.w) {
            commands.spawn((
                piece(),
                ZIndex(TOP_STRIP_Z),
                Node {
                    position_type: PositionType::Absolute,
                    left: Val::Px(0.0),
                    top: Val::Px(l.y as f32 * sy),
                    width: Val::Px(l.width as f32 * sx),
                    height: Val::Px(sy),
                    ..default()
                },
                BackgroundColor(lm24_render_bevy::raw_color::rgba(0.0, 0.0, 0.0, f32::from(l.alpha) / 255.0)),
            ));
        }
    }

    // Blue bands RGB(0,0,64) of the panels (`FUN_00406f00`): the left one always; the right one at
    // `(W-0xb4, 0x46)`.
    for l in left_panel().into_iter().filter(|_| practice) {
        let t = l.tile;
        rectangle(
            &mut commands,
            (t.x as f32, t.y as f32, t.w as f32, t.h as f32),
            (sx, sy),
            (0, 0, 64),
        );
    }
    for l in right_panel(canvas.w, race.0.player.laps.counted_laps)
        .into_iter()
        .filter(|_| practice)
    {
        rectangle(
            &mut commands,
            (l.tile.x as f32, l.tile.y as f32, 0xb5 as f32, 0xb as f32),
            (sx, sy),
            (0, 0, 64),
        );
    }

    // State per engine step: smoothed speed, gates of the lap, comparison.
    let steps = race.0.steps;
    let laps = &race.0.player.laps;
    if state.history.times.len() < state.n_times || steps < state.last_step {
        state.smoother = SpeedSmoother::default();
        state.shown_vel = 0;
        state.panel = LapPanel::default();
        state.n_times = 0;
        state.n_crossings = 0;
        state.gates = [false; 3];
        state.lap_record = None;
        state.loaded_record = false;
        state.reference = None;
        state.last_in_gate = None;
        state.splits = RecordSplits::default();
        state.counter_4b06c0 = 0;
        state.flag_6c1a78 = false;
        state.credits = None;
    }
    // `FUN_004235d0`: the start of the mode and then `LoadTrackRecords` (`bc624/628/62c`).
    let pole_wait = matches!(mode, 9..=11) && race.0.qualifying_pole.is_none();
    if !state.loaded_record && !pole_wait {
        state.loaded_record = true;
        let block = session.as_deref().and_then(|s| {
            let p = u8::try_from(s.track).ok()?;
            let fr = frontend.as_deref()?;
            let blocks = fr.0.menus.track_records.get(&p)?;
            let n = choice.as_deref().and_then(|e| e.car_number())?;
            let class =
                crate::race_hud::record_class(fr.0.menus.game.record_base(), n)?;
            blocks.get(class).cloned()
        });
        let pole = race.0.qualifying_pole;
        let raw_flag = crate::race_hud::record_in_start(
            mode,
            block.as_ref(),
            pole,
            state.raw_record,
        );
        let lap = crate::race_hud::time_or_nothing(raw_flag[0]);
        let splits = [raw_flag[1], raw_flag[2]].map(crate::race_hud::time_or_nothing);
        println!(
            "hud: lap record {lap:?}, splits {splits:?} (block of the .rec: {}, pole {pole:?}, before {:?})",
            if block.is_some() { "yes" } else { "no" },
            state.raw_record
        );
        state.lap_record = lap;
        state.start_bcc40 = lap.map_or(10_000, |m| m as i32);
        state.splits.record = splits;
    }
    if steps != state.last_step {
        state.last_step = steps;
        // `+0x4ac = (+0x25a4 * +0x20d0) >> 12` (speed of the driven wheels); without the wheel
        // perimeter, the longitudinal speed.
        let raw = race.0.player.car_4ac_body;
        // `DAT_006eae28 == 1` -> mph (`0x418768`, `0x418eac`, `0x419a2a`, the three panels): the
        // `+0x20e74` of the options.
        let mph = frontend.as_deref().is_some_and(|f| {
            f.0.menus.game.adjustments.speedometer == lm24_engine::frontend::Speedometer::Mph
        });
        state.shown_vel = state.smoother.run_step(game_speed(raw, mph));
        // `DAT_00706255` (pause) of the frame.
        let pause = frame.as_deref().is_some_and(|f| f.pause);
        // In Practice `9fd6d4` only goes down in the comparison branch of `FUN_0041b8b0`
        // (`0x41b9c2`).
        if !practice || race.0.session.dat_9fe410 {
            state.panel.run_step(pause);
        }
    }
    // The flags `+0x208c/d/e` and the panels follow the crossings: gate 1/2 (+1) light up, the
    // finish line clears them.
    let new = laps
        .crossings
        .get(state.n_crossings..)
        .unwrap_or(&[]);
    // `DAT_006c1a78`: `RaceFrame` calls `FUN_0042baa0` (`0x450efd`, which sets it to 0) before
    // `RaceSimulateCars`, which sets it to 1.
    state.flag_6c1a78 = false;
    for (g, d) in new {
        if *g == 0 && *d > 0 {
            state.flag_6c1a78 = true;
        }
        match (*g, *d > 0) {
            (0, true) => state.gates = [false; 3],
            (k @ (1 | 2), true) => {
                state.gates[k] = true;
                // `CarGateHit`: lap time at the gate; reference = split of the record.
                let time = laps.time_in_travel();
                if let Some(r) = state.splits.gate(k, time) {
                    state.reference = Some(r);
                    state.last_in_gate = Some(time);
                }
                // `DAT_009fd6d4 = 0xC6` in modes 0/9/10 with an existing record.
                if arm_in_gate(mode, state.lap_record.is_some()) {
                    state.panel.arm();
                }
            }
            _ => {}
        }
    }
    state.n_crossings = laps.crossings.len();
    // New lap: comparison mode for 198 steps, reference = the previous record.
    let nt = state.history.times.len();
    if nt > state.n_times {
        state.n_times = nt;
        state.last_in_gate = state.history.previous_lap();
        state.reference = state.lap_record;
        if let Some(t) = state.last_in_gate {
            let before = state.lap_record;
            if state.splits.meta(t, before) {
                state.lap_record = Some(t);
            }
        }
        if arm_in_meta(mode) {
            state.panel.arm();
        }
    }
    if state.loaded_record {
        let raw_flag = |v: Option<u32>| v.map_or(-1, |m| m as i32);
        state.raw_record = [
            raw_flag(state.lap_record),
            raw_flag(state.splits.record[0]),
            raw_flag(state.splits.record[1]),
        ];
    }

    ensure_loaded(&mut state, game.as_deref(), choice.as_deref(), &mut images);
    // The labels and the values of the panels (`FUN_00406f00`, Practice).
    if let (true, Some(fr)) = (practice, frontend.as_deref()) {
        let language = fr.0.menus.options.language;
        let pos = left_panel();
        // `DAT_004bc624` (lap record): `LoadTrackRecords` sets the 1st time of the block of the
        // `.rec`, and `CarGateHit` lowers it when the player improves it.
        let record_value = state.lap_record;
        let best = race.0.player.laps.best_lap;
        let laps = race.0.player.laps.counted_laps;
        let values = last_time_lines(
            laps,
            race.0.player.laps.cfg.race_laps,
            &state.history.times,
        );
        if let Some(Some(c)) = state.loaded.as_ref() {
            let mut text = |x: i32, y: i32, t: &str, font: HudFont, a: Align| {
                draw_text_trk_with(
                    &mut commands,
                    c,
                    (sx, sy),
                    (x, y),
                    t,
                    font,
                    a,
                    (0xff, 0xff, 0xff),
                    0xff,
                    1,
                );
            };
            for (line, table, value) in [
                (pos[0], &LAP_LABEL_RECORD, record_value),
                (pos[1], &BEST_LABEL, best),
            ] {
                text(line.label.x, line.label.y, label(table, language), HudFont::Label, Align::Center);
                let t = crate::race_hud::time_text(value, track_6eac30);
                text(line.value.x, line.value.y, &t, HudFont::Stopwatch, Align::Right);
            }
            for line in right_panel(canvas.w, laps) {
                text(
                    line.label.x,
                    line.label.y,
                    label(&LAST_LABEL_TIMES, language),
                    HudFont::Label,
                    Align::Center,
                );
                if let Some((_, t)) = values.iter().find(|(i, _)| *i == line.i) {
                    // `FUN_0041a060` (called by `FUN_00406f00`): on track 7, `v * 1.9`.
                    let t = crate::race_hud::time_text(Some(*t), track_6eac30);
                    text(line.value.x, line.value.y, &t, HudFont::Stopwatch, Align::Right);
                }
            }
        }
    }

    // The strip (`FUN_0041bdc0`) only in qualifying 9/10/11 (its 3 callers in `FUN_00406f00`).
    let strip_here = crate::race_hud::POSITION_ON_STRIP
        && !only_opening
        && branches.as_deref().is_some_and(|r| {
            let f = frame.as_deref().copied().unwrap_or_default();
            crate::race_hud::strip_arrives_to_drawing(&crate::race_hud::StripDoors {
                kind_6ea98c: r.session_kind,
                sub_kind_6ea990: f.sub_kind,
                replay_4bc816: f.sub_replay,
                end_9fe42c: f.end,
                pit_4bc80c: screen.as_deref().is_some_and(|e| e.transition_4bc80c),
                name_4bc81c: f.only_drawing,
            })
        });
    // The instruments (mode 0).
    ensure_loaded(&mut state, game.as_deref(), choice.as_deref(), &mut images);
    // The icons of the strip (that of the player and that of the highlighted car), made before
    // `loaded` is borrowed.
    if strip_here {
        let nns = [race.0.player_nn(), race.0.car_in_highlight().icon_5b4];
        for nn in nns {
            ensure_icon(&mut state, game.as_deref(), nn, &mut images);
        }
    }
    // Opening 1: the position and the `nn` of the car that the camera shows (`4bd99c[4b0344]`).
    let from_opening = only_opening
        .then(|| branches.as_deref().map(|r| r.intro1.index))
        .flatten()
        .and_then(|k| race.0.position_is_list_nn(k));
    if let Some((_, nn)) = from_opening {
        ensure_icon(&mut state, game.as_deref(), nn, &mut images);
        ensure_names(&mut state, game.as_deref());
    }
    // The 24 Hours: the icons and the names of every car of the overlay.
    let cars_24h = (with_overlay || challenge).then(|| race.0.overlay_cars());
    if let Some(cars) = cars_24h.as_ref() {
        for c in cars {
            ensure_icon(&mut state, game.as_deref(), c.nn_5b4, &mut images);
        }
        ensure_names(&mut state, game.as_deref());
    }
    // The fields of `state` taken separately: `loaded` borrowed and the image cache (`texts`)
    // mutable.
    let state: &mut HudState = &mut state;
    let loaded = &state.loaded;
    let Some(Some(c)) = loaded.as_ref() else {
        return;
    };
    let car = &race.0.player.car;
    let input = InstrumentInput {
        rpm: race.0.player.engine.rpm,
        redline: race.0.player.engine.rpm_max, // `+0x20e0`
        gear: car.gear,
        swap: race.0.player.input.box_.timer(), // `+0x25d0`
        shown_speed: state.shown_vel,
        // The live values of `PlayerDrive` (`RaceState::c2094`/`c2090`).
        temperature: Some(race.0.player.c2094), // +0x2094
        fuel: Some(race.0.player.c2090), // +0x2090
        // `*(+0x554)+0x1c3` of the player (car 0): the headlight of the session (`BranchesInRace`).
        car_lights: branches
            .as_deref()
            .and_then(|r| r.car_headlight(0))
            .is_some_and(|f| f.on),
        // `+0x209c` only with Pits On (`DAT_006eac28 == 1`, `FUN_004195f0` `0x419922`).
        limiter: race
            .0
            .player
            .race_options
            .pits_on
            .then_some(race.0.player.engine.cut),
    };
    // `FUN_00419ec0`: the panel by `DAT_006eadf4` (the `+0x20e40` that the `speedo2`/`speedo3`
    // codes of *Driver Name* set).
    let mode_6eadf4 = frontend.as_deref().map_or(0, |f| f.0.menus.code_speedo);
    let size = |i: usize| {
        c.records
            .get(i)
            .map_or((0, 0), |r| (i32::from(r.width), i32::from(r.height)))
    };
    // In the replay and with the pit menu open the branch does not reach `ArdDisplay_DrawSpeedo`:
    // no panel.
    let mut cmds = if in_replay || pit_open {
        Vec::new()
    } else {
        crate::race_hud::car_panel(
            mode_6eadf4,
            &input,
            canvas.w,
            HEIGHT,
            race.0.steps as u32,
            &size,
        )
    };
    // `FUN_00417f00` at the end of each panel, only with Pits On and Professional.
    let player = &race.0.player;
    if player.race_options.pits_on && player.race_options.pro && !in_replay && !pit_open {
        if let Some(tires) = player.tires {
            cmds.extend(crate::race_hud::professional_panel(
                &crate::race_hud::ProfessionalInput {
                    tires,
                    limit_6fb76c: player.cfg.wheel_air_factor,
                    zones: car.damage_zones,
                    damage_1ed0: car.tyre_wear,
                    step_4bc828: race.0.collision_step,
                    frame_6fd860: drawing.as_deref().map_or(0, |d| d.frame as i32),
                },
                HEIGHT,
            ));
        }
    }
    let language = frontend.as_deref().map_or(1, |f| f.0.menus.options.language);
    if attract {
        let texts = state.credits_texts.get_or_insert_with(|| {
            crate::attract_credits::from_install(&lm24_core::game_dir::root())
                .map_err(|e| eprintln!("demonstration credits: {e}"))
                .ok()
        });
        let credits = state
            .credits
            .get_or_insert_with(crate::attract_credits::CreditsState::start);
        let empty = crate::attract_credits::CreditsTexts::default();
        // `RandModulo` (`0x452e20`, o `0x6f239c` = `frame_link.rng`).
        let mut g = drawing
            .as_deref()
            .map_or(lm24_engine::particles::Generator::with_state(1), |d| d.frame_link.rng);
        // `9fe430` is that of the frame (`FrameState::counter_end`), raised by
        // `start::demo_end_step`.
        let mut t = frame
            .as_deref()
            .map_or(0, |f| f.counter_end.saturating_sub(i32::from(f.end)).max(0) as u32);
        let output = crate::attract_credits::attract_hud(
            &crate::attract_credits::AttractInput {
                end_9fe42c: frame.as_deref().is_some_and(|f| f.end),
                w: canvas.w,
                h: HEIGHT,
                language,
            },
            &mut t,
            credits,
            texts.as_ref().unwrap_or(&empty),
            &mut g,
        );
        if let Some(d) = drawing.as_deref_mut() {
            d.frame_link.rng = g;
        }
        let _ = t;
        // `output.clears_6c9fd0` (frame 300) is done by `start::demo_end_step`.
        cmds = output.controls;
    }
    if only_opening {
        cmds = from_opening.map_or_else(Vec::new, |(position, nn)| {
            // `+0x5f8`: name 2 of record `nn` (as in screens 1-5 and the overlay).
            let name = usize::try_from(nn)
                .ok()
                .and_then(|n| state.model_names.as_ref()?.get(n).map(|m| m[1].clone()))
                .unwrap_or_default();
            crate::race_hud::opening_1_hud(canvas.w, position, &name, nn)
        });
    }
    // `race_hud::position_strip_is_time` (FUN_0041bdc0), behind `POSITION_ON_STRIP`.
    let mut new_counter_4b06c0 = state.counter_4b06c0;
    if strip_here {
        let pause = frame.as_deref().is_some_and(|f| f.pause);
        let data = crate::race_hud::SessionDataToStrip {
            lap_time: laps.time_in_travel() as i32,
            // `DAT_004bc624/628/62c`: the track record and its splits (from the `.rec` or the
            // defaults).
            record: state.lap_record.map_or(-1, |m| m as i32),
            record_splits: state.splits.record.map(|s| s.map_or(-1, |m| m as i32)),
            player_best: laps.progress.best_lap,
            player_nn: race.0.player_nn(),
            lap_2534: laps.lap(),
            flag_006c1a78: state.flag_6c1a78,
            pause,
            counter_4b06c0: state.counter_4b06c0,
            counter_009fd6d4: state.panel.timer as i32,
            gates_208c_d_e: state.gates,
            last_at_gate_4bd994: state.last_in_gate,
            reference_4bc614: state.reference,
        };
        let input = crate::race_hud::player_strip_input(
            &data,
            race.0.player_position(),
            race.0.car_in_highlight(),
        );
        let mut output = crate::race_hud::position_strip_is_time(&input);
        // `DAT_004b06c0` (the 100 frames of the highlighted car) goes down once per `RaceFrame`:
        // with no new frame since the last strip it stays; with several, it goes down for each
        // (the strip ran too fast to read).
        let now = drawing.as_deref().map_or(0, |d| d.frame);
        let frames = match now - state.last_strip_frame {
            0 => 0,
            d if d > 0 => d.min(1000),
            // The restart sets `0x6fd860` to 0.
            _ => 1,
        };
        state.last_strip_frame = now;
        let mut counter = if frames == 0 { state.counter_4b06c0 } else { output.counter_4b06c0 };
        for _ in 1..frames {
            let e = crate::race_hud::StripInput { counter_4b06c0: counter, ..input };
            output = crate::race_hud::position_strip_is_time(&e);
            counter = output.counter_4b06c0;
        }
        output.counter_4b06c0 = counter;
        cmds.extend(crate::race_hud::strip_to_controls(
            &output.elements,
            canvas.cx,
            track_6eac30,
            language,
        ));
        new_counter_4b06c0 = output.counter_4b06c0;
    }
    // Time Attack: the pieces of `0x407c80..0x407d7d` before the car panel and the clock of
    // `0x407d82`.
    if time_attack {
        let width = |f: HudFont, t: &str| text_width(c, f, t, 1);
        let ta = crate::race_hud::time_attack_hud(
            &crate::race_hud::TimeAttackInput {
                clock_6c1aa0: race.0.session.dat_6c1aa0,
                bonus_9fd6d4: race.0.session.dat_9fd6d4,
                position_2558: race.0.player_position(),
                lap_253c: laps.progress.lap_started,
                laps_4bd96c: laps.cfg.race_laps,
                language: frontend.as_deref().map_or(0, |f| f.0.menus.options.language),
                arrow_phase: (steps / 3) as usize,
            },
            canvas.cx,
            canvas.w,
            &width,
        );
        if let (Some(id), Some(f)) = (ta.line, lines.as_deref_mut()) {
            f.0.push(id);
        }
        let panel = std::mem::take(&mut cmds);
        cmds = ta.before;
        cmds.extend(panel);
        cmds.extend(ta.after);
    }
    // The Challenge (`0x407eea`): the position and the laps, the three panels, the car panel and
    // the strip.
    if challenge {
        // `FUN_00427200` (in `FUN_004235d0`, the load and the restart, like `ResetAllVars`).
        if race.0.session.season_40ce60 != state.season_40ce60 {
            state.season_40ce60 = race.0.session.season_40ce60;
            state.ribbon = Default::default();
        }
        let width = |f: HudFont, t: &str| text_width(c, f, t, 1);
        let language = frontend.as_deref().map_or(0, |f| f.0.menus.options.language);
        let mut v = crate::race_hud::position_and_laps(
            race.0.player_position(),
            laps.progress.lap_started,
            laps.cfg.race_laps,
            language,
            canvas.w,
            &width,
        );
        let from_start = state.lap_record.map_or(10_000, |m| m as i32);
        v.extend(crate::race_hud::challenge_panels(
            laps.time_in_travel() as i32,
            race.0.session.dat_4bcc40(from_start),
            laps.clock_2540,
            language,
            track_6eac30,
        ));
        v.append(&mut cmds);
        cmds = v;
        let cars = cars_24h.as_deref().unwrap_or_default();
        let name = frontend.as_deref().map_or_else(String::new, |f| f.0.menus.player_name.clone());
        // Once per `RaceFrame` (improvement: it swapped too fast at high frame rates).
        let now = drawing.as_deref().map_or(0, |d| d.frame);
        let steps = match now - state.last_frame_of_ribbon {
            0 => 0,
            d if d > 0 => d.min(1000) as u32,
            // A restart sets `0x6fd860` to 0.
            _ => 1,
        };
        state.last_frame_of_ribbon = now;
        cmds.extend(crate::challenge_ribbon::ribbon(
            &mut state.ribbon,
            &crate::challenge_ribbon::RibbonInput {
                camera: race.0.player_index_in_table.min(race.0.ai.len()),
                cars,
                table_4bd998: &race.0.standings.table_4bd998,
                n_6c235c: cars.len(),
                pause_706255: frame.as_deref().is_some_and(|f| f.pause),
                cx: canvas.cx,
                name_6eabd0: &name,
                language,
                steps,
            },
        ));
    }
    // The boxes before the car panel (`FUN_00419ec0`).
    if with_boxes {
        let width = |f: HudFont, t: &str| text_width(c, f, t, 1);
        let mut v = crate::race_hud::hud_boxes(
            &crate::race_hud::BoxInput {
                kind_6ea98c: mode,
                position_2558: race.0.player_position(),
                lap_253c: laps.progress.lap_started,
                laps_4bd96c: laps.cfg.race_laps,
                time_bd40: laps.time_in_travel() as i32,
                clock_2540: laps.clock_2540,
                best_24f0: laps.progress.best_lap,
                record_4bc624: state.lap_record.map_or(-1, |m| m as i32),
                limit_4bdb20: laps.cfg.race_time_limit,
                count_4bcf64: laps.cfg.race_time_elapsed,
                language: frontend.as_deref().map_or(0, |f| f.0.menus.options.language),
                track_6eac30,
                w: canvas.w,
            },
            &width,
        );
        // `FUN_0041a510(DAT_004bd988)`: the top overlay, after the boxes (3/4/5).
        let s = &race.0.session;
        if s.season_40ce60 != state.season_40ce60 {
            state.season_40ce60 = s.season_40ce60;
            state.overlay.restore();
            state.read_6c1a98 = 0;
        }
        if with_overlay {
        let width_8 = c
            .fonts
            .iter()
            .find(|f| f.0 == HudFont::Arrows)
            .and_then(|(_, block, _)| crate::race_hud::TrkGlyph::from_block(block, b'8'))
            .map_or(0, |g| g.width as i8);
        let cars = cars_24h.as_deref().unwrap_or_default();
        let names = state.model_names.clone().unwrap_or_default();
        let name = |nn: i32| {
            usize::try_from(nn)
                .ok()
                .and_then(|n| names.get(n))
                .map_or_else(String::new, |n| n[1].clone())
        };
        let e = crate::overlay_24h::OverlayInput {
            camera: race.0.player_index_in_table.min(race.0.ai.len()),
            camera_lap_253c: laps.progress.lap_started,
            cars,
            table_4bd998: &race.0.standings.table_4bd998,
            n_6c235c: cars.len(),
            more_fast_6c1a98: s.counter_6c1a98 != state.read_6c1a98,
            car_6c1a9c: s.dat_6c1a9c,
            time_6c1a94: s.dat_6c1a94,
            pause_706255: frame.as_deref().is_some_and(|f| f.pause),
            w: canvas.w,
            language: frontend.as_deref().map_or(0, |f| f.0.menus.options.language),
            track_6eac30,
            width_8,
        };
        // `FUN_0041a510` runs in `FUN_0041d5e0`, once per `RaceFrame` (the 2 px slide, `4b05c8`
        // and the pages): with no new frame since the last one it repeats the drawing; with
        // several, it runs for each (the top bars ran too fast).
        let now = drawing.as_deref().map_or(0, |d| d.frame);
        let frames = match now - state.last_overlay_frame {
            0 => 0,
            d if d > 0 => d.min(1000),
            // The restart sets `0x6fd860` to 0.
            _ => 1,
        };
        state.last_overlay_frame = now;
        let mut e = e;
        for _ in 0..frames {
            let r = crate::overlay_24h::overlay(&mut state.overlay, &e, &name, &width);
            if r.read_6c1a98 {
                state.read_6c1a98 = s.counter_6c1a98;
                e.more_fast_6c1a98 = false;
            }
            state.overlay_controls = r.controls;
        }
        v.extend(state.overlay_controls.iter().cloned());
        }
        v.append(&mut cmds);
        cmds = v;
    }
    // `Cx` = `DAT_006c9f8c` = `trunc(DAT_006c9f58)`: `canvas.cx`.
    if practice {
    cmds.extend(stopwatch(
        &StopwatchInput {
            lap_in_travel: laps.time_in_travel(),
            gates: state.gates,
            record: state.lap_record,
            record_splits: state.splits.record,
            timer_panel: state.panel.timer,
            dat_9fe410: race.0.session.dat_9fe410,
            last_in_gate: state.last_in_gate,
            reference: state.reference,
            language,
            tick: steps as u32,
            track_6eac30,
        },
        canvas.cx,
    ));
    }
    // `FUN_0041b240` (`0x408562`), after the HUD of every type.
    if !only_opening {
        let speech = state.notices.observe(&race.0.session, state.start_bcc40);
        if let (Some(id), Some(f)) = (speech, lines.as_deref_mut()) {
            f.0.push(id);
        }
        let f = frame.as_deref();
        let e = crate::race_notices::NoticeInput {
            open: !screen.as_deref().is_some_and(|e| e.transition_4bc80c)
                && f.is_none_or(|f| {
                    matches!(f.sub_kind, 0 | 10) && !f.sub_replay && !f.only_drawing
                }),
            kind_6ea98c: mode,
            thrown_start_6c15c4: race.0.dat_6c15c4,
            wrong_way_4bd98c: race.0.wrong_way_4bd98c,
            pause: f.is_some_and(|f| f.pause),
        };
        cmds.extend(state.notices.controls(&e, steps, language, canvas.cx));
    }
    if replay {
        cmds.clear();
        if crate::replay::symbol(steps as u64) {
            cmds.push(HudController::Sprite {
                record: crate::replay::SYMBOL_RECORD,
                x: canvas.w - 0x4a,
                y: 0x14,
            });
        }
    }
    // The order of the commands is the drawing order of the original (in `FUN_004195f0` the panel
    // covers the bars).
    let total = cmds.len() as i32;
    for (i, cmd) in cmds.iter().enumerate() {
        let layer = ZIndex(i as i32 - total);
        match cmd {
            HudController::Bar {
                bar,
                x,
                y,
                width,
                height,
            } => {
                let (x, y, h) = (*x as f32, *y as f32, height.unwrap_or(0) as f32);
                let scale = (sx, sy);
                let mut done = Vec::new();
                let mut rectangle = |commands: &mut Commands, box_, scale, color| {
                    done.extend(rectangle(commands, box_, scale, color));
                };
                match bar {
                    Bar::Rpm => {
                        rectangle(
                            &mut commands,
                            (x, y, RPM_MAX_WIDTH, h),
                            scale,
                            BACKGROUND_FUEL,
                        );
                        rectangle(&mut commands, (x, y, *width, h), scale, FULL_BAR);
                    }
                    Bar::Fuel => {
                        rectangle(
                            &mut commands,
                            (x, y, WIDTH_FUEL_MAX, h),
                            scale,
                            BACKGROUND_FUEL,
                        );
                        rectangle(&mut commands, (x, y, *width, h), scale, FULL_BAR);
                    }
                    Bar::Limiter => {
                        rectangle(&mut commands, (x, y, *width, h), scale, crate::race_hud::COLOR_LIMITER);
                    }
                    // Only the background that covers sprite #66 (`0x419790`); the sprite is drawn
                    // before.
                    Bar::Temperature => {
                        rectangle(
                            &mut commands,
                            (x, y, *width, h),
                            scale,
                            BACKGROUND_FUEL,
                        );
                    }
                }
                for e in done {
                    commands.entity(e).insert(layer);
                }
            }
            HudController::Sprite { record, .. } => {
                let Some(r) = c.records.get(*record) else {
                    continue;
                };
                let Some(Some(img)) = r.index_in_tex().and_then(|i| c.images.get(i)) else {
                    continue;
                };
                let (px, _) = translate_controls(std::slice::from_ref(cmd), &c.records, &c.dims);
                let Some(s) = px.first() else {
                    continue;
                };
                commands.spawn((
                    piece(),
                    layer,
                    Node {
                        position_type: PositionType::Absolute,
                        left: Val::Px(s.x as f32 * sx),
                        top: Val::Px(s.y as f32 * sy),
                        width: Val::Px(s.width * sx),
                        height: Val::Px(s.height * sy),
                        ..default()
                    },
                    ImageNode {
                        image: img.clone(),
                        rect: Some(Rect::new(s.rect[0], s.rect[1], s.rect[2], s.rect[3])),
                        image_mode: NodeImageMode::Stretch,
                        ..default()
                    },
                ));
            }
            // `FUN_004133e0`: 128x32 from `(x, y)`, with a transparent background.
            HudController::Icon { nn, x, y } => {
                let Some(Some(img)) = state.icons.get(nn) else {
                    continue;
                };
                commands.spawn((
                    piece(),
                    layer,
                    Node {
                        position_type: PositionType::Absolute,
                        left: Val::Px(*x as f32 * sx),
                        top: Val::Px(*y as f32 * sy),
                        width: Val::Px(128.0 * sx),
                        height: Val::Px(32.0 * sy),
                        ..default()
                    },
                    ImageNode {
                        image: img.clone(),
                        flip_y: true,
                        image_mode: NodeImageMode::Stretch,
                        ..default()
                    },
                ));
            }
            // The `SetViewport` of the Challenge strip: the next pieces become children of a
            // clipped node.
            HudController::Crop { height } => match height {
                Some(h) => {
                    let window = commands
                        .spawn((
                            piece(),
                            layer,
                            Node {
                                position_type: PositionType::Absolute,
                                left: Val::Px(0.0),
                                top: Val::Px(0.0),
                                width: Val::Percent(100.0),
                                height: Val::Px(*h as f32 * sy),
                                overflow: Overflow::clip(),
                                ..default()
                            },
                        ))
                        .id();
                    HUD_ROOT.with(|r| r.set(Some(window)));
                }
                None => HUD_ROOT.with(|r| r.set(Some(root))),
            },
            // `FUN_00403860`/`FUN_00403090`: 0x28x0x28 with the UV of the record, opaque.
            HudController::Sprite40 { record, x, y } => {
                let Some(i) = c.records.get(*record).and_then(HudRecord::index_in_tex) else {
                    continue;
                };
                let (Some(Some(img)), Some((tw, th))) = (c.images.get(i), c.dims.get(i)) else {
                    continue;
                };
                let [u0, v0, u1, v1] = c.records[*record].uv;
                let (tw, th) = (*tw as f32, *th as f32);
                commands.spawn((
                    piece(),
                    layer,
                    Node {
                        position_type: PositionType::Absolute,
                        left: Val::Px(*x as f32 * sx),
                        top: Val::Px(*y as f32 * sy),
                        width: Val::Px(NAME_SPRITE_SIDE * sx),
                        height: Val::Px(NAME_SPRITE_SIDE * sy),
                        ..default()
                    },
                    ImageNode {
                        image: img.clone(),
                        rect: Some(Rect::new(tw * u0, th * v0, tw * u1, th * v1)),
                        image_mode: NodeImageMode::Stretch,
                        ..default()
                    },
                ));
            }
            // `FUN_00417cf0`: the part `(rx, ry, rw, rh)` of the 48x92 sprite of the record, with
            // interpolated UV.
            HudController::SpriteChunk { record, x, y, rx, ry, rw, rh, color: (r, g, b) } => {
                let Some(i) = c.records.get(*record).and_then(HudRecord::index_in_tex) else {
                    continue;
                };
                let (Some(Some(img)), Some((tw, th))) = (c.images.get(i), c.dims.get(i)) else {
                    continue;
                };
                let [u0, v0, u1, v1] = c.records[*record].uv;
                let (tw, th) = (*tw as f32, *th as f32);
                // `0x49a70c = 48.0` e `0x49a708 = 92.0`.
                let u = |px: i32| (u1 - u0) * (px as f32 / 48.0) + u0;
                let v = |py: i32| (v1 - v0) * (py as f32 / 92.0) + v0;
                commands.spawn((
                    piece(),
                    layer,
                    Node {
                        position_type: PositionType::Absolute,
                        left: Val::Px((x + rx) as f32 * sx),
                        top: Val::Px((y + ry) as f32 * sy),
                        width: Val::Px(*rw as f32 * sx),
                        height: Val::Px(*rh as f32 * sy),
                        ..default()
                    },
                    ImageNode {
                        image: img.clone(),
                        rect: Some(Rect::new(tw * u(*rx), th * v(*ry), tw * u(rx + rw), th * v(ry + rh))),
                        image_mode: NodeImageMode::Stretch,
                        color: lm24_render_bevy::raw_color::rgba_u8(*r, *g, *b, 0xff),
                        ..default()
                    },
                ));
            }
            HudController::Rectangle {
                x,
                y,
                width,
                height,
                color: (r, g, b),
                alpha,
            } => {
                if *width > 0 && *height > 0 {
                    commands.spawn((
                        piece(),
                        layer,
                        Node {
                            position_type: PositionType::Absolute,
                            left: Val::Px(*x as f32 * sx),
                            top: Val::Px(*y as f32 * sy),
                            width: Val::Px(*width as f32 * sx),
                            height: Val::Px(*height as f32 * sy),
                            ..default()
                        },
                        BackgroundColor(lm24_render_bevy::raw_color::rgba_u8(*r, *g, *b, *alpha)),
                    ));
                }
            }
            // `DrawLine` with two colours: the 1-line image of `gradient_box`.
            HudController::Gradient {
                x,
                y,
                width,
                left,
                right,
            } => {
                let box_ = crate::pause_menu::Box {
                    x: *x,
                    y: *y,
                    w: *width,
                    h: 1,
                    left: *left,
                    right: *right,
                };
                if let Some(e) = gradient_box(&mut commands, &mut state.texts, &mut images, &box_, (sx, sy)) {
                    commands.entity(e).insert(layer);
                }
            }
            // `DrawLine2`: the pixels of the line (Bresenham), 1x1 in `u` of the 640x480 screen.
            HudController::Line { from, until, color } => {
                for (px, py) in crate::race_hud::line_pixels(*from, *until) {
                    if let Some(e) = rectangle(&mut commands, (px as f32, py as f32, 1.0, 1.0), (sx, sy), *color) {
                        commands.entity(e).insert(layer);
                    }
                }
            }
            HudController::Glow {
                record,
                x0,
                y0,
                x1,
                y1,
                color,
                alpha,
            } => {
                let (Some(r), Some(sums)) = (c.records.get(*record), sums.as_deref_mut()) else {
                    continue;
                };
                let Some(Some(img)) = r.index_in_tex().and_then(|i| c.images.get(i)) else {
                    continue;
                };
                let [u0, v0, u1, v1] = r.uv;
                let m = lm24_render_bevy::ui_add::SumInUi::from_bytes(
                    img.clone(),
                    [u0, v1, u1, v0],
                    *color,
                    *alpha,
                );
                commands.spawn((
                    piece(),
                    layer,
                    Node {
                        position_type: PositionType::Absolute,
                        left: Val::Px(*x0 as f32 * sx),
                        top: Val::Px(*y0 as f32 * sy),
                        width: Val::Px((x1 - x0) as f32 * sx),
                        height: Val::Px((y1 - y0) as f32 * sy),
                        ..default()
                    },
                    MaterialNode(sums.add(m)),
                ));
            }
            HudController::Text {
                x,
                y,
                text,
                font,
                alignment,
                color,
                alpha,
            } => draw_text_trk(
                &mut commands,
                c,
                (sx, sy),
                (*x, *y),
                text,
                *font,
                *alignment,
                *color,
                *alpha,
            ),
        }
    }
    state.counter_4b06c0 = new_counter_4b06c0;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_hud_switches_on_with_any_value_but_empty_and_zero() {
        assert!(no_hud_on("1") && !no_hud_on("") && !no_hud_on("0"));
    }
    use crate::race_hud::record;

    /// A HUD tree like the frame's: the root and two pieces, the 2nd at `x` pixels.
    fn tree(w: &mut World, x: f32, new: bool) -> Entity {
        let root = w.spawn((HudPiece, Node::default())).id();
        if new {
            w.entity_mut(root).insert(NewHudRoot);
        }
        w.spawn((HudPiece, ChildOf(root), Node::default(), BackgroundColor(Color::BLACK)));
        w.spawn((
            HudPiece,
            ChildOf(root),
            Node { left: Val::Px(x), ..default() },
            ImageNode::default(),
        ));
        root
    }

    /// A tree equal to the previous one is despawned and the previous one stays; a different one
    /// takes its place.
    #[test]
    fn a_hud_equal_to_the_previous_one_is_not_rebuilt() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins).add_systems(Update, swap_the_hud);
        let old = tree(app.world_mut(), 10.0, false);
        let same = tree(app.world_mut(), 10.0, true);
        app.update();
        assert!(app.world().get_entity(old).is_ok());
        assert!(app.world().get_entity(same).is_err());
        let other = tree(app.world_mut(), 11.0, true);
        app.update();
        assert!(app.world().get_entity(old).is_err());
        assert!(app.world().get_entity(other).is_ok());
        assert!(app.world().get::<NewHudRoot>(other).is_none());
        let n = app.world_mut().query_filtered::<(), With<HudPiece>>().iter(app.world()).count();
        assert_eq!(n, 3);
    }

    #[test]
    fn hud_not_if_stretches_in_a_wide_window() {
        assert_eq!(
            HudScreen::from_window(1280.0, 960.0),
            HudScreen { w: 640, cx: 320, scale: (2.0, 2.0) }
        );
        for (l, a, w) in [(1920.0, 1080.0, 853), (2560.0, 1080.0, 1138), (3440.0, 1440.0, 1147)] {
            let e = HudScreen::from_window(l, a);
            assert_eq!(e.w, w);
            assert!((e.scale.0 / e.scale.1 - 1.0).abs() < 0.001, "{e:?}");
            assert!((e.w as f32 * e.scale.0 - l).abs() < 0.01);
        }
        assert_eq!(HudScreen::from_window(1280.0, 1024.0).w, 640);
        assert_eq!(crate::race_hud::instrument_origin(1147, 480), (1147 - 184, 396));
    }

    #[test]
    fn music_title_cuts_if_to_fit_in_bar() {
        let l = |t: &str| t.chars().count() as i32 * 10;
        assert_eq!(cut_to_fit("CD TRACK - ABC", 140, l), "CD TRACK - ABC");
        assert_eq!(cut_to_fit("CD TRACK - ABCD", 140, l), "CD TRACK -...");
        assert_eq!(cut_to_fit("CD TRACK - ABC DEFGHI", 180, l), "CD TRACK - ABC...");
        assert_eq!(without_accent('Ã'), 'A');
    }

    fn reg(handle: u16, l: u8, a: u8, uv: [f32; 4]) -> HudRecord {
        HudRecord {
            handle,
            field_2: 0,
            width: l,
            height: a,
            uv,
        }
    }

    #[test]
    fn sprite_uses_record_and_texture_handle_minus_99() {
        let mut records = vec![reg(0, 0, 0, [0.0; 4]); 70];
        records[record::PANEL] = reg(101, 174, 74, [0.25, 0.5, 0.75, 1.0]);
        let cmds = [HudController::Sprite {
            record: record::PANEL,
            x: 456,
            y: 396,
        }];
        let dims = [(64, 64), (64, 64), (256, 128)];
        let (v, omit) = translate_controls(&cmds, &records, &dims);
        assert_eq!(omit, 0);
        assert_eq!(
            v,
            vec![SpritePx {
                x: 456,
                y: 396,
                width: 174.0,
                height: 74.0,
                rect: [64.0, 64.0, 192.0, 128.0],
            }]
        );
    }

    #[test]
    fn bars_text_and_empty_records_do_not_generate_sprites() {
        let records = vec![reg(0, 0, 0, [0.0; 4]); 70];
        let cmds = [
            HudController::Text {
                x: 0,
                y: 0,
                text: "R".into(),
                font: HudFont::Panel,
                alignment: Align::Left,
                color: (255, 255, 255),
                alpha: 255,
            },
            HudController::Sprite {
                record: record::PANEL,
                x: 0,
                y: 0,
            },
        ];
        let (v, omit) = translate_controls(&cmds, &records, &[]);
        assert!(v.is_empty());
        assert_eq!(omit, 2);
    }
}
