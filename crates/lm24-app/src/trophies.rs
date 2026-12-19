//! The trophy screens 29, 34 and 35 (`FUN_10037700`, `FUN_100526d0`, `FUN_10057200`): the drawing
//! of [`lm24_engine::trophies`] in Bevy, in original pixels (640×480).
//!
//! The background of the branch (`winarc` / `winspr` / `winend` / `winlemans` / `lose`, from
//! `lemans.pck`) covers the whole screen; there is no title, red line, clock, list or generic
//! footer strip (the menu frame is hidden).

use bevy::asset::RenderAssetUsages;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use lm24_data::f24::{ChannelOrder, F24Image};
use lm24_data::video_avi::{search_ffmpeg, Ffmpeg, VideoFlow};
use lm24_engine::trophies::{
    is_trophy, TrophyScene, FOOTER_CORNER, VIDEO_CORNER, FRAME_COLOR, STRIP_FORCE,
    VIDEO_BOARD,
};
use std::collections::HashMap;

use crate::standings::image;
use crate::menus::{strip_alpha, menus_area, Backgrounds, AppMenus, MenuRoot};
use crate::lmf_text::{self, MenuFonts, Line};
use crate::Game;

/// The pieces: 0 = background, 1 = primitives, 2 = video, 3.. = texts.
const TEXT_PIECES: usize = 4;

/// A primitive painted by the CPU.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Prim {
    /// Opaque rectangle `(x, y, width, height)` (`FUN_10013900`).
    Full {
        x: i32,
        y: i32,
        l: i32,
        a: i32,
        color: u32,
    },
    /// Black blended with the background (`FUN_10015e80`).
    Strip {
        x: i32,
        y: i32,
        l: i32,
        a: i32,
        force: u8,
    },
    /// Horizontal or vertical 1 px line (`FUN_100130f0`), both ends included.
    Line {
        x0: i32,
        y0: i32,
        x1: i32,
        y1: i32,
        color: u32,
    },
}

/// A text to place: `(text, font, x, y, right)`; `right` = aligned to the right of `x`.
pub type RankText = (String, u8, i32, i32, bool);

/// The primitives and texts of the scene. `width(text, font)` and `height` are those of font 2.
pub fn primitives(
    scene: &TrophyScene,
    width: &dyn Fn(&str, u8) -> i32,
    height_2: i32,
) -> (Vec<Prim>, Vec<RankText>) {
    let mut prims = Vec::new();
    let mut texts = Vec::new();
    let [qx, qy, ql, qa] = VIDEO_BOARD;
    let mut done_board = false;
    let mut put_board = |prims: &mut Vec<Prim>| {
        if scene.video_board && !done_board {
            done_board = true;
            prims.push(Prim::Full {
                x: qx,
                y: qy,
                l: ql,
                a: qa,
                color: 0,
            });
            for (x0, y0, x1, y1) in [
                (qx, qy, qx, qy + qa),
                (qx, qy, qx + ql, qy),
                (qx + ql, qy, qx + ql, qy + qa),
                (qx, qy + qa, qx + ql, qy + qa),
            ] {
                prims.push(Prim::Line {
                    x0,
                    y0,
                    x1,
                    y1,
                    color: FRAME_COLOR,
                });
            }
        }
    };
    for (i, c) in scene.boxes.iter().enumerate() {
        // The video frame comes after *Congratulations* and before the trophy line.
        if i == 1 {
            put_board(&mut prims);
        }
        let l = width(&c.text, 2) + 10;
        let a = height_2 + 8;
        prims.push(Prim::Full {
            x: c.x,
            y: c.y,
            l,
            a,
            color: 0,
        });
        for (x0, y0, x1, y1) in [
            (c.x, c.y, c.x + l, c.y),
            (c.x, c.y, c.x, c.y + a),
            (c.x + l, c.y, c.x + l, c.y + a),
            (c.x, c.y + a, c.x + l, c.y + a),
        ] {
            prims.push(Prim::Line {
                x0,
                y0,
                x1,
                y1,
                color: FRAME_COLOR,
            });
        }
        texts.push((c.text.clone(), 2, c.x + 5, c.y + 4, false));
    }
    put_board(&mut prims);
    if let Some(footer) = &scene.footer {
        prims.push(Prim::Strip {
            x: 0,
            y: 460,
            l: 640,
            a: 20,
            force: STRIP_FORCE,
        });
        texts.push((
            footer.clone(),
            lmf_text::BIG_FONT,
            FOOTER_CORNER[0],
            FOOTER_CORNER[1],
            true,
        ));
    }
    (prims, texts)
}

fn rgb(c: u32) -> [u8; 3] {
    [(c >> 16) as u8, (c >> 8) as u8, c as u8]
}

/// Paints the primitives on a transparent 640×480 RGBA image, in list order.
pub fn paint(prims: &[Prim]) -> Vec<u8> {
    const L: i32 = 640;
    const A: i32 = 480;
    let mut img = vec![0u8; (L * A * 4) as usize];
    let mut point = |x: i32, y: i32, color: [u8; 3], a: f32| {
        if (0..L).contains(&x) && (0..A).contains(&y) {
            let o = ((y * L + x) * 4) as usize;
            let px = &mut img[o..o + 4];
            let from = f32::from(px[3]) / 255.0;
            let oa = a + from * (1.0 - a);
            if oa > 0.0 {
                for c in 0..3 {
                    px[c] = ((f32::from(color[c]) * a + f32::from(px[c]) * from * (1.0 - a)) / oa)
                        .round() as u8;
                }
                px[3] = (oa * 255.0).round() as u8;
            }
        }
    };
    for p in prims {
        match *p {
            Prim::Full { x, y, l, a, color } => {
                for yy in y..y + a {
                    for xx in x..x + l {
                        point(xx, yy, rgb(color), 1.0);
                    }
                }
            }
            Prim::Strip { x, y, l, a, force } => {
                let al = strip_alpha(force);
                for yy in y..y + a {
                    for xx in x..x + l {
                        point(xx, yy, [0, 0, 0], al);
                    }
                }
            }
            Prim::Line {
                x0,
                y0,
                x1,
                y1,
                color,
            } => {
                for yy in y0.min(y1)..=y0.max(y1) {
                    for xx in x0.min(x1)..=x0.max(x1) {
                        point(xx, yy, rgb(color), 1.0);
                    }
                }
            }
        }
    }
    img
}

/// A piece of the screen.
#[derive(Component, Debug, Clone, Copy)]
pub struct TrophyPiece(pub usize);

struct TrophyVideo {
    name: String,
    flow: Option<VideoFlow>,
    image: Handle<Image>,
    accumulated: f32,
}

#[derive(Default)]
pub struct TrophyState {
    ffmpeg: Option<Option<Ffmpeg>>,
    video: Option<TrophyVideo>,
    backgrounds: HashMap<&'static str, Option<Handle<Image>>>,
    texts: HashMap<(String, u8), (Handle<Image>, Vec2)>,
    canvas: Option<Handle<Image>>,
    last: Vec<Prim>,
    inside: bool,
}

fn open_video(
    root: &std::path::Path,
    name: &str,
    ffmpeg: Option<&Ffmpeg>,
    images: &mut Assets<Image>,
) -> TrophyVideo {
    let path = root.join("Data").join("avi").join(name);
    let flow = match VideoFlow::open(&path, ffmpeg) {
        Ok(f) => {
            println!(
                "trophy: video {} ({}x{})",
                path.display(),
                f.width(),
                f.height()
            );
            Some(f)
        }
        Err(e) => {
            println!("trophy: no video ({}: {e})", path.display());
            None
        }
    };
    let (l, a) = flow
        .as_ref()
        .map(|f| (f.width(), f.height()))
        .unwrap_or((160, 120));
    let image = images.add(Image::new(
        Extent3d {
            width: l,
            height: a,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        vec![0u8; (l * a * 4) as usize],
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::default(),
    ));
    TrophyVideo {
        name: name.to_string(),
        flow,
        image,
        accumulated: f32::INFINITY,
    }
}

fn advance_video(v: &mut TrophyVideo, dt: f32, images: &mut Assets<Image>) {
    let Some(flow) = v.flow.as_mut() else {
        return;
    };
    let fps = flow.info().fps();
    let this_step = if fps > 0.0 {
        (1.0 / fps) as f32
    } else {
        1.0 / 15.0
    };
    v.accumulated += dt;
    if v.accumulated < this_step {
        return;
    }
    v.accumulated = if v.accumulated.is_finite() {
        v.accumulated % this_step
    } else {
        0.0
    };
    let board = match flow.next() {
        Ok(Some(q)) => Some(q),
        _ => flow
            .restart()
            .ok()
            .and_then(|_| flow.next().ok().flatten()),
    };
    if let (Some(q), Some(mut img)) = (board, images.get_mut(&v.image)) {
        if let Some(data) = img.data.as_mut() {
            if data.len() == q.len() {
                data.copy_from_slice(&q);
            }
        }
    }
}

fn load_background(
    backgrounds: &Backgrounds,
    name: &str,
    images: &mut Assets<Image>,
) -> Option<Handle<Image>> {
    let package = backgrounds.package()?;
    let im = F24Image::parse(package.data_of(package.entry(name)?)).ok()?;
    let (l, a) = (im.width(), im.height());
    Some(images.add(Image::new(
        Extent3d {
            width: l,
            height: a,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        im.to_rgba8(ChannelOrder::Rgb),
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::default(),
    )))
}

/// The drawing of screens 29 / 34 / 35 in Bevy.
#[allow(clippy::too_many_arguments)]
pub fn draw_trophies(
    mut commands: Commands,
    frontend: Res<AppMenus>,
    game: Res<Game>,
    time: Res<Time>,
    backgrounds: Option<Res<Backgrounds>>,
    fonts: Option<Res<MenuFonts>>,
    window: Query<&Window, With<bevy::window::PrimaryWindow>>,
    root: Query<Entity, With<MenuRoot>>,
    mut images: ResMut<Assets<Image>>,
    mut pieces: Query<(&TrophyPiece, &mut Node, &mut Visibility, &mut ImageNode)>,
    mut state: Local<TrophyState>,
) {
    let menus = &frontend.0.menus;
    if pieces.is_empty() {
        if let Some(r) = root.iter().next() {
            for i in 0..3 + TEXT_PIECES {
                let e = commands
                    .spawn((
                        Node {
                            position_type: PositionType::Absolute,
                            ..default()
                        },
                        ImageNode::default(),
                        Visibility::Hidden,
                        TrophyPiece(i),
                    ))
                    .id();
                commands.entity(r).add_children(&[e]);
            }
        }
        return;
    }
    // The *End of Season* notice covers the screen that opened it (30 or 12). The engine gives the
    // texts in English; the translation happens here.
    let scene = if let Some(c) = menus.end_of_season_notice_scene() {
        Some(c)
    } else if is_trophy(menus.screen) {
        menus.trophy_scene()
    } else {
        None
    };
    let scene = scene.map(|mut c| {
        let language = menus.options.language;
        translate_scene(
            &mut c,
            language,
            &|t| crate::translations::translate(t, language),
            &|t| crate::translations::translate_composite(t, language),
        );
        c
    });
    let Some(scene) = scene else {
        if state.inside {
            println!("trophy: left the screen");
            state.inside = false;
            state.video = None;
        }
        for (_, _, mut vis, _) in pieces.iter_mut() {
            vis.set_if_neq(Visibility::Hidden);
        }
        return;
    };
    let (Some(fonts), Some(w)) = (fonts, window.iter().next()) else {
        return;
    };
    if !state.inside {
        state.inside = true;
        println!(
            "trophy: screen {} — background {}, video {:?}",
            menus.screen, scene.background, scene.video
        );
    }
    let factor = menus_area(w)[1] / 480.0;
    // The video.
    match scene.video.as_deref() {
        Some(name) => {
            if state.video.as_ref().map(|v| v.name.as_str()) != Some(name) {
                let ff = state.ffmpeg.get_or_insert_with(search_ffmpeg).clone();
                state.video = Some(open_video(
                    &game.runtime.root,
                    name,
                    ff.as_ref(),
                    &mut images,
                ));
            }
            if let Some(v) = state.video.as_mut() {
                advance_video(v, time.delta_secs(), &mut images);
            }
        }
        None => state.video = None,
    }
    // The primitives.
    let height_2 = fonts
        .font(lmf_text::LARGE_FONT)
        .map(|f| f.height)
        .unwrap_or(23);
    let width = |s: &str, f: u8| fonts.font(f).map(|f| f.width(s)).unwrap_or(0);
    let (prims, texts) = primitives(&scene, &width, height_2);
    if state.canvas.is_none() || state.last != prims {
        let rgba = paint(&prims);
        match state.canvas.clone() {
            Some(h) => {
                if let Some(mut im) = images.get_mut(&h) {
                    im.data = Some(rgba);
                }
            }
            None => state.canvas = Some(image(640, 480, rgba, &mut images)),
        }
        state.last = prims;
    }
    let background = match (state.backgrounds.get(scene.background).cloned(), backgrounds.as_deref()) {
        (Some(h), _) => h,
        (None, Some(f)) => {
            let h = load_background(f, scene.background, &mut images);
            state.backgrounds.insert(scene.background, h.clone());
            h
        }
        (None, None) => None,
    };
    let adjust = |node: &mut Node, x: f32, y: f32, l: f32, a: f32| {
        let (esq, top, lv, av) = (
            Val::Px(x * factor),
            Val::Px(y * factor),
            Val::Px(l * factor),
            Val::Px(a * factor),
        );
        if node.left != esq || node.top != top || node.width != lv || node.height != av {
            node.left = esq;
            node.top = top;
            node.width = lv;
            node.height = av;
        }
    };
    for (piece, mut node, mut vis, mut img) in pieces.iter_mut() {
        match piece.0 {
            0 => {
                let Some(h) = background.clone() else {
                    vis.set_if_neq(Visibility::Hidden);
                    continue;
                };
                if img.image != h {
                    img.image = h;
                }
                adjust(&mut node, 0.0, 0.0, 640.0, 480.0);
                vis.set_if_neq(Visibility::Inherited);
            }
            1 => {
                let Some(h) = state.canvas.clone() else {
                    continue;
                };
                if img.image != h {
                    img.image = h;
                }
                adjust(&mut node, 0.0, 0.0, 640.0, 480.0);
                vis.set_if_neq(Visibility::Inherited);
            }
            2 => {
                let Some(v) = state.video.as_ref() else {
                    vis.set_if_neq(Visibility::Hidden);
                    continue;
                };
                let (l, a) = v
                    .flow
                    .as_ref()
                    .map(|f| (f.width() as f32, f.height() as f32))
                    .unwrap_or((160.0, 120.0));
                if img.image != v.image {
                    img.image = v.image.clone();
                }
                img.color = Color::WHITE;
                adjust(
                    &mut node,
                    VIDEO_CORNER[0] as f32,
                    VIDEO_CORNER[1] as f32,
                    l,
                    a,
                );
                vis.set_if_neq(Visibility::Inherited);
            }
            n => {
                let Some((t, f, x, y, right)) = texts.get(n - 3).cloned() else {
                    vis.set_if_neq(Visibility::Hidden);
                    continue;
                };
                let key = (t.clone(), f);
                if !state.texts.contains_key(&key) {
                    let Some(font) = fonts.font(f) else {
                        continue;
                    };
                    let b = lmf_text::draw_block(
                        font,
                        &[Line::full(t.clone())],
                        [1.0, 1.0, 1.0],
                        false,
                        None,
                    );
                    let h = image(b.width, b.height, b.rgba, &mut images);
                    state.texts.insert(
                        key.clone(),
                        (h, Vec2::new(b.width as f32, b.height as f32)),
                    );
                }
                let (h, tam) = state.texts[&key].clone();
                let x = if right { x as f32 - tam.x } else { x as f32 };
                img.image = h;
                img.color = Color::WHITE;
                adjust(&mut node, x, y as f32, tam.x, tam.y);
                vis.set_if_neq(Visibility::Inherited);
            }
        }
    }
}

/// Translates the texts of a trophy scene (the engine gives them in English) with the
/// `frontend.dll` tables: the boxes through `translate`, the trophy line part by part (with the
/// Spanish `¡`) and the footer *Enter - Next* through `composite` (each side of the ` - `).
fn translate_scene(
    c: &mut TrophyScene,
    language: u8,
    translate: &dyn Fn(&str) -> String,
    composite: &dyn Fn(&str) -> String,
) {
    for b in &mut c.boxes {
        b.text = match b.line {
            Some(l) => l.join(language, translate),
            None => translate(&b.text),
        };
    }
    if let Some(f) = &mut c.footer {
        *f = composite(f);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lm24_engine::frontend::{Menus, CHALLENGE_TROPHY, TROPHY_LE_MANS};

    fn width(s: &str, _f: u8) -> i32 {
        s.chars().count() as i32 * 10
    }

    #[test]
    fn end_of_season_is_only_the_box_at_50_360_without_strip() {
        let mut m = Menus::default();
        assert!(m.end_of_season_notice_scene().is_none());
        m.open_end_of_season_notice();
        let scene = m.end_of_season_notice_scene().unwrap();
        let (prims, texts) = primitives(&scene, &width, 23);
        // The box: black 13x10+10 by 23+8 and the frame; nothing else (no strip or footer).
        assert_eq!(
            prims[0],
            Prim::Full {
                x: 50,
                y: 360,
                l: 140,
                a: 31,
                color: 0
            }
        );
        assert_eq!(prims.len(), 5);
        assert!(!prims.iter().any(|p| matches!(p, Prim::Strip { .. })));
        assert_eq!(texts, vec![("End of Season".to_string(), 2, 55, 364, false)]);
    }

    /// With the tables of the installed `frontend.dll`, the 3 trophy scenes translate into the 5
    /// languages: no box nor the footer stays in English, the trophy line starts with `¡` in
    /// Spanish and English stays the same.
    #[test]
    fn trophy_scenes_translate_through_frontend_dll() {
        let path = r"C:\Infogrames Games\Le Mans 24 Hours\Bin\frontend.dll";
        let Ok(b) = std::fs::read(path) else {
            return;
        };
        let mut t = crate::translations::Translations::from_dll(&b).expect("frontend.dll is a PE");
        t.join_improvements();
        let mut scenes = Vec::new();
        let mut m = Menus::default();
        for stage in [0, 8, 17] {
            m.campaign.stage = stage;
            m.go_to(CHALLENGE_TROPHY);
            scenes.push(m.trophy_scene().unwrap());
        }
        m.campaign.careers[1].player_team = 0x40;
        m.campaign.region = 1;
        m.go_to(lm24_engine::frontend::SPRINT_TROPHY);
        scenes.push(m.trophy_scene().unwrap());
        m.campaign.careers[1].player_team = 0;
        scenes.push(m.trophy_scene().unwrap());
        m.game.player_car = 5;
        m.go_to(TROPHY_LE_MANS);
        for class in [0, 1, 2, 3] {
            m.campaign.careers[2].round = class;
            scenes.push(m.trophy_scene().unwrap());
        }
        for scene in scenes {
            for language in 0..6u8 {
                let mut c = scene.clone();
                translate_scene(&mut c, language, &|s| t.translate(s, language), &|s| {
                    t.translate_composite(s, language)
                });
                for (translated, english) in c.boxes.iter().zip(&scene.boxes) {
                    if language == 0 {
                        assert_eq!(translated.text, english.text);
                        continue;
                    }
                    // «Game Over» is the same in German in the original.
                    if !(language == 2 && english.text == "Game Over") {
                        assert_ne!(translated.text, english.text, "language {language}");
                    }
                    if english.line.is_some() {
                        assert_eq!(translated.text.starts_with('¡'), language == 3);
                    }
                }
                if language > 0 {
                    assert_ne!(c.footer, scene.footer, "language {language}");
                }
            }
        }
    }

    #[test]
    fn victory_puts_video_boxes_board_and_strip() {
        let mut m = Menus::default();
        m.campaign.stage = 0;
        m.go_to(CHALLENGE_TROPHY);
        let scene = m.trophy_scene().unwrap();
        let (prims, texts) = primitives(&scene, &width, 23);
        assert_eq!(
            prims[0],
            Prim::Full {
                x: 50,
                y: 135,
                l: 170,
                a: 31,
                color: 0
            }
        );
        assert_eq!(
            prims[1],
            Prim::Line {
                x0: 50,
                y0: 135,
                x1: 220,
                y1: 135,
                color: 0x777777
            }
        );
        assert_eq!(
            prims[5],
            Prim::Full {
                x: 50,
                y: 180,
                l: 165,
                a: 160,
                color: 0
            }
        );
        assert_eq!(
            prims[8],
            Prim::Line {
                x0: 215,
                y0: 180,
                x1: 215,
                y1: 340,
                color: 0x777777
            }
        );
        assert_eq!(
            prims[9],
            Prim::Line {
                x0: 50,
                y0: 340,
                x1: 215,
                y1: 340,
                color: 0x777777
            }
        );
        assert!(prims.contains(&Prim::Full {
            x: 50,
            y: 360,
            l: "GT2 Amateur Challenge Winner!".len() as i32 * 10 + 10,
            a: 31,
            color: 0
        }));
        assert_eq!(
            *prims.last().unwrap(),
            Prim::Strip {
                x: 0,
                y: 460,
                l: 640,
                a: 20,
                force: 0xa0
            }
        );
        assert_eq!(
            texts[0],
            ("Congratulations!".to_string(), 2, 55, 139, false)
        );
        assert_eq!(texts[1].2, 55);
        assert_eq!(texts[1].3, 364);
        assert_eq!(texts[2], ("Enter - Next".to_string(), 0, 610, 462, true));
    }

    #[test]
    fn game_over_has_no_video_board() {
        let mut m = Menus::default();
        m.game.player_car = 5;
        m.go_to(TROPHY_LE_MANS);
        let scene = m.trophy_scene().unwrap();
        let (prims, texts) = primitives(&scene, &width, 23);
        assert!(!prims.contains(&Prim::Full {
            x: 50,
            y: 180,
            l: 165,
            a: 160,
            color: 0
        }));
        assert_eq!(texts[0].2, 60);
        assert_eq!(texts[0].3, 329);
        assert_eq!(texts[1].3, 369);
    }

    #[test]
    fn paint_puts_black_frame_and_strip() {
        let img = paint(&[
            Prim::Full {
                x: 10,
                y: 10,
                l: 4,
                a: 3,
                color: 0,
            },
            Prim::Line {
                x0: 10,
                y0: 10,
                x1: 14,
                y1: 10,
                color: 0x777777,
            },
            Prim::Strip {
                x: 0,
                y: 460,
                l: 640,
                a: 20,
                force: 0xa0,
            },
        ]);
        let px = |x: usize, y: usize| &img[(y * 640 + x) * 4..(y * 640 + x) * 4 + 4];
        assert_eq!(px(11, 11), [0, 0, 0, 255]);
        assert_eq!(
            px(14, 10),
            [0x77, 0x77, 0x77, 255],
            "the line goes up to x1 included"
        );
        assert_eq!(px(11, 10), [0x77, 0x77, 0x77, 255]);
        assert_eq!(px(5, 5)[3], 0, "outside everything it is transparent");
        let f = px(100, 470);
        assert_eq!(f[0], 0);
        assert!(f[3] > 0 && f[3] < 255, "the strip blends");
    }
}
