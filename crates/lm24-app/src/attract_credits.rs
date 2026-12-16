//! The HUD of the demo (type 8, *attract*: branch `DAT_006ea98c == 8` of `FUN_00406f00`,
//! `0x4080eb..0x408282`) and the credits that scroll there (`FUN_0041d870`).
//!
//! Every frame: when the end is on (`9fe42c`) the screen fades between frames 250 and 300 of
//! `9fe430` and at 300 `6c9fd0 = 0`; then two opaque black bars of `0x2c` (top and bottom), the two
//! icons and the title, and last the credits. The names come from the installed `lemans.exe`.

use std::path::Path;

use lm24_engine::particles::Random;

use crate::race_hud::{Align, HudController, HudFont, HUD_WHITE, SPRITE_403090, SPRITE_403860};
use crate::model_names::Machine;
use crate::translations::{sections, text_in_address};

/// `0x4a1544` → `0x70b410` (`FUN_00463600` `0x463b4b`).
pub const TEXT_LE_MANS_24_HOURS: &str = "#LE MANS 24 HOURS|24 HEURES DU MANS|DIE 24 STUNDEN VON LE MANS|\
LAS 24 HORAS DE LE MANS|24 ORE DI LE MANS|24 HORAS DE LE MANS";

/// The table of names (`0x4a96a4`, 256 of `0x40`; the loop `0x41eb0e` clears all 256).
pub const TABLE: u32 = 0x4a_96a4;
pub const NAMES: usize = 256;
pub const NAME: u32 = 0x40;
/// The code of `FUN_0041e570` that writes the names, from the 1st `MOV EDX, "MARK"` (`0x41eb31`).
pub const START: u32 = 0x41_eb31;
pub const END: u32 = 0x42_02be;

/// The group titles (`FUN_0041d870` `0x41d87b..`): the index range, the literal and the size
/// copied.
pub const TITLES: [(u32, u32, u32, usize); 11] = [
    (0, 2, 0x49_a55c, 0x11),
    (3, 3, 0x49_a544, 0x15),
    (4, 0x2d, 0x49_a534, 0xe),
    (0x2e, 0x54, 0x49_a524, 0xf),
    (0x55, 0x5b, 0x49_a518, 0xc),
    (0x5c, 0x5e, 0x49_a4fc, 0x1b),
    (0x5f, 0x5f, 0x49_a4f0, 0xc),
    (0x60, 0x61, 0x49_a4e0, 0xe),
    (0x62, 0x63, 0x49_a4d0, 0xe),
    (100, 0x9a, 0x49_a4c4, 10),
    (0xce, 0xd2, 0x49_a4b0, 0x12),
];

/// The yellow of the titles (`FUN_0048f100(.., -1, -1, 0)`).
const YELLOW: (u8, u8, u8) = (0xff, 0xff, 0);

/// The texts of the credits, taken from `lemans.exe`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CreditsTexts {
    /// The 256 names (`""` = empty).
    pub names: Vec<String>,
    /// The titles of [`TITLES`], in the same order.
    pub titles: Vec<String>,
}

impl CreditsTexts {
    /// The title of name `i`, if `FUN_0041d870` writes one.
    pub fn title(&self, i: u32) -> Option<&str> {
        let k = TITLES.iter().position(|&(a, b, _, _)| (a..=b).contains(&i))?;
        self.titles.get(k).map(String::as_str)
    }

    /// Name `i` is empty (`FUN_00498ab0(name, 0x40, "", 1) == 0`: the 1st byte is 0).
    pub fn empty(&self, i: u32) -> bool {
        self.names.get(i as usize).is_none_or(|n| n.is_empty())
    }
}

/// Runs the code of `FUN_0041e570` over the bytes of `lemans.exe` and reads the titles.
pub fn from_bytes(exe: &[u8]) -> Result<CreditsTexts, String> {
    let s = sections(exe).ok_or("lemans.exe is not a PE")?;
    let mut m = Machine::new(exe, &s, &[]);
    m.run(START, END)?;
    let names = (0..NAMES as u32).map(|i| m.text(TABLE + i * NAME, NAME)).collect();
    let titles = TITLES
        .iter()
        .map(|&(_, _, va, n)| {
            text_in_address(exe, &s, va, n).ok_or_else(|| format!("unreadable title at {va:#x}"))
        })
        .collect::<Result<_, _>>()?;
    Ok(CreditsTexts { names, titles })
}

/// The credits of the installed `lemans.exe`, only if it is the supported version.
pub fn from_install(root: &Path) -> Result<CreditsTexts, String> {
    match lm24_core::game_dir::exe_is_known(root) {
        Ok(true) => {}
        Ok(false) => return Err("lemans.exe is not the supported version".into()),
        Err(e) => return Err(format!("lemans.exe: {e}")),
    }
    let exe = std::fs::read(lm24_core::game_dir::game_exe(root)).map_err(|e| e.to_string())?;
    from_bytes(&exe)
}

/// `DAT_004a92c4`, `DAT_004a92a8` e `DAT_004a92a4`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct CreditsState {
    pub on_92c4: bool,
    pub index_92a8: u32,
    pub counter_92a4: i32,
}

impl CreditsState {
    /// `FUN_00423450` (the start of the demo): `4a92a4 = 0`, `4a92a8 = 0`, `4a92c4 = 1`.
    pub fn start() -> Self {
        CreditsState { on_92c4: true, index_92a8: 0, counter_92a4: 0 }
    }
}

/// `FUN_00494d20(v, 0, 0xff)`: truncates and saturates.
fn saturate(v: f64) -> u8 {
    (v as i32).clamp(0, 0xff) as u8
}

/// `FUN_0041d870`: the commands of one frame of the credits and the state step. `w`/`h` are
/// `6c9f98` and `6c9f9c`.
pub fn credits(
    s: &mut CreditsState,
    t: &CreditsTexts,
    w: i32,
    h: i32,
    rng: &mut impl Random,
) -> Vec<HudController> {
    let mut v = Vec::new();
    if !s.on_92c4 {
        return v;
    }
    let text = |x, y, text: &str, color, alpha| HudController::Text {
        x,
        y,
        text: text.to_string(),
        font: HudFont::Stopwatch,
        alignment: Align::Right,
        color,
        alpha,
    };
    let y = rng.rand_module(3) - 0x7d + h;
    let x = rng.rand_module(3) - 0x14 + w;
    // Outside the ranges `local_50` is left unwritten (it never happens: see [`TITLES`]).
    if let Some(title) = t.title(s.index_92a8) {
        v.push(text(x, y, title, YELLOW, 0x80));
    }
    let d = (s.counter_92a4 - 0x2d).abs();
    let alpha = saturate((1.0 - f64::from(d) / 45.0) * 128.0);
    let y = rng.rand_module(3) - 100 + h;
    let x = rng.rand_module(3) - 0x14 + w;
    let name = t.names.get(s.index_92a8 as usize).map_or("", String::as_str);
    v.push(text(x, y, name, HUD_WHITE, alpha));
    s.counter_92a4 += 1;
    if s.counter_92a4 > 0x5a {
        loop {
            s.index_92a8 = (s.index_92a8 + 1) & 0xff;
            if s.index_92a8 > 0xfa {
                s.on_92c4 = false;
            }
            if !t.empty(s.index_92a8) {
                break;
            }
        }
        s.counter_92a4 = 0;
    }
    v
}

/// What the HUD of type 8 reads and writes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AttractInput {
    /// `DAT_009fe42c` (the end of the race).
    pub end_9fe42c: bool,
    pub w: i32,
    pub h: i32,
    pub language: u8,
}

/// The result of one HUD frame of type 8.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct AttractOutput {
    pub controls: Vec<HudController>,
    /// Frame 300 of the fade: `6c9fd0 = 0` (`0x40813c`).
    pub zero_6c9fd0: bool,
}

/// The fade at the end (`0x4080f8..0x40819a`), with `9fe430` before the `INC`.
pub fn alpha_of_darken(t_9fe430: u32) -> Option<Option<u8>> {
    if t_9fe430 <= 0xfa {
        return None;
    }
    Some(match t_9fe430 {
        300 => None,
        t if t < 300 => Some(saturate(f64::from((t - 0xfa) as f32 / 50.0) * 255.0)),
        _ => Some(0),
    })
}

/// The type 8 branch of `FUN_00406f00`. `t_9fe430` is the end counter (goes up by 1 here, only with
/// `9fe42c`).
pub fn attract_hud(
    e: &AttractInput,
    t_9fe430: &mut u32,
    credits_s: &mut CreditsState,
    texts: &CreditsTexts,
    rng: &mut impl Random,
) -> AttractOutput {
    let mut output = AttractOutput::default();
    let v = &mut output.controls;
    if e.end_9fe42c {
        match alpha_of_darken(*t_9fe430) {
            Some(Some(alpha)) => v.push(HudController::Rectangle {
                x: 0,
                y: 0,
                width: e.w - 1,
                height: e.h - 1,
                color: (0, 0, 0),
                alpha,
            }),
            Some(None) => output.zero_6c9fd0 = true,
            None => {}
        }
        *t_9fe430 += 1;
    }
    let bar = |y| HudController::Rectangle { x: 0, y, width: e.w - 1, height: 0x2c, color: (0, 0, 0), alpha: 0xff };
    v.push(bar(0));
    v.push(bar(e.h - 0x2c));
    v.push(HudController::Sprite40 { record: SPRITE_403860, x: 0xf, y: 2 });
    v.push(HudController::Sprite40 { record: SPRITE_403090, x: e.w - 0x2d, y: 2 });
    v.extend(credits(credits_s, texts, e.w, e.h, rng));
    v.push(HudController::Text {
        x: e.w / 2,
        y: 0xe,
        text: crate::pause_menu::language_section(TEXT_LE_MANS_24_HOURS, e.language).replace('#', ""),
        font: HudFont::Split,
        alignment: Align::Center,
        color: HUD_WHITE,
        alpha: 0xff,
    });
    output
}

#[cfg(test)]
mod tests {
    use super::*;
    use lm24_engine::particles::Generator;

    fn texts() -> CreditsTexts {
        let mut names = vec![String::new(); NAMES];
        names[0] = "A".into();
        names[1] = "B".into();
        CreditsTexts { names, titles: (0..TITLES.len()).map(|k| format!("T{k}")).collect() }
    }

    #[test]
    fn name_appears_and_some_in_91_frames() {
        let t = texts();
        let mut s = CreditsState::start();
        let mut g = Generator::with_state(1);
        let alpha = |c: &[HudController]| match c.last() {
            Some(HudController::Text { alpha, .. }) => *alpha,
            _ => panic!(),
        };
        let c0 = credits(&mut s, &t, 640, 480, &mut g);
        assert_eq!(alpha(&c0), 0);
        assert!(matches!(&c0[0], HudController::Text { text, color: (0xff, 0xff, 0), alpha: 0x80, .. } if text == "T0"));
        for _ in 1..45 {
            credits(&mut s, &t, 640, 480, &mut g);
        }
        assert_eq!(alpha(&credits(&mut s, &t, 640, 480, &mut g)), 128);
        while s.counter_92a4 != 0 {
            credits(&mut s, &t, 640, 480, &mut g);
        }
        assert_eq!((s.index_92a8, s.on_92c4), (1, true));
    }

    #[test]
    fn after_last_name_credits_turn_off_if() {
        let t = texts();
        let mut s = CreditsState { on_92c4: true, index_92a8: 1, counter_92a4: 0x5a };
        let mut g = Generator::with_state(1);
        credits(&mut s, &t, 640, 480, &mut g);
        assert_eq!((s.index_92a8, s.on_92c4, s.counter_92a4), (0, false, 0));
        assert!(credits(&mut s, &t, 640, 480, &mut g).is_empty());
    }

    #[test]
    fn positions_shake_with_game_rand_module() {
        let t = texts();
        let mut s = CreditsState::start();
        let mut g = Generator::with_state(7);
        let mut r = g;
        let c = credits(&mut s, &t, 640, 480, &mut g);
        let (y1, x1, y2, x2) = (r.rand_module(3), r.rand_module(3), r.rand_module(3), r.rand_module(3));
        let pos: Vec<(i32, i32)> = c
            .iter()
            .map(|k| match k {
                HudController::Text { x, y, .. } => (*x, *y),
                _ => panic!(),
            })
            .collect();
        assert_eq!(pos, vec![(x1 + 620, y1 + 355), (x2 + 620, y2 + 380)]);
        assert_eq!(g, r);
    }

    #[test]
    fn darken_from_end_goes_from_250_300() {
        assert_eq!(alpha_of_darken(250), None);
        assert_eq!(alpha_of_darken(251), Some(Some(5)));
        assert_eq!(alpha_of_darken(275), Some(Some(127)));
        assert_eq!(alpha_of_darken(299), Some(Some(249)));
        assert_eq!(alpha_of_darken(300), Some(None));
        assert_eq!(alpha_of_darken(301), Some(Some(0)));
        let e = AttractInput { end_9fe42c: true, w: 640, h: 480, language: 0 };
        let mut t = 300;
        let mut s = CreditsState::default();
        let output = attract_hud(&e, &mut t, &mut s, &texts(), &mut Generator::with_state(1));
        assert!(output.zero_6c9fd0);
        assert_eq!(t, 301);
    }

    #[test]
    fn kind_8_hud_follows_fun_00406f00_branch() {
        let e = AttractInput { end_9fe42c: false, w: 640, h: 480, language: 1 };
        let mut t = 0;
        let mut s = CreditsState::default();
        let c = attract_hud(&e, &mut t, &mut s, &texts(), &mut Generator::with_state(1)).controls;
        assert_eq!(t, 0);
        assert_eq!(
            c[..4],
            [
                HudController::Rectangle { x: 0, y: 0, width: 639, height: 0x2c, color: (0, 0, 0), alpha: 0xff },
                HudController::Rectangle { x: 0, y: 436, width: 639, height: 0x2c, color: (0, 0, 0), alpha: 0xff },
                HudController::Sprite40 { record: 111, x: 0xf, y: 2 },
                HudController::Sprite40 { record: 110, x: 595, y: 2 },
            ]
        );
        assert!(matches!(&c[4], HudController::Text { x: 320, y: 0xe, text, alignment: Align::Center, .. }
            if text == "24 HEURES DU MANS"));
    }

    #[test]
    fn credits_exit_from_lemans_exe() {
        let root = lm24_core::game_dir::root();
        if !matches!(lm24_core::game_dir::exe_is_known(&root), Ok(true)) {
            eprintln!("without the supported lemans.exe: skipped");
            return;
        }
        let t = from_install(&root).unwrap();
        let full: Vec<usize> = (0..NAMES).filter(|&i| !t.names[i].is_empty()).collect();
        assert_eq!(full, (0..155).collect::<Vec<_>>());
        assert_eq!(t.titles.len(), 11);
        assert!(t.titles.iter().all(|s| !s.is_empty()));
    }
}
