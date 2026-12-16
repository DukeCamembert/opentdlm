//! Screen 7: *Select Car* + *Car Setup* of the demo (drawing `FUN_10038e60`; the keys are in
//! [`lm24_engine::car_setup_7`]). It cannot be reached in the original; here it opens with
//! `LM24_MENU_SCREEN=7`.
//!
//! The drawing reuses the one of screen 11 ([`crate::select_car`]): the same pieces ([`Element`]),
//! the same video `%d.avi` and the same [`Animation`].

use lm24_data::car_table::FrontendCar;
use lm24_engine::car_setup_7::DEMO_CARS;
use lm24_engine::car_setup_7::{
    MODEL_7_CORNER, VIDEO_7_CORNER, BARS_7_COLOR, PAGE_1_7_LINES,
    VIDEO_7_FRAME, RIGHT_ARROW_7, LEFT_ARROW_7,
};
use lm24_engine::frontend::{Menus, Transmission};

use crate::select_car::{
    car_class, Animation, Element, YELLOW, GRAY, MAXIMUM_STRIP, FORCE_OFF,
};
use crate::lmf_text;

fn t(english: &str, language: u8) -> String {
    crate::translations::translate(english, language)
}

fn rgb(c: u32) -> [u8; 3] {
    [(c >> 16) as u8, (c >> 8) as u8, c as u8]
}

/// The drawing of screen 7 in this frame (without the `no4` background, the title and the lower
/// footer strip).
pub fn scene_7(
    menus: &Menus,
    car: Option<&FrontendCar>,
    anim: &Animation,
    deviation: i32,
    width: &dyn Fn(&str, u8) -> i32,
    font_2_height: i32,
) -> Vec<Element> {
    let language = menus.options.language;
    let demo = menus.car_setup_7_car();
    let white = [0xff, 0xff, 0xff];
    let text = |text: String, force: f32, x: i32, y: i32| Element::Text {
        text,
        font: lmf_text::LARGE_FONT,
        color: white,
        force,
        x,
        y,
        align_right: false,
    };
    let mut v = Vec::new();
    if let Some(c) = car {
        v.push(Element::Text {
            text: c.model.clone(),
            font: lmf_text::BIG_FONT,
            color: YELLOW,
            force: 1.0,
            x: MODEL_7_CORNER[0],
            y: MODEL_7_CORNER[1],
            align_right: true,
        });
    }
    v.push(Element::Video {
        x: VIDEO_7_CORNER[0],
        y: VIDEO_7_CORNER[1],
    });
    for (x0, y0, x1, y1, color) in VIDEO_7_FRAME {
        v.push(Element::Rectangle {
            color: rgb(color),
            force: 1.0,
            x: x0.min(x1),
            y: y0.min(y1),
            l: (x1 - x0).abs() + 1,
            a: (y1 - y0).abs() + 1,
        });
    }
    if menus.page() == 0 {
        v.push(text(t("Class", language), 1.0, 80, 178));
        let last = menus.car_position + 1 >= DEMO_CARS.len();
        for ((id, x, y), off) in [
            (RIGHT_ARROW_7, last),
            (LEFT_ARROW_7, menus.car_position == 0),
        ] {
            v.push(Element::Sprite { id, off, x, y });
        }
        let class = t(car_class(demo.number).0, language);
        v.push(text(class.clone(), 1.0, 240, 178));
        for (i, (label, value)) in ["Speed", "Acceleration", "Brake", "Handling"]
            .iter()
            .zip(demo.bars)
            .enumerate()
        {
            let i = i as i32;
            v.push(text(t(label, language), 1.0, 80, 203 + 25 * i));
            for q in 0..5 {
                let c = if q < value as i32 {
                    rgb(BARS_7_COLOR)
                } else {
                    GRAY
                };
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
            // `FUN_10012b50` on the class and the black pieces `FUN_10013900(0, 240 + 70·(1 − t),
            // y, 70·t, 13)`.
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
                v.push(Element::Rectangle {
                    color: [0; 3],
                    force: 1.0,
                    x: 240 + (70.0 * (1.0 - tr)) as i32,
                    y: 210 + 25 * i,
                    l: (70.0 * tr) as i32,
                    a: 13,
                });
            }
        }
    } else {
        let a = &menus.game.adjustments;
        let turn_on =
            |b: bool, on: &str, turned_off: &str| t(if b { on } else { turned_off }, language);
        // (icon, text) per line: the ids are `DAT_1024ff40 + 0x15c/0x168/0x1c8/0x144/0x150/0x1d4`.
        let lines: [(u16, String); 3] = [
            match a.box_ {
                Transmission::Automatic => (29, t("Automatic Transmission", language)),
                Transmission::Manual => (30, t("Manual Transmission", language)),
            },
            (
                if a.traction_control { 27 } else { 38 },
                turn_on(
                    a.traction_control,
                    "Traction Control On",
                    "Traction Control Off",
                ),
            ),
            (
                if a.brake_assist { 39 } else { 28 },
                turn_on(
                    a.brake_assist,
                    "Brake Assist On",
                    "Brake Assist Off",
                ),
            ),
        ];
        for (i, ((icon, value), (yi, yt))) in
            lines.into_iter().zip(PAGE_1_7_LINES).enumerate()
        {
            let lit = i == menus.car_setup_line;
            v.push(Element::Sprite {
                id: icon,
                off: !lit,
                x: 280 - deviation,
                y: yi,
            });
            v.push(text(
                value,
                if lit { 1.0 } else { FORCE_OFF },
                30 - deviation,
                yt,
            ));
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
    // The footer: the 2nd strip and the texts (the lower strip is the menus' one).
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
    let footer = |text: String, x: i32, y: i32, align_right: bool| Element::Text {
        text,
        font: lmf_text::BIG_FONT,
        color: white,
        force: 1.0,
        x,
        y,
        align_right,
    };
    let lr = format!("{}/{} - ", t("Left", language), t("Right", language));
    if menus.page() == 0 {
        v.push(footer(
            format!("{lr}{}", t("Change Car", language)),
            30,
            462,
            false,
        ));
        v.push(footer(t("Enter - Select", language), 610, 462, true));
    } else {
        v.push(footer(t("Up/Down - Cycle", language), 30, 462, false));
        if anim.strip == MAXIMUM_STRIP {
            v.push(footer(
                format!("{lr}{}", t("Select", language)),
                610,
                442,
                true,
            ));
        }
        v.push(footer(
            format!("{} - {}", t("Enter", language), t("Next", language)),
            610,
            462,
            true,
        ));
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;
    use lm24_engine::frontend::Input;

    fn width(s: &str, _f: u8) -> i32 {
        s.chars().count() as i32 * 10
    }

    #[test]
    fn screen_7_draws_model_frame_arrows_and_red_bars() {
        let mut m = Menus::new();
        m.open_car_setup_7();
        let car = FrontendCar {
            number: 12,
            team: "Equipa".into(),
            model: "Modelo".into(),
            speed: 5,
            acceleration: 5,
            stability: 5,
            braking: 5,
        };
        let anim = Animation {
            reveal: None,
            ..Animation::to_enter()
        };
        let c = scene_7(&m, Some(&car), &anim, 320, &width, 23);
        assert!(c.contains(&Element::Text {
            text: "Modelo".into(),
            font: lmf_text::BIG_FONT,
            color: YELLOW,
            force: 1.0,
            x: 620,
            y: 120,
            align_right: true,
        }));
        assert!(c.contains(&Element::Video { x: 420, y: 180 }));
        assert!(c.contains(&Element::Rectangle {
            color: [0x44; 3],
            force: 1.0,
            x: 595,
            y: 177,
            l: 1,
            a: 130,
        }));
        assert!(c.contains(&Element::Sprite {
            id: 5,
            off: true,
            x: 420,
            y: 313,
        }));
        assert!(c.contains(&Element::Sprite {
            id: 6,
            off: false,
            x: 580,
            y: 313,
        }));
        let red = c
            .iter()
            .filter(|e| {
                matches!(
                    e,
                    Element::Rectangle {
                        color: [0xea, 0x12, 0x12],
                        l: 10,
                        ..
                    }
                )
            })
            .count();
        assert_eq!(red, 12, "4 bars of 3 full squares");
        assert!(c
            .iter()
            .any(|e| matches!(e, Element::Text { text, x: 30, y: 462, .. }
            if text == "Left/Right - Change Car")));
    }

    #[test]
    fn screen_7_car_setup_has_3_lines_and_left_right_strip() {
        let mut m = Menus::new();
        m.open_car_setup_7();
        m.run_step(Input::Confirm);
        m.run_step(Input::Low);
        let anim = Animation {
            strip: MAXIMUM_STRIP,
            reveal: None,
            angle: 0.0,
        };
        let c = scene_7(&m, None, &anim, 0, &width, 23);
        let icons: Vec<_> = c
            .iter()
            .filter_map(|e| match e {
                Element::Sprite { id, off, y, .. } => Some((*id, *off, *y)),
                _ => None,
            })
            .collect();
        let tc = if m.game.adjustments.traction_control {
            27
        } else {
            38
        };
        assert_eq!(icons.len(), 3);
        assert_eq!(icons[1], (tc, false, 225));
        assert!(c.contains(&Element::Border {
            color: YELLOW,
            x: 280,
            y: 225,
            l: 49,
            a: 49,
        }));
        assert!(c.iter().any(
            |e| matches!(e, Element::Text { text, x: 610, y: 442, .. }
            if text == "Left/Right - Select")
        ));
        assert!(c.iter().any(
            |e| matches!(e, Element::Text { text, x: 610, y: 462, .. }
            if text == "Enter - Next")
        ));
    }
}
