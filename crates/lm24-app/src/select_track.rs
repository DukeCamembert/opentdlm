//! Screen 18 — *Select Track* (drawing `FUN_1003d1c0`; the keys and the animations belong to the
//! engine, `Menus::select_track_screen` and `Menus::advance_track`). The list, the background, the
//! title and the clock are those of the menus; this module draws the rest, in original pixels
//! (640×480): the logo, the track image, the track name, the weather icon, the time and the footer.
//!
//! It also draws the similar screens: 10, 16, 25, 26, 32 and 40.

use bevy::asset::RenderAssetUsages;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use lm24_data::f24::{ChannelOrder, F24Image};
use lm24_data::frontend_flows::sprite_per_name;
use lm24_engine::frontend::{self, Menus};
use std::collections::HashMap;

use crate::menus::{menus_area, Backgrounds, AppMenus, MenuRoot};
use crate::lmf_text::{self, MenuFonts, Line};
use crate::Game;

/// How many pieces the screen may have at once (screen 26: up to 10 carousel images and 2 texts).
const PIECES: usize = 16;
/// The x centre of the track image and the y of its middle (`0x1fa`, `0xf1`).
pub const IMAGE_CENTER: [i32; 2] = [506, 241];

/// What is drawn, in original pixels. The order of the list is the drawing order.
#[derive(Debug, Clone, PartialEq)]
pub enum Element {
    /// A text; `x` is the left corner, the right one (`align_right`) or the centre (`centered`).
    Text {
        text: String,
        font: u8,
        force: f32,
        x: i32,
        y: i32,
        align_right: bool,
        centered: bool,
    },
    /// A sprite of the `.pck` by name; `without_black` = the black pixels become transparent.
    Sprite {
        name: &'static str,
        without_black: bool,
        x: i32,
        y: i32,
    },
    /// The track image: centred at `cx`, top at `cy − height/2`, with the scales `(sx, sy)`.
    TrackImage { cx: i32, cy: i32, sx: f32, sy: f32 },
    /// An image of the carousel of screen 26 (`track<track>.f24`), like `FUN_1000fae0`: width
    /// `|ftol(w·sx)|`.
    CarouselImage {
        track: u32,
        x: i32,
        y: i32,
        sx: f32,
        sy: f32,
    },
    /// A text of colour `color`, centred at `x` (`FUN_100111f0(color, text, x, y, font)`).
    ColorText {
        text: String,
        font: u8,
        color: [f32; 3],
        x: i32,
        y: i32,
    },
    /// A black rectangle with the strength `force`.
    Mask {
        force: f32,
        x: i32,
        y: i32,
        l: i32,
        a: i32,
    },
}

fn t(english: &str, language: u8) -> String {
    crate::translations::translate(english, language)
}

/// The drawing of screen 18 in this frame (without the background, the list, the title and the
/// clock).
pub fn scene(menus: &Menus) -> Vec<Element> {
    let language = menus.options.language;
    let j = &menus.game;
    let a = &menus.track_animation;
    let mut v = vec![
        Element::Sprite {
            name: "24.f24",
            without_black: true,
            x: 540,
            y: 380,
        },
        Element::Sprite {
            name: frontend::weather_icon(j.weather, j.track_number, j.day_hour),
            without_black: false,
            x: 83,
            y: 200,
        },
        Element::Text {
            text: t(frontend::track_name(j.track_number), language),
            font: lmf_text::LARGE_FONT,
            force: a.name_force.clamp(0, 255) as f32 / 256.0,
            x: 320,
            y: 330,
            align_right: false,
            centered: true,
        },
    ];
    let (sx, sy) = a.scales();
    v.push(Element::TrackImage {
        cx: IMAGE_CENTER[0],
        cy: IMAGE_CENTER[1],
        sx,
        sy,
    });
    if a.mask > 0 {
        let force = a.mask as f32 / 256.0;
        v.push(Element::Mask {
            force,
            x: 83,
            y: 200,
            l: 120,
            a: 120,
        });
        v.push(Element::Mask {
            force,
            x: 418,
            y: 178,
            l: 178,
            a: 128,
        });
    }
    // With the pad in use (improvement), the key gives way to the glyph of the button.
    let glyphs = menus.options.glyph_family();
    let footer = |text: String, x: i32, align_right: bool| Element::Text {
        text: crate::glyphs::footer_if(text, glyphs),
        font: lmf_text::BIG_FONT,
        force: 1.0,
        x,
        y: 462,
        align_right,
        centered: false,
    };
    let lr = format!("{}/{}", t("Left", language), t("Right", language));
    let lr_select = format!("{lr} - {}", t("Select", language));
    let enter_select = t("Enter - Select", language);
    match menus.block().selected {
        0 => {
            let x = if language == 3 { 10 } else { 30 };
            let s = format!("{lr} - {}/{}", t("Previous", language), t("Next", language));
            v.push(footer(s, x, false));
            v.push(footer(enter_select, 610, true));
        }
        1 | 2 => v.push(footer(lr_select, 610, true)),
        3 => {
            v.push(footer(lr_select, 610, true));
            if j.pits().on() {
                let mut s = format!("{} - {}", t("Enter", language), t("Car Setup", language));
                if language == 3 {
                    // `0x1003d8ed`: cuts at `len − 11` (bytes in the original; characters here).
                    let n = s.chars().count().saturating_sub(11);
                    s = s.chars().take(n).collect();
                }
                v.push(footer(s, 30, false));
            }
        }
        _ => v.push(footer(enter_select, 610, true)),
    }
    v
}

/// The weather icon of screen 40 (`FUN_10051c60`): that of screen 18, except for the clear sky,
/// which gives `moonstars` at night.
pub fn weather_40_icon(weather: u32, track: u32, night: bool) -> &'static str {
    match weather {
        // `0x10051c60`: `DAT_1022eb64[round] == 1` or track 6/16, and the track is neither 8 nor
        // 18.
        0 if (night || track == 6 || track == 16) && track != 8 && track != 18 => {
            frontend::NIGHT_ICON
        }
        c => frontend::WEATHER_ICONS[(c as usize).min(3)],
    }
}

/// The drawing of screen 40 (*Next Race*, `FUN_10051c60`) without the background, the list, the
/// title and the footer of the menus.
pub fn scene_40(menus: &Menus, strip: i32) -> Vec<Element> {
    let language = menus.options.language;
    let r = menus.campaign.current_round();
    let mut v = vec![
        Element::Sprite {
            name: weather_40_icon(r.weather as u32, r.track, r.night()),
            without_black: false,
            x: 83,
            y: 200,
        },
        Element::Text {
            text: t(frontend::track_name(r.track), language),
            font: lmf_text::LARGE_FONT,
            force: 1.0,
            x: 320,
            y: 330,
            align_right: false,
            centered: true,
        },
        Element::TrackImage {
            cx: IMAGE_CENTER[0],
            cy: IMAGE_CENTER[1],
            sx: 1.0,
            sy: 1.0,
        },
    ];
    if strip > 0 {
        // The extra footer strip (`DAT_101e2fb0`): `(0, 0x1cc - f, 640, f)`.
        v.push(Element::Mask {
            force: crate::menus::footer_strip_alpha(),
            x: 0,
            y: 0x1cc - strip,
            l: 640,
            a: strip,
        });
    }
    if menus.block().selected == 0 && strip == MAXIMUM_STRIP_16 {
        // `"%s/%s - %s"` (`0x10095588`): Left, Right, Cycle (only with the strip at 20).
        let text = format!(
            "{}/{} - {}",
            t("Left", language),
            t("Right", language),
            t("Cycle", language)
        );
        v.push(Element::Text {
            text,
            font: lmf_text::BIG_FONT,
            force: 1.0,
            x: 610,
            y: 442,
            align_right: true,
            centered: false,
        });
    }
    v
}

/// The drawing of screens 25/26 (*Challenge Track* / *Select Track* of the Time Attack,
/// `FUN_100385e0` / `FUN_1003e2e0`): the parts shared by both.
pub fn cup_scene(menus: &Menus) -> Vec<Element> {
    let language = menus.options.language;
    let Some(c) = menus.shown_race() else {
        return Vec::new();
    };
    let track = u32::from(c.track);
    vec![
        Element::Sprite {
            name: frontend::cup_weather_icon(u32::from(c.weather), track, c.hour),
            without_black: false,
            x: 83,
            y: 200,
        },
        Element::Text {
            text: t(frontend::track_name(track), language),
            font: lmf_text::LARGE_FONT,
            force: 1.0,
            x: 320,
            y: 330,
            align_right: false,
            centered: true,
        },
        Element::TrackImage {
            cx: IMAGE_CENTER[0],
            cy: IMAGE_CENTER[1],
            sx: 1.0,
            sy: 1.0,
        },
    ]
}

/// The text of the front track of screen 26, in the game language: the name, «Completed, Position
/// %d» or «Completed».
pub fn text_26(menus: &Menus) -> String {
    let language = menus.options.language;
    let text = menus.carousel_text();
    match text.strip_prefix("Completed, Position ") {
        Some(n) => format!("{}, {} {n}", t("Completed", language), t("Position", language)),
        None => t(&text, language),
    }
}

/// The drawing of screen 26 (*Select Track* of the Time Attack, `FUN_1003e2e0`) without the
/// background and the list: the carousel of track images.
pub fn scene_26(menus: &Menus) -> Vec<Element> {
    let language = menus.options.language;
    let races = menus
        .cup
        .races
        .get(menus.current_cup())
        .cloned()
        .unwrap_or_default();
    let mut v: Vec<Element> = menus
        .poses_26()
        .into_iter()
        .zip(&races)
        .map(|(p, c)| Element::CarouselImage {
            track: u32::from(c.track),
            x: p.x,
            y: p.y,
            sx: p.sx,
            sy: p.sy,
        })
        .collect();
    v.push(Element::Text {
        text: text_26(menus),
        font: lmf_text::LARGE_FONT,
        force: f32::from(menus.alpha_26()) / 256.0,
        x: 320,
        y: 150,
        align_right: false,
        centered: true,
    });
    v.push(Element::Text {
        text: format!(
            "{}/{} - {}/{}",
            t("Left", language),
            t("Right", language),
            t("Next", language),
            t("Previous", language)
        ),
        font: lmf_text::BIG_FONT,
        force: 1.0,
        x: 30,
        y: 462,
        align_right: false,
        centered: false,
    });
    v
}

/// The colour of the *New Cup Available* notice (`0xffff00`).
pub const CUP_NOTICE_COLOR: [f32; 3] = [1.0, 1.0, 0.0];

/// The arrows ◄ ► of the selected type 0 item ([`crate::menus::kind_0_item_arrows`]) as sprites.
pub fn generic_item_arrows(menus: &Menus, width: i32, height: i32, deviation: i32) -> Vec<Element> {
    let [esq, dir] = crate::menus::kind_0_item_arrows(menus, width, height, deviation);
    let sprite = |name, [x, y]: [i32; 2]| Element::Sprite {
        name,
        without_black: true,
        x,
        y,
    };
    dir.map(|c| sprite("arr_r.f24", c))
        .into_iter()
        .chain(esq.map(|c| sprite("arr_l.f24", c)))
        .collect()
}

/// The own drawing of screen 10 (*Time Attack* / *Challenge*, `FUN_100351d0`); the background, the
/// title and the list are those of the menus.
pub fn scene_10(menus: &Menus, width: i32, height: i32, deviation: i32) -> Vec<Element> {
    let mut v = Vec::new();
    if menus.new_visible_cup_notice() {
        v.push(Element::ColorText {
            text: t("New Cup Available", menus.options.language),
            font: lmf_text::LARGE_FONT,
            color: CUP_NOTICE_COLOR,
            x: 320,
            y: 160,
        });
    }
    let Some((n, value)) = menus.item_10_values().filter(|_| deviation == 0) else {
        return v;
    };
    let x = menus.layout().list[0] as i32;
    let y = menus.layout().list[1] as i32 - height / 2;
    let x0 = x - width / 2;
    let x1 = width / 2 + x;
    let done = menus.n10_done_cup();
    let move_away = if done { 20 } else { 0 };
    let sprite = |name, x, y| Element::Sprite {
        name,
        without_black: true,
        x,
        y,
    };
    let [esq, dir] = frontend::Menus::kind_0_arrows(n, value);
    if dir {
        v.push(sprite("arr_r.f24", x1 + move_away, y + 5));
    }
    if esq {
        v.push(sprite("arr_l.f24", x0 - 16 - move_away, y + 5));
    }
    if done {
        v.push(sprite("goldcup.f24", x0 - 20, y + 4));
        v.push(sprite("goldcup.f24", x1 + 5, y + 4));
    }
    v
}

/// The centre of the map `track7.f24` on screen 16 (`0x10053b73`).
pub const MAP_LE_MAN_CENTER: [i32; 2] = [516, 241];

/// The maximum height of the extra footer strip of screen 16 (`DAT_101e2fbc < 0x14`).
pub const MAXIMUM_STRIP_16: i32 = 0x14;

/// One frame of the extra strip of screen 16 (`0x10053ae0`): on line 0 (`DAT_101f3d24 == 0`) it
/// grows by 1 up to 20, on the others it shrinks.
pub fn strip_16_step(strip: i32, line: usize) -> i32 {
    if line == 0 {
        (strip + 1).min(MAXIMUM_STRIP_16)
    } else {
        (strip - 1).max(0)
    }
}

/// The drawing of screen 16 (*Le Mans Track*, `FUN_10053ae0`) without the background, the list, the
/// title and the clock.
pub fn scene_16(menus: &Menus, strip: i32) -> Vec<Element> {
    let language = menus.options.language;
    let j = &menus.game;
    let mut v = vec![
        Element::Sprite {
            name: frontend::icon_16(&j.june_ws_weather),
            without_black: false,
            x: 83,
            y: 200,
        },
        Element::Text {
            // `PTR_s_Le_Mans_Track_10087210` (6 languages), not the name of track 7 ("Le Mans").
            text: t("Le Mans Track", language),
            font: lmf_text::LARGE_FONT,
            force: 1.0,
            x: 320,
            y: 330,
            align_right: false,
            centered: true,
        },
        Element::TrackImage {
            cx: MAP_LE_MAN_CENTER[0],
            cy: MAP_LE_MAN_CENTER[1],
            sx: 1.0,
            sy: 1.0,
        },
    ];
    if strip > 0 {
        v.push(Element::Mask {
            force: crate::menus::footer_strip_alpha(),
            x: 0,
            y: 0x1cc - strip,
            l: 640,
            a: strip,
        });
    }
    if menus.block().selected == 0 && strip == MAXIMUM_STRIP_16 {
        let text = format!(
            "{}/{} - {}",
            t("Left", language),
            t("Right", language),
            t("Cycle", language)
        );
        v.push(Element::Text {
            text,
            font: lmf_text::BIG_FONT,
            force: 1.0,
            x: 610,
            y: 442,
            align_right: true,
            centered: false,
        });
    }
    v
}

/// The drawing of screen 32 (the *Select Track* of the demo, `FUN_1003a700`;
/// `lm24_engine::select_track_demo`).
pub fn scene_32(menus: &Menus) -> Vec<Element> {
    let language = menus.options.language;
    let j = &menus.game;
    let a = &menus.select_track_demo.animation;
    let mut v = vec![Element::Sprite {
        name: "24.f24",
        without_black: true,
        x: 540,
        y: 380,
    }];
    if let Some(icon) = frontend::WEATHER_ICONS.get(j.weather as usize) {
        v.push(Element::Sprite {
            name: icon,
            without_black: false,
            x: 83,
            y: 200,
        });
    }
    v.push(Element::Text {
        text: t(frontend::track_name(j.track_number), language),
        font: lmf_text::LARGE_FONT,
        force: a.name_force.clamp(0, 255) as f32 / 256.0,
        x: 320,
        y: 330,
        align_right: false,
        centered: true,
    });
    let (sx, sy) = a.scales();
    v.push(Element::TrackImage {
        cx: IMAGE_CENTER[0],
        cy: IMAGE_CENTER[1],
        sx,
        sy,
    });
    if a.mask > 0 {
        let force = a.mask as f32 / 256.0;
        for (x, y, l, al) in [(83, 200, 120, 120), (418, 178, 178, 128)] {
            v.push(Element::Mask {
                force,
                x,
                y,
                l,
                a: al,
            });
        }
    }
    if menus.block().selected == 0 {
        let text = format!(
            "{}/{} - {}/{}",
            t("Left", language),
            t("Right", language),
            t("Previous", language),
            t("Next", language)
        );
        v.push(Element::Text {
            text,
            font: lmf_text::BIG_FONT,
            force: 1.0,
            x: 30,
            y: 462,
            align_right: false,
            centered: false,
        });
    }
    v
}

/// Is this one of the screens 25/26 of the cup?
fn in_cup(menus: &Menus) -> bool {
    matches!(
        menus.screen,
        frontend::CHALLENGE_TRACK | frontend::TIME_ATTACK_TRACK
    )
}

/// The track, the weather and the time that the screen shows: on 18 the chosen ones, on 40 those of
/// the round, on 25/26 those of the cup.
fn screen_track(menus: &Menus) -> (u32, u32, u32) {
    if menus.screen == frontend::NEXT_RACE {
        let r = menus.campaign.current_round();
        (r.track, r.weather as u32, r.hour)
    } else if let Some(c) = in_cup(menus).then(|| menus.shown_race()).flatten() {
        (u32::from(c.track), u32::from(c.weather), c.hour)
    } else if menus.screen == frontend::LE_MANS_TRACK {
        (7, menus.game.weather, menus.game.day_hour)
    } else {
        (
            menus.game.track_number,
            menus.game.weather,
            menus.game.day_hour,
        )
    }
}


/// A piece of screen 18 (the `i`-th of the scene).
#[derive(Component, Debug, Clone, Copy)]
pub struct SelectTrackPiece(pub usize);

/// What the system keeps between frames.
#[derive(Default)]
pub struct SelectTrackState {
    /// The loaded track image: (number, image and size; `None` = no file).
    image: Option<(u32, Option<(Handle<Image>, Vec2)>)>,
    /// The carousel images of screen 26, per track (the original loads them on entry and frees them
    /// on exit).
    carousel: HashMap<u32, Option<(Handle<Image>, Vec2)>>,
    texts: HashMap<(String, u8), (Handle<Image>, Vec2)>,
    sprites: HashMap<(&'static str, bool), Option<(Handle<Image>, Vec2)>>,
    /// (track, weather, time, line) of the previous frame, for the log.
    seen: Option<(u32, u32, u32, usize)>,
    masks_finished: bool,
    /// The extra footer strip of screen 16 (`DAT_101e2fbc`; `0` on entry).
    strip_16: i32,
    /// The extra footer strip of screen 40 (`DAT_101e2fb0`; `0` on entry).
    strip_40: i32,
}

/// An RGBA image in Bevy; `without_black` = the black pixels become transparent.
fn rgba_image(
    img: &F24Image,
    without_black: bool,
    images: &mut Assets<Image>,
) -> (Handle<Image>, Vec2) {
    let (l, a) = (img.width(), img.height());
    let mut rgba = img.to_rgba8(ChannelOrder::Rgb);
    for px in rgba.chunks_exact_mut(4) {
        let black = px[0] < 8 && px[1] < 4 && px[2] < 8;
        px[3] = if without_black && black { 0 } else { 255 };
    }
    let h = images.add(Image::new(
        Extent3d {
            width: l,
            height: a,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        rgba,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::default(),
    ));
    (h, Vec2::new(l as f32, a as f32))
}

/// Reads `Data\frontend\tracks\track<n>.f24` (read only; Windows ignores the case).
fn load_image(
    root: &std::path::Path,
    n: u32,
    images: &mut Assets<Image>,
) -> Option<(Handle<Image>, Vec2)> {
    let path = root
        .join("Data")
        .join("frontend")
        .join("tracks")
        .join(format!("track{n}.f24"));
    let r = std::fs::read(&path)
        .ok()
        .and_then(|b| F24Image::parse(&b).ok());
    match &r {
        Some(img) => println!(
            "select track: image {} ({}x{})",
            path.display(),
            img.width(),
            img.height()
        ),
        None => println!("select track: no image {}", path.display()),
    }
    r.map(|img| rgba_image(&img, true, images))
}

/// The drawing of screen 18 in Bevy: places the pieces of [`scene`].
#[allow(clippy::too_many_arguments)]
pub fn draw_select_track(
    mut commands: Commands,
    frontend: Res<AppMenus>,
    game: Res<Game>,
    backgrounds: Option<Res<Backgrounds>>,
    fonts: Option<Res<MenuFonts>>,
    window: Query<&Window, With<bevy::window::PrimaryWindow>>,
    root: Query<Entity, With<MenuRoot>>,
    mut images: ResMut<Assets<Image>>,
    mut pieces: Query<(
        &SelectTrackPiece,
        &mut Node,
        &mut Visibility,
        &mut ImageNode,
        &mut BackgroundColor,
    )>,
    mut state: Local<SelectTrackState>,
    scroll: Option<Res<crate::menus::ListScroll>>,
) {
    let menus = &frontend.0.menus;
    let no_40 = menus.screen == frontend::NEXT_RACE;
    let no_16 = menus.screen == frontend::LE_MANS_TRACK;
    let no_32 = menus.screen == lm24_engine::select_track_demo::SELECT_TRACK_DEMO;
    let cup_node = in_cup(menus);
    let no_10 = menus.screen == frontend::TIME_ATTACK_CHALLENGE;
    let no_18 = (menus.screen == frontend::SELECT_TRACK
        || no_40
        || no_16
        || no_32
        || cup_node
        || no_10)
        && menus.box_.is_none();
    if pieces.is_empty() {
        if let Some(r) = root.iter().next() {
            for i in 0..PIECES {
                let e = commands
                    .spawn((
                        Node {
                            position_type: PositionType::Absolute,
                            ..default()
                        },
                        ImageNode::default(),
                        BackgroundColor(Color::NONE),
                        Visibility::Hidden,
                        SelectTrackPiece(i),
                    ))
                    .id();
                commands.entity(r).add_children(&[e]);
            }
        }
        return;
    }
    if !no_18 {
        if state.seen.take().is_some() {
            println!("select track: left screen 18/40");
            // The original frees the image on exit (`FUN_1005db12`).
            state.image = None;
            state.carousel.clear();
        }
        for (_, _, mut vis, ..) in pieces.iter_mut() {
            vis.set_if_neq(Visibility::Hidden);
        }
        return;
    }
    let j = &menus.game;
    let (track, weather, hour) = screen_track(menus);
    let now = (track, weather, j.fields.e58, menus.block().selected);
    if no_10 {
        // Screen 10 has no track image: only the notice and the marks of the item.
    } else if state.seen != Some(now) {
        if state.seen.is_none() {
            state.masks_finished = false;
            state.strip_16 = 0;
            state.strip_40 = 0;
            println!(
                "select track: entered — tracks {:?}, position {}",
                menus.tracks, menus.track_index
            );
        }
        if no_16 {
            println!(
                "le mans track: june.ws condition {} icon {} line {}",
                j.time_101ef40c_condition,
                frontend::icon_16(&j.june_ws_weather),
                now.3
            );
        } else if no_40 {
            println!(
                "next race: round {} track {} ({}) weather {} night {} icon {} line {}",
                menus.campaign.round,
                track,
                frontend::track_name(track),
                weather,
                menus.campaign.current_round().night() as u8,
                weather_40_icon(weather, track, menus.campaign.current_round().night()),
                now.3
            );
        } else {
            println!(
                "select track: track {} ({}) weather {} icon {} time {:?} pits {} line {}",
                track,
                frontend::track_name(track),
                weather,
                frontend::weather_icon(weather, track, hour),
                j.hour_and_minutes(),
                j.pits().index(),
                now.3
            );
        }
        state.seen = Some(now);
    }
    if !no_10 && menus.track_animation.mask == 0 && !state.masks_finished {
        println!("select track: the entry masks ended");
        state.masks_finished = true;
    }
    if !no_10 && state.image.as_ref().map(|(n, _)| *n) != Some(track) {
        let img = load_image(&game.runtime.root, track, &mut images);
        state.image = Some((track, img));
    }

    let Some(fonts) = fonts else { return };
    let no_26 = menus.screen == frontend::TIME_ATTACK_TRACK;
    if no_26 {
        for el in scene_26(menus) {
            if let Element::CarouselImage { track, .. } = el {
                if !state.carousel.contains_key(&track) {
                    let img = load_image(&game.runtime.root, track, &mut images);
                    state.carousel.insert(track, img);
                }
            }
        }
    }
    // The width of the text of the selected item and the height of the list font (the arrows of
    // type 0).
    let (width, height) = {
        let font = fonts.font(crate::menus::list_font(menus));
        let item = menus.items().get(menus.block().selected).cloned();
        let width = match (font, item) {
            (Some(f), Some(i)) => f.width(&crate::menus::translated_text(menus, &i)),
            _ => 0,
        };
        (width, font.map_or(0, |f| f.height))
    };
    let deviation = scroll.as_deref().map_or(0, |r| r.deviation());
    let mut scene = if no_10 {
        scene_10(menus, width, height, deviation)
    } else if no_26 {
        scene_26(menus)
    } else if cup_node {
        cup_scene(menus)
    } else if no_40 {
        state.strip_40 = strip_16_step(state.strip_40, menus.block().selected);
        scene_40(menus, state.strip_40)
    } else if no_32 {
        scene_32(menus)
    } else if no_16 {
        state.strip_16 = strip_16_step(state.strip_16, menus.block().selected);
        scene_16(menus, state.strip_16)
    } else {
        scene(menus)
    };
    // Screens 16 and 40 (*Qualify*, *Duration*) and 18 (*Weather*, *Time*, *Pits*, `FUN_1003dba0`):
    // the arrows of the item.
    if no_16 || no_40 || menus.screen == frontend::SELECT_TRACK {
        scene.extend(generic_item_arrows(menus, width, height, deviation));
    }
    let Some(w) = window.iter().next() else {
        return;
    };
    let factor = menus_area(w)[1] / 480.0;
    for (piece, mut node, mut vis, mut img, mut background) in pieces.iter_mut() {
        let Some(el) = scene.get(piece.0) else {
            vis.set_if_neq(Visibility::Hidden);
            continue;
        };
        // (x, y, w, h, image, image colour, background, mirrored)
        let (x, y, l, a, image, ink, full, mirror) = match el {
            Element::Text { .. } | Element::ColorText { .. } => {
                let (text, font, ink, x, align_right, centered, y) = match el {
                    Element::Text {
                        text,
                        font,
                        force,
                        x,
                        y,
                        align_right,
                        centered,
                    } => (
                        text,
                        font,
                        Color::WHITE.with_alpha(*force),
                        x,
                        *align_right,
                        *centered,
                        y,
                    ),
                    Element::ColorText {
                        text,
                        font,
                        color,
                        x,
                        y,
                    } => (text, font, Color::srgb(color[0], color[1], color[2]), x, false, true, y),
                    _ => unreachable!(),
                };
                let key = (text.clone(), *font);
                if !state.texts.contains_key(&key) {
                    let Some(f) = fonts.font(*font) else {
                        continue;
                    };
                    let b = lmf_text::draw_block(
                        f,
                        &[Line::full(text.clone())],
                        [1.0; 3],
                        false,
                        None,
                    );
                    let h = images.add(Image::new(
                        Extent3d {
                            width: b.width.max(1),
                            height: b.height.max(1),
                            depth_or_array_layers: 1,
                        },
                        TextureDimension::D2,
                        if b.rgba.is_empty() {
                            vec![0; 4]
                        } else {
                            b.rgba
                        },
                        TextureFormat::Rgba8UnormSrgb,
                        RenderAssetUsages::default(),
                    ));
                    state.texts.insert(
                        key.clone(),
                        (h, Vec2::new(b.width as f32, b.height as f32)),
                    );
                }
                let (h, s) = state.texts[&key].clone();
                let x = if align_right {
                    *x as f32 - s.x
                } else if centered {
                    *x as f32 - (s.x as i32 / 2) as f32
                } else {
                    *x as f32
                };
                (
                    x,
                    *y as f32,
                    s.x,
                    s.y,
                    Some(h),
                    ink,
                    Color::NONE,
                    false,
                )
            }
            Element::Sprite {
                name,
                without_black,
                x,
                y,
            } => {
                let Some(backgrounds) = backgrounds.as_deref() else {
                    continue;
                };
                let s = state
                    .sprites
                    .entry((*name, *without_black))
                    .or_insert_with(|| {
                        let package = backgrounds.package()?;
                        let name = sprite_per_name(name)?.name;
                        let img = F24Image::parse(package.data_of(package.entry(name)?)).ok()?;
                        Some(rgba_image(&img, *without_black, &mut images))
                    })
                    .clone();
                let Some((h, s)) = s else { continue };
                (
                    *x as f32,
                    *y as f32,
                    s.x,
                    s.y,
                    Some(h),
                    Color::WHITE,
                    Color::NONE,
                    false,
                )
            }
            Element::TrackImage { cx, cy, sx, sy } => {
                let Some((_, Some((h, s)))) = state.image.clone() else {
                    continue;
                };
                // `FUN_1000fae0`: width `|ftol(w·sx)|`, x = cx − width/2; height `|ftol(h·sy)|`.
                let l = ((s.x * sx) as i32).abs();
                let a = ((s.y * sy) as i32).abs();
                let x = cx - l / 2;
                let y = cy - (s.y * 0.5) as i32;
                (
                    x as f32,
                    y as f32,
                    l as f32,
                    a as f32,
                    Some(h),
                    Color::WHITE,
                    Color::NONE,
                    s.x * sx <= 0.0,
                )
            }
            Element::CarouselImage {
                track,
                x,
                y,
                sx,
                sy,
            } => {
                let Some(Some((h, s))) = state.carousel.get(track).cloned() else {
                    continue;
                };
                let l = ((s.x * sx) as i32).abs();
                let a = ((s.y * sy) as i32).abs();
                (
                    (x - l / 2) as f32,
                    *y as f32,
                    l as f32,
                    a as f32,
                    Some(h),
                    Color::WHITE,
                    Color::NONE,
                    s.x * sx <= 0.0,
                )
            }
            Element::Mask { force, x, y, l, a } => (
                *x as f32,
                *y as f32,
                *l as f32,
                *a as f32,
                None,
                Color::NONE,
                Color::BLACK.with_alpha(*force),
                false,
            ),
        };
        if l <= 0.0 || a <= 0.0 {
            vis.set_if_neq(Visibility::Hidden);
            continue;
        }
        let h = image.unwrap_or_default();
        if img.image != h {
            img.image = h;
        }
        if img.color != ink {
            img.color = ink;
        }
        if img.flip_x != mirror {
            img.flip_x = mirror;
        }
        if background.0 != full {
            background.0 = full;
        }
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
        vis.set_if_neq(Visibility::Inherited);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn screen_40_shows_round_track_and_cycle_only_in_qualify() {
        let mut m = Menus::default();
        m.go_to(frontend::CHAMPIONSHIP_SEASON);
        m.go_to(frontend::NEXT_RACE);
        m.campaign.seasons[0].rounds[0] = frontend::Round {
            track: 6,
            ..Default::default()
        };
        let c = scene_40(&m, 0);
        assert!(matches!(
            c[0],
            Element::Sprite {
                name: "moonstars.f24",
                x: 83,
                y: 200,
                ..
            }
        ));
        assert!(matches!(
            c[2],
            Element::TrackImage {
                cx: 506,
                cy: 241,
                ..
            }
        ));
        assert_eq!(c.len(), 3, "in Car Setup there is no Cycle");
        m.mut_block().selected = 0;
        assert!(matches!(
            scene_40(&m, MAXIMUM_STRIP_16).last(),
            Some(Element::Text {
                y: 442,
                align_right: true,
                ..
            })
        ));
        assert_eq!(weather_40_icon(0, 8, false), "sun.f24");
        assert_eq!(weather_40_icon(1, 6, false), "rain.f24");
        m.campaign.seasons[0].rounds[0] = frontend::Round {
            track: 3,
            day_time: 1,
            ..Default::default()
        };
        assert!(matches!(
            scene_40(&m, 0)[0],
            Element::Sprite {
                name: "moonstars.f24",
                ..
            }
        ));
    }

    #[test]
    fn screens_25_and_26_show_icon_name_and_cup_race_image() {
        use lm24_engine::frontend::CupRace;
        let mut m = Menus::default();
        m.cup.races = (0..frontend::STAGES)
            .map(|_| {
                vec![CupRace {
                    track: 5,
                    hour: 0xc4e0,
                    weather: 1,
                    ..Default::default()
                }]
            })
            .collect();
        m.go_to(frontend::CHALLENGE_TRACK);
        let c = cup_scene(&m);
        assert!(matches!(
            c[0],
            Element::Sprite {
                name: "rain.f24",
                x: 83,
                y: 200,
                ..
            }
        ));
        assert!(matches!(c[1], Element::Text { .. }));
        assert!(matches!(c[2], Element::TrackImage { .. }));
        assert_eq!(screen_track(&m), (5, 1, 0xc4e0));
        m.game.time_attack = true;
        m.go_to(frontend::TIME_ATTACK_TRACK);
        assert_eq!(cup_scene(&m).len(), 3);
        m.go_to(frontend::CUP_CENTER);
        assert!(cup_scene(&m).is_empty());
    }

    #[test]
    fn screen_26_draws_carousel_text_in_320_150_and_arrow_footer() {
        use lm24_engine::frontend::CupRace;
        let mut m = Menus::default();
        let race = |track| CupRace {
            track,
            ..Default::default()
        };
        m.cup.races = (0..frontend::STAGES)
            .map(|_| vec![race(2), race(5), race(9), race(11)])
            .collect();
        m.game.time_attack = true;
        m.go_to(frontend::TIME_ATTACK_TRACK);
        assert_eq!(m.layout().list, [320.0, 350.0]);
        let c = scene_26(&m);
        assert_eq!(c.len(), 6);
        assert_eq!(
            c[0],
            Element::CarouselImage {
                track: 2,
                x: 320,
                y: 180,
                sx: 1.0,
                sy: 1.0
            }
        );
        assert!(matches!(c[1], Element::CarouselImage { track: 5, x: 519..=520, .. }));
        assert!(matches!(c[2], Element::CarouselImage { track: 9, sy, .. } if sy.abs() < 1e-6));
        assert!(matches!(&c[4], Element::Text { x: 320, y: 150, centered: true, font: 2, text, .. }
            if text == frontend::track_name(2)));
        assert!(matches!(&c[5], Element::Text { x: 30, y: 462, font: 0, text, .. }
            if text == "Left/Right - Next/Previous"));
        m.campaign.done_races[m.current_cup()][0] = 3;
        assert_eq!(text_26(&m), "Completed, Position 3");
        m.options.language = 5;
        assert_ne!(text_26(&m), "Completed, Position 3");
    }

    #[test]
    fn kind_0_arrows_hold_in_other_generic_list_screens() {
        assert_eq!(Menus::kind_0_arrows(1, 0), [false, false]);
        assert_eq!(Menus::kind_0_arrows(5, 0), [false, true]);
        assert_eq!(Menus::kind_0_arrows(5, 4), [true, false]);
        assert_eq!(Menus::kind_0_arrows(5, 2), [true, true]);
        let arrows = |m: &Menus, d| crate::menus::kind_0_item_arrows(m, 100, 23, d);
        let mut m = Menus::default();
        m.go_to(frontend::LE_MANS_TRACK);
        m.mut_block().selected = 2;
        m.duration_le_mans = 2;
        let [x, y] = m.layout().list.map(|v| v as i32);
        let top = y - 11 + 5;
        assert_eq!(arrows(&m, 0), [Some([x - 66, top]), Some([x + 50, top])]);
        assert_eq!(arrows(&m, 4), [None, None], "rolling: nothing");
        m.mut_block().selected = 1;
        assert_eq!(arrows(&m, 0), [None, None], "Race is not a list");
        for (screen, f) in [(frontend::LE_MANS_TRACK, scene_16 as fn(&Menus, i32) -> Vec<Element>), (frontend::NEXT_RACE, scene_40)] {
            let mut m = Menus::default();
            m.go_to(screen);
            m.mut_block().selected = 0;
            assert_eq!(generic_item_arrows(&m, 100, 23, 0).len(), 1, "Qualify 1 lap: only ►");
            assert!(f(&m, 0).len() + 2 <= PIECES, "screen {screen}: the arrows fit in the pieces");
        }
        let mut m = Menus::default();
        m.go_to(frontend::VIDEO_DETAIL);
        let n = frontend::VIDEO_DETAIL_LABEL[0].choices.len();
        m.options.detail.values[0] = (n - 1) as u8;
        assert!(arrows(&m, 0)[0].is_some() && arrows(&m, 0)[1].is_none(), "last value: only ◄");
        let mut m = Menus::default();
        m.go_to(frontend::VIDEO_OPTIONS);
        m.mut_block().selected = 0;
        m.options.adapters = vec!["a".into(), "b".into()];
        m.options.adapter = 0;
        assert_eq!(m.kind_0_item_values(), Some((2, 0)));
        m.options.adapters.truncate(1);
        assert_eq!(arrows(&m, 0), [None, None], "a single adapter: no arrows");
        let mut m = Menus::default();
        m.go_to(frontend::CONTROLLER_OPTIONS);
        m.options.controls = (0..10).map(|i| format!("c{i}")).collect();
        m.mut_block().selected = 0;
        assert_eq!(m.kind_0_item_values().map(|v| v.0), Some(8));
        m.mut_block().selected = 3;
        m.options.available_ffb = false;
        assert_eq!(m.kind_0_item_values(), None, "without FF the item is of type 1");
        m.options.available_ffb = true;
        m.options.control_list.ffb_on = true;
        assert_eq!(m.kind_0_item_values(), Some((2, 1)));
        let mut m = Menus::default();
        m.go_to(frontend::SELECT_TRACK);
        m.mut_block().selected = 0;
        assert_eq!(m.kind_0_item_values(), None);
        for (line, n) in [(1, 4), (2, 4), (3, 3)] {
            m.mut_block().selected = line;
            assert_eq!(m.kind_0_item_values().map(|v| v.0), Some(n), "line {line}");
        }
    }

    #[test]
    fn screen_10_puts_arrows_and_item_cups_lap_how_original() {
        let mut m = Menus::default();
        m.go_to(frontend::TIME_ATTACK_CHALLENGE);
        let sprites = |c: &[Element]| -> Vec<(&'static str, i32, i32)> {
            c.iter()
                .filter_map(|e| match e {
                    Element::Sprite { name, x, y, .. } => Some((*name, *x, *y)),
                    _ => None,
                })
                .collect()
        };
        assert_eq!(sprites(&scene_10(&m, 100, 23, 0)), [("arr_r.f24", 370, 234)]);
        assert!(scene_10(&m, 100, 23, 3).is_empty());
        m.cup.pro_level[0] = true;
        assert_eq!(sprites(&scene_10(&m, 100, 23, 0)), [("arr_l.f24", 254, 234)]);
        m.campaign.done_stages[3] = true;
        assert_eq!(
            sprites(&scene_10(&m, 100, 23, 0)),
            [
                ("arr_l.f24", 234, 234),
                ("goldcup.f24", 250, 233),
                ("goldcup.f24", 375, 233)
            ]
        );
        m.cup.news_notice = true;
        m.cup.notice_ms = 0;
        assert!(matches!(
            scene_10(&m, 100, 23, 0)[0],
            Element::ColorText { x: 320, y: 160, font: 2, .. }
        ));
    }

    #[test]
    fn icon_40_uses_round_night_flag() {
        assert_eq!(weather_40_icon(0, 3, true), "moonstars.f24");
        assert_eq!(weather_40_icon(0, 3, false), "sun.f24");
        assert_eq!(weather_40_icon(0, 6, false), "moonstars.f24");
        assert_eq!(weather_40_icon(0, 8, true), "sun.f24");
        assert_eq!(weather_40_icon(1, 3, true), "rain.f24");
        assert_eq!(weather_40_icon(2, 3, false), "fog.f24");
        assert_eq!(weather_40_icon(3, 3, false), "storm.f24");
    }

    #[test]
    fn strip_40_goes_up_only_in_qualify_and_cycle_appears_to_20() {
        let mut m = Menus::default();
        m.go_to(frontend::CHAMPIONSHIP_SEASON);
        m.go_to(frontend::NEXT_RACE);
        m.mut_block().selected = 0;
        let c = scene_40(&m, 7);
        assert_eq!(c.len(), 4);
        assert!(matches!(c[3], Element::Mask { y: 453, a: 7, .. }));
        assert!(!c
            .iter()
            .any(|e| matches!(e, Element::Text { y: 442, .. })));
        assert!(matches!(
            scene_40(&m, 20).last(),
            Some(Element::Text { y: 442, .. })
        ));
        m.mut_block().selected = 3;
        let c = scene_40(&m, 0);
        assert!(!c
            .iter()
            .any(|e| matches!(e, Element::Mask { .. } | Element::Text { y: 442, .. })));
    }

    #[test]
    fn icon_16_comes_from_the_june_ws_condition() {
        let mut m = Menus::default();
        m.go_to(frontend::LE_MANS_TRACK);
        m.game.day_hour = 0;
        // The other modes' weather does not count: only the drawn condition (rain with density
        // 0x4b0).
        m.game.weather = 0;
        m.game.june_ws_weather = frontend::JuneWsWeather {
            rain: 1,
            fog: 1,
            lightning: 0,
            fog_distance: 4.0,
            rain_density: 0x4b0,
        };
        let c = scene_16(&m, 0);
        assert!(matches!(
            &c[0],
            Element::Sprite {
                name: "sp1.f24",
                x: 83,
                y: 200,
                ..
            }
        ));
        m.game.june_ws_weather = frontend::JuneWsWeather::default();
        assert!(matches!(&scene_16(&m, 0)[0], Element::Sprite { name: "sun.f24", .. }));
    }

    #[test]
    fn screen_16_shows_le_man_map_and_cycle_only_in_qualify() {
        let mut m = Menus::default();
        m.go_to(frontend::LE_MANS_TRACK);
        let c = scene_16(&m, 0);
        assert!(
            matches!(&c[1], Element::Text { text, x: 320, y: 330, .. } if text == "Le Mans Track")
        );
        assert_eq!(
            c[2],
            Element::TrackImage {
                cx: 516,
                cy: 241,
                sx: 1.0,
                sy: 1.0
            }
        );
        assert_eq!(c.len(), 3, "initial selection 3: no Cycle");
        m.mut_block().selected = 0;
        assert_eq!(strip_16_step(19, 0), 20);
        assert_eq!(strip_16_step(20, 0), 20);
        assert_eq!(strip_16_step(0, 3), 0);
        assert_eq!(strip_16_step(5, 3), 4);
        let c = scene_16(&m, 7);
        assert_eq!(c.len(), 4, "strip halfway: no Cycle");
        assert!(matches!(
            c[3],
            Element::Mask {
                x: 0,
                y: 453,
                l: 640,
                a: 7,
                ..
            }
        ));
        assert!(matches!(
            scene_16(&m, 20).last(),
            Some(Element::Text {
                y: 442,
                align_right: true,
                ..
            })
        ));
    }

    #[test]
    fn screen_32_scene_has_icon_without_lua_and_previous_next_only_in_line_0() {
        let mut m = Menus::default();
        m.game.weather = 0;
        m.open_demo_select_track(&[6, 9]);
        let c = scene_32(&m);
        assert!(matches!(
            c[1],
            Element::Sprite {
                name: "sun.f24",
                x: 83,
                y: 200,
                ..
            }
        ));
        assert!(matches!(
            c[3],
            Element::TrackImage {
                cx: 506,
                cy: 241,
                ..
            }
        ));
        assert!(
            matches!(c.last(), Some(Element::Text { text, x: 30, y: 462, .. }) if text == "Left/Right - Previous/Next")
        );
        m.run_step(frontend::Input::Low);
        assert!(!scene_32(&m)
            .iter()
            .any(|e| matches!(e, Element::Text { y: 462, .. })));
    }

    fn menus_in_18() -> Menus {
        let mut m = Menus::default();
        m.tracks = frontend::AVAILABLE_TRACKS_IN_START.to_vec();
        m.game.track_number = 7;
        m.go_to(frontend::SELECT_TRACK);
        m
    }

    #[test]
    fn scene_has_24_icon_name_image_and_masks() {
        let m = menus_in_18();
        let c = scene(&m);
        assert_eq!(
            c[0],
            Element::Sprite {
                name: "24.f24",
                without_black: true,
                x: 540,
                y: 380
            }
        );
        assert_eq!(
            c[1],
            Element::Sprite {
                name: "sun.f24",
                without_black: false,
                x: 83,
                y: 200
            }
        );
        assert!(
            matches!(&c[2], Element::Text { text, x: 320, y: 330, centered: true, .. } if text == "Le Mans")
        );
        assert_eq!(
            c[3],
            Element::TrackImage {
                cx: 506,
                cy: 241,
                sx: 1.0,
                sy: 1.0
            }
        );
        assert!(matches!(
            c[4],
            Element::Mask {
                x: 83,
                y: 200,
                l: 120,
                a: 120,
                ..
            }
        ));
        assert!(matches!(
            c[5],
            Element::Mask {
                x: 418,
                y: 178,
                l: 178,
                a: 128,
                ..
            }
        ));
        assert!(
            matches!(&c[6], Element::Text { text, x: 30, y: 462, .. } if text == "Left/Right - Previous/Next")
        );
        assert!(
            matches!(&c[7], Element::Text { text, x: 610, align_right: true, .. } if text == "Enter - Select")
        );
    }

    #[test]
    fn footer_changes_with_line_and_pits() {
        let mut m = menus_in_18();
        let texts = |m: &Menus| -> Vec<String> {
            scene(m)
                .into_iter()
                .filter_map(|e| match e {
                    Element::Text { text, y: 462, .. } => Some(text),
                    _ => None,
                })
                .collect()
        };
        m.mut_block().selected = 1;
        assert_eq!(texts(&m), vec!["Left/Right - Select"]);
        m.mut_block().selected = 3;
        assert_eq!(texts(&m), vec!["Left/Right - Select"]);
        m.run_step(lm24_engine::frontend::Input::Right); // pits → Amateur
        assert_eq!(texts(&m), vec!["Left/Right - Select", "Enter - Car Setup"]);
        m.mut_block().selected = 4;
        assert_eq!(texts(&m), vec!["Enter - Select"]);
    }
}
