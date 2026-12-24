//! Screen 11 — *Select Car* + *Car Setup* (drawing `FUN_1003b7a0`; the keys belong to the engine,
//! `Menus::select_car_screen`). It is not a menu list: it has its own drawing, in original pixels
//! (640×480).
//!
//! - Page 0 (*Select Car*): the car video (`..\data\avi\%d.avi`, 160×120) at (420, 180), the
//!   arrows, the team, the model, the class and the performance bars.
//! - Page 1 (*Car Setup*): the setup lines, sliding in.
//! - Page 2 (*New Car Available*, `FUN_10035e40`): the new car, with the blinking lights.

use bevy::asset::RenderAssetUsages;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use lm24_data::f24::{ChannelOrder, F24Image};
use lm24_data::frontend_flows::{sprite_per_id, ResourceKind};
use lm24_data::car_table::{FrontendCar, CarTable};
use lm24_data::video_avi::{search_ffmpeg, Ffmpeg, VideoFlow};
use lm24_engine::frontend::{self, Menus, Transmission, Speedometer};
use std::collections::HashMap;
use std::f32::consts::PI;

use crate::menus::{menus_area, Backgrounds, AppMenus, MenuRoot};
use crate::lmf_text::{self, MenuFonts, Line};
use crate::Game;

/// The corner of the car video.
pub const VIDEO_CORNER: [i32; 2] = [420, 180];
/// The size of the `%d.avi` (`1.avi` = 160×120).
pub const VIDEO_SIZE: [i32; 2] = [160, 120];
/// The colour of the team and model, and of the frame of the chosen line.
pub const YELLOW: [u8; 3] = [0xff, 0xff, 0x00];
/// The colour of the empty squares of the bars.
pub const GRAY: [u8; 3] = [0x55, 0x55, 0x55];
/// The strength of the dimmed drawing (tables `0x10084f00`/`0x10084f10`/`FUN_100126c0`: `0x78`).
pub const FORCE_OFF: f32 = 0x78 as f32 / 256.0;
/// The maximum height of the 2nd footer strip (`DAT_101e2c78`).
pub const MAXIMUM_STRIP: i32 = 20;
/// The corner of the video frame on page 2 of screen 4: `FUN_1002b9d0(0, 0xeb, 0xbe)`.
pub const NEW_VIDEO_CAR_CORNER: [i32; 2] = [235, 190];
/// The y of the 6 lights of page 2 of screen 4 (`0xe6`).
pub const LIGHTS_Y: i32 = 230;
/// The initial alpha of the lights (`DAT_10095968`).
pub const LIGHTS_ALPHA: [u8; 3] = [0xff, 0x9b, 0x37];

/// The drawing elements of the 6 lights (see [`new_car_lights`]).
pub fn lights_elements(steps: u32) -> Vec<Element> {
    new_car_lights(steps)
        .into_iter()
        .enumerate()
        .map(|(i, (x, y, alpha))| Element::SpriteAlpha {
            // `DAT_1024ff40 + 0x3c0` (id 80, yellow arrow →) on the left, `+0x3cc` (81, ←) on the
            // right.
            id: if i < 3 { 80 } else { 81 },
            alpha,
            x,
            y,
        })
        .collect()
}

/// The 6 lights of page 2 of screen 4: (x, y, alpha) — 3 on the left at 185/160/135 and 3 on the
/// right at 420/445/470.
pub fn new_car_lights(steps: u32) -> [(i32, i32, u8); 6] {
    let mut a = LIGHTS_ALPHA;
    for _ in 0..steps % 3 {
        a = [a[1], a[2], a[0]];
    }
    let mut r = [(0, 0, 0); 6];
    for i in 0..3 {
        r[i] = (185 - 25 * i as i32, LIGHTS_Y, a[i]);
        r[3 + i] = (420 + 25 * i as i32, LIGHTS_Y, a[i]);
    }
    r
}
/// How many pieces the screen may have at once (the largest is page 0: ~45).
const PIECES: usize = 64;

/// The class of the car by its number (`FUN_1003b7a0`): the English text and the colour.
pub fn car_class(number: u32) -> (&'static str, [u8; 3]) {
    if number < 31 {
        ("GT1", [0xea, 0x12, 0x12])
    } else if number < 61 {
        ("GT2", [0x12, 0x12, 0xea])
    } else {
        ("Prototype", [0x12, 0xd0, 0x12])
    }
}

/// What is drawn, in original pixels. The order of the list is the drawing order.
#[derive(Debug, Clone, PartialEq)]
pub enum Element {
    /// A text of font `font`; `x` is the left corner or, with `align_right`, the right one.
    Text {
        text: String,
        font: u8,
        color: [u8; 3],
        force: f32,
        x: i32,
        y: i32,
        align_right: bool,
    },
    /// A sprite of the `.pck` by id; `off` = only the non-black pixels, at [`FORCE_OFF`].
    Sprite {
        id: u16,
        off: bool,
        x: i32,
        y: i32,
    },
    /// A sprite of the `.pck` by id, without the black pixels, blended with the strength `alpha /
    /// 256`.
    SpriteAlpha { id: u16, alpha: u8, x: i32, y: i32 },
    /// A filled rectangle.
    Rectangle {
        color: [u8; 3],
        force: f32,
        x: i32,
        y: i32,
        l: i32,
        a: i32,
    },
    /// A 1 pixel frame.
    Border {
        color: [u8; 3],
        x: i32,
        y: i32,
        l: i32,
        a: i32,
    },
    /// The car video.
    Video { x: i32, y: i32 },
}

/// The state of the screen animations (what the original keeps in globals).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Animation {
    /// The slide angle (`_DAT_101e2c84`).
    pub angle: f32,
    /// The reveal (`DAT_10095a7c`), from 1 to 0; `None` = stopped (`DAT_101e029c = 0`).
    pub reveal: Option<f32>,
    /// The height of the 2nd footer strip (`DAT_101e2c78`).
    pub strip: i32,
}

impl Animation {
    /// The 1st frame of the screen (`FUN_1003b7a0`, sub-state 0): everything at zero and the reveal
    /// starting.
    pub fn to_enter() -> Self {
        Animation {
            angle: 0.0,
            reveal: Some(1.0),
            strip: 0,
        }
    }

    /// Restarts the reveal (changing car; back from *Car Setup*).
    pub fn reveal(&mut self) {
        self.reveal = Some(1.0);
    }

    /// A frame of `dt` seconds on page `page`. Returns the *Car Setup* offset of this frame (the
    /// slide).
    pub fn run_step(&mut self, page: i32, dt: f32) -> i32 {
        let deviation;
        if page == 0 {
            if self.angle >= 1.560_796_4 {
                self.angle = PI / 2.0;
                deviation = 320;
            } else {
                deviation = (self.angle.sin() * 320.0) as i32;
                self.angle += PI / 2.0 * dt;
            }
            if let Some(t) = self.reveal {
                let t = t - 3.0 * dt;
                self.reveal = if t <= 0.0 { None } else { Some(t) };
            }
            self.strip = (self.strip - 1).max(0);
        } else {
            if self.angle <= 0.1 {
                self.angle = 0.0;
                deviation = 0;
            } else {
                deviation = (self.angle.sin() * 320.0) as i32;
                self.angle -= PI * dt;
            }
            self.strip = (self.strip + 1).min(MAXIMUM_STRIP);
        }
        deviation
    }
}

/// The screen texts in a language (the `frontend.dll` tables; the English text is the key).
fn t(english: &str, language: u8) -> String {
    crate::translations::translate(english, language)
}

/// The drawing of screen 11 in this frame (without the background, the title and the footer strip,
/// which belong to the menus).
pub fn scene(
    menus: &Menus,
    car: Option<&FrontendCar>,
    anim: &Animation,
    deviation: i32,
    width: &dyn Fn(&str, u8) -> i32,
    font_2_height: i32,
) -> Vec<Element> {
    let language = menus.options.language;
    let number = menus.shown_car();
    let white = [0xff, 0xff, 0xff];
    let text = |text: String, x: i32, y: i32| Element::Text {
        text,
        font: lmf_text::LARGE_FONT,
        color: white,
        force: 1.0,
        x,
        y,
        align_right: false,
    };
    let mut v = Vec::new();
    let new = menus.page() == 2;
    // Page 2 (`FUN_10035e40`): the team is not drawn; the model is centred at (320, 320).
    if let (Some(c), false) = (car, new) {
        for (s, y) in [(&c.team, 120), (&c.model, 135)] {
            v.push(Element::Text {
                text: s.clone(),
                font: lmf_text::BIG_FONT,
                color: YELLOW,
                force: 1.0,
                x: 620,
                y,
                align_right: true,
            });
        }
    }
    let corner = if new {
        NEW_VIDEO_CAR_CORNER
    } else {
        VIDEO_CORNER
    };
    v.push(Element::Video {
        x: corner[0],
        y: corner[1],
    });
    let no_14 = matches!(menus.screen, frontend::VIEW_CAR | frontend::CAR_SETUP_17);
    if menus.page() == 0 {
        // The «New Car Available» notice of page 0, centred at (320, 145), yellow and blinking.
        if menus.new_visible_car_notice() {
            let s = t("New Car Available", language);
            let w = width(&s, lmf_text::LARGE_FONT);
            v.push(Element::Text {
                text: s,
                font: lmf_text::LARGE_FONT,
                color: YELLOW,
                force: 1.0,
                x: 320 - w / 2,
                y: 145,
                align_right: false,
            });
        }
        v.push(text(t("Class", language), 80, 178));
        let last = menus.car_position + 1 >= menus.select_cars.len();
        // Screen 14 (`DrawViewCar`) shows a single car: no arrows.
        if !no_14 {
            v.push(Element::Sprite {
                id: 6,
                off: last,
                x: 583,
                y: 240,
            });
            v.push(Element::Sprite {
                id: 5,
                off: menus.car_position == 0,
                x: 402,
                y: 240,
            });
        }
        let (class, color) = car_class(number);
        let class = t(class, language);
        v.push(text(class.clone(), 240, 178));
        let values = car
            .map(|c| [c.speed, c.acceleration, c.braking, c.stability])
            .unwrap_or([0; 4]);
        for (i, (label, value)) in ["Speed", "Acceleration", "Brake", "Handling"]
            .iter()
            .zip(values)
            .enumerate()
        {
            let i = i as i32;
            v.push(text(t(label, language), 80, 203 + 25 * i));
            for q in 0..5 {
                let c = if q < value as i32 { color } else { GRAY };
                v.push(Element::Rectangle {
                    color: c,
                    force: 1.0,
                    x: 240 + 10 * q,
                    y: 210 + 25 * i,
                    l: 10,
                    a: 10,
                });
            }
        }
        if let Some(tr) = anim.reveal {
            // `FUN_10012b50`: the black covers the end of the class; the white line is on the edge.
            let w = width(&class, lmf_text::LARGE_FONT);
            let covered = (w as f32 * tr) as i32;
            let x = 240 + 5 + w - covered;
            let h = font_2_height;
            v.push(Element::Rectangle {
                color: [0; 3],
                force: 1.0,
                x,
                y: 178,
                l: covered,
                a: h,
            });
            v.push(Element::Rectangle {
                color: white,
                force: 1.0,
                x,
                y: 178,
                l: 1,
                a: h * 3 / 4,
            });
            for i in 0..4 {
                let x = 240 + (70.0 * (1.0 - tr)) as i32;
                v.push(Element::Rectangle {
                    color: [0; 3],
                    force: 1.0,
                    x,
                    y: 210 + 25 * i,
                    l: (70.0 * tr) as i32,
                    a: 13,
                });
            }
        }
    } else if menus.page() == 2 {
        // Page 2 of screen 4 (`FUN_10035e40`): the title «New Car Available», the video, the model
        // and the 6 lights.
        if let Some(c) = car {
            let w = width(&c.model, lmf_text::LARGE_FONT);
            v.push(text(c.model.clone(), 320 - w / 2, 320));
        }
    } else {
        let a = &menus.game.adjustments;
        let on_off = |b: bool| t(if b { "On" } else { "Off" }, language);
        // (icon, icon y, label + y, value + y)
        let lines: [(u16, i32, Option<(String, i32)>, (String, i32)); 4] = [
            match a.box_ {
                Transmission::Automatic => {
                    (29, 160, None, (t("Automatic Transmission", language), 175))
                }
                Transmission::Manual => (30, 160, None, (t("Manual Transmission", language), 175)),
            },
            (
                if a.traction_control { 27 } else { 38 },
                215,
                Some((t("Traction Control", language), 225)),
                (on_off(a.traction_control), 245),
            ),
            (
                if a.brake_assist { 39 } else { 28 },
                270,
                Some((t("Brake Assist", language), 280)),
                (on_off(a.brake_assist), 300),
            ),
            match a.speedometer {
                Speedometer::Kmh => (34, 325, None, (t("Speedo - Km/h", language), 340)),
                Speedometer::Mph => (33, 325, None, (t("Speedo - Mph", language), 340)),
            },
        ];
        for (i, (icon, yi, label, (value, yv))) in lines.into_iter().enumerate() {
            let lit = i == menus.car_setup_line;
            let force = if lit { 1.0 } else { FORCE_OFF };
            let x = 30 - deviation;
            if let Some((r, yr)) = label {
                v.push(Element::Text {
                    text: r,
                    font: lmf_text::LARGE_FONT,
                    color: white,
                    force,
                    x,
                    y: yr,
                    align_right: false,
                });
            }
            v.push(Element::Sprite {
                id: icon,
                off: !lit,
                x: 280 - deviation,
                y: yi,
            });
            v.push(Element::Text {
                text: value,
                font: lmf_text::LARGE_FONT,
                color: white,
                force,
                x,
                y: yv,
                align_right: false,
            });
            if lit {
                v.push(Element::Border {
                    color: YELLOW,
                    x: 280 - deviation,
                    y: yi,
                    l: 49,
                    a: 49,
                });
            }
        }
    }
    // The footer: the 2nd strip and the texts (the lower strip is that of the menus).
    if anim.strip > 0 {
        v.push(Element::Rectangle {
            color: [0; 3],
            force: crate::menus::footer_strip_alpha(),
            x: 0,
            y: 460 - anim.strip,
            l: 640,
            a: anim.strip,
        });
    }
    // With the pad in use (improvement), the key gives way to the glyph of the button.
    let glyphs = menus.options.glyph_family();
    let footer = |text: String, x: i32, y: i32, align_right: bool| Element::Text {
        text: crate::glyphs::footer_if(text, glyphs),
        font: lmf_text::BIG_FONT,
        color: white,
        force: 1.0,
        x,
        y,
        align_right,
    };
    let lr = format!("{}/{} - ", t("Left", language), t("Right", language));
    // Screen 14: *Enter - Test Car* on both pages, without *Change Car* (`DrawViewCar`).
    let enter = if no_14 {
        format!("{} - {}", t("Enter", language), t("Test Car", language))
    } else {
        format!("{} - {}", t("Enter", language), t("Next", language))
    };
    if no_14 && menus.page() == 0 {
        v.push(footer(enter.clone(), 610, 462, true));
    } else if menus.page() == 0 {
        v.push(footer(
            format!("{lr}{}", t("Change Car", language)),
            30,
            462,
            false,
        ));
        v.push(footer(t("Enter - Select", language), 610, 462, true));
    } else if menus.page() != 2 {
        v.push(footer(t("Up/Down - Cycle", language), 30, 462, false));
        if anim.strip == MAXIMUM_STRIP {
            v.push(footer(
                format!("{lr}{}", t("Select", language)),
                610,
                442,
                true,
            ));
        }
        v.push(footer(enter, 610, 462, true));
    }
    v
}

/// The drawing of screen 27 (*Car Setup*, `FUN_1004c390` → `FUN_1004aab0` with 8 lines /
/// `FUN_1004b8a0`).
pub fn scene_27(menus: &Menus, deviation: i32) -> Vec<Element> {
    let language = menus.options.language;
    let a = &menus.game.adjustments;
    let n = menus.car_setup_27_lines();
    let line = menus.car_setup_line.min(n - 1);
    let white = [0xff, 0xff, 0xff];
    let d = deviation;
    let mut v = Vec::new();
    let txt =
        |v: &mut Vec<Element>, text: String, x: i32, y: i32, lit: bool, align_right: bool| {
            v.push(Element::Text {
                text,
                font: lmf_text::LARGE_FONT,
                color: white,
                force: if lit { 1.0 } else { FORCE_OFF },
                x,
                y,
                align_right,
            })
        };
    let icon = |v: &mut Vec<Element>, id: u16, x: i32, y: i32, lit: bool| {
        v.push(Element::Sprite {
            id,
            off: !lit,
            x,
            y,
        });
        if lit {
            v.push(Element::Border {
                color: YELLOW,
                x,
                y,
                l: 49,
                a: 49,
            });
        }
    };
    let on_off = |b: bool| t(if b { "On" } else { "Off" }, language);
    let box_ = match a.box_ {
        Transmission::Automatic => (29, t("Automatic Transmission", language)),
        Transmission::Manual => (30, t("Manual Transmission", language)),
    };
    let velo = match a.speedometer {
        Speedometer::Kmh => (34, t("Speedo - Km/h", language)),
        Speedometer::Mph => (33, t("Speedo - Mph", language)),
    };
    let (tc, ba) = (a.traction_control, a.brake_assist);
    let (read, il, rd, go) = (25 - d, 260 - d, 615 + d, 330 + d);
    let l = |i: usize| line == i;
    if n == 8 {
        txt(&mut v, t(a.tires.label(), language), read, 170, l(0), false);
        icon(&mut v, 36, il, 155, l(0));
        txt(&mut v, t("Race", language), read, 220, l(1), false);
        let pct = (a.fuel * 100.0) as i32;
        txt(
            &mut v,
            format!("{} {pct}%", t("Fuel Level", language)),
            read,
            240,
            l(1),
            false,
        );
        icon(&mut v, 35, il, 210, l(1));
        txt(&mut v, t("Downforce", language), read, 275, l(2), false);
        txt(
            &mut v,
            t(a.downforce.label(), language),
            read,
            295,
            l(2),
            false,
        );
        icon(&mut v, 32, il, 265, l(2));
        txt(&mut v, t(a.direction.label(), language), read, 335, l(3), false);
        icon(&mut v, 37, il, 320, l(3));
        let (rx, ix) = if l(4) { (615, 330) } else { (rd, go) };
        txt(&mut v, box_.1, rx, 170, l(4), true);
        icon(&mut v, box_.0, ix, 155, l(4));
        txt(&mut v, t("Traction Control", language), rd, 220, l(5), true);
        txt(&mut v, on_off(tc), rd, 240, l(5), true);
        icon(&mut v, if tc { 27 } else { 38 }, go, 210, l(5));
        txt(&mut v, t("Brake Assist", language), rd, 275, l(6), true);
        txt(&mut v, on_off(ba), rd, 295, l(6), true);
        icon(&mut v, if ba { 39 } else { 28 }, go, 265, l(6));
        txt(&mut v, velo.1, rd, 335, l(7), true);
        icon(&mut v, velo.0, go, 320, l(7));
    } else {
        txt(&mut v, box_.1, read, 215, l(0), false);
        icon(&mut v, box_.0, il, 200, l(0));
        txt(&mut v, velo.1, read, 285, l(1), false);
        icon(&mut v, velo.0, il, 270, l(1));
        txt(&mut v, t("Traction Control", language), rd, 210, l(2), true);
        txt(&mut v, on_off(tc), rd, 230, l(2), true);
        icon(&mut v, if tc { 27 } else { 38 }, go, 200, l(2));
        txt(&mut v, t("Brake Assist", language), rd, 280, l(3), true);
        txt(&mut v, on_off(ba), rd, 300, l(3), true);
        icon(&mut v, if ba { 39 } else { 28 }, go, 270, l(3));
    }
    v.push(Element::Rectangle {
        color: [0; 3],
        force: crate::menus::footer_strip_alpha(),
        x: 0,
        y: 440,
        l: 640,
        a: 20,
    });
    // With the pad in use (improvement), the key gives way to the glyph of the button.
    let glyphs = menus.options.glyph_family();
    let footer = |text: String, x: i32, y: i32, align_right: bool| Element::Text {
        text: crate::glyphs::footer_if(text, glyphs),
        font: lmf_text::BIG_FONT,
        color: white,
        force: 1.0,
        x,
        y,
        align_right,
    };
    v.push(footer(t("Up/Down - Cycle", language), 30, 462, false));
    v.push(footer(
        format!(
            "{}/{} - {}",
            t("Left", language),
            t("Right", language),
            t("Adjust", language)
        ),
        610,
        442,
        true,
    ));
    v.push(footer(
        format!("{} - {}", t("Enter", language), t("Done", language)),
        610,
        462,
        true,
    ));
    v
}


/// A piece of screen 11 (the `i`-th of the scene).
#[derive(Component, Debug, Clone, Copy)]
pub struct SelectCarPiece(pub usize);

/// The video of the car shown.
pub struct CarVideo {
    car: u32,
    flow: Option<VideoFlow>,
    image: Handle<Image>,
    accumulated: f32,
}

/// What the system keeps between frames.
#[derive(Default)]
pub struct SelectCarState {
    table: Option<Option<CarTable>>,
    ffmpeg: Option<Option<Ffmpeg>>,
    video: Option<CarVideo>,
    anim: Option<Animation>,
    /// (page, car) of the previous frame: for the reveal and the log.
    seen: Option<(i32, u32, usize)>,
    texts: HashMap<(String, u8, [u8; 3]), (Handle<Image>, Vec2)>,
    sprites: HashMap<(u16, bool), Option<(Handle<Image>, Vec2)>>,
    stopped: bool,
}

/// Opens `Data\avi\<car>.avi` (read only; `IV50` goes through FFmpeg).
fn open_video(
    root: &std::path::Path,
    car: u32,
    ffmpeg: Option<&Ffmpeg>,
    images: &mut Assets<Image>,
) -> CarVideo {
    let path = root.join("Data").join("avi").join(format!("{car}.avi"));
    let flow = match VideoFlow::open(&path, ffmpeg) {
        Ok(f) => {
            println!(
                "R24 select car: video {} ({}x{})",
                path.display(),
                f.width(),
                f.height()
            );
            Some(f)
        }
        Err(e) => {
            println!("select car: no video ({}: {e})", path.display());
            None
        }
    };
    let (l, a) = flow
        .as_ref()
        .map(|f| (f.width(), f.height()))
        .unwrap_or((VIDEO_SIZE[0] as u32, VIDEO_SIZE[1] as u32));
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
    CarVideo {
        car,
        flow,
        image,
        accumulated: f32::INFINITY,
    }
}

/// Advances the video at its own rate and loops at the end.
fn advance_video(v: &mut CarVideo, dt: f32, images: &mut Assets<Image>) {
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

/// A sprite of the `.pck` by id: full (all the pixels, `FUN_1000e6f0`/`FUN_1000f340`) or dimmed.
fn sprite_image(
    backgrounds: &Backgrounds,
    id: u16,
    off: bool,
    images: &mut Assets<Image>,
) -> Option<(Handle<Image>, Vec2)> {
    let name = sprite_per_id(id, ResourceKind::F24)?.name;
    let package = backgrounds.package()?;
    let img = F24Image::parse(package.data_of(package.entry(name)?)).ok()?;
    let (l, a) = (img.width(), img.height());
    let mut rgba = img.to_rgba8(ChannelOrder::Rgb);
    for px in rgba.chunks_exact_mut(4) {
        let black = px[0] < 8 && px[1] < 4 && px[2] < 8;
        px[3] = if off && black { 0 } else { 255 };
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
    Some((h, Vec2::new(l as f32, a as f32)))
}

fn color(c: [u8; 3], force: f32) -> Color {
    Color::srgba_u8(c[0], c[1], c[2], 255).with_alpha(force)
}

/// The drawing of screen 11 in Bevy: places the pieces of [`scene`] and plays the car video.
#[allow(clippy::too_many_arguments)]
pub fn draw_select_car(
    mut commands: Commands,
    frontend: Res<AppMenus>,
    game: Res<Game>,
    time: Res<Time>,
    backgrounds: Option<Res<Backgrounds>>,
    fonts: Option<Res<MenuFonts>>,
    window: Query<&Window, With<bevy::window::PrimaryWindow>>,
    root_dir: Query<Entity, With<MenuRoot>>,
    mut images: ResMut<Assets<Image>>,
    mut pieces: Pieces,
    mut state: Local<SelectCarState>,
) {
    let menus = &frontend.0.menus;
    let no_27 = menus.screen == frontend::CAR_SETUP_ADJUSTMENT && menus.box_.is_none();
    let no_11 = (matches!(
        menus.screen,
        frontend::SELECT_CAR
            | frontend::CAR_SETUP
            | frontend::VIEW_CAR
            | frontend::CAR_SETUP_17
            | frontend::CAR_SETUP_7
    ) || no_27)
        && menus.box_.is_none();
    if pieces.is_empty() {
        // The pieces are created on top of everything the root already has (once per root).
        if let Some(r) = root_dir.iter().next() {
            for i in 0..PIECES {
                let e = commands
                    .spawn((
                        Node {
                            position_type: PositionType::Absolute,
                            ..default()
                        },
                        ImageNode::default(),
                        BackgroundColor(Color::NONE),
                        BorderColor::all(Color::NONE),
                        Visibility::Hidden,
                        SelectCarPiece(i),
                    ))
                    .id();
                commands.entity(r).add_children(&[e]);
            }
        }
        return;
    }
    if !no_11 {
        if state.anim.take().is_some() {
            println!("select car: left screen 11");
            state.video = None;
            state.seen = None;
        }
        for (_, _, mut vis, ..) in pieces.iter_mut() {
            if *vis != Visibility::Hidden {
                *vis = Visibility::Hidden;
            }
        }
        return;
    }
    if no_27 {
        // `FUN_1004c390`, sub-state 0: the angle starts at π/2 and goes down π per second.
        let inside = state.seen.map(|v| v.0) == Some(27);
        let mut anim = state.anim.filter(|_| inside).unwrap_or(Animation {
            angle: PI / 2.0,
            reveal: None,
            strip: 0,
        });
        let l = menus.car_setup_line;
        if state.seen.map(|v| (v.0, v.2)) != Some((27, l)) {
            println!(
                "car setup 27: line {l} of {} — {:?}",
                menus.car_setup_27_lines(),
                menus.game.adjustments
            );
        }
        state.seen = Some((27, 0, l));
        state.video = None;
        let deviation = anim.run_step(1, time.delta_secs());
        state.anim = Some(anim);
        let scene = scene_27(menus, deviation);
        let Some(fonts) = fonts else { return };
        let Some(j) = window.iter().next() else {
            return;
        };
        let factor = menus_area(j)[1] / 480.0;
        put_pieces(
            &scene,
            &fonts,
            backgrounds.as_deref(),
            factor,
            &mut images,
            &mut pieces,
            &mut state,
        );
        return;
    }
    if state.seen.map(|v| v.0) == Some(27) {
        state.anim = None;
        state.seen = None;
    }
    let root = game.runtime.root.clone();
    let table = state
        .table
        .get_or_insert_with(|| {
            let dll = root.join("Bin").join("frontend.dll");
            match CarTable::open(&dll) {
                Ok(t) => {
                    println!(
                        "select car: car table of frontend.dll — {} cars",
                        t.cars.len()
                    );
                    Some(t)
                }
                Err(e) => {
                    println!(
                        "select car: no car table ({}: {e}) — no names nor bars",
                        dll.display()
                    );
                    None
                }
            }
        })
        .clone();
    let car = menus.shown_car();
    let page = menus.page();
    // The reveal restarts on entry, when changing car and when going back to page 0.
    let mut anim = state.anim.unwrap_or_else(Animation::to_enter);
    match state.seen {
        None => {
            println!(
                "select car: entered — {} cars {:?}, showing {car} (position {})",
                menus.select_cars.len(),
                menus.select_cars,
                menus.car_position
            );
        }
        Some((p, c, l)) => {
            if c != car || (p >= 1 && page == 0) {
                anim.reveal();
            }
            if c != car {
                let info = table.as_ref().and_then(|t| t.car(car));
                println!(
                    "select car: car {car} (position {}) — {:?} / {:?}, class {}, bars {:?}",
                    menus.car_position,
                    info.map(|c| &c.team),
                    info.map(|c| &c.model),
                    car_class(car).0,
                    info.map(|c| [c.speed, c.acceleration, c.braking, c.stability])
                );
            }
            if p != page {
                println!("select car: page {page}");
                state.stopped = false;
            }
            if page == 1 && l != menus.car_setup_line {
                println!(
                    "select car: car setup line {} — {:?}",
                    menus.car_setup_line, menus.game.adjustments
                );
            }
        }
    }
    state.seen = Some((page, car, menus.car_setup_line));
    let dt = time.delta_secs();
    // Page 2 (*New Car Available*) does not have the slide of *Car Setup*: it animates like page 0.
    let deviation = anim.run_step(if page == 2 { 0 } else { page }, dt);
    if page == 1 && deviation == 0 && !state.stopped {
        println!(
            "select car: car setup settled (offset 0, strip {})",
            anim.strip
        );
        state.stopped = true;
    }
    state.anim = Some(anim);
    // The video of the car shown.
    if state.video.as_ref().map(|v| v.car) != Some(car) {
        let ff = state.ffmpeg.get_or_insert_with(search_ffmpeg).clone();
        state.video = Some(open_video(&root, car, ff.as_ref(), &mut images));
    }
    if let Some(v) = state.video.as_mut() {
        advance_video(v, dt, &mut images);
    }

    let Some(fonts) = fonts else { return };
    let height_2 = fonts
        .font(lmf_text::LARGE_FONT)
        .map(|f| f.height)
        .unwrap_or(23);
    let width = |s: &str, f: u8| fonts.font(f).map(|f| f.width(s)).unwrap_or(0);
    let info = table.as_ref().and_then(|t| t.car(car));
    // Screen 7 has its own drawing ([`crate::car_setup_7`]) with the same pieces.
    let mut scene = if menus.screen == frontend::CAR_SETUP_7 {
        crate::car_setup_7::scene_7(menus, info, &anim, deviation, &width, height_2)
    } else {
        scene(menus, info, &anim, deviation, &width, height_2)
    };
    if menus.screen != frontend::CAR_SETUP_7 && menus.page() == 2 {
        // Every 0.1 s the alpha rotates (`_DAT_101e2c10 > 0.1`).
        scene.extend(lights_elements((time.elapsed_secs() / 0.1) as u32));
    }
    let Some(j) = window.iter().next() else {
        return;
    };
    let factor = menus_area(j)[1] / 480.0;
    put_pieces(
        &scene,
        &fonts,
        backgrounds.as_deref(),
        factor,
        &mut images,
        &mut pieces,
        &mut state,
    );
}

type Pieces<'w, 's> = Query<
    'w,
    's,
    (
        &'static SelectCarPiece,
        &'static mut Node,
        &'static mut Visibility,
        &'static mut ImageNode,
        &'static mut BackgroundColor,
        &'static mut BorderColor,
    ),
>;

/// Sets up the pieces with the `scene` (shared by screens 11 and 27).
fn put_pieces(
    scene: &[Element],
    fonts: &MenuFonts,
    backgrounds: Option<&Backgrounds>,
    factor: f32,
    images: &mut Assets<Image>,
    pieces: &mut Pieces,
    state: &mut SelectCarState,
) {
    let edge = Val::Px(factor.max(1.0));
    for (piece, mut node, mut vis, mut img, mut background, mut border) in pieces.iter_mut() {
        let Some(el) = scene.get(piece.0) else {
            if *vis != Visibility::Hidden {
                *vis = Visibility::Hidden;
            }
            continue;
        };
        // (x, y, w, h) in original pixels, the image and its colour, the background and the frame.
        let (x, y, l, a, image, ink, full, aro) = match el {
            Element::Text {
                text,
                font,
                color: c,
                force,
                x,
                y,
                align_right,
            } => {
                let key = (text.clone(), *font, *c);
                if !state.texts.contains_key(&key) {
                    let Some(f) = fonts.font(*font) else {
                        continue;
                    };
                    let tone = c.map(|v| v as f32 / 255.0);
                    let b = lmf_text::draw_block(
                        f,
                        &[Line::full(text.clone())],
                        tone,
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
                let (h, t) = state.texts[&key].clone();
                let x = if *align_right {
                    *x as f32 - t.x
                } else {
                    *x as f32
                };
                (
                    x,
                    *y as f32,
                    t.x,
                    t.y,
                    Some(h),
                    Color::WHITE.with_alpha(*force),
                    Color::NONE,
                    None,
                )
            }
            Element::Sprite { id, off, x, y } => {
                let Some(backgrounds) = backgrounds else { continue };
                let s = state
                    .sprites
                    .entry((*id, *off))
                    .or_insert_with(|| sprite_image(backgrounds, *id, *off, images))
                    .clone();
                let Some((h, t)) = s else { continue };
                let force = if *off { FORCE_OFF } else { 1.0 };
                (
                    *x as f32,
                    *y as f32,
                    t.x,
                    t.y,
                    Some(h),
                    Color::WHITE.with_alpha(force),
                    Color::NONE,
                    None,
                )
            }
            Element::SpriteAlpha { id, alpha, x, y } => {
                let Some(backgrounds) = backgrounds else { continue };
                let s = state
                    .sprites
                    .entry((*id, true))
                    .or_insert_with(|| sprite_image(backgrounds, *id, true, images))
                    .clone();
                let Some((h, t)) = s else { continue };
                (
                    *x as f32,
                    *y as f32,
                    t.x,
                    t.y,
                    Some(h),
                    Color::WHITE.with_alpha(f32::from(*alpha) / 256.0),
                    Color::NONE,
                    None,
                )
            }
            Element::Rectangle {
                color: c,
                force,
                x,
                y,
                l,
                a,
            } => (
                *x as f32,
                *y as f32,
                *l as f32,
                *a as f32,
                None,
                Color::NONE,
                color(*c, *force),
                None,
            ),
            Element::Border { color: c, x, y, l, a } => (
                *x as f32,
                *y as f32,
                *l as f32,
                *a as f32,
                None,
                Color::NONE,
                Color::NONE,
                Some(color(*c, 1.0)),
            ),
            Element::Video { x, y } => {
                let Some(v) = state.video.as_ref().filter(|v| v.flow.is_some()) else {
                    continue;
                };
                let t = images
                    .get(&v.image)
                    .map(|i| i.size_f32())
                    .unwrap_or(Vec2::ZERO);
                (
                    *x as f32,
                    *y as f32,
                    t.x,
                    t.y,
                    Some(v.image.clone()),
                    Color::WHITE,
                    Color::NONE,
                    None,
                )
            }
        };
        if l <= 0.0 || a <= 0.0 {
            if *vis != Visibility::Hidden {
                *vis = Visibility::Hidden;
            }
            continue;
        }
        let h = image.unwrap_or_default();
        if img.image != h {
            img.image = h;
        }
        if img.color != ink {
            img.color = ink;
        }
        if background.0 != full {
            background.0 = full;
        }
        let aro_color = aro.unwrap_or(Color::NONE);
        if border.top != aro_color {
            *border = BorderColor::all(aro_color);
        }
        let b = if aro.is_some() { edge } else { Val::Px(0.0) };
        if node.border.left != b {
            node.border = UiRect::all(b);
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
        if *vis != Visibility::Inherited {
            *vis = Visibility::Inherited;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn screen_27_draws_two_columns_with_frame_in_chosen_line() {
        let mut m = Menus::default();
        m.campaign.open_le_mans(&mut lm24_engine::attract_24h::CrtRand::default());
        m.go_to(frontend::CAR_SETUP_ADJUSTMENT);
        let c = scene_27(&m, 0);
        assert!(
            matches!(&c[0], Element::Text { text, x: 25, y: 170, force, .. } if text == "Soft Slicks" && *force == 1.0)
        );
        assert!(c.contains(&Element::Border {
            color: YELLOW,
            x: 260,
            y: 155,
            l: 49,
            a: 49
        }));
        assert!(c.iter().any(|e| matches!(e, Element::Text { text, x: 615, y: 220, align_right: true, .. } if text == "Traction Control")));
        assert!(c.iter().any(|e| matches!(e, Element::Text { text, x: 610, y: 462, .. } if text == "Enter - Done")));
        let d = scene_27(&m, 100);
        assert!(
            matches!(&d[0], Element::Text { x: -75, .. }),
            "the left one comes in from the left"
        );
    }

    fn menus_in_11() -> Menus {
        let mut m = Menus::default();
        m.select_cars = vec![2, 12, 45, 69];
        m.go_to(frontend::SELECT_CAR);
        m.select_cars = vec![2, 12, 45, 69];
        m.car_position = 0;
        m
    }

    #[test]
    fn class_and_color_comes_from_car_number() {
        assert_eq!(car_class(30), ("GT1", [0xea, 0x12, 0x12]));
        assert_eq!(car_class(31), ("GT2", [0x12, 0x12, 0xea]));
        assert_eq!(car_class(60).0, "GT2");
        assert_eq!(car_class(61), ("Prototype", [0x12, 0xd0, 0x12]));
    }

    #[test]
    fn page_0_has_video_arrows_and_original_bars() {
        let m = menus_in_11();
        let car = FrontendCar {
            number: 2,
            team: "Team".into(),
            model: "Model".into(),
            speed: 1,
            acceleration: 2,
            stability: 2,
            braking: 1,
        };
        let stop = Animation {
            angle: PI / 2.0,
            reveal: None,
            strip: 0,
        };
        let c = scene(
            &m,
            Some(&car),
            &stop,
            320,
            &|s, _| s.len() as i32 * 10,
            20,
        );
        assert!(c.contains(&Element::Video { x: 420, y: 180 }));
        assert!(c.contains(&Element::Sprite {
            id: 5,
            off: true,
            x: 402,
            y: 240
        }));
        assert!(c.contains(&Element::Sprite {
            id: 6,
            off: false,
            x: 583,
            y: 240
        }));
        assert!(c.iter().any(|e| matches!(e, Element::Text { text, x: 620, y: 120, align_right: true, color: YELLOW, .. } if text == "Team")));
        assert!(c.contains(&Element::Rectangle {
            color: [0xea, 0x12, 0x12],
            force: 1.0,
            x: 240,
            y: 210,
            l: 10,
            a: 10
        }));
        assert!(c.contains(&Element::Rectangle {
            color: GRAY,
            force: 1.0,
            x: 250,
            y: 210,
            l: 10,
            a: 10
        }));
        assert!(c.contains(&Element::Rectangle {
            color: [0xea, 0x12, 0x12],
            force: 1.0,
            x: 250,
            y: 285,
            l: 10,
            a: 10
        }));
        assert!(!c.iter().any(|e| matches!(
            e,
            Element::Rectangle {
                color: [0, 0, 0],
                y: 210,
                ..
            }
        )));
    }

    #[test]
    fn reveal_covers_bars_and_lasts_one_second_third() {
        let m = menus_in_11();
        let mut a = Animation::to_enter();
        let c = scene(&m, None, &a, 320, &|_, _| 30, 20);
        assert!(c.contains(&Element::Rectangle {
            color: [0; 3],
            force: 1.0,
            x: 240,
            y: 285,
            l: 70,
            a: 13
        }));
        for _ in 0..9 {
            a.run_step(0, 1.0 / 30.0);
        }
        assert!(a.reveal.is_some());
        a.run_step(0, 1.0 / 30.0);
        a.run_step(0, 1.0 / 30.0);
        assert!(a.reveal.is_none());
    }

    #[test]
    fn page_2_4_shows_new_car_notice_without_car_setup() {
        let mut m = Menus::default();
        m.cup.new_car = 45;
        m.go_to(frontend::CAR_SETUP);
        assert_eq!(m.page(), 2);
        let anim = Animation::to_enter();
        let c = scene(&m, None, &anim, 0, &|s, _| s.len() as i32, 20);
        assert!(!c.iter().any(|e| matches!(
            e,
            Element::Text { text, .. } if text == "New Car Available"
        )));
        assert!(c.iter().any(|e| matches!(e, Element::Video { .. })));
        assert!(!c.iter().any(|e| matches!(e, Element::Border { .. })));
    }

    #[test]
    fn new_car_notice_is_from_page_0_in_320_145() {
        let mut m = Menus::default();
        m.go_to(frontend::CAR_SETUP);
        assert_eq!(m.page(), 0);
        m.cup.new_car = 45;
        let anim = Animation::to_enter();
        let c = scene(&m, None, &anim, 0, &|s, _| s.len() as i32, 20);
        assert!(c.iter().any(|e| matches!(
            e,
            Element::Text { text, x: 312, y: 145, .. } if text == "New Car Available"
        )));
    }

    #[test]
    fn page_2_4_uses_positions_measures() {
        let mut m = Menus::default();
        m.cup.new_car = 45;
        m.go_to(frontend::CAR_SETUP);
        let anim = Animation::to_enter();
        let c = scene(&m, None, &anim, 0, &|s, _| s.len() as i32, 20);
        assert!(c.contains(&Element::Video { x: 235, y: 190 }));
        assert!(!c
            .iter()
            .any(|e| matches!(e, Element::Text { x: 80, y: 178, .. })));
        assert!(!c
            .iter()
            .any(|e| matches!(e, Element::Text { y: 462, .. })));
    }

    #[test]
    fn lights_draw_if_with_sprites_80_and_81() {
        let e = lights_elements(0);
        assert_eq!(e.len(), 6);
        assert_eq!(
            e[0],
            Element::SpriteAlpha {
                id: 80,
                alpha: 0xff,
                x: 185,
                y: 230
            }
        );
        assert_eq!(
            e[5],
            Element::SpriteAlpha {
                id: 81,
                alpha: 0x37,
                x: 470,
                y: 230
            }
        );
    }

    #[test]
    fn page_2_lights_rotate_alpha() {
        let l = new_car_lights(0);
        assert_eq!(l[0], (185, 230, 0xff));
        assert_eq!(l[2], (135, 230, 0x37));
        assert_eq!(l[3], (420, 230, 0xff));
        assert_eq!(l[5], (470, 230, 0x37));
        let l = new_car_lights(1);
        assert_eq!([l[0].2, l[1].2, l[2].2], [0x9b, 0x37, 0xff]);
        assert_eq!(new_car_lights(3), new_car_lights(0));
    }

    #[test]
    fn car_setup_enters_from_left_in_middle_second_and_strip_grows() {
        let mut m = menus_in_11();
        m.run_step(frontend::Input::Confirm);
        assert_eq!(m.page(), 1);
        let mut a = Animation {
            angle: PI / 2.0,
            reveal: None,
            strip: 0,
        };
        let first = a.run_step(1, 1.0 / 30.0);
        assert_eq!(first, 320);
        let mut n = 1;
        while a.run_step(1, 1.0 / 30.0) != 0 {
            n += 1;
        }
        assert!((14..=16).contains(&n), "{n}");
        assert_eq!(a.strip, MAXIMUM_STRIP.min(n + 1));
        let c = scene(&m, None, &a, 0, &|_, _| 0, 20);
        assert!(c.contains(&Element::Sprite {
            id: 29,
            off: false,
            x: 280,
            y: 160
        }));
        assert!(c.contains(&Element::Border {
            color: YELLOW,
            x: 280,
            y: 160,
            l: 49,
            a: 49
        }));
        assert!(c.contains(&Element::Sprite {
            id: 27, // traction starts on (`+0x20e7c = 1`, `FUN_10019140`)
            off: true,
            x: 280,
            y: 215
        }));
        assert!(c.contains(&Element::Sprite {
            id: 34,
            off: true,
            x: 280,
            y: 325
        }));
    }
}
